@echo off
setlocal EnableExtensions
set "PT_INSTALL_ROOT=%~dp0"
set "PT_PS=%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe"
set "PT_INSTALL_MARKER=%TEMP%\pt-install-started-%RANDOM%-%RANDOM%.tmp"
if exist "%PT_INSTALL_MARKER%" del /f /q "%PT_INSTALL_MARKER%" >nul 2>&1

set "PT_HAS_FROM_SOURCE="
:CheckArgs
if "%~1"=="" goto :ArgsDone
if /i "%~1"=="-FromSource" set "PT_HAS_FROM_SOURCE=1"
shift
goto :CheckArgs
:ArgsDone

if defined PT_HAS_FROM_SOURCE (
    "%PT_PS%" -NoProfile -ExecutionPolicy RemoteSigned -File "%PT_INSTALL_ROOT%install.ps1" %*
) else (
    "%PT_PS%" -NoProfile -ExecutionPolicy RemoteSigned -File "%PT_INSTALL_ROOT%install.ps1" -FromSource %*
)
set "PT_EXIT=%ERRORLEVEL%"

if not "%PT_EXIT%"=="0" (
    if not exist "%PT_INSTALL_MARKER%" (
        call :PrintRefusal "%PT_INSTALL_ROOT%locales\en\install.ftl"
        call :PrintRefusal "%PT_INSTALL_ROOT%locales\fr\install.ftl"
    )
)

if exist "%PT_INSTALL_MARKER%" del /f /q "%PT_INSTALL_MARKER%" >nul 2>&1
pause
exit /b %PT_EXIT%

:PrintRefusal
if not exist "%~1" exit /b 0
set "PT_OLD_CP="
for /f "tokens=2 delims=:" %%C in ('chcp') do set "PT_OLD_CP=%%C"
if defined PT_OLD_CP set "PT_OLD_CP=%PT_OLD_CP: =%"
chcp 65001 >nul
for /f "usebackq tokens=1,* delims==" %%K in ("%~1") do (
    for /f "tokens=1" %%T in ("%%K") do (
        if /i "%%T"=="cmd-script-refused" (
            for /f "tokens=* delims= " %%V in ("%%L") do echo %%V
        )
    )
)
if defined PT_OLD_CP chcp %PT_OLD_CP% >nul
exit /b 0
