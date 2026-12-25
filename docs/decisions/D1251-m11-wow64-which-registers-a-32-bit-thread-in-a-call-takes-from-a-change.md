# D1251. M11 WoW64: which registers a 32-bit thread in a call takes from a change (amends D1190, D1192)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

A 32-bit thread that is changed while it is in a system call goes on with the
EBX, ESI, EDI, EBP, ESP, EIP and EFLAGS it was given. EAX is the call's result,
wherever the thread goes on. ECX, EDX, the x87 and the SSE state are the
call's. This replaces two rules: D1190's, by which every register of the change
arrived, and D1192's, by which EAX arrived if EIP moved too.

Native run 51756426351 (Windows Server 2025, `docs/m11-evidence/wow64-games/run-51756426351/`) shows it in
`m11_wow64_context_probe`, section `call`: all registers were set to marks, with
the old EIP and with another one, for a wait that timed out and for one that was
signalled. EAX was 0x102 and 0 there, the wait's results. MXCSR, the control word
and XMM0 and XMM7 were as before the change. That Windows drops the x87 state
when a change selects only it was not asked (inferred).

- Between the change and the end of the call a get still reports what was set.
- A thread that has not run takes everything (D1191). In 32-bit code, too,
  everything arrives, as before.
- ECX reads 1 after a call on Windows, and 0 or what the stub left on minwine.
  No program can use it.
- ESI arrives, but a wait of minwine's own stub may load the caller's again
  from its stack on the way out, when the change does not move EIP. Windows'
  stub has no such code.

**64-bit threads are as D1192 has them.** That run asked about 32-bit threads
only. `m11_wow64_context_probe64`, section `call`, asks the next one.

## Confirmed

- A change does not cut a wait short (D1106, D1190): "ended after the wait".
- A thread that is changed and then ended while it is suspended does not run
  the new code (D1218, inferred there): "code 9, new code ran 0".

`m11_wow64_start_context` had "starts with them: FAIL" on Windows, for a thread
that had not run. The line held ten registers in one. It is now one line each,
and minwine's rule stays until a run says which one is not taken.
