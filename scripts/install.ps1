<#
Installs glut on Windows from a release: the program for this processor, checked against the release's SHA-256
checksums, into %LOCALAPPDATA%\Programs\Glut (no administrator needed). glut-ai.com serves this file, and every release
carries it beside its binaries:

  irm https://glut-ai.com/install.ps1 | iex
  & ([scriptblock]::Create((irm https://glut-ai.com/install.ps1))) -Version 0.5.0 -To "$HOME\Tools"

It runs in Windows PowerShell 5.1, which every Windows has, and in PowerShell 7. All of it stands in one block that is
called at the end: a download that breaks off runs nothing.
#>
& {
  param(
    # That release instead of the newest.
    [string]$Version = '',
    # The folder for the program.
    [string]$To = (Join-Path $env:LOCALAPPDATA 'Programs\Glut'),
    # A folder that holds the archive and SHA256SUMS already: nothing is downloaded.
    [string]$From = '',
    # Leaves your PATH as it is.
    [switch]$NoPath
  )
  # Its own settings, not the session's: `iex` runs this in the caller's.
  $ErrorActionPreference = 'Stop'
  $ProgressPreference = 'SilentlyContinue'
  Set-StrictMode -Version 2

  $Version = $Version -replace '^v', ''
  # A version is digits and dots (and a pre-release tail): it goes into an address.
  if ($Version -and $Version -notmatch '^[0-9][0-9A-Za-z.+-]*$') { throw "install.ps1: not a version: $Version" }

  # The machine's own word: a program that runs emulated is told of another processor.
  $system = Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment'
  $machine = $system.PROCESSOR_ARCHITECTURE
  $target = switch ($machine) {
    'AMD64' { 'x86_64-pc-windows-msvc' }
    'ARM64' { 'aarch64-pc-windows-msvc' }
    default { throw "install.ps1: no prebuilt glut for $machine; build it with: cargo install glut-tui" }
  }
  $archive = "glut-$target.zip"
  $releases = 'https://github.com/axiomata-labs/glut/releases'
  $base = if ($Version) { "$releases/download/v$Version" } else { "$releases/latest/download" }

  $work = Join-Path ([IO.Path]::GetTempPath()) ('glut-install-' + [guid]::NewGuid().ToString('N'))
  New-Item -ItemType Directory $work | Out-Null
  try {
    if ($From) {
      foreach ($name in $archive, 'SHA256SUMS') { Copy-Item -LiteralPath (Join-Path $From $name) $work }
    } else {
      # Windows PowerShell would offer older ones.
      $tls = [Net.ServicePointManager]::SecurityProtocol
      [Net.ServicePointManager]::SecurityProtocol = $tls -bor [Net.SecurityProtocolType]::Tls12
      Write-Host "glut: downloading $archive$(if ($Version) { " (v$Version)" })"
      foreach ($name in $archive, 'SHA256SUMS') {
        try { Invoke-WebRequest -UseBasicParsing "$base/$name" -OutFile (Join-Path $work $name) }
        catch { throw "install.ps1: could not download $base/${name}: $($_.Exception.Message)" }
      }
    }

    $expected = Get-Content (Join-Path $work 'SHA256SUMS') | ForEach-Object {
      $sum, $name = $_ -split '\s+\*?', 2
      if ($name -eq $archive) { $sum }
    } | Select-Object -First 1
    if (-not $expected) { throw "install.ps1: SHA256SUMS names no $archive" }
    $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $work $archive)).Hash
    if ($actual -ne $expected) {
      throw "install.ps1: checksum mismatch for ${archive}: expected $expected, got $actual"
    }

    Expand-Archive -LiteralPath (Join-Path $work $archive) $work
    $program = Join-Path $work "glut-$target\glut.exe"
    if (-not (Test-Path -LiteralPath $program -PathType Leaf)) {
      throw "install.ps1: the archive holds no glut-$target\glut.exe"
    }

    New-Item -ItemType Directory -Force $To | Out-Null
    $To = (Get-Item -LiteralPath $To).FullName
    $installed = Join-Path $To 'glut.exe'
    # Programs an earlier update left because they still ran.
    Get-ChildItem -LiteralPath $To -Filter 'glut.old-*.exe' | Remove-Item -Force -ErrorAction SilentlyContinue
    # Windows writes over no program that runs, but renames it: a running glut goes on with its own.
    $old = Join-Path $To ('glut.old-' + [guid]::NewGuid().ToString('N') + '.exe')
    $had = Test-Path -LiteralPath $installed
    if ($had) { Move-Item -LiteralPath $installed $old }
    try { Copy-Item -LiteralPath $program $installed }
    catch {
      if ($had) { Move-Item -Force -LiteralPath $old $installed }
      throw
    }
    if ($had) { Remove-Item -Force -LiteralPath $old -ErrorAction SilentlyContinue }
  } finally {
    Remove-Item -Recurse -Force -LiteralPath $work -ErrorAction SilentlyContinue
  }
  $says = try { & $installed --version } catch { 'glut' }
  Write-Host "glut: installed $says to $installed"

  $onPath = {
    param($path)
    @("$path" -split ';' | ForEach-Object { $_.Trim().TrimEnd('\') }) -contains $To.TrimEnd('\')
  }
  if (-not (& $onPath $env:Path)) {
    if ($NoPath) {
      Write-Host "`n$To is not on your PATH."
    } else {
      # Read and written as it stands, `%NAMES%` unexpanded and of the same kind: PowerShell's own way would write the
      # expanded text back for good.
      $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
      try {
        $was = [string]$key.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
        if (-not (& $onPath $was)) {
          $kind = if ($was) { $key.GetValueKind('Path') } else { 'ExpandString' }
          $key.SetValue('Path', (@($was.TrimEnd(';'), $To) | Where-Object { $_ }) -join ';', $kind)
          # Setting any variable this way tells the running programs, Explorer among them, to read them all anew.
          [Environment]::SetEnvironmentVariable('GLUT_INSTALL_TOLD', $null, 'User')
        }
      } finally { $key.Dispose() }
      $env:Path = "$env:Path;$To"
      Write-Host "glut: added $To to your PATH; terminals that are open already need to be opened anew."
    }
  }

  # The system's own sandbox came with these builds; without it Glut runs no command unasked.
  $windows = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
  $build = [int]$windows.CurrentBuild
  if ($build -lt 26100 -or ($build -in 26100, 26200 -and $windows.UBR -lt 9278)) {
    Write-Host "`nGlut's sandbox needs Windows 11 24H2 or later with the updates of September 2026."
    Write-Host "This is build $build.$($windows.UBR)."
    Write-Host 'Install the updates, or run Glut in WSL2: wsl --install, then in its Ubuntu terminal'
    Write-Host '  curl -fsSL https://glut-ai.com/install.sh | sh'
  }
} @args
