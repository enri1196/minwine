# Native run A21 of the typing work

Run 52262406502 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit 075e5619d of `typed/a-nt`. The files are as the run made them, `SHA256SUMS` included.

`m11_bcrypt_races` and `m11_wow64_bcrypt_races` (D1433) pass every check, 15 in 64 bits and 14 in 32. In 32 bits
the heap did not give a closed handle's memory again for `keypair.verify-replaced` and `keypair.export-replaced`, so
those two say nothing there.
