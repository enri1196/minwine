# D23. Fuzzing in a separate workspace on a pinned nightly (M1)

- **Status:** active
- **Recorded:** —
- **Milestone:** M1
- **Amended by:** D622
- **Superseded by:** —

`cargo-fuzz` needs nightly (`-Zsanitizer=address`), while the host workspace stays on stable 1.97.0 (D15). So `fuzz/` is its own cargo workspace, outside the host's `members`, with its own `rust-toolchain.toml`:

- toolchain `nightly-2026-10-12` (rustc 1.101.0-nightly 080cc2714, 2026-10-11);
- `cargo-fuzz` 0.13.2, installed with `--locked`;
- one target, `pe_parse`: `parse`, `describe`, `map`, the export, import and TLS directories, and `relocate` to an input-derived base. It runs with `--debug-assertions`, so arithmetic overflow panics.

The CI job `fuzz` runs it for 10 minutes, seeded with the committed fixtures, and uploads any crashing input. The longer nightly run from plan §5 M1 is not set up yet.

`fuzz/` is tooling, not a host crate: `check-lints` doesn't cover it, and it doesn't use the workspace lint table. Changing the pin means updating `fuzz/rust-toolchain.toml` and this entry.
