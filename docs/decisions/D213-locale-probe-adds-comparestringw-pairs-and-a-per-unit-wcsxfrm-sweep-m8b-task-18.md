# D213. Locale probe adds CompareStringW pairs and a per-unit wcsxfrm sweep (M8b Task 18)

- **Status:** active
- **Recorded:** 2026-11-06
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded 2026-11-06 on the user's approval. D212 found that Windows' wcsxfrm
keys order five pairs differently from the existing CompareStringW comparator,
and give two pairs equal keys where that comparator is not equal. The cause is
not yet known: a defect in CompareStringW, or keys that do not follow the
comparator. The locale probe now records two things.

- `CMP i=<n> r=<n>`: CompareStringW under en-US (LCID 0x0409, flags 0) for the
  D212 pairs and related cases. r is 1 (less), 2 (equal) or 3 (greater).
- `WSX u=<hex> req=<n> ret=<n> key=[...]`: one wcsxfrm call per BMP code unit
  under English-US collation, with the required length and the key units.

Observation only. Neither CompareStringW nor wcsxfrm changes. The probe holds no
expected values. The result is not Windows evidence until the `locale-time-probe`
workflow runs and its artifact is read. The probe was cross-built with the
README's llvm-mingw command (-Werror, exit 0); its only static import is
KERNEL32.dll.
