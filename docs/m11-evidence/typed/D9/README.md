# Native run D9 of the typing work

Run 52177297165 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 3ace3c7b2 of `typed/d-com-gui`. The files are as the run made them, `SHA256SUMS` included.

Asked by `m11_typed_propvariant_probe`, which only observes, in both widths (D1487):

- What does `PropVariantCopy` make of a `BSTR` with a NUL in it, or with an odd count of bytes? A copy up to the first
  NUL; an odd last byte becomes a unit. The same in a vector, in a vector of variants and two deep. NULL stays NULL.
  `VariantCopy` copies by the count, and makes an empty `BSTR` of NULL.
- What do `PropVariantCopy`, `PropVariantClear` and `FreePropVariantArray` do with a type they do not know? The copy
  answers `DISP_E_BADVARTYPE`, for some types `STG_E_INVALIDPARAMETER`, and leaves the destination as it was. The other
  two answer `STG_E_INVALIDPARAMETER` and zero it. A vector with one such element: the copy fails and what it had
  copied is let go; clearing takes all and answers `STG_E_INVALIDPARAMETER`.
- Which types are these? The lines `types <first> to <last>`: the copy's answer, what is in the destination (`c`: the
  copy, `a`: as it was), the clearing's answer; every type once, without a value.
