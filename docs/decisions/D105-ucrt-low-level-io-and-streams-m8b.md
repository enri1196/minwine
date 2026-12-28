# D105. UCRT low-level I/O and streams (M8b)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** D1463
- **Superseded by:** —

- **Descriptors.** A table of descriptors over HANDLEs, with flags for
  open, text mode, append, device, pipe and end of file, and the text
  encoding (ANSI, UTF-8, UTF-16LE). It grows on demand to 8,192 entries.
  `_open`, `_read`, `_write`, `_lseeki64`, `_close`, `_commit`, `_setmode`,
  `_get_osfhandle`, `_open_osfhandle` and `_isatty` (`GetFileType` is
  `FILE_TYPE_CHAR`) work on it.
- **Text mode** (the default, `_fmode`): writes turn LF into CR LF, and reads
  turn CR LF into LF and treat Ctrl+Z as end of file, as documented.
  `_O_U8TEXT`, `_O_U16TEXT` and `_O_WTEXT` are added when a program needs
  them. How narrow text reaches a console handle is settled with a guest
  program when the first program depends on it.
- **Streams.** UCRT's `FILE` is opaque (`_Placeholder`). Programs reach the
  standard streams only through `__acrt_iob_func(0..2)`, so the layout is
  ours. The stream table has 512 entries by default (`_getmaxstdio`) and
  grows up to `_setmaxstdio`'s limit. Each stream has a critical section
  (`_lock_file`).
- **Buffering.** A stream gets a 4,096-byte buffer on first use. `setvbuf`
  changes mode and buffer. Per Microsoft's documentation, stdout and stderr
  are flushed when full, and after each library call when they write to a
  character device. Everything is flushed at `exit` and at ucrtbase's
  `DLL_PROCESS_DETACH`, never at `_exit`.
- **File names.** Narrow names are converted with the ANSI code page, or
  with UTF-8 when the current locale's code page is UTF-8, as UCRT does
  (D107).
