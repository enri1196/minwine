//! Activation contexts (D315) over compiled contexts (D313).
//!
//! A context is a reference-counted object on the process heap; its handle
//! is its address, as on Windows. NULL stands for the process default
//! context (`PEB.ActivationContextData`), and the system default context
//! (`PEB.SystemDefaultActivationContextData`) answers lookups the others do
//! not. Each thread's activation stack hangs off
//! `TEB.ActivationContextStackPointer`; an activation frame holds no
//! reference (run r1), except a new thread's inherited frame, which owns
//! the one its creator took (D685). `RtlFreeThreadActivationContextStack`
//! frees a thread's stack when it exits. A `DllMain(DLL_THREAD_ATTACH)`
//! runs under a frame of NULL (D687), through `minwine_call_init_routine`.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use manifest::blob::{self, Blob, Found};
use nt_types::NtStatus;
use nt_types::layout::{peb as p, teb as t};

use crate::heap::HeapBlock;
use crate::ptr::{self, read_u16, read_u32, read_u64, write_u32, write_u64};

/// A context object.
mod obj {
    pub const MAGIC: u64 = 0;
    pub const FLAGS: u64 = 4;
    pub const REFS: u64 = 8;
    pub const BLOB: u64 = 16;
    pub const LEN: u64 = 24;
    pub const OWNED: u64 = 32;
    pub const SIZE: u64 = 40;
}
const MAGIC: u32 = u32::from_le_bytes(*b"mwCX");
const ZOMBIE: u32 = 1;
/// The process and system defaults: never freed.
const STATIC: u32 = 2;

/// The activation stack (`ACTIVATION_CONTEXT_STACK`'s fields that run r1
/// showed) and a frame.
mod st {
    pub const ACTIVE: u64 = 0;
    pub const FLAGS: u64 = 0x18;
    pub const NEXT_SEQ: u64 = 0x1C;
    pub const ID: u64 = 0x20;
    pub const SIZE: u64 = 0x28;
}
/// A frame: Windows' `RTL_ACTIVATION_CONTEXT_STACK_FRAME` (phnt `ntsxs.h`:
/// `Previous`, `ActivationContext`, `ULONG Flags`; 0x18 bytes), which a
/// program reaches through `TEB.ActivationContextStackPointer`, then
/// minwine's cookie after it (D683), at 0x18 where Windows keeps the
/// frame's cookie too (D684).
mod fr {
    pub const PREV: u64 = 0;
    pub const CTX: u64 = 8;
    pub const FLAGS: u64 = 0x10;
    /// What Windows writes in `Flags` of each frame `ActivateActCtx` pushes:
    /// 0x28 in both frames of native run r4 (D684). 0x8 is phnt's
    /// `RTL_ACTIVATION_CONTEXT_STACK_FRAME_FLAG_HEAP_ALLOCATED`; phnt names
    /// no 0x20.
    pub const PUSHED: u32 = 0x28;
    /// phnt's `RTL_ACTIVATION_CONTEXT_STACK_FRAME_FLAG_RELEASE_ON_DEACTIVATION`
    /// (0x1) and `_NO_DEACTIVATE` (0x2): Windows' `Flags` of a new thread's
    /// inherited frame is 0x2B (native run r5, D686), the frame that owns
    /// its creator's reference (D685). minwine reads 0x1 as "owns its
    /// reference"; 0x2 is written as observed and gives no behaviour.
    pub const RELEASE_ON_DEACTIVATION: u32 = 0x1;
    pub const NO_DEACTIVATE: u32 = 0x2;
    /// Windows' `Flags` of the frame of NULL on top while a DLL's
    /// `DllMain(DLL_THREAD_ATTACH)` runs (native run r6, D687). phnt names
    /// no 0x20 bit; written as observed, it gives no behaviour.
    pub const INIT_ROUTINE: u32 = 0x20;
    /// Windows' frame ends here.
    pub const HEADER: u64 = 0x18;
    /// minwine's: the cookie `push` returned for this frame.
    pub const COOKIE: u64 = HEADER;
    pub const SIZE: u64 = HEADER + 8;
}

/// `RTL_ACTIVATE_ACTIVATION_CONTEXT_EX_FLAG_RELEASE_ON_STACK_DEALLOCATION`.
const ACTIVATE_EX_RELEASE_ON_STACK_DEALLOCATION: u32 = 1;

static PROCESS: AtomicU64 = AtomicU64::new(0);
static SYSTEM: AtomicU64 = AtomicU64::new(0);
static NEXT_STACK: AtomicU32 = AtomicU32::new(1);

const INVALID_HANDLE: u64 = u64::MAX;
const STATUS_INVALID_PARAMETER_3: u32 = 0xC000_00F1;
const STATUS_SXS_SECTION_NOT_FOUND: u32 = 0xC015_0001;
const STATUS_SXS_INVALID_ACTCTXDATA_FORMAT: u32 = 0xC015_0003;
const STATUS_SXS_KEY_NOT_FOUND: u32 = 0xC015_0008;
const STATUS_SXS_EARLY_DEACTIVATION: u32 = 0xC015_000F;

/// `RTL_QUERY_ACTIVATION_CONTEXT_FLAG_*`.
pub const QUERY_USE_ACTIVE: u32 = 1;
pub const QUERY_IS_HMODULE: u32 = 2;
pub const QUERY_IS_ADDRESS: u32 = 4;
pub const QUERY_NO_ADDREF: u32 = 0x8000_0000;

/// `FIND_ACTCTX_SECTION_KEY_RETURN_*`.
const FIND_RETURN_HACTCTX: u32 = 1;
const FIND_RETURN_FLAGS: u32 = 2;
const FIND_RETURN_METADATA: u32 = 4;

/// A context object over the blob at `blob_addr`, which it frees in
/// `release` when `owned`; the program's or a static slot's once handed
/// out with `into_raw`.
fn new_object(blob_addr: u64, len: u64, owned: bool, flags: u32) -> Option<HeapBlock> {
    let b = HeapBlock::new_zeroed(obj::SIZE)?;
    let o = b.addr();
    write_u32(o + obj::MAGIC, MAGIC);
    write_u32(o + obj::FLAGS, flags);
    write_u32(o + obj::REFS, 1);
    write_u64(o + obj::BLOB, blob_addr);
    write_u64(o + obj::LEN, len);
    write_u64(o + obj::OWNED, owned as u64);
    Some(b)
}

/// A compiled context at `addr`, if it is one. Only for the PEB's
/// contexts, which nothing frees or changes while the process runs:
/// `RtlCreateActivationContext` checks its own copy of the program's data
/// instead.
fn blob_at(addr: u64) -> Option<(u64, u64)> {
    if addr == 0 {
        return None;
    }
    let len = read_u32(addr + 8) as u64;
    Blob::new(ptr::bytes(addr, len as usize)).ok().map(|_| (addr, len))
}

/// A copy of the compiled context the program passes at `data`, checked
/// once copied, so the program cannot change it between the check and the
/// copy (D683): the copy and its checked length. The header is copied and
/// checked first, as `Blob::new` would, so data that is no compiled context
/// is refused before its total size is believed.
fn copy_blob(data: u64) -> Result<(HeapBlock, u64), u32> {
    let mut head = [0u8; blob::HEADER];
    for (i, b) in head.iter_mut().enumerate() {
        *b = ptr::read_u8(data + i as u64);
    }
    let word = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    if word(0) != blob::MAGIC || word(4) != blob::VERSION || word(12) as usize != blob::SECTIONS {
        return Err(STATUS_SXS_INVALID_ACTCTXDATA_FORMAT);
    }
    let len = u64::from(word(8));
    if len < blob::HEADER as u64 {
        return Err(STATUS_SXS_INVALID_ACTCTXDATA_FORMAT);
    }
    let copy = HeapBlock::new(len).ok_or(NtStatus::NO_MEMORY.to_raw())?;
    ptr::copy(copy.addr(), data, len);
    // The copy is this function's alone until it returns.
    let checked = Blob::new(ptr::bytes(copy.addr(), len as usize)).map_err(|_| STATUS_SXS_INVALID_ACTCTXDATA_FORMAT)?;
    let len = checked.len() as u64;
    Ok((copy, len))
}

/// The process default's object: made from the PEB at attach, or later
/// when `CreateActCtx` with `ACTCTX_FLAG_SET_PROCESS_DEFAULT` names one in a
/// process that had none (fixture run r1).
fn process_obj() -> u64 {
    let o = PROCESS.load(Ordering::Acquire);
    if o != 0 {
        return o;
    }
    let field = crate::peb() + p::ACTIVATION_CONTEXT_DATA as u64;
    let Some((addr, len)) = blob_at(read_u64(field)) else { return 0 };
    let Some(n) = new_object(addr, len, false, STATIC) else { return 0 };
    match PROCESS.compare_exchange(0, n.addr(), Ordering::AcqRel, Ordering::Acquire) {
        // The process default's for the rest of the process.
        Ok(_) => n.into_raw(),
        Err(other) => other,
    }
}

/// Process initialization (ntdll's attach): the defaults from the PEB.
pub(crate) fn init() {
    let peb = crate::peb();
    for (field, slot) in [(p::ACTIVATION_CONTEXT_DATA, &PROCESS), (p::SYSTEM_DEFAULT_ACTIVATION_CONTEXT_DATA, &SYSTEM)]
    {
        if let Some((addr, len)) = blob_at(read_u64(peb + field as u64)) {
            // The defaults are kept for the rest of the process.
            slot.store(new_object(addr, len, false, STATIC).map_or(0, HeapBlock::into_raw), Ordering::Release);
        }
    }
}

/// An object's compiled context, read with a reference held on the
/// object (D683): `RtlReleaseActivationContext` on another thread cannot
/// free `RtlCreateActivationContext`'s copy while it is borrowed. The
/// defaults (`STATIC`) are never freed and take no reference (`add_ref`).
struct Held {
    o: u64,
}

impl Held {
    fn new(o: u64) -> Option<Held> {
        if o == 0 {
            return None;
        }
        add_ref(o);
        Some(Held { o })
    }

    /// The compiled context, borrowed for as long as the reference.
    fn blob(&self) -> Option<Blob<'_>> {
        Blob::new(ptr::bytes(read_u64(self.o + obj::BLOB), read_u64(self.o + obj::LEN) as usize)).ok()
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        release(self.o);
    }
}

fn is_object(h: u64) -> bool {
    h != 0 && h != INVALID_HANDLE && read_u32(h + obj::MAGIC) == MAGIC
}

fn add_ref(h: u64) {
    if is_object(h) && read_u32(h + obj::FLAGS) & STATIC == 0 {
        ptr::atomic_add_i32(h + obj::REFS, 1);
    }
}

fn release(h: u64) {
    if !is_object(h) || read_u32(h + obj::FLAGS) & STATIC != 0 {
        return;
    }
    if ptr::atomic_add_i32(h + obj::REFS, -1) == 0 {
        write_u32(h + obj::MAGIC, 0);
        if read_u64(h + obj::OWNED) != 0 {
            // `RtlCreateActivationContext`'s copy.
            drop(HeapBlock::from_raw(read_u64(h + obj::BLOB)));
        }
        drop(HeapBlock::from_raw(h));
    }
}

// ------------------------------------------------------------ the stack

/// The stack of the thread whose TEB is `teb`, made on first use. Its
/// `Flags` is 2 when the thread makes its own; 0 when another thread makes
/// it for a new thread's inherited frame (native run r5, D686). What 2
/// means is not known.
fn stack(teb: u64) -> u64 {
    let slot = teb + t::ACTIVATION_CONTEXT_STACK_POINTER as u64;
    let s = read_u64(slot);
    if s != 0 {
        return s;
    }
    let Some(stack) = HeapBlock::new_zeroed(st::SIZE) else { return 0 };
    let s = stack.addr();
    write_u32(s + st::FLAGS, if teb == ptr::teb() { 2 } else { 0 });
    write_u32(s + st::NEXT_SEQ, 1);
    write_u32(s + st::ID, NEXT_STACK.fetch_add(1, Ordering::Relaxed) & 0x0FFF_FFFF);
    // The thread's (its TEB's) from now on.
    write_u64(slot, stack.into_raw());
    s
}

fn cookie_high(s: u64) -> u64 {
    (0x1000_0000 | read_u32(s + st::ID) as u64) << 32
}

/// The top frame, 0 without one.
fn top() -> u64 {
    let s = read_u64(ptr::teb() + t::ACTIVATION_CONTEXT_STACK_POINTER as u64);
    if s == 0 { 0 } else { read_u64(s + st::ACTIVE) }
}

/// The context of the top frame: `None` without a frame, `Some(0)` for a
/// frame of NULL.
fn active() -> Option<u64> {
    let f = top();
    (f != 0).then(|| read_u64(f + fr::CTX))
}

/// Push a frame for `h` (0 allowed) on the stack of the thread whose TEB
/// is `teb`; its cookie, from that stack. With `owns`, the frame takes over
/// a reference to `h` and releases it when it goes (D685).
pub(crate) fn push(teb: u64, h: u64, owns: bool) -> Option<u64> {
    let s = stack(teb);
    if s == 0 {
        return None;
    }
    let frame = HeapBlock::new(fr::SIZE)?;
    let f = frame.addr();
    let seq = read_u32(s + st::NEXT_SEQ);
    write_u32(s + st::NEXT_SEQ, seq.wrapping_add(1));
    let cookie = cookie_high(s) | seq as u64;
    write_u64(f + fr::PREV, read_u64(s + st::ACTIVE));
    write_u64(f + fr::CTX, h);
    let flags = if owns { fr::PUSHED | fr::RELEASE_ON_DEACTIVATION | fr::NO_DEACTIVATE } else { fr::PUSHED };
    write_u32(f + fr::FLAGS, flags);
    write_u32(f + fr::FLAGS + 4, 0);
    write_u64(f + fr::COOKIE, cookie);
    // The stack's until `pop`.
    write_u64(s + st::ACTIVE, frame.into_raw());
    Some(cookie)
}

/// Pop the frame of `cookie`: `Ok` when popped or ignorable, otherwise the
/// status Windows raises (run r2).
pub(crate) fn pop(cookie: u64) -> Result<(), u32> {
    if cookie == 0 {
        return Ok(());
    }
    let s = read_u64(ptr::teb() + t::ACTIVATION_CONTEXT_STACK_POINTER as u64);
    if s == 0 {
        return Err(NtStatus::INVALID_PARAMETER.to_raw());
    }
    let f = read_u64(s + st::ACTIVE);
    if f != 0 && read_u64(f + fr::COOKIE) == cookie {
        write_u64(s + st::ACTIVE, read_u64(f + fr::PREV));
        free_frame(f);
        return Ok(());
    }
    let mut g = if f == 0 { 0 } else { read_u64(f + fr::PREV) };
    while g != 0 {
        if read_u64(g + fr::COOKIE) == cookie {
            return Err(STATUS_SXS_EARLY_DEACTIVATION);
        }
        g = read_u64(g + fr::PREV);
    }
    // Issued by this stack and gone already: nothing to do.
    let seq = cookie as u32;
    if cookie & !0xFFFF_FFFF == cookie_high(s) && seq != 0 && seq < read_u32(s + st::NEXT_SEQ) {
        return Ok(());
    }
    Err(NtStatus::INVALID_PARAMETER.to_raw())
}

/// Free a frame that is off its stack, releasing the reference it owns.
fn free_frame(f: u64) {
    if read_u32(f + fr::FLAGS) & fr::RELEASE_ON_DEACTIVATION != 0 {
        release(read_u64(f + fr::CTX));
    }
    drop(HeapBlock::from_raw(f));
}

/// Push the frame a `DllMain(DLL_THREAD_ATTACH)` runs under (native run r6,
/// D687) on the calling thread's stack: context NULL, `Flags` 0x20, cookie
/// word 0 (no cookie can pop it), no reference, and no cookie sequence
/// taken. Only on a thread that has a stack already (D687: a thread with
/// none is not observed and keeps minwine's call without a frame). The
/// stack and the frame, or `None` when nothing was pushed.
fn push_init_frame() -> Option<(u64, u64)> {
    let s = read_u64(ptr::teb() + t::ACTIVATION_CONTEXT_STACK_POINTER as u64);
    if s == 0 {
        return None;
    }
    let frame = HeapBlock::new(fr::SIZE)?;
    let f = frame.addr();
    write_u64(f + fr::PREV, read_u64(s + st::ACTIVE));
    write_u64(f + fr::CTX, 0);
    write_u32(f + fr::FLAGS, fr::INIT_ROUTINE);
    write_u32(f + fr::FLAGS + 4, 0);
    write_u64(f + fr::COOKIE, 0);
    // The stack's until `pop_init_frame` (or the stack's end).
    write_u64(s + st::ACTIVE, frame.into_raw());
    Some((s, f))
}

/// Take frame `f` that `push_init_frame` put on stack `s` off it, by
/// identity, with any frame the routine left above it (D687: popped,
/// releasing what they own, without raising). Nothing when the thread's
/// stack is no longer `s` or `f` is no longer on it: the routine freed
/// the stack, and the frame with it.
fn pop_init_frame(s: u64, f: u64) {
    if read_u64(ptr::teb() + t::ACTIVATION_CONTEXT_STACK_POINTER as u64) != s {
        return;
    }
    let mut g = read_u64(s + st::ACTIVE);
    while g != 0 && g != f {
        g = read_u64(g + fr::PREV);
    }
    if g == 0 {
        return;
    }
    loop {
        let top = read_u64(s + st::ACTIVE);
        write_u64(s + st::ACTIVE, read_u64(top + fr::PREV));
        free_frame(top);
        if top == f {
            return;
        }
    }
}

/// `BOOL minwine_call_init_routine(PDLL_INIT_ROUTINE Entry, PVOID Base, ULONG Reason,
/// PVOID Reserved)`: minwine's private export, no Windows API. The runtime
/// calls each module's `DllMain(DLL_THREAD_ATTACH)` through it (D687): the
/// frame of NULL pushed, `Entry(Base, Reason, Reserved)` called as
/// `BOOL WINAPI (HINSTANCE, DWORD, LPVOID)`, the frame popped; its `BOOL`.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_call_init_routine(entry: u64, base: u64, reason: u32, reserved: u64) -> u32 {
    let frame = push_init_frame();
    let ok = ptr::GuestFn::<extern "system" fn(u64, u32, u64) -> u32>::new(entry).call((base, reason, reserved));
    if let Some((s, f)) = frame {
        pop_init_frame(s, f);
    }
    ok
}

// ------------------------------------------------------------ exports

/// `NTSTATUS RtlCreateActivationContext(ULONG Flags, PVOID ActivationContextData,
/// ULONG ExtraBytes, PVOID NotificationRoutine, PVOID NotificationContext, PHANDLE ActCtx)`:
/// the data is a compiled context (D313), copied and then checked (D683).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateActivationContext(
    _flags: u32,
    data: u64,
    _extra: u32,
    _notify: u64,
    _context: u64,
    out: u64,
) -> u32 {
    if data == 0 || out == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let (copy, len) = match copy_blob(data) {
        Ok(c) => c,
        Err(s) => return s,
    };
    let Some(o) = new_object(copy.addr(), len, true, 0) else { return NtStatus::NO_MEMORY.to_raw() };
    // The object owns the copy (`release`); the caller owns the object.
    let _ = copy.into_raw();
    write_u64(out, o.into_raw());
    NtStatus::SUCCESS.to_raw()
}

/// `VOID RtlAddRefActivationContext(HANDLE ActCtx)`: NULL and
/// `INVALID_HANDLE_VALUE` are ignored.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddRefActivationContext(h: u64) {
    add_ref(h);
}

/// `VOID RtlReleaseActivationContext(HANDLE ActCtx)`: the last reference
/// frees it, active or not (run r1).
#[unsafe(no_mangle)]
pub extern "system" fn RtlReleaseActivationContext(h: u64) {
    release(h);
}

/// `NTSTATUS RtlZombifyActivationContext(HANDLE ActCtx)`: marked; a zombie
/// still answers (run r2).
#[unsafe(no_mangle)]
pub extern "system" fn RtlZombifyActivationContext(h: u64) -> u32 {
    if !is_object(h) {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    write_u32(h + obj::FLAGS, read_u32(h + obj::FLAGS) | ZOMBIE);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlActivateActivationContext(ULONG Flags, HANDLE ActCtx, PULONG_PTR Cookie)`:
/// the Ex function on the calling thread, `Flags` 0 only.
#[unsafe(no_mangle)]
pub extern "system" fn RtlActivateActivationContext(flags: u32, h: u64, cookie: u64) -> u32 {
    if flags != 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    RtlActivateActivationContextEx(0, ptr::teb(), h, cookie)
}

/// `NTSTATUS RtlActivateActivationContextEx(ULONG Flags, PTEB Teb, PVOID ActivationContext,
/// PULONG_PTR Cookie)`: push a frame on `Teb`'s stack, which may be another
/// thread's (`CreateRemoteThreadEx` activates on a new thread before it
/// runs). With `RELEASE_ON_STACK_DEALLOCATION` the frame takes over the
/// caller's reference (D685). A NULL `Teb` is minwine's
/// `STATUS_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlActivateActivationContextEx(flags: u32, teb: u64, h: u64, cookie: u64) -> u32 {
    if flags & !ACTIVATE_EX_RELEASE_ON_STACK_DEALLOCATION != 0
        || teb == 0
        || h == INVALID_HANDLE
        || cookie == 0
        || (h != 0 && !is_object(h))
    {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    match push(teb, h, flags & ACTIVATE_EX_RELEASE_ON_STACK_DEALLOCATION != 0) {
        Some(c) => {
            write_u64(cookie, c);
            NtStatus::SUCCESS.to_raw()
        }
        None => NtStatus::NO_MEMORY.to_raw(),
    }
}

/// `VOID RtlFreeThreadActivationContextStack(VOID)`: free the calling
/// thread's activation stack and every frame still on it, releasing the
/// references frames own (D685). `RtlExitUserThread` calls it.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeThreadActivationContextStack() {
    let slot = ptr::teb() + t::ACTIVATION_CONTEXT_STACK_POINTER as u64;
    let s = read_u64(slot);
    if s == 0 {
        return;
    }
    write_u64(slot, 0);
    let mut f = read_u64(s + st::ACTIVE);
    while f != 0 {
        let prev = read_u64(f + fr::PREV);
        free_frame(f);
        f = prev;
    }
    drop(HeapBlock::from_raw(s));
}

/// `VOID RtlDeactivateActivationContext(ULONG Flags, ULONG_PTR Cookie)`:
/// raises on an earlier frame's or an unknown cookie (D315).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeactivateActivationContext(_flags: u32, cookie: u64) {
    if let Err(s) = pop(cookie) {
        crate::except::RtlRaiseStatus(s);
    }
}

/// `NTSTATUS RtlGetActiveActivationContext(PHANDLE ActCtx)`: with a
/// reference; NULL while nothing (or NULL) is activated.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetActiveActivationContext(out: u64) -> u32 {
    if out == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let h = active().unwrap_or(0);
    add_ref(h);
    write_u64(out, h);
    NtStatus::SUCCESS.to_raw()
}

/// The object a query is about; 0 when that is the process default and
/// there is none.
fn resolve(flags: u32, h: u64) -> Result<u64, u32> {
    if flags & !(QUERY_USE_ACTIVE | QUERY_IS_HMODULE | QUERY_IS_ADDRESS | QUERY_NO_ADDREF) != 0 {
        return Err(NtStatus::INVALID_PARAMETER.to_raw());
    }
    if flags & QUERY_USE_ACTIVE != 0 {
        return Ok(match active() {
            Some(c) if c != 0 => c,
            _ => process_obj(),
        });
    }
    // A module's own manifest is not read (D315): its context is the
    // process default.
    if flags & (QUERY_IS_HMODULE | QUERY_IS_ADDRESS) != 0 || h == 0 {
        return Ok(process_obj());
    }
    if !is_object(h) {
        return Err(NtStatus::INVALID_PARAMETER.to_raw());
    }
    Ok(h)
}

/// Writes an answer of `need` bytes, or reports the size.
struct Answer {
    buf: u64,
    len: u64,
    need: u64,
}

impl Answer {
    fn fits(&self) -> bool {
        self.buf != 0 && self.need <= self.len
    }
}

fn copy_str(dst: u64, b: &Blob<'_>, s: blob::Str) {
    let mut a = dst;
    for u in b.units(s) {
        ptr::write_u16(a, u);
        a += 2;
    }
    ptr::write_u16(a, 0);
}

/// `NTSTATUS RtlQueryInformationActivationContext(ULONG Flags, HANDLE ActCtx, PVOID SubInstanceIndex,
/// ACTIVATION_CONTEXT_INFO_CLASS Class, PVOID Buffer, SIZE_T Length, PSIZE_T Returned)`:
/// the basic (1), detailed (2), assembly-detailed (3), run-level (5) and
/// compatibility (6) classes.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryInformationActivationContext(
    flags: u32,
    h: u64,
    sub: u64,
    class: u32,
    buf: u64,
    len: u64,
    ret: u64,
) -> u32 {
    let o = match resolve(flags, h) {
        Ok(o) => o,
        Err(s) => return s,
    };
    let held = Held::new(o);
    let b = held.as_ref().and_then(Held::blob);
    let mut a = Answer { buf, len, need: 0 };
    let status = match class {
        1 => {
            a.need = 16;
            if a.fits() {
                // The process default answers NULL (run r1).
                let handle = if o == process_obj() && (flags & QUERY_USE_ACTIVE != 0 || h == 0) { 0 } else { o };
                if flags & QUERY_NO_ADDREF == 0 {
                    add_ref(handle);
                }
                write_u64(buf, handle);
                write_u64(buf + 8, 0);
            }
            0
        }
        2 => detailed(&mut a, b.as_ref()),
        3 => {
            let idx = if sub == 0 { 0 } else { read_u32(sub) as usize };
            match b {
                Some(b) if idx >= 1 && idx <= b.count(blob::S_ASSEMBLY) => assembly(&mut a, &b, idx - 1),
                _ => return NtStatus::INVALID_PARAMETER.to_raw(),
            }
        }
        5 => {
            a.need = 12;
            if a.fits() {
                let (level, ui) = b.map_or((0, 0), |b| b.run_level());
                write_u32(buf, 0);
                write_u32(buf + 4, level);
                write_u32(buf + 8, ui);
            }
            0
        }
        6 => match b {
            None => {
                // No context: nothing returned (run r1: size 0).
                if buf != 0 && len >= 4 {
                    write_u32(buf, 0);
                }
                0
            }
            Some(b) => {
                let c = b.compat();
                a.need = 8 + c.len() as u64;
                if a.fits() {
                    write_u32(buf, (c.len() / blob::COMPAT_SIZE) as u32);
                    write_u32(buf + 4, 0);
                    for (i, &x) in c.iter().enumerate() {
                        ptr::write_u8(buf + 8 + i as u64, x);
                    }
                }
                0
            }
        },
        4 => return NtStatus::NOT_SUPPORTED.to_raw(),
        _ => return STATUS_INVALID_PARAMETER_3,
    };
    if status != 0 {
        return status;
    }
    if ret != 0 {
        write_u64(ret, a.need);
    }
    if a.need > 0 && !a.fits() {
        return NtStatus::BUFFER_TOO_SMALL.to_raw();
    }
    NtStatus::SUCCESS.to_raw()
}

/// `ACTIVATION_CONTEXT_DETAILED_INFORMATION`: 64 bytes, then the root
/// manifest's path and the application directory.
fn detailed(a: &mut Answer, b: Option<&Blob<'_>>) -> u32 {
    let Some(b) = b else {
        a.need = 64;
        if a.fits() {
            ptr::fill(a.buf, 64, 0);
        }
        return 0;
    };
    let root = b.assembly(0);
    let man = root.manifest.len as u64 + 2;
    let dir = root.directory.len as u64 + 4;
    a.need = 64 + man + dir;
    if a.fits() {
        let buf = a.buf;
        ptr::fill(buf, 64, 0);
        write_u32(buf + 4, 1);
        write_u32(buf + 8, b.count(blob::S_ASSEMBLY) as u32);
        write_u32(buf + 12, 2);
        write_u32(buf + 16, root.manifest.len / 2);
        write_u32(buf + 20, 1);
        write_u32(buf + 28, 2);
        write_u32(buf + 32, root.directory.len / 2 + 1);
        copy_str(buf + 64, b, root.manifest);
        write_u64(buf + 40, buf + 64);
        let d = buf + 64 + man;
        copy_str(d, b, root.directory);
        ptr::write_u16(d + root.directory.len as u64, b'\\' as u16);
        ptr::write_u16(d + root.directory.len as u64 + 2, 0);
        write_u64(buf + 56, d);
    }
    0
}

/// `ACTIVATION_CONTEXT_ASSEMBLY_DETAILED_INFORMATION`: 104 bytes, then the
/// encoded identity, the manifest path and the directory (none for the
/// root, as run r2 showed).
fn assembly(a: &mut Answer, b: &Blob<'_>, i: usize) -> u32 {
    let x = b.assembly(i);
    let root = i == 0;
    let id = x.identity.len as u64 + 2;
    let man = x.manifest.len as u64 + 2;
    let dir = if root { 0 } else { x.directory.len as u64 + 2 };
    a.need = 104 + id + man + dir;
    if a.fits() {
        let buf = a.buf;
        ptr::fill(buf, 104, 0);
        write_u32(buf, if root { 0x11 } else { 0 });
        write_u32(buf + 4, x.identity.len);
        write_u32(buf + 8, 2);
        write_u32(buf + 12, x.manifest.len);
        write_u32(buf + 24, 1);
        write_u32(buf + 44, 1);
        write_u32(buf + 60, if root { 0 } else { x.directory.len });
        let s = buf + 104;
        copy_str(s, b, x.identity);
        write_u64(buf + 64, s);
        copy_str(s + id, b, x.manifest);
        write_u64(buf + 72, s + id);
        if !root {
            copy_str(s + id + man, b, x.directory);
            write_u64(buf + 88, s + id + man);
        }
    }
    0
}

/// Where a lookup goes: the active frame's context, the process default,
/// the system default; a frame of NULL leaves the system default only.
/// `answer` gets the first context `f` finds something in, while its
/// reference is held.
fn search<R>(
    mut f: impl FnMut(&Blob<'_>) -> Option<Found>,
    answer: impl FnOnce(u64, &Blob<'_>, &Found) -> R,
) -> Option<R> {
    let process = process_obj();
    let system = SYSTEM.load(Ordering::Acquire);
    let order: [u64; 3] = match active() {
        Some(0) => [system, 0, 0],
        Some(c) => [c, process, system],
        None => [process, system, 0],
    };
    for o in order {
        let Some(held) = Held::new(o) else { continue };
        if let Some(b) = held.blob()
            && let Some(found) = f(&b)
        {
            return Some(answer(o, &b, &found));
        }
    }
    None
}

/// Fill an `ACTCTX_SECTION_KEYED_DATA` (`cbSize` at least 0x40, checked by
/// the caller).
fn fill_keyed(data: u64, flags: u32, o: u64, b: &Blob<'_>, f: &Found) {
    let size = read_u32(data) as u64;
    let base = b.bytes().as_ptr() as u64;
    write_u32(data + 4, 1);
    write_u64(data + 8, base + f.data.off as u64);
    write_u32(data + 16, f.data.len);
    write_u64(data + 24, 0);
    write_u32(data + 32, 0);
    write_u64(data + 40, base + f.section.off as u64);
    write_u32(data + 48, f.section.len);
    let defaults = o == process_obj() || o == SYSTEM.load(Ordering::Acquire);
    let h = if flags & FIND_RETURN_HACTCTX != 0 && !defaults { o } else { 0 };
    add_ref(h);
    write_u64(data + 56, h);
    if size >= 68 {
        write_u32(data + 64, f.roster);
    }
    if size >= 72 {
        write_u32(data + 68, 0);
    }
}

fn check_keyed(flags: u32, data: u64) -> Result<(), u32> {
    if flags & !(FIND_RETURN_HACTCTX | FIND_RETURN_FLAGS | FIND_RETURN_METADATA) != 0
        || data == 0
        || read_u32(data) < 0x40
    {
        return Err(NtStatus::INVALID_PARAMETER.to_raw());
    }
    Ok(())
}

/// `NTSTATUS RtlFindActivationContextSectionString(ULONG Flags, const GUID *ExtensionGuid,
/// ULONG SectionId, PCUNICODE_STRING String, PVOID ReturnedData)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindActivationContextSectionString(
    flags: u32,
    ext: u64,
    section: u32,
    name: u64,
    data: u64,
) -> u32 {
    if let Err(s) = check_keyed(flags, data) {
        return s;
    }
    if ext != 0 || name == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let s = match section {
        blob::SECTION_DLL_REDIRECTION => blob::S_DLL,
        blob::SECTION_WINDOW_CLASS_REDIRECTION => blob::S_CLASS,
        blob::SECTION_COM_PROGID_REDIRECTION => blob::S_PROGID,
        // String sections minwine keeps nothing in.
        1 | 8 | 12 | 13 => return STATUS_SXS_KEY_NOT_FOUND,
        // GUID sections.
        4..=6 | 9..=11 => return STATUS_SXS_INVALID_ACTCTXDATA_FORMAT,
        _ => return STATUS_SXS_SECTION_NOT_FOUND,
    };
    let n = read_u16(name) as u64 / 2;
    let buf = read_u64(name + 8);
    let key = (0..n).map(move |i| read_u16(buf + 2 * i));
    match search(|b| b.find(s, key.clone()), |o, b, f| fill_keyed(data, flags, o, b, f)) {
        Some(()) => NtStatus::SUCCESS.to_raw(),
        None => STATUS_SXS_KEY_NOT_FOUND,
    }
}

/// `NTSTATUS RtlFindActivationContextSectionGuid(ULONG Flags, const GUID *ExtensionGuid,
/// ULONG SectionId, const GUID *Guid, PVOID ReturnedData)`: the COM server
/// section (Task 21 consumes it); other GUID sections hold nothing.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindActivationContextSectionGuid(
    flags: u32,
    ext: u64,
    section: u32,
    guid: u64,
    data: u64,
) -> u32 {
    if let Err(s) = check_keyed(flags, data) {
        return s;
    }
    if ext != 0 || guid == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    match section {
        blob::SECTION_COM_SERVER_REDIRECTION => {}
        5 | 6 | 9..=11 => return STATUS_SXS_KEY_NOT_FOUND,
        1..=3 | 7 | 8 | 12 | 13 => return STATUS_SXS_INVALID_ACTCTXDATA_FORMAT,
        _ => return STATUS_SXS_SECTION_NOT_FOUND,
    }
    let mut g = [0u8; 16];
    for (i, x) in g.iter_mut().enumerate() {
        *x = ptr::read_u8(guid + i as u64);
    }
    let found = search(
        |b| b.find_com(&g),
        |o, b, f| {
            fill_keyed(data, flags, o, b, f);
            // The entry names its ProgID and DLL by offsets in the
            // compiled context: the answer names that context as the
            // section's global data (D319, amending D313).
            write_u64(data + 24, b.bytes().as_ptr() as u64);
            write_u32(data + 32, b.len() as u32);
        },
    );
    match found {
        Some(()) => NtStatus::SUCCESS.to_raw(),
        None => STATUS_SXS_KEY_NOT_FOUND,
    }
}

/// `NTSTATUS RtlQueryActivationContextApplicationSettings(DWORD Flags, HANDLE ActCtx,
/// const WCHAR *Namespace, const WCHAR *Settings, WCHAR *Buffer, SIZE_T Size, SIZE_T *Written)`:
/// a setting's text (`QueryActCtxSettingsW`); NULL namespace is the 2005
/// WindowsSettings one.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryActivationContextApplicationSettings(
    flags: u32,
    h: u64,
    ns: u64,
    name: u64,
    buf: u64,
    size: u64,
    written: u64,
) -> u32 {
    if flags != 0 || name == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let o = match if h == 0 { resolve(QUERY_USE_ACTIVE, 0) } else { resolve(0, h) } {
        Ok(o) => o,
        Err(s) => return s,
    };
    let Some(held) = Held::new(o) else { return STATUS_SXS_KEY_NOT_FOUND };
    let Some(b) = held.blob() else { return STATUS_SXS_KEY_NOT_FOUND };
    let mut nsb = [0u16; 128];
    let nn = if ns == 0 {
        let mut k = 0;
        for u in manifest::schema::WS_2005.encode_utf16() {
            nsb[k] = u;
            k += 1;
        }
        k
    } else {
        let n = ptr::wcslen(ns).min(nsb.len());
        for (i, x) in nsb[..n].iter_mut().enumerate() {
            *x = read_u16(ns + 2 * i as u64);
        }
        n
    };
    let mut nameb = [0u16; 128];
    let mn = ptr::wcslen(name).min(nameb.len());
    for (i, x) in nameb[..mn].iter_mut().enumerate() {
        *x = read_u16(name + 2 * i as u64);
    }
    let Some(v) = b.setting(&nsb[..nn], &nameb[..mn]) else { return STATUS_SXS_KEY_NOT_FOUND };
    let chars = v.len as u64 / 2 + 1;
    if written != 0 {
        write_u64(written, chars);
    }
    if buf == 0 || size < chars {
        return NtStatus::BUFFER_TOO_SMALL.to_raw();
    }
    copy_str(buf, &b, v);
    NtStatus::SUCCESS.to_raw()
}

/// The compiled context the process default names, for the code page and
/// version (D314). `'static` holds: the process default is a `STATIC`
/// object over a PEB context, and neither is ever freed (D683).
pub(crate) fn process_blob() -> Option<Blob<'static>> {
    let o = process_obj();
    if o == 0 {
        return None;
    }
    Blob::new(ptr::bytes(read_u64(o + obj::BLOB), read_u64(o + obj::LEN) as usize)).ok()
}

static ACP: AtomicU32 = AtomicU32::new(0);

/// The ANSI code page the process manifest selects (D314): 1252 or 65001.
pub(crate) fn ansi_code_page() -> u32 {
    let v = ACP.load(Ordering::Relaxed);
    if v != 0 {
        return v;
    }
    let cp = manifest::policy::ansi_code_page(process_blob().as_ref());
    ACP.store(cp, Ordering::Relaxed);
    cp
}

/// Is the ANSI code page UTF-8?
pub(crate) fn utf8_ansi() -> bool {
    ansi_code_page() == 65001
}
