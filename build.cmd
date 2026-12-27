@echo off
rem Builds dist\PDM-Setup-<version>.exe, dist\PDM-Portable-<version>.exe and, for the browsers' stores, dist\store.
setlocal
cd /d "%~dp0"
if exist .local\env.cmd call .local\env.cmd
cargo build --release || exit /b 1
powershell -NoProfile -ExecutionPolicy Bypass -File package.ps1 || exit /b 1
