# D1125. M11 WoW64 mode switch and thunks: 32-bit code runs under selector 0x23 with an LDT FS, and its calls are decoded by a 32-bit mode of nt-abi (amends D216)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D1128, D1130, D1190, D1219
- **Superseded by:** —

**Decision.** This is item 2 of D876. 32-bit guest code runs in the same host thread as the 64-bit runtime, in compatibility mode under the Linux 32-bit user code segment (selector `0x23`). It calls the NT layer through a 32-bit entry on the fixed transition page (D1124). There the call is decoded by a **32-bit mode of `nt-abi`**: each call that supports 32-bit callers gets a decoder for its 32-bit layouts and a 32-bit copy-out. Both produce and consume the same `NtRequest` and `NtReply` as the 64-bit path, so the NT-layer handlers do not change. On 2026-12-16 the user chose this thunk design (option 2) over a 64-bit `wow64.dll`-style thunk DLL (option 1), a hybrid of generic widening and per-call thunks (option 3), and conversion inside the 32-bit ntdll (option 4).

**Evidence.** A throwaway host probe in this session's scratch space, not filed and not part of minwine, settled what the mode switch can use. It ran on Linux 6.18 with `CONFIG_IA32_EMULATION=y`, `CONFIG_MODIFY_LDT_SYSCALL=y` and the CPU flag `fsgsbase`.
- **Code segment.** A 64-bit process far-returns into `0x23` code and comes back to `0x33`.
- **FS.** An LDT entry (`modify_ldt`) whose base is the TEB32 gives `fs:[0x18]` = TEB32 in 32-bit code. FS keeps that base after the return to 64-bit code.
- **Null FS.** A null FS selector with a base set by `wrfsbase` faults in compatibility mode.
- **`set_thread_area`.** It returns `ENOSYS` from 64-bit code, so per-thread GDT TLS slots are not available.
- **Signals.**
  - A signal in `0x23` code reaches a 64-bit handler with `uc_mcontext` CS `0x23` and with FS's base still the TEB32.
  - `sigreturn` resumes the 32-bit code.
  - Syscall User Dispatch delivers `SIGSYS` for an `int 0x80` from `0x23` code, with `si_arch` `AUDIT_ARCH_I386`.

**The mode switch.**
- **Into 32-bit code.** The runtime enters 32-bit code with a 64-bit far return (`lretq`) to `0x23`, on the thread's 32-bit stack. The return address on that stack points at the transition page's "back to 64" stub. This one path covers:
  - process start and thread start;
  - `DllMain` and TLS callbacks;
  - APCs and other callbacks;
  - exception dispatch.

  Nested entries follow D52's rules and its depth limit of 16.
- **Out of 32-bit code.** 32-bit code leaves with a far jump to `0x33` into a stub on the transition page, below 4 GiB, which jumps on to `sys`.
- **`NtContinue` and a 32-bit `NtSetContextThread` of the current thread** resume 32-bit code through an `iretq` frame with CS `0x23`.
- **Where the asm lives.** All mode-switch code that runs on the host side lives in `crates/sys`. The bytes of the transition page are generated there too, and the runtime maps them (CLAUDE.md, invariant 4).

**FS and the host's TLS.**
- **The 32-bit FS.** Each thread that runs 32-bit code has one LDT entry, set with `modify_ldt`, whose base is its TEB32. Its selector is loaded into FS on every entry to 32-bit code. That limits a process to 8191 threads that run 32-bit code.
- **The host's FS.** glibc's and Rust's TLS use FS's base. Every switch from 32-bit to 64-bit code restores the host's FS base with `wrfsbase` before any host code that can touch TLS runs. The value comes from the thread's TEB64, reached from the TEB32 at `−0x2000` (D1124).
- **Signal handlers.** Every signal handler minwine installs starts with a prologue that does the same. It reads CS from the `ucontext`; if CS is `0x23`, it restores the host's FS base first. Before `sigreturn` into `0x23` code, it reloads the guest's selector.
- **Signals minwine does not handle.** Threads that run 32-bit code block every asynchronous signal whose handler is not minwine's. minwine never uses glibc's `SIGCANCEL` or `SIGSETXID`.
- **The CONTEXT a program sees** reports FS as `0x53`, Windows' value, as D85 does for x64 contexts. CS is `0x23`, and SS, DS, ES and GS are `0x2B`. Only an instruction that reads FS directly sees the real LDT selector. The native probe prints Windows' selectors.

**The 32-bit entry's convention** (ntdll's 32-bit stubs and our 32-bit DLLs call it):
- the caller passes the address of a `RawCall` in ECX, with the same 136-byte layout as on x64;
- the status comes back in EAX;
- EBX, ESI, EDI, EBP and ESP are preserved;
- EAX, ECX and EDX, the flags, XMM0 to XMM7 and the x87 stack (empty on entry) are not;
- DF is clear on entry and return.

The entry saves the MXCSR and the x87 control word and restores them before returning, so host code cannot change them under 32-bit code. The entry, not the guest, marks the call as coming from 32-bit code: a guest cannot set that flag in the `RawCall`.

**Decoding.**
- **Every syscall number** (`nt_types::SYSCALLS`) gets a 32-bit decoding, given in the table. It is one of three:
  - *native32*: the call takes Windows' 32-bit layouts and has a `decode32` and a 32-bit copy-out;
  - *same*: the call's arguments and structures are minwine's own, laid out with `u64` fields on both architectures, so the 64-bit decoder serves both. This is how our own 32-bit DLLs make their private host calls;
  - *none yet*: the call returns `STATUS_NOT_IMPLEMENTED` to a 32-bit caller.
- **32-bit values are widened** as Windows does: handles and `LONG_PTR` values sign-extended, pointers, `SIZE_T` and `ULONG_PTR` zero-extended. A result too large for its 32-bit field follows D1124.
- **The 32-bit layouts** have their own types in `nt-types`, with 4-byte pointers and Windows' x86 alignment. Examples are `UNICODE_STRING32`, `OBJECT_ATTRIBUTES32`, `IO_STATUS_BLOCK32` and `CLIENT_ID32`. They are checked against phnt as D31 asks.
- **Output alignment.** The checks that D45 makes for 64-bit callers use the 32-bit types' alignment for 32-bit callers. The native probe settles each case that returns `STATUS_DATATYPE_MISALIGNMENT`.
- **Bad pointers.** Every read and write still goes through `GuestMemory`. A bad 32-bit pointer gives the status the 64-bit path gives, never a host fault (invariants 1 and 2).
- **Tests and fuzzing.** Each converted call gets unit tests against `VecMemory` with 32-bit layouts and bad arguments. The `nt_decode` fuzz target gains the 32-bit mode.
- **`Local` calls** (`nt-abi/src/local.rs`, handled in `crates/runtime`) use the same three kinds.

**Exceptions.**
- A fault in `0x23` code is dispatched to the guest under D76's conditions, with "runs guest code" now including CS `0x23`.
- `sys` writes an `EXCEPTION_RECORD` and a 32-bit `CONTEXT` (`WOW64_CONTEXT`) on the 32-bit stack. It returns through `sigreturn` into the 32-bit ntdll's `KiUserExceptionDispatcher`, with the guest's FS selector reloaded.
- The 32-bit ntdll dispatches as Windows' x86 ntdll does: vectored handlers, then the frame-based handler chain at `fs:[0]`.
- The exact frame layout, the SafeSEH and SEHOP checks, and the 32-bit `NtGetContextThread` and `NtSetContextThread` rules are written into `docs/abi.md` with the first slice that needs them, after the native probe.
- No 64-bit dispatcher runs in an i386 process (D1124), so the two dispatchers never meet in one process.

**Raw system calls from 32-bit code.**
- In a process whose exe is i386, Syscall User Dispatch is on from process start. Its exempt range is everything above the guest range, where all host code lives.
- An `int 0x80`, a `sysenter`, or a `syscall` from guest code (`syscall` reaches the kernel from 32-bit code on AMD CPUs) never reaches Linux's system call tables. The 32-bit `int 0x80` table is the one that matters here.
- Each such call becomes the exception the native probe shows Windows raising. Until the probe has run, the process ends visibly with a `MinwineLog` line.
- `int 0x2e` already faults (#GP) and goes through the fault path.

**Host requirements (amends D216).** A host runs 32-bit guests only if it has three things:
- the `0x23` code segment usable from a 64-bit process;
- `modify_ldt`;
- FSGSBASE in user mode.

Following D216, there is no fallback path, such as `arch_prctl(ARCH_SET_FS)` on every switch. A host that lacks any of them is an unsupported profile for 32-bit guests: minwine refuses to start an i386 exe and names the missing facility, and `minwine doctor` reports it. 64-bit guests are not affected. The kernel's `ia32_emulation=false` setting, and a kernel built without `CONFIG_IA32_EMULATION`, must be checked against the `0x23` requirement before relying on them. The doctor probe decides.

**Why option 2.**
- Handlers stay as they are, and every 32-bit pointer is still checked by `GuestMemory`, so invariants 1 and 2 hold without guest-side fault fixups.
- Conversion is a single pass, with no second copy of each structure.
- The unit tests and the `nt_decode` fuzzing that cover the 64-bit decoders cover the 32-bit ones in the same place.
- Calls are converted one at a time, and an unconverted call fails visibly (invariant 5).

**Rules out.**
- A 64-bit thunk DLL loaded in 32-bit processes (option 1), which would also need D1124's "no 64-bit DLLs" paragraph amended.
- Conversion inside the 32-bit ntdll (option 4).
- A generic widening path beside the per-call decoders (option 3).
- Per-thread GDT TLS slots (`set_thread_area`), which are not available.
- A null FS selector with only a base.
- Letting any guest `int 0x80` reach Linux.
