# M9 Task 11 native Windows run of m9_uring.exe and m9_overlapped_native.exe
# (D258, D260, D261, D262).
#
# Run by .github/workflows/m9-overlapped-windows.yml on a windows-2025 runner.
# It writes to the folder given by -Out: the OS build capture, the run's
# hashes, and for each program its stdout, stderr and exit code, plus the
# environment. It makes no verdict: each fixture prints its own "pass" or
# "fail" line and its "observe" lines, and exits with its failure count.
# m9_uring runs with no arguments, as in tests/conformance/m9_uring/case.txt
# (its --held and --disabled modes are minwine-only). Each program runs in its
# own fresh working directory, since both create files there.
param(
    [Parameter(Mandatory)][string]$BinDir,
    [Parameter(Mandatory)][string]$Out
)

$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$bin = (Resolve-Path $BinDir).Path

$capture = Join-Path $Out 'winver.txt'
cmd /c ver | Out-File -Encoding ascii $capture
foreach ($value in 'ProductName', 'DisplayVersion', 'CurrentBuild', 'UBR') {
    cmd /c "reg query `"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion`" /v $value" |
        Out-File -Append -Encoding ascii $capture
}

$environment = Join-Path $Out 'environment.txt'
Get-ComputerInfo | Select-Object OsName, OsVersion, OsBuildNumber, WindowsProductName |
    Format-List | Out-File -Encoding utf8 $environment
"Environment.OSVersion: $([Environment]::OSVersion.VersionString)" | Out-File -Append -Encoding utf8 $environment
"runner: $env:RUNNER_NAME $env:ImageOS $env:ImageVersion" | Out-File -Append -Encoding utf8 $environment
"Get-Culture: $((Get-Culture).Name) ; Get-TimeZone: $((Get-TimeZone).Id)" | Out-File -Append -Encoding utf8 $environment

$hashes = Join-Path $Out 'hashes-run.txt'
foreach ($name in 'm9_uring', 'm9_overlapped_native') {
    $exe = Join-Path $bin "$name.exe"
    Get-FileHash -Algorithm SHA256 $exe |
        ForEach-Object { "$($_.Hash.ToLower())  $name.exe" } | Out-File -Append -Encoding ascii $hashes
    $work = Join-Path $env:RUNNER_TEMP "work-$name"
    New-Item -ItemType Directory -Force -Path $work | Out-Null
    $stdout = Join-Path $Out "$name-stdout.txt"
    $stderr = Join-Path $Out "$name-stderr.txt"
    # Bounded: a hang is recorded as a timeout and the process is killed.
    $proc = Start-Process -FilePath $exe -WorkingDirectory $work -NoNewWindow -PassThru `
        -RedirectStandardOutput $stdout -RedirectStandardError $stderr
    if ($proc.WaitForExit(300000)) {
        $exit = "exit=$($proc.ExitCode)"
    } else {
        $proc.Kill()
        $exit = 'exit=timeout (killed after 300 s)'
    }
    $exit | Out-File -Encoding ascii (Join-Path $Out "$name-exit.txt")
    "--- $name stdout"
    Get-Content $stdout
    "--- $name exit"
    $exit
}
