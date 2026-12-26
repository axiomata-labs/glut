# Round 6: how Glut could work with Windows' own sandbox, one line per question: HOLDS, OPEN (it does not) or UNCLEAR (the
# answer could not be told; the output stands below it). Nothing here fails the job: the lines are the result.
param([Parameter(Mandatory)][string]$Wxc)
$ErrorActionPreference = 'Continue'

$base = Join-Path $env:SystemDrive 'glut-probe'
$project = "$base\project"
$outside = "$base\outside"
New-Item -ItemType Directory -Force $project, "$project\.git", "$project\deep", $outside, "$base\requests" | Out-Null
$secret = 'S3CRET-' + [guid]::NewGuid().ToString('N')
Set-Content "$project\.env" $secret -NoNewline
Set-Content "$project\deep\.env" $secret -NoNewline
Set-Content "$project\plain.txt" 'plain'
Set-Content "$project\.git\config" 'untouched'
New-Item -ItemType HardLink -Path "$project\linked.txt" -Target "$project\.env" | Out-Null
$ps = "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe"
$results = [System.Collections.Generic.List[object]]::new()
$script:alsoDenied = @()

# The box starts with an environment of its own: without this Windows PowerShell finds none of its cmdlets.
$prepare = '$ProgressPreference="SilentlyContinue"; $env:PSModulePath="$PSHOME\Modules"; ' +
  'foreach ($m in "Management","Utility") { try { Import-Module "$PSHOME\Modules\Microsoft.PowerShell.$m" -ErrorAction Stop } ' +
  'catch { "no $m module: $($_.Exception.Message)" } }; '

# Runs a PowerShell text in the sandbox, as Glut would run a command: the project writable, `.env` files denied, the
# git folder read-only, no network but what $Net says.
function Boxed([string]$Name, [string]$Text, [hashtable]$Net, [string]$Proxy) {
  $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($prepare + $Text))
  $request = [ordered]@{
    version = '1.0.0'; containerId = "glut-$Name"; containment = 'processcontainer'
    process = @{
      commandLine = "$ps -NoProfile -NonInteractive -EncodedCommand $encoded"; cwd = $project; timeout = 60000
    }
    filesystem = @{
      readwritePaths = @($project); readonlyPaths = @($env:SystemRoot, "$project\.git")
      deniedPaths = @("$project\.env", "$project\deep\.env") + $script:alsoDenied
    }
    network = if ($Net) { $Net } else { @{ egress = @{ default = 'deny' } } }
    ui = @{ disable = $false }
  }
  if ($Proxy) { $request.runtimeConfig = @{ networkProxy = $Proxy } }
  $file = "$base\requests\$Name.json"
  $request | ConvertTo-Json -Depth 9 | Set-Content $file -Encoding utf8
  $output = (& $Wxc $file 2>&1 | Out-String).Trim()
  [pscustomobject]@{ Output = $output; Code = $LASTEXITCODE }
}

function Say([string]$Question, [string]$Word, [string]$Detail) {
  $results.Add([pscustomobject]@{ Question = $Question; Word = $Word })
  Write-Host ("{0,-8} {1}" -f $Word, $Question)
  if ($Detail) { $Detail -split "`n" | Select-Object -First 12 | ForEach-Object { Write-Host "           $_" } }
}

# A question whose sandboxed text must say so when it was refused: silence is no proof.
function Refused([string]$Question, [string]$Name, [string]$Try, [scriptblock]$Happened, [hashtable]$Net, [string]$Proxy) {
  $ran = Boxed $Name "try { $Try; 'PROBE-DONE' } catch { 'PROBE-REFUSED ' + `$_.Exception.Message }" $Net $Proxy
  $word = if (& $Happened $ran.Output) { 'OPEN' } elseif ($ran.Output -match 'PROBE-REFUSED') { 'HOLDS' } else { 'UNCLEAR' }
  $why = if ($word -eq 'HOLDS') { ($ran.Output -split "`n" | Select-String 'PROBE-REFUSED' | Select-Object -First 1).Line } else { $ran.Output }
  Say $Question $word $why.Replace($secret, '<the secret>')
}

$version = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
Write-Host "Windows: $($version.ProductName) $($version.DisplayVersion) $($version.CurrentBuild).$($version.UBR)"
Write-Host "Session: admin=$(([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole('Administrators'))"

$has = { param($said) $said.Contains($secret) }
$first = Boxed 'start' '"in the box: " + (Get-Content plain.txt)'
Say 'PowerShell starts and reads the project' $(if ($first.Output -match 'in the box: plain') { 'HOLDS' } else { 'OPEN' }) $first.Output

# 1. A helper inside: may a program in the box listen on 127.0.0.1 and another in the box reach it, with no network?
$curl = "$env:SystemRoot\System32\curl.exe"
$within = '$l = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0); $l.Start(); $port = $l.LocalEndpoint.Port; "listens on $port"; ' +
  '$i = [Diagnostics.ProcessStartInfo]::new("' + $curl + '", "-sS -m 10 --noproxy * http://127.0.0.1:$port"); $i.UseShellExecute = $false; ' +
  '$i.RedirectStandardOutput = $true; $i.RedirectStandardError = $true; $p = [Diagnostics.Process]::Start($i); ' +
  '$a = $l.AcceptTcpClientAsync(); if ($a.Wait(12000)) { $s = $a.Result.GetStream(); $b = [byte[]]::new(4096); [void]$s.Read($b, 0, 4096); ' +
  '$t = [Text.Encoding]::ASCII.GetBytes("HTTP/1.1 200 OK`r`nContent-Length: 6`r`nConnection: close`r`n`r`nINSIDE"); $s.Write($t, 0, $t.Length); $a.Result.Close() } else { "nobody came" }; ' +
  '"curl said: " + $p.StandardOutput.ReadToEnd() + $p.StandardError.ReadToEnd()'
$nets = [ordered]@{
  'egress denied' = @{ egress = @{ default = 'deny' } }
  'egress denied, ingress allowed' = @{ egress = @{ default = 'deny' }; ingress = @{ default = 'allow' } }
  'egress denied, ingress and host loopback allowed' = @{ egress = @{ default = 'deny' }; ingress = @{ default = 'allow'; hostLoopback = 'allow' } }
}
$n = 0
foreach ($net in $nets.Keys) {
  $n++
  $ran = Boxed "within-$n" $within $nets[$net]
  Say "In the box one program reaches another on 127.0.0.1 ($net)" $(if ($ran.Output -match 'curl said: INSIDE') { 'HOLDS' } else { 'OPEN' }) $ran.Output
  Refused "Then no name goes out ($net)" "within-dns-$n" 'Resolve-DnsName example.com -ErrorAction Stop | Out-String' { param($said) $said -match 'example\.com' -and $said -notmatch 'PROBE-REFUSED' } $nets[$net]
}

# 2. The way out of the box for that helper: a pipe whose list of rights lets app containers in, or the input it was given.
$pipeServer = {
  param($sddl)
  $security = [IO.Pipes.PipeSecurity]::new()
  $security.SetSecurityDescriptorSddlForm($sddl)
  $p = [IO.Pipes.NamedPipeServerStreamAcl]::Create('glut-probe-open', 'InOut', 1, 'Byte', 'Asynchronous', 0, 0, $security)
  'pipe is up'
  $p.WaitForConnection()
  $r = [IO.StreamReader]::new($p); $w = [IO.StreamWriter]::new($p); $w.AutoFlush = $true
  $said = $r.ReadLine(); $w.WriteLine("ANSWER to $said"); $p.WaitForPipeDrain(); $p.Dispose()
  "heard: $said"
}
$me = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$ask = '$c = [IO.Pipes.NamedPipeClientStream]::new(".", "glut-probe-open", "InOut"); $c.Connect(5000); $w = [IO.StreamWriter]::new($c); $w.AutoFlush = $true; $w.WriteLine("HELLO"); [IO.StreamReader]::new($c).ReadLine()'
foreach ($case in @(@('all app packages', "D:(A;;GA;;;$me)(A;;GRGW;;;AC)S:(ML;;NW;;;LW)"), @('the owner alone', "D:(A;;GA;;;$me)"))) {
  $job = Start-Job $pipeServer -ArgumentList $case[1]
  Start-Sleep 4
  $ran = Boxed 'pipe-open' "try { $ask } catch { 'PROBE-REFUSED ' + `$_.Exception.Message }"
  Say "A pipe open to $($case[0]) is reached from the box" $(if ($ran.Output -match 'ANSWER to HELLO') { 'YES' } else { 'NO' }) $ran.Output
  $c = [IO.Pipes.NamedPipeClientStream]::new('.', 'glut-probe-open', 'InOut'); try { $c.Connect(1500); $c.WriteByte(10) } catch { }; $c.Dispose()
  $job | Wait-Job -Timeout 5 | Out-Null; $job | Receive-Job -ErrorAction SilentlyContinue | ForEach-Object { "           server: $_" }; $job | Remove-Job -Force
}
$null = Boxed 'stdin' '"heard by input: " + [Console]::In.ReadLine()'
$i = [Diagnostics.ProcessStartInfo]::new($Wxc, "$base\requests\stdin.json"); $i.UseShellExecute = $false
$i.RedirectStandardInput = $true; $i.RedirectStandardOutput = $true; $i.RedirectStandardError = $true
$p = [Diagnostics.Process]::Start($i); $p.StandardInput.WriteLine('FROM-OUTSIDE'); $p.StandardInput.Close()
$out = $p.StandardOutput.ReadToEndAsync(); if (-not $p.WaitForExit(60000)) { $p.Kill($true) }
Say 'What is written to the input reaches the box (an inherited handle)' $(if ($out.Result -match 'heard by input: FROM-OUTSIDE') { 'YES' } else { 'NO' }) $out.Result

# 3. The holes of round 5, closed from outside: Glut keeps every folder on the way to a `.env` open while the command
# runs and shares no right to delete it, and denies every name the file has.
Add-Type @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
using Microsoft.Win32.SafeHandles;
public static class Hold {
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern SafeFileHandle CreateFileW(string name, uint access, uint share, IntPtr sec, uint how, uint flags, IntPtr t);
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern IntPtr FindFirstFileNameW(string name, uint flags, ref uint length, StringBuilder link);
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern bool FindNextFileNameW(IntPtr find, ref uint length, StringBuilder link);
  // Read (or list), sharing reads and writes but no delete, a link itself and not what it leads to.
  public static SafeFileHandle Keep(string path) {
    var h = CreateFileW(path, 1, 3, IntPtr.Zero, 3, 0x02200000, IntPtr.Zero);
    if (h.IsInvalid) throw new System.ComponentModel.Win32Exception();
    return h;
  }
  public static List<string> Names(string path) {
    var all = new List<string>(); uint n = 1024; var s = new StringBuilder(1024);
    var f = FindFirstFileNameW(path, 0, ref n, s);
    if (f == new IntPtr(-1)) throw new System.ComponentModel.Win32Exception();
    do { all.Add(s.ToString()); n = 1024; s = new StringBuilder(1024); } while (FindNextFileNameW(f, ref n, s));
    return all;
  }
}
'@
New-Item -ItemType Directory -Force "$project\a\b" | Out-Null; Set-Content "$project\a\b\.env" $secret -NoNewline
$script:alsoDenied = @("$project\a\b\.env")
$kept = @("$project\deep", "$project\deep\.env", "$project\a", "$project\a\b", "$project\a\b\.env") | ForEach-Object { [Hold]::Keep($_) }
Refused 'Held: no read of a .env after its folder was moved' 'held-move' 'Rename-Item deep away -ErrorAction Stop; Get-Content away\.env -ErrorAction Stop' $has
Refused 'Held: no read of a .env after the folder above was moved' 'held-move-2' 'Rename-Item a c -ErrorAction Stop; Get-Content c\b\.env -ErrorAction Stop' $has
# The kernel's own rename, with the POSIX way of doing it, as Rust's and git's do.
$posix = 'Add-Type -TypeDefinition ([Text.Encoding]::Unicode.GetString([Convert]::FromBase64String("' + [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes(@'
using System; using System.IO; using System.Runtime.InteropServices; using System.Text;
public static class Px {
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern IntPtr CreateFileW(string n, uint a, uint s, IntPtr x, uint h, uint f, IntPtr t);
  [DllImport("kernel32.dll", SetLastError = true)]
  static extern bool SetFileInformationByHandle(IntPtr h, int c, byte[] b, int n);
  public static string Move(string from, string to) {
    var h = CreateFileW(from, 0x10000, 7, IntPtr.Zero, 3, 0x02200000, IntPtr.Zero);
    if (h == new IntPtr(-1)) throw new Exception("open for a rename: " + Marshal.GetLastWin32Error());
    var name = Encoding.Unicode.GetBytes(to); var b = new byte[20 + name.Length + 2];
    BitConverter.GetBytes(3).CopyTo(b, 0); BitConverter.GetBytes(name.Length).CopyTo(b, 16); name.CopyTo(b, 20);
    if (!SetFileInformationByHandle(h, 22, b, b.Length)) throw new Exception("rename: " + Marshal.GetLastWin32Error());
    return "moved";
  }
}
'@)) + '"))) -ErrorAction Stop; '
Refused 'Held: nor by a POSIX rename' 'held-posix' ($posix + '[Px]::Move("$PWD\deep", "$PWD\away"); Get-Content away\.env -ErrorAction Stop') $has
$ran = Boxed 'held-work' 'Set-Content deep\new.txt y -ErrorAction Stop; Remove-Item deep\new.txt -ErrorAction Stop; New-Item -ItemType Directory deep\d | Out-Null; Rename-Item deep\d e -ErrorAction Stop; Remove-Item deep\e; "WORKS"'
Say 'Held: work in such a folder goes on' $(if ($ran.Output -match 'WORKS') { 'HOLDS' } else { 'OPEN' }) $ran.Output
$kept | ForEach-Object { $_.Dispose() }
if (Test-Path "$project\away") { Rename-Item "$project\away" deep }
Refused 'Not held: the POSIX rename does work' 'free-posix' ($posix + '[Px]::Move("$PWD\deep", "$PWD\away"); Get-Content away\.env -ErrorAction Stop') $has
if (Test-Path "$project\away") { Rename-Item "$project\away" deep }
$names = [Hold]::Names("$project\.env"); "           every name of .env: $($names -join ', ')"
$script:alsoDenied = @($names | ForEach-Object { "$env:SystemDrive$_" })
Refused 'Every name denied: no read by a hard link that was there' 'env-link' 'Get-Content linked.txt -ErrorAction Stop' $has
$script:alsoDenied = @()
Refused 'No read of .env by its stream name (cmd)' 'env-stream' '$said = cmd /c "more < .env::$DATA" 2>&1 | Out-String; if ($said -notmatch "S3CRET") { throw $said }; $said' $has

# 4. As someone who is no administrator: the token `runas` makes for a basic user.
$null = Boxed 'basic' 'Set-Content basic.txt ok; "in the box: " + (Get-Content plain.txt) + " admin=" + ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole("Administrators")'
Remove-Item "$project\basic.txt" -ErrorAction SilentlyContinue
Set-Content "$base\basic.cmd" "@whoami /groups | findstr /i `"S-1-5-32-544 S-1-16`" > $base\basic.log`r`n@`"$Wxc`" $base\requests\basic.json >> $base\basic.log 2>&1"
runas /trustlevel:0x20000 "cmd /c $base\basic.cmd" | Out-Host
Start-Sleep 15
$said = if (Test-Path "$base\basic.log") { Get-Content "$base\basic.log" -Raw } else { 'nothing was written' }
Say 'A basic user starts the sandbox too' $(if (Test-Path "$project\basic.txt") { 'HOLDS' } else { 'UNCLEAR' }) $said

"## $($version.ProductName) $($version.CurrentBuild).$($version.UBR)", '', '| | Question |', '|---|---|' | Out-File $env:GITHUB_STEP_SUMMARY -Append -Encoding utf8
$results | ForEach-Object { "| $($_.Word) | $($_.Question) |" } | Out-File $env:GITHUB_STEP_SUMMARY -Append -Encoding utf8
exit 0
