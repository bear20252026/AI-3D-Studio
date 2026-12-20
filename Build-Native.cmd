@echo off
setlocal
cd /d "%~dp0"
if not defined VCToolsInstallDir (
  if exist "%ProgramFiles%\Microsoft Visual Studio\18\Community\VC\Auxiliary\Build\vcvars64.bat" call "%ProgramFiles%\Microsoft Visual Studio\18\Community\VC\Auxiliary\Build\vcvars64.bat"
)
if not exist work\contact\build mkdir work\contact\build
if not exist output\Contact\native mkdir output\Contact\native
pushd work\contact\build
set "SRC=..\..\..\tools\contact\native"
set "DEST=..\..\..\output\Contact\native"
set "LCXX=cl"
if exist "%ProgramFiles%\LLVM\bin\clang-cl.exe" set "LCXX=%ProgramFiles%\LLVM\bin\clang-cl.exe"
"%LCXX%" /nologo /std:c++17 /EHsc /O2 /fp:precise /MT /LD "%SRC%\LiliaContact.cpp" /link /OUT:"%DEST%\LiliaContact.dll" /IMPLIB:"%DEST%\LiliaContact.lib"
if errorlevel 1 exit /b 1
cl /nologo /std:c++17 /EHsc /O2 /MT "%SRC%\bench.cpp" "%DEST%\LiliaContact.lib" /link /OUT:"%DEST%\bench.exe"
if errorlevel 1 exit /b 1
popd
exit /b 0
