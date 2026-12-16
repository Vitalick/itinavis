@echo off
setlocal
set "runner=%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe"
for %%I in (pwsh.exe) do if not "%%~$PATH:I"=="" set "runner=%%~$PATH:I"
"%runner%" -NoProfile -STA -File "%~dp0Install-Itinavis.ps1" -ChoosePlugins
if errorlevel 1 (
    echo If Windows PowerShell blocks scripts, install PowerShell 7 or run itinavis-ui.exe directly.
    pause
    exit /b 1
)
