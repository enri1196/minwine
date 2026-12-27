# Native run D3 of the typing work

Run 52155311013 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 0f9f8e91d of `typed/d-com-gui`. The files are as the run made them, `SHA256SUMS` included.

It runs `m11_typed_combase` as D2 corrected it, `m11_typed_com` as D1 did, and the marshal probe with new questions.

- `m11_typed_com`: `failures: 0` in both widths. The three crashes are the program's bad buffers, which it catches.
- `m11_typed_combase`: `failures: 0` in 32 bits, 1 in 64: `one-host` asked `CoDecodeProxy` for the object's
  thread, which answers `E_ACCESSDENIED`. The part now asks the server which thread calls its objects.
- A class object that another apartment revokes: `S_OK`, and nothing is released, at once or when its own
  apartment serves; it goes with the apartment, on its thread (`revoke-sta`, `revoke-mta`).
- The thread's error object is released by `CoUninitialize` (`error-ends`).
- The free-threaded marshaler asked itself reads the 28 bytes that it wrote, no more, and gives back one reference
  for them (`free-direct`).

minwine did the second and third of these otherwise, and was changed.
