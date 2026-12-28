# D321. M9 Task 21: oleaut32's BSTR, VARIANT and SAFEARRAY subset, and the ole32 functions programs reach

- **Status:** active
- **Recorded:** 2026-11-15
- **Milestone:** M9
- **Amended by:** D373, D399, D693, D1480, D1481, D1489
- **Superseded by:** —

**Decision.** oleaut32 exports, at Windows' ordinals, the BSTR, VARIANT,
SAFEARRAY and error-information functions the ledger's `bstr-variant` rule
names plus what the selected targets import (the user's call, 2026-11-15:
notepad++ 8.9.9, SumatraPDF 3.6.1 and OpenTTD 15.3 import oleaut32
ordinals 2, 4, 6, 7, 8, 9, 26, 149, 150, 200, 201 and 411, 7za also 10),
and the SAFEARRAY functions those need. ole32's own functions that the
targets import are implemented as measured, except `DoDragDrop`, which
stays a missing export for Task 26 (the user's call, 2026-11-15). Every
value is from the native probe runs r3 to r5
(`docs/m9-evidence/task21-com-probe-r{3,4,5}-windows/`).

**Exports and ordinals** (run r2): `SysAllocString` 2, `SysReAllocString`
3, `SysAllocStringLen` 4, `SysReAllocStringLen` 5, `SysFreeString` 6,
`SysStringLen` 7, `VariantInit` 8, `VariantClear` 9, `VariantCopy` 10,
`VariantCopyInd` 11, `VariantChangeType` 12, `SafeArrayCreate` 15,
`SafeArrayDestroy` 16, `SafeArrayGetDim` 17, `SafeArrayGetElemsize` 18,
`SafeArrayGetUBound` 19, `SafeArrayGetLBound` 20, `SafeArrayLock` 21,
`SafeArrayUnlock` 22, `SafeArrayAccessData` 23, `SafeArrayUnaccessData`
24, `SafeArrayGetElement` 25, `SafeArrayPutElement` 26, `SafeArrayCopy`
27, `SafeArrayGetVartype` 77, `VariantChangeTypeEx` 147,
`SysStringByteLen` 149, `SysAllocStringByteLen` 150, `GetErrorInfo` 200,
`SetErrorInfo` 201, `CreateErrorInfo` 202, `SafeArrayCreateVector` 411.
The three error-information functions are oleaut32's own exports over
combase's per-thread state (D318).

**BSTR.** A BSTR is a process-heap block: a 4-byte byte length, the
string, a NUL unit; the pointer is 8 mod 16. `SysAllocString(NULL)` is
NULL; `SysAllocStringLen(NULL, n)` and `SysAllocStringByteLen(NULL, n)`
allocate without copying and terminate; `SysAllocStringByteLen` with an
odd count keeps the bytes and adds two zero bytes. A size whose block
(bytes + 6, rounded up to 16) does not fit in 32 bits is NULL.
`SysStringLen`/`SysStringByteLen` of NULL are 0; `SysFreeString(NULL)`
does nothing. `SysReAllocString(&b, NULL)` frees `b`, sets it to NULL and
returns TRUE; `SysReAllocStringLen(&b, NULL, n)` keeps the old content
up to `n`; a source inside the old string works; a NULL `&b` faults; a
NULL `b` allocates. Windows' BSTR cache (a freed block handed back to the
next allocation of its size) is not modelled: the process heap's own
reuse decides.

**VARIANT.** `VariantInit` zeroes all 24 bytes. `VariantClear` frees what
the type owns (BSTR, interface `Release`, SAFEARRAY), sets `vt` to
`VT_EMPTY` and leaves the other bytes; a type it does not know is
`DISP_E_BADVARTYPE` and nothing changes; NULL faults. `VariantCopy`
clears the destination, copies BSTRs and arrays deeply, `AddRef`s
interfaces, copies `VT_BYREF` shallowly; `VariantCopyInd` dereferences
one level and copies deeply; a source copied onto itself is unchanged.
`VariantChangeType(Ex)` converts among the scalar types (the probe
measured I2, I4, I8, UI1, UI4, R4, R8, BOOL, BSTR, CY, DATE, ERROR, EMPTY
and NULL; I1, UI2, UI8, INT and UINT follow the same documented rules)
with Windows' rules: round half to even, range
overflow `DISP_E_OVERFLOW`, `TRUE` as -1 (0xFF as UI1), I4 and UI4
reinterpreted between each other, NULL only to NULL, ERROR only to ERROR,
anything to EMPTY or NULL; BSTR to a number trims spaces, takes a sign,
the locale's decimal and thousands separators (thousands separators are
dropped wherever they are), an exponent and `&H` hexadecimal, and
`True`/`False`/`#TRUE#`/`#FALSE#` to BOOL; numbers to BSTR in the
shortest form with 15 significant digits for R8 (7 for R4), `1E+20`
style exponents; BOOL to BSTR `-1`/`0`, `True`/`False` with
`VARIANT_ALPHABOOL`; DATE to BSTR through kernelbase's date and time
formats (a whole day without its time, day 0 without its date); a
`VT_BYREF` source is dereferenced; a target with `VT_BYREF`, `VT_ARRAY`
or an interface type is `DISP_E_TYPEMISMATCH`, an unknown type
`DISP_E_BADVARTYPE`; converting in place works. Two limits, visible and
recorded `partial`: BSTR to DATE (Windows parses dates and times in the
locale's forms) is `E_NOTIMPL`, and only the locales kernelbase has
(D183: English (United States), the user and system defaults) are
accepted; another LCID is `E_INVALIDARG`, where Windows formats with that
locale's data (run r5: German separators and `Wahr`).

**SAFEARRAY.** One allocation holds the descriptor and, for
`SafeArrayCreate(Vector)`, its data; `SafeArrayCreateVector` sets
`FADF_CREATEVECTOR`; a `VARTYPE` is kept before the descriptor
(`FADF_HAVEVARTYPE`), an interface array's IID instead (`FADF_HAVEIID`);
`FADF_BSTR`, `FADF_UNKNOWN`, `FADF_DISPATCH` and `FADF_VARIANT` mark owned
elements, which `Put`/`GetElement` copy (BSTR, VARIANT) or `AddRef` and
`Destroy` frees. Bounds are stored in reverse order (the last dimension
first). An index or dimension outside the bounds is `DISP_E_BADINDEX`;
destroying a locked array `DISP_E_ARRAYISLOCKED`; unlocking an unlocked
one `E_UNEXPECTED`; `VT_EMPTY`, an unknown type or zero dimensions give
NULL; NULL arrays are `E_INVALIDARG` except `SafeArrayDestroy(NULL)`,
which is `S_OK`. `SafeArrayCopy` makes a plain copy (no
`FADF_CREATEVECTOR`).

**Error information.** One error object per thread, without needing an
apartment: `SetErrorInfo` keeps a reference (NULL clears),
`GetErrorInfo` hands it over and clears it, `S_FALSE` with NULL when
there is none; a nonzero reserved argument is `E_INVALIDARG`, as is a
NULL out-pointer. `CreateErrorInfo` makes an object answering
ICreateErrorInfo and IErrorInfo, keeping the description, source, help
file, help context and GUID.

**The HGLOBAL stream** (combase, ole32 forwards). `CreateStreamOnHGlobal`
over a new or a caller's moveable or fixed HGLOBAL (its size is the
stream's), freed at the last release only with `fDeleteOnRelease`;
`Read`/`Write`/`Seek`/`SetSize`/`CopyTo`/`Commit`/`Revert`/`Stat`/`Clone`
as measured: seeking before the start or with an unknown origin is
`STG_E_SEEKERROR` (`0x80030019`), reading past the end returns 0 bytes,
`SetSize` keeps the position, a clone shares the data and starts at the
original's position, `LockRegion`/`UnlockRegion` are
`STG_E_INVALIDFUNCTION`, `Stat` is type `STGTY_STREAM` with mode and lock
types 0 and no name, whatever the flag. `GetHGlobalFromStream` of another
object or NULL is `E_INVALIDARG`.

**ole32's own functions.** `OleInitialize` is `CoInitializeEx(STA)` plus
a count of its own (a non-NULL argument `E_INVALIDARG`, in the MTA
`RPC_E_CHANGED_MODE`); `OleUninitialize` undoes one of each. `OleRun`
calls `IRunnableObject::Run` when the object has it, else `S_OK`; NULL is
`E_INVALIDARG`. `ReleaseStgMedium` releases the medium by its type
(`GlobalFree`, `Release` of a stream or storage, `DeleteFileW` and
`CoTaskMemFree` of a file name; GDI handles are Task 24's and are left)
or, with `pUnkForRelease`, releases that instead; it sets `tymed` to
`TYMED_NULL` and leaves the handle field. `RegisterDragDrop` keeps one
reference to the target per window, without asking it anything
(`DRAGDROP_E_ALREADYREGISTERED`, `DRAGDROP_E_INVALIDHWND` for an invalid
or NULL window, `E_INVALIDARG` for a NULL target; an STA from
`CoInitialize` is enough); `RevokeDragDrop` releases it
(`DRAGDROP_E_NOTREGISTERED`). No drop is ever delivered before Task 26.
Windows keeps the registration in the window property
`OleDropTargetInterface`; minwine's user32 has no window properties yet,
so ole32 keeps its own table, and a program reading that property does
not find it (recorded).

**Rules out:** a BSTR cache; date parsing guessed from one locale's
format; claiming locales kernelbase does not have; a success stub for
`DoDragDrop`.
