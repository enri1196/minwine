# D28. Process structures: the loader builds, the runtime maps, `sys` enters (M2)

- **Status:** active
- **Recorded:** —
- **Milestone:** M2
- **Amended by:** —
- **Superseded by:** —

- `loader::process` builds the bytes of the PEB, the TEB, `RTL_USER_PROCESS_PARAMETERS`, the environment block and `KUSER_SHARED_DATA`. These are pure functions of values and the target address, laid out with `nt_types::layout`, and are unit-tested.
- `runtime::process` allocates guest memory through the VA manager, asks the loader for the bytes at that address and writes them.
- `sys` sets GS and enters the guest.

Dependencies go `runtime -> loader` only. The loader knows nothing about memory. The order is: the fixed pages, then the image, so it gets its preferred base, then the stack, the environment, the process parameters, the PEB and the TEB.
