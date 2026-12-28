# D1494. M11: The PROPVARIANT types that were left are copied and cleared

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** D1495
- **Superseded by:** —

combase's `PropVariantCopy` and `PropVariantClear` take the types that D1487 had left, as Windows does with real values
in native run D12 (52181547404, `docs/m11-evidence/typed/D12/`):

- **`VT_RECORD`**: a copy asks the description for the size, gets a zeroed block of its own, has the description copy
  the fields (`RecordCopy`) and takes a reference to it, in this order. A clear has the description clear the fields
  (`RecordClear`), frees the block and lets the description go. A record without a value has its reference only.
- **`VT_BSTR_BLOB`** is copied and cleared as `VT_BLOB` is, and there are vectors of it.
- **Cleared, though they cannot be copied**: `VT_VARIANT`, 0xFFFF, and `VT_CLSID` with `VT_BYREF` or `VT_ARRAY` answer
  `S_OK`. Of an array the SAFEARRAY is destroyed, of the others nothing is freed.

`com::propvariant` has two plans for this: `plan` for a copy, `plan_to_clear` for a clear.

Inferred, for no run has asked:

- A record without a description cannot be copied (`STG_E_INVALIDPARAMETER`), and a clear frees nothing of it. Nothing
  says how large it is or what its fields are.
- The record's block is CoTaskMem, as every other pointer of a PROPVARIANT is.

64-bit Windows frees what a reference to a `CLSID` points to, and crashes when that is not a block of its own. Its
32-bit twin does not, and we follow that one in both.

Checked by `variant-more` of `m11_typed_combase` and by `com::propvariant`'s tests. On the DLLs before this the part
fails in both widths.
