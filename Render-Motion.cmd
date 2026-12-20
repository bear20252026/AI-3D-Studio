@echo off
setlocal
cd /d "%~dp0"
node "%~dp0tools\rig\run.mjs" %*
if errorlevel 1 (
 echo Render failed. Check the message above.
 pause
 exit /b 1
)
exit /b 0
