# D37. Process environment details (M2)

- **Status:** active
- **Recorded:** —
- **Milestone:** M2
- **Amended by:** D595
- **Superseded by:** —

These fill in what plan §4.4 leaves open:

- **Image path.** `C:\app\<file name>`. The file name must be a valid Windows file name: no `<>:"/\|?*` or control characters, no trailing dot or space, at most 255 characters.
- **Command line.** argv[0] is the image path, quoted only if it contains a space or tab. CommandLineToArgvW reads argv[0] without escapes, and the path cannot contain a quote. The other arguments are quoted with the documented backslash rules, and a test parser checks the round trip. At most 32766 characters.
- **Environment.** `COMPUTERNAME=MINWINE`, `OS=Windows_NT`, `PATH=C:\Windows\System32;C:\Windows`, `PATHEXT=.COM;.EXE;.BAT;.CMD`, `PROCESSOR_ARCHITECTURE=AMD64`, `SystemDrive=C:`, `SystemRoot=C:\Windows`, `windir=C:\Windows`, `TEMP`/`TMP`/`USERPROFILE=C:\work` (the only writable directory), `USERDOMAIN=MINWINE`, `USERNAME=minwine` and `NUMBER_OF_PROCESSORS`, plus `--env K=V`.
  - `NUMBER_OF_PROCESSORS` is the same count as `PEB.NumberOfProcessors` (the host's available parallelism), as on Windows, where the two never disagree. Programs size thread pools from either one. `--env` may still override it.
  - A later name replaces an earlier one case-insensitively, keeping the first spelling.
  - The block is sorted by uppercased name.
  - Names must not be empty or contain `=` or NUL, and the block is at most 1 MiB.
- **Process parameters.** Normalized, with the strings after the structure. The current directory `C:\work\` sits in a 260-character buffer so it can change in place. `WindowTitle` is the image path. `DllPath`, `DesktopInfo`, `ShellInfo` and `RuntimeData` are empty. `ConsoleHandle` is NULL until a console object exists. The std handles are the placeholders 4, 8 and 12 (`docs/abi.md`), and the current directory handle is NULL until M3.
- **PEB.** `ImageBaseAddress`, `ProcessParameters`, the version (10.0.19045, `OSPlatformId` 2), `ImageSubsystem` and `NumberOfProcessors` (the host's available parallelism). `Ldr` (M4) and `ProcessHeap` (M3) are NULL.
- **Client ids.** `ClientId` holds synthetic, Windows-style ids, never host pids or tids. As on Windows, processes and threads share one id namespace: multiples of 4, never 0 (Idle) or 4 (System). In M2 the process is 8 and the main thread 12 (`runtime::process::PROCESS_ID`, `MAIN_THREAD_ID`). M3's broker takes over assigning them, so `GetCurrentProcessId` (from the TEB) and `NtQueryInformationProcess` (from the broker) agree by construction. The host pid and tid stay internal (`CallCtx`). They would tell untrusted code about the host, and from M9 they are meaningless inside the pid namespace. Fixed ids also keep goldens stable.
