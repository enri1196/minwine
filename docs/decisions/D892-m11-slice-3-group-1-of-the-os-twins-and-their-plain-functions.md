# D892. M11: slice 3 group 1 of the OS twins, with their 22 plain functions, and minwine's `_locale_t`

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D897
- **Superseded by:** —

**Decision.** ucrtbase gains 22 plain functions it lacked and their 22
`_o_` twins: `rename`, `_stat64i32`, `_stat32i64`, `_fstat64i32`,
`_wtoi64`, `_heapchk`, `_ftime64`, `_getcwd`, `_creat`, `_create_locale`,
`_free_locale`, `_strtod_l`, `_strtof_l`, `_strtol_l`, `_chsize`,
`_wsopen_dispatch`, `_wgetdcwd`, `__std_type_info_destroy_list`,
`_purecall`, `_itow`, `_mbstrlen` and `_memicmp`. A `_locale_t` is one
process-heap block, `crt::abi::LocaleObject`: the public
`__crt_locale_pointers` (`locinfo`, `mbcinfo`), the public
`__crt_locale_data_public` that `locinfo` points to (the `LC_CTYPE` class
table, `MB_CUR_MAX` and code page the SDK's inline ctype functions read),
then minwine's five categories as a `crt::locale::State` word. `mbcinfo` is
NULL. Each twin is classed by D887 and built as D154 and D887 describe; no
twin of this group stays absent.

## The plain functions

Each follows Learn's page for it and its nearest sibling in ucrtbase:

- `rename` is `_wrename` (D435) of both names, converted as every narrow
  name is (D888, D890). Like `_wrename` it does not check for NULL: the
  conversion fails with `ERROR_INVALID_PARAMETER`, so `EINVAL` and no
  handler.
- `_stat64i32` and `_stat32i64` are `_stat64` of the converted name.
  `_stat64i32` refuses a size above 2 GiB - 1 with `EOVERFLOW`, as
  `_wstat64i32` does (D182). `_stat32i64` stores -1 for a time that does
  not fit in 32 bits (inferred: the "no time" value `_findfirst` stores).
  `_fstat64i32` is `_fstat64` with the same `EOVERFLOW` rule, its checks in
  `_fstat64`'s order.
- `_wtoi64` is `_atoi64` in UTF-16 units. `_itow` is `_itoa` in UTF-16
  units: a bad radix or a NULL buffer is `EINVAL` with the handler, and
  leaves an empty string when there is a buffer.
- `_heapchk` returns `_HEAPOK` when `RtlValidateHeap` passes on the process
  heap, else `_HEAPBADNODE`. Learn's `ENOSYS` case cannot happen here, so it
  touches no CRT state.
- `_ftime64` gives the UTC time and its milliseconds, the state's
  `_timezone` in minutes, and whether daylight time is in effect now,
  running the state's `_tzset` first if nobody has. NULL is `EINVAL` with
  the handler.
- `_getcwd` is `_wgetcwd` with the directory converted to the file code page
  of the state's locale; `maxlen` counts bytes.
- `_wgetdcwd(0, ...)` is `_wgetcwd`. For a drive outside A: to Z:, or one
  `GetDriveTypeW` reports as missing, it calls the handler and returns NULL
  with `EACCES` (Learn). It does not set `_doserrno` (inferred). Otherwise
  it returns `GetFullPathNameW("X:.")`, sized and allocated as `_wgetcwd`.
- `_creat` is `_open(path, _O_CREAT | _O_TRUNC | _O_RDWR, pmode)` (Learn).
  `_chsize` is `_chsize_s` with a `long` size, returning 0 or -1.
- `_wsopen_dispatch(path, oflag, shflag, pmode, pfh, secure)`, which the
  SDK's inline `_wsopen` and `_wopen` call, is `_wsopen_s` with its
  arguments reordered. In Microsoft's CRT, `secure` chooses between the `_s`
  and the plain validation; minwine validates both the same way, so the flag
  is not read.
- `_create_locale(category, name)` accepts the names `setlocale` accepts
  (D889) and sets `name` in `category` (`LC_ALL` sets all five) and "C" in
  the others. It returns NULL for any other name, for a NULL name and for a
  category outside `LC_ALL` to `LC_TIME`, without setting `errno` and
  without calling the handler (inferred: Learn names no error).
  `_free_locale` frees the block, and NULL does nothing.
- `_strtod_l`, `_strtof_l` and `_strtol_l` are their plain functions. The
  locale, or the calling state's locale when it is NULL, would give the
  decimal point and the spaces, but every locale minwine has uses '.' and
  the "C" spaces (D889), so the locale is not read.
- `_mbstrlen` counts characters in the state's `LC_CTYPE` locale, not in the
  `_setmbcp` page (Learn): every byte in "C" and 1252, UTF-8 sequences in a
  UTF-8 locale. An invalid sequence returns -1 with `EILSEQ`. NULL returns
  -1 with `EINVAL` and the handler (inferred, as `mbstowcs` here).
- `_memicmp` compares the first `count` bytes, NULs included, folding them as
  `_strnicmp` does (A to Z, D889). A count of 0 returns 0; otherwise a NULL
  buffer returns `_NLSCMPERROR` with `EINVAL` and the handler (Learn).
- `__std_type_info_destroy_list` is ucrtbase's copy of vcruntime140's
  (D772): flush the `SLIST_HEADER`, then free each node.
- `_purecall` is the calling state's `abort`: its `SIGABRT` handler, then
  the one abort behaviour (D891). ucrtbase exports no `_set_purecall_handler`
  yet, so no purecall handler runs first. vcruntime140's own `_purecall` is
  unchanged.

## The twins

| twin | class | state |
|---|---|---|
| `_o__heapchk`, `_o__free_locale`, `_o___std_type_info_destroy_list` | K1 | aliases: no CRT state |
| `_o__wtoi64`, `_o__itow` | K2 | the OS errno and handler (convert) |
| `_o__fstat64i32`, `_o__chsize` | K2 | the OS errno, `_doserrno` and handler; the one descriptor table |
| `_o__wgetdcwd` | K2 | as `_o__wgetcwd` (wide-files) |
| `_o__create_locale` | K2 | the allocation reports in the OS state; the object belongs to the caller |
| `_o_rename`, `_o__stat64i32`, `_o__stat32i64`, `_o__getcwd` | K2L | the OS locale's file code page (D890's narrow-files rule) |
| `_o__mbstrlen` | K2L | the OS state's `LC_CTYPE` |
| `_o__memicmp`, `_o__strtod_l`, `_o__strtof_l`, `_o__strtol_l` | K2L | as `_o__strnicmp` and `_o_strtod` (D889): no locale read, the OS errno and handler |
| `_o__creat`, `_o__wsopen_dispatch` | K3 | as `_o__sopen_s` and `_o__wsopen_s`: the OS `_fmode`, the shared `_umask` (D888) |
| `_o__ftime64` | K3 | the OS state's own zone (D888), as `_o__localtime64` |
| `_o__purecall` | K3 | the OS state's signal table and the one abort behaviour (D888, D891), as `_o_abort` |

## Evidence and what is inferred

No native run backs this group. The plain functions follow Learn and are
checked against Wine 11.23 where Wine follows Learn (`m11_crt_slice3a`).
The handler paths, `_wtoi64`'s saturation, the public `_locale_t` data and
`_purecall` are checked in the self-checking `m11_crt_slice3a_learn`; Wine
does not saturate `_wtoi64` and its `_purecall` does not go through
`abort`. The twins are checked in `m11_os_twins`.

Two kinds of twin rule rest on earlier native runs and are carried over
here, not observed for these names:

- a narrow-name twin converting in the OS locale (D890);
- `_o__purecall` behaving as `_o_abort` (D888 r1 `child-abort`).

These questions are left for a native probe:

- what `_stat32i64` stores for a time past 2038;
- whether `_create_locale` with a bad category or a NULL name calls the
  handler or sets `errno`;
- whether `_wgetdcwd` on a missing drive sets `_doserrno`;
- `_purecall`'s exit code and whether it reaches `SIGABRT` with no purecall
  handler set; also whether the OS state has its own purecall handler;
- whether `_wsopen_dispatch`'s `secure` flag changes any result;
- what `_mbstrlen(NULL)` does;
- what `_heapchk` returns on a damaged heap;
- whether `rename(NULL, ...)` calls the handler.

## Rules out

- A `_locale_t` that copies Microsoft's internal `__crt_locale_data` beyond
  its public head. Only the public head has a layout programs read.
- Reading the `_locale_t` in the `_l` conversions while every locale minwine
  has uses the "C" number format.
- A fake-success `_purecall` or `_heapchk`.
