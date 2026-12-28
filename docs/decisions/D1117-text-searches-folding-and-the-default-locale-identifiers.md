# D1117. Text searches, FoldString and the default locale identifiers

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1159, D1262, D1448
- **Superseded by:** —

**Decision.** kernelbase has `FindNLSString`, `FindNLSStringEx`, `FindStringOrdinal`,
`FoldStringA/W`, `GetSystemDefaultLCID`, `GetSystemDefaultLangID`, `GetUserDefaultLangID`
and `ConvertDefaultLocale`, for the one locale minwine has, en-US (D107). The user agreed
the scope on 2026-12-24.

- **A search finds what CompareString calls equal.** `crt::find` tries the starts in the
  order the flags give and asks the collation of `CompareStringEx` (D185) for a prefix that
  compares equal. No second set of comparison rules exists.
- **Matches are whole characters** with the marks on them, and do not begin with a character
  that the comparison ignores. Learn shows the latter for .NET's `CompareInfo.IndexOf`, which
  calls `FindNLSStringEx`: a soft hyphen and "m" are found in "ani" + U+00AD + "mal" at 4.
- **`FindStringOrdinal`** compares UTF-16 units, without case through the table of
  `RtlUpcaseUnicodeChar`.
- **`FoldString`** uses the normalization forms of D1116, as Learn defines `MAP_PRECOMPOSED`,
  `MAP_COMPOSITE` and `MAP_FOLDCZONE`.

**Documented by Learn:** the flags and which exclude each other (`ERROR_INVALID_FLAGS`), the
errors for bad arguments, a search that finds nothing leaving `ERROR_SUCCESS`, and the values
of the default identifiers. Wine 11.23 differs on some; those are in the self-checking case
`m11_k32_text_selfcheck`.

**Inferred, no native run:**

- which match is given when several lengths compare equal: the longest;
- no mode flag is `FIND_FROMSTART`; an empty value is found at the end searched from;
- `ConvertDefaultLocale` of a neutral identifier gives its default sublanguage;
- which characters are digits (those with a decimal value in Unicode) and which are
  ligatures (the Latin letters that Unicode names, or named, so); Learn's only example is "æ".

`FoldString` gives the exact size where Learn lets Windows ask for more.
