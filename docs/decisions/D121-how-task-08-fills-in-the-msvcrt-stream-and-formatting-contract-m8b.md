# D121. How Task 08 fills in the msvcrt stream and formatting contract (M8b)

- **Status:** active
- **Recorded:** 2026-10-28
- **Milestone:** M8b
- **Amended by:** D1328, D1464
- **Superseded by:** —

Recorded by the Task 08 session on 2026-10-28, within D119. Each point is
either Microsoft's documented behaviour or what the pinned oracle shows where
Microsoft is silent. Three points were decided by the user on 2026-10-28 and
are marked so: the stateless string exports, `tmpfile`'s directory and the
flushing of the exit paths. The last point lists what Windows was not
observed for.

- **Buffer state in the public fields.** Reading: `_ptr` is the next byte and
  `_cnt` what is left; writing: `_ptr` is where the next byte goes and `_cnt`
  the room left (0 after a flush). An unbuffered stream reads into `_charbuf`
  with `_bufsiz` 2. `ungetc` puts the byte back into the buffer, so the
  legacy `getc` macro and `_filbuf` see it. `feof`/`ferror` return the
  `_flag` bits (16, 32), as the macros do. `setvbuf` with a buffer sets
  `_IOSETVBUF` (see the last point).
- **`_fmode` is `_O_TEXT` (0x4000)** at start ("The default setting of
  `_fmode` is `_O_TEXT`", Microsoft Learn; the oracle prints 16384). The
  subset doc's "0" is corrected.
- **Flushing (decided by the user on 2026-10-28).** Basis: Microsoft Learn,
  "exit, _Exit, _exit, quick_exit"
  (https://learn.microsoft.com/uk-ua/cpp/c-runtime-library/reference/exit-exit-exit?view=msvc-160):
  `exit` flushes all open streams before it terminates, and `_exit`
  terminates without flushing stream buffers. So `exit` and `_cexit` flush
  every stream after the exit functions, before they end the process or
  return. `_exit` and `_amsg_exit` flush nothing, and the process detach after
  them does not either. Otherwise the detach is a fallback for a process that
  ended another way (`ExitProcess`, say): it writes only what a stream still
  holds, so after `exit` or `_cexit` it writes nothing (a second flush does
  nothing). At detach a stream whose lock is held is skipped (its owner
  thread was ended), instead of waiting forever. stdout and stderr on a
  character device are unbuffered unless the program sets a buffer. The
  pinned Wine agrees on the fallback (`msvcrt_flush_detach`, oracle) but
  flushes at detach after `_exit` and `_amsg_exit` too, so those two are
  self-checks (D49): `msvcrt_noflush_exit` and `msvcrt_noflush_amsg`, where
  a test DLL detached after msvcrt checks the file and sets the exit code.
- **`tmpfile` (decided by the user on 2026-10-28).** Basis: Microsoft Learn,
  "tmpfile"
  (https://learn.microsoft.com/sr-cyrl-rs/cpp/c-runtime-library/reference/tmpfile?view=msvc-160):
  the file is created in the root directory of the current drive. Our
  `tmpfile` makes a file with a unique name (`GetTempFileNameW`) in the root
  of the current directory's drive (`X:\`, or `\\server\share\` for a UNC
  current directory), opens it `w+b` with delete-on-close, so it disappears
  when the stream is closed or the process ends, and returns NULL with errno
  set when the file cannot be made there (a user who may not write the root,
  say). This replaces the Task 08 session's temporary-directory choice. No
  golden shows the path; `msvcrt_selfcheck` checks the place (D49: the pinned
  Wine uses the temporary directory).
- **Stateless strings and memory (decided by the user on 2026-10-28).** They
  are Task 07's "stateless strings/memory". msvcrt exports `strlen`, `strcmp`
  and `memset`, and the ones the corpus then reached as first blockers:
  `strncmp`, `memcpy`, `strchr`, `strrchr`, `memmove`. The mem functions and
  `strlen` are guest-common's assembly, exported by `exports.def` aliases as in
  ucrtbase (D103); the others are thin wrappers that compare bytes as
  `unsigned char`. `msvcrt_state` covers them (oracle).
- **Legacy printf** is `crt::printf` with `LEGACY_MSVCRT_COMPATIBILITY`,
  `LEGACY_THREE_DIGIT_EXPONENTS`, ties away from zero, `%n` allowed, and
  `hh` read as `h` (`Config::msvcrt_sizes`; the oracle prints `%hhx` of
  0x1ff as `1ff`). `LEGACY_MSVCRT_COMPATIBILITY` now spells infinities and
  NaNs `1.#INF`, `1.#QNAN`, `1.#IND`, `1.#SNAN`, cut at the precision as if
  they were digits (`%.2f` is `1.#J`), as D106 describes.
- **`sscanf`** is a new stateless engine, `crt::scanf`, over `crt::strto`.
- **Read-only files at creation.** `NtCreateFile` now applies
  `FILE_ATTRIBUTE_READONLY` to a file the call creates or overwrites (the
  handle keeps its access, as on Windows). `_open`/`_creat` without
  `_S_IWRITE` depend on it.
- **Windows unobserved.** None of these claims Windows parity; none is
  compared in a golden. Checked against the pinned Wine on 2026-10-28:
  - digits past the 17th significant one are exact (older Microsoft CRTs are
    said to print zeros): **Wine-matched, Windows unobserved**;
  - `_fstat64`'s `st_dev` (and `st_rdev`) is 0 for a file and the descriptor
    for a device or pipe: **Wine-matched, Windows unobserved**; the golden
    does not print it;
  - `%-12f` of an infinity keeps its zeros (`1.#INF00`, and `1.#INF00e+000`
    for `%-12e`): **Windows unobserved, and not Wine-matched**: the pinned
    Wine drops them when it left-justifies (`1.#INF`), so the case leaves
    `%-12f` out;
  - `setvbuf` with a buffer sets `_IOSETVBUF` (0x400), as Microsoft's CRT
    sources are said to: **Windows unobserved, and not Wine-matched**: the
    pinned Wine leaves it clear, so the golden masks the bit.
