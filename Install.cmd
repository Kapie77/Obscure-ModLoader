@echo off
rem Abre a interface grafica do Obscure 2 Mod Loader.
setlocal
cd /d "%~dp0"
powershell -NoProfile -ExecutionPolicy Bypass -STA -File "%~dp0install-gui.ps1" %*
if errorlevel 1 pause
