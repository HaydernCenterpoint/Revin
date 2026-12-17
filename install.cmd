@echo off
setlocal
cd /d "%~dp0"
powershell -NoProfile -ExecutionPolicy RemoteSigned -File "%~dp0install.ps1" %*
exit /b %errorlevel%
