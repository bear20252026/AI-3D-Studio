@echo off
setlocal
cd /d "%~dp0"
node tools\contact\run.mjs %*
if errorlevel 1 (
 echo Verification failed. Check the log above.
 exit /b 1
)
exit /b 0
