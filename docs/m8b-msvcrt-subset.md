# M8b msvcrt subset (Task 06)

Status: **final (Task 06).** Closed on 2026-10-28; D119 records the contract.
The export subset, the data/function split, the heap decision (D115), the
state and FILE contracts, the emission pattern and the test matrix are fixed here.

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

## Heap ownership (decided: D115, reworded after review)

D115 decides that msvcrt keeps its own state and allocates from the process heap.
Its basis is the UCRT probe (`target/m8b/probe/heap.c`, linked against
`api-ms-win-crt-*`): under the pinned oracle Wine, UCRT's `_get_heap_handle()` is
`GetProcessHeap()`. Microsoft documents `_get_heap_handle` as the CRT's heap, not
`msvcrt.dll`'s specifically.

Not established: the probe did not link `msvcrt.dll`. Under the same oracle,
msvcrt's `malloc` and `realloc` blocks are not process-heap blocks (`HeapSize`
returns -1), because Wine's msvcrt uses its own small-block heap. Windows' msvcrt
was not observed, so Wine is not evidence for it.

Consequences: no test relies on which heap a block is in, and the `__dllonexit`
self-check (D49) does not assume process-heap placement.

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

## Owners of the data exports

| Name | Owner | Initial value and rule |
|---|---|---|
| `__initenv` | Task 07 (built) | `char **`, NULL until a program's startup stores `envp` (D118) |
| `_commode` | Task 07 (built) | `int`, 0 (D118) |
| `__argv` | Task 07 | `char ***`: the argv table that `__getmainargs` builds, stored once |
| `_acmdln` | Task 07 | `char *`: the command line from `GetCommandLineA`, stored at attach |
| `__mb_cur_max` | Task 07 | `int`, initially 1; C/1252 use 1 and UTF8 uses 4 (D177) |
| `_fmode` | Task 08 (built) | `int`, `_O_TEXT` (0x4000), as Microsoft documents and the oracle shows (D121); a caller may write it |
| `_environ` | Task 08 (built) | `char **`: the environment table, replaced by `_putenv` (the table `main` got stays valid) |
| `_iob` | Task 08 (built) | `FILE[3]`, see the FILE contract |
| `_timezone` | Task 19 (built) | `long`, PST8PDT's 28800 until `_tzset` sets it from `TZ` or the OS zone (D178) |

The rule for every data export: the exporting module owns the storage, a caller
reads it, and a caller writes only the entries the table marks as writable.

## State contract

msvcrt's state is its own statics, never ucrtbase's, and never forwarded to
ucrtbase (D107). Each item is independent of the other CRT's copy.

| State | Storage | Set up | Notes |
|---|---|---|---|
| process heap | `heap.rs` `HEAP` = `GetProcessHeap()` | attach, first | D115: blocks are process-heap blocks |
| argv and envp | process-heap tables, built once by `__getmainargs` | first call | returns -1 if argv cannot be built |
| per-thread block | heap block, one FLS slot whose callback frees it | first use on a thread; the slot is made at attach | holds `errno`, `doserrno`, the `strtok` and `wcstok` positions; covers threads the CRT did not create; lookup preserves `GetLastError` (the ucrtbase pattern, D104) |
| onexit tables | the caller's `begin`/`end` pointers (`__dllonexit`), and msvcrt's own `atexit` and `_onexit` table | under `EXIT_LOCK1` (8) | `exit` runs entries last in, first out |
| lock table | 48 `RTL_CRITICAL_SECTION` statics in `lock.rs` | attach; deleted by rollback | `_lock` and `_unlock` for callers' numbers; out of range is R6017 |
| standard descriptors | Task 08: fds 0 to 2 hold the `GetStdHandle` results | attach | the handle values are not checked on Windows; Task 08's `msvcrt_stdio` observes them |
| other descriptors | Task 08: a process-heap array of handle and flag entries, grown on demand | first `_open` | no fixed limit; `EMFILE` only when the heap cannot grow |
| locale | statics in `locale.rs`, D107 C/1252/UTF8 subset | attach | D177: separate global categories; per-thread public lconv/query buffers |

Errno isolation: msvcrt's `errno` is msvcrt's per-thread block, a different FLS
slot from ucrtbase's, so the two CRTs' values never alias.

## FILE contract

- **Public layout.** `FILE` is 48 bytes with the offsets verified above, and its
  stride in `_iob` is 48. Nothing else lives inside a `FILE`.
- **`_iob` and `__iob_func`.** `_iob` is a `FILE[3]` data export in msvcrt's
  `.data`: index 0 is stdin, 1 is stdout, 2 is stderr. `__iob_func()` returns
  `&_iob[0]`, so both name the same storage, which never moves.
- **Standard-stream initialization.** At attach `_ptr`, `_base`, `_cnt`, `_bufsiz`
  and `_tmpfname` are zero, `_file` is fds 0 to 2, and `_flag` holds the read or
  write flags: `_IOREAD` (1) for stdin, `_IOWRT` (2) for stdout and stderr, as
  `msvcrt_stdio` shows under the oracle (Task 08).
- **Direct buffer fields.** The legacy headers' `getc` and `putc` are macros that
  read `_cnt` and `_ptr` directly and call `_filbuf` or `_flsbuf` when `_cnt` is
  zero. msvcrt keeps `_ptr` and `_cnt` consistent with its buffer at every call
  that returns to the caller. `_base` and `_bufsiz` describe that buffer.
- **Internal state outside `FILE`.** A stream's state (buffer ownership, its
  critical section, text or binary mode, the one-character pushback, and the fd)
  lives beside the `FILE`, never inside it:
  - each of the three `_iob` streams keeps its state in a static array in msvcrt,
    indexed by stream number; `state_of(f)` compares `f` with `_iob` first;
  - a stream from `fopen` or `tmpfile` is a process-heap block `{ state, file: FILE }`
    with `file` at a fixed offset; `state_of(f)` subtracts that offset. The
    `FILE *` the caller holds is `&block.file`, so the public struct is unchanged.
- **Locking.** A stream's lock is the critical section in its state, not an entry
  of the 48-entry lock table. The table stays for callers' explicit `_lock`
  numbers, and it does not bound the number of open streams.
- **Ownership of results.** A `FILE` from `fopen` or `tmpfile` is released only by
  `fclose`. A `malloc` block is released by `free` in the same CRT. Freeing a
  block of another CRT, or a `FILE` with `free`, is not a promised operation
  (D107, D115), and no test treats it as one.

## Emission pattern

- **Functions.** A `#[unsafe(no_mangle)] pub extern "C"` (or `"system"`) item in the
  msvcrt sources, listed by name in `exports.def`. `guest_build::configure` builds
  the import libraries from the `exports.def` files, and `check-guest-binaries`
  compares the built exports with them.
- **Data.** A `#[unsafe(no_mangle)] pub static` of an atomic type of the same size
  as the C object (`AtomicU64` for pointers, `AtomicI32` for `int`), as
  `__initenv` and `_commode` already are, declared `NAME DATA` in `exports.def`.
  `_iob` and `_timezone` follow the same form when Tasks 08 and 18 add them.
- **Forwarders and aliases.** msvcrt has none. The `.drectve` path in
  `guest_build` (D12) exists and is unused here.
- **Variadic functions.** The variadic exports in the subset are `fprintf`,
  `sprintf` and `sscanf`. Each gets a `global_asm!` thunk in msvcrt's pointer
  module that spills RCX, RDX, R8 and R9 to the home area and passes the address
  of the first variadic slot (D103). Functions that take a `va_list`
  (`vfprintf`, `_vsnprintf`, `_vscprintf`) and `_open` are ordinary functions.
  Task 08 writes the thunks.
- **Build helper.** No change is needed. msvcrt builds at `0x3FF8_0500_0000`,
  importing ntdll and kernelbase only, as `guest-dlls/msvcrt/build.rs` declares.

## Test matrix

Each case is named here and owned by the task that adds its behaviour. Goldens
come from `oracle`; a behaviour that differs from Wine and is Windows-only is a
D49 case.

| Case | Covers | Owner | Oracle |
|---|---|---|---|
| `msvcrt_state` | startup arguments and environment, `__set_app_type`, `_commode`, lock range, `__dllonexit` refusals, `_amsg_exit`; and the rest of Task 07: allocation, zero-size requests, `realloc` failure, errno isolation between threads and between CRTs, exit-table order, data-export identity; the stateless strings and memory (D121) | Task 07 | `oracle` |
| `msvcrt_selfcheck` | `__dllonexit` registration into a process-heap table, which Wine refuses; `realloc`'s failure setting `ENOMEM`, which Wine does not; `tmpfile` in the root directory of the current drive (D121), where Wine uses the temporary directory | Task 07, Task 08 | `oracle = no` |
| `msvcrt_threads` | a thread the CRT did not create gets its per-thread block, and the block is freed when the thread exits; `exit` runs the exit functions last in, first out | Task 07 | `oracle` (the pinned Wine agrees) |
| `msvcrt_stdio` | `_iob` identity and `__iob_func`, the 48-byte stride, `fopen` and `fclose`, `fread` and `fwrite`, `fgets`, `fseek` and `ftell`, `feof` and `ferror`, `getc` through the direct fields, text and binary mode, `setvbuf`, flush at exit | Task 08 | `oracle` |
| `msvcrt_varargs` | `fprintf`, `sprintf` and `sscanf` through the thunks: mixed integer and floating arguments, more arguments than register slots, and `_vsnprintf` through a `va_list` | Task 08 | `oracle` |
| `msvcrt_flush_detach` | the process detach writing a stream's buffered bytes after `ExitProcess` (D121) | Task 08 | `oracle` |
| `msvcrt_noflush_exit`, `msvcrt_noflush_amsg` | `_exit` and `_amsg_exit` flushing nothing, also not at detach (D121), where Wine's detach flushes | Task 08 | `oracle = no` |
| `msvcrt_legacy_float` | the legacy `printf` float options and rounding, through `crates/crt` | Task 08 | `oracle`, with a D49 case where Wine and Windows differ |

Task 18 checkpoint (D177, 2026-11-05): `setlocale`, `localeconv`,
`___lc_codepage_func`, `___mb_cur_max_func` and `_time64` are owned by
msvcrt and reuse only pure logic/adapters with UCRT. Windows 7+ public
lconv includes the wide tail: 152 bytes, offsets in docs/abi.md.
`msvcrt_locale_time` checks both DLLs' state/object independence, accepted
names, C/US convention values, unsigned-char initialization, live UTC and
actual ANSI/UTF8 filenames. It is a subset self-check; no native legacy
UTF8 support is claimed. `_timezone`, `_tzset`, calendar/local-time/DST
and `clock` are still missing; reached requirements are reported for
Task 19, with no new export or successful stub for them.

Task 19 checkpoint (D178, 2026-11-05): the frozen names lua54, lz4 and zstd
reached are built: `_setjmp`, `longjmp` and `__C_specific_handler` forward
to ntdll; the stateless strings, `strerror`/`perror`, the eleven `is*`
classes and `tolower`/`toupper` (ASCII; partial), `rand`/`srand` (per
thread, in the per-thread block), `qsort`/`bsearch`, `clock`, `signal`,
`abort`, `_assert`, `_beginthreadex`, `_gmtime64`, `_localtime64`,
`_mktime64`, `strftime`, `_tzset` and `_timezone`. The per-thread block
gains the `rand` state and the shared `tm`. Cases: `msvcrt_corpus19`
(oracle) and `msvcrt_corpus19_windows` (D49). `isprint` gets a `ref` rule
(D120): busybox imports it and mingw's import library omits it.
