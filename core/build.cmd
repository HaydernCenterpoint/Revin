@echo off
setlocal
cd /d "%~dp0"
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
for /f "delims=" %%i in ('rustc --print sysroot') do set "PATH=%%i\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained;%PATH%"
set "CARGO_TARGET_DIR=%~dp0target"
set "ZIG_EXE=%LOCALAPPDATA%\SkylerTools\zig\zig.exe"
if exist "%ZIG_EXE%" (
  if not exist target mkdir target
  if not exist target\zig-dlltool.exe rustc ..\zig_dlltool.rs -o target\zig-dlltool.exe || exit /b 1
  set "PATH=%~dp0target;%PATH%"
  set "RUSTFLAGS=-C dlltool=zig-dlltool.exe -C linker=rust-lld -C linker-flavor=ld.lld -C link-self-contained=yes"
)
if "%~1"=="" (
  cargo build --release
) else (
  cargo %*
)
