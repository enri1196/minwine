# Native run C20 of the typing work

Run 52256522220 of `m11-three-games-windows.yml`, 2026-12-28 (UTC), on GitHub's windows-2025 runner (Windows Server
2025), from commit 5d0a0ab33 of `typed/c-crt`. The files are as the run made them, `SHA256SUMS` included.

- `m11_crt_repairs` and `m11_wow64_crt_repairs`: every line holds, those for C19's answers included.
- `m11_crt_state_probe9` and `m11_wow64_crt_state_probe9`: `mbstowcs_s`, `mbsrtowcs_s` and `wcsrtombs_s` for each size
  and count, the ends of msvcrt's buffers, sizes in a wide scan. Every part ended with 0.
- Self-checking programs of the C runtimes that no native run had seen. All lines hold in `crt_string_page_edges`,
  `m11_crt_slice3a`, `m11_wow64_crt_selfcheck`, `m11_wow64_crtshell`, `m11_wow64_crt_task21`, `m11_wow64_msvcrt_cxxeh`,
  `m9_crtproc`, `m9_crtshell` and `vcruntime140_mem`. Lines fail in:
  - `m11_crt_slice3b`: `_searchenv_s` into 4 bytes is not ERANGE;
  - `m11_crt_slice3e`: `_getmbcp` after `_setmbcp(_MB_CP_ANSI)` is not the ANSI code page;
  - `m11_b_p16_native`: `iswprint(0xa0)` is 0 in ucrtbase;
  - `m11_ucrt_cxx_gaps`: `__unDName` gives a text for `?junk` and for the flag 0x4000;
  - `m11_wow64_crt_args`: ends with an access violation in `_spawnlpe`;
  - `m11_wow64_msvcrt_selfcheck` (`_initterm` with its end before its begin), `m11_wow64_msvcrt_xaudio` (the float
    forms);
  - `vcrt_search`: it could not copy its helper DLL, which was not sent along, so it says nothing of the search;
  - the `math_*` programs, whose expected values come from another reference.

What follows from it is in the decisions that name this run.
