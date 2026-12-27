# D1423. M11: what Windows answered about the first small DLLs

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** Native run L1 (`docs/m11-evidence/typed/L1`, run 52143568863) answers what D1420 inferred. A PC without a TPM answers `TBS_E_TPM_NOT_FOUND` to `Tbsi_Context_Create` whatever version is asked for, so tbs.dll looks for the TPM before it looks at the version. The rest of D1420 stays.

**Shown by the run, in both widths.**
- `ProcessPrng`: one fault, which is the write with its address, and the call goes on and fills the buffer once the program's handler has made it writable.
- `DsMakeSpnA` with its result over one of its strings gives the right name.
- `DsGetSpnA` with a name that changes meanwhile gives the names as they were first. Its strings are not in the block of the array, or not in the process heap. A program cannot rely on either, so ours stay in one block, and the test asks for the names and for a whole heap instead.
- ncrypt.dll's answers to a NULL handle are the same as ours. So are tbs.dll's to NULL arguments.
- The tables of secur32 are writable.

**Differences that stay.**
- The pages of secur32's tables are `PAGE_READWRITE` in Windows and `PAGE_WRITECOPY` here. Windows' DLL has written them before a program asks, ours are in the image as they are. A program can write either.
- Eight functions of the ANSI table are others than the wide table's in Windows (those that take or give strings), and here each has the same address as its twin. No package is installed (D779), so both do the same and the compiler makes one of them.

**Not shown.** The runner has no TPM. What tbs.dll answers for an unknown version when there is one, and for a context that is closed while a call uses it, stays inferred.

**Checks.** `m11_first_dlls` and `m11_wow64_first_dlls`: the old ntdsapi.dll fails `spn.changed.first` in both widths, and `tbs.no-tpm-before-the-version` is asked where there is no TPM (tried here with the device hidden). With the change `m11_first_dlls_probe` prints what the run has, but for the two differences above.
