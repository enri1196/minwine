# D119. The msvcrt state, FILE, export and emission contract (M8b)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** D738, D1230, D1329
- **Superseded by:** —

Closed with Task 06 on 2026-10-28, at the user's request. The full contract is
`docs/m8b-msvcrt-subset.md`; this entry records the choices in it that were
not already decided.

- **Exports and data.** The 192 corpus-imported names are the export subset
  (no other msvcrt function is in M8b). Nine are data, read from Wine's
  `msvcrt.dll` export table (an RVA in `.data`): `__argv`, `__initenv`,
  `__mb_cur_max`, `_acmdln`, `_commode`, `_environ`, `_fmode`, `_iob`,
  `_timezone`. Each has an owner task in the doc.
- **Per-thread state.** `errno`, `doserrno`, and the `strtok` and `wcstok`
  positions are in one heap block per thread, found through an FLS slot whose
  callback frees it, as ucrtbase does (D104). msvcrt has its own slot, so its
  `errno` never aliases ucrtbase's.
- **Standard streams.** `_iob` is `FILE[3]` at stable storage; `__iob_func`
  returns its address. The three standard streams keep their state in a
  static array, and `fopen`/`tmpfile` streams keep it in a heap block in
  front of their `FILE`. The public `FILE` stays 48 bytes.
- **Stream locks.** A stream's lock is in its state, not in the 48-entry
  `_lock` table, so the table does not bound the open streams.
- **Descriptors.** A heap array grown on demand, with no fixed limit. The fds
  0 to 2 come from `GetStdHandle` at attach.
- **Variadic exports.** `fprintf`, `sprintf` and `sscanf` get `global_asm!`
  thunks (D103); the `va_list` functions are ordinary.
- **Tests.** The matrix names `msvcrt_state` and `msvcrt_selfcheck` (Task 07),
  `msvcrt_threads` (Task 07), and `msvcrt_stdio`, `msvcrt_varargs` and
  `msvcrt_legacy_float` (Task 08).
