# D239. Remove the `/dev/ntsync` device; the sync engine keeps ntsync's interface (M9)

- **Status:** active
- **Recorded:** 2026-11-08
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

The user decided on 2026-11-08 that minwine no longer uses the `/dev/ntsync` device in any form: not in the runtime, not in the tests, and not in the host capability report. The sync engine in `crates/nt-layer/src/sync.rs` stays. Its object model, operations and error values follow ntsync's interface (`<linux/ntsync.h>`), and its docs say so. It is not checked against the kernel driver any more.

**Context.** D69 chose the userspace engine and kept `/dev/ntsync` as a differential oracle. D219 kept the device as an optional differential-test reference. Neither is needed once the engine's tests and the Windows conformance cases carry the evidence, so the device is removed.

**Consequences.**
- Removed: `crates/sys/src/ntsync.rs` (the device wrapper) and its `pub mod` line; `sys::kernel::ntsync_device`; the `ntsync.device` check and the `ntsync_device` field of the host facts and the doctor report (`minwine-doctor/1` consumers that read that field must stop reading it); the `ntsync-device` line of the benchmark host-conditions record; and the differential tests in `crates/nt-layer/src/sync/tests.rs` that drove the kernel device with the engine's random operations.
- Kept: the engine's own unit tests, the `SyncBackend` trait with the engine as its one implementation, and the probes for `futex_waitv` (D62 and D69 still reject it for waits).
- Consequence for evidence: the kernel no longer provides an independent check of wait-any, wait-all, mutex abandonment and event pulses. These now rest on the engine's tests and on conformance cases against Windows.

**Rules out.** An optional runtime ntsync backend, and any test that opens `/dev/ntsync`. A runtime ntsync backend would need its own decision before it is written.

**Amends.** D69 (the differential-oracle clause) and D219 (the reference-only clause). Both stay active; their bodies are unchanged.
