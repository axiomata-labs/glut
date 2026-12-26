# What Glut's starter and helper do on this Windows, each way apart, with every exit code as it is.
param([string]$Glut, [string]$Try)
$ErrorActionPreference = 'Continue'
$temp = (Get-Item $env:TEMP).FullName
$listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
$listener.Start()
$port = $listener.LocalEndpoint.Port
$env:A_WORD = 'as it is'
$env:http_proxy = "http://127.0.0.1:$port"
$count = 0

function Ask([string]$name, [string]$line, $proxy = $null) {
  $script:count++
  $plan = Join-Path $temp "glut-try-$count.json"
  @{ proxy = $proxy; held = @(); places = @{ read = @('C:\', 'D:\'); write = @($temp); shut = @() } } |
    ConvertTo-Json -Depth 5 | Set-Content $plan -Encoding utf8NoBOM
  $start = [Diagnostics.ProcessStartInfo]::new($Glut, "--glut-sandbox-start `"$plan`" -- $line")
  $start.RedirectStandardOutput = $start.RedirectStandardError = $start.RedirectStandardInput = $true
  $start.UseShellExecute = $false
  $start.WorkingDirectory = $temp
  $ran = [Diagnostics.Process]::Start($start)
  $ran.StandardInput.Close()
  $out = $ran.StandardOutput.ReadToEndAsync()
  $err = $ran.StandardError.ReadToEndAsync()
  if (-not $ran.WaitForExit(60000)) { $ran.Kill($true); "[$name] HANGS" }
  "=== $name`n    $line`n    code 0x$('{0:x}' -f $ran.ExitCode)"
  "    out: $($out.Result.Trim() -replace "`r?`n", "`n         ")"
  "    err: $($err.Result.Trim() -replace "`r?`n", "`n         ")"
}

$looks = Join-Path $temp 'looks.txt'
function Looks { if (Test-Path $looks) { "    saw: $(Get-Content $looks -Raw)"; Remove-Item $looks } else { '    saw: NOTHING' } }

"proxy $port, glut $Glut"
Ask 'cmd alone' 'cmd /d /c "echo here& exit 300"'
Ask 'cmd in cmd' 'cmd /d /c "cmd /d /c echo inner"'
Ask 'glut itself' "`"$Glut`" --version"
Ask 'glut below cmd' "cmd /d /c `"`"$Glut`" --version`""
Ask 'the other program looks' "`"$Try`" look `"$looks`""; Looks
foreach ($ways in 'none', 'list', 'std', 'own', 'quiet', 'list,std', 'list,std,own', 'list,std,own,quiet') {
  Ask "starts with $ways" "`"$Try`" start $ways -- `"$Try`" look `"$looks`""; Looks
  Ask "starts cmd with $ways" "`"$Try`" start $ways -- cmd /d /c echo grandchild"
}
Ask 'the helper alone' "`"$Glut`" --glut-sandbox-helper 1 0 0 -- cmd /d /c echo never"
Ask 'whole: cmd' 'cmd /d /c "echo here %http_proxy%& exit 7"' $port
Ask 'whole: looks' "`"$Try`" look `"$looks`"" $port; Looks
Ask 'whole: powershell' 'powershell -NoLogo -NoProfile -NonInteractive -Command "$env:http_proxy; exit 9"' $port
Ask 'whole: starts' "`"$Try`" start list,std,own -- cmd /d /c echo grandchild" $port
Get-WinEvent -FilterHashtable @{ LogName = 'Application'; StartTime = (Get-Date).AddMinutes(-5) } -ErrorAction SilentlyContinue |
  Where-Object Id -in 1000, 1001 | Select-Object -First 6 | ForEach-Object { "event: $($_.Message)" }
$listener.Stop()
exit 0
