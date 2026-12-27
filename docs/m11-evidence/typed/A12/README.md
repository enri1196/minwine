# Native run A12 of the typing work

Run 52177719874 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit d33db6b2c of `typed/a-nt`. The files are as the run made them, `SHA256SUMS` included.

`m11_bcrypt_races` (D1424): what Windows' bcrypt.dll does when another object has the handle while a call runs.
The two widths answer the same, but that a freed key pair's handle was not given again in the 64-bit
`keypair.export-replaced`. Windows passes 11 checks of 20. In the other nine it goes on with the later object:

- `key.export-of-longer`: `BCryptExportKey` writes the later key's 2048-byte secret into a buffer of 28 bytes.
- `hash.data-other-kind`: `BCryptHashData` ends with an access violation in bcryptprimitives.dll.
- `hash.data-replaced`, `hash.finish-replaced`: the later hash gets a part of the data, or is finished.
- `hash.data-gone`: data for a destroyed hash, whose buffer holds something else, is a success.
- `key.chain-replaced`, `key.mode-replaced`: the later key's IV is changed, or its bytes are used in the first
  key's mode.
- `keypair.finalize-changed`: a key pair whose length is set while it is made has both lengths.
- `secret.spent-meanwhile`: a key is derived from the secret that another call used up.

These nine are the checks of the argument `own`: minwine passes them, Windows does not.
