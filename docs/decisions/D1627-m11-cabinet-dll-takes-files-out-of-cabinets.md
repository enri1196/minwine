# D1627. cabinet.dll takes files out of cabinets, over crates/cab (amends D682)

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** minwine has its own `cabinet.dll` with the File Decompression
Interface: `FDICreate`, `FDICopy`, `FDIIsCabinet` and `FDIDestroy`, at Windows'
ordinals 20 to 23. The cabinet reader that `crates/redist` had is now
`crates/cab`, used by `redist`, `cabinet.dll` and `setupapi.dll` (D1629). It reads
stored, MSZIP and LZX data.

- A cabinet is read whole, and a folder is decompressed whole when its first file
  is wanted. The caller's allocator holds the `HFDI` alone.
- **Global allocators (D682 item 3).** zune-inflate and `crates/cab` use `alloc`
  without naming an allocator, so `cabinet.dll` and `setupapi.dll` each have a
  `#[global_allocator]` over the process heap, as oleaut32 has for its decoder
  (D1490). `cargo xtask check-lints` names both files. Large blocks are taken with
  `try_reserve` and fail with an error.

**When the caller's `ERF` is written.** `FDICreate` clears it. After that only an
error writes it: a success does not, and neither does `FDIIsCabinet` for a file
that is no cabinet. InstallShield's setups give `FDICreate` an `ERF` on a stack
frame that is gone by the next call, and ask `FDIIsCabinet` about their `.msi`.
With a write there, AMD's setup lost its saved frame pointer and crashed.
**Inferred from that setup, not observed on Windows:** that Windows leaves the `ERF`
alone in those two cases. For `FDIIsCabinet` it goes against the letter of Learn,
which says that "extended error information is provided in the ERF structure", and
`fdi.h` has `FDIERROR_NOT_A_CABINET`. A native run can settle it.

**Not here** (`docs/status.md`): a cabinet that is part of a set (`cabinet-sets` in
the log), Quantum data, the FCI functions that write cabinets, and the Compression
API of Windows 8. The decryption function is not called; Learn says it is not used.
