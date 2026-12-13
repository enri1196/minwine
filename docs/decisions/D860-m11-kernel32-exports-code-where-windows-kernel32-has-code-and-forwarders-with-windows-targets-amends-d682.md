# D860. M11: kernel32 exports code where Windows' kernel32 has code, and forwarders with Windows' targets (amends D682)

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** Each name minwine's kernel32 shares with Windows' kernel32
has the export kind Windows gives it.

- **A name that is code in Windows' kernel32** is code in minwine's. Where
  minwine's function is kernelbase's or ntdll's, the entry is kernel32's
  own label `k32_Name`, which jumps through kernel32's import of `Name`.
- **A name Windows' kernel32 forwards to `NTDLL.X` or `kernelbase.X`** is a
  forwarder with that exact target string.
- **A name Windows forwards to an API set** (`api-ms-win-core-*`) is a
  forwarder to `kernelbase.X`, the set's host. This is the one place where
  the target string differs.
- **Names Windows' kernel32 lacks** keep their earlier form.

`exports.def` is the table. guest-build generates the labels from its
`Name = k32_Name` lines (`import_entries`, into `$OUT_DIR/entries.s`), so
hand lists of `own_entry! { import "k32_": ... }` are no longer written for
kernel32. This amends D682 item 6 ("one `own_entry!` macro"): for an
import entry of kernel32, the alias line in `exports.def` is the single
definition, and the generator writes the same instruction the macro writes.
Other DLLs keep `own_entry!`.

Five kernelbase exports follow Windows' kernelbase too: `ExitThread`,
`FlushProcessWriteBuffers`, `GetCurrentProcessorNumber`,
`GetCurrentProcessorNumberEx` and `RestoreLastError` become forwarders to
the same `NTDLL.` functions that kernel32's now name. The run shows both
DLLs forward them there, so kernel32's and kernelbase's addresses are equal
on Windows. m11_sysinfo's `flush-kernelbase-same-address` (D832) checks
exactly that, and it would fail if kernel32 forwarded to ntdll while
kernelbase kept code of its own. Each removed kernelbase function only
called the ntdll function or did the same thing; kernelbase's own callers
of `ExitThread` (`DeleteFiber`, `FreeLibraryAndExitThread`) call an
internal `exit_thread`.

`cargo xtask api-status` reads an import entry without a status line of
its own as a forwarder to the function its label jumps to (kernelbase's,
or else ntdll's). Its status is that function's, as it was when the entry
was a forwarder. The older entries keep their own kernel32 lines.

## Evidence

Native run 49113584341 of `m11-three-games-windows` (windows-2025, build
26100, head 20937e5a) ran `m11_exports_probe`. Its output is filed unedited
under `docs/m11-evidence/three-games/run-49113584341/`. The probe walks the
export directories of kernel32, kernelbase and ntdll. An export is a
forwarder when its RVA falls inside the export directory. Code that starts
with `48 FF 25 disp32` is a stub jumping through an import slot, and the
probe names the module that slot points into.

| kernel32 | Windows 26100 | minwine before | minwine after |
|---|---|---|---|
| named exports | 1692 | 902 | 903 |
| forwarders | 211 (77 NTDLL, 52 kernelbase, 82 API set) | 791 | 121 |
| code: import stubs | 821 (778 to kernelbase with the same name, 15 to kernelbase with another name, 12 + 9 to ntdll, 7 to kernel32) | 59 | 730 |
| code: other | 660 | 52 | 52 |

Before this change, 671 of the 893 shared names had the wrong kind: names
that are code in Windows were forwarders to kernelbase or ntdll. A program
then sees that `GetProcAddress(kernel32, X)` equals
`GetProcAddress(kernelbase, X)`; on Windows the two differ. Another 31
Windows NTDLL forwarders went to kernelbase, among them the `Tp*` functions,
`ExitThread`, `FlushProcessWriteBuffers`, `GetCurrentProcessorNumber(Ex)` and
`RestoreLastError`. They now name Windows' ntdll function
(`NTDLL.RtlExitUserThread`, `NTDLL.NtFlushProcessWriteBuffers`,
`NTDLL.RtlRestoreLastWin32Error`, ...).

After the change, the conformance case `m11_exports` finds no kind
mismatch among the 894 shared names. All 73 NTDLL forwarders and 10
kernelbase forwarders match Windows' strings exactly.

## What stays different (reported, not changed)

- **29 API-set forwarders** go to `kernelbase.X` instead of
  `api-ms-win-core-...X`. A forwarder to an API-set name would need the
  loader to resolve API sets in forwarder strings. kernelbase already hosts
  each set, so the address a program gets is the same.
- **Six import stubs** (`HeapFree`, `QueryPerformanceCounter`,
  `QueryPerformanceFrequency`, `QueryUnbiasedInterruptTime`, `SetLastError`,
  `uaw_wcsicmp`) jump to kernelbase. On Windows they jump to ntdll, where
  Windows' kernelbase forwards those names. minwine's kernelbase has its own
  code for them.
- **Four Rtl entries** (`RtlCopyMemory`, `RtlFillMemory`, `RtlVirtualUnwind`,
  `RtlVirtualUnwind2`) are Windows code and minwine stubs to ntdll.
- **146 names** are real code in Windows' kernel32 (not stubs) but stubs to
  kernelbase in minwine. Two are the other way round: `GetStringTypeExA` and
  `ProcessIdToSessionId` are Windows stubs to kernelbase and kernel32's own
  Rust code in minwine. A program can tell only by disassembling them.
- **798 names** exist only in Windows' kernel32. Nine exist only in
  minwine's (the XState functions `CopyExtendedContext`,
  `GetEnabledExtendedFeatures`, `GetExtendedContextLength`,
  `GetExtendedFeaturesMask`, `InitializeExtendedContext`,
  `LocateExtendedFeature`, `LocateLegacyContext` and
  `SetExtendedFeaturesMask`, plus `IsTimeZoneRedirectionEnabled`). Each name
  is added or removed when a program needs it, under its own task.
- **kernelbase and ntdll** were compared too:
  - kernelbase: after the five forwarders above, 7 Windows NTDLL forwarders
    are still code in minwine: `ExitProcess`, `FlsGetValue2`, `HeapFree`,
    `QueryPerformanceCounter`, `QueryPerformanceFrequency`,
    `QueryUnbiasedInterruptTime` and `SetLastError`. Five Windows stubs to
    ntdll are code too. 84 names exist only in minwine and 1180 only in
    Windows.
  - ntdll: 1841 names exist only in Windows.

  This decision makes no other change to those DLLs.

## Consequences

- The earlier hand lists are now `exports.def` lines and are no longer
  written in Rust: D730 (write watches), D832 item 6 (the registry
  functions) and D667 item 1 (the UI-language and MUI entries). Their
  behaviour is unchanged.
- **Adding a kernel32 export** follows the run. Write `Name = k32_Name`
  when Windows has code and kernelbase implements it, `Name` when kernel32
  implements it in Rust, and Windows' forwarder string when Windows
  forwards. guest-build links the label's `__imp_Name` from the import
  libraries kernel32 already uses (ntdll, kernelbase), and a missing one is
  a link error.
- `m11_exports` (oracle = no) replays the probe against the run's kernel32
  rows, so a later `exports.def` edit that changes a shared name's kind
  fails the case.

This rules out forwarding a kernel32 name to kernelbase because that is
shorter when Windows exports it as code. It also rules out hand-written
`own_entry!` import lists for kernel32.
