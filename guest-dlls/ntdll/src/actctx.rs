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
use core::ffi::c_void;
use core::mem::size_of;
use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::atomic::Atomic;
use guest_common::field;
use guest_common::handle::HModule;
use manifest::blob::{self, Blob, Found};
use nt_types::abi::{
    ActCtxSectionKeyedData, ActivationContextAssemblyDetailedInformation, ActivationContextBasicInformation,
    ActivationContextCompatibilityInformation, ActivationContextDetailedInformation,
    ActivationContextRunLevelInformation, ActivationContextStack, Guid, Peb, Plain, RtlActivationContextStackFrame,
    Teb, UnicodeString, frame_flags,
};
use nt_types::layout::PAGE_SIZE;
use nt_types::{NtStatus, Ptr};

use crate::heap::{HeapBlock, HeapCopy, ProcessHeap, is_heap_block};
use crate::pathextra::status;
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice};
use crate::text::{self, Text};

/// A context's handle, which is the address of its object: the program's, so NULL,
/// `INVALID_HANDLE_VALUE` or anything else until [`ActCtx::from_handle`] says that it is one.
pub(crate) type Context = GuestPtr<ActCtxObject>;

nt_types::abi_struct! {
    #[layout(size = 40, no_padding)]
    /// A context object (D689 §1): minwine's own, 40 bytes on the process
    /// heap, a size a program can see in a heap walk (D688 rule 3). Its handle
    /// is its address (rule 4), and validation reads `magic` first.
    #[repr(C)]
    pub struct ActCtxObject {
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
    pub struct Frame {
        frame: RtlActivationContextStackFrame = 0,
        /// A [`Cookie`]; the upper half of a 32-bit one is zero.
        cookie: u64 = 0x18,
    }
}

/// What an activation returns, for the deactivation; 0 is none (D315).
#[derive(Clone, Copy, PartialEq, Eq, Default)]
#[repr(transparent)]
pub struct Cookie(Bits);

/// What a cookie is made of.
type Bits = Ptr; // raw-address: a cookie is a number

impl Cookie {
    const NONE: Cookie = Cookie(0);
    /// The part that is the sequence. A cookie is a `ULONG_PTR`: in 32-bit code its high 16
    /// bits are the marker and 12 bits of the stack's id, its low 16 the sequence (D1153).
    const SEQUENCE: Bits = nt_types::pick(0xFFFF_FFFF, 0xFFFF) as Bits;
}

/// A frame on a stack, by address. A program can read and write it through
/// the TEB, so it is reached through `GuestPtr` projections only, never a
/// Rust reference (D688 rule 1, D689 §2).
#[derive(Clone, Copy, PartialEq, Eq)]
struct FramePtr(GuestPtr<Frame>);

impl FramePtr {
    /// `None` for NULL.
    fn new(frame: GuestPtr<Frame>) -> Option<FramePtr> {
        (!frame.is_null()).then_some(FramePtr(frame))
    }

    fn header(self) -> GuestPtr<RtlActivationContextStackFrame> {
        field!(self.0, Frame.frame)
    }

    /// The frame below.
    fn previous(self) -> GuestPtr<Frame> {
        field!(self.header(), RtlActivationContextStackFrame.previous).cast().read()
    }

    /// NULL for a frame of NULL.
    fn context(self) -> Context {
        field!(self.header(), RtlActivationContextStackFrame.activation_context).cast().read()
    }

    fn flags(self) -> u32 {
        field!(self.header(), RtlActivationContextStackFrame.flags).read()
    }

    /// None for a frame of a program's own, which has none.
    fn cookie(self) -> Cookie {
        if self.flags() & frame_flags::HEAP_ALLOCATED == 0 {
            Cookie::NONE
        } else {
            field!(self.0, Frame.cookie).cast().read()
        }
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
        let f = FramePtr(GuestPtr::of(&mut *self.0));
        if f.flags() & frame_flags::RELEASE_ON_DEACTIVATION != 0 {
            release_handle(f.context());
        }
    }
}

/// `RTL_ACTIVATE_ACTIVATION_CONTEXT_EX_FLAG_RELEASE_ON_STACK_DEALLOCATION`.
const ACTIVATE_EX_RELEASE_ON_STACK_DEALLOCATION: u32 = 1;

static PROCESS: Atomic<Context> = Atomic::zero();
static SYSTEM: Atomic<Context> = Atomic::zero();
static NEXT_STACK: AtomicU32 = AtomicU32::new(1);

const SECTION_NOT_FOUND: NtStatus = NtStatus(0xC015_0001);
const INVALID_DATA_FORMAT: NtStatus = NtStatus(0xC015_0003);
const KEY_NOT_FOUND: NtStatus = NtStatus(0xC015_0008);
const EARLY_DEACTIVATION: NtStatus = NtStatus(0xC015_000F);

/// `RTL_QUERY_ACTIVATION_CONTEXT_FLAG_*`.
const QUERY_USE_ACTIVE: u32 = 1;
const QUERY_IS_HMODULE: u32 = 2;
const QUERY_IS_ADDRESS: u32 = 4;
const QUERY_NO_ADDREF: u32 = 0x8000_0000;
/// All of them, and one that Windows takes too and minwine does not know the use of (run A37).
const QUERY_FLAGS: u32 = QUERY_USE_ACTIVE | QUERY_IS_HMODULE | QUERY_IS_ADDRESS | QUERY_NO_ADDREF | 0x4000_0000;

/// `FIND_ACTCTX_SECTION_KEY_RETURN_*`.
const FIND_RETURN_HACTCTX: u32 = 1;
const FIND_RETURN_FLAGS: u32 = 2;
const FIND_RETURN_METADATA: u32 = 4;

/// A context object over the `len` bytes at `blob`, which it frees in `release`
/// when `owned`; `None` without memory. Handed out with [`into_handle`].
fn new_object(blob: u64, len: usize, owned: bool, flags: u32) -> Option<Box<ActCtxObject, ProcessHeap>> {
    let o = ActCtxObject { magic: MAGIC, flags, refs: 1, _pad: 0, blob, len: len as u64, owned: owned as u64 };
    guest_common::try_box!(o, ProcessHeap::new()).ok()
}

/// The object's address, its handle from now on: the program's, or a
/// static slot's. [`ActCtx::release`] frees it.
fn into_handle(o: Box<ActCtxObject, ProcessHeap>) -> Context {
    Context::new(Box::into_raw_with_allocator(o).0 as u64)
}

/// The static object of the compiled context that `field` of the PEB names, if it is one.
/// A pointer of the PEB, whose layout has numbers.
type Field = GuestPtr<Ptr>; // raw-address: nt-types' layout

/// Nothing frees or changes the PEB's contexts while the process runs (the
/// view of `ptr::peb_activation_context`); `RtlCreateActivationContext`
/// checks its own copy of the program's data instead.
fn default_object(field: Field) -> Option<Box<ActCtxObject, ProcessHeap>> {
    let at = nt_types::wide(field.read()); // raw-address: the PEB's layout has numbers
    if at == 0 {
        return None;
    }
    let len = ptr::activation_context_total(at) as usize;
    Blob::new(ptr::peb_activation_context(at, len)).ok()?;
    new_object(at, len, false, STATIC)
}

/// A copy of the compiled context the program passes at `data`, checked
/// once copied, so the program cannot change it between the check and the
/// copy (D683). The header is copied and
/// checked first, as `Blob::new` would, so data that is no compiled context
/// is refused before its total size is believed.
fn copy_blob(data: GuestPtr<u8>) -> Result<HeapCopy, NtStatus> {
    let mut head = [0u8; blob::HEADER];
    ptr::read_bytes_into(data, &mut head);
    let head = blob::Header::read_from(&head).ok_or(INVALID_DATA_FORMAT)?;
    let len = head.total as usize;
    if head.magic != blob::MAGIC
        || head.version != blob::VERSION
        || head.sections as usize != blob::SECTIONS
        || len < blob::HEADER
    {
        return Err(INVALID_DATA_FORMAT);
    }
    // Bad memory raises before there is a copy.
    for at in (0..len - 1).step_by(PAGE_SIZE as usize).chain([len - 1]) {
        data.add(at).read_once();
    }
    let copy = HeapCopy::copy_in(data, len as u64).ok_or(NtStatus::NO_MEMORY)?;
    match Blob::new(copy.as_slice()) {
        Ok(checked) if checked.len() <= len => Ok(copy),
        _ => Err(INVALID_DATA_FORMAT),
    }
}

/// The process default's object, NULL if there is none: made from the PEB at attach, or later
/// when `CreateActCtx` with `ACTCTX_FLAG_SET_PROCESS_DEFAULT` names one in a
/// process that had none (fixture run r1).
fn process_obj() -> Context {
    let o = PROCESS.load();
    if !o.is_null() {
        return o;
    }
    let Some(mut n) = default_object(field!(ptr::peb(), Peb.activation_context_data)) else { return Context::null() };
    match PROCESS.compare_exchange(Context::null(), GuestPtr::of(&mut *n)) {
        // The process default's for the rest of the process.
        Ok(()) => into_handle(n),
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
        if let Some(o) = default_object(field) {
            // The defaults are kept for the rest of the process.
            slot.store(into_handle(o));
        }
    }
}

/// A context handle checked to name a live object: not NULL, not
/// `INVALID_HANDLE_VALUE`, and its magic read first (D688 rule 4). Another
/// thread can still release it between the check and its use, as before
/// (D683's open race); [`ActCtxRef`] narrows that.
#[derive(Clone, Copy, PartialEq, Eq)]
struct ActCtx(Context);

/// `INVALID_HANDLE_VALUE`.
const INVALID: Context = Context::new(nt_types::wide(Ptr::MAX)); // raw-address: INVALID_HANDLE_VALUE

impl ActCtx {
    fn from_handle(h: Context) -> Option<ActCtx> {
        let named = !h.is_null() && h != INVALID && field!(h, ActCtxObject.magic).read() == MAGIC;
        named.then_some(ActCtx(h))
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
            field!(self.0, ActCtxObject.refs).fetch_add(1);
        }
    }

    /// One reference fewer; the last frees the object in one place: the
    /// magic cleared first, then the owned copy of the blob, then the
    /// object (D688 rule 10).
    fn release(self) {
        if self.flags() & STATIC != 0 {
            return;
        }
        if field!(self.0, ActCtxObject.refs).fetch_sub(1) == 1 {
            field!(self.0, ActCtxObject.magic).write(0);
            if field!(self.0, ActCtxObject.owned).read() != 0 {
                // `RtlCreateActivationContext`'s copy (`copy_blob`'s block).
                drop(HeapBlock::from_raw(field!(self.0, ActCtxObject.blob).read()));
            }
            drop(ptr::object_from_raw(self.0));
        }
    }
}

/// Add a reference to `h` if it is a live object (NULL and
/// `INVALID_HANDLE_VALUE` are ignored).
fn add_ref_handle(h: Context) {
    if let Some(c) = ActCtx::from_handle(h) {
        c.add_ref();
    }
}

/// Release a reference to `h` if it is a live object.
fn release_handle(h: Context) {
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
pub(crate) struct ActCtxRef(Context);

impl ActCtxRef {
    /// A new reference; `None` for NULL.
    fn new(o: Context) -> Option<ActCtxRef> {
        add_ref_handle(o);
        (!o.is_null()).then_some(ActCtxRef(o))
    }

    /// The program's from now on: `write` puts it where it wants it. If that is bad memory,
    /// it goes.
    fn give(self, write: impl FnOnce(Context)) {
        let (own, ()) = ptr::keeping(self, |own| write(own.0));
        core::mem::forget(own);
    }

    /// The compiled context's bytes, for `ptr::held_blob`.
    pub(crate) fn blob_range(&self) -> GuestSlice<u8> {
        let at = field!(self.0, ActCtxObject.blob).read();
        GuestSlice::new(GuestPtr::new(at), field!(self.0, ActCtxObject.len).read() as usize) // raw-address: the object's layout has numbers
    }

    /// The compiled context, borrowed for as long as the reference
    /// (`ptr::held_blob`, D689's fourth `unsafe` site).
    fn blob(&self) -> Option<Blob<'_>> {
        Blob::new(ptr::held_blob(self)).ok()
    }
}

impl Drop for ActCtxRef {
    fn drop(&mut self) {
        release_handle(self.0);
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
    fn slot(teb: GuestPtr<Teb>) -> GuestPtr<GuestPtr<ActivationContextStack>> {
        field!(teb, Teb.activation_context_stack_pointer).cast()
    }

    /// The stack of the thread whose TEB is `teb`, if it has one.
    fn of(teb: GuestPtr<Teb>) -> Option<Stack> {
        let s = Stack::slot(teb).read();
        (!s.is_null()).then_some(Stack(s))
    }

    /// The calling thread's stack, if it has one.
    fn current() -> Option<Stack> {
        Stack::of(ptr::this_teb())
    }

    /// The stack of the thread whose TEB is `teb`, made on first use. Its
    /// `Flags` is 2 when the thread makes its own; 0 when another thread
    /// makes it for a new thread's inherited frame (native run r5, D686).
    /// What 2 means is not known.
    fn get_or_make(teb: GuestPtr<Teb>) -> Option<Stack> {
        if let Some(s) = Stack::of(teb) {
            return Some(s);
        }
        let s = Stack::new(if teb == ptr::this_teb() { 2 } else { 0 })?;
        // The thread's (its TEB's) from now on, until `free`.
        Stack::slot(teb).write(s.0);
        Some(s)
    }

    /// An empty stack with `flags`, which [`free`](Stack::free) frees.
    fn new(flags: u32) -> Option<Stack> {
        let block = HeapBlock::new_zeroed(size_of::<ActivationContextStack>() as u64)?;
        let s = Stack(block.into_ptr());
        s.0.write(ActivationContextStack {
            flags,
            next_cookie_sequence_number: 1,
            stack_id: NEXT_STACK.fetch_add(1, Ordering::Relaxed) & 0x0FFF_FFFF,
            ..Default::default()
        });
        Some(s)
    }

    /// `ActiveFrame`: NULL without a frame.
    fn active_field(self) -> GuestPtr<GuestPtr<Frame>> {
        field!(self.0, ActivationContextStack.active_frame).cast()
    }

    /// The top frame, if any.
    fn top(self) -> Option<FramePtr> {
        FramePtr::new(self.active_field().read()) // raw-address: `FramePtr`'s, no number
    }

    /// The frames from the top down, following `Previous`.
    fn frames(self) -> impl Iterator<Item = FramePtr> {
        core::iter::successors(self.top(), |f| FramePtr::new(f.previous())) // raw-address: `FramePtr`'s, no number
    }

    /// The context of the calling thread's top frame: `None` without a
    /// frame, `Some(NULL)` for a frame of NULL.
    fn active() -> Option<Context> {
        Stack::current().and_then(Stack::top).map(FramePtr::context)
    }

    /// The high part of every cookie this stack issues.
    fn cookie_high(self) -> Bits {
        let id = field!(self.0, ActivationContextStack.stack_id).read() as Bits;
        const LOW_BITS: u32 = Cookie::SEQUENCE.count_ones();
        let high = nt_types::pick(0x1000_0000 | id as usize, 0x1000 | id as usize & 0xFFF) as Bits;
        high << LOW_BITS
    }

    /// Push a frame for `h` (0 allowed) with `flags`; its cookie, from this
    /// stack's sequence. With `RELEASE_ON_DEACTIVATION` in `flags` the frame
    /// takes over a reference to `h` and releases it when it goes (D685).
    fn push(self, h: Context, flags: u32) -> Option<Cookie> {
        let mut frame = guest_common::try_box!(Frame::default(), ProcessHeap::new()).ok()?;
        let next = field!(self.0, ActivationContextStack.next_cookie_sequence_number);
        let sequence = next.read();
        next.write(sequence.wrapping_add(1));
        let cookie = Cookie(self.cookie_high() | (sequence as Bits & Cookie::SEQUENCE));
        // The frame is this function's alone until `link` publishes it.
        *frame = Frame { frame: self.header(h, flags), cookie: nt_types::wide(cookie.0) }; // raw-address: a cookie is a number
        self.link(frame);
        Some(cookie)
    }

    /// The header of a frame that goes on top.
    fn header(self, h: Context, flags: u32) -> RtlActivationContextStackFrame {
        RtlActivationContextStackFrame {
            previous: self.active_field().read().arg(),
            activation_context: h.arg(),
            flags,
            _pad: Default::default(),
        }
    }

    /// Put `frame` on top: the stack's until it is taken off.
    fn link(self, frame: Box<Frame, ProcessHeap>) -> FramePtr {
        let f = GuestPtr::new(Box::into_raw_with_allocator(frame).0 as u64); // raw-address: a `Box`'s pointer
        self.active_field().write(f);
        FramePtr(f)
    }

    /// Take frame `f` off the top (`ActiveFrame` becomes its `Previous`)
    /// and own it again.
    fn unlink(self, f: FramePtr) -> Option<OwnedFrame> {
        self.active_field().write(f.previous());
        Stack::take(f)
    }

    /// Own frame `f` again: a frame this stack's code linked, found by
    /// walking a stack from its `ActiveFrame` (D689's first `unsafe` site,
    /// `ptr::frame_from_raw`). The only place a frame goes back in its box.
    /// `None` for a frame of a program's own
    /// ([`RtlActivateActivationContextUnsafeFast`]), which is no block of the
    /// heap and stays the program's.
    fn take(f: FramePtr) -> Option<OwnedFrame> {
        let ours = f.flags() & frame_flags::HEAP_ALLOCATED != 0 || is_heap_block(f.0);
        ours.then(|| OwnedFrame(ptr::frame_from_raw(f.0)))
    }

    /// Pop the calling thread's frame of `cookie`: `Ok` when popped or
    /// ignorable, otherwise the status Windows raises (run r2).
    fn pop_cookie(cookie: Cookie) -> Result<(), NtStatus> {
        if cookie == Cookie::NONE {
            return Ok(());
        }
        let Some(s) = Stack::current() else { return Err(NtStatus::INVALID_PARAMETER) };
        if let Some(f) = s.top()
            && f.cookie() == cookie
        {
            drop(s.unlink(f));
            return Ok(());
        }
        if s.frames().skip(1).any(|g| g.cookie() == cookie) {
            return Err(EARLY_DEACTIVATION);
        }
        // Issued by this stack and gone already: nothing to do.
        let sequence = cookie.0 & Cookie::SEQUENCE;
        let next = field!(s.0, ActivationContextStack.next_cookie_sequence_number).read();
        if cookie.0 - sequence == s.cookie_high() && sequence != 0 && sequence < next as Bits {
            return Ok(());
        }
        Err(NtStatus::INVALID_PARAMETER)
    }

    /// Take frame `f` off this stack, by identity, with any frame above it
    /// (D687: popped, releasing what they own, without raising). Nothing
    /// when this is no longer the calling thread's stack or `f` is no longer
    /// on it: the thread freed the stack, and the frame with it.
    fn pop_through(self, f: FramePtr) {
        if Stack::current() != Some(self) || !self.frames().any(|g| g == f) {
            return;
        }
        while let Some(top) = self.top() {
            drop(self.unlink(top));
            if top == f {
                return;
            }
        }
    }

    /// Free this stack, which its TEB no longer names, and every frame
    /// still on it, releasing the references frames own (D685).
    fn free(self) {
        let mut next = self.top();
        while let Some(f) = next {
            next = FramePtr::new(f.previous()); // raw-address: `FramePtr`'s, no number
            drop(Stack::take(f));
        }
        drop(HeapBlock::from_raw(self.0.addr())); // raw-address: a block has a number
    }
}

/// Push a frame for `h` (0 allowed) on the stack of the thread whose TEB is
/// `teb`, made if need be; its cookie. With `owns`, the frame takes over a
/// reference to `h` (D685) and has `Flags` 0x2B (D686), otherwise 0x28
/// (D684).
fn push(teb: GuestPtr<Teb>, h: Context, owns: bool) -> Option<Cookie> {
    let flags = if owns { frame_flags::OBSERVED_INHERITED } else { frame_flags::OBSERVED_PUSHED };
    Stack::get_or_make(teb)?.push(h, flags)
}

/// The frame a thread-pool callback runs under: the context its work item
/// was queued with, pushed on the calling thread's stack, popped by cookie
/// when the guard goes, ignoring the result (`pool.rs` `run`, as before).
pub(crate) struct PoolActivation(Cookie);

impl PoolActivation {
    /// `None` when nothing could be pushed.
    pub(crate) fn push(context: Context) -> Option<PoolActivation> {
        push(ptr::this_teb(), context, false).map(PoolActivation)
    }
}

impl Drop for PoolActivation {
    fn drop(&mut self) {
        let _ = Stack::pop_cookie(self.0);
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
        frame.frame = stack.header(Context::null(), frame_flags::OBSERVED_INIT_ROUTINE);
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
/// `BOOL WINAPI (HINSTANCE, DWORD, LPVOID)`, the frame popped; its `BOOL`. The arguments are
/// the runtime's, 64 bits each.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_call_init_routine(entry: u64, base: u64, reason: u32, reserved: u64) -> u32 {
    type DllMain = extern "system" fn(base: HModule, reason: u32, reserved: GuestPtr<c_void>) -> u32;
    let (entry, base, reserved) = (FnPtr::<DllMain>::new(entry), HModule::from_wide(base), GuestPtr::new(reserved)); // raw-address: the runtime's call has numbers
    // One that raises takes its frame along.
    ptr::keeping(InitFrame::push(), |_| entry.get().map_or(1, |entry| entry.call((base, reason, reserved)))).1
}

/// `BOOL minwine_module_context(PVOID Data, ULONG Enter, PVOID Reserved)`:
/// minwine's private export, no Windows API (D1625). The runtime calls it
/// around the entry points of a module that was loaded with the manifest of a
/// DLL, whose compiled context is at `Data` for the rest of the process:
/// `Enter` 1 makes that the calling thread's active context, 0 takes it off
/// again, with what the module left above it.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_module_context(data: GuestPtr<u8>, enter: u32, _reserved: GuestPtr<c_void>) -> u32 {
    let data = data.addr(); // raw-address: an ActCtxObject has its blob as a number
    if enter == 0 {
        let is = |f: &FramePtr| {
            ActCtx::from_handle(f.context()).is_some_and(|c| field!(c.0, ActCtxObject.blob).read() == data)
        };
        if let Some(stack) = Stack::current()
            && let Some(frame) = stack.frames().find(is)
        {
            stack.pop_through(frame);
        }
        return 1;
    }
    let len = ptr::activation_context_total(data) as usize;
    let Some(object) = new_object(data, len, false, 0) else { return 0 };
    // The frame's from now on, released with it.
    let context = into_handle(object);
    if push(ptr::this_teb(), context, true).is_none() {
        release_handle(context);
        return 0;
    }
    1
}

// ------------------------------------------------------------ exports

/// `NTSTATUS RtlCreateActivationContext(ULONG Flags, PVOID ActivationContextData,
/// ULONG ExtraBytes, PVOID NotificationRoutine, PVOID NotificationContext, PHANDLE ActCtx)`:
/// the data is a compiled context (D313), copied and then checked (D683).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateActivationContext(
    _flags: u32,
    data: GuestPtr<u8>,
    _extra: u32,
    _notify: GuestPtr<c_void>,
    _context: GuestPtr<c_void>,
    out: GuestPtr<Context>,
) -> NtStatus {
    if data.is_null() || out.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    status(copy_blob(data).and_then(|copy| {
        let len = copy.as_slice().len();
        let o = new_object(copy.addr(), len, true, 0).ok_or(NtStatus::NO_MEMORY)?; // raw-address: `new_object` stores a number
        // The object owns the copy (`ActCtx::release`), and its first reference is the
        // caller's.
        let _ = copy.into_raw();
        ActCtxRef(into_handle(o)).give(|h| out.write(h));
        Ok(())
    }))
}

/// `VOID RtlAddRefActivationContext(HANDLE ActCtx)`: NULL and
/// `INVALID_HANDLE_VALUE` are ignored.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddRefActivationContext(h: Context) {
    add_ref_handle(h);
}

/// `VOID RtlReleaseActivationContext(HANDLE ActCtx)`: the last reference
/// frees it, active or not (run r1).
#[unsafe(no_mangle)]
pub extern "system" fn RtlReleaseActivationContext(h: Context) {
    release_handle(h);
}

/// `NTSTATUS RtlZombifyActivationContext(HANDLE ActCtx)`: marked; a zombie
/// still answers (run r2).
#[unsafe(no_mangle)]
pub extern "system" fn RtlZombifyActivationContext(h: Context) -> NtStatus {
    let Some(c) = ActCtx::from_handle(h) else { return NtStatus::INVALID_PARAMETER };
    c.zombify();
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlActivateActivationContext(ULONG Flags, HANDLE ActCtx, PULONG_PTR Cookie)`:
/// the Ex function on the calling thread, `Flags` 0 only.
#[unsafe(no_mangle)]
pub extern "system" fn RtlActivateActivationContext(flags: u32, h: Context, cookie: GuestPtr<Cookie>) -> NtStatus {
    if flags != 0 {
        return NtStatus::INVALID_PARAMETER;
    }
    RtlActivateActivationContextEx(0, ptr::this_teb(), h, cookie)
}

/// `NTSTATUS RtlActivateActivationContextEx(ULONG Flags, PTEB Teb, PVOID ActivationContext,
/// PULONG_PTR Cookie)`: push a frame on `Teb`'s stack, which may be another
/// thread's (`CreateRemoteThreadEx` activates on a new thread before it
/// runs). With `RELEASE_ON_STACK_DEALLOCATION` the frame takes over the
/// caller's reference (D685). A NULL `Teb` is minwine's
/// `STATUS_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlActivateActivationContextEx(
    flags: u32,
    teb: GuestPtr<Teb>,
    h: Context,
    cookie: GuestPtr<Cookie>,
) -> NtStatus {
    if flags & !ACTIVATE_EX_RELEASE_ON_STACK_DEALLOCATION != 0
        || teb.is_null()
        || cookie.is_null()
        || !h.is_null() && ActCtx::from_handle(h).is_none()
    {
        return NtStatus::INVALID_PARAMETER;
    }
    // A bad place raises while there is no frame.
    cookie.probe_write();
    match push(teb, h, flags & ACTIVATE_EX_RELEASE_ON_STACK_DEALLOCATION != 0) {
        Some(own) => {
            cookie.write(own);
            NtStatus::SUCCESS
        }
        None => NtStatus::NO_MEMORY,
    }
}

/// `VOID RtlFreeThreadActivationContextStack(VOID)`: free the calling
/// thread's activation stack and every frame still on it, releasing the
/// references frames own (D685). `RtlExitUserThread` calls it.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeThreadActivationContextStack() {
    let Some(s) = Stack::current() else { return };
    Stack::slot(ptr::this_teb()).write(GuestPtr::null());
    s.free();
}

/// `VOID RtlDeactivateActivationContext(ULONG Flags, ULONG_PTR Cookie)`:
/// raises on an earlier frame's or an unknown cookie (D315).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeactivateActivationContext(_flags: u32, cookie: Cookie) {
    if let Err(status) = Stack::pop_cookie(cookie) {
        crate::except::RtlRaiseStatus(status);
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x48, x86 = 0x24, no_padding)]
    /// `RTL_CALLER_ALLOCATED_ACTIVATION_CONTEXT_STACK_FRAME_EXTENDED`, 0x48
    /// bytes (phnt): the program's `Size` and `Format`, the frame, and four
    /// extra words. The frame's place is what the functions below return (run A35).
    #[repr(C)]
    pub struct CallerFrame {
        size: nt_types::Ptr = 0 | 0, // raw-address: the size and reserved words
        format: u32 = 8 | 4,
        _pad: [u8; nt_types::pick(4, 0)] = 0xC | 8,
        frame: RtlActivationContextStackFrame = 0x10 | 8,
        extra: [nt_types::Ptr; 4] = 0x28 | 0x14, // raw-address: the size and reserved words
    }
}

/// `VOID FASTCALL RtlActivateActivationContextUnsafeFast(PVOID CallerFrame,
/// PVOID ActivationContext)`: push the program's own frame, which is not
/// checked, no more than the context is, and return it. Without memory for the thread's
/// activation stack nothing is pushed.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlActivateActivationContextUnsafeFast(caller: GuestPtr<CallerFrame>, h: Context) -> OwnFrame {
    activate_own(caller, h)
}

/// The same in x86's registers.
#[cfg(target_arch = "x86")]
#[unsafe(no_mangle)]
pub extern "fastcall" fn RtlActivateActivationContextUnsafeFast(caller: GuestPtr<CallerFrame>, h: Context) -> OwnFrame {
    activate_own(caller, h)
}

/// The frame in a [`CallerFrame`].
type OwnFrame = GuestPtr<RtlActivationContextStackFrame>;

fn activate_own(caller: GuestPtr<CallerFrame>, h: Context) -> OwnFrame {
    let frame = field!(caller, CallerFrame.frame);
    if let Some(stack) = Stack::get_or_make(ptr::this_teb()) {
        frame.write(stack.header(h, frame_flags::OBSERVED_INIT_ROUTINE));
        stack.active_field().write(frame.cast());
    }
    frame
}

/// `VOID FASTCALL RtlDeactivateActivationContextUnsafeFast(PVOID CallerFrame)`:
/// frames still above it go with it, and one that is not on the stack is let
/// be (both inferred).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeactivateActivationContextUnsafeFast(caller: GuestPtr<CallerFrame>) {
    deactivate_own(caller)
}

/// The same in x86's registers.
#[cfg(target_arch = "x86")]
#[unsafe(no_mangle)]
pub extern "fastcall" fn RtlDeactivateActivationContextUnsafeFast(caller: GuestPtr<CallerFrame>) {
    deactivate_own(caller)
}

fn deactivate_own(caller: GuestPtr<CallerFrame>) {
    let frame = field!(caller, CallerFrame.frame);
    if let Some(stack) = Stack::current() {
        stack.pop_through(FramePtr(frame.cast()));
    }
}

/// `NTSTATUS RtlAllocateActivationContextStack(PACTIVATION_CONTEXT_STACK
/// *ActivationContextStack)`: an empty stack, for a thread. One that is there
/// already stays (run A35).
#[unsafe(no_mangle)]
pub extern "system" fn RtlAllocateActivationContextStack(out: GuestPtr<GuestPtr<ActivationContextStack>>) -> NtStatus {
    if out.read().is_null() {
        // A place that is only read raises while there is no stack.
        out.probe_write();
        let Some(s) = Stack::new(0) else { return NtStatus::NO_MEMORY };
        out.write(s.0);
    }
    NtStatus::SUCCESS
}

/// `VOID RtlFreeActivationContextStack(PACTIVATION_CONTEXT_STACK
/// ActivationContextStack)`: with the frames on it.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeActivationContextStack(stack: GuestPtr<ActivationContextStack>) {
    if !stack.is_null() {
        Stack(stack).free();
    }
}

/// `BOOLEAN RtlIsActivationContextActive(PACTIVATION_CONTEXT
/// ActivationContext)`: whether a frame of the thread's stack has it, the top
/// one or not (seen running Wine).
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsActivationContextActive(h: Context) -> u8 {
    Stack::current().is_some_and(|s| s.frames().any(|f| f.context() == h)).into()
}

/// `NTSTATUS RtlQueryInformationActiveActivationContext(ACTIVATION_CONTEXT_INFO_CLASS
/// Class, PVOID Information, SIZE_T Length, PSIZE_T ReturnLength)`: the query
/// with `USE_ACTIVE` (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryInformationActiveActivationContext(
    class: u32,
    out: GuestPtr<u8>,
    len: usize,
    returned: GuestPtr<usize>,
) -> NtStatus {
    let (h, sub) = (Context::null(), GuestPtr::null());
    RtlQueryInformationActivationContext(QUERY_USE_ACTIVE, h, sub, class, out, len, returned)
}

/// `NTSTATUS RtlGetActiveActivationContext(PHANDLE ActCtx)`: with a
/// reference; NULL while nothing (or NULL) is activated.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetActiveActivationContext(out: GuestPtr<Context>) -> NtStatus {
    if out.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    match Stack::active().and_then(ActCtxRef::new) {
        Some(own) => own.give(|h| out.write(h)),
        None => out.write(Context::null()),
    }
    NtStatus::SUCCESS
}

/// The object a query is about; NULL when that is the process default and
/// there is none.
fn resolve(flags: u32, h: Context) -> Result<Context, NtStatus> {
    if flags & QUERY_USE_ACTIVE != 0 {
        return Ok(Stack::active().filter(|c| !c.is_null()).unwrap_or_else(process_obj));
    }
    // A module's own manifest is not read (D315): its context is the
    // process default.
    if flags & (QUERY_IS_HMODULE | QUERY_IS_ADDRESS) != 0 || h.is_null() {
        return Ok(process_obj());
    }
    ActCtx::from_handle(h).map(|_| h).ok_or(NtStatus::INVALID_PARAMETER)
}

/// Where an answer goes, if it has room for it.
#[derive(Clone, Copy)]
struct Answer {
    out: GuestPtr<u8>,
    len: usize,
}

impl Answer {
    /// The place for a `T` and what follows it, `need` bytes in all.
    fn room<T>(self, need: usize) -> Option<GuestPtr<T>> {
        (!self.out.is_null() && need <= self.len).then(|| self.out.cast())
    }
}

/// Write string `s` of the compiled context at `to`, unit by unit, then `end`: what is
/// behind it.
fn put_text<const N: usize>(to: GuestPtr<u16>, b: &Blob<'_>, s: blob::Str, end: [u16; N]) -> GuestPtr<u16> {
    b.units(s).chain(end).fold(to, |to, unit| {
        to.write(unit);
        to.add(1)
    })
}

/// `NTSTATUS RtlQueryInformationActivationContext(ULONG Flags, HANDLE ActCtx, PVOID SubInstanceIndex,
/// ACTIVATION_CONTEXT_INFO_CLASS Class, PVOID Buffer, SIZE_T Length, PSIZE_T Returned)`:
/// the basic (1), detailed (2), assembly-detailed (3), run-level (5) and
/// compatibility (6) classes. `Returned` is 0 unless there is an answer, and it may be NULL
/// only if there is a buffer (run A35); no buffer has a length of 0 (run A36).
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryInformationActivationContext(
    flags: u32,
    h: Context,
    sub: GuestPtr<u32>,
    class: u32,
    out: GuestPtr<u8>,
    len: usize,
    returned: GuestPtr<usize>,
) -> NtStatus {
    /// `ActivationContextManifestResourceName`, the last one.
    const LAST: u32 = 7;
    if !returned.is_null() {
        returned.write(0);
    }
    // The arguments in their order (run A37).
    if flags & !QUERY_FLAGS != 0 {
        return NtStatus::INVALID_PARAMETER_1;
    }
    if class == 0 || class > LAST {
        return NtStatus::INVALID_PARAMETER_3;
    }
    if out.is_null() && len != 0 {
        return NtStatus::INVALID_PARAMETER_4;
    }
    if returned.is_null() && len == 0 {
        return NtStatus::INVALID_PARAMETER_6;
    }
    let o = match resolve(flags, h) {
        Ok(o) => o,
        Err(status) => return status,
    };
    let answer = Answer { out, len };
    // The process default answers NULL (run r1).
    let handle = if o == process_obj() && (flags & QUERY_USE_ACTIVE != 0 || h.is_null()) { Context::null() } else { o };
    // Bad memory in the answer lets the context go.
    let query = |held: &mut Option<ActCtxRef>| {
        let b = held.as_ref().and_then(ActCtxRef::blob);
        match class {
            1 => Ok(basic(answer, handle, flags & QUERY_NO_ADDREF == 0)),
            2 => Ok(detailed(answer, b.as_ref())),
            3 => {
                let number = if sub.is_null() { 0 } else { sub.read() as usize };
                let b = b.filter(|b| number <= b.count(blob::S_ASSEMBLY));
                b.zip(number.checked_sub(1)).map(|(b, i)| assembly(answer, &b, i)).ok_or(NtStatus::INVALID_PARAMETER)
            }
            5 => Ok(run_level(answer, b.as_ref())),
            6 => Ok(compatibility(answer, b.as_ref())),
            // The files of an assembly, which want an index.
            4 if sub.is_null() => Err(NtStatus::INVALID_PARAMETER),
            _ => Err(NtStatus::NOT_SUPPORTED),
        }
    };
    let need = match ptr::keeping(ActCtxRef::new(o), query).1 {
        Ok(need) => need,
        Err(status) => return status,
    };
    if !returned.is_null() {
        returned.write(need);
    }
    if need > 0 && answer.room::<u8>(need).is_none() { NtStatus::BUFFER_TOO_SMALL } else { NtStatus::SUCCESS }
}

/// `ACTIVATION_CONTEXT_BASIC_INFORMATION`, with a reference of the caller's if `add_ref`.
fn basic(answer: Answer, handle: Context, add_ref: bool) -> usize {
    let need = size_of::<ActivationContextBasicInformation>();
    if let Some(info) = answer.room::<ActivationContextBasicInformation>(need) {
        // `dwFlags` and the padding zero (D689 §3).
        let write = |h: Context| {
            info.write(ActivationContextBasicInformation { act_ctx: h.arg() as nt_types::SPtr, ..Default::default() }) // raw-address: the information has a number
        };
        match add_ref.then(|| ActCtxRef::new(handle)).flatten() {
            Some(own) => own.give(write),
            None => write(handle),
        }
    }
    need
}

fn run_level(answer: Answer, b: Option<&Blob<'_>>) -> usize {
    let need = size_of::<ActivationContextRunLevelInformation>();
    if let Some(info) = answer.room::<ActivationContextRunLevelInformation>(need) {
        let (run_level, ui_access) = b.map_or((0, 0), Blob::run_level);
        info.write(ActivationContextRunLevelInformation { flags: 0, run_level, ui_access });
    }
    need
}

/// `ACTIVATION_CONTEXT_COMPATIBILITY_INFORMATION`, and the elements as the compiled context
/// has them.
fn compatibility(answer: Answer, b: Option<&Blob<'_>>) -> usize {
    type Info = ActivationContextCompatibilityInformation;
    let Some(b) = b else {
        // No context: nothing returned (run r1: size 0); only
        // `ElementCount` is written.
        if let Some(info) = answer.room::<Info>(size_of::<u32>()) {
            field!(info, Info.element_count).write(0);
        }
        return 0;
    };
    let elements = b.compat();
    let need = size_of::<Info>() + elements.len();
    if let Some(info) = answer.room::<Info>(need) {
        info.write(Info { element_count: (elements.len() / blob::COMPAT_SIZE) as u32, _pad: Default::default() });
        ptr::write_bytes(info.add(1).cast(), elements);
    }
    need
}

/// `ACTIVATION_CONTEXT_DETAILED_INFORMATION`: its fixed part, then the root
/// manifest's path and the application directory with a backslash.
fn detailed(answer: Answer, b: Option<&Blob<'_>>) -> usize {
    type Info = ActivationContextDetailedInformation;
    let fixed = size_of::<Info>();
    let Some(b) = b else {
        if let Some(info) = answer.room::<Info>(fixed) {
            info.write(Info::default());
        }
        return fixed;
    };
    let root = b.assembly(0);
    let manifest_size = root.manifest.len as usize + 2;
    let need = fixed + manifest_size + root.directory.len as usize + 4;
    if let Some(info) = answer.room::<Info>(need) {
        let manifest = info.add(1).cast::<u8>();
        let directory = manifest.add(manifest_size);
        // Every field not set here, the padding included, is zero (D689 §3).
        info.write(Info {
            format_version: 1,
            assembly_count: b.count(blob::S_ASSEMBLY) as u32,
            root_manifest_path_type: 2,
            root_manifest_path_chars: root.manifest.len / 2,
            root_configuration_path_type: 1,
            app_dir_path_type: 2,
            app_dir_path_chars: root.directory.len / 2 + 1,
            root_manifest_path: manifest.arg(),
            app_dir_path: directory.arg(),
            ..Default::default()
        });
        put_text(manifest.cast(), b, root.manifest, [0]);
        put_text(directory.cast(), b, root.directory, [u16::from(b'\\'), 0]);
    }
    need
}

/// `ACTIVATION_CONTEXT_ASSEMBLY_DETAILED_INFORMATION`: its fixed part, then the
/// encoded identity, the manifest path and the directory (none for the
/// root, as run r2 showed).
fn assembly(answer: Answer, b: &Blob<'_>, i: usize) -> usize {
    type Info = ActivationContextAssemblyDetailedInformation;
    let x = b.assembly(i);
    let root = i == 0;
    let size = |s: blob::Str| s.len as usize + 2;
    let need = size_of::<Info>() + size(x.identity) + size(x.manifest) + if root { 0 } else { size(x.directory) };
    if let Some(info) = answer.room::<Info>(need) {
        let identity = info.add(1).cast::<u8>();
        let manifest = identity.add(size(x.identity));
        let directory = if root { GuestPtr::null() } else { manifest.add(size(x.manifest)) };
        // Every field not set here, the padding included, is zero (D689 §3).
        info.write(Info {
            flags: if root { 0x11 } else { 0 },
            encoded_assembly_identity_length: x.identity.len,
            manifest_path_type: 2,
            manifest_path_length: x.manifest.len,
            policy_path_type: 1,
            manifest_version_major: 1,
            assembly_directory_name_length: if root { 0 } else { x.directory.len },
            assembly_encoded_assembly_identity: identity.arg(),
            assembly_manifest_path: manifest.arg(),
            assembly_directory_name: directory.arg(),
            ..Default::default()
        });
        put_text(identity.cast(), b, x.identity, [0]);
        put_text(manifest.cast(), b, x.manifest, [0]);
        if !root {
            put_text(directory.cast(), b, x.directory, [0]);
        }
    }
    need
}

/// Where a lookup goes: the active frame's context, the process default,
/// the system default; a frame of NULL leaves the system default only.
/// `answer` gets the first context `f` finds something in, while its
/// reference is held.
fn search<R>(f: impl Fn(&Blob<'_>) -> Option<Found>, answer: impl Fn(Context, &Blob<'_>, &Found) -> R) -> Option<R> {
    let (process, system) = (process_obj(), SYSTEM.load());
    let order = match Stack::active() {
        Some(c) if c.is_null() => [system, Context::null(), Context::null()],
        Some(c) => [c, process, system],
        None => [process, system, Context::null()],
    };
    order.into_iter().filter_map(ActCtxRef::new).find_map(|held| {
        // The key and the answer are in the program's memory: a bad one lets the context go.
        ptr::keeping(held, |held| {
            let b = held.blob()?;
            f(&b).map(|found| answer(held.0, &b, &found))
        })
        .1
    })
}

/// The path the active context gives the DLL file `name`: in its assembly's
/// directory, which is `System32` for the ones built in (D316).
pub(crate) fn dll_file(name: impl Iterator<Item = u16> + Clone) -> Option<Result<Text, NtStatus>> {
    search(
        |b| b.find(blob::S_DLL, name.clone()),
        |_, b, f| {
            // The roster counts from 1.
            let directory = b.assembly((f.roster as usize).saturating_sub(1)).directory;
            text::collected(b.units(directory).chain([u16::from(b'\\')]).chain(name.clone()))
        },
    )
}

/// An `ACTCTX_SECTION_KEYED_DATA` that a lookup fills, up to the `cbSize` it had when it was
/// checked, never whole (D689 §4). `AssemblyMetadata` is not written.
#[derive(Clone, Copy)]
struct Keyed {
    data: GuestPtr<ActCtxSectionKeyedData>,
    size: u32,
    flags: u32,
}

type K = ActCtxSectionKeyedData;

impl Keyed {
    /// With NULL Windows only says whether there is an answer (run A35). kernelbase's
    /// `FindActCtxSection…`, which refuse NULL there, leave that to these functions here.
    fn check(flags: u32, data: GuestPtr<K>) -> Result<Keyed, NtStatus> {
        if data.is_null() || flags & !(FIND_RETURN_HACTCTX | FIND_RETURN_FLAGS | FIND_RETURN_METADATA) != 0 {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let size = field!(data, K.cb_size).read_once();
        if size < K::SIZE_TO_ACT_CTX { Err(NtStatus::INVALID_PARAMETER) } else { Ok(Keyed { data, size, flags }) }
    }

    /// The answer `f` in the compiled context `b` of `o`. `hActCtx` and `ulFlags` stay as
    /// they are unless they are asked for (run A35).
    fn fill(self, o: Context, b: &Blob<'_>, f: &Found) {
        let k = self.data;
        let base = ptr::start_of(b.bytes());
        field!(k, K.data_format_version).write(1);
        field!(k, K.data).write(base.add(f.data.off as usize).arg());
        field!(k, K.length).write(f.data.len);
        field!(k, K.section_global_data).write(0);
        field!(k, K.section_global_data_length).write(0);
        field!(k, K.section_base).write(base.add(f.section.off as usize).arg());
        field!(k, K.section_total_length).write(f.section.len);
        if self.size >= K::SIZE_TO_ASSEMBLY_ROSTER_INDEX {
            field!(k, K.assembly_roster_index).write(f.roster);
        }
        if self.size >= K::SIZE_TO_FLAGS && self.flags & FIND_RETURN_FLAGS != 0 {
            field!(k, K.flags).write(0);
        }
        if self.flags & FIND_RETURN_HACTCTX != 0 {
            let out = field!(k, K.act_ctx).cast::<Context>();
            let default = o == process_obj() || o == SYSTEM.load();
            match if default { None } else { ActCtxRef::new(o) } {
                Some(own) => own.give(|h| out.write(h)),
                None => out.write(Context::null()),
            }
        }
    }
}

/// `NTSTATUS RtlFindActivationContextSectionString(ULONG Flags, const GUID *ExtensionGuid,
/// ULONG SectionId, PCUNICODE_STRING String, PVOID ReturnedData)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindActivationContextSectionString(
    flags: u32,
    extension: GuestPtr<Guid>,
    section: u32,
    name: GuestPtr<UnicodeString>,
    data: GuestPtr<ActCtxSectionKeyedData>,
) -> NtStatus {
    let keyed = match Keyed::check(flags, data) {
        Ok(keyed) => keyed,
        Err(status) => return status,
    };
    // No extension has sections here (run A37).
    if !extension.is_null() {
        return SECTION_NOT_FOUND;
    }
    if name.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    let s = match section {
        blob::SECTION_DLL_REDIRECTION => blob::S_DLL,
        blob::SECTION_WINDOW_CLASS_REDIRECTION => blob::S_CLASS,
        blob::SECTION_COM_PROGID_REDIRECTION => blob::S_PROGID,
        // A string section minwine keeps nothing in.
        1 => return KEY_NOT_FOUND,
        // GUID sections.
        4..=6 | 9 | 11 => return INVALID_DATA_FORMAT,
        // Run A35: 8, 10, 12 and 13 too.
        _ => return SECTION_NOT_FOUND,
    };
    // Read unit by unit as the lookup compares, again for each context.
    let key = text::counted(name.read()).iter();
    let found = search(|b| b.find(s, key.clone()), |o, b, f| keyed.fill(o, b, f));
    found.map_or(KEY_NOT_FOUND, |()| NtStatus::SUCCESS)
}

/// `NTSTATUS RtlFindActivationContextSectionGuid(ULONG Flags, const GUID *ExtensionGuid,
/// ULONG SectionId, const GUID *Guid, PVOID ReturnedData)`: the COM server
/// section (Task 21 consumes it); other GUID sections hold nothing.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindActivationContextSectionGuid(
    flags: u32,
    extension: GuestPtr<Guid>,
    section: u32,
    guid: GuestPtr<Guid>,
    data: GuestPtr<ActCtxSectionKeyedData>,
) -> NtStatus {
    let keyed = match Keyed::check(flags, data) {
        Ok(keyed) => keyed,
        Err(status) => return status,
    };
    // No extension has sections here (run A37).
    if !extension.is_null() {
        return SECTION_NOT_FOUND;
    }
    if guid.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    match section {
        blob::SECTION_COM_SERVER_REDIRECTION => {}
        5 | 6 | 9 => return KEY_NOT_FOUND,
        // Sections of texts.
        1..=3 | 7 | 11 => return INVALID_DATA_FORMAT,
        // Run A36: 8, 10, 12 and 13 too.
        _ => return SECTION_NOT_FOUND,
    }
    let class = guid.cast::<[u8; 16]>().read();
    let found = search(
        |b| b.find_com(&class),
        |o, b, f| {
            keyed.fill(o, b, f);
            // The entry names its ProgID and DLL by offsets in the
            // compiled context: the answer names that context as the
            // section's global data (D319, amending D313).
            field!(keyed.data, K.section_global_data).write(ptr::start_of(b.bytes()).arg());
            field!(keyed.data, K.section_global_data_length).write(b.len() as u32);
        },
    );
    found.map_or(KEY_NOT_FOUND, |()| NtStatus::SUCCESS)
}

/// `NTSTATUS RtlQueryActivationContextApplicationSettings(DWORD Flags, HANDLE ActCtx,
/// const WCHAR *Namespace, const WCHAR *Settings, WCHAR *Buffer, SIZE_T Size, SIZE_T *Written)`:
/// a setting's text (`QueryActCtxSettingsW`); NULL namespace is the 2005
/// WindowsSettings one. Flags change nothing on Windows (run A36); kernelbase leaves it to this
/// function to refuse them, which Learn asks of `QueryActCtxSettingsW`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryActivationContextApplicationSettings(
    flags: u32,
    h: Context,
    namespace: GuestPtr<u16>,
    name: GuestPtr<u16>,
    out: GuestPtr<u16>,
    size: usize,
    written: GuestPtr<usize>,
) -> NtStatus {
    let o = match resolve(if h.is_null() { QUERY_USE_ACTIVE } else { 0 }, h) {
        Ok(o) => o,
        Err(status) => return status,
    };
    let Some(held) = ActCtxRef::new(o) else { return KEY_NOT_FOUND };
    let find = |held: &mut ActCtxRef| {
        // A context without settings has none, whatever else is wrong (run A35), and none is
        // the one without a name (run A36).
        let b = held.blob().filter(|b| b.count(blob::S_SETTING) != 0 && !name.is_null()).ok_or(KEY_NOT_FOUND)?;
        if flags != 0 {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let (mut spaces, mut names) = ([0u16; 128], [0u16; 128]);
        let namespace = if namespace.is_null() {
            let default = manifest::schema::WS_2005.encode_utf16();
            let n = default.clone().count();
            spaces.iter_mut().zip(default).for_each(|(to, unit)| *to = unit);
            &spaces[..n]
        } else {
            copied(namespace, &mut spaces)
        };
        let value = b.setting(namespace, copied(name, &mut names)).ok_or(KEY_NOT_FOUND)?;
        if out.is_null() && size != 0 {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let units = value.len as usize / 2 + 1;
        if !written.is_null() {
            written.write(units);
        }
        if out.is_null() || size < units {
            return Err(NtStatus::BUFFER_TOO_SMALL);
        }
        put_text(out, &b, value, [0]);
        Ok(())
    };
    // The program's texts and places may be bad memory: the context goes then.
    status(ptr::keeping(held, find).1)
}

/// The text at `from` in `to`, cut to fit.
fn copied(from: GuestPtr<u16>, to: &mut [u16]) -> &[u16] {
    let text = ptr::wide_str(from);
    let to = &mut to[..text.len().min(128)];
    GuestSlice::new(from, to.len()).read_into(to);
    to
}

/// The compiled context the process default names, for the code page and
/// version (D314). `'static` holds: the process default is a `STATIC`
/// object over a PEB context, and neither is ever freed (D683).
pub(crate) fn process_blob() -> Option<Blob<'static>> {
    let o = process_obj();
    if o.is_null() {
        return None;
    }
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
