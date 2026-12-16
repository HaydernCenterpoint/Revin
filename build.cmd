@echo off
setlocal
cd /d "%~dp0"
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
for /f "delims=" %%i in ('rustc --print sysroot') do set "PATH=%%i\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained;%PATH%"
set "CARGO_TARGET_DIR=%~dp0target\gnu"
set "ZIG_EXE=%LOCALAPPDATA%\SkylerTools\zig\zig.exe"
if exist "%ZIG_EXE%" (
  if not exist target mkdir target
  if not exist target\zig-dlltool.exe rustc zig_dlltool.rs -o target\zig-dlltool.exe || exit /b 1
  set "PATH=%~dp0target;%PATH%"
  set "RUSTFLAGS=-C dlltool=zig-dlltool.exe -C linker=rust-lld -C linker-flavor=ld.lld -C link-self-contained=yes"
)
rem GNU links the WebView2 loader dynamically. Use the exact crate Cargo resolved.
if /i "%~1"=="clean" goto cargo
if /i "%~1"=="fmt" goto cargo
rustc -vV | findstr /c:"host: x86_64-pc-windows-gnu" >nul
if not errorlevel 1 (
  powershell -NoProfile -ExecutionPolicy RemoteSigned -File "%~dp0webview_loader.ps1" || exit /b 1
  set "PATH=%CARGO_TARGET_DIR%\debug;%CARGO_TARGET_DIR%\release;%PATH%"
)
:cargo
if "%~1"=="" (
  cargo run --locked
) else (
  cargo %*
)
