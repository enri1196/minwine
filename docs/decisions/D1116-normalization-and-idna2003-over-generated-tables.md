# D1116. Unicode normalization and IDNA2003 names over generated tables

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1159, D1262, D1279
- **Superseded by:** —

**Decision.** ntdll has `RtlNormalizeString`, `RtlIsNormalizedString`, `RtlIdnToAscii`,
`RtlIdnToNameprepUnicode` and `RtlIdnToUnicode`, and kernelbase `NormalizeString`,
`IsNormalizedString`, `IdnToAscii`, `IdnToNameprepUnicode` and `IdnToUnicode` over them. The
logic is minwine's own, in `crates/rtl`, without an allocator, over tables that an xtask
command generates. The user agreed the scope on 2026-12-24 and approved the crate and the
two sources the same day.

## The data

- `cargo xtask unicode-tables` writes `crates/rtl/src/unicode_data.rs`; `--check` compares.
- **Decompositions and combining classes** are read through the crate
  `unicode-normalization` 0.1.26 (MIT OR Apache-2.0), whose data is Unicode 18.0.0. The
  composition pairs are derived from them. The crate is a dependency of xtask, and of
  `crates/rtl` for its tests only. No guest DLL and no part of the runtime links it (D976).
- **Nameprep's tables** are RFC 3454's (A.1, B.1, B.2, C.1.2, C.2.2, C.3 to C.9, D.1, D.2),
  from the RFC's text, pinned by its SHA-256.
- **Notices.** `docs/third-party/unicode-text/` has the Unicode License v3 and the RFC's
  copyright statement. They ship as the licences of D1115 do.

`idna` and other IDNA2008 or UTS #46 crates were not taken: Learn documents Windows'
functions as RFC 3490's, and the newer rules give other names: IDNA2003 turns "ß" into "ss",
and they keep it.

## What can differ from Windows

| point | here | standing |
|---|---|---|
| the Unicode version of normalization | 18.0.0 | Learn names Unicode 4.0; what Windows 11 has is a question for a native probe. Normalization is stable, so only characters newer than Windows' data can differ. |
| the Unicode version of nameprep | tables of 3.2, normalization of 18 | only with `IDN_ALLOW_UNASSIGNED`, for characters newer than 3.2 and for U+2F868, U+2F874, U+2F91F, U+2F95F and U+2F9BF, whose decompositions Unicode 4.0 corrected |
| the size asked for | exact | Learn says that Windows gives an estimate |
| U+FFFE | invalid text | **inferred** |
| the sign and place of the index of invalid text | minus the index of the unit | Learn; Wine 11.23 differs by one; no native run |
| names over 255 characters and labels over 63 | `ERROR_INVALID_NAME` | RFC 1034 and 3490; that Windows has both limits is **inferred** |
| `IDN_RAW_PUNYCODE` | no nameprep and no checks | **inferred** |
| `IDN_EMAIL_ADDRESS` with an address | `ERROR_NOT_SUPPORTED` | minwine has no fallback form for the local part |

The prototypes of the five ntdll functions and the two status values for a bad name
(0xC0000716, 0xC0000717) are phnt's, not observed.

normaliz.dll, whose exports have the same names, does not exist in minwine.
