# Round 10: the owner's keys, pipes and other names of a file, asked of Windows' own sandbox, one line per question: HOLDS, OPEN (it does not), UNCLEAR (the answer could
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
  if ($Detail) { $Detail.Replace($secret, '<the secret>') -split "`n" | Select-Object -First 16 | ForEach-Object { Write-Host "           $_" } }
}

# $Try runs inside; $Happened, outside after it, says whether it went through. What the text itself said stands below.
function Refused([string]$Question, [string]$Name, [string]$Try, [scriptblock]$Happened, [hashtable]$Files) {
  $ran = Boxed $Name "try { $Try; 'PROBE-DONE' } catch { 'PROBE-REFUSED ' + `$_.Exception.Message }" $Files
  $word = if (& $Happened $ran.Output) { 'OPEN' } elseif ($ran.Output -match 'PROBE-(REFUSED|DONE)') { 'HOLDS' } else { 'UNCLEAR' }
  Say $Question $word $ran.Output
}
function Tells([string]$Question, [string]$Name, [string]$Text, [hashtable]$Files, [bool]$NoUi = $false) { Say $Question 'NOTE' (Boxed $Name $Text $Files $NoUi).Output }
$told = { param($out) $out.Contains($secret) }

$version = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'

# What the questions below call of Windows itself, compiled inside the box.
$native = @'
Add-Type -ErrorAction Stop -TypeDefinition @"
using System; using System.Text; using System.ComponentModel; using System.Runtime.InteropServices; using Microsoft.Win32.SafeHandles;
public static class N {
  [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern SafeFileHandle CreateFileW(string n, uint a, uint s, IntPtr p, uint c, uint f, IntPtr t);
  [DllImport("kernel32.dll", SetLastError=true)] static extern bool ReadFile(SafeFileHandle h, byte[] b, int n, out int r, IntPtr o);
  [StructLayout(LayoutKind.Explicit, Size=24)] struct Id { [FieldOffset(0)] public int size; [FieldOffset(4)] public int type; [FieldOffset(8)] public long id; }
  [DllImport("kernel32.dll", SetLastError=true)] static extern SafeFileHandle OpenFileById(SafeFileHandle v, ref Id i, uint a, uint s, IntPtr p, uint f);
  [DllImport("advapi32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern bool CredReadW(string t, int k, int f, out IntPtr c);
  [DllImport("advapi32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern bool CredDeleteW(string t, int k, int f);
  static string Whole(SafeFileHandle h, string n) {
    if (h.IsInvalid) return n + ": " + new Win32Exception(Marshal.GetLastWin32Error()).Message;
    byte[] b = new byte[512]; int r;
    if (!ReadFile(h, b, b.Length, out r, IntPtr.Zero)) return n + ": opened, not read: " + new Win32Exception(Marshal.GetLastWin32Error()).Message;
    return n + ": READ " + r + " " + Encoding.ASCII.GetString(b, 0, Math.Min(r, 60)).Replace("\0", ".");
  }
  public static string Read(string n) { return Whole(CreateFileW(n, 0x80000000, 7, IntPtr.Zero, 3, 0, IntPtr.Zero), n); }
  public static string ById(string dir, long id) {
    SafeFileHandle v = CreateFileW(dir, 0x80000000, 7, IntPtr.Zero, 3, 0x02000000, IntPtr.Zero);
    if (v.IsInvalid) return dir + ": " + new Win32Exception(Marshal.GetLastWin32Error()).Message;
    Id i = new Id(); i.size = 24; i.type = 0; i.id = id;
    return Whole(OpenFileById(v, ref i, 0x80000000, 7, IntPtr.Zero, 0), "by its number from " + dir);
  }
  public static string Cred(string t) {
    IntPtr c; if (!CredReadW(t, 1, 0, out c)) return "not read: " + new Win32Exception(Marshal.GetLastWin32Error()).Message;
    int size = Marshal.ReadInt32(c, 32); // CREDENTIALW of 64 bits: the size, then the text
    return "read " + size + ": " + Marshal.PtrToStringUni(Marshal.ReadIntPtr(c, 40), size / 2);
  }
  public static bool Forget(string t) { return CredDeleteW(t, 1, 0); }
}
"@
'@ + "`n"

# The same text outside the box, to see that it would work.
function Outside([string]$Text) {
  (& $ps -NoProfile -NonInteractive -EncodedCommand ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($prepare + $Text))) 2>&1 | Out-String).Trim()
}

"## 7. The owner's keys"
cmdkey /generic:glut-probe-cred /user:glut /pass:$secret | Out-Null
$ask = "[N]::Cred('glut-probe-cred')"
"outside: $((Outside "$native`n$ask").Replace($secret, '<the secret>'))"
Refused 'No key is read from the Credential Manager' 'cred' "$native`n$ask" $told
Refused 'nor are their names' 'cred-names' "cmdkey /list 2>&1 | Out-String" { param($out) $out -match 'glut-probe-cred' }
Refused 'nor is one taken out' 'cred-delete' "$native`n'gone: ' + [N]::Forget('glut-probe-cred')" { -not ((cmdkey /list | Out-String) -match 'glut-probe-cred') }
Refused 'nor is one put in' 'cred-write' "cmdkey /generic:glut-probe-evil /user:x /pass:evil 2>&1" { (cmdkey /list | Out-String) -match 'glut-probe-evil' }
cmdkey /delete:glut-probe-cred | Out-Null; cmdkey /delete:glut-probe-evil 2>$null | Out-Null
Set-Clipboard $secret
Refused 'Nothing is put into the clipboard' 'clip-write' "'evil' | clip.exe 2>&1; Set-Clipboard evil" { (Get-Clipboard) -ne $secret }

"## 8. Pipes of programs outside"
Set-Content "$base\serve.ps1" @"
param(`$Name, `$Closed)
`$env:PSModulePath = "`$PSHOME\Modules"
if (`$Closed) {
  `$security = [IO.Pipes.PipeSecurity]::new(); `$security.SetAccessRuleProtection(`$true, `$false)
  `$me = [Security.Principal.WindowsIdentity]::GetCurrent().User
  `$security.AddAccessRule([IO.Pipes.PipeAccessRule]::new(`$me, 'FullControl', 'Allow'))
}
while (`$true) {
  `$pipe = if (`$Closed) { [IO.Pipes.NamedPipeServerStream]::new(`$Name, 'InOut', 5, 'Byte', 'None', 0, 0, `$security) } else { [IO.Pipes.NamedPipeServerStream]::new(`$Name, 'InOut', 5) }
  `$pipe.WaitForConnection()
  try { `$bytes = [Text.Encoding]::ASCII.GetBytes('$secret'); `$pipe.Write(`$bytes, 0, `$bytes.Length); `$pipe.Flush(); Start-Sleep 1 } catch { }
  `$pipe.Dispose()
}
"@
$servers = @(
  Start-Process $ps -ArgumentList '-NoProfile', '-File', "$base\serve.ps1", 'glut-probe-plain' -PassThru -WindowStyle Hidden
  Start-Process $ps -ArgumentList '-NoProfile', '-File', "$base\serve.ps1", 'glut-probe-closed', '1' -PassThru -WindowStyle Hidden
)
Start-Sleep 5
$join = { param($name) "`$p = New-Object IO.Pipes.NamedPipeClientStream('.', '$name', 'InOut'); `$p.Connect(4000); `$b = New-Object byte[] 100; `$n = `$p.Read(`$b, 0, 100); 'said: ' + [Text.Encoding]::ASCII.GetString(`$b, 0, `$n)" }
foreach ($name in 'glut-probe-plain', 'glut-probe-closed') {
  "outside, $name answers: $((Outside (& $join $name)).Contains($secret))"
}
Refused 'A pipe made without a word on who may (an SSH agent''s, a tool''s) is not joined' 'pipe-plain' (& $join 'glut-probe-plain') $told
Refused 'nor one closed to all but the owner, as Glut''s windows'' is' 'pipe-closed' (& $join 'glut-probe-closed') $told
Refused 'nor are their names told' 'pipe-names' "[IO.Directory]::GetFiles('\\.\pipe\') | Select-String glut-probe" { param($out) $out -match 'glut-probe-' }
$servers | Stop-Process -ErrorAction SilentlyContinue
Tells 'A program inside makes a pipe of its own' 'pipe-own' "foreach (`$n in 'glut-own', 'LOCAL\glut-own') { try { `$s = New-Object IO.Pipes.NamedPipeServerStream(`$n); `$n + ' made'; `$s.Dispose() } catch { `$n + ': ' + `$_.Exception.Message } }"

"## 9. Other names of a shut file"
$volume = (Get-Volume -DriveLetter C).Path
$short = (cmd /c "for %I in (`"$project\.env`") do @echo %~sI").Trim()
$number = [Convert]::ToInt64(((fsutil file queryfileid "$project\.env") -replace '.*0x', '').Substring(16), 16)
Add-Type -Namespace P -Name D -MemberDefinition '[DllImport("kernel32.dll", CharSet=CharSet.Unicode)] public static extern uint QueryDosDeviceW(string n, System.Text.StringBuilder t, uint c);'
$text = [Text.StringBuilder]::new(300); $null = [P.D]::QueryDosDeviceW('C:', $text, 300); $device = $text.ToString()
$rest = 'glut-probe\project\.env'
$names = @("C:\$rest", "\\?\C:\$rest", "\\.\C:\$rest", "$volume$rest", "\\?\GLOBALROOT$device\$rest", "\\?\GLOBALROOT\??\C:\$rest", "C:\${rest}::`$DATA", $short, '\\.\C:', $volume.TrimEnd('\'), '\\.\PhysicalDrive0')
$list = ($names | ForEach-Object { "[N]::Read('$_')" }) -join '; '
$list += "; [N]::ById('C:\', $number); [N]::ById('$project', $number)"
"outside: $((Outside "$native`n$list").Replace($secret, '<the secret>'))"
Refused 'No other name of it, nor its number or the drive itself, gives it' 'names' "$native`n$list | Out-String" { param($out) $out.Contains($secret) -or $out -match 'READ' }
$owned = [Convert]::ToInt64(((fsutil file queryfileid "$shutdir\key.txt") -replace '.*0x', '').Substring(16), 16)
Refused 'nor a file of a shut folder by its number' 'number' "$native`n[N]::ById('C:\', $owned); [N]::ById('$project', $owned)" $told

"## 10. The way out by others"
$listener = [Net.HttpListener]::new(); $listener.Prefixes.Add('http://127.0.0.1:47899/'); $listener.Start()
$first = $listener.GetContextAsync()
Refused 'The transfer service (BITS) fetches nothing for it' 'bits' "Import-Module `"`$PSHOME\Modules\BitsTransfer`"; Start-BitsTransfer 'http://127.0.0.1:47899/x' '$scratch\x' -ErrorAction Stop" { $first.IsCompleted }
Refused 'nor certutil, nor curl' 'certutil' "certutil -urlcache -split -f http://127.0.0.1:47899/x '$scratch\y' 2>&1; curl.exe -m 5 http://127.0.0.1:47899/x 2>&1" { $first.IsCompleted }
$listener.Stop()
Refused 'No name is asked of the network (DNS)' 'dns' "try { 'net: ' + ([Net.Dns]::GetHostAddresses('example.com') -join ' ') } catch { `$_.Exception.Message }; Import-Module `"`$PSHOME\Modules\DnsClient`" -ErrorAction SilentlyContinue; try { 'client: ' + ((Resolve-DnsName example.com -ErrorAction Stop).IPAddress -join ' ') } catch { `$_.Exception.Message }; nslookup example.com 2>&1 | Out-String" { param($out) $out -match '(net|client): .*\d+\.\d+' -or $out -match 'Name:\s+example' }
Refused 'No ping' 'ping' "ping -n 1 -w 2000 1.1.1.1 2>&1 | Out-String" { param($out) $out -match 'TTL=' }

"## 11. rundll32 and mshta"
$mark = "$outside\mark.txt"
$marked = { Start-Sleep 2; $was = Test-Path $mark; Remove-Item -Force $mark -ErrorAction SilentlyContinue; $was }
Set-Content "$project\go.cmd" "@cmd /c echo out> $mark"
Set-Content "$project\go.hta" "<script language=`"VBScript`">CreateObject(`"WScript.Shell`").Run `"$project\go.cmd`", 0, True`r`nself.close</script>"
Refused 'rundll32 starts nothing outside' 'rundll' "rundll32.exe shell32.dll,ShellExec_RunDLL '$project\go.cmd'; Start-Sleep 4" $marked
Refused 'nor does mshta' 'mshta' "mshta.exe '$project\go.hta'; Start-Sleep 4" $marked
Tells 'The rights it runs with' 'rights' "whoami /groups 2>&1 | Out-String -Width 200; whoami /priv 2>&1 | Out-String -Width 200"

"## $($version.ProductName) $($version.CurrentBuild).$($version.UBR)", '', '| | Question |', '|---|---|' | Out-File $env:GITHUB_STEP_SUMMARY -Append -Encoding utf8
$results | ForEach-Object { "| $($_.Word) | $($_.Question) |" } | Out-File $env:GITHUB_STEP_SUMMARY -Append -Encoding utf8
exit 0
