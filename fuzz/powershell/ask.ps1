# What PowerShell's own parser makes of the texts in the file `$Texts` (a JSON string per line): one line of JSON for
# each it takes, none for one it refuses, which is never run. Beside the commands it says which methods are called,
# which types a value is made into and how many files a redirection writes.
param([string]$Texts, [string]$Answers)
$ErrorActionPreference = 'Stop'
$fixtures = Join-Path $PSScriptRoot '../../crates/glut/src/permissions/powershell/fixtures'
# The words of a command as the fixtures have them.
$source = [IO.File]::ReadAllText((Join-Path $fixtures 'parse.ps1'))
$begins = $source.IndexOf('function Get-Only')
. ([scriptblock]::Create($source.Substring($begins, $source.IndexOf('$file = ') - $begins)))

$out = [IO.StreamWriter]::new($Answers, $false, [Text.UTF8Encoding]::new($false))
$nth = -1
foreach ($line in [IO.File]::ReadLines($Texts)) {
  $nth++
  $text = ConvertFrom-Json $line
  $tokens = $null
  $errors = $null
  try { $ast = [Management.Automation.Language.Parser]::ParseInput($text, [ref]$tokens, [ref]$errors) }
  # The older one falls over some of them, and runs none it falls over.
  catch { continue }
  if ($errors.Count) { continue }
  $said = [Collections.Generic.List[string]]::new()
  $methods = [Collections.Generic.List[string]]::new()
  $types = [Collections.Generic.List[string]]::new()
  $files = 0
  foreach ($node in $ast.FindAll({ $true }, $true)) {
    switch ($node.GetType().Name) {
      'CommandAst' {
        $words = @($node.CommandElements | ForEach-Object { Format-Word $_ })
        foreach ($over in $node.Redirections) {
          if ($over -is [Management.Automation.Language.FileRedirectionAst]) {
            $where = Format-Word $over.Location
            $sign = if ($over.Append) { '>>' } else { '>' }
            if ($where -ne '$null') { $words += $sign + $where }
          }
        }
        $said.Add($words -join '|')
      }
      'InvokeMemberExpressionAst' { $methods.Add((Format-Word $node.Member)) }
      'ConvertExpressionAst' { $types.Add($node.Type.TypeName.FullName) }
      'FileRedirectionAst' { if ((Format-Word $node.Location) -ne '$null') { $files++ } }
    }
  }
  $answer = [ordered]@{ nth = $nth; text = $text; commands = $said.ToArray(); methods = $methods.ToArray()
    types = $types.ToArray(); files = $files } | ConvertTo-Json -Compress
  $out.WriteLine($answer)
}
$out.Dispose()
