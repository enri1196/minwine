# D1120. M11: ShellExecute starts programs, and runas elevates them

- **Status:** active
- **Recorded:** 2026-12-23
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `ShellExecuteA`, `ShellExecuteW` and `ShellExecuteExW` start programs with `CreateProcessW`. A process can be elevated: its token then says so, and nothing else changes. `CreateProcess` hands `STARTUPINFO.wShowWindow` to the child. This replaces D789's and D907's answer that nothing is ever started; their answer for everything that is not a program stays. Decided while continuing the WoW64 work the user asked for on 2026-12-23 (D874's first slice needs a working `ShellExecute`), and flagged for review with it.

## ShellExecute

- A program is a `.exe` or `.com` file, or any file with `SEE_MASK_CLASSNAME` and the class `exefile`, `comfile`, `.exe` or `.com`. Inno Setup starts its `.tmp` copy that way.
- The verbs are none, `open` and `runas`. The file is looked for in the directory asked for (or the current one), on the search path, and under `App Paths`. `.exe` stands in for a missing extension.
- Any other file, verb or URL is `SE_ERR_NOASSOC` with `ERROR_NO_ASSOCIATION`. A type that an installer registers is not looked up yet, and a failure shows no message box.
- A console program gets a new console unless `SEE_MASK_NO_CONSOLE` is given.

## Elevation

Windows runs a program elevated after the user agrees in a UAC prompt. minwine has one user and no security boundary (D89), so there is nothing to protect and nobody to ask: the request is granted.

- A process is elevated when it is started with `runas`, when its creator is elevated, or when its manifest asks for `requireAdministrator`. The last holds however it was started: `CreateProcess` does not fail with `ERROR_ELEVATION_REQUIRED`, which differs from Windows.
- `highestAvailable` does not elevate. The prefix's user is a standard one, whose highest available token is its own.
- An elevated token has the high integrity level (`S-1-16-12288`), `TokenElevation` 1, `TokenElevationType` Full, and Administrators enabled for `CheckTokenMembership` and access checks. Another token has the medium level, 0, and Default. The user's SID is the same in both.
- File, registry and process access do not depend on it.

shell32 asks through minwine's own process attribute `0x2F0E1`, which kernelbase turns into flag 64 of the `MinwineCreateProcess` request. The bootstrap record carries it as `thread_flags` bit 2.

## The show command

The request's former reserved word holds `wShowWindow`, which counts with `STARTF_USESHOWWINDOW`. It crosses in the bootstrap's process section (metadata version 8) and lands in the child's process parameters, where `GetStartupInfo` reads it. `ShowWindow(SW_SHOWDEFAULT)` uses it. Windows also applies it to a program's first `ShowWindow(SW_SHOWNORMAL)`; minwine does not yet.

## Coverage

- Cases `m11_shell_execute` and `m11_wow64_execute` (the same program for x86), self-checking against documentation. No native run was made, so the exact error codes are inferred.
- `shell::execute` and `nt-layer` unit tests.
- By hand: WinMerge's installer restarts itself through `runas`, and its log says "User privileges: Administrative".

## Rules out

- Starting a host program or browser for a document or URL.
- An elevated token by default. Programs that refuse to run as administrator, and ones that offer a "restart as administrator" button, would see a machine where every program is elevated.
