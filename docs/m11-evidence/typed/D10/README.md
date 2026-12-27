# Native run D10 of the typing work

Run 52178669410 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 95f25b150 of `typed/d-com-gui`. The files are as the run made them, `SHA256SUMS` included.

Asked: do the checks of D1487 hold on Windows?

- `variant-texts` and `variant-types` of `m11_typed_combase` hold in both widths, and so do the `pv-` checks of
  `m11_clair_gaps`.
- `m11_typed_combase` in 64 bits has three other failures. `one-host` and `unload` had no server: `m9_com_server` was
  not among the programs of this run (0x8007007E). They passed in runs D4 and D5. `disconnect-meanwhile` crashed in
  Windows' combase, where it had passed in each run before, in both widths: Windows does not always survive an object
  that is disconnected while its data is unmarshalled. That part is asked of minwine alone from now on.
- `m11_clair_gaps` has two failures that are not COM's, `wer-17th` (run B18 has it too) and `ntop-short`.
