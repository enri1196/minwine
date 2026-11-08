# D43. Phase-1 guest memory follows the VA manager (M3)

- **Status:** active
- **Recorded:** —
- **Milestone:** M3
- **Amended by:** —
- **Superseded by:** —

As decided, the production `ProcessVmMemory` (own pid) is restricted to the VA manager's regions, so a guest pointer into host memory fails like an unmapped one (plan §4.3). The regions change as the guest allocates, so `guest_mem::GuestRegions` is consulted on every access. `runtime::VmRegions` implements it with `Vm::contains_range`, which may cross adjacent reservations, as a real buffer can.

**Locking.** The VA manager is behind a mutex that the region check takes. Runtime code never holds it across a broker call: local calls drop it before copy-out, and the module loader takes it only around mapping.
