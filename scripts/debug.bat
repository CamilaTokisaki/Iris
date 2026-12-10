@echo off
cd /d "%~dp0"
set L=iris-debug.txt
echo ==== %DATE% %TIME% ==== >> %L%
ver >> %L%
echo Starting Iris. If the window opens, use it and close it.
if not exist Iris.exe echo Iris.exe NOT FOUND, maybe removed by antivirus >> %L%
Iris.exe gui >> %L% 2>&1
echo EXIT CODE %ERRORLEVEL% >> %L%
echo Collecting crash info, please wait...
powershell -NoProfile -Command "Get-CimInstance Win32_VideoController | Format-List Name,DriverVersion,DriverDate" >> %L% 2>&1
wevtutil qe Application "/q:*[System[(EventID=1000 or EventID=1001) and TimeCreated[timediff(@SystemTime) <= 3600000]]]" /c:6 /rd:true /f:text >> %L% 2>&1
wevtutil qe System "/q:*[System[Provider[@Name='SideBySide' or @Name='Application Popup'] and TimeCreated[timediff(@SystemTime) <= 3600000]]]" /c:4 /rd:true /f:text >> %L% 2>&1
echo.
echo Done. Files iris-log.txt and iris-debug.txt are next to this file.
pause
