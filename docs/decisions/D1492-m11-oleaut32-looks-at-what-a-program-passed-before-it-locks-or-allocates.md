# D1492. M11: oleaut32 looks at what a program passed before it locks or allocates, and follows a VARIANT as Windows does (amends D1489)

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** What the review of D1489 found is repaired by the answers of native run D24 (52278536349).

- **Locks.** `SafeArrayPutElement` reads the first and the last byte of a string, the table of an object, and the same of what a VARIANT has, before it locks the array. A program that catches the crash finds the array unlocked. Windows leaves its lock; nobody can want that, so the check is ours (`bad-values`). An array whose own elements are bad is still locked after a crash in `SafeArrayCopy`, as on Windows, once.
- **Blocks.** A string is looked at before the block for its copy is made: `SysAllocStringLen`, `SysAllocStringByteLen`, `VariantCopy` and `VarBstrCat` lose nothing (`bad-sources`). The two reads cost 0.1 to 0.4 ns of 15 to 27.
- **One look.** `SafeArrayCopy` reads the array's features once. A program that sets the flag of records meanwhile cannot make the copy take an interface's id for a description. No test shows it: the program that does it asks for a crash with other timing.
- **VARIANTs in VARIANTs.** `VariantCopyInd` follows one level. A type that nobody knows is `DISP_E_BADVARTYPE` by itself and `E_INVALIDARG` behind `VT_BYREF`; a reference to an array is copied whatever its elements are said to be; a record without a description is `E_INVALIDARG`, for `VariantCopy` too. `VariantChangeType` has `DISP_E_BADVARTYPE` for the first two, and `DISP_E_TYPEMISMATCH` when both types are references. The table is in `types`.

A record is copied as before: its description is asked for the size and for the copy, and gets its reference then. That is Windows' order (runs D11 and D12), so a description that goes away meanwhile is not held first, unlike in the array functions, where Windows holds it.
