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
//!
//! A raw call never runs the export's own bytes (D1011): on Windows the
//! `syscall` enters the kernel, so a program's patch of an ntdll export does
//! not affect it. An export that is one gate call goes straight to the gate
//! by its `Sysno`; an export with logic in ntdll goes to its private,
//! unexported implementation ([`PRIVATE`]).

use core::ops::Range;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use guest_common::field;
use guest_common::handle::{HModule, Handle};
use guest_common::sync::SpinLock;
use nt_types::abi::{BuffPtr, Context, ExceptionRecord, UnicodeString, disposition};
use nt_types::syscall::SYSCALLS;
use nt_types::{NtStatus, RawCall, Sysno};
use pe_core::image::{IMAGE_DIRECTORY_ENTRY_EXPORT, ImageExportDirectory};

use rtl::except::DispatcherContext;

use crate::except::{self, Code, ExceptionPointers, StackFrame};
use crate::ptr::{self, GuestPtr, GuestSlice};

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
    cmp r11, 1
    je 10f
    call r11
    jmp 3f
10:
    // Straight to the gate (D1011): the sixteen arguments in a row.
    mov [rsp], rcx
    mov [rsp + 8], rdx
    mov [rsp + 0x10], r8
    mov [rsp + 0x18], r9
    mov ecx, [rbp - 40]
    mov rdx, rsp
    sub rsp, 0x20
    call {gate}
    add rsp, 0x20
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
    // (resume RIP, CS, the flags, the caller's RSP, SS), which would fault
    // with NT (D1219), traps once it is
    // done: at the resume address, before that instruction runs.
    mov [rbp + 24], r11
    btr r11, 14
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
    gate = sym raw_syscall_gate,
    unknown = sym raw_syscall_unknown,
    callback_handler = sym raw_syscall_callback_handler,
    callback_end = sym raw_syscall_callback_end,
    icb = sym crate::icb::CALLBACK,
);

/// The most `Zw*` exports numbered (Windows 11 has about 500).
const CAPACITY: usize = 1024;

/// The order, built at the first raw `syscall`: the RVAs and how many.
static TABLE: [AtomicU32; CAPACITY] = [const { AtomicU32::new(0) }; CAPACITY];
static COUNT: AtomicU32 = AtomicU32::new(0);
/// For each number, its `Sysno` plus 1 when the call goes straight to the
/// gate, else 0 (D1011).
static GATE: [AtomicU32; CAPACITY] = [const { AtomicU32::new(0) }; CAPACITY];
/// Every table here is filled, by the one thread that had the lock.
static BUILT: AtomicBool = AtomicBool::new(false);
static BUILD: SpinLock<()> = SpinLock::new(());

/// Code of this image that a raw call runs, called with the arguments of the call.
type Service = GuestPtr<Code>;

/// [`raw_syscall_target`]'s answer for a call that goes straight to the gate (D1011).
const TO_GATE: Service = GuestPtr::new(1); // raw-address: no place, a mark for the assembly.

fn code(f: *const ()) -> Service {
    GuestPtr::new(f as u64) // raw-address: a function's address, which only the assembly calls.
}

/// This image.
fn image() -> HModule {
    static IMAGE: AtomicU64 = AtomicU64::new(0);
    if IMAGE.load(Ordering::Relaxed) == 0 {
        let mut place = HModule::NULL;
        let here = code(raw_syscall_target as *const ());
        IMAGE.store(except::RtlPcToFileHeader(here, GuestPtr::of(&mut place)).wide(), Ordering::Relaxed);
    }
    HModule::from_wide(IMAGE.load(Ordering::Relaxed))
}

/// Its export table: the names, and where what each of them names is.
struct Exports {
    image: HModule,
    /// Where the table is; a function in it is a forwarder's text.
    table: Range<u32>,
    names: GuestSlice<u32>,
    ordinals: GuestSlice<u16>,
    functions: GuestSlice<u32>,
}

impl Exports {
    fn of(image: HModule) -> Option<Exports> {
        let mut size = 0;
        let entry = IMAGE_DIRECTORY_ENTRY_EXPORT as u16;
        let table = crate::image::RtlImageDirectoryEntryToData(image, 1, entry, GuestPtr::of(&mut size));
        if image.is_null() || table.is_null() {
            return None;
        }
        let d = table.cast::<ImageExportDirectory>();
        let names = (field!(d, ImageExportDirectory.number_of_names).read() as usize).min(65536);
        let start = rva(image, table.cast());
        Some(Exports {
            image,
            table: start..start.saturating_add(size),
            names: GuestSlice::new(at(image, field!(d, ImageExportDirectory.address_of_names).read()), names),
            ordinals: GuestSlice::new(
                at(image, field!(d, ImageExportDirectory.address_of_name_ordinals).read()),
                names,
            ),
            functions: GuestSlice::new(at(image, field!(d, ImageExportDirectory.address_of_functions).read()), 1 << 16),
        })
    }

    /// Each name with the RVA of its function.
    fn iter(&self) -> impl Iterator<Item = (&'static [u8], u32)> + '_ {
        (0..self.names.len()).map(|i| {
            let name = at::<u8>(self.image, self.names.get(i)).addr(); // raw-address: these two take a number.
            (ptr::bytes(name, ptr::strlen(name)), self.functions.get(usize::from(self.ordinals.get(i))))
        })
    }
}

/// What the RVA `n` of `image` names.
fn at<T>(image: HModule, n: u32) -> GuestPtr<T> {
    GuestPtr::<u8>::new(image.wide()).add(n as usize).cast() // raw-address: a module starts at its handle.
}

/// The RVA of `p`, in `image`.
fn rva(image: HModule, p: GuestPtr<u8>) -> u32 {
    p.count_from(at(image, 0)) as u32
}

/// This image's `Zw*` exports in address order, into `TABLE`.
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
fn build() {
    let Some(exports) = Exports::of(image()) else { return };
    let mut order = [0u32; CAPACITY];
    let n = rtl::rawsys::zw_order(exports.iter(), exports.table.clone(), &mut order).unwrap_or(0);
    let mut gate = [0u32; CAPACITY];
    classify(&exports, &mut order[..n], &mut gate[..n]);
    for (slot, &r) in TABLE.iter().zip(&order[..n]) {
        slot.store(r, Ordering::Relaxed);
    }
    for (slot, &g) in GATE.iter().zip(&gate[..n]) {
        slot.store(g, Ordering::Relaxed);
    }
    COUNT.store(n as u32, Ordering::Relaxed);
}

/// The exports with logic in ntdll, by `Nt*` name, and the private
/// implementations a raw call reaches instead of their exports (D1011).
fn private() -> [(&'static [u8], Service); PRIVATE_COUNT] {
    [
        (b"NtAllocateVirtualMemoryEx", code(crate::stubs::raw_NtAllocateVirtualMemoryEx as *const ())),
        (b"NtContinue", code(crate::except::raw_NtContinue as *const ())),
        (b"NtContinueEx", code(crate::except::raw_NtContinueEx as *const ())),
        (b"NtCreateSectionEx", code(crate::stubs::raw_NtCreateSectionEx as *const ())),
        (b"NtCreateThread", code(crate::thread::raw_NtCreateThread as *const ())),
        (b"NtCreateWorkerFactory", code(crate::thread::raw_NtCreateWorkerFactory as *const ())),
        (b"NtCreateUserProcess", code(crate::stubs::raw_NtCreateUserProcess as *const ())),
        (b"NtDelayExecution", code(crate::stubs::raw_NtDelayExecution as *const ())),
        (b"NtGetContextThread", code(crate::except::raw_NtGetContextThread as *const ())),
        (b"NtNotifyChangeDirectoryFile", code(crate::stubs::raw_NtNotifyChangeDirectoryFile as *const ())),
        (b"NtNotifyChangeKey", code(crate::stubs::raw_NtNotifyChangeKey as *const ())),
        (b"NtNotifyChangeMultipleKeys", code(crate::stubs::raw_NtNotifyChangeMultipleKeys as *const ())),
        (b"NtQueryDirectoryFileEx", code(crate::stubs::raw_NtQueryDirectoryFileEx as *const ())),
        (b"NtQueryDirectoryObject", code(crate::stubs::raw_NtQueryDirectoryObject as *const ())),
        (b"NtRaiseException", code(crate::except::raw_NtRaiseException as *const ())),
        (b"NtRaiseHardError", code(crate::stubs::raw_NtRaiseHardError as *const ())),
        (b"NtReleaseKeyedEvent", code(crate::stubs::raw_NtReleaseKeyedEvent as *const ())),
        (b"NtRemoveIoCompletionEx", code(crate::stubs::raw_NtRemoveIoCompletionEx as *const ())),
        (b"NtSetContextThread", code(crate::except::raw_NtSetContextThread as *const ())),
        (b"NtSetInformationProcess", code(crate::stubs::raw_NtSetInformationProcess as *const ())),
        (b"NtSignalAndWaitForSingleObject", code(crate::stubs::raw_NtSignalAndWaitForSingleObject as *const ())),
        (b"NtTerminateProcess", code(crate::stubs::raw_NtTerminateProcess as *const ())),
        (b"NtWaitForKeyedEvent", code(crate::stubs::raw_NtWaitForKeyedEvent as *const ())),
        (b"NtWaitForMultipleObjects", code(crate::stubs::raw_NtWaitForMultipleObjects as *const ())),
        (b"NtWaitForSingleObject", code(crate::stubs::raw_NtWaitForSingleObject as *const ())),
        (b"NtFlushInstallUILanguage", code(crate::uilang::raw_NtFlushInstallUILanguage as *const ())),
        (b"NtIsUILanguageComitted", code(crate::uilang::raw_NtIsUILanguageComitted as *const ())),
        (b"NtQueryDefaultUILanguage", code(crate::uilang::raw_NtQueryDefaultUILanguage as *const ())),
        (b"NtQueryInstallUILanguage", code(crate::uilang::raw_NtQueryInstallUILanguage as *const ())),
        (b"NtSetDefaultUILanguage", code(crate::uilang::raw_NtSetDefaultUILanguage as *const ())),
        (b"NtAllocateLocallyUniqueId", code(crate::misc::raw_NtAllocateLocallyUniqueId as *const ())),
    ]
}

const PRIVATE_COUNT: usize = 31;

/// Where each numbered export's raw call goes (D1011): by the `Nt*` name
/// its `Zw*` alias names, a private implementation (`order` rewritten to
/// its RVA) or the gate (`gate` the `Sysno` plus 1). An export in neither
/// keeps its own RVA.
fn classify(exports: &Exports, order: &mut [u32], gate: &mut [u32]) {
    let own = private();
    let original: [u32; CAPACITY] = {
        let mut o = [0u32; CAPACITY];
        o[..order.len()].copy_from_slice(order);
        o
    };
    for (name, export) in exports.iter() {
        let Some(rest) = name.strip_prefix(b"Zw") else { continue };
        let mut nt = [0u8; 128];
        if rest.len() + 2 > nt.len() {
            continue;
        }
        nt[..2].copy_from_slice(b"Nt");
        nt[2..2 + rest.len()].copy_from_slice(rest);
        let nt = &nt[..2 + rest.len()];
        let here = own.iter().find(|(n, _)| *n == nt).map(|&(_, f)| f);
        let to = if let Some(f) = here.or_else(|| crate::ntbase::private(nt).map(code)) {
            Some((rva(exports.image, f.cast()), 0))
        } else {
            SYSCALLS.iter().find(|r| r.name.as_bytes() == nt).map(|r| (export, r.nr as u32 + 1))
        };
        let Some((target, g)) = to else { continue };
        for (k, &r) in original[..order.len()].iter().enumerate() {
            if r == export {
                order[k] = target;
                gate[k] = g;
            }
        }
    }
}

/// A raw call that goes straight to the gate (D1011): number `nr`'s
/// `Sysno` with its argument count of the sixteen at `args`.
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
extern "system" fn raw_syscall_gate(nr: u32, args: GuestPtr<[u64; 16]>) -> u32 {
    let g = GATE.get(nr as usize).map_or(0, |g| g.load(Ordering::Relaxed));
    let Some(sysno) = g.checked_sub(1).and_then(Sysno::from_raw) else {
        return NtStatus::INVALID_SYSTEM_SERVICE.to_raw();
    };
    let argc = (sysno.desc().argc as usize).min(16);
    let args = args.read();
    ptr::gate_call(&RawCall::new(sysno, &args[..argc])).to_raw()
}

/// What raw `syscall` number `nr` calls: [`TO_GATE`], or NULL if there is no such number.
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
extern "system" fn raw_syscall_target(nr: u32) -> Service {
    if !BUILT.load(Ordering::Acquire) {
        let _one = BUILD.lock();
        if !BUILT.load(Ordering::Relaxed) {
            build();
            BUILT.store(true, Ordering::Release);
        }
    }
    if nr >= COUNT.load(Ordering::Relaxed) {
        return GuestPtr::null();
    }
    if GATE[nr as usize].load(Ordering::Relaxed) != 0 {
        return TO_GATE;
    }
    at(image(), TABLE[nr as usize].load(Ordering::Relaxed))
}

/// Numbers already logged: below 4096 by bit, the rest under one flag.
static LOGGED: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];
static LOGGED_HIGH: AtomicU32 = AtomicU32::new(0);

/// Bit 12 of a service number: the win32k table's, which Windows selects
/// with it (the number 0xFFFFFFFF of native run 50306002506 has it).
const WIN32K_TABLE: u32 = 0x1000;

/// `STATUS_FATAL_USER_CALLBACK_EXCEPTION`.
const FATAL_USER_CALLBACK_EXCEPTION: NtStatus = NtStatus(0xC000_041D);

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
    let mut h = HModule::NULL;
    let (name, out) = (GuestPtr::of(&mut us), GuestPtr::of(&mut h));
    crate::stubs::LdrGetDllHandle(GuestPtr::null(), GuestPtr::null(), name, out) == NtStatus::SUCCESS && !h.is_null()
}

/// The handler of `minwine_raw_syscall_callback`'s frame: an exception
/// that no vectored handler took goes to the unhandled-exception filter,
/// as the program's top-level filter saw it in native run 50469788426
/// (D982), and then ends the process with
/// `STATUS_FATAL_USER_CALLBACK_EXCEPTION`, as one in a Windows user
/// callback does (D977).
#[cfg_attr(not(windows), allow(dead_code))]
extern "system" fn raw_syscall_callback_handler(
    record: GuestPtr<ExceptionRecord>,
    _frame: GuestPtr<StackFrame>,
    context: GuestPtr<Context>,
    _dc: GuestPtr<DispatcherContext>,
) -> u32 {
    if except::unwinding(record) {
        return disposition::CONTINUE_SEARCH;
    }
    if except::unhandled_filter(ExceptionPointers { record, context }) == disposition::FILTER_CONTINUE_EXECUTION {
        return disposition::CONTINUE_EXECUTION;
    }
    except::log_unhandled(record, context);
    raw_syscall_callback_end()
}

/// The end of a user callback that cannot run (D977).
#[cfg_attr(not(windows), allow(dead_code))]
extern "system" fn raw_syscall_callback_end() -> ! {
    crate::stubs::NtTerminateProcess(Handle::CURRENT_PROCESS, FATAL_USER_CALLBACK_EXCEPTION);
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}
