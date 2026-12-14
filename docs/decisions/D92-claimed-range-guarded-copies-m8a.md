# D92. Claimed-range guarded copies (M8a)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8a
- **Amended by:** D312, D837, D871
- **Superseded by:** —

`sys::guest_copy::GuestAccess` is the safe capability for copying bytes to
and from the process's immutable claimed guest interval. It cannot be made
from arbitrary numeric bounds: construction requires `mm`'s successful
collision check. Claims must be within the fixed low guest interval (D26),
not an arbitrary high host interval. The range alone is not sufficient for
ownership: Linux could place a later host allocation in an unmapped hole.
`sys::mm` therefore records the actual mappings it owns in a separate ledger.
Copies take a read lease over covered mappings; unmap/replacement takes the
write lease, and removes uncertain ownership on failure. Protection and
decommit also require a lease. A reused hole is never treated as guest storage,
even inside the numeric interval. This is a Rust ownership rule, not isolation
from guest code. Native guest execution retains its existing ABI/trust contract.

The wrapper checks overflow, guest bounds and separation of the entire host
slice from the claimed range. It creates no references to guest storage.
Only an audited assembly routine accesses it. The host slice remains borrowed
for the duration of the call. The mapping lease excludes unmap/host reuse until
the copy finishes, but does not exclude concurrent protection changes: actual
kernel permissions and SIGBUS still decide whether the copy completes. This
is not a VA-manager page-permission probe. No VM lock or reservation query is
needed, avoiding recursive locking in `LinuxHost` operations. The sys ledger
never calls back into runtime or holds a lock across an NT wait; the handler
never accesses it. The lease's cost belongs in measured benchmarks, not a
speculative attempt to bypass ownership checks.
`guest_mem::DirectMemory` delegates to this capability without any unsafe
code or lint exception. `VecMemory` and the NT decode/copy-out interface stay.

Empty copies succeed at every address, including null and `u64::MAX`, without
probing or requiring thread setup. Nonempty copies on an unprepared thread
return an error; they never attempt an unguarded access. Each copying thread
must hold `signals::install_fault_handlers()`'s alternate-stack guard, with
signal dispositions and constant-initialized, destructor-free native TLS
ready before the first access. Main-thread loading needs this setup before
SEH arming. Worker setup must cover teardown copies as well as guest entry.

The primitive is SysV x86-64 `rep movsb`: RDI/RSI advance, RCX counts remaining
bytes, other callee-saved registers and the stack are unchanged, DF is cleared
on entry and return, and EAX returns 0 (complete) or 1 (fault). It accesses
exactly the requested bytes, with no aligned over-read. A partial read or
write returns a memory error (`STATUS_ACCESS_VIOLATION` at the NT boundary);
already copied bytes are not rolled back or exposed as a successful count.

The signal fixup requires a synchronous SIGSEGV (MAPERR/ACCERR) or SIGBUS
(ADRALN/ADRERR/OBJERR), RIP exactly at the copy instruction, and the current
thread's active-copy descriptor. Fault address, remaining count and both
cursor registers must agree with the guest operand and host buffer. Host-side
buffer faults are fatal even at that instruction. Only RIP changes, to a
fixed recovery label; there is no unwind or longjmp. The wrapper clears TLS
on both normal and error returns. Reentrant copies are refused without
overwriting the outer descriptor; signal-handler instruction fetch and frame
construction do not use this primitive.

The active flag is a lock-free native TLS atomic, set before descriptor writes
so reentrant entry is refused even during publication. Compiler fences bracket
the assembly call; the handler reads the descriptor only at the exact REP PC,
after publication is complete. Clearing the flag invalidates any stale fields.

Nested SEH delivery is checked first and remains fatal. Copy fixup precedes
unarmed/host-code rejection and parking: the copy can run during startup or
under a runtime lock, so it must return to release locks before the ordinary
gate/entry safe point parks. All other fault and shutdown rules remain.
The fixup path allocates nothing, takes no locks and initializes no TLS.

This checkpoint switches local runtime copies and the in-process gateway;
the remote adapter remains only for the still-required ring comparison until
the separate startup/transport checkpoint removes it. It does not change
thread slots, bootstrap, namespace, RWX policy or the terminal-status contract.
