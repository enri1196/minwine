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

use alloc::boxed::Box;
use core::mem::size_of;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use guest_common::field;
use manifest::blob::{self, Blob, Found};
use nt_types::NtStatus;
use nt_types::abi::{ActivationContextStack, RtlActivationContextStackFrame, frame_flags};
use nt_types::layout::{peb as p, teb as t};

use crate::heap::{HeapBlock, ProcessHeap};
use crate::ptr::{self, GuestPtr, read_u16, read_u32, read_u64, write_u32, write_u64};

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

/// minwine's frame block (D689 §1): Windows' `RTL_ACTIVATION_CONTEXT_STACK_FRAME`
/// (D683 item 8), which a program reaches through
/// `TEB.ActivationContextStackPointer`, then the cookie the push returned
/// for it, at 0x18 where Windows keeps the frame's cookie too (D684). A
/// `Box<Frame, ProcessHeap>` while it is off a stack ([`OwnedFrame`]); its
/// address while it is on one ([`FramePtr`]).
#[repr(C)]
#[derive(Default)]
pub(crate) struct Frame {
    frame: RtlActivationContextStackFrame,
    cookie: u64,
}

nt_types::assert_layout!(Frame, size = 0x20, no_padding, { frame: 0, cookie: 0x18 });

/// A frame on a stack, by address. A program can read and write it through
/// the TEB, so it is reached through `GuestPtr` projections only, never a
/// Rust reference (D688 rule 1, D689 §2).
#[derive(Clone, Copy, PartialEq, Eq)]
struct FramePtr(GuestPtr<Frame>);

impl FramePtr {
    fn new(addr: u64) -> FramePtr {
        FramePtr(GuestPtr::new(addr))
    }

    fn addr(self) -> u64 {
        self.0.addr()
    }

    fn header(self) -> GuestPtr<RtlActivationContextStackFrame> {
        field!(self.0, Frame.frame)
    }

    /// `Previous`: the frame below, 0 for none.
    fn previous(self) -> u64 {
        field!(self.header(), RtlActivationContextStackFrame.previous).read()
    }

    /// `ActivationContext`: 0 for a frame of NULL.
    fn context(self) -> u64 {
        field!(self.header(), RtlActivationContextStackFrame.activation_context).read()
    }

    fn flags(self) -> u32 {
        field!(self.header(), RtlActivationContextStackFrame.flags).read()
    }

    fn cookie(self) -> u64 {
        field!(self.0, Frame.cookie).read()
    }
}

/// A frame off its stack, owned: dropping it releases the context when the
/// frame owns its reference (`Flags` has `RELEASE_ON_DEACTIVATION`, D685,
/// D686), then frees the block.
struct OwnedFrame(Box<Frame, ProcessHeap>);

impl Drop for OwnedFrame {
    fn drop(&mut self) {
        // Read through the frame's address, as on the stack: a program may
        // still hold it.
        let f = FramePtr::new(core::ptr::addr_of!(*self.0) as u64);
        if f.flags() & frame_flags::RELEASE_ON_DEACTIVATION != 0 {
            release(f.context());
        }
    }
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

/// A thread's activation stack (`ACTIVATION_CONTEXT_STACK`), by address: a
/// process-heap block the TEB names, which a program can read and write, so
/// it is reached through `GuestPtr` projections only (D688 rule 1).
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stack(GuestPtr<ActivationContextStack>);

impl Stack {
    /// `TEB.ActivationContextStackPointer` of the thread whose TEB is `teb`.
    fn slot(teb: u64) -> GuestPtr<u64> {
        GuestPtr::new(teb + t::ACTIVATION_CONTEXT_STACK_POINTER as u64)
    }

    /// The stack of the thread whose TEB is `teb`, if it has one.
    fn of(teb: u64) -> Option<Stack> {
        let s = Stack::slot(teb).read();
        (s != 0).then(|| Stack(GuestPtr::new(s)))
    }

    /// The calling thread's stack, if it has one.
    fn current() -> Option<Stack> {
        Stack::of(ptr::teb())
    }

    /// The stack of the thread whose TEB is `teb`, made on first use. Its
    /// `Flags` is 2 when the thread makes its own; 0 when another thread
    /// makes it for a new thread's inherited frame (native run r5, D686).
    /// What 2 means is not known.
    fn get_or_make(teb: u64) -> Option<Stack> {
        if let Some(s) = Stack::of(teb) {
            return Some(s);
        }
        let block = HeapBlock::new_zeroed(size_of::<ActivationContextStack>() as u64)?;
        let s = Stack(GuestPtr::new(block.addr()));
        s.0.write(ActivationContextStack {
            flags: if teb == ptr::teb() { 2 } else { 0 },
            next_cookie_sequence_number: 1,
            stack_id: NEXT_STACK.fetch_add(1, Ordering::Relaxed) & 0x0FFF_FFFF,
            ..Default::default()
        });
        // The thread's (its TEB's) from now on, until `free`.
        Stack::slot(teb).write(block.into_raw());
        Some(s)
    }

    fn active_field(self) -> GuestPtr<u64> {
        field!(self.0, ActivationContextStack.active_frame)
    }

    /// `ActiveFrame` as it is, NULL included.
    fn active_frame(self) -> FramePtr {
        FramePtr::new(self.active_field().read())
    }

    /// The top frame, if any.
    fn top(self) -> Option<FramePtr> {
        let f = self.active_frame();
        (f.addr() != 0).then_some(f)
    }

    /// The frames from the top down, following `Previous`.
    fn frames(self) -> impl Iterator<Item = FramePtr> {
        core::iter::successors(self.top(), |f| {
            let p = f.previous();
            (p != 0).then(|| FramePtr::new(p))
        })
    }

    /// The context of the calling thread's top frame: `None` without a
    /// frame, `Some(0)` for a frame of NULL.
    fn active() -> Option<u64> {
        Stack::current().and_then(Stack::top).map(FramePtr::context)
    }

    /// The high half of every cookie this stack issues.
    fn cookie_high(self) -> u64 {
        (0x1000_0000 | field!(self.0, ActivationContextStack.stack_id).read() as u64) << 32
    }

    /// Push a frame for `h` (0 allowed) with `flags`; its cookie, from this
    /// stack's sequence. With `RELEASE_ON_DEACTIVATION` in `flags` the frame
    /// takes over a reference to `h` and releases it when it goes (D685).
    fn push(self, h: u64, flags: u32) -> Option<u64> {
        let mut frame = guest_common::try_box!(Frame::default(), ProcessHeap::new()).ok()?;
        let next = field!(self.0, ActivationContextStack.next_cookie_sequence_number);
        let seq = next.read();
        next.write(seq.wrapping_add(1));
        let cookie = self.cookie_high() | seq as u64;
        // The frame is this function's alone until `link` publishes it.
        *frame = Frame {
            frame: RtlActivationContextStackFrame {
                previous: self.active_field().read(),
                activation_context: h,
                flags,
                _pad: 0,
            },
            cookie,
        };
        self.link(frame);
        Some(cookie)
    }

    /// Put `frame` on top: the stack's until it is taken off.
    fn link(self, frame: Box<Frame, ProcessHeap>) -> FramePtr {
        let f = FramePtr::new(Box::into_raw_with_allocator(frame).0 as u64);
        self.active_field().write(f.addr());
        f
    }

    /// Take frame `f` off the top (`ActiveFrame` becomes its `Previous`)
    /// and own it again.
    fn unlink(self, f: FramePtr) -> OwnedFrame {
        self.active_field().write(f.previous());
        Stack::take(f)
    }

    /// Own frame `f` again: a frame this stack's code linked, found by
    /// walking a stack from its `ActiveFrame` (D689's first `unsafe` site,
    /// `ptr::frame_from_raw`). The only place a frame goes back in its box.
    fn take(f: FramePtr) -> OwnedFrame {
        OwnedFrame(ptr::frame_from_raw(f.addr()))
    }

    /// Pop the calling thread's frame of `cookie`: `Ok` when popped or
    /// ignorable, otherwise the status Windows raises (run r2).
    fn pop_cookie(cookie: u64) -> Result<(), u32> {
        if cookie == 0 {
            return Ok(());
        }
        let Some(s) = Stack::current() else { return Err(NtStatus::INVALID_PARAMETER.to_raw()) };
        if let Some(f) = s.top()
            && f.cookie() == cookie
        {
            drop(s.unlink(f));
            return Ok(());
        }
        if s.frames().skip(1).any(|g| g.cookie() == cookie) {
            return Err(STATUS_SXS_EARLY_DEACTIVATION);
        }
        // Issued by this stack and gone already: nothing to do.
        let seq = cookie as u32;
        let next = field!(s.0, ActivationContextStack.next_cookie_sequence_number).read();
        if cookie & !0xFFFF_FFFF == s.cookie_high() && seq != 0 && seq < next {
            return Ok(());
        }
        Err(NtStatus::INVALID_PARAMETER.to_raw())
    }

    /// Take frame `f` off this stack, by identity, with any frame above it
    /// (D687: popped, releasing what they own, without raising). Nothing
    /// when this is no longer the calling thread's stack or `f` is no longer
    /// on it: the thread freed the stack, and the frame with it.
    fn pop_through(self, f: FramePtr) {
        if Stack::current() != Some(self) || !self.frames().any(|g| g == f) {
            return;
        }
        loop {
            let top = self.active_frame();
            drop(self.unlink(top));
            if top == f {
                return;
            }
        }
    }

    /// Free this stack, which its TEB no longer names, and every frame
    /// still on it, releasing the references frames own (D685).
    fn free(self) {
        let mut f = self.active_frame();
        while f.addr() != 0 {
            let prev = f.previous();
            drop(Stack::take(f));
            f = FramePtr::new(prev);
        }
        drop(HeapBlock::from_raw(self.0.addr()));
    }
}

/// Push a frame for `h` (0 allowed) on the stack of the thread whose TEB is
/// `teb`, made if need be; its cookie. With `owns`, the frame takes over a
/// reference to `h` (D685) and has `Flags` 0x2B (D686), otherwise 0x28
/// (D684).
fn push(teb: u64, h: u64, owns: bool) -> Option<u64> {
    let flags = if owns { frame_flags::OBSERVED_INHERITED } else { frame_flags::OBSERVED_PUSHED };
    Stack::get_or_make(teb)?.push(h, flags)
}

/// The frame a thread-pool callback runs under: the context its work item
/// was queued with, pushed on the calling thread's stack, popped by cookie
/// when the guard goes, ignoring the result (`pool.rs` `run`, as before).
pub(crate) struct PoolActivation {
    cookie: u64,
}

impl PoolActivation {
    /// `None` when nothing could be pushed.
    pub(crate) fn push(h: u64) -> Option<PoolActivation> {
        push(ptr::teb(), h, false).map(|cookie| PoolActivation { cookie })
    }
}

impl Drop for PoolActivation {
    fn drop(&mut self) {
        let _ = Stack::pop_cookie(self.cookie);
    }
}

/// The frame a `DllMain(DLL_THREAD_ATTACH)` runs under (native run r6,
/// D687), on the calling thread's stack: context NULL, `Flags` 0x20,
/// cookie word 0 (no cookie can pop it), no reference, and no cookie
/// sequence taken. Dropping it takes it off by identity
/// ([`Stack::pop_through`]).
struct InitFrame {
    stack: Stack,
    frame: FramePtr,
}

impl InitFrame {
    /// Only on a thread that has a stack already (D687: a thread with none
    /// is not observed and keeps minwine's call without a frame); `None`
    /// when nothing was pushed.
    fn push() -> Option<InitFrame> {
        let stack = Stack::current()?;
        let mut frame = guest_common::try_box!(Frame::default(), ProcessHeap::new()).ok()?;
        // The frame is this function's alone until `link` publishes it.
        *frame = Frame {
            frame: RtlActivationContextStackFrame {
                previous: stack.active_field().read(),
                activation_context: 0,
                flags: frame_flags::OBSERVED_INIT_ROUTINE,
                _pad: 0,
            },
            cookie: 0,
        };
        Some(InitFrame { stack, frame: stack.link(frame) })
    }
}

impl Drop for InitFrame {
    fn drop(&mut self) {
        self.stack.pop_through(self.frame);
    }
}

/// `BOOL minwine_call_init_routine(PDLL_INIT_ROUTINE Entry, PVOID Base, ULONG Reason,
/// PVOID Reserved)`: minwine's private export, no Windows API. The runtime
/// calls each module's `DllMain(DLL_THREAD_ATTACH)` through it (D687): the
/// frame of NULL pushed, `Entry(Base, Reason, Reserved)` called as
/// `BOOL WINAPI (HINSTANCE, DWORD, LPVOID)`, the frame popped; its `BOOL`.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_call_init_routine(entry: u64, base: u64, reason: u32, reserved: u64) -> u32 {
    let frame = InitFrame::push();
    let ok = ptr::GuestFn::<extern "system" fn(u64, u32, u64) -> u32>::new(entry).call((base, reason, reserved));
    drop(frame);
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
    let Some(s) = Stack::current() else { return };
    Stack::slot(ptr::teb()).write(0);
    s.free();
}

/// `VOID RtlDeactivateActivationContext(ULONG Flags, ULONG_PTR Cookie)`:
/// raises on an earlier frame's or an unknown cookie (D315).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeactivateActivationContext(_flags: u32, cookie: u64) {
    if let Err(s) = Stack::pop_cookie(cookie) {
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
    let h = Stack::active().unwrap_or(0);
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
        return Ok(match Stack::active() {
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
    let order: [u64; 3] = match Stack::active() {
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
