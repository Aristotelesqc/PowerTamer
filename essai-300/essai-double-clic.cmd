@echo off
rem PowerTamer, issue #300: only starts essai.ps1, in the same folder.
title PowerTamer
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -ExecutionPolicy RemoteSigned -File "%~dp0essai.ps1"
if not "%errorlevel%"=="0" echo Le test s'est arrete avant la fin. Fais une photo de cette fenetre pour l'agent.
echo.
pause
