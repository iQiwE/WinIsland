@echo off
setlocal
chcp 65001 >nul
call "C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\VC\Auxiliary\Build\vcvarsx86_amd64.bat"
if errorlevel 1 exit /b 1
set "LIB=%LIB%;Y:\uzu-tools\winsdk\sdk\lib\um\x64;Y:\uzu-tools\winsdk\sdk\lib\ucrt\x64"
set "INCLUDE=%INCLUDE%;Y:\uzu-tools\winsdk\sdk\include\ucrt;Y:\uzu-tools\winsdk\sdk\include\um;Y:\uzu-tools\winsdk\sdk\include\shared"
set "RUSTUP_HOME=Y:\uzu-tools\rustup"
set "CARGO_HOME=Y:\uzu-tools\cargo"
set "RUSTUP_TOOLCHAIN=nightly-x86_64-pc-windows-msvc"
set "LIBCLANG_PATH=Y:\uzu-tools\llvm\bin"
set "CARGO_TARGET_DIR=%~dp0target"
set "TEMP=%~dp0.tmp"
set "TMP=%~dp0.tmp"
if not exist "%TEMP%" mkdir "%TEMP%"
set "PATH=Y:\uzu-tools\cargo\bin;Y:\uzu-tools\git\cmd;Y:\uzu-tools\llvm\bin;%PATH%"
cd /d "%~dp0"
cargo build --release
if errorlevel 1 exit /b 1
copy /Y "%~dp0target\release\win-island-setup.exe" "%~dp0..\WinIsland-Setup.exe" >nul
echo Built: %~dp0..\WinIsland-Setup.exe
