# M9 Task 46 step 1: where each program stops after the absent DLLs

Runs of 2026-12-07 (UTC), on `master` at `fbfa440e` with step 1's working
tree. Absent DLLs (D735) are written into System32 by `cargo xtask
guest-dlls`. The step implements msimg32, sensapi, wininet's
`InternetCrackUrlA/W`, userenv's `GetUserProfileDirectoryW` and
bcryptprimitives' `ProcessPrng` (D736, D737). Each target was run once,
from fresh staging, with `cargo xtask targets run <id> --engine minwine`
(D733's owned headless sway, null audio drivers). Its `metadata.json`,
`result.json` and each run's `stdout` and `stderr` are copied unedited
from `target/targets-run/<id>/<run>/` into `targets/<id>/<run>/`.

The corpus programs were run with `corpus/corpus_run.sh`, which stages a
`tests/conformance/corpus-<name>` case the way `cargo xtask conformance`
does (same prefix layout, work directory, inputs, arguments and D41
fixture environment) and runs `target/debug/minwine run` once. The
runner was needed because `conformance` skips a case whose corpus entry
carries `needs=M9` or `needs=M11`, even when the case is named. Each
program's `stdout`, `stderr` and `exit` are in `corpus/corpus-<name>/`.
"Golden" in the table compares them with the case's `expected/` files,
as the conformance runner would.

A trap is the runtime's fail-closed thunk line, `<dll>!<function> is not
implemented: terminating with STATUS_NOT_IMPLEMENTED` (D54). The runner
reports the process's end as "ended 2". Nothing was implemented for any
of these stops. They are the next slice's list, to be planned with the
user.

## Selected targets (D242)

| Target | Before (Task 45) | Now: where it stops | Kind |
|---|---|---|---|
| chocolate-doom `timedemo` | `dsound.dll` not found | `ucrtbase.dll!wctype` | missing function in a DLL we have (through `api-ms-win-crt-*`) |
| sumatrapdf `bench` and `gui` | `winspool.drv` not found | `kernel32.dll!IsDBCSLeadByte` | missing function in a DLL we have |
| openttd `month` | `opengl32.dll` not found | crash: `unhandled SIGSEGV at rip=0x3FF80C001E5D, fault address 0xA0FD8 (stack overflow); exiting with 0xC00000FD`, after SDL chose its Wayland driver and the app identity line | crash. The address is in oleaut32's import wrapper of combase's `GetErrorInfo` (`x86_64-w64-mingw32-nm`), and the fault is a stack overflow. The caller was not identified |
| notepad-plus-plus `edit` | `wintrust.dll` not found | `shlwapi.dll!PathIsNetworkPathW` | missing function in a DLL we have |

No target reached a function of an absent DLL before stopping, and no
`GetProcAddress` lookup in an absent DLL was logged.

## The seven `needs=M9` corpus programs (and the two `needs=M11` ones for the record)

| Program | Before (static-import closure) | Now | Golden |
|---|---|---|---|
| fd | `bcryptprimitives.dll`, `userenv.dll` missing | pass, exit 0 | stdout, stderr and exit equal |
| 7za | (no missing DLL) | `kernel32.dll!GetProcessAffinityMask` | exit 2, expected 0 |
| busybox64u | `secur32.dll`, `ws2_32.dll` missing | `advapi32.dll!CryptAcquireContextA` | exit 2, expected 0 |
| bat | `bcryptprimitives.dll`, `secur32.dll`, `userenv.dll`, `ws2_32.dll` missing | pass, exit 0 | stdout, stderr and exit equal |
| lz4 | (no missing DLL) | pass, exit 0 | stdout, stderr and exit equal |
| ninja | (no missing DLL) | `kernel32.dll!QueryInformationJobObject` | exit 2, expected 0 |
| python | `ws2_32.dll` (by ordinal; D54's stand-in already served it) | pass, exit 0 | stdout, stderr and exit equal (also `cargo xtask conformance corpus-python`: ok; it has no `needs=` tag) |
| rg (`needs=M11`) | `bcryptprimitives.dll`, `userenv.dll` missing | pass, exit 0 | stdout, stderr and exit equal |
| gojq (`needs=M11`) | (no missing DLL) | `kernel32.dll!WerGetFlags` | exit 2, expected 0 |

"Before" lists the DLLs the static-import closure found missing from
`target/guest/system32` before this step. ws2_32, secur32 and userenv
are also in `docs/known-dlls.txt`, so D54's synthesized stand-in already
let a static import of them load. bcryptprimitives was not on that list,
so it blocked fd, bat and rg.

The `needs=` tags are unchanged. Task 46 item 4 removes a tag only after
the program's approved run passes from a fresh prefix, and only on the
user's decision. These runs are one each, with this step's runner script
rather than `conformance`.

## Files

- `targets/<id>/<run>/`: `metadata.json`, `result.json`,
  `runs/<run>/{stdout,stderr}`.
- `corpus/corpus-<name>/{stdout,stderr,exit}` and `corpus/corpus_run.sh`.
