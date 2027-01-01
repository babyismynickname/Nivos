@echo off
rem One-shot check for scripts and AI: quiet build, then run a self-check script with no window.
rem   check.bat <game folder>            runs <game folder>\check.txt
rem   check.bat <game folder> my.txt     runs another script (path relative to the game folder)
rem   check.bat <game folder> my.txt keep   same, but every "diff" saves the baseline instead of comparing
rem   check.bat <game folder> my.txt gpu    same, with DirectX's own error checks on (a few times slower)
rem check.txt: success prints "OK" plus the timing line, failure prints only what went wrong.
rem Your own script: also prints the answer of every command except shot (that one is only in log.txt). Exit code 0 or 1.
rem Screenshots go to <game folder>\build\check\, full output to build\check\log.txt.
setlocal
if "%~1"=="" (echo usage: check.bat ^<game folder^> [script [keep] [gpu]] & exit /b 1)
cd /d "%~1" || exit /b 1
set "SCRIPT=%~2"
if not defined SCRIPT set "SCRIPT=check.txt"
set "KEEP="
set "GPU="
for %%a in ("%~3" "%~4") do (
    if /i "%%~a"=="keep" (set "KEEP=--keep") else if /i "%%~a"=="gpu" (set "GPU=--gpu") else if not "%%~a"=="" (echo CHECK FAILED: unknown option %%~a & exit /b 1)
)
if not exist build\check mkdir build\check
call "%~dp0build.bat" . quiet > build\check\build.txt 2>&1
if errorlevel 1 (echo BUILD FAILED & type build\check\build.txt & exit /b 1)
if not exist "%SCRIPT%" (echo CHECK FAILED: no script %SCRIPT% & exit /b 1)
set "EXE="
for %%e in (build\bin\*.exe) do set "EXE=%%e"
if not defined EXE (echo CHECK FAILED: no program in build\bin & exit /b 1)
rem Crash codes are negative, so "if errorlevel 1" would call a crash OK.
"%EXE%" --script "%SCRIPT%" --out build\check %KEEP% %GPU% > build\check\log.txt 2>&1 && (set "CODE=0" & echo OK) || (set "CODE=1" & echo CHECK FAILED)
if not "%~2"=="" (findstr /v /b "load shot" build\check\log.txt & exit /b %CODE%)
if "%CODE%"=="1" (findstr /v /b "load shot go click walkshot bench near scan keep diff pick list find see hide move place undo sharp uses why tex look real sunfrom bake savelight loadlight grass sheet color" build\check\log.txt) else findstr /b "bench" build\check\log.txt
exit /b %CODE%
