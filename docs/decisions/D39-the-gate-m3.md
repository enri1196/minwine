# D39. The gate (M3)

- **Status:** active
- **Recorded:** —
- **Milestone:** M3
- **Amended by:** —
- **Superseded by:** —

As decided for M3: the gate page's entry slot holds the address of `sys::gate::gate_entry` (it held 0 in M2, D32). The details:

- **`gate_entry` is a naked `extern "win64"` function**, written in `naked_asm!`. A Rust function body would run its prologue on the guest stack, and plan §4.2 rules that out.
- **The host gate stack** is the 256 KiB `HostStack` of `runtime::Thread`. Its top is kept in a thread-local slot defined in `global_asm!` and read FS-relative (`@GOTTPOFF`). The guest cannot see it, unlike a TEB field. The slot is cleared while a call is in progress, so a nested gate call fails with `STATUS_INTERNAL_ERROR` instead of reusing the stack. A thread with no gate gets the same status.
- On the host stack the gate saves RDI, RSI and XMM6 to XMM15, which Win64 preserves and SysV does not, and calls the dispatcher. A unit test checks that they survive and that the dispatcher runs outside the guest range.
- **The dispatcher runs inside `catch_unwind`.** A panic is logged and becomes an exit with `STATUS_INTERNAL_ERROR`. Control never returns to guest code, and unwinding never reaches guest frames.
- **Exit path.** When the dispatcher answers "exit" (`NtTerminateProcess`, or a panic), the gate jumps to `minwine_exit_to_entry`. That restores RSP from a second thread-local slot, the frame of `sys::entry::minwine_call_entry`, and returns from it with the exit code and bit 32 set. `enter_guest` then returns `GuestReturn::Exited(code)`, and `runtime::run` returns normally, so destructors run (the CLI removes the temporary `C:\work`). Only guest frames are abandoned; no Rust frame lies between the entry and the gate.
- `call_entry` now passes three arguments (RCX, RDX, R8) for `DllMain` (D46). Its entry-frame slot saves the previous value, so calls can nest when M4 calls `DllMain` from inside a gate call.

**Rejected.** Calling `std::process::exit` from inside the gate, which skips cleanup and cannot serve M6's thread exits. Storing the host stack in the TEB, which is guest-writable and guest-visible.
