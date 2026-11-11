@echo off
rem M9 Task 07, sixth run (r6): native Windows runs of the self-checking fixtures.
rem m9_apc --caught now expects the order of the r5 run (filter, __finally, remaining APC, handler).
rem m9_apc --unhandled-remaining is a diagnostic: it prints "remaining ran" if the second APC ran.
rem Writes everything to the results folder beside this file. Nothing is run from the share.
setlocal
set "HERE=%~dp0"
set "RUNDIR=%TEMP%\minwine-m9-task07-r6"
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
call :run m9_wait_races m9_wait_races
call :run m9_apc m9_apc
call :run m9_apc_unhandled m9_apc --unhandled
call :run m9_apc_caught m9_apc --caught
call :run m9_apc_unhandled_remaining m9_apc --unhandled-remaining
popd
echo done > "%HERE%results\DONE.txt"
endlocal
goto :eof

:run
set "NAME=%~1"
"%RUNDIR%\%~2.exe" %~3 > "%HERE%results\%NAME%-stdout.txt" 2> "%HERE%results\%NAME%-stderr.txt"
echo exit=%ERRORLEVEL% > "%HERE%results\%NAME%-exit.txt"
goto :eof
