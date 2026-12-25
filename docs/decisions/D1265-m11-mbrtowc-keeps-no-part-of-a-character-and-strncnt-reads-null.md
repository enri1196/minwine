# D1265. M11: _Mbrtowc keeps no part of a character and __strncnt reads through NULL

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Two functions of the C++ runtime follow native run 51756426351 (Windows Server
2025, `docs/m11-evidence/wow64-games/run-51756426351/`), in both widths. This
amends D796, D1177 and D1178.

- **`msvcp140!_Mbrtowc`** answers -2 to the first bytes of a UTF-8 character and
  keeps nothing of them: the state stays clear, and the call with the rest of the
  character is -1 and does not write the character. D796 kept the bytes in the
  `mbstate_t` and completed the character, as C's `mbrtowc` does. The state is now
  neither read nor written.
- **`ucrtbase!__strncnt(NULL, 0)`** is an access violation. D1178 answered 0, and
  `EINVAL` for a larger count, after `_mbsnbcnt`. The first byte is now read
  whatever the count is.

## Observed

- `mbr.two-bytes -2 state clear then -1 char 55` and the same for
  `mbr.three-bytes` (two bytes, then the third), `mbr.whole 2 char e9`, from
  `m11_msvcp_observe` and `m11_wow64_msvcp_observe`. Microsoft's DLL answered the
  same over minwine's `kernel32` (D1177), which waited for this run.
- `m11_msvcp_imports` and its twin ended with 0xC0000005 after their 22nd line,
  at the next call, `__strncnt(NULL, 0)`.
- `m11_msvcp_observe`'s other lines are those Microsoft's DLL gave under minwine
  (D1177). So the classic locale holds no facet until one is asked for on Windows
  too. minwine's holds three from the start; that difference stays, for D1177's
  reason.

## Inferred

- `__strncnt(NULL, n)` with another count faults too. The old answer rested on the
  same comparison with `_mbsnbcnt` that the run refutes for 0.
- `codecvt<wchar_t, char>::do_in` still counts an incomplete tail as consumed, and
  since nothing keeps it now, that character is lost. No run has shown `do_in` on
  a split character.
- What `_Mbrtowc` does with a state that is not clear.

## Consequences

`m11_msvcp_gaps` expects -2, then -1. `m11_msvcp_imports` makes each call with
NULL in a thread that the access violation ends, so a run reaches its last line,
and it prints what a count of 1 does (`strncnt-null-1`) for the next native run.
