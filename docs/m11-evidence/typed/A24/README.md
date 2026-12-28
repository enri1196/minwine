# Native run A24 of the typing work

Run 52270390640 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

`m11_bcrypt_races` and `m11_wow64_bcrypt_races` (D1434), after what Windows fails went to `own` (run A23), pass every
check in both widths. `given.kdf-key` and `given.pbkdf2` say nothing there: these calls need no memory of the process
heap. In 64 bits the heap did not give a closed handle's memory again for `keypair.verify-replaced`, in 32 for
`keypair.export-replaced`.
