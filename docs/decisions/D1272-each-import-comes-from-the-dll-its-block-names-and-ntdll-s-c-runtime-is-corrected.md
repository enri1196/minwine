# D1272. Each import comes from the DLL its block names, and ntdll's C runtime is corrected

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1283, D1400, D1464, D1436
- **Superseded by:** —

A guest DLL gets a function from the DLL whose `imports!` block names it, in
whatever order the blocks stand. ntdll's `_errno` is a field of minwine's own
part of the TEB's pages, not a TLS slot. ntdll's `strtol` family reads ASCII
digits only. `_snwprintf_s` keeps the formatting D984 gave it. `_tempnam`
fails where Microsoft Learn says it does. This amends D1271 and says what of
D1271 rests on Wine's sources.

It was decided on the review of package P01, by the agent that built the
package, without a native run. It is flagged for review in the pull request.

## Imports

The linker takes a name from the first import library that has it. With two
DLLs exporting one name (`_errno` in ntdll and ucrtbase, `__current_exception`
in ucrtbase and vcruntime140), the order of the `imports!` blocks decided, not
the DLL a block names. D1271 reordered msvcp140's blocks; that is taken back,
and `guest-dlls/msvcp140` is as it was before D1271.

`guest-build` (`import_lib_def`) now leaves a name out of the import library
of DLL X when the crate's blocks take it from another DLL and none for X names
it. A name in no block stays in every library that has it, and one that blocks
of both DLLs name stays in both. What an i686 DLL does not export is left out
as before (D1129).

Against the imports of every DLL before D1271, in both widths:

- msvcp140 (64-bit) takes `_CxxThrowException`, `__std_exception_copy`,
  `__std_exception_destroy`, `__uncaught_exception` and `_purecall` from
  vcruntime140, as its block says, and no longer from ucrtbase;
- comctl32 (64-bit) takes `LoadStringW` from user32, as its block says, and no
  longer from kernelbase. The 32-bit one already did;
- ucrtbase takes `HeapWalk` from kernelbase, for `_heapwalk` (D1271).

## ntdll's C runtime

- **`_errno`** is `TebBlock.crt_errno` (0x1940, in a 32-bit process 0x1080 of
  the TEB32), as the heap cache of D393 is. D393 rules out taking a TLS slot
  for such a word, and D1271 had taken index 63: a program had 1087 indexes,
  and `TlsFree(63)` succeeded and gave the slot away. A program has all 1088
  again.
- **`strtol`, `strtoul`, `wcstol`, `wcstoul`, `_wcstoi64`, `_wcstoui64`** are
  `crt::strto::int`, as D987 has it for `wcstoul`: ASCII digits, the "C"
  locale's white space, and the type's maximum for an unsigned number out of
  range, a negative one too (Learn). D1271's digits of 17 other scripts, its
  U+00A0 as white space and its negated maximum are withdrawn. Their only
  source was Wine, the list of scripts was Wine's data, and it is not true
  that ucrtbase's wide forms accept such digits here. Whether Windows' ntdll
  does is not known. D1271 therefore amends D987 in one point only: ntdll has
  an `_errno`. The `atoi` and `_wtoi` family skips the same white space.
- **`_snwprintf_s`** formats with `crt::printf`, ucrtbase's engine, as it did
  under D984, floating point included: D1271 had moved it to an engine that
  has none, without evidence. `_vsnwprintf_s` is its body and does the same.
  The rest of the family has no floating point (WDK "DbgPrint", inferred for
  these exports).
- **`toupper(-1)`** is -1, as C says of `EOF`. Wine's gives 0x9F.

## ucrtbase

- **`_tempnam`, `_wtempnam`**: `TMP`'s directory if it exists, else the
  argument's. When both name directories that do not exist the call fails
  (Learn: "Currently, if both TMP and *dir* specify names of directories that
  don't exist, the _tempnam function call fails"), with `EINVAL` (inferred).
  When one of them is not given and the other does not exist, or neither is
  given, Learn has the current directory. The name then starts with a
  backslash, as Learn's `\fname21` and `stdio.h`'s `_P_tmpdir` (inferred).
  The "table" D1271 cites is not on Learn's page.
- **`c16rtomb`** with a NULL buffer, or a null character, returns 1 and leaves
  the initial state, also after a high surrogate (Learn, C).

## What was read of Wine

D1271 says that it was made "from Microsoft Learn and the SDK's prototypes".
That is wrong, and this entry corrects it: the agent had also read, in Wine's
`dlls/ntdll`, `string.c`, `wcstring.c`, `printf.c`, `printf.h` and
`tests/string.c`, taken the names of its `cdecl` exports from `ntdll.spec`,
and searched `sscanf.c`, `misc.c`, `thread.c`, `error.c` and `ntdll_misc.h`
for `_errno` and `sscanf`. No ReactOS source was read. These rules of D1271
come from that reading and are unverified against Windows:

- which bits the classes return, their Latin-1 range, and that the narrow
  ones are ASCII;
- `towlower` as Latin-1 only, `towupper` as `RtlUpcaseUnicodeChar`, `tolower`
  and `toupper` by the low byte, the second through the ANSI code page;
- which comparisons return a sign and which a difference;
- that `atoi` and its relatives wrap on overflow (Learn: undefined);
- that printf's size prefixes combine in any order, that `hh` is a `short`
  (Learn, for the UCRT: a `char`), and that a character that is no conversion
  is written;
- that a character the code page lacks is `?`.

`%#.o` of 0 gives `0`, as C has it; Learn's "any nonzero output value" and
Wine give nothing. This too is inferred.

The first tests of D1271 also used inputs and expected values of Wine's test
file, and the code a list of digits from `wcstring.c`. D1 forbids both. They
are gone. The unit tests and the `m11_b_p01_ntdll_*` programs now make their
inputs from Learn's grammars: each size prefix with each conversion, each set
of flags with each width and precision, each count with each buffer size, the
limits of each type in several bases, and every byte for the classes. The
goldens are recorded from Wine as the oracle; what Wine does otherwise than
Learn, and what is inferred, is in `m11_b_p01_ntdll_learn`, which checks itself.

## What this rules out

- Relying on the order of `imports!` blocks.
- A TLS index for one of minwine's own DLLs.
- Test inputs or tables from Wine's or ReactOS's sources (D1).

## What a native run should settle

Beside D1271's list: `wcstol` on digits of other scripts and on U+00A0,
`strtoul` of a negative number out of range, `%hhd` in ntdll's printf,
floating point in every function of the family, `%#.o` of 0, `toupper` of -1 and of 0x80
up, and `_tempnam`'s name and `errno` without a directory.
