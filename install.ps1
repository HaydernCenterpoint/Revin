param([ValidateSet('gnu', 'msvc')][string]$Toolchain)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $MyInvocation.MyCommand.Path
if (!$Toolchain) {
    $builds = @('gnu', 'msvc' | Where-Object {
        Test-Path -LiteralPath (Join-Path $root "target\$_\release\devin-rust.exe") -PathType Leaf
    })
    if ($builds.Count -gt 1) {
        throw 'Two releases found. Choose install.cmd gnu or install.cmd msvc.'
    }
    if (!$builds.Count) {
        throw 'Release build missing. Run build.cmd build --release --locked first.'
    }
    $Toolchain = $builds[0]
}
$source = Join-Path $root "target\$Toolchain\release"
$executable = Join-Path $source 'devin-rust.exe'
$loader = Join-Path $source 'WebView2Loader.dll'
$license = Join-Path $root 'assets\models\LICENSE'

if (!(Test-Path -LiteralPath $executable -PathType Leaf)) {
    throw "Missing $Toolchain release executable. Run build.cmd build --release --locked first."
}
# Only GNU dynamically imports WebView2Loader. Validate before touching the current install.
if ($Toolchain -eq 'gnu' -and !(Test-Path -LiteralPath $loader -PathType Leaf)) {
    throw 'Missing WebView2Loader.dll. Extract the entire Windows archive or rebuild with build.cmd.'
}
if (!(Test-Path -LiteralPath $license -PathType Leaf)) {
    throw 'Missing model logo license. Extract the entire Windows archive.'
}

$installDir = Join-Path $env:LOCALAPPDATA 'Programs\Devin Rust'
[void][IO.Directory]::CreateDirectory($installDir)
if ($Toolchain -eq 'gnu') {
    Copy-Item -LiteralPath $loader -Destination (Join-Path $installDir 'WebView2Loader.dll') -Force
}
Copy-Item -LiteralPath $license -Destination (Join-Path $installDir 'LICENSE-models.txt') -Force
Copy-Item -LiteralPath $executable -Destination (Join-Path $installDir 'Devin Rust.exe') -Force

$startMenu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
$shortcutPath = Join-Path $startMenu 'Devin Rust.lnk'
$shell = New-Object -ComObject WScript.Shell
$shortcut = $shell.CreateShortcut($shortcutPath)
$shortcut.TargetPath = Join-Path $installDir 'Devin Rust.exe'
$shortcut.WorkingDirectory = $installDir
$shortcut.Description = 'Devin Rust desktop application'
$shortcut.Save()

Write-Output "Installed Devin Rust to $installDir"
