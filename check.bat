@echo off
rem One-shot check for scripts and AI: quiet build, then run a self-check script with no window.
rem   check.bat <game folder>            runs <game folder>\check.txt
rem   check.bat <game folder> my.txt     runs another script (path relative to the game folder)
rem Success prints "OK" plus the timing line. Failure prints only what went wrong. Exit code 0 or 1.
rem Screenshots go to <game folder>\build\check\, full output to build\check\log.txt.
setlocal
if "%~1"=="" (echo usage: check.bat ^<game folder^> [script] & exit /b 1)
cd /d "%~1" || exit /b 1
set "SCRIPT=%~2"
if not defined SCRIPT set "SCRIPT=check.txt"
if not exist build\check mkdir build\check
call "%~dp0build.bat" . quiet > build\check\build.txt 2>&1
if errorlevel 1 (echo BUILD FAILED & type build\check\build.txt & exit /b 1)
if not exist "%SCRIPT%" (echo CHECK FAILED: no script %SCRIPT% & exit /b 1)
set "EXE="
for %%e in (build\bin\*.exe) do set "EXE=%%e"
if not defined EXE (echo CHECK FAILED: no program in build\bin & exit /b 1)
"%EXE%" --script "%SCRIPT%" --out build\check > build\check\log.txt 2>&1
if errorlevel 1 (echo CHECK FAILED & findstr /v /b "load shot go click walkshot bench" build\check\log.txt & exit /b 1)
echo OK
findstr /b "bench" build\check\log.txt
exit /b 0
