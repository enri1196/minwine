# D897. M11: native run r3 of the OS-twins probe applied (amends D887, D892, D893, D894, D896)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D1463, D1464
- **Superseded by:** —

**Decision.** Run r3 of `tests/guest-progs/m11_os_twins_probe3.c` settles
the 17 twins slice 3 left open, so ucrtbase now exports every one of the
1029 `_o_` names of the reference. The twins and the plain functions
ucrtbase still lacked are added:

- `tmpnam_s` and `_wtmpnam_s` get twins that share the plain functions'
  name counter. There is one counter per width, and each starts at 0.
- `_Getdays`, `_Getmonths`, `_Gettnames`, `_Strftime`, `_W_Getdays`,
  `_W_Getmonths`, `_W_Gettnames` and `_Wcsftime`, plain and twin, read the
  calling state's `LC_TIME` locale. `_Gettnames` builds the block layout r3
  shows.
- `__std_type_info_name` gets one core in guest-common, which ucrtbase and
  vcruntime140 both export. Its undecorator is new code in `crates/crt`.
  The twin is an alias.
- The `mbrtoc16` and `mbrtoc32` twins share each plain function's internal
  state, and they report errors in the OS errno.
- `_mbbtombc` and `_mbctombb`, their `_l` forms and the four twins use
  code page 932's tables, taken from r3.

`_o__ismbcspace` and `_o__ismbcspace_l` stop being aliases (D887's K1).
`_ismbcspace` now reads the page, because code page 932's ideographic space
is a space.

Seven defects of the plain functions are fixed:

- the double-byte `_ismbc*` classes on code page 932;
- `_mbsnccnt` at a lead byte that ends the count;
- `_mbsbtype` on a page without lead bytes;
- the trail-byte ranges of code pages 936 and 949;
- the lead-byte ranges of code page 1361;
- code page 1252's `_SBLOW` bytes and case map;
- `_stat32i64`'s `EINVAL` for a time past 2038.

**The run.** GitHub run 49779783655, `m9-inherit-windows.yml` with
`programs=m11_os_twins_probe3`, was built from 37f364b5 on a windows-2025
runner (Windows Server 2025 Datacenter, 10.0.26100.33828). It exited 0. Its
output is filed unedited in
`docs/m11-evidence/os-twins/run-49779783655/m11_os_twins_probe3/`.

## What r3 shows, and what is inferred

Each item names the r3 lines it rests on. "Inferred" marks what the lines
do not show.

**tmpnam_s** (`tmpnam-*`). A name is the temporary directory, then a
four-character stem of the class letter-digit-letter-letter, a dot, and a
counter in base 32 (`form=class:a9aa.9`). The counter starts at 0
(`tmpnam-narrow-1-plain ... counter=0`) and steps by 1. The twin continues
the plain function's count and the plain function continues the twin's
(`tmpnam-narrow-twin-after-plain continues`, `-plain-after-twin
after-twin`). The wide count is apart from the narrow one (`tmpnam-wide-1-plain
... counter=0`, `tmpnam-wide-first-counter-minus-narrow-last -4`), and the
stems of the two widths differ (`tmpnam-wide-stem-vs-narrow other`). How
Windows derives the stem is not observed. minwine writes `s` (narrow) or
`t` (wide), nine minus the last decimal digit of the process id, and two
letters from the rest of the id (inferred, `crt::fileinfo::tmpnam_stem`).
A name that exists is skipped, as before.

**The time names** (`timenames-*`).

- `_Getdays` gives `:Sun:Sunday:Mon:Monday:...` and `_Getmonths` gives
  `:Jan:January:...`, each in a `malloc` block that `free` releases.
- `_Gettnames` gives a block of 88 words (`timenames-C-gettnames-table
  words=88 strings-from=704`):
  - words 0 to 42 point at the narrow strings: seven abbreviated days from
    Sunday, seven days, twelve abbreviated months, twelve months, AM, PM,
    the short-date picture, the long-date picture and the time picture;
  - word 43 holds 1 (its meaning is not observed);
  - words 44 to 86 point at the same strings in UTF-16;
  - word 87 points at the wide locale name, `en-US` even in "C"
    (`-gettnames-p-696 1494 w en-US`).
- The narrow strings are packed from offset 704. The wide strings follow
  from the next even offset (968). The block ends with the locale name, at
  1506 bytes for "C" and 1508 for en-US (`-gettnames-size`).
- The pictures are `MM/dd/yy`, `dddd, MMMM dd, yyyy` and `HH:mm:ss` in "C",
  and `M/d/yyyy`, `dddd, MMMM d, yyyy` and `h:mm:ss tt` in en-US.
- `_W_Gettnames` gives the same layout (`-w-gettnames-same-as-gettnames
  yes`).
- `_Strftime` and `_Wcsftime` with a NULL block format in the calling
  state's locale. With a block they use the block's conventions. A "C"
  block's `%c` is `%x %X` (`timenames-C-strftime-block-C ...|03/05/24
  14:07:09|...`), where NULL in "C" gives `Tue Mar  5 14:07:09 2024`.
- Each twin reads the OS state's locale (`timenames-twin-app-*-os-*
  ...=os`).

minwine has only "C" and English (United States) `LC_TIME` conventions, so
it knows a block's conventions by its short-date picture. r3's de-DE lines
stay unmatched until minwine has a de-DE locale.

**`__std_type_info_name`** (`typeinfo-*`).

- The data is `{ _UndecoratedName, decorated name }`. When the first field
  is set, it is returned and nothing is pushed (`-preset-field
  returned=field depth-change=0`).
- Otherwise the undecorated name is written 16 bytes into a node, the node
  is pushed on the list, and the text is stored in the field and returned
  (`filled=yes field=same depth-change=1 node-offset=16`).
- The twin behaves the same, and a second call on the same object from
  either side pushes nothing (`typeinfo-same-object-*`). It is an alias.
- r3's seven names are `int`, `class foo`, `char * __ptr64`,
  `struct ns::bar`, `enum color`, `void (__cdecl*)(void)` and
  `class std::vector<int,class std::allocator<int> >`.

The undecorator (`crates/crt/src/cxxeh/undname.rs`) is written from
Microsoft's published description of the decoration scheme and these
lines, with no Microsoft or Wine source (D1). It covers the type grammar:

- names, nested and anonymous namespaces, templates with type and integer
  arguments;
- the back-references;
- pointers, references, rvalue references, cv-qualifiers and `__ptr64`;
- arrays, and function types and pointers with their calling conventions.

A name it cannot read comes back decorated, without the leading dot
(inferred). A thread that loses the race to store the field frees its node
and returns the winner's (inferred).

**mbrtoc16 and mbrtoc32** (`mbrtoc-*`). With a NULL state each function
keeps one internal state, and its twin uses the same one: a character
split across the plain function and the twin, in either order, completes
(`mbrtoc-c16-2byte-plain-twin`, `-twin-plain`, `-4byte-split-*`). The two
functions do not share a state (`mbrtoc-c16-then-c32-* second=-1`). An
error sets the calling state's errno (`-then-c32-plain ... e42`, `-twin
... e0`). They decode UTF-8 whatever the locale (`mbrtoc-c16-app-C-whole-2byte
first=2:0xe4`).

**`_mbbtombc` and `_mbctombb`** (`mbctombb-*`).

- On page 0 both are the identity (`mbctombb-0-*`).
- On code page 932, `_mbbtombc` maps 0x20 to 0x7E and 0xA1 to 0xDF to the
  double-byte characters r3 lists (`mbctombb-932-bbtombc-*`).
- `_mbctombb` maps 0x8140 to 0x8197, 0x824F to 0x829A and 0x8340 to 0x8396
  as r3 lists (`mbctombb-932-ctombb-*`), the voiced katakana to the byte of
  their unvoiced form among them.
- The tables are data in `crates/crt/src/mbstring.rs`. Its host test reads
  the filed run's 567 values.
- Every other input returns `c`, as Learn states ("_mbbtombc",
  "_mbctombb"). Outside r3's ranges this is inferred.
- The plain functions read the application's page and the twins the OS
  state's. An `_l` form with a locale uses that locale's code page
  (`mbctombb-plain-l-locale-C 0`). minwine has no ja-JP locale, so
  `mbctombb-plain-l-locale-ja-JP 932` stays unmatched.

**The double-byte classes on 932** (`mbcs-932-ismbc*`). These return 1:

- `_ismbcalpha(0x8260)` and `_ismbcupper(0x8260)`;
- `_ismbclower(0x8281)`;
- `_ismbcdigit(0x824F)`;
- `_ismbcspace(0x8140)` and `_ismbcprint(0x8140)`;
- `_ismbcpunct(0x8141)` and `_ismbcsymbol(0x8141)`.

`_ismbcgraph(0x8140)` returns 0.

Learn's "_ismbc routines" tables give no double-byte ranges for these
classes. The rest of the classification is therefore inferred from JIS X
0208's published row layout (`crt::mbstring::class_932`), each row classed
the way these samples are:

- row 1: the ideographic space is white space, and the symbols are
  punctuation;
- rows 3 to 7: digits, Latin letters with case, kana, and Greek and
  Cyrillic letters with case;
- row 8: box drawing is punctuation;
- kanji levels 1 and 2 are letters;
- the vendor rows are not classed.

A double-byte character on another code page is in no class (inferred).

**The plain defects** (`mbcs-*`, `misc-stat32i64`).

- `_mbsnccnt` does not count a lead byte at the end of the count
  (`mbcs-932-mbsnccnt-lead-last result=1`).
- On a page without lead bytes, `_mbsbtype` answers `_MBC_SINGLE`
  (`mbcs-0-mbsbtype-* result=0`).
- Code page 936's trail bytes are 0x40 to 0xFE and 949's are 0x41 to 0xFE
  (`mbcs-936-trail 40-fe`, `mbcs-949-trail 41-fe`).
- Code page 1361's lead bytes are 0x81 to 0xD3, 0xD8 to 0xDE and 0xE0 to
  0xF9 (`mbcs-1361-lead`). `IsDBCSLeadByteEx` keeps its own ranges.
- On code page 1252, 0x83, 0xAA, 0xB5, 0xBA and 0xDF are `_SBLOW` and map
  to themselves (`mbcs-1252-mbctype`, `mbcs-1252-mbcasemap`; minwine now
  matches both dumps byte for byte).
- `_stat32i64` of a file whose time does not fit 32 bits fills the buffer,
  returns 0 and sets `EINVAL` (`misc-stat32i64 result=0 errno=22`). The
  same applies to `_fstat32i64` and `_wstat32i64` (inferred).

r3 also confirms rules minwine already followed: `_create_locale`,
`_mbcjmstojis`, code page 932's `__p__mbctype`, and `_mbsnbcnt` with NULL.

## Consequences

The OS twins are complete: `docs/m11-os-twins.tsv` has no unsettled row.
`m11_os_twins` checks the new twins (`r3_twins`), and `m11_crt_slice3b`,
`m11_crt_slice3c` and `m11_crt_slice3e` (and their `_learn` cases) check
the plain functions. Where Wine 11.23 departs from r3, the check runs only
in the `_learn` case:

- the tmpnam counter;
- the "C" block's `%c`;
- the block's wide half;
- `_stat32i64`'s `EINVAL`;
- the `__ptr64` name;
- the classes of the ideographic comma and space;
- code page 1252's case map.

## What this rules out

The following remain ruled out:

- a de-DE or ja-JP locale only to match r3's lines. Locale breadth is its
  own work;
- copying Windows' derivation of the tmpnam stem, which r3 does not show;
- reading `__std_type_info_name`'s undecorator from Wine's `undname.c` or
  from Microsoft's CRT source (D1).
