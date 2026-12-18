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
//! (D975). A number with no export logs one line and returns
//! `STATUS_INVALID_SYSTEM_SERVICE`.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use guest_common::field;
use nt_types::NtStatus;
use pe_core::image::{IMAGE_DIRECTORY_ENTRY_EXPORT, ImageExportDirectory};

use crate::ptr::{self, GuestPtr, GuestSlice, addr_of};

// minwine_raw_syscall: entered from the SIGSYS handler, not called. The
// `push rcx` makes the address after the `syscall` the frame's return
// address, so unwinding from here reaches the code that issued it. The
// frame below keeps the register arguments, the number and the flags, and
// the export's stack arguments 5 to 16 copied from the caller's, as a call
// with 16 arguments has them.
#[cfg(windows)]
core::arch::global_asm!(
    r#"
    .text
    .globl minwine_raw_syscall
    .def minwine_raw_syscall; .scl 2; .type 32; .endef
    .p2align 4
minwine_raw_syscall:
    push rcx
    .def minwine_raw_syscall_frame; .scl 3; .type 32; .endef
minwine_raw_syscall_frame:
    .seh_proc minwine_raw_syscall_frame
    push rbp
    .seh_pushreg rbp
    mov rbp, rsp
    .seh_setframe rbp, 0
    .seh_endprologue
    cld
    sub rsp, 0xC0
    and rsp, -16
    mov [rbp - 48], r11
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
    mov rax, [rbp + 0x38]
    mov [rsp + 0x20], rax
    mov rax, [rbp + 0x40]
    mov [rsp + 0x28], rax
    mov rax, [rbp + 0x48]
    mov [rsp + 0x30], rax
    mov rax, [rbp + 0x50]
    mov [rsp + 0x38], rax
    mov rax, [rbp + 0x58]
    mov [rsp + 0x40], rax
    mov rax, [rbp + 0x60]
    mov [rsp + 0x48], rax
    mov rax, [rbp + 0x68]
    mov [rsp + 0x50], rax
    mov rax, [rbp + 0x70]
    mov [rsp + 0x58], rax
    mov rax, [rbp + 0x78]
    mov [rsp + 0x60], rax
    mov rax, [rbp + 0x80]
    mov [rsp + 0x68], rax
    mov rax, [rbp + 0x88]
    mov [rsp + 0x70], rax
    mov rax, [rbp + 0x90]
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
3:
    // As `sysret` leaves them (D975): RCX the address after the `syscall`,
    // R11 and RFLAGS the flags it was issued with (RF clear).
    mov rcx, [rbp + 8]
    mov r11, [rbp - 48]
    btr r11, 16
    push r11
    popfq
    mov rsp, rbp
    pop rbp
    ret
    .seh_endproc

    // rustc exports only Rust items (D12).
    .section .drectve,"yni"
    .ascii " -export:minwine_raw_syscall"
    "#,
    target = sym raw_syscall_target,
    unknown = sym raw_syscall_unknown,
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

/// A raw `syscall` number with no `Zw*` export: one log line per number,
/// then `STATUS_INVALID_SYSTEM_SERVICE`, as Windows returns for a number
/// past its table.
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
extern "system" fn raw_syscall_unknown(nr: u32) -> u32 {
    let first = match LOGGED.get(nr as usize / 64) {
        Some(w) => w.fetch_or(1 << (nr % 64), Ordering::Relaxed) & 1 << (nr % 64) == 0,
        None => LOGGED_HIGH.swap(1, Ordering::Relaxed) == 0,
    };
    if first {
        let mut hex = [0u8; 8];
        for (i, d) in hex.iter_mut().enumerate() {
            *d = b"0123456789ABCDEF"[(nr >> (28 - 4 * i) & 0xF) as usize];
        }
        guest_common::log::log(&[
            b"ntdll: raw syscall number 0x",
            &hex,
            b" names no Zw export; STATUS_INVALID_SYSTEM_SERVICE (D953)",
        ]);
    }
    NtStatus::INVALID_SYSTEM_SERVICE.to_raw()
}
