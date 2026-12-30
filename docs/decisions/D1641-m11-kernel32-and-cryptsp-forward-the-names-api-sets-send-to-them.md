# D1641. M11: kernel32 and cryptsp forward the names that an API set sends to them

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** D1644
- **Superseded by:** —

**Decision.** `kernel32.dll` exports nine more names and `cryptsp.dll` 31, each a forwarder to
the DLL of minwine that has the function.

- `kernel32.dll`: `OpenProcessToken` and `SetThreadToken` (to kernelbase), `CreateProcessAsUserA`
  and `CreateProcessAsUserW` (to advapi32), and `timeBeginPeriod`, `timeEndPeriod`, `timeGetDevCaps`,
  `timeGetSystemTime` and `timeGetTime` (to winmm).
- `cryptsp.dll`: the CryptoAPI functions that advapi32 has gained since D880.

**Why.** An API set names one host DLL. When that DLL lacks a function that another one of
minwine's has, the import gets a thunk that ends the process (D54), although minwine has the
function. Crimson Desert reaches `OpenProcessToken` and `timeGetTime` that way. Windows'
`kernel32.dll` exports all nine (`docs/m11-evidence/msi-install/run-49606840429/`). On Windows
the `time` functions are code of kernel32's own; forwarders load `winmm.dll` at the first
use.

**What stays open.** A comparison of `api/apiset.txt` with every `exports.def` found 85 such names.
The other 45 are not forwarded:
- 30 in kernelbase (`CharLowerA`, `IsCharAlphaW`, `PathMatchSpecW`, `TraceEvent` and others), whose
  functions are in user32, shlwapi and advapi32: a forwarder from kernelbase up to those would
  load the window DLLs into console programs. The functions belong in kernelbase, with the
  forwarders the other way round;
- 3 in cfgmgr32, 6 in shcore, 4 in ucrtbase and 2 in combase, which no known program reaches.

Cases `m11_loader_gaps` and `m11_wow64_loader_gaps`.
