# D41. The oracle runs programs with minwine's environment (M3)

- **Status:** active
- **Recorded:** —
- **Milestone:** M3
- **Amended by:** —
- **Superseded by:** —

This is the D37 addendum decided for M3, done before any file I/O golden was recorded. Wine passes the whole host environment to a program, and sets `TEMP`, `TMP` and `USERPROFILE` to its own profile directories. `cargo xtask oracle` now starts each program through a launcher, `xtask/src/oracle_launch.c`, built with the pinned llvm-mingw:

- xtask passes `loader::process::environment(nproc, &[])`, the same block minwine builds, as `MINWINE_ENV_<NNN>_<NAME>` Unix variables. NNN keeps the order, which does not survive Wine.
- The launcher calls `CreateProcessW` with exactly that block (`CREATE_UNICODE_ENVIRONMENT`), `C:\work` as the current directory and the std handles inherited. It exits with the child's exit code.

So `TEMP`, `TMP` and `USERPROFILE` are `C:\work` under both. Wine still appends its internal `WINE*` variables and forces `SystemRoot=C:\windows`, `SystemDrive` and `PROCESSOR_ARCHITECTURE`, so goldens must not print those or the whole block.

All cases were re-recorded. The goldens are unchanged, except `null_deref/expected/stderr`, whose Wine thread id moved; that file is not compared (D34), so the old one was kept.
