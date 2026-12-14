# D879. M11: `dnsapi.dll` is a known DLL that is synthesized and fails closed (amends D54)

- **Status:** active
- **Recorded:** 2026-12-14
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`dnsapi.dll` is added to `docs/known-dlls.txt` with the `synth` flag. When a
program statically imports it and minwine does not ship it, the loader
synthesizes a header-only module, as D54 does for the other known DLLs. Each
import from it is a fail-closed thunk: it logs `dnsapi.dll!<name>` and ends
the process with `STATUS_NOT_IMPLEMENTED` if called. The launch logs
`dnsapi.dll is not available; its functions fail closed` once.

## Why

The test program stops at its launch with `minwine: dnsapi.dll not
found`. A DLL in the program's folder imports `DnsQuery_W` and `DnsFree`
from `DNSAPI.dll` as a static import (checked with the MinGW objdump), so
the loader refuses to start the program. Windows ships
`dnsapi.dll` in System32; minwine does not, and the Visual C++ redistributable
does not provide it. Without the synthesized module the program cannot start
even when it never looks a name up.

## What it does not do

- It does not implement DNS. `DnsQuery_W` and `DnsFree` are not implemented;
  a program that calls them is terminated visibly, as any other unimplemented
  import is (invariant 5).
- It does not synthesize other DLLs. The list in `docs/known-dlls.txt` stays
  the rule for which missing DLLs are stood in for. `api/reference` lists
  1169 DLLs from mingw-w64's import libraries, which include third-party
  names, so it is not a list of Windows system DLLs and is not used here.
- It does not apply to `LoadLibrary`, which still reports the DLL as not found.

## Rules out

- Synthesizing every DLL a program imports and minwine lacks, without a list.
  That would hide a missing DLL the program needs from the user's own folder.
- Implementing DNS as a success stub.
