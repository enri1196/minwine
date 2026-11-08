# D50. The `minwine run` work directory (M3)

- **Status:** active
- **Recorded:** —
- **Milestone:** M3
- **Amended by:** D76
- **Superseded by:** —

`C:\work` is a fresh directory under the host's temp dir, removed when `run` returns. `--keep` keeps it and prints its path. `--work-dir DIR` uses an existing directory and never removes it; `cargo xtask conformance` passes the directory it compares with the goldens. Until M7 replaces the fault stopgap (D38), a guest that faults exits from the signal handler, which leaves the temporary directory behind.
