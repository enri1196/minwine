# D796. M11: the CRT functions God of War (2018) and Ragnarok import: ucrtbase, vcruntime140's setjmp and uncaught exceptions, msvcp140's _Locinfo, _Mbrtowc and _MP_*

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M11
- **Amended by:** D1265, D1460, D1462
- **Superseded by:** —

**Decision.** God of War (2018) and God of War Ragnarok import 31 C
runtime functions that minwine did not export. Each missing import ended
the game with `STATUS_NOT_IMPLEMENTED` before its first call. minwine now
exports all of them:

- **ucrtbase (17):** `_chmod`, `_ctime64`, `_filelengthi64`, `freopen`,
  `_mbschr`, `_mbsnbcpy`, `_mktemp_s`, `qsort_s`, `strncat_s`, `_telli64`,
  `_ui64tow_s`, `_utime64`, `wcsncat_s`, `wcsrtombs`, `wcstok`, `_wcsupr`,
  `_wfreopen`.
- **vcruntime140 (2):** `__intrinsic_setjmp` and `longjmp`, plus
  `__uncaught_exception` and `__uncaught_exceptions` for msvcp140.
- **msvcp140 (12):** `operator<<(basic_streambuf *)`,
  `locale::id::operator size_t`, `_Locinfo::_Getcvt`, `_W_Getdays`,
  `_W_Getmonths`, `get_new_handler`, `uncaught_exception`, `_Mbrtowc`,
  and `_MP_Add`, `_MP_Get`, `_MP_Mul`, `_MP_Rem`.

Each function follows its Microsoft Learn page where Learn has one. The C
and C++ standards fill in where Learn defers to them. Wine was read for
understanding only; nothing was copied. No native Windows run was made
for this decision.

## ucrtbase

Most of these are thin layers over functions minwine already had:

- `_telli64` is `_lseeki64(fd, 0, SEEK_CUR)`.
- `_filelengthi64` seeks to the end and back.
- `_ctime64` is `asctime(_localtime64(t))` in the thread's `asctime`
  buffer.
- `_chmod` widens the name and calls `_wchmod`.
- `_utime64` opens the file for writing and calls `_futime64`. It keeps
  `_futime64`'s `errno` when it closes the descriptor.
- `freopen` and `_wfreopen` share `freopen_s`'s reopen and return the
  `FILE` or NULL.
- `qsort_s` passes the context to the comparison as its first argument.
- `_ui64tow_s` is `_ui64toa_s` in UTF-16 units.
- `wcstok` is `wcstok_s`'s tokenizer. `wcstok_s` now uses the same
  `GuestPtr`-typed code.
- `strncat_s` and `wcsncat_s` follow Learn's error table and its examples
  (`crt::secure::nconcat`): `_TRUNCATE` returns `STRUNCATE`, and a
  destination that is too small is `ERANGE` and cleared.
- `wcsrtombs` converts character by character with `wcrtomb`'s rules.
- `_wcsupr` uses minwine's Unicode `towupper`.
- `_mbschr` and `_mbsnbcpy` read lead bytes of the multibyte code page.
  minwine's code pages (1252, UTF-8) have none, so they act on single
  bytes today.
- `_mktemp_s` checks the template (`crt::fileinfo::mktemp_template`) and
  writes five digits from the thread id. It then probes letters `a` to
  `z` with `GetFileAttributesW`.

**Documented (Learn).** The functions' results, the invalid-parameter
cases (handler, then `EINVAL`), `_mktemp_s`'s template rules and its
"letter, then five digits of a unique value" form, and the `wcsrtombs`
result for `*wcstr` at the terminator and at an unconvertible character.

**Inferred.**

- `wcstok` with a NULL context uses the thread's own saved pointer (the
  per-thread data's `wcstok` slot).
- `freopen` with a NULL path gives `EBADF` without the handler, as
  `freopen_s` here does.
- `_mktemp_s` with all 26 names taken returns `EEXIST` and an empty
  string, without the handler.
- `_mktemp_s`'s digits are the thread id modulo 100000.
- `_mbschr` treats an incomplete two-byte character as matching nothing.
- `_mbsnbcpy` does not copy a two-byte character that the count would
  split.

## vcruntime140

**setjmp and longjmp.** `__intrinsic_setjmp` and `longjmp` are export
forwarders to ntdll's `_setjmp` and `longjmp`, as ucrtbase's already
were. D80 already said this: the x64 `_JUMP_BUFFER`, and a `longjmp` with
a nonzero `Frame` unwinds with `RtlUnwindEx` and a `STATUS_LONGJUMP`
record, so destructors and `__finally` blocks run. `m11_crt_gaps` checks
the values returned and four `__finally` blocks run by one `longjmp`.
Forwarders are not listed in `api/status.txt`. They take their target's
status.

**Uncaught exceptions.** `std::uncaught_exception()` is true "only if a
thrown exception is being currently processed" (Learn). The window where
program code can see that is while a frame's unwind actions run:
destructors and cleanup funclets between the throw and the catch.

- vcruntime-eh's frame handler counts the frames it is unwinding for a
  thrown C++ exception. The count lives in a new field `unwinding` of the
  per-thread exception block (offset 0x20; the block is now 40 bytes).
- It counts unwinds to a C++ catch block (minwine's consolidation record
  over a C++ record) and unwinds of a C++ exception to an SEH handler.
- It does not count a `longjmp` or an SEH exception, since those are not
  thrown exceptions.
- `__uncaught_exceptions()` returns the count, and
  `__uncaught_exception()` returns whether it is nonzero.

How Microsoft's runtime keeps its own counter is not observed, so this
model is inferred. In particular, the catch object's copy constructor
runs outside the counted window. msvcp140's `uncaught_exception` calls
vcruntime140's `__uncaught_exception`.

## msvcp140

The layouts of `_Locinfo`, `_Cvtvec`, `_Yarn<wchar_t>` and `_MP_arr` are
in `docs/abi.md`. They are inferred from the public headers' declarations
as remembered. They were not checked against `docs/abi.md`'s pinned STL
commit, nor against the games' machine code. `stl/src` was not read.

**`operator<<(basic_streambuf *sb)`** follows [ostream.inserters]. It is
an unformatted output function:

- a null `sb` sets `badbit`;
- characters move from `sb` (`sgetc`, then `snextc`) to the stream's
  buffer (`sputc`) until `sb` ends;
- a failed insertion sets `badbit` and leaves that character in `sb`;
- if nothing was inserted, it sets `failbit`;
- `width` is not reset.

A C++ exception from either buffer is not caught, as D169 already says
for the other inserters.

**`locale::id::operator size_t`** returns `_Id`. If `_Id` is still 0, it
first sets `_Id = ++_Id_cnt` under the locale lock (lock 0). This is
inferred from the header's `id` (one `size_t`, zero until stamped) and the
exported `_Id_cnt`.

**`_Locinfo::_Getcvt`** fills the `_Cvtvec` through the hidden return
pointer from ucrtbase:

- the code page from `___lc_codepage_func`;
- `MB_CUR_MAX` from `___mb_cur_max_func`;
- `_Isclocale`: whether `LC_CTYPE`'s locale name is NULL;
- outside the "C" locale, the lead-byte bits of the code page.

**`_W_Getdays` and `_W_Getmonths`** return the "C" locale's names in the
header's `:Sun:Sunday:...` and `:Jan:January:...` form
(`crt::xlocinfo`). A copy made with ucrtbase's `malloc` goes into the
object's `_W_Days` or `_W_Months` yarn and the old copy is freed, as the
header's `_Yarn` assignment and the inlined destructor expect. If
`malloc` fails, the yarn is left empty and a static copy is returned.

minwine's ucrtbase has no localized names, so these return the "C" names
even under another locale. How the games construct their `_Locinfo`
was not checked. `_Locinfo_ctor` and `_Locinfo_dtor` are not exported
here, and they were not in the games' missing list either.

**`_Mbrtowc`** has `mbrtowc`'s contract (C11 7.29.6.3.2; Learn
"mbrtowc") under the `_Cvtvec`'s code page (`crt::xlocinfo::mbrtowc`):

- the "C" locale maps a byte to the unit of the same value;
- 1252 maps through `rtl::cp1252`;
- UTF-8 is restartable through the `mbstate_t`;
- an invalid sequence is -1 with `EILSEQ`, a partial one -2, the null
  character 0;
- a character outside the BMP is U+FFFD, since one `wchar_t` cannot hold
  it;
- any other code page (DBCS, other single-byte pages) fails fast with
  `STATUS_NOT_IMPLEMENTED`, since minwine's locales never produce one.

Inferred: `n == 0` is -2, and a NULL state uses an internal one.

**`_MP_*`** serve `<random>`'s linear congruential engines. These
compute `(a * x + c) mod m` with
`_MP_Mul(w, a, x); _MP_Add(w, c); _MP_Rem(w, m); _MP_Get(w)`. The
five-word array is msvcp140's own between these calls, so minwine keeps
the value in the first three words, least significant first, modulo
2^192 (`crt::multprec`). `_MP_Get` returns the low 64 bits. Inferred: an
`m` of 0 means 2^64.

**`get_new_handler`** returns msvcp140's handler. msvcp140's
`set_new_handler` is not exported here, so no handler can be set and the
result is NULL, which is the right answer for a program that never set
one.

## Tests

- `m11_crt_gaps` (self-checking, `// level: crt`) covers every ucrtbase
  function and vcruntime140's `__intrinsic_setjmp` and `longjmp`. It
  prints the `_mktemp_s` digits as an observe line.
- `m11_msvcp_gaps` (self-checking, Microsoft C++ ABI) covers every
  msvcp140 function. It also checks `uncaught_exception` in an
  intermediate frame's destructor, in the catching frame's destructor, in
  the catch block and outside a throw.
- Host unit tests in `crt`: `secure` (`nconcat`), `fileinfo`
  (`mktemp_template`, `mktemp_digits`), `multprec` (against `u128`), and
  `xlocinfo` (`mbrtowc`; the names against the NLS tables).
