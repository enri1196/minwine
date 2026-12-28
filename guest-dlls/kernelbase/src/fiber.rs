//! Fibers (M11, D795): `ConvertThreadToFiber(Ex)`, `CreateFiber(Ex)`,
//! `SwitchToFiber`, `DeleteFiber`, `ConvertFiberToThread` and
//! `IsThreadAFiber`. `GetCurrentFiber` and `GetFiberData` are `winnt.h`
//! inlines, not exports: they read the TEB's `NT_TIB.FiberData`
//! (`gs:[0x20]`), which holds the running fiber's address, and the fiber's
//! first pointer, its parameter.
//!
//! What each part rests on. Native run 48656215886 (D799) observed four
//! values: `ERROR_ALREADY_FIBER`, `ERROR_ALREADY_THREAD`, exit code 1
//! when the running fiber deletes itself, and exit code 0 when a fiber's
//! function returns (`RtlUserFiberStart`); they are named below as they
//! were inferred before the run:
//!
//! - Documented (Learn, "Fibers" and each function's page): a fiber's
//!   state is its stack, the registers a call preserves and its fiber
//!   data; switching fibers switches FLS; `FlsCallback` runs when a fiber
//!   is deleted; a fiber whose function returns ends its thread; a fiber
//!   that deletes itself ends its thread through `ExitThread`;
//!   `ConvertFiberToThread` frees what `ConvertThreadToFiber` allocated;
//!   zero stack sizes take the executable's defaults, and the sizes round
//!   as "Thread Stack Size" says (`rtl::fiber`).
//! - Inferred (phnt's TEB and the error names; not observed): what a
//!   switch also swaps in the TEB besides `FiberData` (`StackBase`,
//!   `StackLimit`, `DeallocationStack`, `FlsData`,
//!   `GuaranteedStackBytes`); `SameTebFlags.HasFiberData`, which
//!   `IsThreadAFiber` answers from; `ERROR_ALREADY_FIBER` (1280) for a
//!   second `ConvertThreadToFiber` and `ERROR_ALREADY_THREAD` (1281) for
//!   `ConvertFiberToThread` on a thread that is no fiber; 87 for an
//!   unknown flag; exit code 1 when the running fiber deletes itself; a
//!   new fiber's MXCSR 0x1F80 and x87 control word 0x27F (the process
//!   start values the x64 conventions document).
//! - Floating point: Learn says that without `FIBER_FLAG_FLOAT_SWITCH`
//!   the floating-point state "on x86 systems" is not switched, and says
//!   nothing of x64. The x64 calling convention keeps MXCSR's control bits
//!   and the x87 control word across a call, so minwine saves and loads
//!   MXCSR and the control word on every switch, flag or not (inferred);
//!   the flag is kept on the fiber.
//! - Minwine's own: the fiber block past its first pointer ([`Fiber`]),
//!   and `RtlUserFiberStart`'s entry registers (ntdll `thread.rs`).
//!
//! On x64 there is no per-fiber exception list: exception dispatch walks
//! the unwind tables of the stack the TEB's `StackBase`/`StackLimit`
//! bound, which the switch updates (`NT_TIB.ExceptionList` stays unused).
//! The thread's activation-context stack is not switched (Windows keeps
//! one per fiber, inferred from phnt's `FIBER`): every fiber of a thread
//! shares it.

#[cfg(all(windows, not(target_arch = "x86")))] // the switch's `global_asm!`, Windows-only
use core::mem::offset_of;
use core::mem::size_of;

use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::{Peb, Teb};
use pe_core::image::ImageDosHeader;
#[cfg(target_arch = "x86")]
use pe_core::image::ImageNtHeaders32 as ImageNtHeaders;
#[cfg(not(target_arch = "x86"))]
use pe_core::image::ImageNtHeaders64 as ImageNtHeaders;

use crate::base::{self, FALSE, TRUE, err};
use crate::imports::{self, HeapBlock};
use crate::memory::Stack;
use nt_types::Ptr;

/// `FIBER_FLAG_FLOAT_SWITCH`: the only flag (Learn).
const FIBER_FLAG_FLOAT_SWITCH: u32 = 1;
/// `ERROR_ALREADY_FIBER`, `ERROR_ALREADY_THREAD` (winerror.h).
const ERROR_ALREADY_FIBER: u32 = 1280;
const ERROR_ALREADY_THREAD: u32 = 1281;
/// The exit code of a thread whose running fiber deletes itself: not
/// documented (inferred).
const DELETED_SELF_EXIT_CODE: u32 = 1;
/// A new fiber's MXCSR and x87 control word (inferred).
const INITIAL_MXCSR: u32 = 0x1F80;
const INITIAL_FPCW: u16 = 0x27F;
/// `RtlProcessFlsData`'s flags: run the callbacks, free the array.
const FLS_RUN_CALLBACKS_AND_FREE: u32 = 1 | 2;

/// [`Fiber::kind`]: the thread's own fiber, on the thread's stack, which
/// the runtime frees when the thread ends.
const KIND_CONVERTED: u32 = 1;
/// [`Fiber::kind`]: a fiber `CreateFiberEx` made, with its own stack.
const KIND_CREATED: u32 = 2;

nt_types::abi_struct! {
    #[layout(size = 0x100, no_padding)]
    /// The registers a switch keeps (`minwine_fiber_switch`): what the
    /// Win64 convention preserves across a call, the address to continue
    /// at, MXCSR and the x87 control word.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct FiberContext {
        rip: u64 = 0x00,
        rsp: u64 = 0x08,
        rbx: u64 = 0x10,
        rbp: u64 = 0x18,
        rsi: u64 = 0x20,
        rdi: u64 = 0x28,
        r12: u64 = 0x30,
        r13: u64 = 0x38,
        r14: u64 = 0x40,
        r15: u64 = 0x48,
        mxcsr: u32 = 0x50,
        fpcw: u16 = 0x54,
        _pad0: u16 = 0x56,
        _pad1: u64 = 0x58,
        /// XMM6 to XMM15, 16 bytes each.
        xmm: [u64; 20] = 0x60,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x140, no_padding)]
    /// A fiber: a process-heap block whose address `CreateFiberEx` and
    /// `ConvertThreadToFiberEx` return. Only the first pointer is the
    /// program's to read (`GetFiberData`); the rest is minwine's layout.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Fiber {
        /// The parameter: what `GetFiberData` reads.
        fiber_data: u64 = 0x00,
        /// The TEB fields a switch saves and loads.
        stack_base: u64 = 0x08,
        stack_limit: u64 = 0x10,
        deallocation_stack: u64 = 0x18,
        fls_data: u64 = 0x20,
        guaranteed_stack_bytes: u32 = 0x28,
        /// `FIBER_FLAG_FLOAT_SWITCH` or 0.
        flags: u32 = 0x2C,
        /// [`KIND_CONVERTED`] or [`KIND_CREATED`].
        kind: u32 = 0x30,
        _pad0: u32 = 0x34,
        /// x86's `NT_TIB.ExceptionList` (`fs:[0]`), which is per fiber
        /// there (D1131); unused on x64.
        exception_list: u64 = 0x38,
        context: FiberContext = 0x40,
    }
}

// `minwine_fiber_switch(FiberContext *save, const FiberContext *load)`:
// save the caller's nonvolatile registers, its return address and RSP as
// of the return, MXCSR and the x87 control word at `save`; load those at
// `load` and jump to its RIP. A leaf until it loads RSP; nothing unwinds
// through it (each stack's walk ends at its own frames).
#[cfg(all(windows, not(target_arch = "x86")))]
core::arch::global_asm!(
    r#"
    .text
    .globl minwine_fiber_switch
    .def minwine_fiber_switch; .scl 2; .type 32; .endef
    .p2align 4
minwine_fiber_switch:
    .seh_proc minwine_fiber_switch
    .seh_endprologue
    mov [rcx + {rbx}], rbx
    mov [rcx + {rbp}], rbp
    mov [rcx + {rsi}], rsi
    mov [rcx + {rdi}], rdi
    mov [rcx + {r12}], r12
    mov [rcx + {r13}], r13
    mov [rcx + {r14}], r14
    mov [rcx + {r15}], r15
    mov rax, [rsp]
    mov [rcx + {rip}], rax
    lea rax, [rsp + 8]
    mov [rcx + {rsp}], rax
    movups [rcx + {xmm} + 0x00], xmm6
    movups [rcx + {xmm} + 0x10], xmm7
    movups [rcx + {xmm} + 0x20], xmm8
    movups [rcx + {xmm} + 0x30], xmm9
    movups [rcx + {xmm} + 0x40], xmm10
    movups [rcx + {xmm} + 0x50], xmm11
    movups [rcx + {xmm} + 0x60], xmm12
    movups [rcx + {xmm} + 0x70], xmm13
    movups [rcx + {xmm} + 0x80], xmm14
    movups [rcx + {xmm} + 0x90], xmm15
    stmxcsr dword ptr [rcx + {mxcsr}]
    fnstcw word ptr [rcx + {fpcw}]

    ldmxcsr dword ptr [rdx + {mxcsr}]
    fldcw word ptr [rdx + {fpcw}]
    movups xmm6, [rdx + {xmm} + 0x00]
    movups xmm7, [rdx + {xmm} + 0x10]
    movups xmm8, [rdx + {xmm} + 0x20]
    movups xmm9, [rdx + {xmm} + 0x30]
    movups xmm10, [rdx + {xmm} + 0x40]
    movups xmm11, [rdx + {xmm} + 0x50]
    movups xmm12, [rdx + {xmm} + 0x60]
    movups xmm13, [rdx + {xmm} + 0x70]
    movups xmm14, [rdx + {xmm} + 0x80]
    movups xmm15, [rdx + {xmm} + 0x90]
    mov rbx, [rdx + {rbx}]
    mov rbp, [rdx + {rbp}]
    mov rsi, [rdx + {rsi}]
    mov rdi, [rdx + {rdi}]
    mov r12, [rdx + {r12}]
    mov r13, [rdx + {r13}]
    mov r14, [rdx + {r14}]
    mov r15, [rdx + {r15}]
    mov rsp, [rdx + {rsp}]
    jmp qword ptr [rdx + {rip}]
    .seh_endproc
"#,
    rip = const offset_of!(FiberContext, rip),
    rsp = const offset_of!(FiberContext, rsp),
    rbx = const offset_of!(FiberContext, rbx),
    rbp = const offset_of!(FiberContext, rbp),
    rsi = const offset_of!(FiberContext, rsi),
    rdi = const offset_of!(FiberContext, rdi),
    r12 = const offset_of!(FiberContext, r12),
    r13 = const offset_of!(FiberContext, r13),
    r14 = const offset_of!(FiberContext, r14),
    r15 = const offset_of!(FiberContext, r15),
    mxcsr = const offset_of!(FiberContext, mxcsr),
    fpcw = const offset_of!(FiberContext, fpcw),
    xmm = const offset_of!(FiberContext, xmm),
);

// The x86 switch (D1131): the same `FiberContext`, its `rip` to `rdi` slots
// holding EIP, ESP, EBX, EBP, ESI and EDI (what the x86 conventions keep
// across a call), MXCSR and the x87 control word. `minwine_fiber_switch`
// is `stdcall`, so the saved ESP is past its two arguments.
#[cfg(all(windows, target_arch = "x86"))]
core::arch::global_asm!(
    r#"
    .text
    .globl _minwine_fiber_switch@8
    .p2align 4
_minwine_fiber_switch@8:
    mov ecx, [esp + 4]
    mov edx, [esp + 8]
    mov [ecx + {rbx}], ebx
    mov [ecx + {rbp}], ebp
    mov [ecx + {rsi}], esi
    mov [ecx + {rdi}], edi
    mov eax, [esp]
    mov [ecx + {rip}], eax
    lea eax, [esp + 12]
    mov [ecx + {rsp}], eax
    stmxcsr dword ptr [ecx + {mxcsr}]
    fnstcw word ptr [ecx + {fpcw}]

    ldmxcsr dword ptr [edx + {mxcsr}]
    fldcw word ptr [edx + {fpcw}]
    mov ebx, [edx + {rbx}]
    mov ebp, [edx + {rbp}]
    mov esi, [edx + {rsi}]
    mov edi, [edx + {rdi}]
    mov esp, [edx + {rsp}]
    jmp dword ptr [edx + {rip}]
"#,
    rip = const core::mem::offset_of!(FiberContext, rip),
    rsp = const core::mem::offset_of!(FiberContext, rsp),
    rbx = const core::mem::offset_of!(FiberContext, rbx),
    rbp = const core::mem::offset_of!(FiberContext, rbp),
    rsi = const core::mem::offset_of!(FiberContext, rsi),
    rdi = const core::mem::offset_of!(FiberContext, rdi),
    mxcsr = const core::mem::offset_of!(FiberContext, mxcsr),
    fpcw = const core::mem::offset_of!(FiberContext, fpcw),
);

fn fail0(e: u32) -> u64 {
    base::set_error(e);
    0
}

fn is_fiber(t: GuestPtr<Teb>) -> bool {
    field!(t, Teb.same_teb_flags).read() & Teb::HAS_FIBER_DATA != 0
}

fn context(f: GuestPtr<Fiber>) -> GuestPtr<FiberContext> {
    field!(f, Fiber.context)
}

/// The running fiber leaves: the TEB's per-fiber fields go to it.
fn save_teb(t: GuestPtr<Teb>, f: GuestPtr<Fiber>) {
    field!(f, Fiber.stack_base).write(nt_types::wide(field!(t, Teb.stack_base).read()));
    field!(f, Fiber.stack_limit).write(nt_types::wide(field!(t, Teb.stack_limit).read()));
    field!(f, Fiber.deallocation_stack).write(nt_types::wide(field!(t, Teb.deallocation_stack).read()));
    field!(f, Fiber.fls_data).write(nt_types::wide(field!(t, Teb.fls_data).read()));
    field!(f, Fiber.guaranteed_stack_bytes).write(field!(t, Teb.guaranteed_stack_bytes).read());
    #[cfg(target_arch = "x86")]
    field!(f, Fiber.exception_list).write(u64::from(field!(t, Teb.exception_list).read()));
}

/// `f` runs next: its fields go to the TEB.
fn load_teb(t: GuestPtr<Teb>, f: GuestPtr<Fiber>) {
    field!(t, Teb.stack_base).write(nt_types::narrow(field!(f, Fiber.stack_base).read()));
    field!(t, Teb.stack_limit).write(nt_types::narrow(field!(f, Fiber.stack_limit).read()));
    field!(t, Teb.deallocation_stack).write(nt_types::narrow(field!(f, Fiber.deallocation_stack).read()));
    field!(t, Teb.fls_data).write(nt_types::narrow(field!(f, Fiber.fls_data).read()));
    field!(t, Teb.guaranteed_stack_bytes).write(field!(f, Fiber.guaranteed_stack_bytes).read());
    #[cfg(target_arch = "x86")]
    field!(t, Teb.exception_list).write(nt_types::narrow(field!(f, Fiber.exception_list).read()));
    field!(t, Teb.fiber_data).write(nt_types::narrow(f.addr()));
}

/// The executable's `SizeOfStackCommit` and `SizeOfStackReserve`.
fn image_stack_sizes() -> (u64, u64) {
    let image = field!(ptr::peb(), Peb.image_base_address).read();
    let dos = GuestPtr::<ImageDosHeader>::new(nt_types::wide(image)).read();
    if image == 0 || dos.e_magic != 0x5A4D {
        return (0, 0);
    }
    let nt = GuestPtr::<ImageNtHeaders>::new(nt_types::wide(image + nt_types::narrow(u64::from(dos.e_lfanew)))).read();
    (nt_types::wide(nt.optional_header.size_of_stack_commit), nt_types::wide(nt.optional_header.size_of_stack_reserve))
}

/// `LPVOID ConvertThreadToFiberEx(LPVOID lpParameter, DWORD dwFlags)`: the
/// thread becomes its first fiber, on its own stack, with its FLS values.
#[unsafe(no_mangle)]
pub extern "system" fn ConvertThreadToFiberEx(parameter: Ptr, flags: u32) -> u64 {
    let parameter = nt_types::wide(parameter);
    if flags & !FIBER_FLAG_FLOAT_SWITCH != 0 {
        return fail0(err::INVALID_PARAMETER);
    }
    let t = ptr::this_teb();
    if is_fiber(t) {
        return fail0(ERROR_ALREADY_FIBER);
    }
    let Some(block) = HeapBlock::new_zeroed(size_of::<Fiber>() as u64) else {
        return fail0(err::NOT_ENOUGH_MEMORY);
    };
    let f = GuestPtr::<Fiber>::new(block.addr());
    field!(f, Fiber.fiber_data).write(parameter);
    field!(f, Fiber.flags).write(flags);
    field!(f, Fiber.kind).write(KIND_CONVERTED);
    save_teb(t, f);
    field!(t, Teb.fiber_data).write(nt_types::narrow(f.addr()));
    let flags_at = field!(t, Teb.same_teb_flags);
    flags_at.write(flags_at.read() | Teb::HAS_FIBER_DATA);
    // The thread's until `ConvertFiberToThread` or `DeleteFiber`.
    block.into_raw()
}

/// `LPVOID ConvertThreadToFiber(LPVOID lpParameter)`
#[unsafe(no_mangle)]
pub extern "system" fn ConvertThreadToFiber(parameter: Ptr) -> u64 {
    let parameter = nt_types::wide(parameter);
    ConvertThreadToFiberEx(nt_types::narrow(parameter), 0)
}

/// `LPVOID CreateFiberEx(SIZE_T dwStackCommitSize, SIZE_T dwStackReserveSize, DWORD dwFlags,
/// LPFIBER_START_ROUTINE lpStartAddress, LPVOID lpParameter)`: a fiber
/// with its own stack, reserved whole and committed but for its lowest
/// page, as a thread's (no `PAGE_GUARD` growth in minwine), which starts
/// at ntdll's `RtlUserFiberStart` the first time it is switched to.
#[unsafe(no_mangle)]
pub extern "system" fn CreateFiberEx(commit: Ptr, reserve: Ptr, flags: u32, start: Ptr, parameter: Ptr) -> u64 {
    let commit = nt_types::wide(commit);
    let reserve = nt_types::wide(reserve);
    let start = nt_types::wide(start);
    let parameter = nt_types::wide(parameter);
    if flags & !FIBER_FLAG_FLOAT_SWITCH != 0 {
        return fail0(err::INVALID_PARAMETER);
    }
    let (image_commit, image_reserve) = image_stack_sizes();
    let Some(sizes) = rtl::fiber::stack_sizes(commit, reserve, image_commit, image_reserve) else {
        return fail0(err::NOT_ENOUGH_MEMORY);
    };
    let Some(block) = HeapBlock::new_zeroed(size_of::<Fiber>() as u64) else {
        return fail0(err::NOT_ENOUGH_MEMORY);
    };
    let stack = match Stack::new(sizes.reserve as usize) {
        Ok(stack) => stack,
        Err(e) => return fail0(e.0),
    };
    let top = stack.top().addr();
    let f = GuestPtr::<Fiber>::new(block.addr());
    field!(f, Fiber.fiber_data).write(parameter);
    field!(f, Fiber.stack_base).write(top);
    field!(f, Fiber.stack_limit).write(stack.limit().addr());
    field!(f, Fiber.deallocation_stack).write(stack.into_base().addr());
    field!(f, Fiber.flags).write(flags);
    field!(f, Fiber.kind).write(KIND_CREATED);
    let c = context(f);
    field!(c, FiberContext.rip).write(imports::user_fiber_start());
    // As after a call: the "return address" is the zero at the top of the
    // fresh stack, where every unwind of the fiber ends.
    field!(c, FiberContext.rsp).write(top - 8);
    // `RtlUserFiberStart`'s entry registers: R12 and R13 on x64, EBX and
    // ESI on x86, where the fiber's registration chain starts empty.
    #[cfg(not(target_arch = "x86"))]
    {
        field!(c, FiberContext.r12).write(start);
        field!(c, FiberContext.r13).write(parameter);
    }
    #[cfg(target_arch = "x86")]
    {
        field!(c, FiberContext.rbx).write(start);
        field!(c, FiberContext.rsi).write(parameter);
        field!(f, Fiber.exception_list).write(u64::from(u32::MAX));
    }
    field!(c, FiberContext.mxcsr).write(INITIAL_MXCSR);
    field!(c, FiberContext.fpcw).write(INITIAL_FPCW);
    // The caller's until `DeleteFiber`.
    block.into_raw()
}

/// `LPVOID CreateFiber(SIZE_T dwStackSize, LPFIBER_START_ROUTINE lpStartAddress, LPVOID lpParameter)`:
/// `dwStackSize` is the commit size (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CreateFiber(stack: Ptr, start: Ptr, parameter: Ptr) -> u64 {
    let stack = nt_types::wide(stack);
    let start = nt_types::wide(start);
    let parameter = nt_types::wide(parameter);
    CreateFiberEx(nt_types::narrow(stack), 0, 0, nt_types::narrow(start), nt_types::narrow(parameter))
}

/// `void SwitchToFiber(LPVOID lpFiber)`: the running fiber's registers and
/// TEB fields are saved in it, `lpFiber`'s loaded; returns when a switch
/// comes back to the caller's fiber. As on Windows nothing is checked: a
/// thread that is no fiber, or a bad address, faults.
#[unsafe(no_mangle)]
pub extern "system" fn SwitchToFiber(fiber: Ptr) {
    let fiber = nt_types::wide(fiber);
    let t = ptr::this_teb();
    let from = GuestPtr::<Fiber>::new(nt_types::wide(field!(t, Teb.fiber_data).read()));
    let to = GuestPtr::<Fiber>::new(fiber);
    save_teb(t, from);
    load_teb(t, to);
    imports::fiber_switch(context(from).addr(), context(to).addr());
}

/// `void DeleteFiber(LPVOID lpFiber)`: the running fiber ends its thread
/// through `ExitThread` (Learn); another one's FLS callbacks run and its
/// values, stack and block are freed. The stack of a thread's own fiber
/// is the thread's, which the runtime frees when the thread ends, so it
/// stays.
#[unsafe(no_mangle)]
pub extern "system" fn DeleteFiber(fiber: Ptr) {
    let fiber = nt_types::wide(fiber);
    let t = ptr::this_teb();
    if fiber == nt_types::wide(field!(t, Teb.fiber_data).read()) {
        crate::thread::exit_thread(DELETED_SELF_EXIT_CODE);
    }
    let f = GuestPtr::<Fiber>::new(fiber);
    let fls = field!(f, Fiber.fls_data).read();
    if fls != 0 {
        imports::RtlProcessFlsData(fls, FLS_RUN_CALLBACKS_AND_FREE);
    }
    if field!(f, Fiber.kind).read() == KIND_CREATED {
        drop(Stack::from_base(GuestPtr::new(field!(f, Fiber.deallocation_stack).read())));
    }
    drop(HeapBlock::from_raw(fiber));
}

/// `BOOL ConvertFiberToThread(void)`: the running fiber's block is freed
/// (Learn: what `ConvertThreadToFiber` allocated) and the thread is no
/// fiber; it keeps running on the stack it is on, with that fiber's FLS
/// values.
#[unsafe(no_mangle)]
pub extern "system" fn ConvertFiberToThread() -> u32 {
    let t = ptr::this_teb();
    if !is_fiber(t) {
        base::set_error(ERROR_ALREADY_THREAD);
        return FALSE;
    }
    let fiber = field!(t, Teb.fiber_data);
    drop(HeapBlock::from_raw(nt_types::wide(fiber.read())));
    fiber.write(0);
    let flags_at = field!(t, Teb.same_teb_flags);
    flags_at.write(flags_at.read() & !Teb::HAS_FIBER_DATA);
    TRUE
}

/// `BOOL IsThreadAFiber(void)`: `SameTebFlags.HasFiberData` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn IsThreadAFiber() -> u32 {
    if is_fiber(ptr::this_teb()) { TRUE } else { FALSE }
}
