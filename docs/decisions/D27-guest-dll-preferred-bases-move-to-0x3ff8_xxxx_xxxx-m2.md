# D27. Guest DLL preferred bases move to `0x3FF8_xxxx_xxxx` (M2)

- **Status:** active
- **Recorded:** —
- **Milestone:** M2
- **Amended by:** —
- **Superseded by:** —

The bases were `0x7FF8_xxxx_xxxx`, as on Windows. On Linux that is where host mappings live, outside the guest range (D26), so every guest DLL would have been relocated. They move to `0x3FF8_0000_0000` (ntdll), `0x3FF8_0100_0000` (kernelbase), `0x3FF8_0200_0000` (kernel32), `0x3FF8_0300_0000` (ucrtbase, M8) and `0x3FF8_0400_0000` (vcruntime140, M8), just below the end of the range.

This is an ABI change. `docs/abi.md` and each DLL's `build.rs` are updated, and the DLLs were rebuilt and passed `cargo xtask check-guest-binaries`. The loader tests' mock bases follow the new values.
