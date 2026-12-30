# Native run E2 of the typing work

Run 52806587964 of `m11-three-games-windows.yml`, 2026-12-30, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/guest-dlls` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1436: `m11_ntdll_crt_probe` again, each part and each 500 random calls in a process of their own, 6,420 lines in each
width. What it answers:

- **`_s` copies** read the source once: what came before a source that faults is in the buffer. `strncat_s` and
  `wcsncat_s` with a NULL source, and `_strnset_s` with a NULL text, answer 0 for a count of 0 where nothing is asked for.
- **`_strset_s`, `_strnset_s`** and the wide ones write as they look for the end, and empty the text when there is none.
- **NULL:** `atoi`, `_wtoi`, `_atoi64` and `_wtoi64` answer 0; `mbstowcs`, `wcstombs`, `sscanf_s` and `swscanf_s` raise.
- **Paths:** `_splitpath`, `_splitpath_s` and `_wsplitpath_s` empty every place they were given when they fail;
  `_makepath_s` leaves what fitted behind the emptied first unit.
- **Printing:** `_snprintf` with a buffer and the count 0 answers -1; `_snprintf_s` writes a NUL at the count too.
- **Searching:** `bsearch` calls the comparison with a NULL key.
- **6,000 random calls:** 300 of ours had another answer in each width, each of them in what a failed `_s` function leaves
  behind. Every comparison, search, copy, change of case and conversion of a number agreed.
