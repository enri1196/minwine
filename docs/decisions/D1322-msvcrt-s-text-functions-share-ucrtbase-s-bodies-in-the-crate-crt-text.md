# D1322. msvcrt's text functions share ucrtbase's bodies, in the crate crt-text

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1323, D1328, D1329, D1402, D1418
- **Superseded by:** —

msvcrt's strings, character classes, multibyte and number-text functions and
ucrtbase's are one set of bodies, in the guest crate `guest-dlls/crt-text`. Each
body takes the C runtime it serves as a value of the trait `crt_text::Crt`, and
each DLL keeps its own exports and its own state. This amends D178, which gave
msvcrt its own copies of a few of them.

It was decided by the agent building package P16, without a native run, and is
flagged for review in the pull request. The package is not finished: "What is
open" says where it stands.

## Why a crate of its own

- **The bodies are guest code.** They read and write the program's memory
  through `guest_common::ptr` and reach `errno`, the heap and the locale.
  `crates/crt` is host-tested logic without guest memory, so they cannot go
  there. What they decide is there already.
- **msvcrt cannot forward to ucrtbase.** Nearly every one of them reads or
  writes state (`errno`, the locale, a `strtok` position), and D115 and D1150
  keep msvcrt's state its own.
- **A source file included by both DLLs** would be compiled twice under two
  module trees, with the state chosen by whichever `crate::errno` is in scope.
  A trait names what the bodies need.
- There is a precedent: `vcruntime-eh`, a crate two DLLs link whose trait each
  implements. It adds no dependency from outside the repository.

The crate defines no `#[no_mangle]` item: rustc would export it from every DLL
that links the crate (D11). Its statics exist once in each DLL.

`Crt` gives `errno`, the invalid parameter report, the three token positions,
two message buffers, the locale, the multibyte page and its two tables, the
allocator and the time zone. ucrtbase implements it for its application and OS
states (D154), so its behaviour does not change.

## What msvcrt does its own way

- A bad argument sets `EINVAL` and calls no handler (D177).
- **Floating-point text** has the grammar of the C runtimes before Visual
  Studio 2015 (Learn, "Microsoft Visual C++ change history 2003 - 2015", and
  `strtod`'s page for Visual Studio 2012): no hexadecimal numbers, infinities or
  NaNs, and `d` as well as `e` before an exponent. `scanf`'s conversions have
  the same but for `d`, which its page does not name. Digits past the 17th still
  count, which the old runtime may not have done (not observed).
- `wcstok` takes two arguments and keeps the position for the thread.
- `swprintf` takes no count. `_swprintf_c` is ISO C's: a text that does not fit
  is negative, and cut and terminated in the buffer (the last inferred).
- The multibyte code page is a single-byte one: Learn has it start as the
  system's ANSI page, 1252 here (D107). `_setmbcp` is package P19's.
- msvcrt exports no `_create_locale`, so a `_locale_t` it is given is taken to be
  one of ucrtbase's (inferred).

## Corrections to what msvcrt had

- `strtol`, `strtoul`, `_strtoi64` and `_strtoui64` declared 64-bit pointers,
  so a 32-bit program's `end` and `base` were read from the wrong places.
- The narrow classes, `tolower` and `toupper` above 0x7F in a 1252 locale are
  those of the `_l` forms. D178's classes had no `_PUNCT` for symbols such as
  the pound sign, and its case functions mapped ASCII only.
- `sscanf` converts `%lc` and `%ls` in the locale, not by widening each byte.

## What is open

- All 404 names are exported in both widths. Those m11_b_p16_strings calls are
  `tested`; the others are `implemented`, with no program calling msvcrt's yet.
- A self-checking case for what Wine's msvcrt lacks or does otherwise:
  `_strerror_s`, `_strset_s`, the result of `_strnset`, `errno` after the `_s`
  copies, the messages for 0, 34 and 42, and the old floating-point grammar.
- Whether strftime and wcsftime should refuse the conversions Visual Studio
  2015 added; both accept them, as strftime did.
