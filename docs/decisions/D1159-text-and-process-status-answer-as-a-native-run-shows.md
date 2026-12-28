# D1159. Text and process status answer as a native run shows (amends D1115, D1116, D1117, D1118)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1262, D1448
- **Superseded by:** —

**Decision.** What D1115 to D1118 inferred is replaced by what Windows Server 2025
answered in run 51620172278 (`docs/m11-evidence/three-games/run-51620172278`,
`m11_k32_text_probe`), except where one of their reasons forbids it: message texts
still come only from Microsoft's documentation (D1115), and the Unicode tables stay as they
are generated (D1116).

## Messages

- A language without texts is 15100 (`ERROR_MUI_FILE_NOT_FOUND`): 0x9, 0x410 and 0x7F.
  Another English one is 15105 (`ERROR_MUI_FILE_NOT_LOADED`, 0x809), and no language at all
  (0xFFFF) is 87. Inferred: that all sublanguages of English but 0x409 are as 0x809, and
  which other values are no language.
- **Still missing, on purpose:** 0x80280087, which the documentation gives two texts
  (D1115), and ntdll's NTSTATUS texts, which Windows gives through `FROM_HMODULE` and the
  pages do not have. The run shows their lengths (37 and 80); a length is no source for a
  text.

## Normalization

- The size asked for is an estimate: 3 units for each unit of the text in forms C and D,
  18 in KC and KD, not more than 64 unless the result is longer; 0 for no text. A buffer
  that is too small gives a new estimate, negated (-5 for the run's one case).
  Inferred: the rule for texts longer than the run's, and the second estimate's formula.
- A high surrogate alone is reported at the unit after it, U+FFFE and U+FFFF at
  their own. Inferred: that a low surrogate alone is reported at its own.
- **The runner's data is older than ours.** It has the mappings of Unicode 3.2 to 6.1 the
  probe asks for and none of 13, 14, 15 and 16 (U+11938, U+10780, U+1E030, U+105C9).
  minwine keeps Unicode 18 (D1116): normalization is stable, so only text with those newer
  characters differs, and a client with newer data would agree with us. Which version
  between 6.1 and 13 it has, the probe asks next.

## Names

- A name has up to 254 characters, not 255.
- With `IDN_EMAIL_ADDRESS` a local part that is not ASCII becomes `xl--` and its Punycode
  without Nameprep, and the domain after "@" is converted as always. A name without "@"
  is a local part. `IdnToNameprepUnicode` leaves the local part as it is. Before, an
  address was refused. Inferred: that the last "@" divides, how long a coded local part
  may be (63), that it may have no space, and the way back in `IdnToUnicode`.
- `IDN_RAW_PUNYCODE` is `IdnToUnicode`'s flag only: `ERROR_INVALID_FLAGS` elsewhere. There
  D1116 had inferred that all three take it.
- `IdnToUnicode` takes ASCII only: anything else, the ideographic full stop too, is
  `ERROR_INVALID_NAME`.
- U+0221 is accepted without `IDN_ALLOW_UNASSIGNED`, though RFC 3454 has it unassigned.
  So a code point is unassigned if table A.1 has it and no later Unicode version assigned
  it: `unicode_data.rs` has a new generated table, `ASSIGNED_SINCE`, and the others are
  unchanged. **Inferred:** the run asked for this one character. With Windows' older data
  some newer characters may be refused there.

## Folding, searches, locales

- `MAP_EXPAND_LIGATURES` also takes ß, the letters with a caron U+01C4 to U+01CC and U+01F1
  to U+01F3, æ with accents, U+0238 and U+0239, the Yiddish ones and U+FB13 to U+FB17; U+FB05
  is "ſt". U+A733 and U+FDF2 stay. The run asked for some of each group, the rest of a group
  is inferred.
- `MAP_FOLDDIGITS` takes U+2488 to U+2490 and U+2474 to U+247C (one of the first group
  observed).
- **A match has nothing at its ends that the comparison ignores**, against D1117's
  longest one: a soft hyphen after an "m", or marks and symbols the flags ignore, are left
  out. A value that is all ignored, or empty, is found at the start, or at the end when
  the search is from there, with length 0. An empty text is a search that finds nothing.
- `ConvertDefaultLocale`: a neutral identifier gives its default sublanguage, 0xC00 and
  0x1000 the user's, and unknown ones themselves.

## Process status

- `QueryWorkingSetEx` ignores what is left after the last whole entry; `NtQueryVirtualMemory`
  class 1 writes no return length on a mismatch, class 2 does.
- `GetWsChanges` and `GetWsChangesEx` without a watch are `ERROR_GEN_FAILURE`.
- **Still different:** there is no watch and no driver list (D1118, both succeed on Windows);
  image pages are private copies, so the program's own header is not shared, and the count
  of ntdll's is a lower bound (D1064, D1118). For a page without access Windows set bit 22
  of a block whose `Valid` is 0; the bit is not documented for such a block and was seen
  once, so it is not copied.

## What it rules out

Removing characters from the tables to match one server's version, and writing a text to
fit a length from the run.

Cases `m11_k32_text_selfcheck`, `m11_k32_message_selfcheck`, `m11_k32_psapi_selfcheck`,
`m11_wow64_k32_text`, `m11_wow64_k32_message`, `m11_wow64_k32_psapi`.
