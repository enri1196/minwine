# D1636. M11: ShellExecute starts a program whose working directory is not there

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`ShellExecuteA`, `ShellExecuteW` and `ShellExecuteExW` start a program in the caller's current
directory when `lpDirectory` names no directory: a path that is not there, a file, or an empty
text. `CreateProcessW` goes on refusing such a directory with ERROR_DIRECTORY (267).

**Why.** The launcher of Batman: Arkham City starts the game through .NET's `Process.Start`,
which is `ShellExecuteExW`, with the working directory `Win32`. The vendor's own
`RunLauncher.bat` starts the launcher in `Binaries\Win32`, where no `Win32` is. minwine passed
the directory to `CreateProcessW`, and the launcher's button Play ended in "The directory name
is invalid".

**Inferred, not observed on Windows.** Learn says only that a NULL `lpDirectory` means the
current directory. That a bad one is passed over follows from the vendor's batch file, which
must work on Windows; no native run has shown it, nor which directory the program then gets. A
native run should ask for both.

**Rules out** a change to `CreateProcess`, and a rule for this one game.

Cases: `lost.*` in `m11_shell_execute` and `m11_wow64_execute`.
