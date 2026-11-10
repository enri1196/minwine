@echo off
rem M9 Tasks 06 and 07: native Windows runs of the self-checking fixtures.
rem Writes everything to the results folder beside this file. Nothing is run from the share.
setlocal
set "HERE=%~dp0"
set "RUNDIR=%TEMP%\minwine-m9-task06-07"
if not exist "%HERE%results" mkdir "%HERE%results"

ver > "%HERE%results\winver.txt"
reg query "HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion" /v ProductName >> "%HERE%results\winver.txt"
reg query "HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion" /v DisplayVersion >> "%HERE%results\winver.txt"
reg query "HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion" /v CurrentBuild >> "%HERE%results\winver.txt"
reg query "HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion" /v UBR >> "%HERE%results\winver.txt"

if exist "%RUNDIR%" rmdir /S /Q "%RUNDIR%"
mkdir "%RUNDIR%"
copy /Y "%HERE%programs\*.exe" "%RUNDIR%\" >nul
certutil -hashfile "%RUNDIR%\m9_wait_races.exe" SHA256 > "%HERE%results\hashes-run.txt"
certutil -hashfile "%RUNDIR%\m9_apc.exe" SHA256 >> "%HERE%results\hashes-run.txt"

pushd "%RUNDIR%"
call :run m9_wait_races
call :run m9_apc
call :run m9_apc_unhandled --unhandled
popd
echo done > "%HERE%results\DONE.txt"
endlocal
goto :eof

:run
set "NAME=%~1"
"%RUNDIR%\%~1.exe" %~2 > "%HERE%results\%NAME%-stdout.txt" 2> "%HERE%results\%NAME%-stderr.txt"
echo exit=%ERRORLEVEL% > "%HERE%results\%NAME%-exit.txt"
goto :eof
