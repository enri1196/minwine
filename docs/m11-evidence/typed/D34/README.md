# Native run D34 of the typing work

Run 52336589469 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit e2fe257c4 of `typed/d-com-gui`, `seconds=450`. The files are as the run made them, `SHA256SUMS`
included.

The self-checking tests of what runs D30 to D33 changed (D1497).

- `m11_typed_typelib` ends with 0 in both widths, the new parts `which-references`, `values-for-pointers`,
  `arguments-nowhere`, `a-cy` and `stands-for` included. (Windows loses something when an argument is not there; that part
  only observes it.)
- `com_propvariant` prints the golden of its conformance case, which `xtask oracle` recorded anew for this commit.
- `m11_b_p15_invoke` ends with 0. No check of `m11_b_p15_invoke_own` fails in either width; it ends where Windows reads the
  NULL parameters that Learn does not allow, as before.
