# What PowerShell's own parser makes of `samples.txt`: the answers Glut's reader is held against. Run in both
# PowerShells on Windows, each writing one line of JSON per sample:
#   powershell -NoProfile -File parse.ps1 > parsed-5.jsonl
#   pwsh -NoProfile -File parse.ps1 > parsed-7.jsonl
param([string]$Samples = 'samples.txt')
$ErrorActionPreference = 'Stop'

function Get-Only($pipeline) {
  if ($pipeline -isnot [Management.Automation.Language.PipelineAst]) { return $null }
  if ($pipeline.PipelineElements.Count -ne 1) { return $null }
  $only = $pipeline.PipelineElements[0]
  if ($only -isnot [Management.Automation.Language.CommandExpressionAst]) { return $null }
  if ($only.Expression -is [Management.Automation.Language.ArrayLiteralAst]) { return $null }
  $only.Expression
}

function Format-Word($word) {
  switch ($word.GetType().Name) {
    'CommandParameterAst' {
      if ($word.Argument) { '-' + $word.ParameterName + ':' + (Format-Word $word.Argument) }
      else { '-' + $word.ParameterName }
    }
    'StringConstantExpressionAst' { $word.Value }
    'ConstantExpressionAst' { $word.Extent.Text }
    'ArrayLiteralAst' { ($word.Elements | ForEach-Object { Format-Word $_ }) -join '|' }
    'ScriptBlockExpressionAst' { '{}' }
    'ParenExpressionAst' {
      $only = Get-Only $word.Pipeline
      if ($only) { Format-Word $only } else { '<x>' }
    }
    { $_ -in 'SubExpressionAst', 'ArrayExpressionAst' } {
      $only = $null
      if ($word.SubExpression.Statements.Count -eq 1) { $only = Get-Only $word.SubExpression.Statements[0] }
      if ($only) { Format-Word $only } else { '<x>' }
    }
    'VariableExpressionAst' {
      $name = $word.VariablePath.UserPath
      if ($name -in 'true', 'false', 'null') { '$' + $name.ToLower() } else { '<x>' }
    }
    default { '<x>' }
  }
}

$file = Join-Path $PSScriptRoot $Samples
$text = [IO.File]::ReadAllText($file, [Text.UTF8Encoding]::new($false)).Replace("`r`n", "`n")
# The sign for a carriage return stands for one: in the file itself git would change it.
$text = $text.Substring(0, $text.Length - 1).Replace([string][char]0x240d, "`r")
$out = foreach ($sample in $text -split "`n%%`n") {
  $tokens = $null
  $errors = $null
  $ast = [Management.Automation.Language.Parser]::ParseInput($sample, [ref]$tokens, [ref]$errors)
  $commands = $ast.FindAll({ param($node) $node -is [Management.Automation.Language.CommandAst] }, $true)
  $said = foreach ($command in $commands) {
    $words = @($command.CommandElements | ForEach-Object { Format-Word $_ })
    foreach ($over in $command.Redirections) {
      if ($over -is [Management.Automation.Language.FileRedirectionAst]) {
        $where = Format-Word $over.Location
        $sign = if ($over.Append) { '>>' } else { '>' }
        if ($where -ne '$null') { $words += $sign + $where }
      }
    }
    $words -join '|'
  }
  $line = [ordered]@{ errors = $errors.Count; commands = @($said | Where-Object { $_ -ne $null }) } |
    ConvertTo-Json -Compress
  # Letters outside ASCII by their number: no code page on the way changes those.
  [regex]::Replace($line, '[^\x20-\x7e]', { param($match) '\u{0:x4}' -f [int][char]$match.Value })
}
[Console]::Out.Write(($out -join "`n") + "`n")
