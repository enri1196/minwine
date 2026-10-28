# M8b msvcrt subset (Task 06)

Status: **in progress (Task 06).** The export subset, the data/function split
and the heap decision (D115) are fixed here. The state contract, FILE contract,
emission pattern and test matrix are not written yet, so Task 06 is not closed.

## Export subset

The exports are the 192 symbols that the corpus imports from `msvcrt.dll`, read
from the import tables of every corpus executable and companion DLL
(`target/m8b/imports/by-dll.tsv`, `missing.tsv`). Corpus imports from
`lua54.dll`, `zstd.exe`, `7za.exe`, `busybox64u.exe` and `lz4.exe` are all included.
This list is the freeze input; no other msvcrt function is in M8b. The import table does not record whether a
symbol is data or code, so the split comes from Wine's `msvcrt.dll` export table
(the pinned oracle's copy under `/opt/wine-cachyos/lib/wine/x86_64-windows/`): an
export whose RVA lies in the `.data` section is data. Nine of the 192 are data:
`__argv`, `__initenv`, `__mb_cur_max`, `_acmdln`, `_commode`, `_environ`, `_fmode`,
`_iob` and `_timezone`. `_errno` is code (`_errno()` returns `int *`). The rest are
functions. The full list follows:

```text
??1type_info@@UEAA@XZ, ?terminate@@YAXXZ, _CxxThrowException, _XcptFilter,
__C_specific_handler, __CxxFrameHandler, ___lc_codepage_func, ___mb_cur_max_func, __argv,
__dllonexit, __doserrno, __getmainargs, __initenv, __iob_func, __lconv_init, __mb_cur_max,
__set_app_type, __setusermatherr, _access, _acmdln, _amsg_exit, _assert, _beginthreadex,
_c_exit, _cexit, _chdir, _chmod, _close, _commode, _creat, _ctime64, _dup, _dup2, _environ,
_errno, _exit, _fdopen, _filbuf, _filelengthi64, _fileno, _fmode, _fstat64, _fullpath,
_get_osfhandle, _getch, _getche, _getcwd, _getpid, _gmtime64, _initterm, _iob, _isatty,
_localtime64, _lock, _lseeki64, _mkdir, _mktemp, _mktime64, _onexit, _open, _open_osfhandle,
_pclose, _pipe, _popen, _purecall, _putenv, _read, _rmdir, _setjmp, _setmode, _spawnve,
_stat64, _strdup, _stricmp, _strnicmp, _strtoi64, _strtoui64, _telli64, _time64, _timezone,
_tzset, _umask, _unlink, _unlock, _utime64, _vscprintf, _vsnprintf, _wcsnicmp, _write, abort,
acos, asin, atexit, atof, atoi, bsearch, calloc, clearerr, clock, cosh, exit, fclose, feof,
ferror, fflush, fgetc, fgetpos, fgets, fopen, fprintf, fputc, fputs, fread, free, freopen,
frexp, fseek, fsetpos, ftell, fwrite, getc, getchar, getenv, isalnum, isalpha, iscntrl,
isdigit, isgraph, islower, isprint, ispunct, isspace, isupper, isxdigit, ldexp, localeconv,
log10, longjmp, malloc, memchr, memcmp, memcpy, memmove, memset, perror, putc, putchar, qsort,
rand, realloc, remove, rename, setbuf, setlocale, setvbuf, signal, sinh, sprintf, srand,
sscanf, strcat, strchr, strcmp, strcoll, strcpy, strcspn, strerror, strftime, strlen, strncmp,
strncpy, strpbrk, strrchr, strspn, strstr, strtok, strtol, strtoul, system, tan, tanh, tmpfile,
tmpnam, tolower, toupper, ungetc, vfprintf, wcscmp, wcscpy, wcslen, wcsncmp, wcsstr
```

## Public FILE layout (verified)

The non-UCRT `struct _iobuf` in `corecrt_wstdio.h` was copied field for field
into a probe and compiled with the pinned mingw toolchain, then run under the
oracle Wine: size 48, `_ptr` 0, `_cnt` 8, `_base` 16, `_flag` 24, `_file` 28,
`_charbuf` 32, `_bufsiz` 36, `_tmpfname` 40.

## Heap ownership (decided: D115)

D107 says msvcrt has "its own state (heap, `errno`, ...)". Task 06 requires
recording the Windows-observed heap-handle semantics before choosing the
initialization call, and surfacing any conflict.

Observed (probe `target/m8b/probe/heap.c`, run under the oracle Wine):
`_get_heap_handle()` equals `GetProcessHeap()`; a `malloc` block validates in
the process heap with `HeapSize` 16; `malloc(0)` returns a non-NULL pointer.
Windows msvcrt returns the process heap from `_get_heap_handle` as well.

So msvcrt does not have a heap separate from the process heap. The user chose
option A, which D115 records: msvcrt owns its state, and allocates from the
process heap as Windows does. D107's "own heap" wording is corrected there.

## Classification of the 14 names the header check left unknown

The header scan could not classify these. Each is classified here from its use
in the corpus binaries (`target/m8b/imports/msvcrt-users.txt`) and from the
export pattern in this repository (a data export is declared `NAME DATA` in
`exports.def`, as `KiUserInvertedFunctionTable` is in ntdll).

| Name | Kind | Imported by | Requirement | Owner |
|---|---|---|---|---|
| `__getmainargs` | function | 7za, busybox, lua54, lz4, zstd | Returns `argc`, `argv`, `envp` from the process arguments and environment; `doWildCard` is accepted, wildcard expansion is Task 19 | Task 07 |
| `__initenv` | data (`char **`) | 7za, busybox, lua54, lz4, zstd | Startup stores the environment pointer here | Task 07 |
| `_commode` | data (`int`) | 7za, busybox, zstd | Default commit mode, 0 | Task 07 |
| `__set_app_type` | function | 7za, busybox, lua54, lz4, zstd | Stores the application type (console) | Task 07 |
| `__dllonexit` | function | 7za, lua54 | Registers DLL exit handlers; returns the handler or NULL | Task 07 |
| `__lconv_init` | function | lua54, lz4 | Initialises the `lconv` structure used by `localeconv` (D107 locales) | Task 18 (locale) with Task 07 |
| `_amsg_exit` | function | busybox, lua54, lz4, zstd | Writes a runtime error report and terminates with exit code 255 (the oracle agrees; D118 corrects "the given code") | Task 07 |
| `_lock`, `_unlock` | functions | lua54, lz4, zstd | Lock table indexed by lock number, one mutex per index | Task 07 |
| `_iob` | data (`FILE[3]`) | 7za | Standard streams, 48-byte `FILE` stride | Task 08 (needs FILE) |
| `__CxxFrameHandler`, `_CxxThrowException`, `?terminate@@YAXXZ`, `??1type_info@@UEAA@XZ` | functions | 7za | C++ exception support, the FH3 path of Task 13 and 14 | Task 14 |

Four of these (`__CxxFrameHandler`, `_CxxThrowException`, `?terminate`,
`??1type_info`) belong to the C++ exception ABI in Tasks 13 and 14, not to the
C runtime startup in Task 07. Until then they are not exported by our msvcrt, so
a call to them fails closed.
