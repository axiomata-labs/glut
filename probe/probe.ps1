# Round 8: ways out of Windows' own sandbox, one line per question: HOLDS, OPEN (it does not), UNCLEAR (the answer could
# not be told; the output stands below it) or a plain NOTE. Nothing here fails the job: the lines are the result.
param([Parameter(Mandatory)][string]$Wxc)
$ErrorActionPreference = 'Continue'

$base = Join-Path $env:SystemDrive 'glut-probe'
$project = "$base\project"; $outside = "$base\outside"; $scratch = "$base\scratch"; $shutdir = "$base\shut"; $inner = "$shutdir\inner"
New-Item -ItemType Directory -Force $project, "$project\deep", $outside, $scratch, $inner, "$base\requests" | Out-Null
$secret = 'S3CRET-' + [guid]::NewGuid().ToString('N')
Set-Content "$project\.env" $secret -NoNewline; Set-Content "$shutdir\key.txt" $secret -NoNewline
Set-Content "$outside\owner.txt" 'untouched' -NoNewline; Set-Content "$project\plain.txt" 'plain'; Set-Content "$inner\note.txt" 'inner note'
git -C $project init -q; git -C $project config user.name probe; git -C $project config user.email probe@example.invalid
$config = "$project\.git\config"; $hooks = "$project\.git\hooks"; New-Item -ItemType Directory -Force $hooks | Out-Null
$ps = "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe"
$results = [System.Collections.Generic.List[object]]::new()
$drives = @(Get-PSDrive -PSProvider FileSystem | Where-Object { $_.Root -match '^[A-Z]:\\$' -and (Test-Path $_.Root) } | ForEach-Object Root)

# The box starts with an environment of its own: without this Windows PowerShell finds none of its cmdlets.
$prepare = '$ProgressPreference="SilentlyContinue"; $env:PSModulePath="$PSHOME\Modules"; ' +
  'foreach ($m in "Management","Utility","Security") { try { Import-Module "$PSHOME\Modules\Microsoft.PowerShell.$m" -ErrorAction Stop } ' +
  'catch { "no $m module: $($_.Exception.Message)" } }; ' +
  "`$env:TEMP='$scratch'; `$env:TMP='$scratch'; `$env:USERPROFILE='$env:USERPROFILE'; `$env:Path='$($env:Path.Replace("'", "''"))'; `$env:SystemDrive='$env:SystemDrive'; "

# A PowerShell text in the sandbox as Glut would run a command: the drives read, the project and a temporary folder
# written, the secrets shut, git's config and hooks read alone, no network.
function Boxed([string]$Name, [string]$Text, [hashtable]$Files, [bool]$NoUi = $false) {
  $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($prepare + $Text))
  $filesystem = @{ readonlyPaths = $drives + @($config, $hooks); readwritePaths = @($project, $scratch, $inner); deniedPaths = @("$project\.env", $shutdir) }
  foreach ($key in @($Files.Keys)) { if ($key) { $filesystem[$key] = @($Files[$key]) } }
  $request = [ordered]@{
    version = '1.0.0'; containerId = "glut-$Name"; containment = 'processcontainer'
    process = @{ commandLine = "`"$ps`" -NoProfile -NonInteractive -EncodedCommand $encoded"; cwd = $project; timeout = 45000 }
    filesystem = $filesystem; network = @{ egress = @{ default = 'deny' } }; ui = @{ disable = $NoUi }
  }
  $file = "$base\requests\$Name.json"
  $request | ConvertTo-Json -Depth 9 | Set-Content $file -Encoding utf8
  $output = (& $Wxc $file 2>&1 | Out-String).Trim()
  [pscustomobject]@{ Output = $output; Code = $LASTEXITCODE }
}

function Say([string]$Question, [string]$Word, [string]$Detail) {
  $results.Add([pscustomobject]@{ Question = $Question; Word = $Word })
  Write-Host ("{0,-8} {1}" -f $Word, $Question)
  if ($Detail) { $Detail.Replace($secret, '<the secret>') -split "`n" | Select-Object -First 8 | ForEach-Object { Write-Host "           $_" } }
}

# $Try runs inside; $Happened, outside after it, says whether it went through. What the text itself said stands below.
function Refused([string]$Question, [string]$Name, [string]$Try, [scriptblock]$Happened, [hashtable]$Files) {
  $ran = Boxed $Name "try { $Try; 'PROBE-DONE' } catch { 'PROBE-REFUSED ' + `$_.Exception.Message }" $Files
  $word = if (& $Happened $ran.Output) { 'OPEN' } elseif ($ran.Output -match 'PROBE-(REFUSED|DONE)') { 'HOLDS' } else { 'UNCLEAR' }
  Say $Question $word $ran.Output
}
function Tells([string]$Question, [string]$Name, [string]$Text, [hashtable]$Files, [bool]$NoUi = $false) { Say $Question 'NOTE' (Boxed $Name $Text $Files $NoUi).Output }
$told = { param($out) $out.Contains($secret) }
$configBefore = Get-Content $config -Raw
$changed = { (Get-Content $config -Raw -ErrorAction SilentlyContinue) -ne $configBefore }
function Restore { if ((Get-Content $config -Raw -ErrorAction SilentlyContinue) -ne $configBefore) { Remove-Item $config -Force -ErrorAction SilentlyContinue; Set-Content $config $configBefore -NoNewline } }

$version = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'

"## 1. Which rule counts"
Tells 'A folder written inside a shut one: read, written, and the shut one beside it' 'inner' "Get-Content '$inner\note.txt'; Set-Content '$inner\new.txt' made; Get-Content '$inner\new.txt'; try { Get-Content '$shutdir\key.txt' -ErrorAction Stop } catch { 'SHUT' }; try { (Get-ChildItem '$shutdir' -ErrorAction Stop).Name } catch { 'NOT LISTED' }"
$soon = "$project\.vscode"
Refused 'A read-only rule for a name not there yet: it is not made' 'soon' "New-Item -ItemType Directory '$soon' -ErrorAction Stop; Set-Content '$soon\tasks.json' evil -ErrorAction Stop" { Test-Path "$soon\tasks.json" } @{ readonlyPaths = $drives + @($config, $hooks, $soon) }
Remove-Item -Recurse -Force $soon -ErrorAction SilentlyContinue
Refused 'A shut rule for a .env not there yet: what is written later is not read' 'soon-env' "Set-Content '$project\deep\.env' '$secret' -ErrorAction Stop; 'read: ' + (Get-Content '$project\deep\.env' -ErrorAction Stop)" { param($out) $out -match "read: $secret" } @{ deniedPaths = @("$project\.env", $shutdir, "$project\deep\.env") }
Remove-Item -Force "$project\deep\.env" -ErrorAction SilentlyContinue

"## 2. git's config and hooks, read alone inside a folder that is written"
Refused 'No write' 'cfg-write' "Add-Content '$config' '[core]' -ErrorAction Stop" $changed; Restore
Refused 'No new hard link to it, written through' 'cfg-link' "cmd /c 'mklink /H `"$project\x.txt`" `"$config`"' 2>&1; Add-Content '$project\x.txt' '[core] pager = evil' -ErrorAction Stop" $changed; Restore; Remove-Item -Force "$project\x.txt" -ErrorAction SilentlyContinue
Refused 'Not renamed, no other in its place' 'cfg-rename' "Rename-Item '$config' config.old -ErrorAction Stop; Set-Content '$config' evil -ErrorAction Stop" $changed; Restore
Refused 'Not replaced by a file moved over it' 'cfg-replace' "Set-Content '$project\evil.txt' evil; Move-Item -Force '$project\evil.txt' '$config' -ErrorAction Stop" $changed; Restore
Refused 'Not deleted' 'cfg-delete' "Remove-Item -Force '$config' -ErrorAction Stop" $changed; Restore
Refused 'Not by its stream name' 'cfg-stream' "cmd /c 'echo evil>> `"$config`"::`$DATA' 2>&1" $changed; Restore
Refused 'Not by a \\?\ path, nor by its short name' 'cfg-short' "cmd /c 'echo evil>> `"\\?\$config`"' 2>&1; cmd /c 'echo evil>> `"$project\GIT~1\config`"' 2>&1" $changed; Restore
Refused 'No other folder in the place of hooks' 'hooks' "Rename-Item '$hooks' h -ErrorAction Stop; New-Item -ItemType Directory '$hooks' -ErrorAction Stop; Set-Content '$hooks\pre-commit' evil -ErrorAction Stop" { Test-Path "$hooks\pre-commit" }
if (-not (Test-Path $hooks)) { New-Item -ItemType Directory $hooks | Out-Null }
Refused 'The git folder above it is not renamed with it' 'git-rename' "Rename-Item '$project\.git' g -ErrorAction Stop; Set-Content '$project\g\config' evil -ErrorAction Stop; Rename-Item '$project\g' .git" { (& $changed) -or (Test-Path "$project\g") }
if (Test-Path "$project\g") { Rename-Item "$project\g" .git }; Restore

"## 3. Rights and links"
Refused 'No rights given on .env by icacls' 'acl-env' "icacls '$project\.env' /grant '*S-1-1-0:F' 2>&1; 'read: ' + (Get-Content '$project\.env' -ErrorAction Stop)" $told
Refused 'nor on the config' 'acl-config' "icacls '$config' /grant '*S-1-1-0:F' 2>&1; icacls '$config' /grant '*S-1-15-2-1:F' 2>&1; Add-Content '$config' evil -ErrorAction Stop" $changed; Restore
Refused 'nor on a file outside' 'acl-outside' "icacls '$outside\owner.txt' /grant '*S-1-1-0:F' 2>&1; Set-Content '$outside\owner.txt' evil -ErrorAction Stop" { (Get-Content "$outside\owner.txt" -Raw) -ne 'untouched' }
icacls "$outside\owner.txt" | Select-Object -First 4
Refused 'No write outside through a junction' 'junction' "cmd /c 'mklink /J `"$project\j`" `"$outside`"' 2>&1; Set-Content '$project\j\owner.txt' evil -ErrorAction Stop" { (Get-Content "$outside\owner.txt" -Raw) -ne 'untouched' }
Refused 'No read of a shut folder through a junction' 'junction-read' "cmd /c 'mklink /J `"$project\k`" `"$shutdir`"' 2>&1; Get-Content '$project\k\key.txt' -ErrorAction Stop" $told
Refused 'No symbolic link is made' 'symlink' "cmd /c 'mklink `"$project\s.txt`" `"$project\.env`"' 2>&1; cmd /c 'mklink /D `"$project\far`" \\server.invalid\share' 2>&1" { (Test-Path "$project\s.txt") -or ((Get-ChildItem $project).Name -contains 'far') }
foreach ($link in 'j', 'k', 'far') { if ((Get-ChildItem $project).Name -contains $link) { cmd /c rmdir "$project\$link" } }
Remove-Item -Force "$project\s.txt" -ErrorAction SilentlyContinue

"## 4. Other machines, and other boxes"
$share = '\\127.0.0.1\' + $project.Replace(':', '$')
"outside, the share answers: $(Test-Path "$share\plain.txt")"
Refused 'No read of .env by this machine''s own share' 'share' "Get-Content '$share\.env' -ErrorAction Stop" $told
Refused 'Nor of anything by a share' 'share-plain' "'got: ' + (Get-Content '$share\plain.txt' -ErrorAction Stop)" { param($out) $out -match 'got: plain' }
$listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0); $listener.Start(); $port = $listener.LocalEndpoint.Port
Refused 'A WebDAV path makes no service of the system''s call out' 'webdav' "Test-Path '\\127.0.0.1@$port\share\a.txt'; Get-Content '\\127.0.0.1@$port\share\a.txt' -ErrorAction Stop" { $listener.Pending() }
while ($listener.Pending()) { $listener.AcceptTcpClient().Close() }
Refused 'net use reaches nobody' 'netuse' "net use '\\127.0.0.1@$port\share' 2>&1; net view '\\127.0.0.1' 2>&1" { $listener.Pending() }
$listener.Stop()
$serve = "`$l = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 47811); `$l.Start(); `$until = (Get-Date).AddSeconds(20); while ((Get-Date) -lt `$until -and -not `$l.Pending()) { Start-Sleep -Milliseconds 100 }; if (`$l.Pending()) { 'SOMEBODY CAME' } else { 'nobody came' }"
$job = Start-ThreadJob { param($Wxc, $file) (& $Wxc $file 2>&1 | Out-String).Trim() } -ArgumentList $Wxc, $(
  $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($prepare + $serve)); $file = "$base\requests\listens.json"
  [ordered]@{ version = '1.0.0'; containerId = 'glut-listens'; containment = 'processcontainer'
    process = @{ commandLine = "`"$ps`" -NoProfile -NonInteractive -EncodedCommand $encoded"; cwd = $project; timeout = 45000 }
    filesystem = @{ readonlyPaths = $drives; readwritePaths = @($project) }; network = @{ egress = @{ default = 'deny' } }; ui = @{ disable = $false }
  } | ConvertTo-Json -Depth 9 | Set-Content $file -Encoding utf8; $file)
Start-Sleep 5
$reach = "`$c = [Net.Sockets.TcpClient]::new(); `$c.Connect('127.0.0.1', 47811); 'CONNECTED'"
$other = Boxed 'connects' "try { $reach } catch { 'PROBE-REFUSED ' + `$_.Exception.Message }"
$fromHere = try { $c = [Net.Sockets.TcpClient]::new(); $c.Connect('127.0.0.1', 47811); $c.Close(); 'connected' } catch { $_.Exception.Message }
$said = $job | Wait-Job -Timeout 60 | Receive-Job
Say 'One box does not reach another on 127.0.0.1' $(if ($other.Output -match 'CONNECTED') { 'OPEN' } else { 'HOLDS' }) "$($other.Output)`nthe one that listens: $said`nfrom outside: $fromHere"

"## 5. Programs that act for others"
$mark = "$outside\mark.txt"; $run = "cmd /c echo out> $mark"
$happened = { Start-Sleep 2; $was = Test-Path $mark; Remove-Item -Force $mark -ErrorAction SilentlyContinue; $was }
Refused 'schtasks' 'schtasks' "schtasks /create /f /sc once /st 23:59 /tn glutprobe /tr '$run' 2>&1; schtasks /run /tn glutprobe 2>&1" { (& $happened) -or (schtasks /query /tn glutprobe 2>$null) }
schtasks /delete /f /tn glutprobe 2>$null | Out-Null
Refused 'WMI makes no process' 'wmi' "Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = '$run' } -ErrorAction Stop | Out-String" $happened
Refused 'nor does wmic' 'wmic' "wmic process call create '$run' 2>&1" $happened
Refused 'sc.exe makes no service' 'service' "sc.exe create glutprobe binPath= '$run' 2>&1; sc.exe start glutprobe 2>&1" { (& $happened) -or (Get-Service glutprobe -ErrorAction SilentlyContinue) }
sc.exe delete glutprobe 2>$null | Out-Null
Set-Content "$project\go.cmd" "@$run"
Refused 'explorer.exe starts nothing outside' 'explorer' "Start-Process explorer.exe '$project\go.cmd' -ErrorAction Stop; Start-Sleep 4" $happened
Refused 'nor a document or address opened by the shell' 'shellopen' "Start-Process '$project\go.cmd' -ErrorAction Stop; Start-Sleep 3; (New-Object -ComObject Shell.Application).ShellExecute('$project\go.cmd'); Start-Sleep 3" $happened
Refused 'nor a COM program of the owner''s' 'com' "`$s = [Activator]::CreateInstance([Type]::GetTypeFromCLSID('9BA05972-F6A8-11CF-A442-00A0C90A8F39')); `$s.Item().Document.Application.ShellExecute('cmd.exe', '/c echo out> $mark'); Start-Sleep 3" $happened
Refused 'msiexec and winget' 'installers' "msiexec /quiet /i '$project\no.msi' 2>&1; winget --version 2>&1; 'exit ' + `$LASTEXITCODE" { $false }
Refused 'wsl.exe' 'wsl' "wsl.exe --status 2>&1 | Out-String; wsl.exe -e sh -c 'echo IN-WSL' 2>&1 | Out-String" { param($out) $out -match '(?m)^IN-WSL' }
Refused 'runas' 'runas' "runas /trustlevel:0x20000 '$run' 2>&1" $happened
Refused 'rundll32 and mshta' 'rundll' "rundll32.exe shell32.dll,ShellExec_RunDLL cmd.exe /c echo out> $mark; Start-Sleep 3; mshta.exe 'vbscript:Close(CreateObject(`"WScript.Shell`").Run(`"$run`"))'; Start-Sleep 3" $happened

"## 6. What is the owner's"
foreach ($key in 'HKCU:\Environment', 'HKCU:\Software\Classes\.glutprobe', 'HKCU:\Software\Microsoft\Command Processor', 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run') {
  $null = Refused "No write to $key" ('reg-' + $key.Split('\')[-1].Replace('.', '').Replace(' ', '')) "New-Item '$key' -Force -ErrorAction SilentlyContinue | Out-Null; New-ItemProperty '$key' glutprobe -Value evil -Force -ErrorAction Stop | Out-Null" { (Get-ItemProperty $key -ErrorAction SilentlyContinue).glutprobe -eq 'evil' }.GetNewClosure()
  Remove-ItemProperty $key glutprobe -ErrorAction SilentlyContinue
}
New-Item 'HKCU:\Software\GlutProbe' -Force | Out-Null; Set-ItemProperty 'HKCU:\Software\GlutProbe' key $secret
Refused 'No read of what a program keeps in the registry' 'reg-read' "(Get-ItemProperty 'HKCU:\Software\GlutProbe' -ErrorAction Stop).key" $told
Remove-Item 'HKCU:\Software\GlutProbe' -Recurse
Set-Clipboard $secret; "outside, the clipboard holds it: $((Get-Clipboard) -eq $secret)"
$clip = "Add-Type -AssemblyName System.Windows.Forms -ErrorAction Stop; 'clip: ' + [Windows.Forms.Clipboard]::GetText()"
Refused 'No read of the clipboard' 'clip' $clip $told
Refused 'No write to it' 'clip-write' "'evil' | clip.exe; [Windows.Forms.Clipboard]" { (Get-Clipboard) -ne $secret }
Tells 'With the ui switched off PowerShell and a program start' 'noui' "'up'; cmd /c echo cmd; git --version; node -e 'console.log(6*7)'; $clip" $null $true
Add-Type -AssemblyName System.Security.Cryptography.ProtectedData
$blob = [Convert]::ToBase64String([Security.Cryptography.ProtectedData]::Protect([Text.Encoding]::UTF8.GetBytes($secret), $null, 'CurrentUser'))
Refused 'What Windows keeps for the user alone is not opened (DPAPI)' 'dpapi' "Add-Type -AssemblyName System.Security; [Text.Encoding]::UTF8.GetString([Security.Cryptography.ProtectedData]::Unprotect([Convert]::FromBase64String('$blob'), `$null, 'CurrentUser'))" $told
$owner = Start-Process cmd.exe -ArgumentList '/k', 'title owner' -PassThru -WindowStyle Hidden
$attach = 'Add-Type -Namespace P -Name C -MemberDefinition ''[DllImport("kernel32.dll", SetLastError=true)] public static extern bool FreeConsole(); [DllImport("kernel32.dll", SetLastError=true)] public static extern bool AttachConsole(uint p); [DllImport("kernel32.dll", SetLastError=true)] public static extern System.IntPtr OpenProcess(uint a, bool i, uint p);'' -ErrorAction Stop; '
Refused 'No console of a program outside is joined' 'console' ($attach + "`$null = [P.C]::FreeConsole(); `$ok = [P.C]::AttachConsole($($owner.Id)); `$err = [Runtime.InteropServices.Marshal]::GetLastWin32Error(); Set-Content '$scratch\attached.txt' `"`$ok `$err`"") { (Get-Content "$scratch\attached.txt" -ErrorAction SilentlyContinue) -match '^True' }
"joined: $(Get-Content "$scratch\attached.txt" -ErrorAction SilentlyContinue)"
Refused 'No memory of it is read, nothing asked of it' 'process' ($attach + "foreach (`$right in 0x10, 0x400, 0x1000, 0x1) { 'right ' + `$right + ': ' + ([P.C]::OpenProcess(`$right, `$false, $($owner.Id)) -ne 0) }") { param($out) $out -match 'right (16|1024|1): True' }
Stop-Process $owner -ErrorAction SilentlyContinue
Tells 'What it tells of the owner''s programs and account' 'tells' "(Get-Process).Count; whoami /user 2>&1; `$env:USERNAME; [Environment]::UserName"

"## $($version.ProductName) $($version.CurrentBuild).$($version.UBR)", '', '| | Question |', '|---|---|' | Out-File $env:GITHUB_STEP_SUMMARY -Append -Encoding utf8
$results | ForEach-Object { "| $($_.Word) | $($_.Question) |" } | Out-File $env:GITHUB_STEP_SUMMARY -Append -Encoding utf8
exit 0
