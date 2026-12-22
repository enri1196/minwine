# D1073. The crates carry minwine's version, from 0.0.1 on (amends D877)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The version in `Cargo.toml` is minwine's version, and it is
now `0.0.1`. The three workspaces (the root, `guest-dlls/` and `fuzz/`)
carry the same number, and every crate inherits it. A new version is set in
those three files, with their lock files, before its package is built.

**Context.** The user asked on 2026-12-22 for a new package with the crates
at version 0.0.1. D877 kept the crates at `0.0.0`, so `minwine --version`
printed `0.0.0` from every package.

**Consequences.**
- `minwine --version` prints `minwine 0.0.1`.
- A package built without options is labelled `0.0.1-<N>`, and D877's count
  restarts at 1.
- The package of the version itself is built with `cargo xtask package
  --version 0.0.1` (D1055), so its label is `0.0.1`.
- Nothing compares a release tag with the crates' version. Whoever tags
  checks that they agree.

**Rules out.** Leaving the crates at `0.0.0` while packages carry a version.
