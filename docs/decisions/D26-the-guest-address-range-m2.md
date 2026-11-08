# D26. The guest address range (M2)

- **Status:** active
- **Recorded:** —
- **Milestone:** M2
- **Amended by:** —
- **Superseded by:** —

Every guest mapping lies in `[0x1_0000, 0x4000_0000_0000)`, the low 64 TiB (`nt_types::layout::GUEST_START`/`GUEST_END`). Nothing is reserved up front. Each mapping is made with `MAP_FIXED_NOREPLACE` when it is needed.

At startup the runtime claims the range (`sys::mm::claim_guest_range`). It reads `/proc/self/maps` and fails with the conflicting mapping's address and name if any host mapping intersects the range. Linux places the host's mappings far above it on a 47-bit address space: the PIE executable at about `0x5555_xxxx_xxxx`, and the libraries, heap arenas and thread stacks at `0x7Fxx_xxxx_xxxx`. After the claim, `sys::mm` operates only inside the range (`EINVAL` outside it, `EPERM` before a claim). Host stacks are checked to lie outside it.

**Rejected.** Reserving the whole range with `PROT_NONE` at startup. Every guest mapping would then need `MAP_FIXED` over our own reservation. That is allowed, but it gives up the kernel's "is this free?" answer that `MAP_FIXED_NOREPLACE` provides, and it charges 64 TiB of `RLIMIT_AS` before M9 sets limits.
