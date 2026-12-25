# D1262. M11: normalization, domain names and message languages answer as a second native run shows (amends D1115, D1116, D1117, D1159)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The rules that D1159 inferred beyond its run are replaced by what
`m11_wow64_k32_text_probe` shows in run 51756426351
(`docs/m11-evidence/wow64-games/run-51756426351`). The probe had grown since run 51620172278;
the lines both runs have are the same in both widths.

## What the run shows

- **Room for a normalized string.** `NormalizeString` without a buffer asks for the larger of
  min(k·n, 64) and n + n/8 units, k being 3 for C and D and 18 for KC and KD:
  64 letters 72, 65 73, 100 112, 1000 1125. minwine never says less than the text needs.
- **The next room to try.** With too small a buffer it is what was written, and 9/8 of
  min(k·left, 64) for the rest. All twenty values of the run hold.
- **Where invalid text is noticed.** A high surrogate that ends the text and a low one alone at
  themselves; U+FDD0 at itself; U+1FFFE at its second unit. These are invalid for Windows,
  though Unicode calls them noncharacters.
- **Addresses.** `IDN_EMAIL_ADDRESS` keeps a space in the local part.
- **Nameprep.** U+A7F8 gives U+0127 where one pass of RFC 3491 gives U+0126. minwine maps
  and normalizes twice; for the characters of Unicode 3.2 the second pass changes nothing.
- **`ConvertDefaultLocale`.** 0x3C, 0x5F, 0x7814 and 0x7C1A give 0x83C, 0x85F, 0x814 and 0x241A.
- **`FormatMessage` from the system.** Languages 0x3FF and 0x3333 are 87, like 0xFFFF; 0xC09 is
  15105 like 0x809, and 0x7 is 15100.

D1159's inferences on lone low surrogates and on English of other countries are so observed.

## What is inferred

- The other noncharacters are invalid like U+FDD0 and U+1FFFE, in names too.
- A rest of over 64 units counts itself for the next room to try.
- Two passes describe what Windows does for other characters newer than Unicode 3.2.
- Control characters in a local part are still refused.
- A language is invalid when its primary part is above 0x93, the last that [MS-LCID] assigns.

## Not followed

- Language 0x10 is 15105 in the run, where 0x7, 0x9 and 0x410 are 15100. Nothing shows why, so
  minwine keeps 15100. The probe now asks for more languages of no country.
- Characters newer than Windows' own data (D1159), message 0x80280087 and ntdll's message
  table (D1115), the lock bit of a page without access, shared image headers, the working set
  watch and the driver list (D1118).

Cases `m11_k32_text_selfcheck`, `m11_wow64_k32_text`, `m11_k32_message_selfcheck`,
`m11_wow64_k32_message`; unit tests of `rtl::normalize` and `rtl::idn`.
