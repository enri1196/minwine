# D56. DOS paths follow Windows 10 (M4)

- **Status:** active
- **Recorded:** —
- **Milestone:** M4
- **Amended by:** D1426
- **Superseded by:** —

Answered by the user: full Windows 10 rules, in `rtl::path`, used by ntdll's `Rtl*Path*` functions and so by every kernelbase path function.

- `/` and `\` are separators and runs of them collapse. `.` goes, and `..` removes the previous component but never the root (`C:\`, `\\server\share\`, `\\.\`, `\\?\`).
- The last component loses its trailing dots and spaces. Another component that ends in a single dot (`b.`, not `b..`) loses that dot, as Windows documents. The oracle removes one dot from `a..` as well; Windows does not, so `k32_selfcheck` covers it.
- The DOS device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`-`COM9`, `LPT1`-`LPT9`, `CONIN$`, `CONOUT$`) name the device in any directory and with any extension, as before Windows 11.
- `\\?\` paths pass to `\??\` unchanged, `\\.\` paths are normalized first, and UNC paths become `\??\UNC\`. `/` alone is the current drive's root (the oracle says `Z:\`, so that case is in `k32_selfcheck`). Another drive's current directory is its root: there are no `=X:` variables.
- Wildcards follow `FsRtlIsNameInExpression` (`*`, `?`, and `DOS_STAR`, `DOS_QM`, `DOS_DOT`), and `FindFirstFile` translates Win32 patterns into them as Windows does (`*.*` is `*`; `?` is `DOS_QM`; `*` before a dot is `DOS_STAR`; a dot before `?`, `*` or the end is `DOS_DOT`).
- `RtlGetFullPathName_UEx` returns the length and writes the path type, as the oracle and ReactOS have it (phnt's `NTSTATUS` prototype is not what it does). `RtlGetLongestNtPathLength` is 277.
