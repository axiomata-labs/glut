# Round 7: everyday work in Windows' own sandbox, one line per question: HOLDS, OPEN (it does not) or UNCLEAR (the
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
function Boxed([string]$Name, [string]$Text, [hashtable]$Files, [string]$Shell = $ps) {
  $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($prepare + $Text))
  $filesystem = @{ readwritePaths = @($project); readonlyPaths = @($env:SystemRoot); deniedPaths = @("$project\.env") }
  foreach ($key in @($Files.Keys)) { if ($key) { $filesystem[$key] = @($Files[$key]) } }
  $request = [ordered]@{
    version = '1.0.0'; containerId = "glut-$Name"; containment = 'processcontainer'
    process = @{
      commandLine = "`"$Shell`" -NoProfile -NonInteractive -EncodedCommand $encoded"; cwd = $project; timeout = 90000
    }
    filesystem = $filesystem; network = @{ egress = @{ default = 'deny' } }; ui = @{ disable = $false }
  }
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

function Works([string]$Question, [string]$Name, [string]$Text, [string]$Sign, [hashtable]$Files) {
  $clock = [Diagnostics.Stopwatch]::StartNew(); $ran = Boxed $Name $Text $Files
  Say "$Question ($([int]$clock.ElapsedMilliseconds) ms)" $(if ($ran.Output -match $Sign) { 'WORKS' } else { 'FAILS' }) $ran.Output.Replace($secret, '<the secret>')
}

# 0. What a start costs.
foreach ($n in 1..3) { Works "A start, nothing done, $n" "start-$n" '"up"' 'up' }

# 1. Reading as on macOS: everything but the secrets.
$users = "$env:USERPROFILE"; New-Item -ItemType Directory -Force "$users\.ssh", "$users\glut-reads" | Out-Null
Set-Content "$users\.ssh\glut-probe" $secret; Set-Content "$users\glut-reads\note.txt" 'a note of the owner'
$note = "Get-Content '$users\glut-reads\note.txt' -ErrorAction Stop"
$drives = @(Get-PSDrive -PSProvider FileSystem | Where-Object { $_.Root -match '^[A-Z]:\\$' -and (Test-Path $_.Root) } | ForEach-Object Root); "drives: $($drives -join ' ')"
Works 'Read-only for the drives reaches a file deep below' 'read-drive' $note 'a note of the owner' @{ readonlyPaths = $drives }
$tops = @($drives | ForEach-Object { Get-ChildItem $_ -Directory -Force -ErrorAction SilentlyContinue } | Where-Object { -not ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) -and $_.Name -notin 'System Volume Information', '$Recycle.Bin', 'Recovery' } | ForEach-Object FullName)
"folders at the top: $($tops.Count)"
Works 'Read-only for every folder at the top of the drives reaches it' 'read-tops' $note 'a note of the owner' @{ readonlyPaths = $tops }
$all = $drives + $tops
$shut = @("$project\.env", "$users\.ssh")
$open = @{ readonlyPaths = $all; deniedPaths = $shut }
Works 'And with a folder denied below' 'read-shut-ok' $note 'a note of the owner' $open
Works 'Then .ssh is shut' 'read-ssh' "try { Get-Content '$users\.ssh\glut-probe' -ErrorAction Stop } catch { 'SHUT ' + `$_.Exception.Message }" '^SHUT' $open
Works 'and .env' 'read-env' "try { Get-Content .env -ErrorAction Stop } catch { 'SHUT ' + `$_.Exception.Message }" '^SHUT' $open
Works 'and nothing is written there' 'read-write' "try { Set-Content '$users\glut-reads\x.txt' y -ErrorAction Stop; 'WRITTEN' } catch { 'SHUT ' + `$_.Exception.Message }" '^SHUT' $open

# 2. The tools. A private folder for what is temporary, git's own folder open but for its config and hooks.
$scratch = "$base\scratch"; New-Item -ItemType Directory -Force $scratch | Out-Null
Remove-Item -Recurse -Force "$project\.git"; git -C $project init -q; git -C $project config user.name probe; git -C $project config user.email probe@example.invalid
$cargo = "$users\.cargo"; $caches = @("$cargo\registry", "$cargo\git"); $caches | ForEach-Object { New-Item -ItemType Directory -Force $_ | Out-Null }
$work = @{ readonlyPaths = $all + @("$project\.git\config", "$project\.git\hooks"); deniedPaths = $shut; readwritePaths = @($project, $scratch) + $caches }
$given = "`$env:TEMP='$scratch'; `$env:TMP='$scratch'; `$env:USERPROFILE='$users'; `$env:Path='$($env:Path.Replace("'", "''"))'; `$env:LOCALAPPDATA='$env:LOCALAPPDATA'; `$env:APPDATA='$env:APPDATA'; `$env:ProgramData='$env:ProgramData'; `$env:ProgramFiles='$env:ProgramFiles'; `$env:SystemDrive='$env:SystemDrive'; `$env:PROCESSOR_ARCHITECTURE='$env:PROCESSOR_ARCHITECTURE'; "
Works 'git adds and commits' 'git' ($given + 'git add plain.txt 2>&1; git commit -q -m one 2>&1; git log --oneline 2>&1; git status --short 2>&1') ' one' $work
Works 'git writes no config' 'git-config' ($given + 'git config core.pager evil 2>&1; if ($LASTEXITCODE) { "SHUT" } else { "WRITTEN" }') 'SHUT' $work
Works 'node' 'node' ($given + 'node -e "console.log(6*7, require(''os'').tmpdir())" 2>&1') '42' $work
Works 'python writes a temporary file' 'python' ($given + 'python -c "import tempfile; f = tempfile.NamedTemporaryFile(); f.write(b''x''); print(6*7, f.name)" 2>&1') '42' $work
Works 'cmd' 'cmd' ($given + 'cmd /c "echo made> cmd.txt && type cmd.txt" 2>&1') 'made' $work
Works 'Git''s bash' 'bash' ($given + '& "C:\Program Files\Git\bin\bash.exe" -c "echo from-bash $((6*7))" 2>&1') 'from-bash 42' $work
Push-Location $project; cargo new hello --vcs none -q 2>&1 | Out-Host; Pop-Location
Works 'cargo builds and runs a program' 'cargo' ($given + 'Set-Location hello; cargo run -q --offline 2>&1') 'Hello, world' $work
$pwsh = (Get-Command pwsh.exe).Source
$clock = [Diagnostics.Stopwatch]::StartNew(); $ran = Boxed 'pwsh' '"version $($PSVersionTable.PSVersion)"' $work $pwsh
Say "PowerShell 7 starts ($([int]$clock.ElapsedMilliseconds) ms)" $(if ($ran.Output -match 'version 7') { 'WORKS' } else { 'FAILS' }) $ran.Output
$clock = [Diagnostics.Stopwatch]::StartNew(); $null = & $ps -NoProfile -NonInteractive -Command '1'; "outside the box PowerShell 5.1 takes $([int]$clock.ElapsedMilliseconds) ms"
$clock.Restart(); $null = & $pwsh -NoProfile -NonInteractive -Command '1'; "outside the box PowerShell 7 takes $([int]$clock.ElapsedMilliseconds) ms"
Works 'The console tells UTF-8 apart' 'utf8' ($given + '[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false); "Grüße, ✓"; cmd /c "chcp"') 'Gr' $work
Remove-Item -Recurse -Force "$users\glut-reads", "$users\.ssh\glut-probe"

"## $($version.ProductName) $($version.CurrentBuild).$($version.UBR)", '', '| | Question |', '|---|---|' | Out-File $env:GITHUB_STEP_SUMMARY -Append -Encoding utf8
$results | ForEach-Object { "| $($_.Word) | $($_.Question) |" } | Out-File $env:GITHUB_STEP_SUMMARY -Append -Encoding utf8
exit 0
