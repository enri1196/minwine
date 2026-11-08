# D76. Host signals become guest exceptions (decided before M7)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** —

Answered by the user. This replaces D38's stopgap for faults in guest code; faults anywhere else stay fatal.

- **Which faults are the guest's.** The handler in `sys` dispatches a fault as an exception only if all of these hold, and otherwise takes the fatal path:
  - the thread is a registered guest thread, armed with ntdll's `KiUserExceptionDispatcher`;
  - `IN_HOST` (D75) is false;
  - RIP lies in the guest range (D26);
  - the thread is not already delivering an exception.

  RIP outside the guest range covers the gate assembly, the runtime and the park handler.
- **Building the exception.** On the sigaltstack, the handler converts the ucontext into a `CONTEXT` and an `EXCEPTION_RECORD`. The FXSAVE part of the signal frame has the layout of `XMM_SAVE_AREA32`, and Linux's user CS and SS (0x33, 0x2B) are Windows' values. It writes both **on the guest stack** below the faulting RSP, in Windows' layout: the `CONTEXT` at the new RSP, the record at RSP+0x4F0, then a machine frame with the fault's RIP and RSP. The exact offsets go in `docs/abi.md` when built.
- **Resuming.** The handler sets the ucontext's RIP to `KiUserExceptionDispatcher` and its RSP to that frame, clears DF, and returns through `sigreturn`. Guest handlers therefore never run on the alternate stack or inside a signal handler, and the kernel restores the signal mask. The runtime finds `KiUserExceptionDispatcher` among ntdll's exports, as it finds `RtlUserThreadStart`. A thread without it gets the fatal path.
- **`KiUserExceptionDispatcher`** is assembly in ntdll whose unwind info pushes the machine frame (`.seh_pushframe`), so every unwinder walks from it to the faulting frame. It calls `RtlDispatchException`. If that handles the exception, it calls `RtlRestoreContext`; otherwise it calls `NtRaiseException(record, context, FALSE)` (D78).
- **A bad guest stack.** Writing the frame can fault, for example when RSP is unmapped, read-only or in the guard page. The handler is installed with `SA_NODEFER` and sets a per-thread "delivering" flag until `sigreturn`, so a second fault in the handler takes the fatal path with the first fault's code. The handler does not probe with `process_vm_writev` against its own pid, because M9's allowlist must not contain it.
- **The mapping:**

  | host signal | exception |
  |---|---|
  | SIGSEGV, SIGBUS | `STATUS_ACCESS_VIOLATION`; `ExceptionInformation` is {0 read, 1 write, 8 execute} from the page-fault error code (`REG_ERR`), then the address; a general-protection fault (`SI_KERNEL`) reports the address as all ones, as Windows does |
  | SIGSEGV from `hlt`, `cli`, `in`, `out` and the like | `STATUS_PRIVILEGED_INSTRUCTION`, decoded from the bytes at RIP |
  | SIGSEGV from `int 0x29` (`__fastfail`) | no dispatch: the process exits with `STATUS_STACK_BUFFER_OVERRUN` (0xC0000409), as Windows' fast fail bypasses every handler |
  | SIGILL | `STATUS_ILLEGAL_INSTRUCTION` |
  | SIGFPE | `STATUS_INTEGER_DIVIDE_BY_ZERO` or `STATUS_INTEGER_OVERFLOW`, and the `STATUS_FLOAT_*` codes for unmasked floating-point exceptions, from `si_code` |
  | SIGTRAP | `STATUS_BREAKPOINT` (`int3`, reported at the instruction's address as Windows does) or `STATUS_SINGLE_STEP` (the trap flag) |

  The oracle settles each exact address and flag.
- **The fatal path** is D38's and D67's: the exit record in the child, the stderr line in-process, with the code from the table. A fault in host code says "in host code" in its message: it is a minwine bug, never a guest exception.
- **Stack overflow.** The guest stack is fully committed above a single guard page (D36), so a fault in the guard page leaves no room for an exception frame. A fault address in the thread's guard page (recorded per thread in `sys`, not read from the TEB) exits with `STATUS_STACK_OVERFLOW` (0xC00000FD) and no dispatch. Dispatching stack overflow as Windows does needs a larger guard region, which would change the stack layout in `docs/abi.md`, so it moves to later.
- **A thread asked to park** (D72, D75) that faults parks instead of dispatching, so no guest handler runs during process exit.

**Rejected.** Running the dispatcher on the alternate stack, or calling handlers from inside the signal handler: guest code would run on a host stack with the fault signal blocked, and a `longjmp` or `RtlUnwindEx` out of a handler would leave the signal frame behind.
