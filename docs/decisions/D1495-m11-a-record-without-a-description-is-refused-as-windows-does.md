# D1495. M11: PropVariantCopy refuses a record without a description as Windows does (amends D1494)

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`PropVariantCopy` of a `VT_RECORD` that has a value and no description is `E_INVALIDARG`. One that has neither is copied: it
is `VT_RECORD` with nothing in it. This is native run D27 (52317025655, `docs/m11-evidence/typed/D27/`). D1494 had
`STG_E_INVALIDPARAMETER` for both, inferred.

Checked by `variant-more` of `m11_typed_combase` and by `com::propvariant`'s tests.
