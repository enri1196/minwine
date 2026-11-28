# M9 native Windows run of self-checking fixtures, first written for the
# Task 13 handle-inheritance fixture (D271, D272, D273) and since used by
# every task that runs through .github/workflows/m9-inherit-windows.yml.
#
# For each program it writes the folder -Out/<program>/, which is one
# replayable native-windows record (D241) and is committed as it is under
# docs/m9-evidence/: the OS build capture (winver.txt), the environment, the
# build job's hashes and revision (build-SHA256SUMS, source-revision.txt,
# imports-<program>.txt), the exe's hash at run time (hashes-run.txt), the
# program's stdout, stderr and exit code, a copy of this script (run.ps1)
# and observation.txt (minwine-m9-observation/1) naming them. The workflow
# then writes SHA256SUMS in each folder, with the exe's line; the exe itself
# is not retained (`not-retained`), nor are the DLL programs beside it (the
# workflow's `dlls`), whose hashes it also records.
#
# It makes no verdict: each fixture prints its own "pass" or "fail" line and
# its "observe" lines, and exits with its failure count. Each program runs
# with no arguments, in its own fresh working directory, so the observation
# names the case that runs the program with no arguments, the one named
# like the program; cases that run the same exe with arguments or
# environment are other cases.
param(
    [Parameter(Mandatory)][string]$BinDir,
    [Parameter(Mandatory)][string]$Out,
    [Parameter(Mandatory)][string[]]$Programs
)

$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$bin = (Resolve-Path $BinDir).Path
$repo = (Resolve-Path (Join-Path $PSScriptRoot '../../..')).Path

# The capture and the environment, once; each program's folder gets a copy.
$common = Join-Path $env:RUNNER_TEMP 'm9-run-common'
New-Item -ItemType Directory -Force -Path $common | Out-Null
$capture = Join-Path $common 'winver.txt'
cmd /c ver | Out-File -Encoding ascii $capture
foreach ($value in 'ProductName', 'DisplayVersion', 'CurrentBuild', 'UBR') {
    cmd /c "reg query `"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion`" /v $value" |
        Out-File -Append -Encoding ascii $capture
}

$environment = Join-Path $common 'environment.txt'
Get-ComputerInfo | Select-Object OsName, OsVersion, OsBuildNumber, WindowsProductName |
    Format-List | Out-File -Encoding utf8 $environment
"Environment.OSVersion: $([Environment]::OSVersion.VersionString)" | Out-File -Append -Encoding utf8 $environment
"ProcessorCount: $([Environment]::ProcessorCount)" | Out-File -Append -Encoding utf8 $environment
"runner: $env:RUNNER_NAME $env:ImageOS $env:ImageVersion" | Out-File -Append -Encoding utf8 $environment
"Get-Culture: $((Get-Culture).Name) ; Get-TimeZone: $((Get-TimeZone).Id)" | Out-File -Append -Encoding utf8 $environment

# What the observation states, read from the capture as xtask's
# parse_build_capture reads it (UBR in decimal).
$text = Get-Content $capture
$osVersion = ($text | Select-String -Pattern '\[Version ([^\]]+)\]' | Select-Object -First 1).Matches[0].Groups[1].Value.Trim()
$reg = @{}
foreach ($line in $text) {
    if ($line -match '^\s+(\w+)\s+REG_\w+\s+(.+)$') { $reg[$Matches[1]] = $Matches[2].Trim() }
}
$ubr = $reg['UBR']
if ($ubr -like '0x*') { $ubr = [Convert]::ToInt64($ubr.Substring(2), 16).ToString() }
$revision = (Get-Content (Join-Path $bin 'source-revision.txt') -TotalCount 1).Trim()
$run = "workflow $env:GITHUB_WORKFLOW, run $env:GITHUB_RUN_ID attempt $env:GITHUB_RUN_ATTEMPT"
$recorded = (Get-Date).ToUniversalTime().ToString('yyyy-MM-dd')

foreach ($name in $Programs) {
    $dir = Join-Path $Out $name
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    Copy-Item $capture, $environment $dir
    Copy-Item $PSCommandPath (Join-Path $dir 'run.ps1')
    Copy-Item (Join-Path $bin 'SHA256SUMS') (Join-Path $dir 'build-SHA256SUMS')
    Copy-Item (Join-Path $bin 'source-revision.txt') $dir
    $imports = Join-Path $bin "imports-$name.txt"
    if (Test-Path $imports) { Copy-Item $imports $dir }
    # Notes the workflow wrote about runtime files it put beside the exes
    # (the Mesa build and Vulkan loader of D435).
    Get-ChildItem -Path $bin -Filter 'runtime-*.txt' -File | ForEach-Object { Copy-Item $_.FullName $dir }

    $exe = Join-Path $bin "$name.exe"
    $exeHash = (Get-FileHash -Algorithm SHA256 $exe).Hash.ToLower()
    $dlls = @(Get-ChildItem -Path $bin -Filter '*.dll' -File | Sort-Object Name)
    $runHashes = @("$exeHash  $name.exe")
    foreach ($d in $dlls) { $runHashes += "$((Get-FileHash -Algorithm SHA256 $d.FullName).Hash.ToLower())  $($d.Name)" }
    $runHashes | Out-File -Encoding ascii (Join-Path $dir 'hashes-run.txt')
    $source = "tests/guest-progs/$name.c"
    if (-not (Test-Path (Join-Path $repo $source))) { $source = "tests/guest-progs/$name.cpp" }

    $work = Join-Path $env:RUNNER_TEMP "work-$name"
    New-Item -ItemType Directory -Force -Path $work | Out-Null
    $stdout = Join-Path $dir "$name-stdout.txt"
    $stderr = Join-Path $dir "$name-stderr.txt"
    # Bounded: a hang is recorded as a timeout and the process is killed.
    $proc = Start-Process -FilePath $exe -WorkingDirectory $work -NoNewWindow -PassThru `
        -RedirectStandardOutput $stdout -RedirectStandardError $stderr
    if ($proc.WaitForExit(300000)) {
        $exit = "exit=$($proc.ExitCode)"
    } else {
        $proc.Kill()
        $exit = 'exit=timeout (killed after 300 s)'
    }
    $exit | Out-File -Encoding ascii (Join-Path $dir "$name-exit.txt")

    # No value may hold a '#': the observation format starts a comment there.
    @(
        "# Native Windows observation manifest, written by run.ps1 during the run"
        "# ($run). SHA256SUMS lists it; replay it with"
        "# cargo xtask m9-check --profile native-windows $name"
        "# once this folder is committed and named by the case's windows-evidence."
        "schema = minwine-m9-observation/1"
        "case = $name"
        "host = GitHub-hosted runner $env:ImageOS $env:ImageVersion ($run)"
        "recorded = $recorded"
        "product = $($reg['ProductName'])"
        "display-version = $($reg['DisplayVersion'])"
        "os-version = $osVersion"
        "os-build = $($reg['CurrentBuild'])"
        "os-ubr = $ubr"
        "build-capture = winver.txt"
        "source = $source"
        "source-revision = $revision"
        "source-revision-basis = built by the build job of the same run on ubuntu-24.04 from $revision with cargo xtask guest-dlls --release and cargo xtask guest-progs; PE builds are not bit-reproducible, so the exe hash is recorded and not matched to a rebuild"
        "exe = $name.exe"
        "exe-sha256 = $exeHash"
        "not-retained = $name.exe"
        $dlls | ForEach-Object { "not-retained = $($_.Name)" }
        "runner = run.ps1"
        "stdout = $name-stdout.txt"
        "stderr = $name-stderr.txt"
        "exit = $name-exit.txt"
    ) | Out-File -Encoding ascii (Join-Path $dir 'observation.txt')

    "--- $name stdout"
    Get-Content $stdout
    "--- $name exit"
    $exit
}
