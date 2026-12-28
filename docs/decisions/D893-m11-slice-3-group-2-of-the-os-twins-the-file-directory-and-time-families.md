# D893. M11: slice 3 group 2 of the OS twins, the file, directory and time families, with their 85 plain functions

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D897, D1461, D1463
- **Superseded by:** —

**Decision.** ucrtbase gains 85 plain functions of the file, directory and
time families that it lacked, and 83 `_o_` twins. Each plain function is
built on its existing sibling core (the 64-bit time functions, `_stat64`,
`_fstat64`, `_utime64`, `_futime64`, `_lseek`, `_filelengthi64`,
`_findfirst64i32`, `_wsopen_s`, `_mktemp_s`, `_wmakepath_s`, `_getenv`,
`fdopen`, `freopen_s`, `perror` and `_create_locale`) with width and size
adapters only. 32-bit times end at 23:59:59 January 18, 2038 UTC
(Learn), the 64-bit ones at the end of 3000. Each twin is classed by D887
and built as D154, D887 and D888 describe. Ten names stay absent:
`tmpnam_s` and `_wtmpnam_s` have no twin yet, and `_Getdays`,
`_Getmonths`, `_Gettnames`, `_Strftime`, `_W_Getdays`, `_W_Getmonths`,
`_W_Gettnames` and `_Wcsftime` are left out with their twins.

## The plain functions

Every one follows Learn's page for it. What is not on Learn's page is
marked inferred.

- **32-bit time.** `_gmtime32`, `_gmtime32_s`, `_localtime32`,
  `_localtime32_s`, `_mktime32`, `_mkgmtime32` and `_difftime32` are their
  64-bit cores on a `__time32_t`. `_mktime32` and `_mkgmtime32` return -1
  with `EINVAL` past the 2038 end, the `tm` unchanged. `_ctime32_s`,
  `_ctime64_s`, `_wctime32_s` and `_wctime64_s` follow Learn's error table.
  A time past the width's end is `EINVAL` with an empty string and no
  handler (inferred, as `_localtime64_s`). `_wctime32` and `_wctime64` use
  the state's `tm` and `asctime` buffers.
- **Clock.** `_ftime32`, `_ftime32_s` and `_ftime64_s` are `_ftime64`
  (D892). `_timespec32_get` and `_timespec64_get` support `TIME_UTC` only.
  A NULL pointer goes through the handler (inferred: Learn names no error).
  The 32-bit form returns 0 past 2038 (inferred). `_strdate`, `_strtime`,
  their `_s` and wide forms write `MM/DD/YY` and `HH:MM:SS` of
  `GetLocalTime`, with Learn's `_s` error table.
- **`_getsystime` and `_setsystime`.** Learn has no page for them
  (inferred). `_getsystime` fills a `tm` from `GetLocalTime` and returns the
  milliseconds; `tm_yday` comes from the date and `tm_isdst` from
  `GetTimeZoneInformation`. `_setsystime` calls kernelbase's `SetLocalTime`,
  which minwine refuses with `ERROR_PRIVILEGE_NOT_HELD` (1314). The error is
  returned and recorded in `_doserrno` and `errno`. NULL is `EINVAL` with
  the handler. Tests never change the clock.
- **Descriptors.** `_tell` is `_lseek(fd, 0, SEEK_CUR)`. `_filelength` is
  `_filelengthi64`; a length above `LONG_MAX` is -1 with `EINVAL`
  (inferred, as `_lseek`). `_eof` compares the position with the end and
  puts the position back. `_fstat32` and `_fstat32i64` are `_fstat64` into
  the narrow layouts: a size above 2 GiB - 1 is `EOVERFLOW` and a time past
  2038 is stored as -1 (D892's rules). `_futime32` is `_futime64`.
- **Opening.** `_sopen` and `_sopen_dispatch` are `_sopen_s` (the dispatch
  form's `secure` flag is not read, as D892's `_wsopen_dispatch`).
  `_wcreat` is `_creat` with a wide name. `_umask_s` returns the old mask
  and refuses bits other than `_S_IREAD | _S_IWRITE` with `EINVAL` and the
  handler.
- **Names.** `_access_s`, `_waccess_s`, `_stat32`, `_wstat32`,
  `_wstat32i64`, `_utime32`, `_wutime32`, `_wutime64`, `_rmdir`, `_chdir`
  and `_wchdir` are their wide cores. A narrow name is converted with the
  file code page of the state's locale (D890).
- **Searches.** The 14 `_findfirst*` and `_findnext*` forms are
  `_findfirst64i32`'s core, which fills each documented record layout
  (`crt::abi`). A time past 2038 is stored as -1 in a 32-bit field
  (inferred).
- **Directories and drives.** `_chdrive` sets `X:` current. Outside 1 to 26
  it returns -1 with `EACCES`, `_doserrno` `ERROR_INVALID_DRIVE` and the
  handler (Learn). `_getdcwd` is `_wgetdcwd` (D892) converted as `_getcwd`.
  `_getdrives` is `GetLogicalDrives`. `_getdiskfree` is
  `GetDiskFreeSpaceW`; on failure it returns the OS error.
- **Templates and paths.** `_mktemp` and `_wmktemp` are `_mktemp_s`'s core
  sized by the template, and `_wmktemp_s` is that core in UTF-16 units. The
  handler runs where the `_s` form runs it (inferred). `_makepath_s`,
  `_makepath` and `_wmakepath` are `_wmakepath_s`'s core (D865); the plain
  forms are unbounded.
- **`_searchenv`.** `_searchenv_s` and its forms look in the current
  directory, then in the variable's directories, in the state's own
  environment table (D888). Not found leaves an empty string and `ENOENT`
  (inferred). A result too long for the buffer is `ERANGE` with the handler
  (inferred, as `_wmakepath_s`). `_searchenv` writes into `_MAX_PATH`.
- **Streams.** `_wfdopen` and `_wfreopen_s` are `_fdopen` and `freopen_s`
  with a wide mode and name. `tmpfile_s` opens a `w+b` stream (Learn). The
  file is created in the root of the current drive, as Learn says, and is
  deleted on close. `_rmtmp` closes every stream `tmpfile_s` made and
  returns how many.
- **`tmpnam_s` and `_wtmpnam_s`.** The name is `GetTempPathW`'s directory,
  then `s`, the process id and a counter in base 32 (the form is inferred;
  Learn only promises names unique in that directory). Names that exist are
  skipped. A buffer too small is `ERANGE` without the handler (inferred).
- **Other.** `_wperror` converts the prefix with the state's `LC_CTYPE`
  code page (inferred), then writes as `perror` does with the state's
  `errno`. `_wcreate_locale` is `_create_locale` (D892) of the ASCII name.
  Every name `setlocale` accepts is ASCII, so a wide name with any other
  character gives NULL, as an unknown name does.

## The twins

| twins | class | state |
|---|---|---|
| `_o__getdrives` | K1 | alias: no CRT state |
| `_o__gmtime32`, `_o__gmtime32_s`, `_o__mkgmtime32`, `_o__difftime32`, `_o__timespec32_get`, `_o__timespec64_get`, `_o__strdate` and `_o__strtime` with their `_s` and wide forms, `_o__getsystime`, `_o__setsystime` | K2 | the OS errno, `_doserrno` and handler; the OS state's `tm` buffer |
| `_o__tell`, `_o__eof`, `_o__filelength`, `_o__fstat32`, `_o__fstat32i64`, `_o__futime32` | K2 | the OS errno and handler; one descriptor table |
| wide names: `_o__waccess_s`, `_o__wstat32`, `_o__wstat32i64`, `_o__wutime32`, `_o__wutime64`, `_o__wchdir`, the seven `_o__wfind*`, `_o__wmktemp`, `_o__wmktemp_s` | K2 | the OS errno and handler |
| `_o__chdrive`, `_o__getdiskfree`, `_o__makepath`, `_o__makepath_s`, `_o__wmakepath`, `_o__wcreate_locale` | K2 | the OS errno and handler; the allocation in the OS state |
| narrow names: `_o__access_s`, `_o__chdir`, `_o__getdcwd`, `_o__rmdir`, `_o__stat32`, `_o__utime32`, `_o__mktemp`, the six narrow `_o__find*` | K2L | the OS locale's file code page (D890's rule) |
| `_o__wperror` | K2L | the OS errno and the OS `LC_CTYPE` code page |
| `_o__localtime32`, `_o__localtime32_s`, `_o__mktime32`, `_o__ctime32_s`, `_o__ctime64_s`, `_o__wctime32`, `_o__wctime32_s`, `_o__wctime64`, `_o__wctime64_s`, `_o__ftime32`, `_o__ftime32_s`, `_o__ftime64_s` | K3 | the OS state's own zone (D888), as `_o__localtime64` |
| `_o__sopen`, `_o__sopen_dispatch`, `_o__wcreat`, `_o__wfdopen`, `_o__wfreopen_s` | K3 | the OS `_fmode`, the shared `_umask` and stream table (D888) |
| `_o__umask_s`, `_o_tmpfile_s`, `_o__rmtmp` | K3 | the one `_umask` and the one stream table (D888) |
| `_o__searchenv`, `_o__searchenv_s`, `_o__wsearchenv`, `_o__wsearchenv_s` | K3 | the OS state's own environment table (D888); the narrow forms in the OS locale |

The current directory is the process's, so the twins of `_chdir`,
`_wchdir` and `_chdrive` change it for both states.

## Absent, and why

- `_o_tmpnam_s` and `_o__wtmpnam_s`: is the name counter per CRT state? If
  it is, the twin would start its own sequence and could repeat a name the
  plain function gave. That is unsettled, so both twins stay absent (D887).
- `_Getdays`, `_Getmonths`, `_Gettnames`, `_Strftime` and their `_W_` forms
  and `_Wcsftime`: Learn names them but gives no layout for the
  `_Gettnames` block, no text format for `_Getdays` and `_Getmonths`, and no
  meaning for `_Strftime`'s last argument. Implementing them would be
  guessing. They keep their `later` lines in `api/scope.txt`.

## Evidence and what is inferred

No native run backs this group.

- The plain functions follow Learn and are checked against Wine 11.23
  where Wine follows Learn (`m11_crt_slice3b`, Wine golden).
- The handler paths and the rest of Learn's contract are checked in the
  self-checking `m11_crt_slice3b_learn` (D49).
- The twins are checked in `m11_os_twins`.

**Where Wine 11.23 departs from Learn (D49).** These checks are kept out of
the golden and run only in the learn case:

- `_mkgmtime32` of 2038-01-19 succeeds in Wine;
- `_eof` and `_fstat32` of a closed descriptor do not fail there as Learn
  says;
- `_mktemp` of a template with four `X`s is not `EINVAL`;
- Wine has no `_getsystime`, `_setsystime`, `_umask_s`, `_findfirst32i64`
  or `_wfindfirst32i64`.

**Carried over from earlier native runs, not observed for these names:**

- a narrow-name twin converting in the OS locale (D890);
- the OS state's own zone, `_fmode` and environment table, and the shared
  `_umask` and stream table (D888 r1).

**Left for a native probe:**

- `_Getdays`, `_Getmonths` and `_W_` forms: the text in "C" and en-US;
  `_Gettnames`: the block's layout and size; `_Strftime` with a NULL last
  argument;
- whether `_o_tmpnam_s` continues the plain function's sequence, and the
  real `tmpnam_s` name form;
- `_searchenv_s`: the result when the file is not found, when the variable
  is missing, and whether `ERANGE` calls the handler; the same for
  `_strdate_s` with a short buffer;
- `_getsystime` and `_setsystime`: their results and NULL handling;
  whether an unprivileged `_setsystime` sets `_doserrno` 1314;
- `_filelength` of a file above 2 GiB;
- whether `_mktemp` calls the handler;
- `_timespec_get` with a NULL pointer;
- `_wperror`'s code page for the prefix;
- `_ctime32_s` and `_ctime64_s` past their width's end;
- what the 32-bit `_stat`, `_fstat` and `_find` forms store for a time past
  2038.

## Rules out

- Fake success for `_setsystime`, or changing the host clock.
- Stubs for the eight locale-time names or the two tmpnam twins: they are
  absent, so `GetProcAddress` returns NULL and a static import gets the
  logging thunk.
- Separate 32-bit cores: each 32-bit or narrow-layout form stays an adapter
  over its 64-bit sibling.
