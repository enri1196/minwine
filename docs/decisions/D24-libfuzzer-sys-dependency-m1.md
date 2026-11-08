# D24. `libfuzzer-sys` dependency (M1)

- **Status:** active
- **Recorded:** —
- **Milestone:** M1
- **Amended by:** —
- **Superseded by:** —

`fuzz/` depends on `libfuzzer-sys = "=0.4.13"` (released 2026-06-04), which builds libFuzzer from source with the C++ compiler. It is a dependency of the fuzz workspace only. The host workspace still depends only on `goblin`, plus `goblin` as a dev-dependency of `loader`, where the fixture tests use it as an independent reader. `cargo-fuzz` is a tool, not a dependency. No other fuzzing crate (`arbitrary`, `afl`) is used: the parser takes raw bytes.
