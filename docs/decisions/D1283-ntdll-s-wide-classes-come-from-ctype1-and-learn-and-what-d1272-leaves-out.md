# D1283. ntdll's wide classes come from CTYPE1 and Learn, and what D1272 leaves out

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1330
- **Superseded by:** —

ntdll's wide character classes (`iswctype` and the `isw*` functions) are the
CTYPE1 table of D177 for Latin-1, with Microsoft Learn's definition of
`iswpunct` for the characters that table gives no class. This amends D1272,
whose record of what came from Wine was incomplete, and states the limits of
its rule for imports.

It was decided on the second review of package P01, by the agent that built
the package, without a native run. It is flagged for review in the pull
request.

## The classes

D1272 says that the inputs, expected values and table that came from Wine's
files are gone. That was not true of the class function: `wide_class` in
`crates/crt/src/ntcrt.rs` gave the mask of Wine's `wctypes` table for each of
the 256 characters, and its unit test listed 32 of them. D1 forbids both, and
both are gone now.

The class of a character up to U+00FF is:

- the bits of `crt::classification::ctype1`, without the one that marks an
  assigned character. That table is generated from Unicode 16.0.0's
  `UnicodeData.txt` (D177). It is not a Windows observation: only CTYPE2 and
  CTYPE3 are (D206);
- `_PUNCT` for a character this leaves without a class. The table's
  punctuation above ASCII is Unicode's (categories P), so `£`, `×` or `½` have
  none. Learn has `iswpunct` true for each printable character that is
  neither a space nor one `iswalnum` accepts, and such a character is
  printable;
- nothing for the soft hyphen U+00AD, a format character, as in ucrtbase
  (inferred).

The narrow classes are the same for ASCII, without `_BLANK` for a tab: C's
`isprint` is false for it.

Seven characters have another class than under D1271: U+00AA and U+00BA are
letters, U+00B5 is a small letter, U+00B2, U+00B3 and U+00B9 are no digits, and
U+00AD has no class. Wine answers otherwise for these. They are therefore out
of the golden of `m11_b_p01_ntdll_string` and in `m11_b_p01_ntdll_learn`, which
checks itself. The unit test computes each class from Unicode's properties and
Learn's definitions, not from the table.

That Windows' ntdll has these classes is inferred. That its wide classes end
at U+00FF, and its narrow ones at U+007F, is known from Wine only (D1272).

## Also read of Wine

D1272's list lacks five files of Wine's `dlls/ntdll` that the agent downloaded
and at most searched: `scanf.c`, `scanf.h`, `unixlib.h`, `math.c` and
`loader.c`. Nothing was taken from them. The agent also listed the export names
of the installed Wine's `ucrtbase.dll`.

## Limits of the rule for imports

`guest-build` leaves a name out of an import library by the `imports!` blocks
of the crate it builds, and reads that crate's own `src` only:

- a block in a crate it links (dinput-core, display-class, machine-roots,
  xinput-legacy) is not seen, so for a name that two of the DLLs export the
  order of the libraries still decides;
- a `cfg` on a block is not looked at. A block that this build leaves out
  counts like any other, so a name must not be in blocks of two DLLs for two
  widths unless both libraries may have it.

D1272's comparison of every DLL shows only what changed. It does not show that
each import of such a block comes from the DLL the block names.

## What this rules out

- Class values from Wine's tables, in code or tests (D1).
- Calling D177's CTYPE1 a Windows observation.

## What a native run should settle

`iswctype(c, 0xFFFF)` in ntdll for every unit, the seven characters above first.
