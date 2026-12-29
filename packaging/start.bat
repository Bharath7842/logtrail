@echo off
rem Starts logtrail from this folder; your data is kept in the "data" folder next to it.
rem Stop it with Ctrl+C or by closing this window.
cd /d "%~dp0"
if not defined APP_ADMIN_USER set APP_ADMIN_USER=admin
if not defined APP_ADMIN_PASSWORD set APP_ADMIN_PASSWORD=logtrail-admin
if not defined BIND set BIND=127.0.0.1:8080
echo logtrail is starting: http://localhost:8080   (stop with Ctrl+C)
start "" cmd /c "timeout /t 3 >nul & start http://localhost:8080"
logtrail.exe
pause
