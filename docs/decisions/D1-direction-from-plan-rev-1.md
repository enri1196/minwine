# D1. Direction (from plan rev. 1)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** D89, D1620
- **Superseded by:** —

- An in-process gateway behind a trait comes first; the split into a separate process comes later.
- NT is the boundary: guest DLLs talk to the broker only through NT calls.
- Our own PE DLLs, built from Rust and loaded by our loader.
- No Wine compatibility and no Wine code or DLLs. Wine is a test oracle only.
- W^X: no mapping is writable and executable at once.
