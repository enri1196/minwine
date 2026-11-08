# D21. API set schema compiled into the loader (M1)

- **Status:** active
- **Recorded:** —
- **Milestone:** M1
- **Amended by:** —
- **Superseded by:** —

**Decision.** `cargo xtask apiset-table` compiles `api/apiset.txt` into `crates/loader/src/apiset_table.rs`: a static table sorted by lookup key, searched with binary search. The file is generated and committed. `cargo xtask ci` runs `apiset-table --check`, and `api-ref import-apiset` regenerates it along with `apiset.txt`.

**Why not `build.rs`.** The task allowed either. A generated, committed file follows the same pattern as `api/STATUS.md`: schema changes show up in review as a diff of the table. The key rule (`coverage::apiset_key`) stays implemented once, in xtask, for building the table. No build script reads files outside its crate, which would matter for the fuzz workspace and any later guest-side build. The loader has its own `apiset::key` for requests, and a test checks it agrees with every key in the table.

**Consequences.** The loader reads no files at runtime. The broker can't see the table: `cargo xtask check-broker-deps` (in `ci`) fails if the broker's dependency closure reaches `loader`, `pe` or `goblin`. That also enforces plan §8 invariant 8, the broker parses no PE images.
