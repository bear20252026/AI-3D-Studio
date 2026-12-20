@echo off
setlocal
cd /d "%~dp0"
if not defined HUMANOIT_BROWSER set "HUMANOIT_BROWSER=msedge"
node "%~dp0tools\render.mjs" %*
if errorlevel 1 (
  echo Render failed. Review the message above.
  pause
  exit /b 1
)
exit /b 0
