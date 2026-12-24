//! The WoW64 mode switch (D1125, D1128, D1129): 32-bit guest code runs in the
//! same host thread under the Linux 32-bit code selector `0x23`.
//!
//! - **Into 32-bit code** ([`enter_guest32`], [`call_entry32_rearmed`]):
//!   `minwine_call_entry32` saves the host's registers and the entry frame,
//!   as `minwine_call_entry` does, copies the 32-bit arguments to the
//!   32-bit stack, pushes the transition page's "back to 64" address as
//!   the return address, loads the thread's LDT selector into FS (whose base
//!   is the TEB32) and far-returns to `0x23`.
//! - **Back** (the function returns): the transition page far-jumps to
//!   `0x33` and on to `minwine_wow64_return`, which restores the host's FS
//!   base from the TEB64 and leaves through the entry frame.
//! - **A gate call** from 32-bit code: ECX holds the `RawCall`'s address;
//!   the transition page far-jumps to `minwine_wow64_gate`, which restores
//!   the host's FS base, keeps the guest's MXCSR and x87 control word, calls
//!   [`crate::gate::gate_entry_32`] and far-returns to the caller with FS
//!   reloaded.
//! - **A direct Vulkan call** from 32-bit code (D1169): ECX holds the address
//!   of the arguments and EDX the command; the page's third stub leads to
//!   `minwine_wow64_vulkan`, which runs the driver's function on the host's
//!   gate stack, without the gate.
//! - **With given registers** ([`load`], [`enter_start32`], D1190, D1191): a
//!   thread whose registers another one changed, and a thread's start, get
//!   all of them at once from one `iretq`.
//! - **Signals**: every handler minwine installs is reached through
//!   [`hook`]'s prologue. Where FS's base is below 4 GiB, the interrupted
//!   code had the TEB32 there: the prologue restores the host's base first
//!   and gives the TEB32 back after the handler.
//!
//! The host's FS base of a thread lives in its TEB64's `wow64_host_fs`, at
//! [`HOST_FS_FROM_TEB32`] from the TEB32 (the runtime asserts the offset).

use core::mem::offset_of;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::cell::Cell;
use std::io;

use nt_types::abi::{Context, Context32, XmmSaveArea32};

use crate::entry::{EntryError, GuestReturn, RawReturn, StartReturn};

/// The 32-bit user code selector (Linux's `__USER32_CS`).
pub const CS32: u16 = 0x23;
/// The flat data selector, for DS, ES and SS (`__USER_DS`).
pub const DS32: u16 = 0x2B;

/// Where the TEB64's `wow64_host_fs` is from the TEB32 (TEB32 = TEB64 +
/// 0x2000, D1124; the field is at 0x1938 of the TEB64, D1154).
pub const HOST_FS_FROM_TEB32: i64 = 0x1938 - 0x2000;

/// The transition page's 32-bit entry, which the page's first `u32` names
/// (D1128).
pub const ENTRY32_OFFSET: u32 = 0x40;
/// Its "back to 64" stub, the return address of every entry into 32-bit
/// code.
pub const RETURN32_OFFSET: u32 = 0x80;
/// Its entry for direct Vulkan calls, which the page's second `u32` names
/// (`nt_types::layout::VULKAN_ENTRY32`, D1169).
pub const VULKAN32_OFFSET: u32 = 0xC0;

/// Whether this process runs 32-bit code: the signal prologue only reads
/// FS's base (`rdfsbase`, which needs FSGSBASE, D1125) once it is set.
static ACTIVE: AtomicBool = AtomicBool::new(false);

/// The handler [`hook`] stands in front of, per signal number.
static TARGETS: [AtomicUsize; 65] = [const { AtomicUsize::new(0) }; 65];

/// The transition page's address (0: none), for the return address.
static PAGE: AtomicU32 = AtomicU32::new(0);

thread_local! {
    /// This thread's FS selector for 32-bit code (0: none).
    static SELECTOR: Cell<u16> = const { Cell::new(0) };
}

core::arch::global_asm!(
    // minwine_call_entry32(entry rdi, stack_top rsi, args rdx, count rcx,
    // fs r8 (bit 32: re-arm the gate), return32 r9) -> RawReturn.
    ".text",
    ".p2align 4",
    ".globl minwine_call_entry32",
    ".hidden minwine_call_entry32",
    ".type minwine_call_entry32,@function",
    "minwine_call_entry32:",
    ".cfi_startproc",
    "push rbp",
    ".cfi_def_cfa_offset 16",
    ".cfi_offset rbp, -16",
    "mov rbp, rsp",
    ".cfi_def_cfa_register rbp",
    "push rbx",
    ".cfi_offset rbx, -24",
    "push r12",
    ".cfi_offset r12, -32",
    "push r13",
    ".cfi_offset r13, -40",
    "push r14",
    ".cfi_offset r14, -48",
    "push r15",
    ".cfi_offset r15, -56",
    "mov rax, qword ptr [rip + minwine_entry_frame@GOTTPOFF]",
    "push qword ptr fs:[rax]",
    "mov r10, qword ptr [rip + minwine_gate_stack@GOTTPOFF]",
    "push qword ptr fs:[r10]",
    "mov qword ptr fs:[rax], rsp",
    "bt r8, 32",
    "jnc 3f",
    "lea r11, [rsp - 64]",
    "and r11, -16",
    "mov qword ptr fs:[r10], r11",
    "3:",
    // The arguments, below the stack top, 16-byte aligned, then the
    // return address.
    "mov r11, rcx",
    "lea rax, [r11 * 4]",
    "mov r10, rsi",
    "sub r10, rax",
    "and r10, -16",
    "xor ecx, ecx",
    "5:",
    "cmp rcx, r11",
    "jae 6f",
    "mov eax, dword ptr [rdx + rcx * 4]",
    "mov dword ptr [r10 + rcx * 4], eax",
    "inc rcx",
    "jmp 5b",
    "6:",
    "sub r10, 4",
    "mov dword ptr [r10], r9d",
    "mov rsp, r10",
    "mov eax, {ds}",
    "mov ds, eax",
    "mov es, eax",
    // From here FS is the guest's: no thread-local access.
    "movzx eax, r8w",
    "mov fs, eax",
    "push {cs32}",
    "push rdi",
    "cld",
    ".byte 0x48, 0xCB", // retfq
    ".cfi_endproc",
    ".size minwine_call_entry32, .-minwine_call_entry32",
    // The transition page's "back to 64" lands here: EAX is the result.
    ".p2align 4",
    ".globl minwine_wow64_return",
    ".hidden minwine_wow64_return",
    ".type minwine_wow64_return,@function",
    "minwine_wow64_return:",
    "mov r11d, eax",
    "mov eax, dword ptr fs:[0x18]",
    "mov rax, qword ptr [rax - {host_fs}]",
    "wrfsbase rax",
    "mov rcx, qword ptr [rip + minwine_entry_frame@GOTTPOFF]",
    "mov rsp, qword ptr fs:[rcx]",
    "mov eax, r11d",
    "xor edx, edx",
    "cld",
    "jmp minwine_entry_epilogue",
    ".size minwine_wow64_return, .-minwine_wow64_return",
    // `on_park` sends a thread that another one ends from 32-bit code here
    // (D1154): RDI is `minwine_exit_to_entry`'s, FS the guest's.
    ".p2align 4",
    ".globl minwine_wow64_exit",
    ".hidden minwine_wow64_exit",
    ".type minwine_wow64_exit,@function",
    "minwine_wow64_exit:",
    "mov eax, dword ptr fs:[0x18]",
    "mov rax, qword ptr [rax - {host_fs}]",
    "wrfsbase rax",
    "jmp minwine_exit_to_entry",
    ".size minwine_wow64_exit, .-minwine_wow64_exit",
    // The transition page's gate stub lands here: ECX is the RawCall's
    // address, [ESP] the 32-bit caller's return address.
    ".p2align 4",
    ".globl minwine_wow64_gate",
    ".hidden minwine_wow64_gate",
    ".type minwine_wow64_gate,@function",
    "minwine_wow64_gate:",
    "xor r15d, r15d",
    "4:",
    "mov esp, esp",
    "mov ecx, ecx",
    "mov r13d, fs",
    "mov eax, dword ptr fs:[0x18]",
    "mov rax, qword ptr [rax - {host_fs}]",
    "wrfsbase rax",
    "mov r12, rsp",
    "and rsp, -16",
    "sub rsp, 16",
    "stmxcsr dword ptr [rsp]",
    "fnstcw word ptr [rsp + 4]",
    "call {gate}",
    "ldmxcsr dword ptr [rsp]",
    "fldcw word ptr [rsp + 4]",
    "mov rsp, r12",
    "mov fs, r13d",
    "mov r14d, dword ptr [rsp]",
    "and edx, {foreign}",
    "or r15d, edx",
    "jnz 5f",
    "add rsp, 4",
    "push {cs32}",
    "push r14",
    ".byte 0x48, 0xCB", // retfq
    // With flags to set again (D1219): with AC the far return would read
    // the 32-bit stack unaligned, so the jump goes through an aligned
    // pointer below it. TF traps at the jump's target.
    "5:",
    "lea r8, [rsp - 64]",
    "and r8, -16",
    "mov dword ptr [r8], r14d",
    "mov dword ptr [r8 + 4], {cs32}",
    "add rsp, 4",
    "pushfq",
    "or dword ptr [rsp], r15d",
    "popfq",
    "jmp fword ptr [r8]",
    ".size minwine_wow64_gate, .-minwine_wow64_gate",
    // The transition page's Vulkan stub lands here (D1169): ECX is the
    // address of the arguments' slots, EDX the command, [ESP] the 32-bit
    // caller's return address. The answer is in EDX:EAX, what became of the
    // call in ECX. The gate stack is not marked as taken: no guest code runs
    // before the return. A thread inside a gate call's nested guest code has
    // the stack re-armed below that call.
    ".p2align 4",
    ".globl minwine_wow64_vulkan",
    ".hidden minwine_wow64_vulkan",
    ".type minwine_wow64_vulkan,@function",
    "minwine_wow64_vulkan:",
    "mov esp, esp",
    "mov ecx, ecx",
    // `wrfsbase` of the TEB32 on the way back, without a load of the
    // selector, measured slower (D1169).
    "mov r13d, fs",
    "mov r8d, dword ptr fs:[0x18]",
    "mov rax, qword ptr [r8 - {host_fs}]",
    "wrfsbase rax",
    "mov r12, rsp",
    "mov rax, qword ptr [rip + minwine_gate_stack@GOTTPOFF]",
    "mov r9, qword ptr fs:[rax]",
    "xor eax, eax",
    "test r9, r9",
    "jz 2f",
    "mov rsp, r9",
    // SysV code does not keep these two; it keeps EBX, EBP, R12 and R13.
    "push rdi",
    "push rsi",
    "cld",
    "mov edi, edx",
    "mov rsi, rcx",
    "lea rdx, [r8 - 0x2000]",
    "call {vulkan}",
    "pop rsi",
    "pop rdi",
    "mov ecx, edx",
    "mov rdx, rax",
    "shr rdx, 32",
    "3:",
    "mov rsp, r12",
    "mov fs, r13d",
    "mov r14d, dword ptr [rsp]",
    "add rsp, 4",
    "push {cs32}",
    "push r14",
    ".byte 0x48, 0xCB", // retfq
    "2:",
    "xor ecx, ecx",
    "xor edx, edx",
    "jmp 3b",
    ".size minwine_wow64_vulkan, .-minwine_wow64_vulkan",
    // The gate for a call made with the trap flag set (D982, D1190): the
    // fault handler resumes here. The return sets the flag again, so that
    // the program's next step is at the return address.
    ".p2align 4",
    ".globl minwine_wow64_gate_stepped",
    ".hidden minwine_wow64_gate_stepped",
    ".type minwine_wow64_gate_stepped,@function",
    "minwine_wow64_gate_stepped:",
    "mov r15d, 0x100",
    "jmp 4b",
    ".size minwine_wow64_gate_stepped, .-minwine_wow64_gate_stepped",
    // minwine_wow64_start(registers rdi) -> RawReturn: `minwine_call_entry32`
    // for a thread's start with given registers (D1191). The entry frame is
    // the same, so the thread's end leaves through it.
    ".p2align 4",
    ".globl minwine_wow64_start",
    ".hidden minwine_wow64_start",
    ".type minwine_wow64_start,@function",
    "minwine_wow64_start:",
    ".cfi_startproc",
    "push rbp",
    ".cfi_def_cfa_offset 16",
    ".cfi_offset rbp, -16",
    "mov rbp, rsp",
    ".cfi_def_cfa_register rbp",
    "push rbx",
    ".cfi_offset rbx, -24",
    "push r12",
    ".cfi_offset r12, -32",
    "push r13",
    ".cfi_offset r13, -40",
    "push r14",
    ".cfi_offset r14, -48",
    "push r15",
    ".cfi_offset r15, -56",
    "mov rax, qword ptr [rip + minwine_entry_frame@GOTTPOFF]",
    "push qword ptr fs:[rax]",
    "mov r10, qword ptr [rip + minwine_gate_stack@GOTTPOFF]",
    "push qword ptr fs:[r10]",
    "mov qword ptr fs:[rax], rsp",
    ".cfi_endproc",
    // Falls through: minwine_wow64_load(registers rdi) -> !. The registers
    // are a `Registers32`; the stack is left where it is.
    ".globl minwine_wow64_load",
    ".hidden minwine_wow64_load",
    "minwine_wow64_load:",
    "fxrstor [rdi]",
    "lea rsp, [rdi + {iret}]",
    "mov eax, {ds}",
    "mov ds, eax",
    "mov es, eax",
    // From here FS is the guest's: no thread-local access.
    "mov eax, dword ptr [rdi + {general} + 28]",
    "mov fs, eax",
    "mov eax, dword ptr [rdi + {general}]",
    "mov ecx, dword ptr [rdi + {general} + 4]",
    "mov edx, dword ptr [rdi + {general} + 8]",
    "mov ebx, dword ptr [rdi + {general} + 12]",
    "mov ebp, dword ptr [rdi + {general} + 16]",
    "mov esi, dword ptr [rdi + {general} + 20]",
    "mov edi, dword ptr [rdi + {general} + 24]",
    "iretq",
    ".size minwine_wow64_start, .-minwine_wow64_start",
    // Every signal minwine handles comes here first (`hook`): RDI is the
    // signal number, RSI the siginfo, RDX the ucontext.
    ".p2align 4",
    ".globl minwine_wow64_signal",
    ".hidden minwine_wow64_signal",
    ".type minwine_wow64_signal,@function",
    "minwine_wow64_signal:",
    // The kernel leaves a handler the program's AC (D1219): an unaligned
    // access in it would raise signals for ever. `sigreturn` sets it again.
    // NT, which `sigreturn` would not, does the handler no harm.
    "pushfq",
    "test dword ptr [rsp], 0x40000",
    "jnz 3f",
    "4:",
    "add rsp, 8",
    "lea rax, [rip + {targets}]",
    "mov rax, qword ptr [rax + rdi * 8]",
    "cmp byte ptr [rip + {active}], 0",
    "je 2f",
    "rdfsbase rcx",
    "mov r8, rcx",
    "shr r8, 32",
    "jnz 2f",
    // FS's base is the TEB32: the host's base for the handler, the TEB32
    // again after it.
    "push rbx",
    "push r12",
    "push r13",
    "mov rbx, rcx",
    "mov rcx, qword ptr [rcx - {host_fs}]",
    "wrfsbase rcx",
    "call rax",
    "wrfsbase rbx",
    "pop r13",
    "pop r12",
    "pop rbx",
    "ret",
    "2:",
    "jmp rax",
    "3:",
    "and dword ptr [rsp], 0xFFFBFFFF",
    "popfq",
    "sub rsp, 8",
    "jmp 4b",
    ".size minwine_wow64_signal, .-minwine_wow64_signal",
    ds = const DS32,
    cs32 = const CS32,
    host_fs = const -HOST_FS_FROM_TEB32,
    foreign = const crate::gate::FOREIGN_FLAGS,
    gate = sym crate::gate::gate_entry_32,
    vulkan = sym crate::vulkan::x86::direct,
    targets = sym TARGETS,
    active = sym ACTIVE,
    iret = const offset_of!(Registers32, iret),
    general = const offset_of!(Registers32, general),
);

/// What `minwine_wow64_load` puts in the CPU.
#[repr(C, align(16))]
struct Registers32 {
    fx: XmmSaveArea32,
    /// EIP, CS, EFLAGS, ESP and SS, as `iretq` pops them.
    iret: [u64; 5],
    /// EAX, ECX, EDX, EBX, EBP, ESI, EDI and the FS selector.
    general: [u32; 8],
}

impl Registers32 {
    /// The registers of `c` ([`Context::X86`]) for the calling thread.
    fn new(c: &Context) -> Registers32 {
        // A reserved MXCSR bit would make the load fault in host code: the
        // CPU's mask says which exist (0: the first SSE processors' mask).
        let mask = match crate::fp::save().mx_csr_mask {
            0 => 0xFFBF,
            m => m,
        };
        let fx = XmmSaveArea32 { mx_csr: c.mx_csr & mask, mx_csr_mask: mask, reserved4: [0; 96], ..c.flt_save };
        let flags = Context32::user_eflags(c.eflags);
        let low = |v: u64| v & 0xFFFF_FFFF;
        Registers32 {
            fx,
            iret: [low(c.rip), CS32.into(), flags.into(), low(c.rsp), DS32.into()],
            general: [c.rax, c.rcx, c.rdx, c.rbx, c.rbp, c.rsi, c.rdi, SELECTOR.with(Cell::get).into()]
                .map(|v| v as u32),
        }
    }
}

unsafe extern "sysv64" {
    fn minwine_call_entry32(entry: u64, stack_top: u64, args: *const u32, count: u64, fs: u64, ret32: u64)
    -> RawReturn;
    fn minwine_wow64_gate();
    fn minwine_wow64_vulkan();
    fn minwine_wow64_gate_stepped();
    fn minwine_wow64_start(registers: *const Registers32) -> RawReturn;
    fn minwine_wow64_load(registers: *const Registers32) -> !;
    fn minwine_wow64_return();
    fn minwine_wow64_exit();
    fn minwine_wow64_signal();
}

/// The bytes of the transition page at `page` (D1128): its first `u32` is
/// the 32-bit entry's address, its second the Vulkan entry's (D1169). They and
/// the "back to 64" stub far-jump to `0x33` stubs on the page, which jump on
/// to the host.
pub fn transition_page(page: u32) -> Vec<u8> {
    let mut p = vec![0xCCu8; 4096];
    p[..4].copy_from_slice(&(page + ENTRY32_OFFSET).to_le_bytes()); // byte-offset: the page's entry word (D1128)
    p[4..8].copy_from_slice(&(page + VULKAN32_OFFSET).to_le_bytes()); // byte-offset: the page's Vulkan word (D1169)
    let mut put = |at: u32, target: u64| {
        let at = at as usize;
        // jmp far 0x33:page+at+0x10
        p[at] = 0xEA;
        p[at + 1..at + 5].copy_from_slice(&(page + at as u32 + 0x10).to_le_bytes()); // byte-offset: instruction encoding
        p[at + 5..at + 7].copy_from_slice(&0x33u16.to_le_bytes()); // byte-offset: instruction encoding
        // movabs r11, target; jmp r11
        let s = at + 0x10;
        p[s..s + 2].copy_from_slice(&[0x49, 0xBB]);
        p[s + 2..s + 10].copy_from_slice(&target.to_le_bytes()); // byte-offset: instruction encoding
        p[s + 10..s + 13].copy_from_slice(&[0x41, 0xFF, 0xE3]);
    };
    put(ENTRY32_OFFSET, minwine_wow64_gate as *const () as usize as u64);
    put(RETURN32_OFFSET, minwine_wow64_return as *const () as usize as u64);
    put(VULKAN32_OFFSET, minwine_wow64_vulkan as *const () as usize as u64);
    p
}

/// Use the transition page at `page` from now on, and turn the signal
/// prologue on: the process runs 32-bit code.
pub fn activate(page: u32) {
    PAGE.store(page, Ordering::Release);
    ACTIVE.store(true, Ordering::Release);
}

/// Is `rip` on the transition page? With CS 0x33 it is the gate's own code
/// (D1190), in the guest range as it is.
pub(crate) fn on_page(rip: u64) -> bool {
    let page = u64::from(PAGE.load(Ordering::Relaxed));
    page != 0 && (page..page + 4096).contains(&rip)
}

/// Where a gate call goes on that the single step of the program's trap flag
/// interrupted at `rip` in the page's 64-bit half (D982): the gate's stepped
/// twin. `None` for a return to the host.
pub(crate) fn stepped_gate(rip: u64) -> Option<u64> {
    (rip == u64::from(PAGE.load(Ordering::Relaxed) + ENTRY32_OFFSET + 0x10))
        .then_some(minwine_wow64_gate_stepped as *const () as usize as u64)
}

/// Go on in 32-bit code with the registers `c` ([`Context::X86`]), leaving
/// the frames of the host stack below the caller's gate call behind.
///
/// # Safety
///
/// The calling thread runs 32-bit code, is marked as outside host code, and
/// is on its gate stack in a call that `crate::gate::abandon_call` has given
/// up; no frame it leaves has anything to drop.
pub(crate) unsafe fn load(c: &Context) -> ! {
    let registers = Registers32::new(c);
    // SAFETY: `registers` is live: nothing uses the gate stack until 32-bit
    // code, which the `iretq` starts, calls the gate again. The selectors
    // are user code's and data's, the flags and MXCSR are ones that load,
    // and the FS selector is this thread's. EIP and ESP may be anything: a
    // bad one faults in 32-bit code.
    unsafe { minwine_wow64_load(&raw const registers) }
}

/// [`crate::entry::exit_address`] for a thread interrupted in 32-bit code.
pub(crate) fn exit_address() -> u64 {
    minwine_wow64_exit as *const () as usize as u64
}

/// The host's FS base of the calling thread, for its TEB64's
/// `wow64_host_fs`.
pub fn host_fs_base() -> io::Result<u64> {
    let mut base = 0u64;
    // SAFETY: ARCH_GET_FS writes the calling thread's FS base to `base`, a
    // live u64.
    let r = unsafe { libc::syscall(libc::SYS_arch_prctl, 0x1003, &mut base as *mut u64) };
    if r != 0 { Err(io::Error::last_os_error()) } else { Ok(base) }
}

/// Whether the host can run 32-bit code at all (D1125): the kernel lets user
/// code use FSGSBASE.
pub fn host_supports_wow64() -> bool {
    // SAFETY: getauxval only reads the auxiliary vector.
    let hwcap2 = unsafe { libc::getauxval(libc::AT_HWCAP2) };
    // HWCAP2_FSGSBASE
    hwcap2 & 2 != 0
}

/// LDT entries in use, one bit each.
static LDT_USED: [AtomicU32; 256] = [const { AtomicU32::new(0) }; 256];

/// An LDT entry whose base is a thread's TEB32 (D1125): its selector goes in
/// FS while the thread runs 32-bit code. The entry is freed on drop.
#[derive(Debug)]
pub struct LdtEntry {
    index: u32,
}

#[repr(C)]
struct UserDesc {
    entry_number: u32,
    base_addr: u32,
    limit: u32,
    flags: u32,
}

impl LdtEntry {
    /// A data entry for `[base, base + len)`, 32-bit, writable.
    pub fn new(base: u32, len: u32) -> io::Result<LdtEntry> {
        let index = (1..8192u32)
            .find(|&i| {
                let bit = 1u32 << (i % 32);
                LDT_USED[(i / 32) as usize].fetch_or(bit, Ordering::AcqRel) & bit == 0
            })
            .ok_or_else(|| io::Error::from_raw_os_error(libc::ENOSPC))?;
        // seg_32bit = 1, contents = data, writable, byte granularity,
        // present, useable = 1.
        let desc = UserDesc { entry_number: index, base_addr: base, limit: len - 1, flags: 1 | 1 << 6 };
        // SAFETY: modify_ldt(1, desc, size) reads one `struct user_desc`
        // from `desc`, a live value of that layout.
        let r = unsafe {
            libc::syscall(libc::SYS_modify_ldt, 1, &desc as *const UserDesc, core::mem::size_of::<UserDesc>())
        };
        if r != 0 {
            let e = io::Error::last_os_error();
            LDT_USED[(index / 32) as usize].fetch_and(!(1 << (index % 32)), Ordering::AcqRel);
            return Err(e);
        }
        Ok(LdtEntry { index })
    }

    /// Its selector: the index, the LDT bit and privilege level 3.
    pub fn selector(&self) -> u16 {
        (self.index << 3 | 4 | 3) as u16
    }

    /// Make it the calling thread's FS for 32-bit code.
    pub fn use_on_this_thread(&self) {
        SELECTOR.with(|s| s.set(self.selector()));
    }
}

impl Drop for LdtEntry {
    fn drop(&mut self) {
        SELECTOR.with(|s| {
            if s.get() == self.selector() {
                s.set(0);
            }
        });
        // An empty entry (all zero, `useable` clear).
        let desc = UserDesc { entry_number: self.index, base_addr: 0, limit: 0, flags: 1 << 5 | 1 << 3 };
        // SAFETY: as in `new`.
        let _ = unsafe {
            libc::syscall(libc::SYS_modify_ldt, 1, &desc as *const UserDesc, core::mem::size_of::<UserDesc>())
        };
        LDT_USED[(self.index / 32) as usize].fetch_and(!(1 << (self.index % 32)), Ordering::AcqRel);
    }
}

/// Install `handler` for `sig` behind the WoW64 prologue: the address to
/// give `sigaction`.
pub(crate) fn hook(sig: i32, handler: extern "C" fn(i32, *mut core::ffi::c_void, *mut core::ffi::c_void)) -> usize {
    TARGETS[sig as usize].store(handler as usize, Ordering::Release);
    minwine_wow64_signal as *const () as usize
}

/// The address checks of a 32-bit entry: `entry` and the stack below 4 GiB
/// in the guest range.
fn check_entry32(entry: u32, stack_top: u32, args: usize) -> Result<(), EntryError> {
    let (start, end) = crate::mm::guest_range().ok_or(EntryError::NoGuestRange)?;
    if !(start..end).contains(&u64::from(entry)) {
        return Err(EntryError::EntryOutsideGuest(entry.into()));
    }
    let need = args as u64 * 4 + 32;
    if !stack_top.is_multiple_of(16) || u64::from(stack_top) > end || u64::from(stack_top) < start + need {
        return Err(EntryError::BadStack(stack_top.into()));
    }
    if args > 16 {
        return Err(EntryError::TooManyArguments(args));
    }
    Ok(())
}

fn raw_call32(entry: u32, stack_top: u32, args: &[u32], rearm: bool) -> Result<GuestReturn, EntryError> {
    check_entry32(entry, stack_top, args.len())?;
    let page = PAGE.load(Ordering::Acquire);
    let sel = SELECTOR.with(Cell::get);
    if page == 0 || sel == 0 {
        return Err(EntryError::NoGuestRange);
    }
    let fs = u64::from(sel) | u64::from(rearm) << 32;
    let ret32 = u64::from(page + RETURN32_OFFSET);
    // A thread starts with Windows' x87 control word: a 32-bit program
    // computes on that unit. A callback keeps what the program set.
    let host_cw = crate::fp::x87_control();
    if !rearm {
        crate::fp::load_x87_control(nt_types::abi::Context::DEFAULT_FPU_CW);
    }
    let (stack, count) = (u64::from(stack_top), args.len() as u64);
    // SAFETY: `entry` and the stack lie in the guest range below 4 GiB
    // (checked), where no Rust object lives; `args` is a live slice of
    // `args.len()` words. The guest code is trusted to honour the 32-bit
    // convention (EBX, ESI, EDI, EBP preserved) or to leave through the
    // gate's exit path, as for 64-bit entries (`crate::entry::call_entry`,
    // plan §2). The thread's FS selector names an LDT entry whose base is
    // its TEB32, and its TEB64 holds the host's FS base.
    let call = || unsafe { minwine_call_entry32(u64::from(entry), stack, args.as_ptr(), count, fs, ret32) };
    let v = crate::entry::in_guest(crate::park::Place::Enter, call);
    if !rearm {
        crate::fp::load_x87_control(host_cw);
    }
    Ok(GuestReturn::from_raw(v.unwrap_or(RawReturn { value: 0, kind: 0 })))
}

/// Call 32-bit guest code at `entry` with `args` (pushed right to left, as
/// `stdcall` and `cdecl` take them) on the stack whose top is `stack_top`,
/// outside any gate call. Its EAX comes back as [`GuestReturn::Returned`].
pub fn enter_guest32(entry: u32, stack_top: u32, args: &[u32]) -> Result<GuestReturn, EntryError> {
    raw_call32(entry, stack_top, args, false)
}

/// A 32-bit thread's own code, with the registers `c` ([`Context::X86`],
/// D1191), which are those of [`crate::park::ParkState::set_start`]:
/// `crate::entry::enter_start` for 32-bit code.
pub fn enter_start32(c: &Context) -> Result<StartReturn, EntryError> {
    let (start, end) = crate::mm::guest_range().ok_or(EntryError::NoGuestRange)?;
    if PAGE.load(Ordering::Acquire) == 0 || SELECTOR.with(Cell::get) == 0 {
        return Err(EntryError::NoGuestRange);
    }
    // A bad EIP faults in 32-bit code, but the exception needs a stack.
    if !(start..end).contains(&(c.rsp & 0xFFFF_FFFF)) {
        return Err(EntryError::BadStack(c.rsp));
    }
    let registers = Registers32::new(c);
    let host_cw = crate::fp::x87_control();
    // SAFETY: `registers` lives until the call returns, through the entry
    // frame it makes. The rest as in `load` and `raw_call32`.
    let v = crate::entry::in_guest(crate::park::Place::Start, || unsafe { minwine_wow64_start(&raw const registers) });
    crate::fp::load_x87_control(host_cw);
    Ok(StartReturn::of(v))
}

/// [`enter_guest32`] from inside a gate call, the gate re-armed below the
/// current host frame (`crate::gate::call_nested32`).
pub(crate) fn call_entry32_rearmed(entry: u32, stack_top: u32, args: &[u32]) -> Result<GuestReturn, EntryError> {
    raw_call32(entry, stack_top, args, true)
}

#[cfg(test)]
mod park_tests;
#[cfg(test)]
mod tests;
