# D1328. msvcrt's files, formatted text and console share ucrtbase's bodies over its own tables

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1418, D1464
- **Superseded by:** —

msvcrt exports 270 more names in both widths: the printf and scanf families,
the wide, secure and older stream functions, descriptors, searches, file status,
directories, paths, temporary names, the console and pipes to a command. What
decides about text and names is one set of bodies with ucrtbase, in
`guest-dlls/crt-text`, which this extends (D1322). Streams and descriptors stay msvcrt's own, over
its own public tables.

It was decided by the agent building package P19 and is flagged for review in the
pull request. Native run 51923981536 (Windows Server 2025,
[`m11-evidence/base-api-waves/r1`](../m11-evidence/base-api-waves/r1),
`m11_waves_crt_probe` in both widths) then settled much of it. "The run" below is
this one; `m11_b_p19_native` checks its answers for both runtimes.

## Which state is whose

Programs look into msvcrt's tables, and in Windows a program that loads both
runtimes has two sets of them. So ucrtbase's streams and descriptors cannot be
shared: their `FILE` is opaque and their descriptors are other numbers.

| msvcrt's own | shared with the process |
|---|---|
| `_iob` and the `FILE`s of `fopen` (D105) | the current directory and drive |
| `__pioinfo`, `__badioinfo`: the descriptors (D1230) | the environment |
| `_fmode`, `_commode`, the mask of `_umask` | the standard handles |
| the limit of `_setmaxstdio` | the console's input queue and screen |
| `errno`, `_doserrno`, the locale (D119, D1322) | files, and the names in use |
| the console handles of the `_c` functions, their lock, and the characters pushed back, narrow apart from wide | |
| the counters and the buffers of `tmpnam` and `_wtmpnam` | |

- The per-thread block grew by the two `tmpnam` buffers, to 960 bytes on x64 and
  872 on x86, and a heap stream's block by a word for its owner: a `_popen`
  child, or the mark of a `tmpfile`. Both layouts are minwine's own.
- `crt_text::Crt` has a new constant, `LEGACY_NAMES`, for the form of `tmpnam`'s
  names. ucrtbase's bodies moved into the crate; its behaviour is the same.
- `TMP`, `ComSpec` and `_searchenv`'s variable are read from the process
  environment, which `_putenv` keeps in step with msvcrt's table.

## Rules from Microsoft's documentation

- **A bad argument** sets `errno` and calls no handler (D177).
- **`_snprintf`** ends the text only if there is room; the `_s`, `_c` and `_p`
  forms follow their pages. After an `_s` scan's `%c`, `%s` and `%[` comes the
  size; a text that does not fit ends the scan and stores nothing.
- **Wide functions on a stream** move characters of the locale's code page in
  text mode and UTF-16 units in binary mode ("Unicode stream I/O in text and
  binary modes").
- **`fopen_s`** opens files that are not sharable, as `_SH_SECURE`.
- **`_write`** to a descriptor not open for writing is `EBADF`. It was the OS
  error's `EACCES`.
- **`_O_NOINHERIT`** now has its effect.
- **`_locking`** tries ten times, a second apart, then `EDEADLOCK`.
- **`_chsize`** of a read-only descriptor is `EACCES`; **`_getdiskfree`** of a
  drive that is none is `EINVAL`.
- **`_setmaxstdio`** takes 20 to 2,048; 512 is the start.
- **`_tempnam`** fails when `TMP` and `dir` both name directories that are not
  there (as D1272). With only one of them given it goes to the root, `\`.
- **`_searchenv_s`** with an undefined variable returns 0 and leaves the buffer.

## The format language of the C runtimes before Visual Studio 2015

msvcrt.dll is older than the universal C runtime, and it has the older rules
where Learn's "Visual C++ change history 2003 - 2015" names the change
(`crt::printf::Config::msvcrt`; ucrtbase and ntdll keep theirs). The run shows
that msvcrt.dll of today's Windows is such a runtime in each of them.

- **Digits.** At most 17 significant digits, then zeros: `%.0f` of 2 to the 80
  is `1208925819614629200000000`, Learn's example. This amends D121, which
  printed exact digits, as the pinned Wine does.
- **`%a`** has a precision of 6; the pinned Wine's has 13.
- **`%n` is refused**, as in ucrtbase: -1 with `EINVAL`, the text before it
  written and nothing stored (the run).
- **`F` and `N`** are size prefixes without an effect, so `%F` prints nothing.
  Prefixes repeat, and the last one counts (`%hlhlhld` is `%d`).
- **A character that has no meaning as a conversion is copied** ("Format
  specification syntax"). Only the `_s` functions check the format ("printf_s"):
  -1 with `EINVAL`. The `_p` functions check it here too, which is inferred.

The run also shows:

- such a character comes without its flags, width and size, and takes no
  argument; `I`, `z` and `t` are such characters unless an integer conversion
  follows, and `j` is dropped always; a format that ends in a specification ends
  the output; `%hhd` is `%hd`; `%#p` has `0X`;
- `%.0a` cuts the digits, where other precisions round;
- `%ls` with a character the code page lacks is -1 with `EILSEQ`, the text before
  it written; `%lc` with one prints nothing, sets `EILSEQ` and goes on;
- `_swprintf_c` and `_snprintf_c` without room write what fits and then make the
  first unit NUL;
- in `scanf`, `%hhd` stores an `int`, a `%p` field has no `0x`, `%F`, `%a` and `%A`
  convert nothing, and `0x` without a digit is no number.

## Streams and descriptors that outlive their use

- **A closed stream** stays a `FILE` that is not open, and a later `fopen` takes
  it. `fclose` freed it before, and a second `fclose` or an `fputc` waited for
  ever on its lock in a 32-bit program. In both runtimes such calls fail without
  the invalid parameter handler (the run): writing is `EBADF`, `fseek` is `EINVAL`,
  `fclose` and `fgetc` give -1 and `fflush` 0 without an error. `_fileno` is -1 in
  ucrtbase; in msvcrt the old number stays.
- **Short reads.** `fgets` and `fgetws` of 1 give an empty string and read nothing,
  in ucrtbase too; of 0, NULL without an error; of less, `EINVAL`. The run shows 0
  for `fgets`; that `fgetws` does the same is inferred, and replaces what D865 says of it.
- **`fopen`'s handle** is inheritable unless the mode has `N`, in ucrtbase too.
- **The creator's descriptors** in `lpReserved2` are installed at the start, by the
  same rules in both runtimes (D674, as D1329 amends it).
- **`swscanf` of an empty text** is 0, where `sscanf` has `EOF` (the run). That a
  text of spaces and the other wide forms on strings do the same is inferred;
  a wide scan of a stream keeps Learn's `EOF`.
- **`scanf` on a stream or the console** has no limit on a field. Both runtimes
  stopped at 2,048 characters. The `_s` functions read no further than the
  caller's buffer, so what does not fit is left for the next read.

## The old structures

The names without a number, `_stat`, `_stati64`, `_findfirst`, `_findfirsti64`,
`_utime` and their kin, have the structures of the SDK's headers (the pinned
mingw-w64): 64-bit times on x64. On x86 they have 32-bit times, because that is
what these exports meant before Visual C++ 2005 made the plain names inline
functions. That the 32-bit DLL kept this meaning is inferred.

`_vswprintf_l` takes no count, as `vswprintf`, though Learn's page and mingw-w64's
header give it one (the run). Windows' msvcrt.dll has exports that the mingw-w64
list does not. `sprintf_s` is one, and is exported here too, by a `ref` row of
`api/scope.txt` (D120). `_swprintf` and `_vswprintf` are left out: what they do was
not observed.

## Inferred

- A file size that a structure's 32-bit field cannot hold: `EOVERFLOW`, as
  ucrtbase's (D892); a time past 2038: -1. A position that does not fit `long` in
  `_lseek`, `_tell` and `_filelength`: `EINVAL`.
- Bytes that are no character give `EILSEQ`.
- `freopen_s` shares the file as `freopen`; its NULL path is `EBADF` (D204).
- `tmpnam`'s names: `\s`, letters from the process id (after a `t` in the wide
  function), a period, and from the second name on a number to the base 32.
- The numbers in `_tempnam`'s names; `EINVAL` when it fails.
- `_commit` of a descriptor that is only open for reading is `EBADF`.
- The console functions and `_popen` have the rules observed for ucrtbase (D656,
  D658, D660, D675, D679).

## What does not work, and how it fails

- **`_popen` without an interpreter.** minwine ships none (D674), so without a
  program in `ComSpec` or a `cmd.exe` on `PATH`, NULL with `EBADF`. The child
  gets the pipe and the standard handles, not the parent's other descriptors.
- **Unicode text streams.** `ccs=` in a mode, and `_O_U8TEXT`, `_O_U16TEXT` and
  `_O_WTEXT` in a flag, are `EINVAL` (as D105, D183). Windows opens `w,ccs=UTF-8`
  in both runtimes (the run). Opening it here without the conversion would write
  the wrong bytes without a word, so it stays refused.
- **`_beep`** waits without a sound, as ucrtbase's (D656).
- **`_winput_s` and `_woutput_s`** are not exported. No header declares them and
  Learn has no page for them, so there is nothing to build them from.

## A 32-bit program's console records

`ReadConsoleInput` and `PeekConsoleInput` gave a 32-bit program its records and a
count of 0. The WoW64 decoder passed the status block inside
`READ_INPUT`'s request as a 64-bit one. It is now marked as a 32-bit one (D1135),
as the other console requests' are. `_getch` needs it.

## Tests

`m11_b_p19a_printf`, `_scanf`, `_streams`, `_lowio`, `_find`, `_names` and
`_popen` have goldens from the pinned Wine. `_learn`, `_files_learn`,
`_names_learn`, `_console`, `_popen_learn` and `_old` check themselves (D49): they
hold what Wine lacks or does otherwise, and the console, whose input they inject.
All thirteen run in both widths, and one of them calls each of the 274 functions.

## What a native run should settle

The 32-bit structures behind the plain names, `EOVERFLOW`, the form of `tmpnam`'s
and `_tempnam`'s names, the arguments of `_winput_s` and `_woutput_s`, what
`sprintf` leaves after the text when it fails, and whether msvcrt's console
functions and `_popen` do what ucrtbase's do.
