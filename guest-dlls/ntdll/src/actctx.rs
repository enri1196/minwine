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
use nt_types::abi::{
    ActCtxSectionKeyedData, ActivationContextAssemblyDetailedInformation, ActivationContextBasicInformation,
    ActivationContextCompatibilityInformation, ActivationContextDetailedInformation,
    ActivationContextRunLevelInformation, ActivationContextStack, Peb, Plain, RtlActivationContextStackFrame, Teb,
    UnicodeString, frame_flags,
};

use crate::heap::{HeapBlock, HeapCopy, ProcessHeap, is_heap_block};
use crate::path::{Scratch, scratch};
use crate::ptr::{self, GuestPtr, GuestSlice, read_u32, write_ptr};
use nt_types::Ptr;

nt_types::abi_struct! {
    #[layout(size = 40, no_padding)]
    /// A context object (D689 §1): minwine's own, 40 bytes on the process
    /// heap, a size a program can see in a heap walk (D688 rule 3). Its handle
    /// is its address (rule 4), and validation reads `magic` first.
    #[repr(C)]
    pub(crate) struct ActCtxObject {
        /// [`MAGIC`] while the object lives; cleared first when it is freed.
        magic: u32 = 0,
        /// [`ZOMBIE`], [`STATIC`].
        flags: u32 = 4,
        /// The references, changed only atomically (D689 §2).
        refs: u32 = 8,
        _pad: u32 = 12,
        /// The compiled context and its checked length.
        blob: u64 = 16,
        len: u64 = 24,
        /// Nonzero when the blob is the object's own copy, freed with it.
        owned: u64 = 32,
    }
}

const MAGIC: u32 = u32::from_le_bytes(*b"mwCX");
const ZOMBIE: u32 = 1;
/// The process and system defaults: never freed.
const STATIC: u32 = 2;

nt_types::abi_struct! {
    #[layout(size = 0x20, no_padding)]
    /// minwine's frame block (D689 §1): Windows' `RTL_ACTIVATION_CONTEXT_STACK_FRAME`
    /// (D683 item 8), which a program reaches through
    /// `TEB.ActivationContextStackPointer`, then the cookie the push returned
    /// for it, at 0x18 where Windows keeps the frame's cookie too (D684). A
    /// `Box<Frame, ProcessHeap>` while it is off a stack ([`OwnedFrame`]); its
    /// address while it is on one ([`FramePtr`]).
    #[repr(C)]
    #[derive(Default)]
    pub(crate) struct Frame {
        frame: RtlActivationContextStackFrame = 0,
        cookie: u64 = 0x18,
    }
}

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
        nt_types::wide(field!(self.header(), RtlActivationContextStackFrame.previous).read())
    }

    /// `ActivationContext`: 0 for a frame of NULL.
    fn context(self) -> u64 {
        nt_types::wide(field!(self.header(), RtlActivationContextStackFrame.activation_context).read())
    }

    fn flags(self) -> u32 {
        field!(self.header(), RtlActivationContextStackFrame.flags).read()
    }

    /// 0, which no cookie is, for a frame of a program's own, which has none.
    fn cookie(self) -> u64 {
        if self.flags() & frame_flags::HEAP_ALLOCATED == 0 { 0 } else { field!(self.0, Frame.cookie).read() }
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
            release_handle(f.context());
        }
    }
}

/// `RTL_ACTIVATE_ACTIVATION_CONTEXT_EX_FLAG_RELEASE_ON_STACK_DEALLOCATION`.
const ACTIVATE_EX_RELEASE_ON_STACK_DEALLOCATION: u32 = 1;

static PROCESS: AtomicU64 = AtomicU64::new(0);
static SYSTEM: AtomicU64 = AtomicU64::new(0);
static NEXT_STACK: AtomicU32 = AtomicU32::new(1);

/// A context handle is an address, widened with zeros in 32-bit code.
const INVALID_HANDLE: u64 = nt_types::wide(nt_types::Ptr::MAX);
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

/// A context object over the blob at `blob`, which it frees in `release`
/// when `owned`; `None` without memory. Handed out with [`into_handle`].
fn new_object(blob: u64, len: u64, owned: bool, flags: u32) -> Option<Box<ActCtxObject, ProcessHeap>> {
    let o = ActCtxObject { magic: MAGIC, flags, refs: 1, _pad: 0, blob, len, owned: owned as u64 };
    guest_common::try_box!(o, ProcessHeap::new()).ok()
}

/// The object's address, its handle from now on: the program's, or a
/// static slot's. [`ActCtx::release`] frees it.
fn into_handle(o: Box<ActCtxObject, ProcessHeap>) -> u64 {
    Box::into_raw_with_allocator(o).0 as u64
}

/// A compiled context at `addr`, if it is one. Only for the PEB's
/// contexts, which nothing frees or changes while the process runs (the
/// view of `ptr::peb_activation_context`): `RtlCreateActivationContext`
/// checks its own copy of the program's data instead.
fn blob_at(addr: u64) -> Option<(u64, u64)> {
    if addr == 0 {
        return None;
    }
    let len = ptr::activation_context_total(addr);
    Blob::new(ptr::peb_activation_context(addr, len as usize)).ok().map(|_| (addr, len))
}

/// A copy of the compiled context the program passes at `data`, checked
/// once copied, so the program cannot change it between the check and the
/// copy (D683): the copy and its checked length. The header is copied and
/// checked first, as `Blob::new` would, so data that is no compiled context
/// is refused before its total size is believed.
fn copy_blob(data: u64) -> Result<(HeapCopy, u64), u32> {
    let mut head = [0u8; blob::HEADER];
    ptr::read_bytes_into(GuestPtr::new(data), &mut head);
    let head = blob::Header::read_from(&head).ok_or(STATUS_SXS_INVALID_ACTCTXDATA_FORMAT)?;
    if head.magic != blob::MAGIC || head.version != blob::VERSION || head.sections as usize != blob::SECTIONS {
        return Err(STATUS_SXS_INVALID_ACTCTXDATA_FORMAT);
    }
    let len = u64::from(head.total);
    if len < blob::HEADER as u64 {
        return Err(STATUS_SXS_INVALID_ACTCTXDATA_FORMAT);
    }
    let copy = HeapCopy::copy_in(GuestPtr::new(data), len).ok_or(NtStatus::NO_MEMORY.to_raw())?;
    let checked = Blob::new(copy.as_slice()).map_err(|_| STATUS_SXS_INVALID_ACTCTXDATA_FORMAT)?;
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
    let field = field!(ptr::peb(), Peb.activation_context_data);
    let Some((addr, len)) = blob_at(nt_types::wide(field.read())) else { return 0 };
    let Some(n) = new_object(addr, len, false, STATIC) else { return 0 };
    match PROCESS.compare_exchange(0, core::ptr::addr_of!(*n) as u64, Ordering::AcqRel, Ordering::Acquire) {
        // The process default's for the rest of the process.
        Ok(_) => into_handle(n),
        Err(other) => other,
    }
}

/// Process initialization (ntdll's attach): the defaults from the PEB.
pub(crate) fn init() {
    let peb = ptr::peb();
    let fields = [
        (field!(peb, Peb.activation_context_data), &PROCESS),
        (field!(peb, Peb.system_default_activation_context_data), &SYSTEM),
    ];
    for (field, slot) in fields {
        if let Some((addr, len)) = blob_at(nt_types::wide(field.read())) {
            // The defaults are kept for the rest of the process.
            slot.store(new_object(addr, len, false, STATIC).map_or(0, into_handle), Ordering::Release);
        }
    }
}

/// A context handle checked to name a live object: not NULL, not
/// `INVALID_HANDLE_VALUE`, and its magic read first (D688 rule 4). Another
/// thread can still release it between the check and its use, as before
/// (D683's open race); [`ActCtxRef`] narrows that.
#[derive(Clone, Copy, PartialEq, Eq)]
struct ActCtx(GuestPtr<ActCtxObject>);

impl ActCtx {
    fn from_handle(h: u64) -> Option<ActCtx> {
        let p = GuestPtr::<ActCtxObject>::new(h);
        (h != 0 && h != INVALID_HANDLE && field!(p, ActCtxObject.magic).read() == MAGIC).then_some(ActCtx(p))
    }

    fn flags(self) -> u32 {
        field!(self.0, ActCtxObject.flags).read()
    }

    /// Mark it a zombie: it still answers (run r2).
    fn zombify(self) {
        field!(self.0, ActCtxObject.flags).write(self.flags() | ZOMBIE);
    }

    /// One more reference; none for the defaults (`STATIC`), which are
    /// never freed.
    fn add_ref(self) {
        if self.flags() & STATIC == 0 {
            ptr::atomic_add_i32(field!(self.0, ActCtxObject.refs).addr(), 1);
        }
    }

    /// One reference fewer; the last frees the object in one place: the
    /// magic cleared first, then the owned copy of the blob, then the
    /// object (D688 rule 10).
    fn release(self) {
        if self.flags() & STATIC != 0 {
            return;
        }
        if ptr::atomic_add_i32(field!(self.0, ActCtxObject.refs).addr(), -1) == 0 {
            field!(self.0, ActCtxObject.magic).write(0);
            if field!(self.0, ActCtxObject.owned).read() != 0 {
                // `RtlCreateActivationContext`'s copy (`copy_blob`'s block).
                drop(HeapBlock::from_raw(field!(self.0, ActCtxObject.blob).read()));
            }
            drop(ptr::object_from_raw(self.0.addr()));
        }
    }
}

/// Add a reference to `h` if it is a live object (NULL and
/// `INVALID_HANDLE_VALUE` are ignored).
fn add_ref_handle(h: u64) {
    if let Some(c) = ActCtx::from_handle(h) {
        c.add_ref();
    }
}

/// Release a reference to `h` if it is a live object.
fn release_handle(h: u64) {
    if let Some(c) = ActCtx::from_handle(h) {
        c.release();
    }
}

/// An object's compiled context, read with a reference held on the object
/// (D683): `RtlReleaseActivationContext` on another thread cannot free
/// `RtlCreateActivationContext`'s copy while it is borrowed. The defaults
/// (`STATIC`) are never freed and take no reference. `o` is not checked to
/// be a live object, as before: a frame's context is the program's (frames
/// hold no reference, D315), and the reference is taken only on a live one.
pub(crate) struct ActCtxRef {
    o: GuestPtr<ActCtxObject>,
}

impl ActCtxRef {
    fn new(o: u64) -> Option<ActCtxRef> {
        if o == 0 {
            return None;
        }
        add_ref_handle(o);
        Some(ActCtxRef { o: GuestPtr::new(o) })
    }

    /// The blob's address and length, for `ptr::held_blob`.
    pub(crate) fn blob_range(&self) -> (u64, usize) {
        (field!(self.o, ActCtxObject.blob).read(), field!(self.o, ActCtxObject.len).read() as usize)
    }

    /// The compiled context, borrowed for as long as the reference
    /// (`ptr::held_blob`, D689's fourth `unsafe` site).
    fn blob(&self) -> Option<Blob<'_>> {
        Blob::new(ptr::held_blob(self)).ok()
    }
}

impl Drop for ActCtxRef {
    fn drop(&mut self) {
        release_handle(self.o.addr());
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
    fn slot(teb: u64) -> GuestPtr<nt_types::Ptr> {
        field!(GuestPtr::<Teb>::new(teb), Teb.activation_context_stack_pointer)
    }

    /// The stack of the thread whose TEB is `teb`, if it has one.
    fn of(teb: u64) -> Option<Stack> {
        let s = Stack::slot(teb).read();
        (s != 0).then(|| Stack(GuestPtr::new(nt_types::wide(s))))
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
        let s = Stack::new(if teb == ptr::teb() { 2 } else { 0 })?;
        // The thread's (its TEB's) from now on, until `free`.
        Stack::slot(teb).write(nt_types::narrow(s.0.addr()));
        Some(s)
    }

    /// An empty stack with `flags`, which [`free`](Stack::free) frees.
    fn new(flags: u32) -> Option<Stack> {
        let block = HeapBlock::new_zeroed(size_of::<ActivationContextStack>() as u64)?;
        let s = Stack(GuestPtr::new(block.into_raw()));
        s.0.write(ActivationContextStack {
            flags,
            next_cookie_sequence_number: 1,
            stack_id: NEXT_STACK.fetch_add(1, Ordering::Relaxed) & 0x0FFF_FFFF,
            ..Default::default()
        });
        Some(s)
    }

    fn active_field(self) -> GuestPtr<nt_types::Ptr> {
        field!(self.0, ActivationContextStack.active_frame)
    }

    /// `ActiveFrame` as it is, NULL included.
    fn active_frame(self) -> FramePtr {
        FramePtr::new(nt_types::wide(self.active_field().read()))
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

    /// The high half of every cookie this stack issues. A cookie is a
    /// `ULONG_PTR`: in 32-bit code its high 16 bits are the marker and 12
    /// bits of the stack's id, its low 16 the sequence (D1153).
    fn cookie_high(self) -> u64 {
        let id = u64::from(field!(self.0, ActivationContextStack.stack_id).read());
        if cfg!(target_arch = "x86") { 0x1000_0000 | (id & 0xFFF) << 16 } else { (0x1000_0000 | id) << 32 }
    }

    /// The part of a cookie that is the sequence.
    const COOKIE_SEQUENCE: u64 = if cfg!(target_arch = "x86") { 0xFFFF } else { 0xFFFF_FFFF };

    /// Push a frame for `h` (0 allowed) with `flags`; its cookie, from this
    /// stack's sequence. With `RELEASE_ON_DEACTIVATION` in `flags` the frame
    /// takes over a reference to `h` and releases it when it goes (D685).
    fn push(self, h: u64, flags: u32) -> Option<u64> {
        let mut frame = guest_common::try_box!(Frame::default(), ProcessHeap::new()).ok()?;
        let next = field!(self.0, ActivationContextStack.next_cookie_sequence_number);
        let seq = next.read();
        next.write(seq.wrapping_add(1));
        let cookie = self.cookie_high() | (u64::from(seq) & Stack::COOKIE_SEQUENCE);
        // The frame is this function's alone until `link` publishes it.
        *frame = Frame {
            frame: RtlActivationContextStackFrame {
                previous: nt_types::narrow(nt_types::wide(self.active_field().read())),
                activation_context: nt_types::narrow(h),
                flags,
                _pad: Default::default(),
            },
            cookie,
        };
        self.link(frame);
        Some(cookie)
    }

    /// Put `frame` on top: the stack's until it is taken off.
    fn link(self, frame: Box<Frame, ProcessHeap>) -> FramePtr {
        let f = FramePtr::new(Box::into_raw_with_allocator(frame).0 as u64);
        self.active_field().write(nt_types::narrow(f.addr()));
        f
    }

    /// Take frame `f` off the top (`ActiveFrame` becomes its `Previous`)
    /// and own it again.
    fn unlink(self, f: FramePtr) -> Option<OwnedFrame> {
        self.active_field().write(nt_types::narrow(f.previous()));
        Stack::take(f)
    }

    /// Own frame `f` again: a frame this stack's code linked, found by
    /// walking a stack from its `ActiveFrame` (D689's first `unsafe` site,
    /// `ptr::frame_from_raw`). The only place a frame goes back in its box.
    /// `None` for a frame of a program's own
    /// ([`RtlActivateActivationContextUnsafeFast`]), which is no block of the
    /// heap and stays the program's.
    fn take(f: FramePtr) -> Option<OwnedFrame> {
        let ours = f.flags() & frame_flags::HEAP_ALLOCATED != 0 || is_heap_block(f.addr());
        ours.then(|| OwnedFrame(ptr::frame_from_raw(f.addr())))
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
        let seq = cookie & Stack::COOKIE_SEQUENCE;
        let next = field!(s.0, ActivationContextStack.next_cookie_sequence_number).read();
        if cookie - seq == s.cookie_high() && seq != 0 && seq < u64::from(next) {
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
                previous: nt_types::narrow(nt_types::wide(stack.active_field().read())),
                activation_context: 0,
                flags: frame_flags::OBSERVED_INIT_ROUTINE,
                _pad: Default::default(),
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
    let ok = ptr::GuestFn::<extern "system" fn(nt_types::Ptr, u32, nt_types::Ptr) -> u32>::new(entry).call((
        nt_types::narrow(base),
        reason,
        nt_types::narrow(reserved),
    ));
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
    data: Ptr,
    _extra: u32,
    _notify: Ptr,
    _context: Ptr,
    out: Ptr,
) -> u32 {
    let data = nt_types::wide(data);
    let _notify = nt_types::wide(_notify);
    let _context = nt_types::wide(_context);
    let out = nt_types::wide(out);
    if data == 0 || out == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let (copy, len) = match copy_blob(data) {
        Ok(c) => c,
        Err(s) => return s,
    };
    let Some(o) = new_object(copy.addr(), len, true, 0) else { return NtStatus::NO_MEMORY.to_raw() };
    // The object owns the copy (`ActCtx::release`); the caller owns the
    // object.
    let _ = copy.into_raw();
    write_ptr(out, into_handle(o));
    NtStatus::SUCCESS.to_raw()
}

/// `VOID RtlAddRefActivationContext(HANDLE ActCtx)`: NULL and
/// `INVALID_HANDLE_VALUE` are ignored.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddRefActivationContext(h: Ptr) {
    let h = nt_types::wide(h);
    add_ref_handle(h);
}

/// `VOID RtlReleaseActivationContext(HANDLE ActCtx)`: the last reference
/// frees it, active or not (run r1).
#[unsafe(no_mangle)]
pub extern "system" fn RtlReleaseActivationContext(h: Ptr) {
    let h = nt_types::wide(h);
    release_handle(h);
}

/// `NTSTATUS RtlZombifyActivationContext(HANDLE ActCtx)`: marked; a zombie
/// still answers (run r2).
#[unsafe(no_mangle)]
pub extern "system" fn RtlZombifyActivationContext(h: Ptr) -> u32 {
    let h = nt_types::wide(h);
    let Some(c) = ActCtx::from_handle(h) else { return NtStatus::INVALID_PARAMETER.to_raw() };
    c.zombify();
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlActivateActivationContext(ULONG Flags, HANDLE ActCtx, PULONG_PTR Cookie)`:
/// the Ex function on the calling thread, `Flags` 0 only.
#[unsafe(no_mangle)]
pub extern "system" fn RtlActivateActivationContext(flags: u32, h: Ptr, cookie: Ptr) -> u32 {
    let h = nt_types::wide(h);
    let cookie = nt_types::wide(cookie);
    if flags != 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    RtlActivateActivationContextEx(0, nt_types::narrow(ptr::teb()), nt_types::narrow(h), nt_types::narrow(cookie))
}

/// `NTSTATUS RtlActivateActivationContextEx(ULONG Flags, PTEB Teb, PVOID ActivationContext,
/// PULONG_PTR Cookie)`: push a frame on `Teb`'s stack, which may be another
/// thread's (`CreateRemoteThreadEx` activates on a new thread before it
/// runs). With `RELEASE_ON_STACK_DEALLOCATION` the frame takes over the
/// caller's reference (D685). A NULL `Teb` is minwine's
/// `STATUS_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlActivateActivationContextEx(flags: u32, teb: Ptr, h: Ptr, cookie: Ptr) -> u32 {
    let teb = nt_types::wide(teb);
    let h = nt_types::wide(h);
    let cookie = nt_types::wide(cookie);
    if flags & !ACTIVATE_EX_RELEASE_ON_STACK_DEALLOCATION != 0
        || teb == 0
        || h == INVALID_HANDLE
        || cookie == 0
        || (h != 0 && ActCtx::from_handle(h).is_none())
    {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    match push(teb, h, flags & ACTIVATE_EX_RELEASE_ON_STACK_DEALLOCATION != 0) {
        Some(c) => {
            write_ptr(cookie, c);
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
pub extern "system" fn RtlDeactivateActivationContext(_flags: u32, cookie: Ptr) {
    let cookie = nt_types::wide(cookie);
    if let Err(s) = Stack::pop_cookie(cookie) {
        crate::except::RtlRaiseStatus(s);
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x48, x86 = 0x24, no_padding)]
    /// `RTL_CALLER_ALLOCATED_ACTIVATION_CONTEXT_STACK_FRAME_EXTENDED`, 0x48
    /// bytes (phnt): the program's `Size` and `Format`, the frame, and four
    /// extra words. Where the frame is in it is inferred.
    #[repr(C)]
    pub(crate) struct CallerFrame {
        size: nt_types::Ptr = 0 | 0,
        format: u32 = 8 | 4,
        _pad: [u8; nt_types::pick(4, 0)] = 0xC | 8,
        frame: RtlActivationContextStackFrame = 0x10 | 8,
        extra: [nt_types::Ptr; 4] = 0x28 | 0x14,
    }
}

/// `VOID FASTCALL RtlActivateActivationContextUnsafeFast(PVOID CallerFrame,
/// PVOID ActivationContext)`: push the program's own frame, which is not
/// checked, no more than the context is. Without memory for the thread's
/// activation stack nothing is pushed.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlActivateActivationContextUnsafeFast(caller: Ptr, h: Ptr) {
    activate_own(caller, h)
}

/// The same in x86's registers.
#[cfg(target_arch = "x86")]
#[unsafe(no_mangle)]
pub extern "fastcall" fn RtlActivateActivationContextUnsafeFast(caller: Ptr, h: Ptr) {
    activate_own(caller, h)
}

fn activate_own(caller: Ptr, h: Ptr) {
    let frame = field!(GuestPtr::<CallerFrame>::new(nt_types::wide(caller)), CallerFrame.frame);
    let Some(stack) = Stack::get_or_make(ptr::teb()) else { return };
    frame.write(RtlActivationContextStackFrame {
        previous: stack.active_field().read(),
        activation_context: h,
        flags: frame_flags::OBSERVED_INIT_ROUTINE,
        _pad: Default::default(),
    });
    stack.active_field().write(nt_types::narrow(frame.addr()));
}

/// `VOID FASTCALL RtlDeactivateActivationContextUnsafeFast(PVOID CallerFrame)`:
/// frames still above it go with it, and one that is not on the stack is let
/// be (both inferred).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeactivateActivationContextUnsafeFast(caller: Ptr) {
    deactivate_own(caller)
}

/// The same in x86's registers.
#[cfg(target_arch = "x86")]
#[unsafe(no_mangle)]
pub extern "fastcall" fn RtlDeactivateActivationContextUnsafeFast(caller: Ptr) {
    deactivate_own(caller)
}

fn deactivate_own(caller: Ptr) {
    let frame = field!(GuestPtr::<CallerFrame>::new(nt_types::wide(caller)), CallerFrame.frame);
    if let Some(stack) = Stack::current() {
        stack.pop_through(FramePtr::new(frame.addr()));
    }
}

/// `NTSTATUS RtlAllocateActivationContextStack(PACTIVATION_CONTEXT_STACK
/// *ActivationContextStack)`: an empty stack, for a thread. One that is there
/// already stays (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlAllocateActivationContextStack(out: Ptr) -> u32 {
    let out = GuestPtr::<Ptr>::new(nt_types::wide(out));
    if out.read() == 0 {
        let Some(s) = Stack::new(0) else { return NtStatus::NO_MEMORY.to_raw() };
        out.write(nt_types::narrow(s.0.addr()));
    }
    NtStatus::SUCCESS.to_raw()
}

/// `VOID RtlFreeActivationContextStack(PACTIVATION_CONTEXT_STACK
/// ActivationContextStack)`: with the frames on it.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeActivationContextStack(stack: Ptr) {
    if stack != 0 {
        Stack(GuestPtr::new(nt_types::wide(stack))).free();
    }
}

/// `BOOLEAN RtlIsActivationContextActive(PACTIVATION_CONTEXT
/// ActivationContext)`: whether a frame of the thread's stack has it, the top
/// one or not (seen running Wine).
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsActivationContextActive(h: Ptr) -> u8 {
    Stack::current().is_some_and(|s| s.frames().any(|f| f.context() == nt_types::wide(h))).into()
}

/// `NTSTATUS RtlQueryInformationActiveActivationContext(ACTIVATION_CONTEXT_INFO_CLASS
/// Class, PVOID Information, SIZE_T Length, PSIZE_T ReturnLength)`: the query
/// with `USE_ACTIVE` (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryInformationActiveActivationContext(class: u32, buf: Ptr, len: Ptr, ret: Ptr) -> u32 {
    RtlQueryInformationActivationContext(QUERY_USE_ACTIVE, 0, 0, class, buf, len, ret)
}

/// `NTSTATUS RtlGetActiveActivationContext(PHANDLE ActCtx)`: with a
/// reference; NULL while nothing (or NULL) is activated.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetActiveActivationContext(out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if out == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let h = Stack::active().unwrap_or(0);
    add_ref_handle(h);
    write_ptr(out, h);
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
    if ActCtx::from_handle(h).is_none() {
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

/// Write string `s` of the compiled context at `dst`, unit by unit, then
/// a NUL.
fn copy_str(dst: u64, b: &Blob<'_>, s: blob::Str) {
    let dst = GuestPtr::<u16>::new(dst);
    let mut n = 0;
    for u in b.units(s) {
        dst.add(n).write(u);
        n += 1;
    }
    dst.add(n).write(0);
}

/// `NTSTATUS RtlQueryInformationActivationContext(ULONG Flags, HANDLE ActCtx, PVOID SubInstanceIndex,
/// ACTIVATION_CONTEXT_INFO_CLASS Class, PVOID Buffer, SIZE_T Length, PSIZE_T Returned)`:
/// the basic (1), detailed (2), assembly-detailed (3), run-level (5) and
/// compatibility (6) classes.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryInformationActivationContext(
    flags: u32,
    h: Ptr,
    sub: Ptr,
    class: u32,
    buf: Ptr,
    len: Ptr,
    ret: Ptr,
) -> u32 {
    let h = nt_types::wide(h);
    let sub = nt_types::wide(sub);
    let buf = nt_types::wide(buf);
    let len = nt_types::wide(len);
    let ret = nt_types::wide(ret);
    let o = match resolve(flags, h) {
        Ok(o) => o,
        Err(s) => return s,
    };
    let held = ActCtxRef::new(o);
    let b = held.as_ref().and_then(ActCtxRef::blob);
    let mut a = Answer { buf, len, need: 0 };
    let status = match class {
        1 => {
            a.need = size_of::<ActivationContextBasicInformation>() as u64;
            if a.fits() {
                // The process default answers NULL (run r1).
                let handle = if o == process_obj() && (flags & QUERY_USE_ACTIVE != 0 || h == 0) { 0 } else { o };
                if flags & QUERY_NO_ADDREF == 0 {
                    add_ref_handle(handle);
                }
                // `dwFlags` and the padding zero, as before (D689 §3).
                GuestPtr::new(buf).write(ActivationContextBasicInformation {
                    act_ctx: nt_types::narrow(handle),
                    ..Default::default()
                });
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
            a.need = size_of::<ActivationContextRunLevelInformation>() as u64;
            if a.fits() {
                let (level, ui) = b.map_or((0, 0), |b| b.run_level());
                GuestPtr::new(buf).write(ActivationContextRunLevelInformation {
                    flags: 0,
                    run_level: level,
                    ui_access: ui,
                });
            }
            0
        }
        6 => {
            let info = GuestPtr::<ActivationContextCompatibilityInformation>::new(buf);
            match b {
                None => {
                    // No context: nothing returned (run r1: size 0); only
                    // `ElementCount` is written, as before.
                    if buf != 0 && len >= size_of::<u32>() as u64 {
                        field!(info, ActivationContextCompatibilityInformation.element_count).write(0);
                    }
                    0
                }
                Some(b) => {
                    let c = b.compat();
                    a.need = (size_of::<ActivationContextCompatibilityInformation>() + c.len()) as u64;
                    if a.fits() {
                        info.write(ActivationContextCompatibilityInformation {
                            element_count: (c.len() / blob::COMPAT_SIZE) as u32,
                            _pad: Default::default(),
                        });
                        // The elements, as the compiled context holds them.
                        ptr::write_bytes(info.add(1).cast(), c);
                    }
                    0
                }
            }
        }
        4 => return NtStatus::NOT_SUPPORTED.to_raw(),
        _ => return STATUS_INVALID_PARAMETER_3,
    };
    if status != 0 {
        return status;
    }
    if ret != 0 {
        write_ptr(ret, a.need);
    }
    if a.need > 0 && !a.fits() {
        return NtStatus::BUFFER_TOO_SMALL.to_raw();
    }
    NtStatus::SUCCESS.to_raw()
}

/// `ACTIVATION_CONTEXT_DETAILED_INFORMATION`: 64 bytes, then the root
/// manifest's path and the application directory.
fn detailed(a: &mut Answer, b: Option<&Blob<'_>>) -> u32 {
    let info = GuestPtr::<ActivationContextDetailedInformation>::new(a.buf);
    let fixed = size_of::<ActivationContextDetailedInformation>() as u64;
    let Some(b) = b else {
        a.need = fixed;
        if a.fits() {
            info.write(ActivationContextDetailedInformation::default());
        }
        return 0;
    };
    let root = b.assembly(0);
    let man = root.manifest.len as u64 + 2;
    let dir = root.directory.len as u64 + 4;
    a.need = fixed + man + dir;
    if a.fits() {
        // The strings follow the fixed part: the manifest's path, then the
        // directory with a backslash.
        let manifest = info.add(1).addr();
        let d = manifest + man;
        // Every field not set here, the padding included, is zero, as the
        // fill before did (D689 §3).
        info.write(ActivationContextDetailedInformation {
            format_version: 1,
            assembly_count: b.count(blob::S_ASSEMBLY) as u32,
            root_manifest_path_type: 2,
            root_manifest_path_chars: root.manifest.len / 2,
            root_configuration_path_type: 1,
            app_dir_path_type: 2,
            app_dir_path_chars: root.directory.len / 2 + 1,
            root_manifest_path: nt_types::narrow(manifest),
            app_dir_path: nt_types::narrow(d),
            ..Default::default()
        });
        copy_str(manifest, b, root.manifest);
        copy_str(d, b, root.directory);
        let end = GuestPtr::<u8>::new(d).add(root.directory.len as usize).cast::<u16>();
        end.write(b'\\' as u16);
        end.add(1).write(0);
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
    let info = GuestPtr::<ActivationContextAssemblyDetailedInformation>::new(a.buf);
    a.need = size_of::<ActivationContextAssemblyDetailedInformation>() as u64 + id + man + dir;
    if a.fits() {
        // The strings follow the fixed part: the identity, the manifest's
        // path, then (not for the root) the directory.
        let s = info.add(1).addr();
        // Every field not set here, the padding included, is zero, as the
        // fill before did (D689 §3).
        info.write(ActivationContextAssemblyDetailedInformation {
            flags: if root { 0x11 } else { 0 },
            encoded_assembly_identity_length: x.identity.len,
            manifest_path_type: 2,
            manifest_path_length: x.manifest.len,
            policy_path_type: 1,
            manifest_version_major: 1,
            assembly_directory_name_length: if root { 0 } else { x.directory.len },
            assembly_encoded_assembly_identity: nt_types::narrow(s),
            assembly_manifest_path: nt_types::narrow(s + id),
            assembly_directory_name: if root { 0 } else { nt_types::narrow(s + id + man) },
            ..Default::default()
        });
        copy_str(s, b, x.identity);
        copy_str(s + id, b, x.manifest);
        if !root {
            copy_str(s + id + man, b, x.directory);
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
        let Some(held) = ActCtxRef::new(o) else { continue };
        if let Some(b) = held.blob()
            && let Some(found) = f(&b)
        {
            return Some(answer(o, &b, &found));
        }
    }
    None
}

/// The path the active context gives the DLL file `name`, and where the name starts in it: in its assembly's directory, which is
/// `System32` for the ones built in (D316).
pub(crate) fn dll_file(name: impl Iterator<Item = u16> + Clone) -> Option<Result<(Scratch, usize), NtStatus>> {
    search(
        |b| b.find(blob::S_DLL, name.clone()),
        |_, b, f| {
            // The roster counts from 1.
            let directory = b.assembly((f.roster as usize).saturating_sub(1)).directory;
            let start = directory.len as usize / 2 + 1;
            let mut path = scratch(start + name.clone().count()).ok_or(NtStatus::NO_MEMORY)?;
            let units = b.units(directory).chain([u16::from(b'\\')]).chain(name.clone());
            path.iter_mut().zip(units).for_each(|(to, u)| *to = u);
            Ok((path, start))
        },
    )
}

/// Fill an `ACTCTX_SECTION_KEYED_DATA` (`cbSize` at least 0x40, checked by
/// the caller): field by field, up to the program's `cbSize`, never whole
/// (D689 §4). `AssemblyMetadata` is not written.
fn fill_keyed(data: u64, flags: u32, o: u64, b: &Blob<'_>, f: &Found) {
    type K = ActCtxSectionKeyedData;
    let k = GuestPtr::<K>::new(data);
    let size = field!(k, K.cb_size).read();
    let base = b.bytes().as_ptr() as u64;
    field!(k, K.data_format_version).write(1);
    field!(k, K.data).write(nt_types::narrow(base + f.data.off as u64));
    field!(k, K.length).write(f.data.len);
    field!(k, K.section_global_data).write(0);
    field!(k, K.section_global_data_length).write(0);
    field!(k, K.section_base).write(nt_types::narrow(base + f.section.off as u64));
    field!(k, K.section_total_length).write(f.section.len);
    let defaults = o == process_obj() || o == SYSTEM.load(Ordering::Acquire);
    let h = if flags & FIND_RETURN_HACTCTX != 0 && !defaults { o } else { 0 };
    add_ref_handle(h);
    field!(k, K.act_ctx).write(nt_types::narrow(h));
    if size >= K::SIZE_TO_ASSEMBLY_ROSTER_INDEX {
        field!(k, K.assembly_roster_index).write(f.roster);
    }
    if size >= K::SIZE_TO_FLAGS {
        field!(k, K.flags).write(0);
    }
}

fn check_keyed(flags: u32, data: u64) -> Result<(), u32> {
    if flags & !(FIND_RETURN_HACTCTX | FIND_RETURN_FLAGS | FIND_RETURN_METADATA) != 0
        || data == 0
        || field!(GuestPtr::<ActCtxSectionKeyedData>::new(data), ActCtxSectionKeyedData.cb_size).read()
            < ActCtxSectionKeyedData::SIZE_TO_ACT_CTX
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
    ext: Ptr,
    section: u32,
    name: Ptr,
    data: Ptr,
) -> u32 {
    let ext = nt_types::wide(ext);
    let name = nt_types::wide(name);
    let data = nt_types::wide(data);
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
    let name = GuestPtr::<UnicodeString>::new(name);
    let n = field!(name, UnicodeString.length).read() as usize / 2;
    let buf = field!(name, UnicodeString.buffer).read();
    // Read unit by unit as the lookup compares, again for each context.
    let key = GuestSlice::new(GuestPtr::from(buf), n).iter();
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
    ext: Ptr,
    section: u32,
    guid: Ptr,
    data: Ptr,
) -> u32 {
    let ext = nt_types::wide(ext);
    let guid = nt_types::wide(guid);
    let data = nt_types::wide(data);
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
    ptr::read_bytes_into(GuestPtr::new(guid), &mut g);
    let found = search(
        |b| b.find_com(&g),
        |o, b, f| {
            fill_keyed(data, flags, o, b, f);
            // The entry names its ProgID and DLL by offsets in the
            // compiled context: the answer names that context as the
            // section's global data (D319, amending D313).
            let k = GuestPtr::<ActCtxSectionKeyedData>::new(data);
            field!(k, ActCtxSectionKeyedData.section_global_data).write(nt_types::narrow(b.bytes().as_ptr() as u64));
            field!(k, ActCtxSectionKeyedData.section_global_data_length).write(b.len() as u32);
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
    h: Ptr,
    ns: Ptr,
    name: Ptr,
    buf: Ptr,
    size: Ptr,
    written: Ptr,
) -> u32 {
    let h = nt_types::wide(h);
    let ns = nt_types::wide(ns);
    let name = nt_types::wide(name);
    let buf = nt_types::wide(buf);
    let size = nt_types::wide(size);
    let written = nt_types::wide(written);
    if flags != 0 || name == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let o = match if h == 0 { resolve(QUERY_USE_ACTIVE, 0) } else { resolve(0, h) } {
        Ok(o) => o,
        Err(s) => return s,
    };
    let Some(held) = ActCtxRef::new(o) else { return STATUS_SXS_KEY_NOT_FOUND };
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
        GuestSlice::new(GuestPtr::new(ns), n).read_into(&mut nsb[..n]);
        n
    };
    let mut nameb = [0u16; 128];
    let mn = ptr::wcslen(name).min(nameb.len());
    GuestSlice::new(GuestPtr::new(name), mn).read_into(&mut nameb[..mn]);
    let Some(v) = b.setting(&nsb[..nn], &nameb[..mn]) else { return STATUS_SXS_KEY_NOT_FOUND };
    let chars = v.len as u64 / 2 + 1;
    if written != 0 {
        write_ptr(written, chars);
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
    let o = GuestPtr::<ActCtxObject>::new(o);
    let (blob, len) = (field!(o, ActCtxObject.blob).read(), field!(o, ActCtxObject.len).read());
    Blob::new(ptr::peb_activation_context(blob, len as usize)).ok()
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
