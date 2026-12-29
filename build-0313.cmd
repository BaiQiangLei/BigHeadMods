@echo off
setlocal
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul
set CARGO_HTTP_PROXY=
set HTTP_PROXY=
set HTTPS_PROXY=
cd /d C:\work\GTA5-mods\BigHeadMods
call npx tsc --noEmit
if errorlevel 1 exit /b 1
call npx tauri build --no-bundle
exit /b %errorlevel%
