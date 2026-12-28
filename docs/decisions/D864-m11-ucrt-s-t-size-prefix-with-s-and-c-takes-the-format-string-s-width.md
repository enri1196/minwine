# D864. M11: UCRT's T size prefix with s and c takes the format string's width

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** D1463
- **Superseded by:** —

**Decision.** ucrtbase's printf engine (`crates/crt` `printf`) accepts a
`T` size prefix before `s` and `c`: the argument is as wide as the format
string, narrow (`char`, `char *`) in the printf functions and wide
(`wchar_t`, `wchar_t *`) in the wprintf ones, whatever
`_CRT_INTERNAL_PRINTF_LEGACY_WIDE_SPECIFIERS` says. Width, precision, the
`-` flag, `(null)` for a NULL string and positional `_p` parameters apply
as for `%s` and `%c`. `T` before any other conversion, `%TS` and `%TC`
included, stays an invalid specification (the invalid parameter handler,
-1, `EINVAL`). The engine's `Config` gains `t_size`; only ucrtbase sets it:
msvcrt.dll's printf and ntdll's `RtlFormatMessage` inserts keep `T`
invalid.

## Context

The Last of Us Part I loads Microsoft's mfc140u.dll (D859). In run r24
mfc140u called
`__stdio_common_vsnwprintf_s(4, buf, 0x112, 0x111, L"%TsMFC140%Ts.DLL", ...)`
to build its satellite DLL's name from two wide strings. minwine's engine
took `T` for an unknown specification, the invalid parameter handler ran
and the process fast-failed (`FAST_FAIL_INVALID_ARG`).

## Inferred, not documented

Learn's "Format specification syntax: printf and wprintf functions" lists
the size prefixes `hh`, `h`, `j`, `l`, `L`, `ll`, `t`, `w`, `z`, `I`, `I32`
and `I64`; it does not mention `T`. The rule above is inferred from the MFC
call (a wide DLL name built from wide strings with options 4) and from the
prefix's evident purpose, a character width that follows the function
whether or not the legacy wide specifiers are on. Wine 11.23 formats
every line of `tests/guest-progs/m11_printf_tsize.c` the same way, so its
conformance case `m11_printf_tsize` is an ordinary golden from
`cargo xtask oracle`. Not observed on Windows: `T` with `S`, `C`, `Z`,
`n` or the integer and floating conversions, and whether msvcrt.dll or
ntdll accept it; those stay invalid until a native run or a program shows
otherwise.
