# D11. Mem intrinsics and runtime symbols in `global_asm!` (rev. 3)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** —

The plan said compiler_builtins' `mem` feature would supply `memcpy` and friends. On stable Rust that isn't possible without `-Zbuild-std`: the sysroot for `x86_64-pc-windows-gnu` is built without it and expects msvcrt.dll to provide them, which would give ntdll an import.

rustc also exports every `#[no_mangle]` item of every crate in a cdylib, so Rust definitions would appear in every DLL's export table.

**Decision.** `guest-common/src/intrinsics.rs` defines these symbols in `global_asm!`, with SEH unwind directives where a frame exists:

- `DllMainCRTStartup`;
- `memcpy`, `memmove`, `memset`, `memcmp`, `bcmp`, `strlen`;
- `rust_eh_personality` and `_Unwind_Resume` (both trap).

They were verified by assembling for the Windows target and behaviour-testing natively.
