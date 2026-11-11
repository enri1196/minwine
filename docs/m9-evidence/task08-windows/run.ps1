# M9 Task 08 native Windows run of m9_timer.exe (D253, D254).
#
# Run by .github/workflows/m9-timer-windows.yml on a windows-2025 runner. It
# writes to the folder given by -Out: the OS build capture, the run's hashes,
# stdout, stderr, the exit code and the environment. It makes no verdict; the
# fixture prints its own "m9 timer: pass" or "fail" line and exits with its
# failure count, and that is what `cargo xtask m9-check --profile
# native-windows` replays.
#
# Output file names and formats match the other native observations under
# docs/m9-evidence/ (winver.txt in the `ver` + `reg query` shape, stdout,
# stderr and `exit=<code>`), so the replay parses them unchanged.
param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$Out
)

$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$exePath = (Resolve-Path $Exe).Path

# OS build capture: the same commands run.cmd uses for the other observations.
$capture = Join-Path $Out 'winver.txt'
cmd /c ver | Out-File -Encoding ascii $capture
foreach ($value in 'ProductName', 'DisplayVersion', 'CurrentBuild', 'UBR') {
    cmd /c "reg query `"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion`" /v $value" |
        Out-File -Append -Encoding ascii $capture
}

# Environment, for the record (the runner image and the machine's own locale).
$environment = Join-Path $Out 'environment.txt'
Get-ComputerInfo | Select-Object OsName, OsVersion, OsBuildNumber, WindowsProductName |
    Format-List | Out-File -Encoding utf8 $environment
"Environment.OSVersion: $([Environment]::OSVersion.VersionString)" | Out-File -Append -Encoding utf8 $environment
"runner: $env:RUNNER_NAME $env:ImageOS $env:ImageVersion" | Out-File -Append -Encoding utf8 $environment
"Get-Culture: $((Get-Culture).Name) ; Get-TimeZone: $((Get-TimeZone).Id)" | Out-File -Append -Encoding utf8 $environment

# The program, hashed as it runs.
Get-FileHash -Algorithm SHA256 $exePath |
    ForEach-Object { "$($_.Hash.ToLower())  $($_.Path)" } | Out-File -Encoding ascii (Join-Path $Out 'hashes-run.txt')

# The fixture runs with no arguments, as in tests/conformance/m9_timer/case.txt.
# Bounded: a hang is recorded as a timeout and the process is killed.
$stdout = Join-Path $Out 'm9_timer-stdout.txt'
$stderr = Join-Path $Out 'm9_timer-stderr.txt'
$proc = Start-Process -FilePath $exePath -NoNewWindow -PassThru `
    -RedirectStandardOutput $stdout -RedirectStandardError $stderr
if ($proc.WaitForExit(300000)) {
    $exit = "exit=$($proc.ExitCode)"
} else {
    $proc.Kill()
    $exit = 'exit=timeout (killed after 300 s)'
}
$exit | Out-File -Encoding ascii (Join-Path $Out 'm9_timer-exit.txt')

"--- stdout"
Get-Content $stdout
"--- stderr"
Get-Content $stderr
"--- exit"
$exit
