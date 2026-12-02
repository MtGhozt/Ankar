@echo off
setlocal EnableExtensions
cd /d "%~dp0.."
if errorlevel 1 exit /b 1

set "CARGO_TARGET_DIR="
cargo build --release
if errorlevel 1 exit /b 1

set "VER="
for /f "tokens=2 delims== " %%A in ('findstr /b /c:"version =" Cargo.toml') do (
  if not defined VER set "VER=%%~A"
)
if not defined VER (
  echo Could not read version from Cargo.toml.
  exit /b 1
)

if not exist dist mkdir dist
if errorlevel 1 exit /b 1

set "MAKENSIS=C:\Program Files (x86)\NSIS\makensis.exe"
if exist "%MAKENSIS%" goto :run_nsis
where makensis >nul 2>&1
if errorlevel 1 (
  echo makensis not found. Install NSIS or add makensis to PATH.
  exit /b 1
)
set "MAKENSIS=makensis"

:run_nsis
"%MAKENSIS%" /INPUTCHARSET UTF8 /DVERSION=%VER% "installer\ankar.nsi"
if errorlevel 1 exit /b 1

set "SETUP=dist\Ankar-Setup-%VER%.exe"
if not exist "%SETUP%" (
  echo Installer was not created: %SETUP%
  exit /b 1
)

set "HASHFILE=%TEMP%\ankar-setup-%VER%.sha"
certutil -hashfile "%SETUP%" SHA256 > "%HASHFILE%"
if errorlevel 1 (
  echo Could not hash %SETUP%.
  exit /b 1
)

set "HASH="
for /f "usebackq skip=1 delims=" %%H in ("%HASHFILE%") do (
  if not defined HASH set "HASH=%%H"
)
del /q "%HASHFILE%" >nul 2>&1
if not defined HASH (
  echo Could not read the SHA256 hash.
  exit /b 1
)

set "HASH=%HASH: =%"
set "HASH=%HASH:A=a%"
set "HASH=%HASH:B=b%"
set "HASH=%HASH:C=c%"
set "HASH=%HASH:D=d%"
set "HASH=%HASH:E=e%"
set "HASH=%HASH:F=f%"

set "ANKAR_SHA_LINE=%HASH%  Ankar-Setup-%VER%.exe"
powershell -NoProfile -Command "[IO.File]::WriteAllText((Join-Path (Get-Location) 'dist\SHA256SUMS.txt'), $env:ANKAR_SHA_LINE + [string][char]10, (New-Object System.Text.UTF8Encoding $false))"
if errorlevel 1 (
  echo Could not write dist\SHA256SUMS.txt.
  exit /b 1
)

echo Wrote %SETUP%
echo Wrote dist\SHA256SUMS.txt
exit /b 0
