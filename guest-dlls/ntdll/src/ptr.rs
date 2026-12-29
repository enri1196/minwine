//! Raw guest memory for ntdll: the helpers moved to `guest_common::ptr` in
//! M4, so every guest DLL shares them (the guest-pointer contract, D14, is
//! documented there).
//!
//! M7 adds the calls into ntdll's exception assembly (`except.rs`): the
//! context capture and restore, and the handler calls.

pub use guest_common::ptr::*;

#[cfg(not(target_arch = "x86"))]
pub use x64::*;
#[cfg(target_arch = "x86")]
pub use x86::*;

pub(crate) use attempts::attempt;
pub(crate) use boxes::*;
pub(crate) use loads::*;

/// The `Pod` impls of secabi.rs's structures (D1273).
mod security {
    use super::Pod;
    use crate::secabi::*;

    // Each type is `#[repr(C)]` with only integers, arrays of them and
    // `GuestPtr`s (or a structure of this list), every padding byte of its C layout
    // spelled as a `_pad` field; `abi_struct!` asserts the sizes and offsets.

    // SAFETY: as above, no padding, and every bit pattern of each field is
    // a value.
    unsafe impl Pod for Sid {}
    // SAFETY: as above.
    unsafe impl Pod for SidEntry {}
    // SAFETY: as above.
    unsafe impl Pod for SidHash {}
    // SAFETY: as above.
    unsafe impl Pod for GenericMapping {}
    // SAFETY: as above.
    unsafe impl Pod for AclSizeInformation {}
    // SAFETY: as above.
    unsafe impl Pod for Claims {}
    // SAFETY: as above.
    unsafe impl Pod for Claim {}
    // SAFETY: as above.
    unsafe impl Pod for OctetString {}
    // SAFETY: as above.
    unsafe impl Pod for AceEntry {}
    // SAFETY: as above.
    unsafe impl Pod for BoundaryHead {}
    // SAFETY: as above.
    unsafe impl Pod for Luid {}
    // SAFETY: as above.
    unsafe impl Pod for Privilege {}
    // SAFETY: as above.
    unsafe impl Pod for TokenPrivileges {}
    // SAFETY: as above.
    unsafe impl Pod for PrivilegeSet {}
    // SAFETY: as above.
    unsafe impl Pod for TokenStatistics {}
}

/// The `Pod` impls of the threads', the pool's and event tracing's types (D1427).
mod threads {
    use super::Pod;
    use crate::etw::{RegHandle, SessionHandle};
    use crate::pool::Outcome;
    use crate::twait::WorkItem;
    use crate::userproc::{ExtendedParameters, InitialTeb, StackSizes, UserProcessInformation};

    // Each structure is `#[repr(C)]` with only integers, handles, `GuestPtr`s and
    // structures of them, and every padding byte is spelled as a `_pad` field;
    // `abi_struct!` asserts the sizes and offsets in both widths.

    // SAFETY: as above, no padding, and every bit pattern of each field is
    // a value.
    unsafe impl Pod for Outcome {}
    // SAFETY: as above.
    unsafe impl Pod for StackSizes {}
    // SAFETY: as above.
    unsafe impl Pod for WorkItem {}
    // SAFETY: as above.
    unsafe impl Pod for InitialTeb {}
    // SAFETY: as above.
    unsafe impl Pod for UserProcessInformation {}
    // SAFETY: as above.
    unsafe impl Pod for ExtendedParameters {}
    // SAFETY: `#[repr(transparent)]` over a `u64`, of which every value is one of the
    // type.
    unsafe impl Pod for RegHandle {}
    // SAFETY: as above.
    unsafe impl Pod for SessionHandle {}
}

/// The `Pod` impls of the loader's types (D1428).
mod loader {
    use super::Pod;
    use crate::{actctx::Cookie, dllnotify::NotifyCookie, resource::KeyArg};

    // SAFETY: `#[repr(transparent)]` over a pointer-sized integer, of which every
    // value is one of the type.
    unsafe impl Pod for NotifyCookie {}
    // SAFETY: as above.
    unsafe impl Pod for KeyArg {}
    // SAFETY: as above.
    unsafe impl Pod for Cookie {}
}

/// The `Pod` impls of the types that the paths give out (D1426).
mod paths {
    use super::Pod;
    use crate::{dlldir::DirectoryCookie, path::RelativeName};

    // SAFETY: `#[repr(transparent)]` over a pointer-sized integer, of which every
    // value is one of the type.
    unsafe impl Pod for DirectoryCookie {}
    // SAFETY: `#[repr(C)]`, a `UNICODE_STRING` and pointer-sized integers: no
    // padding, which its size assert says, and every bit pattern is a value.
    unsafe impl Pod for RelativeName {}
}

/// The boxes ntdll hands out and takes back, and the `Pod` blocks it reads.
mod boxes {
    use super::*;
    use alloc::boxed::Box;

    use crate::actctx::{ActCtxObject, ActCtxRef, Frame};
    use crate::heap::ProcessHeap;
    use crate::uilang::LangBlock;

    // SAFETY: `#[repr(C)]`: a `u16`, then an array of `u16`s: 2 + 2 * N
    // bytes, 2-aligned, with no padding (uilang.rs asserts the three sizes it
    // uses); every bit pattern of each field is a value.
    unsafe impl<const N: usize> Pod for LangBlock<N> {}

    /// The activation frame `frame` back in the box it left (D689's first
    /// `unsafe` site): only `actctx::Stack::take`, with a frame it found by
    /// walking a thread's activation stack from its `ActiveFrame`.
    pub(crate) fn frame_from_raw(frame: GuestPtr<Frame>) -> Box<Frame, ProcessHeap> {
        // SAFETY: every frame on an activation stack is one `actctx::Stack::link`
        // put there with `Box::into_raw_with_allocator` of a
        // `Box<Frame, ProcessHeap>`, and the caller takes it off (or frees the
        // stack it is on) before this call, so this is the only box over it.
        // A program that writes a foreign address into the stack breaks this,
        // as it breaks Windows' own heap frames.
        unsafe { Box::from_raw_in(frame.addr() as *mut Frame, ProcessHeap::new()) }
    }

    /// The context object `object` back in the box it was handed out from
    /// (D689's second `unsafe` site): only `actctx::ActCtx::release`, when the
    /// last reference goes.
    pub(crate) fn object_from_raw(object: GuestPtr<ActCtxObject>) -> Box<ActCtxObject, ProcessHeap> {
        // SAFETY: `object` is a validated handle (its magic read first), and every
        // object with the magic is one `actctx::new_object` boxed and handed out
        // with `Box::into_raw_with_allocator`. The caller's decrement took the
        // count to zero and cleared the magic, so no other release frees it
        // again. A release racing a program's use of a stale handle is the
        // program's, as on Windows (D683).
        unsafe { Box::from_raw_in(object.addr() as *mut ActCtxObject, ProcessHeap::new()) }
    }

    /// A held context's compiled context, for as long as the reference
    /// (D689's fourth `unsafe` site, D688 rule 7's list): every lookup and
    /// query reads it in place.
    pub(crate) fn held_blob(r: &ActCtxRef) -> &[u8] {
        // SAFETY: `r` holds a reference on the object (or the object is a
        // never-freed default), so its blob is not freed while `r` is borrowed:
        // the PEB's contexts live for the process (D314) and
        // `RtlCreateActivationContext`'s copy is freed only by the last release
        // (D683 item 4). Nothing writes a compiled context once it is made;
        // bytes need no alignment.
        unsafe { r.blob_range().as_slice_unchecked() }
    }
}

/// Loads of the program's memory that may fail (D1425): of an address another
/// thread may have freed since it was read, whose fault is no error of this
/// thread's. An access violation in the assembly goes on at
/// `minwine_load_failed`, before a debugger or a handler hears of it
/// (`except.rs`, `load_failed`).
///
/// A caller may hold a lock here, so no other exception may come out of these
/// loads. None can: the runtime refuses guard pages (D36, D1156) and data
/// breakpoints (D87, D1106). Whoever adds one of them has to make [`try_load`]
/// answer that exception too, for its caller to raise once it holds nothing. A
/// program that single-steps its own thread steps through the locked stretch
/// around the load as well, and through every other one.
mod loads {
    use super::*;

    unsafe extern "C" {
        fn minwine_load_1(from: GuestPtr<u8>, to: *mut u64) -> u32;
        fn minwine_load_2(from: GuestPtr<u8>, to: *mut u64) -> u32;
        fn minwine_load_4(from: GuestPtr<u8>, to: *mut u64) -> u32;
        fn minwine_load_8(from: GuestPtr<u8>, to: *mut u64) -> u32;
        fn minwine_load_failed();
    }

    /// The size of a value that one load reads.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum LoadSize {
        One,
        Two,
        Four,
        Eight,
    }

    impl LoadSize {
        pub(crate) fn new(bytes: nt_types::Ptr) -> Option<LoadSize> {
            Some(match bytes {
                1 => LoadSize::One,
                2 => LoadSize::Two,
                4 => LoadSize::Four,
                8 => LoadSize::Eight,
                _ => return None,
            })
        }
    }

    /// The value at `p`, by one load wherever it lies in a cache line; `None`
    /// if nothing can be read there.
    pub(crate) fn try_load(p: GuestPtr<u8>, size: LoadSize) -> Option<u64> {
        let load = match size {
            LoadSize::One => minwine_load_1,
            LoadSize::Two => minwine_load_2,
            LoadSize::Four => minwine_load_4,
            LoadSize::Eight => minwine_load_8,
        };
        let mut v = 0;
        // SAFETY: each function reads its size of bytes at `p`, which may be
        // any address, writes 8 at the second argument, a local, and returns
        // 1; or, if the read faults, returns 0. It uses no stack.
        (unsafe { load(p, &mut v) } != 0).then_some(v)
    }

    /// Where a fault at `pc` goes on, if it is one of [`try_load`]'s.
    pub(crate) fn failed_load(pc: u64) -> Option<u64> {
        let of = |f: *const ()| f as usize as u64;
        // The loads come one after another, and this right after them.
        let failed = of(minwine_load_failed as *const ());
        (of(minwine_load_1 as *const ())..failed).contains(&pc).then_some(failed)
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
core::arch::global_asm!(
    "    .text",
    "    .globl minwine_load_1, minwine_load_2, minwine_load_4, minwine_load_8, minwine_load_failed",
    "    .p2align 4",
    "minwine_load_1:",
    "    movzx eax, byte ptr [rcx]",
    "    mov [rdx], rax",
    "    mov eax, 1",
    "    ret",
    "minwine_load_2:",
    "    movzx eax, word ptr [rcx]",
    "    mov [rdx], rax",
    "    mov eax, 1",
    "    ret",
    "minwine_load_4:",
    "    mov eax, [rcx]",
    "    mov [rdx], rax",
    "    mov eax, 1",
    "    ret",
    "    .p2align 4",
    "minwine_load_8:",
    "    mov rax, [rcx]",
    "    mov [rdx], rax",
    "    mov eax, 1",
    "    ret",
    "minwine_load_failed:",
    "    xor eax, eax",
    "    ret",
);
#[cfg(all(windows, target_arch = "x86"))]
core::arch::global_asm!(
    "    .text",
    "    .globl _minwine_load_1, _minwine_load_2, _minwine_load_4, _minwine_load_8, _minwine_load_failed",
    "    .p2align 4",
    "_minwine_load_1:",
    "    mov ecx, [esp + 4]",
    "    movzx eax, byte ptr [ecx]",
    "    jmp 2f",
    "_minwine_load_2:",
    "    mov ecx, [esp + 4]",
    "    movzx eax, word ptr [ecx]",
    "    jmp 2f",
    "    .p2align 4",
    "_minwine_load_4:",
    "    mov ecx, [esp + 4]",
    "    mov eax, [ecx]",
    "2:",
    "    mov edx, [esp + 8]",
    "    mov [edx], eax",
    "    mov dword ptr [edx + 4], 0",
    "    mov eax, 1",
    "    ret",
    "_minwine_load_8:",
    "    mov ecx, [esp + 4]",
    "    mov edx, [esp + 8]",
    "    movq xmm0, qword ptr [ecx]",
    "    movq qword ptr [edx], xmm0",
    "    mov eax, 1",
    "    ret",
    "_minwine_load_failed:",
    "    xor eax, eax",
    "    ret",
);

/// What Windows does in a `__try` with `__except (EXCEPTION_EXECUTE_HANDLER)` (D1429).
mod attempts {
    use super::*;
    #[cfg(any(windows, target_arch = "x86"))]
    use nt_types::Ptr;
    #[cfg(any(windows, target_arch = "x86"))]
    use nt_types::abi::{ExceptionRecord, disposition};

    /// What `f` gives; `None` if an exception ends it. The program's vectored handlers and
    /// its debugger hear of the exception first, and may repair the memory: `f` goes on
    /// then. (A load that nobody is to hear of is [`try_load`]'s.)
    ///
    /// Nothing in the frames of an `f` that ends so is dropped: it owns nothing, and
    /// reads memory of the program's.
    pub(crate) fn attempt<R, F: FnOnce() -> R>(f: F) -> Option<R> {
        struct Work<F, R> {
            f: Option<F>,
            result: Option<R>,
        }
        extern "system" fn run<F: FnOnce() -> R, R>(work: GuestPtr<Work<F, R>>) {
            // SAFETY: the `Work` of the `attempt` that waits for this call, which
            // nothing else uses until the call is over.
            let work = unsafe { &mut *(work.addr() as *mut Work<F, R>) };
            work.result = work.f.take().map(|f| f());
        }
        let mut work = Work { f: Some(f), result: None };
        let at = GuestPtr::of(&mut work);
        #[cfg(all(windows, not(target_arch = "x86")))]
        // SAFETY: the stub calls `run` with `at`, which outlives the call, and returns
        // normally or by its landing point, with the registers kept that a call keeps.
        unsafe {
            minwine_attempt(run::<F, R> as *const () as u64, at.cast());
        }
        #[cfg(all(windows, target_arch = "x86"))]
        {
            let _ = guarded_call32(ended, run::<F, R> as *const () as u64, [nt_types::narrow(at.addr())]);
        }
        #[cfg(not(windows))]
        run::<F, R>(at);
        work.result
    }

    /// The handler of the frame that [`attempt`] calls in: the call ends there.
    #[cfg(any(windows, target_arch = "x86"))]
    #[cfg_attr(not(windows), allow(dead_code))]
    extern "system" fn ended(record: Ptr, frame: Ptr, context: Ptr, _dispatcher: Ptr) -> u32 {
        let r = GuestPtr::<ExceptionRecord>::new(nt_types::wide(record));
        if guest_common::field!(r, ExceptionRecord.exception_flags).read() & ExceptionRecord::UNWIND != 0 {
            return disposition::CONTINUE_SEARCH;
        }
        #[cfg(target_arch = "x86")]
        {
            let _ = context;
            rtl_unwind32(frame);
            guarded_caught32(nt_types::wide(frame), 0)
        }
        #[cfg(not(target_arch = "x86"))]
        {
            #[cfg(windows)]
            let landing = minwine_attempt_ended as *const () as u64;
            #[cfg(not(windows))]
            let landing = 0;
            crate::except::RtlUnwindEx(frame, landing, record, 0, context, 0);
            disposition::CONTINUE_SEARCH
        }
    }

    // void minwine_attempt(f, work): f(work), under a frame whose handler is `ended`.
    #[cfg(all(windows, not(target_arch = "x86")))]
    core::arch::global_asm!(
        r#"
    .text
    .globl minwine_attempt, minwine_attempt_ended
    .def minwine_attempt; .scl 2; .type 32; .endef
    .p2align 4
minwine_attempt:
    .seh_proc minwine_attempt
    .seh_handler {ended}, @except
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    mov rax, rcx
    mov rcx, rdx
    call rax
    // Not an epilogue at the return address: the frame's handler is found only for a
    // PC in the body.
    nop
minwine_attempt_ended:
    add rsp, 0x28
    ret
    .seh_endproc
"#,
        ended = sym ended,
    );

    #[cfg(all(windows, not(target_arch = "x86")))]
    unsafe extern "system" {
        fn minwine_attempt(f: u64, work: GuestPtr<u8>);
        fn minwine_attempt_ended();
    }
}

/// The x64-only half: the exception assembly (D1127; x86 has its own, D1131).
#[cfg(not(target_arch = "x86"))]
mod x64 {
    use super::*;
    use rtl::unwind::Context;

    unsafe extern "system" {
        fn RtlCaptureContext(context: *mut Context);
        fn minwine_load_context(context: *const Context) -> !;
        fn minwine_execute_handler_for_exception(record: u64, frame: u64, context: u64, dc: u64, handler: u64) -> u32;
        fn minwine_execute_handler_for_unwind(record: u64, frame: u64, context: u64, dc: u64, handler: u64) -> u32;
        fn minwine_copy_mapped_done();
        fn minwine_tls_callback_done();
        fn minwine_call_tls_callback(callback: unsafe extern "system" fn(), dll: u64, reason: u32, reserved: u64);
        fn DbgBreakPoint();
        fn minwine_consolidate(target: *const Context, record: u64, callback: u64) -> u64;
        fn minwine_call_user_apc(routine: u64, argument1: u64, argument2: u64, argument3: u64);
        fn minwine_instrumentation_return(status: u32, callback: u64) -> u32;
        fn DbgUiRemoteBreakin(context: u64) -> !;
        fn RtlUserThreadStart(start: u64, parameter: u64) -> !;
    }

    /// Return `status` from a system call through the process's
    /// instrumentation callback (icb.rs, D990): the callback runs with R10 the
    /// address it goes on at, and gives back the status it found in RAX.
    pub fn instrumentation_return(status: u32, callback: u64) -> u32 {
        // SAFETY: `minwine_instrumentation_return` jumps to `callback` with EAX
        // the status, RSP at its own return address and R10 the `ret` the
        // callback jumps back to; a callback that keeps RSP and RAX, as Windows
        // requires of one, returns the status here. The callback is guest code
        // the program installed with `NtSetInformationProcess`, run under the
        // guest-pointer contract.
        unsafe { minwine_instrumentation_return(status, callback) }
    }

    /// Call a user APC's `ApcRoutine(ApcArgument1, ApcArgument2, ApcArgument3)`
    /// in the APC dispatch frame (stubs.rs, D249, D251), whose unwind handler
    /// delivers the APCs still queued when an unwind leaves the routine.
    pub fn call_user_apc(routine: u64, argument1: u64, argument2: u64, argument3: u64) {
        // SAFETY: `minwine_call_user_apc` calls `routine` with the Win64
        // convention and the three arguments, and restores RSP before it
        // returns. The routine is guest code the guest queued, called under the
        // guest-pointer contract, as `call3` calls it.
        unsafe { minwine_call_user_apc(routine, argument1, argument2, argument3) }
    }

    /// Call a `STATUS_UNWIND_CONSOLIDATE` callback in a frame whose unwind
    /// information restores `target` (except.rs, D168); returns where to
    /// continue.
    pub fn consolidate(target: &Context, record: u64, callback: u64) -> u64 {
        // SAFETY: `minwine_consolidate` copies the CONTEXT at a 16-byte
        // aligned address and calls `callback(record)` with the Win64
        // convention, restoring every register it changes. The callback is
        // guest code named by the record, called under the guest-pointer
        // contract, as Windows' RtlRestoreContext does.
        unsafe { minwine_consolidate(target, record, callback) }
    }

    /// `DbgUiRemoteBreakin`'s address (except.rs), a thread start routine.
    pub fn dbg_ui_remote_breakin() -> u64 {
        DbgUiRemoteBreakin as unsafe extern "system" fn(u64) -> ! as usize as u64
    }

    /// `RtlUserThreadStart`'s address (thread.rs), where a new thread starts.
    pub fn rtl_user_thread_start() -> u64 {
        RtlUserThreadStart as unsafe extern "system" fn(u64, u64) -> ! as usize as u64
    }

    /// Where `RtlCopyMappedMemory` returns its status (except.rs).
    pub fn copy_mapped_done() -> u64 {
        minwine_copy_mapped_done as unsafe extern "system" fn() as usize as u64
    }

    /// Where `minwine_call_tls_callback` resumes after an exception ended the
    /// callback (except.rs, D981).
    pub fn tls_callback_done() -> u64 {
        minwine_tls_callback_done as unsafe extern "system" fn() as usize as u64
    }

    /// `DbgBreakPoint()`, whose exception ends here if nothing deals with it
    /// (D1326): in the frame of a TLS callback, whose handler does that.
    pub fn guarded_break() {
        // SAFETY: `minwine_call_tls_callback` calls the function, which takes
        // no arguments, with the Win64 convention, and returns; an exception
        // it raises and nothing handles is unwound to the frame.
        unsafe { minwine_call_tls_callback(DbgBreakPoint, 0, 0, 0) }
    }

    /// Is `address` [`guarded_break`]'s breakpoint?
    pub fn is_guarded_break(address: u64) -> bool {
        address == DbgBreakPoint as *const () as usize as u64
    }

    /// The caller's context (D1326). Always inlined, so that it is that of the
    /// function that calls this.
    #[inline(always)]
    pub fn here() -> Context {
        let mut c = Context::default();
        capture_context(&mut c);
        c
    }

    /// Where `c` is.
    pub fn pc_of(c: &Context) -> u64 {
        c.rip
    }

    /// Capture the caller's registers into `c`, as of the return from the
    /// capture: RIP is a return address in the caller. Always inlined, so the
    /// caller is the function that calls this.
    #[inline(always)]
    pub fn capture_context(c: &mut Context) {
        // SAFETY: `RtlCaptureContext` (except.rs) writes a whole CONTEXT to a
        // 16-byte aligned buffer, which `Context` is, and changes no register
        // the Win64 convention keeps.
        unsafe { RtlCaptureContext(c) }
    }

    /// Load every register from `c` and continue there (`iretq`).
    pub fn load_context(c: &Context) -> ! {
        // SAFETY: `minwine_load_context` reads the CONTEXT at a 16-byte aligned
        // address and never returns. Where it continues is guest-controlled, as
        // `NtContinue` is on Windows: the guest-pointer contract.
        unsafe { minwine_load_context(c) }
    }

    /// Call a language handler through `RtlpExecuteHandlerForException` or
    /// `...ForUnwind`, whose frames mark a nested exception or a collided
    /// unwind (D77).
    pub fn execute_handler(unwinding: bool, record: u64, frame: u64, context: u64, dc: u64, handler: u64) -> u32 {
        // SAFETY: both stubs call `handler` with the Win64 convention and the
        // four arguments; the handler is guest code the image's unwind data
        // names, called under the guest-pointer contract.
        unsafe {
            if unwinding {
                minwine_execute_handler_for_unwind(record, frame, context, dc, handler)
            } else {
                minwine_execute_handler_for_exception(record, frame, context, dc, handler)
            }
        }
    }

    /// The `CONTEXT` at `addr`, copied (its 0x4D0 bytes).
    pub fn read_context(addr: u64) -> Context {
        GuestPtr::<Context>::new(addr).read()
    }

    /// Write `c` to the `CONTEXT` at `addr` (its 0x4D0 bytes).
    pub fn write_context(addr: u64, c: &Context) {
        GuestPtr::<Context>::new(addr).write(*c)
    }
}

/// The x86 half: calls into the 32-bit exception assembly (except32.rs,
/// D1131).
#[cfg(target_arch = "x86")]
mod x86 {
    use nt_types::abi::Context32;

    unsafe extern "C" {
        fn minwine_call_handler32(record: u32, frame: u32, context: u32, dc: u32, handler: u32, guard: u32) -> u32;
        fn minwine_load_context32(context: u32) -> !;
        fn minwine_call_user_apc32(routine: u32, argument1: u32, argument2: u32, argument3: u32);
        fn minwine_instrumentation_return(status: u32, callback: u32) -> u32;
        fn minwine_guarded_break32();
    }
    unsafe extern "system" {
        fn RtlRaiseException(record: u32);
        fn RtlCaptureContext(context: *mut Context32);
        fn RtlUnwind(target: u32, target_ip: u32, record: u32, value: u32);
        fn DbgUiRemoteBreakin(context: u32) -> !;
    }

    /// Return `status` from a system call through the process's
    /// instrumentation callback (icb.rs, D1192), which runs with ECX the
    /// address it goes on at and gives back the status it found in EAX.
    pub fn instrumentation_return(status: u32, callback: u64) -> u32 {
        // SAFETY: the assembly jumps to `callback` with EAX the status, ESP at
        // its own return address and ECX the `ret` the callback jumps back to;
        // a callback that keeps ESP, EAX and the registers cdecl keeps, as
        // Windows requires of one, returns the status here. It is guest code
        // the program installed, run under the guest-pointer contract.
        unsafe { minwine_instrumentation_return(status, callback as u32) }
    }

    /// `DbgUiRemoteBreakin`'s address (except32.rs), a thread start routine.
    pub fn dbg_ui_remote_breakin() -> u64 {
        DbgUiRemoteBreakin as unsafe extern "system" fn(u32) -> ! as usize as u64
    }

    /// Call an x86 exception handler, `handler(record, frame, context, dc)`,
    /// behind a registration whose handler is `guard` (D1131).
    pub fn call_handler32(record: u32, frame: u32, context: u32, dc: u32, handler: u32, guard: u32) -> u32 {
        // SAFETY: the assembly calls `handler` with the four arguments and
        // takes ESP back from EBP, so either calling convention returns; it
        // restores `fs:[0]` and the registers cdecl keeps. The handler is
        // guest code the registration chain names, called under the
        // guest-pointer contract, as Windows calls it.
        unsafe { minwine_call_handler32(record, frame, context, dc, handler, guard) }
    }

    /// Call a user APC's `ApcRoutine(ApcArgument1, ApcArgument2, ApcArgument3)`
    /// in the APC dispatch frame (except32.rs, D1143). The record's words hold
    /// 32-bit values; a status block's address has the mark the host knows it
    /// by above them (`nt_abi::iosb32`).
    pub fn call_user_apc(routine: u64, argument1: u64, argument2: u64, argument3: u64) {
        // SAFETY: the assembly calls `routine` with the three arguments,
        // takes ESP back from EBP and restores `fs:[0]` and the registers
        // cdecl keeps. The routine is guest code the guest queued, called
        // under the guest-pointer contract.
        unsafe { minwine_call_user_apc32(routine as u32, argument1 as u32, argument2 as u32, argument3 as u32) }
    }

    /// `DbgBreakPoint()`, whose exception ends here if nothing deals with it
    /// (D1326).
    pub fn guarded_break() {
        // SAFETY: the assembly keeps the registers cdecl keeps, puts its
        // registration on the stack and takes it off, and returns.
        unsafe { minwine_guarded_break32() }
    }

    /// The caller's context (D1326). Always inlined, so that it is that of the
    /// function that calls this.
    #[inline(always)]
    pub fn here() -> Context32 {
        let mut c = Context32::default();
        // SAFETY: the export writes one CONTEXT to its argument, which `c`
        // is, and changes no register stdcall keeps.
        unsafe { RtlCaptureContext(&mut c) };
        c
    }

    /// Where `c` is.
    pub fn pc_of(c: &Context32) -> u32 {
        c.eip
    }

    /// Load the integer and control registers of the x86 `CONTEXT` at
    /// `context` and continue there (`iretd`).
    pub fn load_context32(context: u64) -> ! {
        // SAFETY: the assembly reads the CONTEXT and never returns. Where it
        // continues is guest-controlled, as `NtContinue` is on Windows: the
        // guest-pointer contract.
        unsafe { minwine_load_context32(context as u32) }
    }

    /// `RtlUnwind(target, NULL, NULL, 0)` through the export, which continues
    /// at this caller: every frame inside `target` unwound, and `target` at
    /// the head of the chain (D1150).
    pub fn rtl_unwind32(target: u32) {
        // SAFETY: the export takes four stdcall arguments and comes back as a
        // call does, its registers restored; the handlers it calls are guest
        // code under the guest-pointer contract.
        unsafe { RtlUnwind(target, 0, 0, 0) }
    }

    /// `RtlRaiseException(record)` through the export, which captures this
    /// caller's context and returns if a handler continues execution.
    pub fn raise_exception32(record: u32) {
        // SAFETY: the export takes one stdcall argument, the record's
        // address, which the caller owns; it returns as a call when a
        // handler continues execution, its registers restored.
        unsafe { RtlRaiseException(record) }
    }
}

/// A variadic export of `$fixed` arguments and `...` (D984, D1271): stable
/// Rust cannot define a C-variadic function, so the export is this thunk,
/// as msvcrt's (D103). `$target` takes the fixed arguments and then the
/// address of the first variable one, a `va_list`.
///
/// x64: the four registers go to the caller's home slots, which makes the
/// arguments one run of 8-byte slots (Win64 passes every variadic argument
/// in one); `$slot` is the first variable one, past 56 bytes of ours, the
/// return address and the fixed ones. The stack stays 16-byte aligned at
/// the call. x86 (cdecl, D1150): the arguments are on the stack already;
/// the fixed ones, the last at `$last` with one word pushed, again, then
/// the address. rustc exports only Rust items, so the `.drectve` section
/// exports the thunk (D12).
macro_rules! variadic {
    ($name:literal, 1, $target:path) => {
        variadic!(@ $name, $target, "72", "    mov rdx, rax\n", "8",
            "    push dword ptr [esp + 8]\n");
    };
    ($name:literal, 2, $target:path) => {
        variadic!(@ $name, $target, "80", "    mov r8, rax\n", "12",
            "    push dword ptr [esp + 12]\n    push dword ptr [esp + 12]\n");
    };
    ($name:literal, 3, $target:path) => {
        variadic!(@ $name, $target, "88", "    mov r9, rax\n", "16",
            "    push dword ptr [esp + 16]\n    push dword ptr [esp + 16]\n    push dword ptr [esp + 16]\n");
    };
    ($name:literal, 4, $target:path) => {
        variadic!(@ $name, $target, "96", "    mov [rsp + 32], rax\n", "20",
            "    push dword ptr [esp + 20]\n    push dword ptr [esp + 20]\n    push dword ptr [esp + 20]\n    push dword ptr [esp + 20]\n");
    };
    (@ $name:literal, $target:path, $slot:literal, $pass:literal, $last:literal, $again:literal) => {
        #[cfg(all(windows, target_arch = "x86_64"))]
        core::arch::global_asm!(
            concat!(
                "    .text\n",
                "    .globl ", $name, "\n",
                "    .def ", $name, "; .scl 2; .type 32; .endef\n",
                "    .p2align 4\n",
                $name, ":\n",
                "    .seh_proc ", $name, "\n",
                "    mov [rsp + 8], rcx\n",
                "    mov [rsp + 16], rdx\n",
                "    mov [rsp + 24], r8\n",
                "    mov [rsp + 32], r9\n",
                "    sub rsp, 56\n",
                "    .seh_stackalloc 56\n",
                "    .seh_endprologue\n",
                "    lea rax, [rsp + ", $slot, "]\n",
                $pass,
                "    call {target}\n",
                "    add rsp, 56\n",
                "    ret\n",
                "    .seh_endproc\n",
                "    .section .drectve,\"yni\"\n",
                "    .ascii \" -export:", $name, "\"\n",
                "    .text\n",
            ),
            target = sym $target,
        );
        #[cfg(all(windows, target_arch = "x86"))]
        core::arch::global_asm!(
            concat!(
                "    .text\n",
                "    .globl _", $name, "\n",
                "    .def _", $name, "; .scl 2; .type 32; .endef\n",
                "    .p2align 4\n",
                "_", $name, ":\n",
                "    lea eax, [esp + ", $last, "]\n",
                "    push eax\n",
                $again,
                "    call {target}\n",
                "    add esp, ", $last, "\n",
                "    ret\n",
                "    .section .drectve,\"yni\"\n",
                "    .ascii \" -export:", $name, "\"\n",
                "    .text\n",
            ),
            target = sym $target,
        );
    };
}

variadic!("sprintf", 2, crate::crtfmt::vsprintf);
variadic!("swprintf", 2, crate::crtfmt::_vswprintf);
variadic!("_swprintf", 2, crate::crtfmt::_vswprintf);
variadic!("sscanf", 2, crate::crtfmt::sscanf_va);
variadic!("sscanf_s", 2, crate::crtfmt::sscanf_s_va);
variadic!("swscanf_s", 2, crate::crtfmt::swscanf_s_va);
variadic!("_snprintf", 3, crate::crtfmt::_vsnprintf);
variadic!("_snwprintf", 3, crate::crtfmt::_vsnwprintf);
variadic!("sprintf_s", 3, crate::crtfmt::vsprintf_s);
variadic!("swprintf_s", 3, crate::crtfmt::vswprintf_s);
variadic!("_snscanf_s", 3, crate::crtfmt::snscanf_s_va);
variadic!("_snwscanf_s", 3, crate::crtfmt::snwscanf_s_va);
variadic!("_snprintf_s", 4, crate::crtfmt::_vsnprintf_s);
variadic!("_snwprintf_s", 4, crate::crtfmt::_vsnwprintf_s);
variadic!("DbgPrint", 1, crate::dbgprint::dbg_print);
variadic!("DbgPrintReturnControlC", 1, crate::dbgprint::dbg_print_control_c);
variadic!("DbgPrintEx", 3, crate::dbgprint::dbg_print_ex);

// `int memcmp(const void *, const void *, size_t)`: guest-common's symbol,
// which returns the difference of the bytes, and of that the sign alone, as
// Windows' two ntdlls do (run r1, D1400). A thunk because Rust's own calls are
// to the symbol `memcmp`.
#[cfg(all(windows, target_arch = "x86_64"))]
core::arch::global_asm!(
    "    .text",
    "    .globl nt_memcmp",
    "    .def nt_memcmp; .scl 2; .type 32; .endef",
    "    .p2align 4",
    "nt_memcmp:",
    "    .seh_proc nt_memcmp",
    "    sub rsp, 40",
    "    .seh_stackalloc 40",
    "    .seh_endprologue",
    "    call memcmp",
    "    mov ecx, eax",
    "    neg ecx",
    "    sar eax, 31",
    "    shr ecx, 31",
    "    or eax, ecx",
    "    add rsp, 40",
    "    ret",
    "    .seh_endproc",
    "    .section .drectve,\"yni\"",
    "    .ascii \" -export:memcmp=nt_memcmp\"",
    "    .text",
);
#[cfg(all(windows, target_arch = "x86"))]
core::arch::global_asm!(
    "    .text",
    "    .globl _nt_memcmp",
    "    .def _nt_memcmp; .scl 2; .type 32; .endef",
    "    .p2align 4",
    "_nt_memcmp:",
    "    push dword ptr [esp + 12]",
    "    push dword ptr [esp + 12]",
    "    push dword ptr [esp + 12]",
    "    call _memcmp",
    "    add esp, 12",
    "    mov ecx, eax",
    "    neg ecx",
    "    sar eax, 31",
    "    shr ecx, 31",
    "    or eax, ecx",
    "    ret",
    "    .section .drectve,\"yni\"",
    "    .ascii \" -export:memcmp=nt_memcmp\"",
    "    .text",
);

// `NTSTATUS RtlInitializeSidEx(PSID, PSID_IDENTIFIER_AUTHORITY, UCHAR, ...)`
// (D1273), a thunk as `_snwprintf_s`'s: the first variadic argument is in R9
// on x64, stored to its home slot (32 above the return address's own place)
// so that they are all in memory, and the address of that slot is the fourth
// argument.
#[cfg(all(windows, target_arch = "x86_64"))]
core::arch::global_asm!(
    "    .text",
    "    .globl RtlInitializeSidEx",
    "    .def RtlInitializeSidEx; .scl 2; .type 32; .endef",
    "    .p2align 4",
    "RtlInitializeSidEx:",
    "    .seh_proc RtlInitializeSidEx",
    "    sub rsp, 40",
    "    .seh_stackalloc 40",
    "    .seh_endprologue",
    // 40 bytes of ours, the return address, the three home slots before it.
    "    mov [rsp + 72], r9",
    "    lea r9, [rsp + 72]",
    "    call {target}",
    "    add rsp, 40",
    "    ret",
    "    .seh_endproc",
    "    .section .drectve,\"yni\"",
    "    .ascii \" -export:RtlInitializeSidEx\"",
    "    .text",
    target = sym crate::sid::initialize_sid_va,
);

// The same on x86 (cdecl): the three fixed arguments again, then the address
// of the fourth slot. The SDK's import library calls it `@0`, which pops as
// little as cdecl does (D1127).
#[cfg(all(windows, target_arch = "x86"))]
core::arch::global_asm!(
    "    .text",
    "    .globl _RtlInitializeSidEx@0",
    "    .def _RtlInitializeSidEx@0; .scl 2; .type 32; .endef",
    "    .p2align 4",
    "_RtlInitializeSidEx@0:",
    "    lea eax, [esp + 16]",
    "    push eax",
    "    push dword ptr [esp + 16]",
    "    push dword ptr [esp + 16]",
    "    push dword ptr [esp + 16]",
    "    call {target}",
    "    add esp, 16",
    "    ret",
    "    .section .drectve,\"yni\"",
    "    .ascii \" -export:RtlInitializeSidEx=RtlInitializeSidEx@0\"",
    "    .text",
    target = sym crate::sid::initialize_sid_va,
);

/// `STATUS_BREAKPOINT` in the calling thread.
pub(crate) fn breakpoint() {
    // SAFETY: `int3` raises an exception and touches neither registers nor
    // memory.
    unsafe { core::arch::asm!("int3", options(nostack)) }
}

/// `__fastfail(code)`: the process ends with `STATUS_STACK_BUFFER_OVERRUN`.
pub(crate) fn fast_fail(code: u32) -> ! {
    // SAFETY: `int 0x29` raises the fast-fail exception, which the runtime
    // turns into process termination; it never returns.
    unsafe { core::arch::asm!("int 0x29", in("ecx") code, options(noreturn, nostack)) }
}
