//! Raw `syscall` instructions in guest code (D953).
//!
//! A guest `syscall` reaches the runtime's SIGSYS handler through Syscall
//! User Dispatch, which resumes the thread at [`minwine_raw_syscall`] the
//! way the CPU leaves a `syscall`: RCX the address after the instruction,
//! R11 the flags, EAX the number, the arguments where the caller put them
//! (R10, RDX, R8, R9, then the stack from `[rsp + 0x28]`). Number `n` calls
//! the `n`-th `Zw*` export in address order, as code that reads ntdll's
//! export table to number its calls expects (`rtl::rawsys`); the call's
//! NTSTATUS comes back in RAX at the address after the `syscall`, with RCX
//! that address and R11 and RFLAGS the flags, as `sysret` leaves them
//! (D975), and the rest of the registers and the caller's stack as Windows
//! 26100 leaves them (D977). A number with no export logs one line and
//! returns `STATUS_INVALID_SYSTEM_SERVICE`.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use guest_common::field;
use nt_types::abi::{BuffPtr, ExceptionRecord, UnicodeString, disposition};
use nt_types::{Handle, NtStatus};
use pe_core::image::{IMAGE_DIRECTORY_ENTRY_EXPORT, ImageExportDirectory};

use crate::ptr::{self, GuestPtr, GuestSlice, addr_of};

// minwine_raw_syscall: entered from the SIGSYS handler, not called. It
// writes nothing below the caller's RSP (D977): the service runs on the
// thread's raw-syscall stack (`TebBlock.raw_syscall_stack`), as Windows'
// runs on the kernel stack; on the caller's own stack only when the thread
// has none or is on it already (a raw `syscall` from code a service called
// back). The stack switch is a machine frame (RIP the address after the
// `syscall`, the flags it was issued with, RSP the caller's), so unwinding
// from the service reaches the code that issued it. The frame below keeps
// the register arguments and the number, and the export's stack arguments
// 5 to 16 copied from the caller's, as a call with 16 arguments has them.
//
// It returns as Windows 26100's system call exit did in native run
// 50306002506 (D977): RAX the status, zero-extended, and sign-extended for
// STATUS_ACCESS_VIOLATION; RCX the address after the `syscall`, R11 and
// RFLAGS the flags it was issued with (D975); RDX, R9 and R10 zero; R8 the
// caller's RSP; XMM0 to XMM5 zero; every other register as it was. A
// `syscall` issued with the trap flag returns with it through `iretq`, so
// that the single step is reported after the `syscall` (D982).
#[cfg(windows)]
core::arch::global_asm!(
    r#"
    .text
    .globl minwine_raw_syscall
    .def minwine_raw_syscall; .scl 2; .type 32; .endef
    .p2align 4
minwine_raw_syscall:
    mov qword ptr gs:[{resume}], rcx
    mov rcx, qword ptr gs:[{stack}]
    test rcx, rcx
    jz 5f
    cmp rsp, rcx
    ja 6f
    sub rcx, {size}
    cmp rsp, rcx
    jbe 7f
5:
    mov rcx, rsp
    jmp 6f
7:
    add rcx, {size}
6:
    xchg rsp, rcx
    push 0x2B
    push rcx
    push r11
    push 0x33
    push qword ptr gs:[{resume}]
    .def minwine_raw_syscall_frame; .scl 3; .type 32; .endef
minwine_raw_syscall_frame:
    .seh_proc minwine_raw_syscall_frame
    .seh_pushframe
    push rbp
    .seh_pushreg rbp
    mov rbp, rsp
    .seh_setframe rbp, 0
    .seh_endprologue
    cld
    sub rsp, 0xC0
    and rsp, -16
    mov [rbp - 8], r10
    mov [rbp - 16], rdx
    mov [rbp - 24], r8
    mov [rbp - 32], r9
    mov [rbp - 40], rax
    mov ecx, eax
    call {target}
    test rax, rax
    jz 2f
    mov r11, rax
    mov r10, [rbp + 32]
    mov rax, [r10 + 0x28]
    mov [rsp + 0x20], rax
    mov rax, [r10 + 0x30]
    mov [rsp + 0x28], rax
    mov rax, [r10 + 0x38]
    mov [rsp + 0x30], rax
    mov rax, [r10 + 0x40]
    mov [rsp + 0x38], rax
    mov rax, [r10 + 0x48]
    mov [rsp + 0x40], rax
    mov rax, [r10 + 0x50]
    mov [rsp + 0x48], rax
    mov rax, [r10 + 0x58]
    mov [rsp + 0x50], rax
    mov rax, [r10 + 0x60]
    mov [rsp + 0x58], rax
    mov rax, [r10 + 0x68]
    mov [rsp + 0x60], rax
    mov rax, [r10 + 0x70]
    mov [rsp + 0x68], rax
    mov rax, [r10 + 0x78]
    mov [rsp + 0x70], rax
    mov rax, [r10 + 0x80]
    mov [rsp + 0x78], rax
    mov rcx, [rbp - 8]
    mov rdx, [rbp - 16]
    mov r8, [rbp - 24]
    mov r9, [rbp - 32]
    call r11
    jmp 3f
2:
    mov ecx, [rbp - 40]
    call {unknown}
    test eax, eax
    jnz 3f
    // A win32k number in a process without user32.dll (D977): back on the
    // caller's stack, below its RSP as Windows' user callback is, a machine
    // frame that returns to the code that issued the `syscall`.
    mov rcx, [rbp + 8]
    mov r11, [rbp + 24]
    mov r8, [rbp + 32]
    mov qword ptr gs:[{resume}], 0
    mov rsp, rbp
    pop rbp
    mov rsp, r8
    and rsp, -16
    push 0x2B
    push r8
    push r11
    push 0x33
    push rcx
    jmp minwine_raw_syscall_callback
3:
    // The status (D977): an NTSTATUS, zero-extended, except
    // STATUS_ACCESS_VIOLATION, which comes back sign-extended.
    mov eax, eax
    cmp eax, 0xC0000005
    jne 4f
    cdqe
4:
    xor edx, edx
    xor r9d, r9d
    xor r10d, r10d
    pxor xmm0, xmm0
    pxor xmm1, xmm1
    pxor xmm2, xmm2
    pxor xmm3, xmm3
    pxor xmm4, xmm4
    pxor xmm5, xmm5
    // As `sysret` leaves them (D975): RCX the address after the `syscall`,
    // R11 and RFLAGS the flags it was issued with (RF clear).
    mov rcx, [rbp + 8]
    mov r11, [rbp + 24]
    btr r11, 16
    mov r8, [rbp + 32]
    // The raw call is over (icb.rs). With an instrumentation callback
    // (D990), the return goes through it: RCX the callback, R10 the address
    // after the `syscall`, which the callback jumps to.
    mov qword ptr gs:[{resume}], 0
    mov r10, qword ptr [rip + {icb}]
    test r10, r10
    jz 9f
    xchg rcx, r10
9:
    bt r11, 8
    jc 8f
    push r11
    popfq
    mov rsp, rbp
    pop rbp
    mov rsp, r8
    jmp rcx
8:
    mov [rbp + 8], rcx
    // Issued with the trap flag (D982): the SIGSYS handler masked it for
    // this code, as the CPU's flag mask does for the kernel. The `syscall`
    // steps as one instruction, so the step is reported at the address
    // after it, with RAX the status (native run 50469788426). `popfq` sets
    // TF and the next instruction, `iretq` through the machine frame
    // (resume RIP, CS, the flags, the caller's RSP, SS), traps once it is
    // done: at the resume address, before that instruction runs.
    mov [rbp + 24], r11
    mov rsp, rbp
    pop rbp
    push r11
    popfq
    iretq
    .seh_endproc

    // The user callback that a win32k number makes in a process without
    // user32.dll (D977): Windows' kernel cannot make the thread a GUI
    // thread without calling back to user mode, and the callback reads
    // `PEB.KernelCallbackTable`, NULL without user32.dll, so it faults
    // reading near address 0 in ntdll (native run 50306002506: an access
    // violation outside the program's code). The read here is of address
    // 0. An exception no vectored handler takes ends the process with
    // STATUS_FATAL_USER_CALLBACK_EXCEPTION (run 50302101307's exit code),
    // through this frame's handler.
    .def minwine_raw_syscall_callback; .scl 3; .type 32; .endef
    .p2align 4
minwine_raw_syscall_callback:
    .seh_proc minwine_raw_syscall_callback
    .seh_handler {callback_handler}, @except
    .seh_pushframe
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    xor eax, eax
    mov rax, [rax]
    call {callback_end}
    ud2
    .seh_endproc

    // rustc exports only Rust items (D12).
    .section .drectve,"yni"
    .ascii " -export:minwine_raw_syscall"
    "#,
    resume = const core::mem::offset_of!(nt_types::abi::TebBlock, raw_syscall_resume),
    stack = const core::mem::offset_of!(nt_types::abi::TebBlock, raw_syscall_stack),
    size = const nt_types::abi::TebBlock::RAW_SYSCALL_STACK_SIZE,
    target = sym raw_syscall_target,
    unknown = sym raw_syscall_unknown,
    callback_handler = sym raw_syscall_callback_handler,
    callback_end = sym raw_syscall_callback_end,
    icb = sym crate::icb::CALLBACK,
);

/// The most `Zw*` exports numbered (Windows 11 has about 500).
const CAPACITY: usize = 1024;

/// The order, built at the first raw `syscall`: the RVAs, how many, the
/// image base, and the state (0 not built, 1 building, 2 built).
static TABLE: [AtomicU32; CAPACITY] = [const { AtomicU32::new(0) }; CAPACITY];
static COUNT: AtomicU32 = AtomicU32::new(0);
static BASE: AtomicU64 = AtomicU64::new(0);
static STATE: AtomicU32 = AtomicU32::new(0);

/// This image's `Zw*` exports in address order, into `TABLE`.
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
fn build() {
    let mut base = 0u64;
    crate::except::RtlPcToFileHeader(
        raw_syscall_target as extern "system" fn(u32) -> u64 as usize as u64,
        addr_of(&mut base),
    );
    let mut size = 0u32;
    let dir = if base == 0 {
        0
    } else {
        crate::image::RtlImageDirectoryEntryToData(base, 1, IMAGE_DIRECTORY_ENTRY_EXPORT as u16, addr_of(&mut size))
    };
    let mut order = [0u32; CAPACITY];
    let mut n = 0;
    if dir != 0 {
        let start = (dir - base) as u32;
        let d = GuestPtr::<ImageExportDirectory>::new(dir);
        let count = (field!(d, ImageExportDirectory.number_of_names).read() as usize).min(65536);
        let rva = |r: u32| base + u64::from(r);
        let names =
            GuestSlice::new(GuestPtr::<u32>::new(rva(field!(d, ImageExportDirectory.address_of_names).read())), count);
        let ordinals = GuestSlice::new(
            GuestPtr::<u16>::new(rva(field!(d, ImageExportDirectory.address_of_name_ordinals).read())),
            count,
        );
        let functions = GuestSlice::new(
            GuestPtr::<u32>::new(rva(field!(d, ImageExportDirectory.address_of_functions).read())),
            1 << 16,
        );
        let exports = (0..count).map(|i| {
            let at = rva(names.get(i));
            (ptr::bytes(at, ptr::strlen(at)), functions.get(usize::from(ordinals.get(i))))
        });
        n = rtl::rawsys::zw_order(exports, start..start.saturating_add(size), &mut order).unwrap_or(0);
    }
    for (slot, &r) in TABLE.iter().zip(&order[..n]) {
        slot.store(r, Ordering::Relaxed);
    }
    BASE.store(base, Ordering::Relaxed);
    COUNT.store(n as u32, Ordering::Relaxed);
}

/// The export that raw `syscall` number `nr` calls, or 0.
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
extern "system" fn raw_syscall_target(nr: u32) -> u64 {
    loop {
        match STATE.compare_exchange(0, 1, Ordering::Acquire, Ordering::Acquire) {
            Ok(_) => {
                build();
                STATE.store(2, Ordering::Release);
                break;
            }
            Err(2) => break,
            Err(_) => core::hint::spin_loop(),
        }
    }
    if nr >= COUNT.load(Ordering::Relaxed) {
        return 0;
    }
    BASE.load(Ordering::Relaxed) + u64::from(TABLE[nr as usize].load(Ordering::Relaxed))
}

/// Numbers already logged: below 4096 by bit, the rest under one flag.
static LOGGED: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];
static LOGGED_HIGH: AtomicU32 = AtomicU32::new(0);

/// Bit 12 of a service number: the win32k table's, which Windows selects
/// with it (the number 0xFFFFFFFF of native run 50306002506 has it).
const WIN32K_TABLE: u32 = 0x1000;

/// `STATUS_FATAL_USER_CALLBACK_EXCEPTION`.
const FATAL_USER_CALLBACK_EXCEPTION: u32 = 0xC000_041D;

/// A raw `syscall` number with no `Zw*` export: one log line per number,
/// then `STATUS_INVALID_SYSTEM_SERVICE`, as Windows returns for a number
/// past its table. A number in the win32k table in a process without
/// user32.dll answers 0 instead: `minwine_raw_syscall` then faults in a
/// user callback, as Windows' does (D977; native run 50306002506 observed
/// 0xFFFFFFFF both ways, the rest of the table is inferred).
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
extern "system" fn raw_syscall_unknown(nr: u32) -> u32 {
    let callback = nr & WIN32K_TABLE != 0 && !user32_loaded();
    let first = match LOGGED.get(nr as usize / 64) {
        Some(w) => w.fetch_or(1 << (nr % 64), Ordering::Relaxed) & 1 << (nr % 64) == 0,
        None => LOGGED_HIGH.swap(1, Ordering::Relaxed) == 0,
    };
    if first {
        let mut hex = [0u8; 8];
        for (i, d) in hex.iter_mut().enumerate() {
            *d = b"0123456789ABCDEF"[(nr >> (28 - 4 * i) & 0xF) as usize];
        }
        let what: &[u8] = if callback {
            b" is a win32k number without user32.dll: an access violation in a user callback (D977)"
        } else {
            b" names no Zw export; STATUS_INVALID_SYSTEM_SERVICE (D953)"
        };
        guest_common::log::log(&[b"ntdll: raw syscall number 0x", &hex, what]);
    }
    if callback {
        return 0;
    }
    NtStatus::INVALID_SYSTEM_SERVICE.to_raw()
}

/// Is user32.dll loaded? On Windows it is what sets
/// `PEB.KernelCallbackTable`, which a thread's first win32k call needs.
#[cfg_attr(not(windows), allow(dead_code))]
fn user32_loaded() -> bool {
    let name = b"user32.dll".map(u16::from);
    let mut us = UnicodeString::counted(BuffPtr::of(&name), name.len());
    let mut h = 0u64;
    crate::stubs::LdrGetDllHandle(0, 0, addr_of(&mut us), addr_of(&mut h)) == 0 && h != 0
}

/// The handler of `minwine_raw_syscall_callback`'s frame: an exception
/// that no vectored handler took goes to the unhandled-exception filter,
/// as the program's top-level filter saw it in native run 50469788426
/// (D982), and then ends the process with
/// `STATUS_FATAL_USER_CALLBACK_EXCEPTION`, as one in a Windows user
/// callback does (D977).
#[cfg_attr(not(windows), allow(dead_code))]
extern "system" fn raw_syscall_callback_handler(record: u64, _frame: u64, context: u64, _dc: u64) -> u32 {
    let flags = field!(GuestPtr::<ExceptionRecord>::new(record), ExceptionRecord.exception_flags).read();
    if flags & ExceptionRecord::UNWIND != 0 {
        return disposition::CONTINUE_SEARCH;
    }
    if crate::except::unhandled_filter(record, context) == disposition::FILTER_CONTINUE_EXECUTION {
        return disposition::CONTINUE_EXECUTION;
    }
    crate::except::log_unhandled(record, context);
    raw_syscall_callback_end()
}

/// The end of a user callback that cannot run (D977).
#[cfg_attr(not(windows), allow(dead_code))]
extern "system" fn raw_syscall_callback_end() -> ! {
    crate::stubs::NtTerminateProcess(Handle::CURRENT_PROCESS.0, FATAL_USER_CALLBACK_EXCEPTION);
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}
