@echo off
rem Builds RevinSetup.exe, the single file people download, from a finished release build.
rem   scripts\package-windows.cmd <folder with revin.exe> <output folder>
rem Set REVIN_SIGN to the thumbprint of a code signing certificate to sign both programs.
setlocal
set "source=%~f1"
set "output=%~f2"
if not exist "%source%\revin.exe" (
  echo Usage: scripts\package-windows.cmd [release folder] [output folder] 1>&2
  exit /b 1
)
set "stage=%output%\stage"
if not exist "%stage%" mkdir "%stage%" || exit /b 1
copy /y "%source%\revin.exe" "%stage%\Revin.exe" >nul || exit /b 1
if defined REVIN_SIGN powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0sign.ps1" "%stage%\Revin.exe" || exit /b 1
copy /y "%~dp0..\assets\models\LICENSE" "%stage%\LICENSE-models.txt" >nul || exit /b 1
copy /y "%~dp0..\assets\FREEFALL-LICENSE" "%stage%\LICENSE-freefall.txt" >nul || exit /b 1
copy /y "%~dp0..\assets\LUCIDE-ANIMATED-LICENSE" "%stage%\LICENSE-lucide-animated.txt" >nul || exit /b 1
copy /y "%~dp0..\assets\MATERIAL-ICON-THEME-LICENSE" "%stage%\LICENSE-material-icon-theme.txt" >nul || exit /b 1
copy /y "%~dp0..\assets\TONAL-LICENSE" "%stage%\LICENSE-tonal.txt" >nul || exit /b 1
set files="%stage%\Revin.exe" "%stage%\LICENSE-models.txt" "%stage%\LICENSE-freefall.txt" "%stage%\LICENSE-lucide-animated.txt" "%stage%\LICENSE-material-icon-theme.txt" "%stage%\LICENSE-tonal.txt"
copy /y "%~dp0..\LICENSE" "%stage%\LICENSE.txt" >nul || exit /b 1
copy /y "%~dp0..\assets\Geist-OFL.txt" "%stage%\Geist-OFL.txt" >nul || exit /b 1
copy /y "%~dp0..\assets\GeistMono-OFL.txt" "%stage%\GeistMono-OFL.txt" >nul || exit /b 1
set files=%files% "%stage%\LICENSE.txt" "%stage%\Geist-OFL.txt" "%stage%\GeistMono-OFL.txt"
if exist "%source%\WebView2Loader.dll" copy /y "%source%\WebView2Loader.dll" "%stage%\" >nul
if exist "%stage%\WebView2Loader.dll" set files=%files% "%stage%\WebView2Loader.dll"
call "%~dp0..\build.cmd" build --release --locked --manifest-path installer\Cargo.toml || exit /b 1
set "stub=%~dp0..\target\gnu\release\revin-setup.exe"
if exist "%~dp0..\target\msvc\release\revin-setup.exe" set "stub=%~dp0..\target\msvc\release\revin-setup.exe"
"%stub%" --pack "%output%\RevinSetup.exe" %files% || exit /b 1
if defined REVIN_SIGN powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0sign.ps1" "%output%\RevinSetup.exe" || exit /b 1
echo Built "%output%\RevinSetup.exe"
