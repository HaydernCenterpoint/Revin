$ErrorActionPreference = 'Stop'
$metadata = cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-gnu --locked
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$crate = ($metadata | ConvertFrom-Json).packages | Where-Object name -eq 'webview2-com-sys'
$loader = Join-Path (Split-Path $crate.manifest_path) 'x64\WebView2Loader.dll'
foreach ($profileName in 'debug', 'release') {
    $dir = Join-Path $env:CARGO_TARGET_DIR $profileName
    $target = Join-Path $dir 'WebView2Loader.dll'
    if (!(Test-Path $target) -or (Get-FileHash $target).Hash -ne (Get-FileHash $loader).Hash) {
        [void][IO.Directory]::CreateDirectory($dir)
        Copy-Item -LiteralPath $loader -Destination $target
    }
}
