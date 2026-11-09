@echo off
rem Records the Windows build, then runs m9_window.exe from a local copy and writes the results to this share.
pushd "%~dp0"
ver > "%~dp0winver.txt"
reg query "HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion" /v ProductName >> "%~dp0winver.txt"
reg query "HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion" /v DisplayVersion >> "%~dp0winver.txt"
reg query "HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion" /v CurrentBuild >> "%~dp0winver.txt"
reg query "HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion" /v UBR >> "%~dp0winver.txt"
copy /Y "m9_window.exe" "%TEMP%\m9_window.exe" >nul
pushd "%TEMP%"
m9_window.exe > "%~dp0m9-stdout.txt" 2> "%~dp0m9-stderr.txt"
echo exit=%ERRORLEVEL% > "%~dp0m9-exit.txt"
popd
popd
