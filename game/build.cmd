@echo off
setlocal
cd /d "%~dp0.."
if not defined VCToolsInstallDir (
 if exist "%ProgramFiles%\Microsoft Visual Studio\18\Community\VC\Auxiliary\Build\vcvars64.bat" call "%ProgramFiles%\Microsoft Visual Studio\18\Community\VC\Auxiliary\Build\vcvars64.bat"
)
python -B vendor\ThreadFit\ThreadFit\build.py
exit /b %errorlevel%
