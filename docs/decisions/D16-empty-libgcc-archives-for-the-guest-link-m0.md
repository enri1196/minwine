# D16. Empty `libgcc` archives for the guest link (M0)

- **Status:** active
- **Recorded:** —
- **Milestone:** M0
- **Amended by:** —
- **Superseded by:** —

rustc's `x86_64-pc-windows-gnu` target always passes `-lgcc_eh -lgcc` to the linker, even with `-nostdlib`. llvm-mingw has no libgcc (it uses compiler-rt and libunwind), so with the pinned toolchain the guest DLLs failed to link with "unable to find library -lgcc_eh". The scaffold had never linked for real, and CI would have hit the same error.

**Decision.** `guest-build` writes empty `libgcc.a` and `libgcc_eh.a` archives into each DLL's `OUT_DIR`, which is already on the link search path. They satisfy the flags and provide nothing, so a real dependency on libgcc still fails as an undefined symbol at link time. The DLLs need none: compiler_builtins covers the compiler helpers, and `intrinsics.rs` covers the rest (D11).

**Rejected.** Switching to the `x86_64-pc-windows-gnullvm` target. It is meant for llvm-mingw, but it would change the target in `rust-toolchain.toml`, xtask, CI and plan §3, and it is a separate decision. Revisit it if the stubs ever get in the way.
