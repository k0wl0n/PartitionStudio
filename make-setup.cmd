@echo off
rem Builds the release program and saves it as the installer, dist\PartitionStudio-Setup.exe.
rem The program installs itself when its file name contains "Setup".
cd /d "%~dp0"
cargo build --release || exit /b 1
if not exist dist mkdir dist
copy /Y target\release\partition-studio.exe dist\PartitionStudio-Setup.exe >nul || exit /b 1
echo Made dist\PartitionStudio-Setup.exe
