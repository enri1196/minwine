# Native run B37 of the typing work

Run 52375552443 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025). `source-revision.txt` names the commit of `typed/b-kernel` (08993e5ba). The files are as the run made them,
`SHA256SUMS` included. Two runs before it did not compile their probes: 52373791377 (2e75029be) and 52374092770
(14e48a1de).

Asked with `m11_kernelbase_text`, in both widths but for `T-weights`, which ran in the 64-bit program only:

- `T-flags` passes: the order of 23 pairs of texts under each of 11 flags or sets of flags of `CompareStringW`,
  and `lstrcmpiW`.
- `T-answers` passes but for one line, `GetCPInfoExA(437)`: the last error after success was 0 and not as before. The
  test looks only at the result since.
- `T-words`: the sort keys of 130 words under 12 sets of flags, and the order of each two of them. The words have other
  scripts, digits in names, control characters, the dotted and the dotless "i", several hyphens and apostrophes, and
  long equal texts.
- `T-weights`: a sum of the sort keys of every 16 units from U+0000 to U+FFFF under 11 sets of flags.

`m11_kernelbase_text_random`, in both widths: 7,500 random calls of the functions for locales, texts and code pages,
one line for each. The same calls ran on kernelbase before D1448 and on the new one.

`m11_kernelbase_shell`, in both widths, for D1450: what `PathMatchSpecExW` and `PathMatchSpecExA` say of 16 names for
every pattern of up to four of a few signs, under 4 sets of flags.

`m11_kernelbase_files`, in both widths: its parts that are asked of Windows pass. The lines with `FAIL` are of parts
that are minwine's own, in which Windows faults or destroys its heap.

Three older tests ran too. `k32_collation_windows` and `k32_collation21_windows` pass as they are now corrected.
`k32_nls_basics21_windows` fails 5 lines that begin with "subset", and `m11_nls` fails 6 lines of the enumerations: each
expects minwine's two locales (D107).
