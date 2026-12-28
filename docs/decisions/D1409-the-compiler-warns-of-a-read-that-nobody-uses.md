# D1409. The compiler warns of a read that nobody uses

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `GuestPtr::read` and `GuestSlice::get` of guest-common are `#[must_use]`. A
call whose value is dropped is a warning, and an error in `cargo xtask guest-clippy` and
so in `cargo xtask ci`. The user approved it on 2026-12-28.

It holds D1408's rule in code: a release build drops such a read, so it neither faults
at a bad place nor does anything else. The message names what to write instead,
`read_once`, or `probe_write` for a place that the call will write to. Nothing changes
at runtime.

What it does not find is `let _ = place.read()`, which says that the value is not
wanted. That stays wrong by D1408, and a reviewer has to see it.
