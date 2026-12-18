# D972. ntdll exports __chkstk, memcmp and memset

- **Status:** active
- **Recorded:** 2026-12-18
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

minwine's ntdll exports `__chkstk`, `memcmp` and `memset`, each an alias of
a routine guest-common's assembly already provides (D11, D103).
`__chkstk = ___chkstk_ms`: both take the size in RAX and keep every
register but R10, R11 and the flags, and neither moves RSP, which is the
contract of MSVC's x64 `__chkstk`. `memcmp` and `memset` are the C
functions of those names.

## Context

`preloader.dll` (D968) imports these three from ntdll, along with
`_snwprintf_s`, `mbstowcs`, `wcsncat` and `wcstoul`. Its error reporter
probes its 0x2040-byte frame with `__chkstk`. Without the export, every
error the packer reports ended in `ntdll.dll!__chkstk is not implemented`
instead of its own message (run am10 in
`docs/m11-evidence/pspc-appmgr/appmgr-trace.txt`). `memcmp` and `memset` are
in Windows' x64 ntdll export list (`api/reference/exports-x64.tsv`).
`__chkstk` is not in that list, but this DLL imports it from ntdll by name
and loads on Windows, so Windows' ntdll has it. That is inferred from the
import, not observed.

## Not done

`_snwprintf_s`, `mbstowcs` and `wcsncat` are still missing from ntdll. The
error reporter calls them before it shows its message, so it still ends
with "not implemented". They are left for a later step, since they only
change how an error is reported.
