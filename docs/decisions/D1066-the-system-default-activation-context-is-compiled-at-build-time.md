# D1066. The system default activation context is compiled at build time

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

The system default activation context (Common-Controls 5.82, D316) is compiled
by the runtime crate's build script with the `manifest` crate and included as
4,368 bytes. Every process start compiled the same built-in manifest to the
same bytes before.

- The `manifest` crate becomes a build-dependency of `runtime`; no crate is
  added to the workspace or from outside.
- The test `the_built_system_default_is_the_compiled_one` compiles the store's
  manifest as the runtime does for a program's own and compares the bytes.
- A program's own manifest is still compiled at its start.

Medians (interquartile range) of interleaved samples against the build of
D1065: start-up 2.18 (0.08) to 2.10 ms (0.09), 100 samples; create-process
1.804 (0.020) to 1.794 ms (0.016), 60 samples.
