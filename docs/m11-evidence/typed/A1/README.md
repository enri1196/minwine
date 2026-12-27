# Native run A1 of the typing work

Run 52144912557 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit bb9e1ec5c of `typed/a-nt`. The files are as the run made them, `SHA256SUMS` included.

It asks two things.

- Are the tests of D1422 (`BCryptGenRandom` with memory that cannot be written) and D1423 (`DsGetSpn` when a name
  changes) right? `m11_first_dlls` says yes to every check in both widths.
- What does advapi32 do where our sources say "inferred" (D1421)? `m11_advapi32_probe` only observes. It ended early
  in both widths (exit code 0xC0000374, a damaged heap): it closed an LSA handle once more after `LsaDelete`, which
  frees it. Everything after `lsa.delete` was not asked; run A2 asks it.

`m11_advapi32_races` is the self-checking test of advapi32's repairs. Here it said `no` eight times and ended by an
access violation after `acl.explicit-entries`, in both widths. Those checks expected something that Windows does not
do, or knew only minwine's place for key containers. They were corrected before run A2.
