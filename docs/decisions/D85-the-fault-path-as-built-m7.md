# D85. The fault path as built (M7)

- **Status:** active
- **Recorded:** —
- **Milestone:** M7
- **Amended by:** D669
- **Superseded by:** —

Refines D76. `sys::signals` builds the frame of `docs/abi.md` and checks a fault in this order:
1. A fault while delivering is fatal, with the first fault's code and "nested fault".
2. A thread asked to park parks.
3. A thread that is not armed is fatal, as under D38.
4. A fault in host code (`IN_HOST`, or RIP outside the guest range) is fatal with "in host code".
5. A signal with `si_code <= 0`, sent with `kill` or `tgkill` rather than raised by an instruction, is fatal with "not a fault".
6. A fault address in the guard page is `STATUS_STACK_OVERFLOW`, fatal.
7. Only then is the instruction decoded (`int 0x29`, privileged instructions) and the frame placed. A frame outside the guest range is fatal ("bad stack"), and one that would reach the guard page is a stack overflow.

The reason goes into the exit record's message, and `fault_line` prints it.

- **Floating-point state.** The `CONTEXT`'s `FltSave` is the kernel's FXSAVE image with its last 96 bytes zeroed: Linux keeps its XSAVE magic there, and Windows keeps that part reserved. The handler resets the x87 control word and MXCSR in the signal frame. When the frame carries an XSAVE header, it also sets the x87 and SSE bits of `xstate_bv`, or `XRSTOR` would load their init state (control word 0x37F) instead of 0x27F.
- **Segments** in the `CONTEXT` are Windows' values: CS 0x33, SS, DS, ES and GS 0x2B, FS 0x53.
- **Integer overflow.** `INT_MIN / -1`, and any quotient too large for its destination, raises `#DE`, which Linux reports as `FPE_INTDIV`, the same as a division by zero. Windows reports `STATUS_INTEGER_OVERFLOW` for it; the pinned Wine reports `STATUS_INTEGER_DIVIDE_BY_ZERO`. minwine decodes the faulting `div` or `idiv` (`F6`/`F7` `/6` `/7`, with prefixes, REX, ModRM, SIB, displacements and RIP-relative operands, 15 bytes at most) and reads its divisor: a register from the signal context, or memory through the handler's guarded fetch. A nonzero divisor is `STATUS_INTEGER_OVERFLOW`, zero `STATUS_INTEGER_DIVIDE_BY_ZERO`. Only the operand size counts (`div cl` with ECX = 0x100 divides by zero). A memory divisor is read only inside the guest range; a GS override adds the GS base (`arch_prctl`), and an FS override, the host's TLS, is not followed. When the divisor cannot be read, the fault stays a division by zero, as before. Another thread may change a memory divisor between the fault and the read; the code then follows the value read. Wine disagrees, so `m7_selfcheck` checks it (D87).
- **Arming.** The runtime looks up `KiUserExceptionDispatcher` together with `RtlUserThreadStart` and arms each guest thread (the main one and every spawned one) with it and its guard page `[DeallocationStack, DeallocationStack + 4096)`.
