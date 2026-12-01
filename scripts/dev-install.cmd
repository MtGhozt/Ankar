@echo off
setlocal
cd /d "%~dp0.."

taskkill /F /IM ankar.exe >nul 2>&1

set CARGO_TARGET_DIR=
cargo build --release
if errorlevel 1 exit /b 1

set "DEST=%LOCALAPPDATA%\Programs\Ankar"
if not exist "%DEST%" mkdir "%DEST%"
if not exist "%DEST%\x64" mkdir "%DEST%\x64"

copy /Y "target\release\ankar.exe" "%DEST%\" >nul
if errorlevel 1 exit /b 1
copy /Y "target\release\conpty.dll" "%DEST%\" >nul
if errorlevel 1 exit /b 1
copy /Y "target\release\x64\OpenConsole.exe" "%DEST%\x64\" >nul
if errorlevel 1 exit /b 1

start "" "%DEST%\ankar.exe"
exit /b 0