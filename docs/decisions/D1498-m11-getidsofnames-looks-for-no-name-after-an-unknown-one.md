# D1498. M11: GetIDsOfNames looks for no name after an unknown one

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`ITypeInfo::GetIDsOfNames` gives DISPID_UNKNOWN for the first parameter's name that the member does not have and for every
name after it, as Windows does (native run D34, `docs/m11-evidence/typed/D34/m11_b_p15_invoke-stdout.txt`). Ours went on
and gave the places of the later ones, which is what Wine gives and what the golden of `m11_b_p15_invoke` had. This amends
D1321.

The question is now in `m11_b_p15_invoke_own`, which has no oracle, and the goldens of `m11_b_p15_invoke` and its 32-bit
twin are recorded anew without it. The same was done with two types in `com_propvariant` that Windows clears and Wine
refuses: `VT_VARIANT` and `VT_VECTOR | VT_BSTR_BLOB` (D1494, native run D12), which `m11_typed_combase` checks.

Inferred: that a member with several functions of one name, which can have other parameters, is no exception.
