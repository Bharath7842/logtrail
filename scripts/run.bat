@echo off
rem Runs logtrail from the source code on Windows. Double-click it, or run: scripts\run.bat [-Rebuild]
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0run.ps1" %*
pause
