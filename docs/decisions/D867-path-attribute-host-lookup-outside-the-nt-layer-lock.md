# D867. A path attribute query looks up the host without the NT-layer lock

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** D872
- **Superseded by:** —

`NtQueryAttributesFile` and `NtQueryFullAttributesFile` normalize their name under the NT-layer lock, run the host lookup (`Vfs::stat_sparse`) without it, and take the lock again only for the share catalog's delete-pending check (D292, D295) and the reply. The lookup runs in a `Blocking::Stat` op that holds an `Arc<Vfs>`. A name that is missing or refused ends at the lookup and does not take the lock a second time.

**Context.** The gateway's `run` takes the one NT-layer mutex for every decoded request. A broker stat held it for the whole host lookup (`openat`, `statx`, directory reads). Measured with `tests/guest-progs/probe_nt_lock_scaling.c` on this host, the baseline stat costs about 1.6 µs per call at one thread and saturates near 520k calls/s at two threads. A whole-run profile of the baseline probe shows that the rest of the lock-held work is path normalisation (`vfs::component`, `normalize_absolute`, string splitting), at a share comparable to the kernel time of the syscalls. Normalisation stays under the lock in this design. The split is approximate: the profile covers all three probe modes.

**Why the lookup may run unlocked.** The namespace it reads is fixed before any guest thread runs: the root descriptors, the hidden System32 names (D848), and the overlay with its prefix System32 fallback (D859). `hide_system32_files` takes the `Vfs` with `Arc::get_mut` and panics if it is shared, which is safe because its callers are the two set-up paths (`runtime::nt_layer` and `runtime::run_child`), both before any guest thread exists. The name cache has its own mutex, and the lookup opens its own descriptors.

**Measurements** (`docs/perf-evidence/stat-outside-nt-lock-2026-12-13/`, raw output and a readme):

- 20 interleaved rounds, stat throughput, new over base: 0.99 at 1 thread; 2.0, 3.5, 3.0 and 2.8 at 2, 4, 8 and 16 threads.
- The same probe with a case-mismatched name, which exercises the name cache's lock: 0.99 at 1 thread, then 1.9, 3.6, 3.3 and 3.0 at 2 to 16 threads, 0 failures.
- The close path (no host work) is 1 to 4% lower at 1 and 2 threads (0.96 to 0.99 across the two runs, with overlapping ranges). A no-op code change in the same crate moves it by about the same amount (base with a dummy, about −4% at 1 thread; the change with a dummy, about −3%), so the shift is layout, as D324 expects, and not a cost of this change.

**Consequences.**

- A thread whose process starts exiting during the lookup parks (D72) instead of receiving the reply. The gateway already parks a thread that is no longer served after a blocking call; this change adds one more point where that happens, and it affects only exiting processes.
- Anything the lookup reads must be fixed before guest threads start, or be thread-safe on its own. Adding mutable state to `Vfs` that the lookup reads outside the lock needs a new decision.
- A new test, `a_path_query_checks_delete_pending_after_its_host_lookup` (`crates/nt-layer/src/tests/m9_share.rs`), covers the missing-name and delete-pending cases across the lookup.

**Rules out.** Calling `Vfs::hide_system32` after guest threads start, and holding a `Vfs` clone past the set-up that created it. Moving normalisation out of the lock is not decided here; it needs its own measurement.
