@echo off
rem VIctory-NVIDIA - Launcher SP (double-click). ASCII only.
rem   launcher-sp.cmd           opens the window
rem   launcher-sp.cmd detect    prints the hardware detection as JSON
rem   launcher-sp.cmd debug     opens the window from a visible console (errors stay on screen)
setlocal
set "PS1=%~dp0launcher.ps1"
set "PSH=%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe"
if not exist "%PSH%" set "PSH=powershell.exe"
if not exist "%PS1%" (
  echo Not found: %PS1%
  pause
  exit /b 1
)
if /i "%~1"=="detect" (
  "%PSH%" -NoProfile -ExecutionPolicy Bypass -File "%PS1%" -DetectOnly
  pause
  exit /b 0
)
if /i "%~1"=="debug" (
  "%PSH%" -NoProfile -ExecutionPolicy Bypass -STA -File "%PS1%"
  pause
  exit /b 0
)
start "" "%PSH%" -NoProfile -ExecutionPolicy Bypass -STA -WindowStyle Hidden -File "%PS1%"
exit /b 0
