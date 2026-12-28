# D1487. M11: PropVariantCopy copies a BSTR up to its NUL and leaves the destination after a failure

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1494
- **Superseded by:** —

combase's `PropVariantCopy` and `PropVariantClear` do what Windows does in native run D9 (52177297165,
`docs/m11-evidence/typed/D9/`, both widths alike). D907 had inferred parts of the first, and D435 had taken parts of
the second from Wine.

What was wrong, and what Windows does:

| case | D907 or D435 | Windows |
|---|---|---|
| copy of a `BSTR` with a NUL in it | by its count, NULs included | up to the first NUL, also in a vector and in a vector of variants |
| copy of a `BSTR` with an odd count | the odd count | the last byte with a zero is a unit |
| copy of a type that is not known | `STG_E_INVALIDPARAMETER` | `DISP_E_BADVARTYPE`; `STG_E_INVALIDPARAMETER` for `VT_VARIANT` alone and for vectors of `VT_EMPTY`, `VT_NULL`, `VT_BLOB` to `VT_BLOB_OBJECT` and `VT_VERSIONED_STREAM` |
| the destination after a failed copy | zeroed | as it was, also when an element deep in a vector is the reason |
| copy of a blob with a size and no data | copied | `STG_E_INVALIDPARAMETER` |
| copy of a vector of no elements | a block | no block |
| clearing a vector of variants, one of a type that is not known | `S_OK` | `STG_E_INVALIDPARAMETER`; all are cleared and the vector is zeroed |
| `VT_ARRAY` of `VT_I8`, `VT_UI8`, `VT_RECORD` | refused | known |
| `VT_BYREF` of `VT_EMPTY`, `VT_NULL`, the strings, `VT_FILETIME` to `VT_VERSIONED_STREAM` | known | refused |

What D907 and D435 had right: the copies are deep, an object gets a reference, a type that is not known is
`STG_E_INVALIDPARAMETER` for `PropVariantClear` and zeroed, `FreePropVariantArray` goes on after one.

**An odd `BSTR`.** Native run D6 (52162518846) shows three zero bytes after an odd count. The block had room for two,
and the third was whatever followed it. `com::bstr::block_size` counts the whole unit now, so who reads units up to the
NUL, as `PropVariantCopy` does, stays in the block. `m9_com` and `m9_com_nowindow` asked for it and pass with
`--fill-freed` (D1406).

**A property set** (ole32) still refuses arrays of 64-bit integers and of records, which [MS-OLEPS] 2.15 has not.

Left as they are, because no program is known to have them in a PROPVARIANT and the run asked without a value only:

- `VT_RECORD`, `VT_BSTR_BLOB` and a vector of the latter are copied and cleared by Windows, and refused here.
- `PropVariantClear` answers `S_OK` for `VT_VARIANT`, for `VT_ARRAY` or `VT_BYREF` of `VT_CLSID` and for 0xFFFF, and
  `STG_E_INVALIDPARAMETER` here. The value is zeroed in both.

`VariantCopy` makes an empty `BSTR` of a NULL one on Windows, and copies by the count. That is oleaut32's, which comes
next.

Checked by `variant-texts` and `variant-types` of `m11_typed_combase`, by `m11_clair_gaps` and by `com::propvariant`'s
tests. On the DLLs before this, 3 of 3 checks of the first part and 12 of 17 of the second fail.
