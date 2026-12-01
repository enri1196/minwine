# D622. Rust toolchain 1.100.1, for stable custom allocators (amends D15, D23, D122, D167)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The repository pins Rust 1.100.1 (`rust-toolchain.toml`,
stable, rustc `20ddd01716a87c0fcf06ae4752d85a4abc15bcdf`, LLVM 23.1.5,
Cargo `3acc79c0c`), and both workspaces declare `rust-version = "1.100"`.
The user made the call on 2026-12-01 for M9 Task 38: "You could update
Rust to version 1.100 which stabilizes the allocator API Trait and create
a custom allocator for these features." 1.100.1 stabilises custom
allocators (`core::alloc::Allocator`, `alloc::alloc::Global`,
`Box<T, A>` and `Vec<T, A>`; the Rust release notes, "Stabilize custom
allocators"), which bcrypt.dll's allocator uses (D623). The fuzz
workspace keeps its own nightly (`nightly-2026-10-12`, D23) and llvm-mingw
stays at 20261006 (D15); neither changes here.

**What the bump required.** Nothing failed to compile; the new compiler,
Clippy and Cargo diagnostics were fixed in the code, each by the rewrite
the diagnostic asks for, with no `allow`:
- `clippy::chunks_exact_to_as_chunks` (new): a constant-width
  `chunks_exact(N)` became `as_chunks::<N>()`. Both drop a short tail, so
  the bytes visited are the same; closures now take `[u8; N]` (for example
  `u16::from_le_bytes(c)` instead of `[c[0], c[1]]` or `try_into()`), and
  the three users of `remainder()` (the CRC-32C, the id hash, SHA-1 in
  `platform`) take the tail from the tuple. `nt_layer::accels::Accel::read`
  takes `&[u8; 6]`.
- `deprecated`: `Atomic*::fetch_update` is renamed `try_update`, same
  semantics.
- `clippy::needless_range_loop`, which now also fires where the index is
  used beside the indexing: `iter().enumerate()` (with `take`/`skip` for a
  sub-range) in `crt`'s high-precision multiply and argument reduction, the
  manifest compiler, menus, the activation context source and a shell test.
- `clippy::manual_isolate_lowest_one` (`x & x.wrapping_neg()`),
  `clippy::for_unbounded_range` (a test loop that runs until it is
  killed: now `loop` with a counter) and `clippy::manual_is_multiple_of`.
- rustc's `suspicious_runtime_symbol_definitions`: `sys`'s two `write`
  declarations take `*const c_void` and ucrtbase's assembly `strlen`
  declaration `*const c_char`, the signatures libc declares.
- Cargo's unused-dependency warnings: the host workspace's unused `com`
  entry and the unused `rtl` dependency of ole32, oleaut32, shell32 and
  shlwapi are removed.
- No type inference error came from the `Box` impls generalised over
  allocators (the release notes' warning).

**Outputs unchanged.** Every guest DLL imports exactly what it imported
under 1.97.0 (816 import lines, identical); the conformance cases pass;
`crt`'s math reference tests pass in release against glibc 2.44. Commands,
exit codes and logs are in M9 Task 38's execution record (slice 1b,
`target/m9/task-38/s1b/`).

**Amends** D15 (its Rust line: 1.100.1 replaces 1.97.0), D23 (the host
stable pin it names), D122 (the observed reference host: rustc 1.100.1
with LLVM 23.1.5, Cargo 1.100.1, GCC 16.2.1 20261122, glibc 2.44, as
`docs/m8b-math.md` now states) and D167 (the rustc of the fixture host).
Other entries that name 1.97.0 record what was built with it at the time.

**What this rules out.** Unstable allocator extensions: 1.100.1 keeps
`Box::try_new_in` and the other `allocator_ext` items unstable, so fallible
construction uses the stable `Allocator::allocate` and
`Vec::try_reserve_exact`. A nightly host toolchain. Lint `allow`s in place
of the rewrites above.
