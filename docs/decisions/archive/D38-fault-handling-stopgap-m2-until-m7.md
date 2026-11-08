# D38. Fault-handling stopgap (M2, until M7)

- **Status:** superseded
- **Recorded:** —
- **Milestone:** M2
- **Amended by:** —
- **Superseded by:** D76

`sys::signals::install_fault_handlers` gives the guest thread a 64 KiB alternate stack and installs SA_SIGINFO | SA_ONSTACK handlers for SIGSEGV, SIGBUS, SIGILL and SIGFPE.

The handler is async-signal-safe. It formats into a stack buffer, `write(2)`s "minwine: unhandled SIGSEGV at rip=0x..., fault address 0x...; exiting with 0xC0000005" and calls `_exit` with `0xC0000005` (SIGSEGV, SIGBUS), `0xC000001D` (SIGILL) or `0xC0000094` (SIGFPE). The process's exit status is the low byte of that code (5, 0x1D, 0x94), the same as under Wine.

A host-side fault in the guest process is reported the same way, since the stopgap cannot tell the two apart. M7 replaces this with exception dispatch.
