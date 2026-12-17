@echo off
setlocal DisableDelayedExpansion
set "toolchain=%~1"
if defined toolchain goto validate
if exist "%~dp0target\gnu\release\devin-rust.exe" set "toolchain=gnu"
if not exist "%~dp0target\msvc\release\devin-rust.exe" goto validate
if defined toolchain (
    echo Two releases found. Choose install.cmd gnu or install.cmd msvc. 1>&2
    exit /b 1
)
set "toolchain=msvc"

:validate
if not defined toolchain goto missing
if /i not "%toolchain%"=="gnu" if /i not "%toolchain%"=="msvc" (
    echo Usage: install.cmd [gnu or msvc] 1>&2
    exit /b 1
)

set "source=%~dp0target\%toolchain%\release"
set "destination=%LOCALAPPDATA%\Programs\Devin Rust"
if not exist "%source%\devin-rust.exe" goto missing
if /i "%toolchain%"=="gnu" if not exist "%source%\WebView2Loader.dll" (
    echo Missing WebView2Loader.dll. Extract the entire Windows archive or rebuild with build.cmd. 1>&2
    exit /b 1
)
if not exist "%~dp0assets\models\LICENSE" (
    echo Missing model logo license. Extract the entire Windows archive. 1>&2
    exit /b 1
)

if not exist "%destination%\" (
    mkdir "%destination%" || exit /b 1
)
if /i "%toolchain%"=="gnu" (
    copy /y "%source%\WebView2Loader.dll" "%destination%\" >nul || exit /b 1
)
copy /y "%~dp0assets\models\LICENSE" "%destination%\LICENSE-models.txt" >nul || exit /b 1
copy /y "%source%\devin-rust.exe" "%destination%\Devin Rust.exe" >nul || exit /b 1

rem Use the Windows shell to create a current-user Start menu shortcut.
powershell.exe -NoProfile -NonInteractive -Command ^
    "$ErrorActionPreference = 'Stop';" ^
    "$menu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs';" ^
    "$link = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $menu 'Devin Rust.lnk'));" ^
    "$link.TargetPath = Join-Path $env:destination 'Devin Rust.exe';" ^
    "$link.WorkingDirectory = $env:destination;" ^
    "$link.Description = 'Devin Rust desktop application';" ^
    "$link.Save()"
if errorlevel 1 exit /b 1
echo Installed Devin Rust to "%destination%"
exit /b 0

:missing
echo Release build missing. Run build.cmd build --release --locked first. 1>&2
exit /b 1
