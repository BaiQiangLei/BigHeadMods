@echo off
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul
set CARGO_HTTP_PROXY=
set NO_PROXY=*
set no_proxy=*
cd /d C:\work\GTA5-mods\BigHeadMods
call npx tauri build --no-bundle > C:\work\GTA5-mods\BigHeadMods\build.log 2>&1
set RC=%ERRORLEVEL%
echo EXIT_CODE=%RC% >> C:\work\GTA5-mods\BigHeadMods\build.log
if "%RC%"=="0" copy /Y "src-tauri\target\release\BigHeadMods.exe" "C:\work\GTA5-mods\BigHeadMods\BigHeadMods.exe" >nul
