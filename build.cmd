@echo off
setlocal
cd /d "%~dp0"
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
for /f "delims=" %%i in ('rustc --print sysroot') do set "PATH=%%i\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained;%PATH%"
set "CARGO_TARGET_DIR=%~dp0target\msvc"
set "ZIG_EXE=%LOCALAPPDATA%\SkylerTools\zig\zig.exe"
rustc -vV | findstr /c:"-windows-msvc" >nul
if not errorlevel 1 goto cargo
set "CARGO_TARGET_DIR=%~dp0target\gnu"
rem The GNU build of GPUI needs a Windows resource compiler and the SDK shader compiler.
set "GPUI_TOOLS=%LOCALAPPDATA%\Revin\tools"
if not exist "%GPUI_TOOLS%" set "GPUI_TOOLS=%LOCALAPPDATA%\DevinRust\tools"
if not defined GPUI_FXC_PATH if exist "%GPUI_TOOLS%\c\bin\10.0.26100.0\x64\fxc.exe" set "GPUI_FXC_PATH=%GPUI_TOOLS%\c\bin\10.0.26100.0\x64\fxc.exe"
for /d %%d in ("%GPUI_TOOLS%\llvm-mingw-*-ucrt-x86_64") do if exist "%%d\bin\windres.exe" set "PATH=%PATH%;%%d\bin"
if exist "%ZIG_EXE%" (
  if not exist target mkdir target
  if not exist target\zig-dlltool.exe rustc zig_dlltool.rs -o target\zig-dlltool.exe || exit /b 1
  set "PATH=%~dp0target;%PATH%"
  set "RUSTFLAGS=-C dlltool=zig-dlltool.exe -C linker=rust-lld -C linker-flavor=ld.lld -C link-self-contained=yes"
)
rem GNU links the WebView2 loader dynamically. Use the exact crate Cargo resolved.
if /i "%~1"=="clean" goto cargo
if /i "%~1"=="fmt" goto cargo
powershell -NoProfile -ExecutionPolicy RemoteSigned -File "%~dp0webview_loader.ps1" || exit /b 1
set "PATH=%CARGO_TARGET_DIR%\debug;%CARGO_TARGET_DIR%\release;%PATH%"
:cargo
if "%~1"=="" (
  cargo run --locked
) else (
  cargo %*
)
