# D5. Gate ABI (rev. 2)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** —

The gate entry is `extern "win64"` and switches to a per-thread host stack (256 KiB). Host Rust code never runs on the guest stack. Panics are caught at the gate and terminate the guest with `STATUS_INTERNAL_ERROR`.
