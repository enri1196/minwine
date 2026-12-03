# D14. Guest `unsafe` confinement, made checkable (rev. 3)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** D682
- **Superseded by:** —

`#[unsafe(no_mangle)]` on exports is required by edition 2024 and is allowed anywhere. Unsafe blocks, unsafe fns and extern blocks are allowed only in `ptr.rs` and `imports.rs` of each DLL, plus `rt.rs` and `intrinsics.rs` of guest-common.

`ptr` functions are safe-signature wrappers with a documented guest-pointer contract: a bad pointer faults in the guest, as it would on Windows. They are outside the TCB.
