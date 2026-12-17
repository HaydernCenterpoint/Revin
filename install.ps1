$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$source = Join-Path $root 'target\gnu\release'
$executable = Join-Path $source 'devin-rust.exe'
$loader = Join-Path $source 'WebView2Loader.dll'

if (!(Test-Path $executable)) {
    throw 'Release build missing. Run build.cmd build --release --locked first.'
}

$installDir = Join-Path $env:LOCALAPPDATA 'Programs\Devin Rust'
[void][IO.Directory]::CreateDirectory($installDir)
Copy-Item -LiteralPath $executable -Destination (Join-Path $installDir 'Devin Rust.exe') -Force
# GNU builds stage a companion DLL. MSVC links the loader statically.
if (Test-Path -LiteralPath $loader) {
    Copy-Item -LiteralPath $loader -Destination (Join-Path $installDir 'WebView2Loader.dll') -Force
}

$startMenu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
$shortcutPath = Join-Path $startMenu 'Devin Rust.lnk'
$shell = New-Object -ComObject WScript.Shell
$shortcut = $shell.CreateShortcut($shortcutPath)
$shortcut.TargetPath = Join-Path $installDir 'Devin Rust.exe'
$shortcut.WorkingDirectory = $installDir
$shortcut.Description = 'Devin Rust desktop application'
$shortcut.Save()

Write-Output "Installed Devin Rust to $installDir"
