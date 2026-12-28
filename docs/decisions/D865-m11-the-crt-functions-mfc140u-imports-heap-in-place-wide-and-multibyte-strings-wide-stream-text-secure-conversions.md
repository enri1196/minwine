# D865. M11: the CRT functions mfc140u imports: heap in place, wide and multibyte strings, wide stream text, secure conversions

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** D1328, D1329, D1418, D1463
- **Superseded by:** —

**Decision.** ucrtbase.dll gains the 33 functions Microsoft's mfc140u.dll
imports that minwine lacked, each to its Microsoft Learn page: `_recalloc`,
`_expand`, `_resetstkoflw`; `_wcsrev`, `_wcsicoll`, `wcsspn`, `wcscspn`,
`wcspbrk`, `_wcslwr_s`, `_wcsupr_s`, `wmemcpy_s`; `fgetws`, `fputws`,
`clearerr_s`; `_itow_s`, `_ltow_s`, `_ultow_s`, `_wtol`; `_wmakepath_s`;
`_mbspbrk`, `_mbsspn`, `_mbscspn`, `_mbsrchr`, `_mbsstr`, `_mbscmp`,
`_mbsicmp`, `_mbscoll`, `_mbsicoll`, `_mbsrev`, `_mbslwr_s`, `_mbsupr_s`,
`_mbsinc` and `_ismbcspace`. The logic that can run on the host lives in
`crates/crt`: the new `mbstring` module (characters of a code page with
lead bytes), `secure::in_place`, `secure::mem_copy`, `secure::int_text` and
`secure::int_text_s`, `splitpath::make_by`, and `allocation::array_bytes`,
`grown` and `expand_bytes`. The multibyte functions use the ANSI code page's
lead bytes, as `_mbschr` and `_mbsnbcpy` do (D435, D796). The invalid
parameter paths follow Learn; Wine 11.23 departs from several, so those
checks run only in a self-checking case (D49, below).

## Context

The Last of Us Part I loads Microsoft's mfc140u.dll from the user's Steam
VC++ redistributable (D859). After D862 and D864, run r25 stopped at
`ucrtbase.dll!_recalloc is not implemented`. mfc140u imports 33 ucrtbase
functions minwine did not have; all of them are added at once so the next
run reaches mfc140u's own code.

## Documented (Learn)

- `_recalloc`: `realloc` to `number * size`, the bytes past the old size
  zeroed; an overflowing product, or one above `_HEAP_MAXREQ`, is NULL with
  `ENOMEM` and the block kept.
- `_expand`: changes the size without moving the block; NULL when it cannot,
  the block kept; a NULL block `EINVAL` with the handler; a size above
  `_HEAP_MAXREQ` `ENOMEM`. minwine asks `HeapReAlloc` with
  `HEAP_REALLOC_IN_PLACE_ONLY`, which the heap honours within a block's size
  class.
- `wcsspn`, `wcscspn`, `wcspbrk`, `_wcsrev`: the string forms of the narrow
  functions.
- `_wcslwr_s`, `_wcsupr_s`, `_mbslwr_s`, `_mbsupr_s`: NULL, size 0 or no
  terminator within `numberOfElements` is `EINVAL` with the handler; when the
  buffer is valid but too small, the string is cleared.
- `wmemcpy_s`: the error table of `memcpy_s` in `wchar_t` units: count 0
  copies nothing; a NULL destination `EINVAL`; a NULL source or a short
  destination zero the destination and return `EINVAL` or `ERANGE` with the
  handler.
- `fgetws`: reads to `numberOfElements - 1` characters or through the
  newline, NULL at end of file with nothing read; a NULL buffer, stream, or
  a count of 0 or less is `EINVAL` with the handler. `fputws`: each unit as
  `fputwc`; a NULL string or stream `EOF`, `EINVAL`. `clearerr_s`: clears
  the error and end-of-file indicators, a NULL stream `EINVAL`.
- `_itow_s`, `_ltow_s`, `_ultow_s`: as `_ui64tow_s` (D796): a radix outside
  2 to 36 `EINVAL`, a buffer too short for the digits, sign and terminator
  `ERANGE`, the buffer emptied in both cases. A negative value is signed
  only in base 10. `_wtol`: `_wtoi`, `long` being 32 bits.
- `_wmakepath_s`: the drive followed by `:`, the directory followed by `\`
  when it ends in neither `\` nor `/`, the name, and the extension after a
  `.` it lacks. A NULL path or size 0 is `EINVAL`; a result that does not
  fit with its terminator is `ERANGE`.
- `_mbspbrk`, `_mbsspn`, `_mbscspn`, `_mbsrchr`, `_mbsstr`, `_mbscmp`,
  `_mbsicmp`, `_mbsrev`, `_mbsinc`: the string functions by characters of
  the multibyte code page, a double-byte character being a lead byte and its
  trail; `_mbsicmp` lowercases. NULL arguments are `EINVAL` with the
  handler, with 0, NULL or `_NLSCMPERROR` returned.
- `_ismbcspace`: the single-byte `isspace` set.

## Inferred, not documented

- `_resetstkoflw` returns nonzero when the stack pointer lies at least a page
  above the TEB's `StackLimit`. minwine commits each thread's stack whole,
  apart from its lowest reserved page, and has no `PAGE_GUARD` stack growth,
  so there is no guard page to restore. A program that recovers from an
  actual stack overflow is not served: limit `stack-guard-page`.
- `_expand` with size 0 asks for one byte.
- `_mbsinc(NULL)`: Learn says the function "returns EINVAL"; minwine returns
  NULL, with `EINVAL` and the handler. A pointer-returning function returning
  22 would be a bad pointer.
- `_mbsrev` drops an incomplete last lead byte (it becomes the terminator);
  the `crt::mbstring` matching functions never match an incomplete character,
  as `_mbschr` (D796).
- `_mbsicmp`, `_mbslwr_s`, `_mbsupr_s` change the case of single-byte
  characters only. Double-byte characters (full-width Latin in cp932) are
  compared and kept as they are.
- `_wcsicoll`, `_mbscoll` and `_mbsicoll` order as `_wcsicmp`, `_mbscmp` and
  `_mbsicmp`: the C locale's collation. Another locale's collation order is
  limit `locale-collation`.
- `_ismbcspace` is 0 for any double-byte character.
- `_wmakepath_s` takes the drive's first unit and adds `:`. A result that does
  not fit leaves the path empty when its size allows, calls the handler and
  returns `ERANGE`.

## Wine 11.23 differences (D49)

The oracle (`cargo xtask oracle m11_mfc_crt`) disagrees with Learn on these
checks. The golden case `m11_mfc_crt` leaves them out. `m11_mfc_crt_learn`
runs the same program with the argument `learn`, adds them back and checks
itself (`oracle = no`).

- Wine calls no invalid parameter handler from `_expand(NULL)`,
  `_wcslwr_s`, `_wcsupr_s`, `_ultow_s` with a bad radix, or `_wmakepath_s`.
  It returns the documented error value and sets `errno`.
- Wine's `_expand` sets no `ENOMEM` above `_HEAP_MAXREQ`.
- Wine's `fgetws` does not check a NULL buffer or a count of 0.
- Wine faults on NULL in `_wcsicoll`, `fputws`, `_mbspbrk`, `_mbscspn`,
  `_mbsstr`, `_mbscoll` and `_mbsinc`.

## Consequences

- Tests: `crates/crt` host tests (the `mbstring`, `secure`, `splitpath` and
  `allocation` modules, cp932 lead bytes for the double-byte paths), the
  guest program `tests/guest-progs/m11_mfc_crt.c`, the conformance cases
  `m11_mfc_crt` (Wine golden) and `m11_mfc_crt_learn` (self-checking).
- `_ui64tow_s` now shares `secure::int_text_s` with the new conversions.
  `getwc` and `fputwc` keep their behaviour; their bodies became `get_wide`
  and `put_wide` so that `fgetws` and `fputws` hold one lock per call.
- `api/scope.txt` plans the 33 functions for M11. `api/status.txt` marks
  `_resetstkoflw`, the collation functions, `_mbsicmp`, `_mbslwr_s`,
  `_mbsupr_s` and `_ismbcspace` partial for the limits above.
- Ruled out: guard-page stack growth for `_resetstkoflw` (a change to the
  stack model that no target needs), and locale collation tables.
