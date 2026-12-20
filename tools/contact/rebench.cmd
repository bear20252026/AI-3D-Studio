@echo off
cd /d "%~dp0..\.."
call Build-Native.cmd
if errorlevel 1 exit /b 1
output\Contact\native\bench.exe work\contact\batch.input work\contact\batch.result work\contact\newbench.json
if errorlevel 1 exit /b 1
type work\contact\newbench.json
