# Native run A11 of the typing work

Run 52175076106 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 6418b85ef of `typed/a-nt`. The files are as the run made them, `SHA256SUMS` included.

`m11_advapi32_races` with 12 new checks: handles that another object has while the call runs, and texts that
fault after others were copied (D1421). Windows passes all but these:

- `hash.value-replaced`, in the 64-bit process: `CryptSetHashParam` sets 20 bytes of the 32-byte hash that has the
  handle by then. The 32-bit process passes.
- `lsa.delete-replaced`: `LsaDelete` leaves the other account's handle unusable (0xC0030004) in the 64-bit process.
  The 32-bit process ends with an access violation in RPCRT4.dll.

Both are checks of the argument `own` since then: minwine passes them, Windows does not.
