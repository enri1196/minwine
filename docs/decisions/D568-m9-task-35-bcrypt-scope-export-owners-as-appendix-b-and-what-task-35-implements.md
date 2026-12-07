# D568. M9 Task 35: bcrypt scope, export owners as Appendix B, and what Task 35 implements

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D736
- **Superseded by:** —

**Decision.** The owners of `bcrypt.dll`'s 64 exports are those of plan
Appendix B (`docs/m9-implementation-tasks.md`), and the ledger's rules are
corrected to match. Task 35 implements Appendix B's nine Task 35 exports in
a new guest `bcrypt.dll`, the `\Device\CNG` device object and the
`NtDeviceIoControlFile` call they need (D571), and nothing else: no
operation of Tasks 36 to 39 and no crypto crate. Recorded in slice 1,
before any code of the task.

**Context** (slice 0, `master` at f46ba4f; the orientation is in Task 35's
execution record):
- `api/reference/exports-x64.tsv` has exactly 64 `bcrypt.dll` exports, the
  same names as Appendix B (checked again in slice 1 with a sorted
  comparison).
- The ledger's five `bcrypt-*` rules, written in Task 01, disagreed with
  Appendix B for nine names and listed `BCryptSetContextFunctionProperty`
  twice. No decision chose that split: D224 only gives the 64 rows to
  Tasks 35 to 39, and D195 makes the whole DLL M9 scope. Task 35's first
  instruction says Appendix B governs.
- `BCryptGenRandom` blocks two corpus programs, python among them (D194);
  `bcryptprimitives.dll!ProcessPrng` blocks three but stays M11 (D195).
  Notepad++ and OpenTTD, selected targets, import bcrypt (D242).

**1. Owners** (`docs/m9-scope-rules.tsv`, regenerated
`docs/m9-api-scope.tsv`):

| Task | Rows | Moved to it by this decision |
|---|---:|---|
| 35 | 9 | — (loses BCryptDestroyKey, BCryptDuplicateKey, BCryptProcessMultiOperations, GetRngInterface) |
| 36 | 11 | BCryptProcessMultiOperations (loses BCryptDeriveKey, GetHashInterface) |
| 37 | 7 | BCryptDestroyKey, BCryptDuplicateKey (loses GetCipherInterface) |
| 38 | 8 | BCryptDeriveKey (loses the three asymmetric Get*Interface exports) |
| 39 | 29 | the six Get*Interface exports |

The duplicate `BCryptSetContextFunctionProperty` alternative is removed
from `bcrypt-config`. Every row keeps target M9 and disposition `M9`.
A new rule `bcrypt-cng-device` gives Task 35 ntdll's
`NtDeviceIoControlFile` and `ZwDeviceIoControlFile` (target `later`, so
`M9-bounded`): they were `post-M9`, and Task 35 needs them for Windows'
own entropy path (the user's answer of 2026-11-30, D571).

**2. What Task 35 implements.** `BCryptOpenAlgorithmProvider`,
`BCryptCloseAlgorithmProvider`, `BCryptGetProperty`, `BCryptSetProperty`,
`BCryptEnumAlgorithms`, `BCryptEnumProviders`, `BCryptFreeBuffer`,
`BCryptGetFipsAlgorithmMode` and `BCryptGenRandom`, over the object model
of D569, the algorithm matrix of D570, the entropy path of D571 and the
FIPS answer of D572. Plumbing it adds: syscall `NtDeviceIoControlFile`
(nt-types, nt-abi, nt-layer, ntdll with its `Zw` alias), the
`\Device\CNG` object in nt-layer, a getrandom wrapper in `crates/sys`, a
new crate `crates/cng` (D569), a guest DLL `guest-dlls/bcrypt` with a base
address in `docs/abi.md`, and the registry seed for the FIPS key if the
probe shows Windows has it (D572).

**3. The DLL exports only what is implemented.** `bcrypt.dll`'s
`exports.def` lists the nine names at the end of Task 35. The other 55
stay absent until their owning task adds them: a program importing one
statically gets the loader's logging thunk, and `GetProcAddress` returns
NULL (invariant 5). Their `api/status.txt` rows stay `missing`. A success
stub for any of them is not allowed.

**4. Not changed by Task 35.**
- `bcryptprimitives.dll` and `ProcessPrng` stay M11, and advapi32's
  `SystemFunction036` (RtlGenRandom) stays post-M9 (D195). Both may later
  reuse D571's device; this task does not move them.
- kernelbase's `DeviceIoControl` keeps D302's answer for device types
  other than the file system's. Routing those codes to the new
  `NtDeviceIoControlFile`, as Windows does, belongs to `DeviceIoControl`'s
  owner (Task 17's row) or a later task, and needs its own entry.
- No API set contract maps to `bcrypt.dll` in `api/apiset.txt` (the only
  CNG contract, `ext-ms-win-cng-rng-l1-1-1`, maps to `bcryptprimitives.dll`,
  M11), so none is added.

**What this rules out.** Implementing another task's export early,
exporting unimplemented names, a crypto dependency in Task 35, and moving
`ProcessPrng` or `RtlGenRandom` as a side effect.
