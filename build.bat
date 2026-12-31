@echo off
rem Build a game that uses Nivos (Release). Needs Rust and Visual Studio 2022 with C++ tools (for the linker and dxc).
rem   build.bat <game folder> [quiet]
rem The game folder holds the game's Cargo.toml; the program ends up in <game folder>\build\bin.
rem "quiet": prints errors only and never waits for a key (for scripts and AI).
setlocal
if "%~1"=="" (echo usage: build.bat ^<game folder^> [quiet] & exit /b 1)
cd /d "%~1" || exit /b 1
set "WAIT=pause"
set "LESS="
if /i "%~2"=="quiet" set "WAIT=cd ." & set "LESS=--quiet"
where cargo >nul 2>nul || set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
where cargo >nul 2>nul || (echo Rust not found, get it from https://rustup.rs & %WAIT% & exit /b 1)
rem Static C runtime: players need not install anything
set "RUSTFLAGS=-C target-feature=+crt-static"
cargo build --release --target-dir build\target %LESS% || (%WAIT% & exit /b 1)
if not exist build\bin mkdir build\bin
rem A program that is still running cannot be replaced: say so instead of testing the old one
for %%f in (build\target\release\*.exe) do copy /y "%%f" build\bin\ >nul || (echo Cannot replace build\bin\%%~nxf, close the game first & %WAIT% & exit /b 1)
if not exist build\bin\SDL3.dll copy /y "%~dp0third_party\SDL3\lib\x64\SDL3.dll" build\bin\ >nul || (echo third_party\SDL3 is missing & %WAIT% & exit /b 1)
exit /b 0
