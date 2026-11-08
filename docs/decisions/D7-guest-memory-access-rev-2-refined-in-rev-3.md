# D7. Guest memory access (rev. 2, refined in rev. 3)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** —

Rev. 2 decided that the one production `GuestMemory` uses `process_vm_readv`/`process_vm_writev`, so faults become errors instead of host crashes.

Rev. 3: the syscalls are declared directly against glibc in `sys::process_vm` instead of going through `nix` or `rustix`. This keeps the host dependency set to `goblin` and keeps all `unsafe` in our own audited crate.
