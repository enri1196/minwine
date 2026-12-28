//! Fibers (M11, D795): `ConvertThreadToFiber(Ex)`, `CreateFiber(Ex)`,
//! `SwitchToFiber`, `DeleteFiber`, `ConvertFiberToThread` and
//! `IsThreadAFiber`. `GetCurrentFiber` and `GetFiberData` are `winnt.h`
//! inlines, not exports: they read the TEB's `NT_TIB.FiberData`
//! (`gs:[0x20]`), which holds the running fiber's address, and the fiber's
//! first pointer, its parameter.
//!
//! What each part rests on:
//!
//! - Documented (Learn, "Fibers" and each function's page): a fiber's
//!   state is its stack, the registers a call preserves and its fiber
//!   data; switching fibers switches FLS; `FlsCallback` runs when a fiber
//!   is deleted; a fiber whose function returns ends its thread; a fiber
//!   that deletes itself ends its thread through `ExitThread`;
//!   `ConvertFiberToThread` frees what `ConvertThreadToFiber` allocated;
//!   zero stack sizes take the executable's defaults, and the sizes round
//!   as "Thread Stack Size" says (`rtl::fiber`).
//! - Observed (native runs 48656215886, D799, and 52289337856, D1445):
//!   `ERROR_ALREADY_FIBER` (1280) for a second `ConvertThreadToFiber`,
//!   `ERROR_ALREADY_THREAD` (1281) for `ConvertFiberToThread` on a thread
//!   that is no fiber, 87 for an unknown flag, exit code 1 when the running
//!   fiber deletes itself and 0 when a fiber's function returns
//!   (`RtlUserFiberStart`), and that a new fiber has the MXCSR 0x1F80, whatever
//!   its maker's is, and a switch back brings the maker's.
//! - Inferred (phnt's TEB and the error names; not observed): what a
//!   switch also swaps in the TEB besides `FiberData` (`StackBase`,
//!   `StackLimit`, `DeallocationStack`, `FlsData`,
//!   `GuaranteedStackBytes`); `SameTebFlags.HasFiberData`, which
//!   `IsThreadAFiber` answers from; a new fiber's x87 control word 0x27F (the
//!   process start value the x64 conventions document).
//! - Floating point: Learn says that without `FIBER_FLAG_FLOAT_SWITCH`
//!   the floating-point state "on x86 systems" is not switched, and says
//!   nothing of x64. The x64 calling convention keeps MXCSR's control bits
//!   and the x87 control word across a call, so minwine saves and loads
//!   MXCSR and the control word on every switch, flag or not (the control word
//!   is inferred);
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
use nt_types::abi::{Peb, Teb};
use pe_core::image::ImageDosHeader;
#[cfg(target_arch = "x86")]
use pe_core::image::ImageNtHeaders32 as ImageNtHeaders;
#[cfg(not(target_arch = "x86"))]
use pe_core::image::ImageNtHeaders64 as ImageNtHeaders;

use crate::answer::{R, Win32, boolean, or};
use crate::imports::{HeapBlock, fiber_switch, user_fiber_start};
use crate::memory::Stack;
use crate::nt::{Param, imports as ntdll};
use crate::ptr::{self, FnPtr, GuestPtr};
use crate::tls::FlsData;

/// `FIBER_FLAG_FLOAT_SWITCH`: the only flag (Learn).
const FIBER_FLAG_FLOAT_SWITCH: u32 = 1;
/// `ERROR_ALREADY_FIBER`, `ERROR_ALREADY_THREAD` (winerror.h).
const ALREADY_FIBER: Win32 = Win32(1280);
const ALREADY_THREAD: Win32 = Win32(1281);
/// The exit code of a thread whose running fiber deletes itself.
const DELETED_SELF_EXIT_CODE: u32 = 1;
/// A new fiber's MXCSR and x87 control word (inferred).
const INITIAL_MXCSR: u32 = 0x1F80;
const INITIAL_FPCW: u16 = 0x27F;
/// `RtlProcessFlsData`'s flags: run the callbacks, free the array.
const FLS_RUN_CALLBACKS_AND_FREE: u32 = 1 | 2;

/// `LPFIBER_START_ROUTINE`.
pub type FiberStart = extern "system" fn(Param);

nt_types::abi_struct! {
    #[layout(size = 0x100, no_padding)]
    /// The registers a switch keeps (`minwine_fiber_switch`): what the
    /// Win64 convention preserves across a call, the address to continue
    /// at, MXCSR and the x87 control word.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct FiberContext {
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

/// A fiber: a process-heap block whose address `CreateFiberEx` and
/// `ConvertThreadToFiberEx` return. Only the first pointer is the
/// program's to read (`GetFiberData`); the rest is minwine's layout.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Fiber {
    /// The parameter: what `GetFiberData` reads.
    parameter: Param,
    /// The TEB fields a switch saves and loads.
    stack_base: GuestPtr<u8>,
    stack_limit: GuestPtr<u8>,
    deallocation_stack: GuestPtr<u8>,
    fls_data: GuestPtr<FlsData>,
    /// x86's `NT_TIB.ExceptionList` (`fs:[0]`), which is per fiber
    /// there (D1131); unused on x64.
    exception_list: GuestPtr<u8>,
    guaranteed_stack_bytes: u32,
    /// `FIBER_FLAG_FLOAT_SWITCH` or 0.
    flags: u32,
    /// 1 for a fiber `CreateFiberEx` made, with its own stack; 0 for the thread's own
    /// fiber, on the thread's stack, which the runtime frees when the thread ends.
    has_stack: u32,
    _pad: u32,
    context: FiberContext,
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

fn is_fiber(t: GuestPtr<Teb>) -> bool {
    field!(t, Teb.same_teb_flags).read() & Teb::HAS_FIBER_DATA != 0
}

/// The place in the TEB of the running fiber.
fn running(t: GuestPtr<Teb>) -> GuestPtr<GuestPtr<Fiber>> {
    field!(t, Teb.fiber_data).cast()
}

/// What the TEB `t` has of the running fiber, in one of these.
fn of_teb(t: GuestPtr<Teb>) -> Fiber {
    Fiber {
        parameter: Param::NONE,
        stack_base: field!(t, Teb.stack_base).cast().read(),
        stack_limit: field!(t, Teb.stack_limit).cast().read(),
        deallocation_stack: field!(t, Teb.deallocation_stack).cast().read(),
        fls_data: field!(t, Teb.fls_data).cast().read(),
        exception_list: if cfg!(target_arch = "x86") {
            field!(t, Teb.exception_list).cast().read()
        } else {
            GuestPtr::null()
        },
        guaranteed_stack_bytes: field!(t, Teb.guaranteed_stack_bytes).read(),
        flags: 0,
        has_stack: 0,
        _pad: 0,
        context: FiberContext::default(),
    }
}

/// The running fiber `f` leaves: the TEB's per-fiber fields go to it.
fn save_teb(t: GuestPtr<Teb>, f: GuestPtr<Fiber>) {
    let now = of_teb(t);
    field!(f, Fiber.stack_base).write(now.stack_base);
    field!(f, Fiber.stack_limit).write(now.stack_limit);
    field!(f, Fiber.deallocation_stack).write(now.deallocation_stack);
    field!(f, Fiber.fls_data).write(now.fls_data);
    field!(f, Fiber.exception_list).write(now.exception_list);
    field!(f, Fiber.guaranteed_stack_bytes).write(now.guaranteed_stack_bytes);
}

/// `f` runs next: its fields go to the TEB.
fn load_teb(t: GuestPtr<Teb>, f: GuestPtr<Fiber>) {
    field!(t, Teb.stack_base).cast().write(field!(f, Fiber.stack_base).read());
    field!(t, Teb.stack_limit).cast().write(field!(f, Fiber.stack_limit).read());
    field!(t, Teb.deallocation_stack).cast().write(field!(f, Fiber.deallocation_stack).read());
    field!(t, Teb.fls_data).cast().write(field!(f, Fiber.fls_data).read());
    field!(t, Teb.guaranteed_stack_bytes).write(field!(f, Fiber.guaranteed_stack_bytes).read());
    if cfg!(target_arch = "x86") {
        field!(t, Teb.exception_list).cast().write(field!(f, Fiber.exception_list).read());
    }
    running(t).write(f);
}

/// The executable's `SizeOfStackCommit` and `SizeOfStackReserve`.
fn image_stack_sizes() -> (u64, u64) {
    let image = field!(ptr::peb(), Peb.image_base_address).cast::<GuestPtr<u8>>().read();
    if image.is_null() {
        return (0, 0);
    }
    let dos = image.cast::<ImageDosHeader>().read();
    if dos.e_magic != 0x5A4D {
        return (0, 0);
    }
    let nt = image.add(dos.e_lfanew as usize).cast::<ImageNtHeaders>().read();
    (nt_types::wide(nt.optional_header.size_of_stack_commit), nt_types::wide(nt.optional_header.size_of_stack_reserve))
}

/// The block of `fiber`, which is the program's until `DeleteFiber` or
/// `ConvertFiberToThread`.
fn block_of(fiber: Fiber) -> R<HeapBlock> {
    let block = HeapBlock::new(size_of::<Fiber>() as u64).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
    GuestPtr::new(block.addr()).write(fiber);
    Ok(block)
}

fn known(flags: u32) -> R<()> {
    if flags & !FIBER_FLAG_FLOAT_SWITCH == 0 { Ok(()) } else { Err(Win32::INVALID_PARAMETER) }
}

/// `LPVOID ConvertThreadToFiberEx(LPVOID lpParameter, DWORD dwFlags)`: the
/// thread becomes its first fiber, on its own stack, with its FLS values.
#[unsafe(no_mangle)]
pub extern "system" fn ConvertThreadToFiberEx(parameter: Param, flags: u32) -> GuestPtr<Fiber> {
    let t = ptr::this_teb();
    let convert = || {
        known(flags)?;
        if is_fiber(t) {
            return Err(ALREADY_FIBER);
        }
        let fiber = GuestPtr::new(block_of(Fiber { parameter, flags, ..of_teb(t) })?.into_raw());
        running(t).write(fiber);
        let teb_flags = field!(t, Teb.same_teb_flags);
        teb_flags.write(teb_flags.read() | Teb::HAS_FIBER_DATA);
        Ok(fiber)
    };
    or(convert(), GuestPtr::null())
}

/// `LPVOID ConvertThreadToFiber(LPVOID lpParameter)`
#[unsafe(no_mangle)]
pub extern "system" fn ConvertThreadToFiber(parameter: Param) -> GuestPtr<Fiber> {
    ConvertThreadToFiberEx(parameter, 0)
}

/// `LPVOID CreateFiberEx(SIZE_T dwStackCommitSize, SIZE_T dwStackReserveSize, DWORD dwFlags,
/// LPFIBER_START_ROUTINE lpStartAddress, LPVOID lpParameter)`: a fiber
/// with its own stack, reserved whole and committed but for its lowest
/// page, as a thread's (no `PAGE_GUARD` growth in minwine), which starts
/// at ntdll's `RtlUserFiberStart` the first time it is switched to.
#[unsafe(no_mangle)]
pub extern "system" fn CreateFiberEx(
    commit: usize,
    reserve: usize,
    flags: u32,
    start: FnPtr<FiberStart>,
    parameter: Param,
) -> GuestPtr<Fiber> {
    let create = || {
        known(flags)?;
        let (image_commit, image_reserve) = image_stack_sizes();
        let sizes = rtl::fiber::stack_sizes(commit as u64, reserve as u64, image_commit, image_reserve);
        let stack = Stack::new(sizes.ok_or(Win32::NOT_ENOUGH_MEMORY)?.reserve as usize)?;
        let mut context = FiberContext {
            rip: user_fiber_start().addr(),
            // As after a call: the "return address" is the zero at the top of the
            // fresh stack, where every unwind of the fiber ends.
            rsp: stack.top().addr() - 8,
            mxcsr: INITIAL_MXCSR,
            fpcw: INITIAL_FPCW,
            ..Default::default()
        };
        // `RtlUserFiberStart`'s entry registers: R12 and R13 on x64, EBX and
        // ESI on x86, where the fiber's registration chain starts empty.
        let entry = if cfg!(target_arch = "x86") {
            [&mut context.rbx, &mut context.rsi]
        } else {
            [&mut context.r12, &mut context.r13]
        };
        let [function, argument] = entry;
        (*function, *argument) = (start.addr(), parameter.wide());
        let block = block_of(Fiber {
            parameter,
            stack_base: stack.top(),
            stack_limit: stack.limit(),
            // Known once the block is there.
            deallocation_stack: GuestPtr::null(),
            fls_data: GuestPtr::null(),
            exception_list: if cfg!(target_arch = "x86") { GuestPtr::new(u32::MAX.into()) } else { GuestPtr::null() },
            guaranteed_stack_bytes: 0,
            flags,
            has_stack: 1,
            _pad: 0,
            context,
        })?;
        let fiber = GuestPtr::<Fiber>::new(block.into_raw());
        field!(fiber, Fiber.deallocation_stack).write(stack.into_base());
        Ok(fiber)
    };
    or(create(), GuestPtr::null())
}

/// `LPVOID CreateFiber(SIZE_T dwStackSize, LPFIBER_START_ROUTINE lpStartAddress, LPVOID lpParameter)`:
/// `dwStackSize` is the commit size (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CreateFiber(stack: usize, start: FnPtr<FiberStart>, parameter: Param) -> GuestPtr<Fiber> {
    CreateFiberEx(stack, 0, 0, start, parameter)
}

/// `void SwitchToFiber(LPVOID lpFiber)`: the running fiber's registers and
/// TEB fields are saved in it, `lpFiber`'s loaded; returns when a switch
/// comes back to the caller's fiber. As on Windows nothing is checked: a
/// thread that is no fiber, or a bad address, faults.
#[unsafe(no_mangle)]
pub extern "system" fn SwitchToFiber(fiber: GuestPtr<Fiber>) {
    let t = ptr::this_teb();
    let from = running(t).read();
    save_teb(t, from);
    load_teb(t, fiber);
    fiber_switch(field!(from, Fiber.context), field!(fiber, Fiber.context));
}

/// `void DeleteFiber(LPVOID lpFiber)`: the running fiber ends its thread
/// through `ExitThread` (Learn); another one's FLS callbacks run and its
/// values, stack and block are freed. The stack of a thread's own fiber
/// is the thread's, which the runtime frees when the thread ends, so it
/// stays.
#[unsafe(no_mangle)]
pub extern "system" fn DeleteFiber(fiber: GuestPtr<Fiber>) {
    let teb = ptr::this_teb();
    // A thread that is none has NULL there, which faults below, as on Windows (run B30).
    if is_fiber(teb) && fiber.addr() == running(teb).read().addr() {
        crate::thread::exit_thread(DELETED_SELF_EXIT_CODE);
    }
    let fls = field!(fiber, Fiber.fls_data).read();
    if !fls.is_null() {
        ntdll::RtlProcessFlsData(fls, FLS_RUN_CALLBACKS_AND_FREE);
    }
    if field!(fiber, Fiber.has_stack).read() != 0 {
        drop(Stack::from_base(field!(fiber, Fiber.deallocation_stack).read()));
    }
    drop(HeapBlock::from_raw(fiber.addr()));
}

/// `BOOL ConvertFiberToThread(void)`: the running fiber's block is freed
/// (Learn: what `ConvertThreadToFiber` allocated) and the thread is no
/// fiber; it keeps running on the stack it is on, with that fiber's FLS
/// values.
#[unsafe(no_mangle)]
pub extern "system" fn ConvertFiberToThread() -> u32 {
    let t = ptr::this_teb();
    if !is_fiber(t) {
        return boolean(Err(ALREADY_THREAD));
    }
    let fiber = running(t).read();
    leave(t);
    drop(HeapBlock::from_raw(fiber.addr()));
    1
}

/// The thread of `t` is no fiber any more.
fn leave(t: GuestPtr<Teb>) {
    let flags = field!(t, Teb.same_teb_flags);
    flags.write(flags.read() & !Teb::HAS_FIBER_DATA);
    running(t).write(GuestPtr::null());
}

/// A thread that ends as the fiber it was made into frees that fiber (run B28: none stays).
/// One that ends in a fiber of `CreateFiber` leaves it, whose stack it is still on.
pub(crate) fn free_converted() {
    let t = ptr::this_teb();
    if is_fiber(t) {
        let fiber = running(t).read();
        if !fiber.is_null() && field!(fiber, Fiber.has_stack).read() == 0 {
            leave(t);
            drop(HeapBlock::from_raw(fiber.addr()));
        }
    }
}

/// `BOOL IsThreadAFiber(void)`: `SameTebFlags.HasFiberData` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn IsThreadAFiber() -> u32 {
    is_fiber(ptr::this_teb()).into()
}
