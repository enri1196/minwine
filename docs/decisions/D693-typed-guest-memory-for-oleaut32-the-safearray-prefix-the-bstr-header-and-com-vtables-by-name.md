# D693. Typed guest memory for oleaut32: the SAFEARRAY prefix, the BSTR header and COM vtables by name (amends D321)

- **Status:** active
- **Recorded:** 2026-12-04
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** oleaut32's SAFEARRAY, VARIANT and BSTR code reads and
writes guest memory through `#[repr(C)]` structs (D688, the step 7 audit's
§B unit 1). Two of these layouts have no SDK definition. They are typed as
abi on the strength of the behaviour D321 records, and this entry names
their bytes, writers and readers (D688 rule 8):
- the 16 bytes oleaut32 keeps before a SAFEARRAY descriptor,
  `nt_types::abi::SafeArrayPrefix`;
- the 8 bytes before a BSTR's string, `com::bstr::Header`, which combase
  and oleaut32 share.

No byte changes: every block keeps its size, every field its offset, and
every write its bytes.

**The SAFEARRAY prefix.** One heap block holds the prefix (16 bytes), the
descriptor and, for `SafeArrayCreateVector`, the data. `psa` points past
the prefix. Its arm follows the descriptor's `fFeatures`:
- `FADF_HAVEVARTYPE`: the `VARTYPE` as a `DWORD` at `psa - 4`, the 12
  bytes before it zero;
- `FADF_HAVEIID` (`VT_UNKNOWN`, `VT_DISPATCH` arrays): the interface's
  IID in all 16 bytes, from `psa - 16`.

What the native runs show and what they do not:
- **Observed.** Run r5 prints the `DWORD` at `psa - 4` of a `VT_I4`
  vector as 3 (`safearray-vector-i4 ... vt-before=3`), and
  `SafeArrayGetVartype` answers it. m9_com compares both lines.
- **Not observed.** No run reads the IID's place. Putting it at
  `psa - 16` is minwine's choice, made in Task 21 (D321 says only that
  the IID is kept before the descriptor in place of the `VARTYPE`). No
  case checks those bytes, and no minwine code reads them
  (`SafeArrayGetVartype` answers an interface array's type from
  `fFeatures`): a program that reads the IID there is their only reader.
  A probe line and a native run would settle where Windows keeps it.

Its users:
- **Writer:** oleaut32 `safearray.rs` `descriptor`, for
  `SafeArrayCreate`, `SafeArrayCreateVector` and `SafeArrayCopy`.
- **Readers:** oleaut32 `SafeArrayGetVartype` (and `SafeArrayCopy`
  through it), and the program at `psa - 4`.
- **Freer:** `SafeArrayDestroy` frees the block at `psa - 16`, the
  prefix's address. combase's `PropVariantClear` reaches it only through
  oleaut32's `SafeArrayDestroy`.

**The BSTR header.** D321's block: 4 bytes that keep the string at 8 mod
16 (oleaut32 allocates them zeroed; combase does not write them), then
the string's length in bytes as a `DWORD`, then the string and a NUL
unit. Run r5 shows the length at `bstr - 4` (`bstr-alloc ... prefix=10
align=8`). `com::bstr::Header` is the one definition, in the crate both
DLLs already depend on (D688 rule 5), and `com::bstr::HEADER` is its
size.
- **Writers:** oleaut32 `bstr.rs` `make` and combase `errorinfo.rs`
  `bstr_of`.
- **Readers:** oleaut32 `byte_len` (`SysStringLen`, `SysStringByteLen`,
  copies), and the program.
- **Freers:** oleaut32 `free` and combase `bstr_free`, at
  `bstr - HEADER`.

combase's writer still spells the length's offset as a literal; it moves
to the struct with the audit's §B unit 3.

**COM vtables by name.** A method of an object the program gives is read
by name from a vtable struct in `nt_types::abi` (`IUnknownVtbl`, and the
interfaces each unit needs), through guest-common's `vtbl` and `field!`,
never as `read_u64(vtable + 8 * slot)`:
- each struct lists the interface's methods in slot order, the interface
  it derives from first;
- an `IUnknown` method of any interface is read through `IUnknownVtbl`,
  since every vtable starts with it.

The slot numbers then sit in one place, checked by offset asserts written
from the SDK headers. Named constants per DLL would repeat them in each
DLL, and an enum of slots would still need the `8 * slot` arithmetic the
check-lints rule flags. The calls keep their arguments as they are.
Group B's other units (combase, ole32) follow the same form.

**Rules out:** moving the IID or the `VARTYPE`, or writing the prefix's
other bytes, without a native run that shows Windows doing so; a second
definition of the BSTR header in either DLL.
