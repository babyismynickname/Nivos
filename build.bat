@echo off
rem Build a game that uses Nivos (Release). Needs Visual Studio 2022 with C++ tools.
rem   build.bat <game folder> [quiet]
rem The game folder holds the game's CMakeLists.txt; output goes to <game folder>\build.
rem "quiet": prints errors only and never waits for a key (for scripts and AI).
setlocal
if "%~1"=="" (echo usage: build.bat ^<game folder^> [quiet] & exit /b 1)
cd /d "%~1" || exit /b 1
set "WAIT=pause"
set "LESS="
if /i "%~2"=="quiet" (set "WAIT=cd ." & set "LESS=-- -nologo -v:q -clp:ErrorsOnly")
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
for /f "usebackq tokens=*" %%i in (`"%VSWHERE%" -latest -requires Microsoft.VisualStudio.Component.VC.CMake.Project -property installationPath`) do set "VS=%%i"
set "CMAKE=%VS%\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe"
if not exist "%CMAKE%" (echo Visual Studio 2022 C++ tools with CMake not found & %WAIT% & exit /b 1)
if not exist build\CMakeCache.txt "%CMAKE%" -S . -B build -G "Visual Studio 17 2022" -A x64 || (%WAIT% & exit /b 1)
"%CMAKE%" --build build --config Release %LESS% || (%WAIT% & exit /b 1)
