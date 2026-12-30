# D35. Safe `sys` primitives and the entry trust contract (M2)

- **Status:** active
- **Recorded:** —
- **Milestone:** M2
- **Amended by:** D98, D1642
- **Superseded by:** —

Host crates other than `sys` cannot write `unsafe`, so `sys` offers safe functions whose soundness rests on the guest range (D26):

- **`sys::mm`** (`map_fixed_noreplace`, `protect`, `decommit`, `unmap`) acts only inside the claimed range. No Rust object lives there: the claim found no host mapping in it, every guest mapping is `MAP_FIXED_NOREPLACE`, and host allocations are `mmap(NULL)`, which the kernel places far above it. `sys::mm` refuses W+X too.
- **Guest memory is written with `process_vm_writev` on our own pid** (`runtime::LinuxHost`). It is already safe, and a write the protection forbids is an error, not a fault.
- **`sys::entry::call_entry` is `unsafe`.** Its documented trust contract: the entry is executable guest code in the range; the stack top is 16-byte aligned, committed and writable, and in the range; and the guest honours the Win64 ABI (preserves RBX, RBP, RDI, RSI, R12 to R15 and RSP, and returns). `sys::entry::enter_guest` checks the address clauses and calls it. A bad mapping faults in the guest, and the stopgap reports it. The ABI clause cannot be checked: a guest that breaks it can corrupt the process, which plan §2 principle 1 accepts.
- **The call itself** (`minwine_call_entry`, `global_asm!`) keeps the host RSP in R12, switches to the guest stack, leaves 32 bytes of shadow space with RSP 16-byte aligned before the `call`, and passes the PEB in RCX, as Windows' `BaseThreadInitThunk` passes it to a process's start address. The return value in EAX is the exit code.
- **GS** is set with `arch_prctl(ARCH_SET_GS)` (`sys::thread::set_gs_base`). glibc and Rust use FS on x86-64, never GS.
