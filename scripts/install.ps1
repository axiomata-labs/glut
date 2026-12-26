<#
Installs glut on Windows from a release: the program for this processor, checked against the release's SHA-256
checksums, into %LOCALAPPDATA%\Programs\Glut (no administrator needed). glut-ai.com serves this file, and every release
carries it beside its binaries:

  irm https://glut-ai.com/install.ps1 | iex
  & ([scriptblock]::Create((irm https://glut-ai.com/install.ps1))) -Window
  & ([scriptblock]::Create((irm https://glut-ai.com/install.ps1))) -Version 0.5.0 -To "$HOME\Tools"

It runs in Windows PowerShell 5.1, which every Windows has, and in PowerShell 7. All of it stands in one block that is
called at the end: a download that breaks off runs nothing.
#>
& {
  param(
    # Glut's window too, with an entry in the Start menu.
    [switch]$Window,
    # That release instead of the newest.
    [string]$Version = '',
    # The folder for the program.
    [string]$To = (Join-Path $env:LOCALAPPDATA 'Programs\Glut'),
    # A folder that holds the archives and SHA256SUMS already: nothing is downloaded.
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
  $releases = 'https://github.com/axiomata-labs/glut/releases'
  $base = if ($Version) { "$releases/download/v$Version" } else { "$releases/latest/download" }

  $work = Join-Path ([IO.Path]::GetTempPath()) ('glut-install-' + [guid]::NewGuid().ToString('N'))
  New-Item -ItemType Directory $work | Out-Null
  try {
    # Both are here and whole before either is put in place: the window and the terminal share what they keep.
    $names = @("glut-$target") + @(if ($Window) { "glut-window-$target" })
    $files = @('SHA256SUMS') + @($names | ForEach-Object { "$_.zip" })
    if ($From) {
      foreach ($file in $files) { Copy-Item -LiteralPath (Join-Path $From $file) $work }
    } else {
      # Windows PowerShell would offer older ones.
      $tls = [Net.ServicePointManager]::SecurityProtocol
      [Net.ServicePointManager]::SecurityProtocol = $tls -bor [Net.SecurityProtocolType]::Tls12
      Write-Host "glut: downloading $($names -join ', ')$(if ($Version) { " (v$Version)" })"
      foreach ($file in $files) {
        try { Invoke-WebRequest -UseBasicParsing "$base/$file" -OutFile (Join-Path $work $file) }
        catch { throw "install.ps1: could not download $base/${file}: $($_.Exception.Message)" }
      }
    }

    $programs = foreach ($name in $names) {
      $archive = "$name.zip"
      $expected = Get-Content (Join-Path $work 'SHA256SUMS') | ForEach-Object {
        $sum, $file = $_ -split '\s+\*?', 2
        if ($file -eq $archive) { $sum }
      } | Select-Object -First 1
      if (-not $expected) { throw "install.ps1: SHA256SUMS names no $archive" }
      $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $work $archive)).Hash
      if ($actual -ne $expected) {
        throw "install.ps1: checksum mismatch for ${archive}: expected $expected, got $actual"
      }
      Expand-Archive -LiteralPath (Join-Path $work $archive) $work
      $program = if ($name -eq "glut-$target") { "$name\glut.exe" } else { "$name\glut-gui.exe" }
      if (-not (Test-Path -LiteralPath (Join-Path $work $program) -PathType Leaf)) {
        throw "install.ps1: the archive holds no $program"
      }
      Join-Path $work $program
    }

    New-Item -ItemType Directory -Force $To | Out-Null
    $To = (Get-Item -LiteralPath $To).FullName
    # Programs an earlier update left because they still ran.
    'glut.old-*.exe', 'glut-gui.old-*.exe' | ForEach-Object { Get-ChildItem -LiteralPath $To -Filter $_ } |
      Remove-Item -Force -ErrorAction SilentlyContinue
    foreach ($program in $programs) {
      $installed = Join-Path $To (Split-Path -Leaf $program)
      # Windows writes over no program that runs, but renames it: a running glut goes on with its own.
      $old = $installed -replace '\.exe$', ".old-$([guid]::NewGuid().ToString('N')).exe"
      $had = Test-Path -LiteralPath $installed
      if ($had) { Move-Item -LiteralPath $installed $old }
      try { Copy-Item -LiteralPath $program $installed }
      catch {
        if ($had) { Move-Item -Force -LiteralPath $old $installed }
        throw
      }
      if ($had) { Remove-Item -Force -LiteralPath $old -ErrorAction SilentlyContinue }
    }
  } finally {
    Remove-Item -Recurse -Force -LiteralPath $work -ErrorAction SilentlyContinue
  }
  $installed = Join-Path $To 'glut.exe'
  $says = try { & $installed --version } catch { 'glut' }
  Write-Host "glut: installed $says to $installed"

  if ($Window) {
    # The entry carries the name the window gives the system: else the taskbar shows a pinned Glut and an open one as
    # two. Windows's own script object for links knows neither that name nor every letter a folder may have.
    $code = @'
using System;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;

public static class GlutLink {
  [ComImport, Guid("00021401-0000-0000-C000-000000000046")] class ShellLink { }

  [ComImport, Guid("000214F9-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
  interface IShellLinkW {
    void GetPath(IntPtr a, int b, IntPtr c, uint d);
    void GetIDList(out IntPtr a);
    void SetIDList(IntPtr a);
    void GetDescription(IntPtr a, int b);
    void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string a);
    void GetWorkingDirectory(IntPtr a, int b);
    void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string a);
    void GetArguments(IntPtr a, int b);
    void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string a);
    void GetHotkey(out short a);
    void SetHotkey(short a);
    void GetShowCmd(out int a);
    void SetShowCmd(int a);
    void GetIconLocation(IntPtr a, int b, out int c);
    void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string a, int b);
    void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string a, uint b);
    void Resolve(IntPtr a, uint b);
    void SetPath([MarshalAs(UnmanagedType.LPWStr)] string a);
  }

  [StructLayout(LayoutKind.Sequential)] struct Key { public Guid Format; public uint Id; }
  [StructLayout(LayoutKind.Sequential)]
  struct Value { public ushort Kind, A, B, C; public IntPtr Text, Rest; }

  [ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
  interface IPropertyStore {
    void GetCount(out uint a);
    void GetAt(uint a, out Key b);
    void GetValue(ref Key a, out Value b);
    void SetValue(ref Key a, ref Value b);
    void Commit();
  }

  public static void Write(string link, string program, string says, string name) {
    object made = new ShellLink();
    IShellLinkW shell = (IShellLinkW)made;
    shell.SetPath(program);
    shell.SetDescription(says);
    // PKEY_AppUserModel_ID, a text (VT_LPWSTR).
    Key key = new Key { Format = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), Id = 5 };
    Value value = new Value { Kind = 31, Text = Marshal.StringToCoTaskMemUni(name) };
    try {
      IPropertyStore store = (IPropertyStore)made;
      store.SetValue(ref key, ref value);
      store.Commit();
    } finally { Marshal.FreeCoTaskMem(value.Text); }
    ((IPersistFile)made).Save(link, true);
  }
}
'@
    $installed = Join-Path $To 'glut-gui.exe'
    Write-Host "glut: installed the window to $installed"
    try {
      if (-not ('GlutLink' -as [type])) { Add-Type -IgnoreWarnings -TypeDefinition $code }
      $menu = [Environment]::GetFolderPath('Programs', 'Create')
      [GlutLink]::Write((Join-Path $menu 'Glut.lnk'), $installed, 'Coding agent', 'com.glut-ai.glut-gui')
      Write-Host 'glut: it stands as Glut in the Start menu'
    } catch {
      # A machine that lets no script compile (AppLocker): the window is there all the same.
      Write-Host "glut: no entry in the Start menu ($($_.Exception.Message)); start it by its path"
    }
  }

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
  $least = @{ 26100 = 9550; 26200 = 9550; 26300 = 9550; 28000 = 3086 }[$build]
  if ($build -lt 26100 -or ($least -and $windows.UBR -lt $least)) {
    Write-Host "`nGlut's sandbox needs Windows 11 24H2 or later with the updates of September 2026."
    Write-Host "This is build $build.$($windows.UBR)."
    Write-Host 'Install the updates, or run Glut in WSL2: wsl --install, then in its Ubuntu terminal'
    Write-Host '  curl -fsSL https://glut-ai.com/install.sh | sh'
  }
} @args
