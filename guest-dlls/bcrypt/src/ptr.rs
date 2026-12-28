//! bcrypt.dll's guest-memory boundary (D581 item 1, D586 item 6):
//! guest_common's helpers, the copies in and out of the program's memory
//! (D688 rule 7), the states inside an object buffer, the calls into a
//! third-party provider, and the only `unsafe` of bcrypt.dll. A buffer and
//! its length, as the program gives them, are one [`GuestSlice`] (D1341). The Rust allocator (D623) is guest-common's `SecretHeap`
//! (D682 item 2), so a `Vec` here is wiped before it is freed.
//!
//! A hash object's state is a value of one of `crates/cng`'s state types
//! (`cng::with_engine!` names it from the object's kind), and a cipher
//! key's RC4 position a `cng::cipher::Rc4`: written in place by [`init`] at
//! creation or duplication, and copied out, changed and copied back by
//! [`with_state`] while the object is held. The object lies in
//! memory the program can reach, so no reference is formed over it (D688
//! rule 1). Both check that the value is aligned for its type and lies
//! before `end`, the end of the bytes the object uses from its buffer; a
//! violation is minwine's own bug and fails fast.

pub use guest_common::ptr::*;

use alloc::vec::Vec;
#[cfg(target_arch = "x86")]
use cng::status::INVALID_PARAMETER;
use cng::status::NO_MEMORY;
#[cfg(not(target_arch = "x86"))]
use core::ffi::c_void;
use guest_common::field;
#[cfg(target_arch = "x86")]
use nt_types::Ptr;
use nt_types::abi::ExceptionRecord;

use crate::handle::{HBcryptAlg, HBcryptHash, HBcryptKey, HBcryptObject, HBcryptSecret, HProvider, HandleValue};

// SAFETY: a `#[repr(transparent)]` `Ptr`: no padding, and any bits are a value.
unsafe impl Pod for HBcryptAlg {}
// SAFETY: as above.
unsafe impl Pod for HBcryptHash {}
// SAFETY: as above.
unsafe impl Pod for HBcryptKey {}
// SAFETY: as above.
unsafe impl Pod for HBcryptSecret {}
// SAFETY: as above.
unsafe impl Pod for HProvider {}

/// `cb` bytes at `at`, as a call gives them.
pub fn buffer(at: GuestPtr<u8>, cb: u32) -> GuestSlice<u8> {
    GuestSlice::new(at, cb as usize)
}

/// No buffer: NULL and 0.
pub fn no_buffer() -> GuestSlice<u8> {
    GuestSlice::new(GuestPtr::null(), 0)
}

/// The length of a call's buffer, as the call gave it.
pub fn cb(b: GuestSlice<u8>) -> u32 {
    b.len() as u32
}

/// The address of `s`, for a function that only reads it.
pub fn start_of<T>(s: &[T]) -> GuestPtr<T> {
    GuestPtr::new(s.as_ptr() as u64)
}

/// `b`, for a function that takes guest memory.
pub fn slice_of(b: &[u8]) -> GuestSlice<u8> {
    GuestSlice::new(start_of(b), b.len())
}

/// The address of `s`, for a function that fills it in.
pub fn start_of_mut<T>(s: &mut [T]) -> GuestPtr<T> {
    GuestPtr::new(s.as_mut_ptr() as u64)
}

/// `b`, for a function that fills in guest memory.
pub fn slice_of_mut(b: &mut [u8]) -> GuestSlice<u8> {
    let n = b.len();
    GuestSlice::new(start_of_mut(b), n)
}

/// The pointer in a structure's field, to what the structure says it is.
pub fn read_pointer<T>(field: GuestPtr<nt_types::Ptr>) -> GuestPtr<T> {
    field.cast::<GuestPtr<T>>().read()
}

/// The bytes of `src` at `dst`, which may overlap it.
pub fn move_bytes(dst: GuestPtr<u8>, src: GuestSlice<u8>) {
    copy(dst.addr(), src.ptr().addr(), src.len() as u64);
}

fn check<T>(at: GuestPtr<T>, end: GuestPtr<u8>) {
    let addr = at.addr();
    let fits = addr.checked_add(core::mem::size_of::<T>() as u64).is_some_and(|e| e <= end.addr());
    if !addr.is_multiple_of(core::mem::align_of::<T>() as u64) || !fits {
        guest_common::rt::fail_fast(nt_types::NtStatus::INTERNAL_ERROR);
    }
}

/// Write what `make` makes at `at` (aligned for `T`, ending before `end`)
/// without reading or dropping what was there. `make` runs here, in a
/// function of its own, so that the value is built in place: a state holds
/// key material, and no copy of it stays behind on the stack.
#[inline(never)]
pub fn init<T>(at: GuestPtr<T>, end: GuestPtr<u8>, make: impl FnOnce() -> T) {
    check(at, end);
    // SAFETY: guest-pointer contract; `at` is aligned and in the object's
    // buffer (checked above), which this call owns while it builds the
    // object (its tag is written only afterwards).
    unsafe { core::ptr::write(at.addr() as *mut T, make()) }
}

/// Run `f` on a copy of the `T` that [`init`] wrote at `at`, then store
/// the copy back; the copy on the stack is wiped after (D586 item 1). The
/// caller holds the object (D581 item 8), so no other copy of
/// the state is taken or stored meanwhile.
pub fn with_state<T, R>(at: GuestPtr<T>, end: GuestPtr<u8>, f: impl FnOnce(&mut T) -> R) -> R {
    check(at, end);
    let mut copy = core::mem::MaybeUninit::<T>::uninit();
    // SAFETY: guest-pointer contract; `at` is aligned, in the object's
    // buffer, and holds a `T` written by `init` (the object's tag and kind
    // were checked by the caller). The bitwise copy moves the value out and
    // the copy back moves it in again, so it is never dropped twice and no
    // reference over the object is formed; holding the object makes the two
    // copies the only accesses to the state meanwhile.
    let r = unsafe {
        core::ptr::copy_nonoverlapping(at.addr() as *const T, copy.as_mut_ptr(), 1);
        let r = f(copy.assume_init_mut());
        core::ptr::copy_nonoverlapping(copy.as_ptr(), at.addr() as *mut T, 1);
        r
    };
    GuestSlice::new(GuestPtr::<u8>::new(copy.as_mut_ptr() as u64), core::mem::size_of::<T>()).wipe();
    r
}

/// The bytes of the program's memory at `src` copied into a `Vec`
/// (copy-in, D688 rule 7): touched first, so a fault there allocates
/// nothing (D593); `STATUS_NO_MEMORY` if the heap refuses. A length of 0
/// touches nothing.
pub fn copy_in(src: GuestSlice<u8>) -> Result<Vec<u8>, u32> {
    probe_read(src);
    let mut v = Vec::new();
    v.try_reserve_exact(src.len()).map_err(|_| NO_MEMORY)?;
    v.resize(src.len(), 0);
    src.read_into(&mut v);
    Ok(v)
}

/// `len` bytes built by `f` in an [`Answer`], then copied to `dst`.
pub fn copy_out<R>(dst: GuestPtr<u8>, len: usize, f: impl FnOnce(&mut [u8]) -> R) -> Result<R, u32> {
    let mut answer = Answer::new(len)?;
    let r = f(answer.bytes());
    answer.give(dst);
    Ok(r)
}

/// A buffer of bcrypt.dll's, all 0 at first, for an answer that is copied out
/// once it is whole (D688 rule 7): a short one on the stack, a longer one in
/// the heap.
pub struct Answer {
    small: [u8; 256],
    large: Vec<u8>,
    len: usize,
}

impl Answer {
    /// `STATUS_NO_MEMORY` if the heap refuses.
    pub fn new(len: usize) -> Result<Answer, u32> {
        let mut answer = Answer { small: [0; 256], large: Vec::new(), len };
        if len > answer.small.len() {
            answer.large.try_reserve_exact(len).map_err(|_| NO_MEMORY)?;
            answer.large.resize(len, 0);
        }
        Ok(answer)
    }

    pub fn bytes(&mut self) -> &mut [u8] {
        if self.large.is_empty() { &mut self.small[..self.len] } else { &mut self.large }
    }

    /// Copy the answer to `dst` and wipe ours: it may be a derived key.
    pub fn give(&mut self, dst: GuestPtr<u8>) {
        if self.large.is_empty() {
            write_bytes(dst, &self.small[..self.len]);
            cng::hash::wipe(&mut self.small);
        } else {
            write_secret(dst, core::mem::take(&mut self.large));
        }
    }
}

// ------------------------------------------------------------ secrets

/// A secret on its way to the program: a local of [`write_secret`]'s.
struct Handout {
    dst: GuestPtr<u8>,
    secret: Vec<u8>,
}

impl Handout {
    fn view(at: GuestPtr<Handout>) -> *mut Handout {
        at.addr() as *mut Handout // raw-address: a local of ours, not the program's
    }
}

/// Write `secret` at `dst`, which is touched to its end before any of it is
/// written, and free ours, which wipes it. A fault at `dst` is the program's to
/// handle, as on Windows, and abandons the frames of the call: [`unwound`]
/// frees it then (D1434).
pub fn write_secret(dst: GuestPtr<u8>, secret: Vec<u8>) {
    let mut handout = Handout { dst, secret };
    let at = start_of_mut(core::slice::from_mut(&mut handout));
    #[cfg(all(windows, not(target_arch = "x86")))]
    // SAFETY: the stub calls `hand_out` with `at`, which outlives the call, and
    // returns normally or is unwound with this function's frame.
    unsafe {
        minwine_bcrypt_hand_out(at);
    }
    #[cfg(all(windows, target_arch = "x86"))]
    {
        // `unwound` never ends the call, so there is no `Err`.
        let _ = guarded_call32(unwound, hand_out as *const () as u64, [nt_types::narrow(at.addr())]); // raw-address: `guarded_call32` has numbers
    }
    #[cfg(not(windows))]
    hand_out(at);
}

#[cfg(all(windows, not(target_arch = "x86")))]
core::arch::global_asm!(
    r#"
    .text

    // void minwine_bcrypt_hand_out(Handout *at): hand_out(at) under a frame whose
    // handler runs when the frame is unwound, and finds `at` in it
    // (HandOutFrame).
    .globl minwine_bcrypt_hand_out
    .def minwine_bcrypt_hand_out; .scl 2; .type 32; .endef
    .p2align 4
minwine_bcrypt_hand_out:
    .seh_proc minwine_bcrypt_hand_out
    .seh_handler {unwound}, @unwind
    sub rsp, 0x38
    .seh_stackalloc 0x38
    .seh_endprologue
    mov [rsp + 0x20], rcx
    call {hand_out}
    nop
    add rsp, 0x38
    ret
    .seh_endproc
"#,
    unwound = sym unwound,
    hand_out = sym hand_out,
);

#[cfg(all(windows, not(target_arch = "x86")))]
unsafe extern "system" {
    fn minwine_bcrypt_hand_out(at: GuestPtr<Handout>);
}

/// What the stub's frame has above RSP.
#[cfg(not(target_arch = "x86"))]
#[repr(C)]
struct HandOutFrame {
    /// The callee's home space.
    _home: [u64; 4],
    /// The stub's argument.
    at: GuestPtr<Handout>,
}
#[cfg(not(target_arch = "x86"))]
const _: () = assert!(core::mem::offset_of!(HandOutFrame, at) == 0x20);

/// Write the secret of the [`Handout`] at `at`.
extern "system" fn hand_out(at: GuestPtr<Handout>) {
    // SAFETY: `at` is `write_secret`'s `handout`, which nothing else uses until
    // this returns.
    let handout = unsafe { &*Handout::view(at) };
    probe_write(GuestSlice::new(handout.dst, handout.secret.len()));
    write_bytes(handout.dst, &handout.secret);
}

/// The exception handler of [`hand_out`]'s frame.
#[cfg(not(target_arch = "x86"))]
extern "system" fn unwound(
    record: GuestPtr<ExceptionRecord>,
    frame: GuestPtr<HandOutFrame>,
    _context: GuestPtr<c_void>,
    _dispatcher: GuestPtr<c_void>,
) -> u32 {
    give_up(record, || field!(frame, HandOutFrame.at).read())
}

/// The exception handler of [`hand_out`]'s frame, as `Handler32` has it.
#[cfg(target_arch = "x86")]
extern "system" fn unwound(
    record: Ptr,      // raw-address: `Handler32` has numbers
    frame: Ptr,       // raw-address: as above
    _context: Ptr,    // raw-address: as above
    _dispatcher: Ptr, // raw-address: as above
) -> u32 {
    let record = GuestPtr::new(nt_types::wide(record)); // raw-address: as above
    give_up(record, || GuestPtr::new(nt_types::wide(guarded_arg32(nt_types::wide(frame), 0)))) // raw-address: as above
}

/// Once the frame is given up, free the secret of its [`Handout`].
fn give_up(record: GuestPtr<ExceptionRecord>, handout: impl FnOnce() -> GuestPtr<Handout>) -> u32 {
    if field!(record, ExceptionRecord.exception_flags).read() & ExceptionRecord::UNWIND != 0 {
        let at = Handout::view(handout());
        // SAFETY: the stub's frame has the address of `write_secret`'s
        // `handout`, whose frame is above it and not unwound yet; the code that
        // read it is gone.
        drop(unsafe { core::mem::take(&mut (*at).secret) });
    }
    nt_types::abi::disposition::CONTINUE_SEARCH
}

/// The bytes of the program's output buffer at `output`, handed to `f`,
/// which transforms them in place: bcrypt.dll's five bulk cipher and AEAD
/// paths only, D688 rule 7's first named hot path (`key.rs`: the XTS run,
/// the unpadding run, the block cipher run, GCM and CCM in `auth_run`,
/// ChaCha20-Poly1305 encryption). A copy would double the memory traffic
/// and need a buffer as large as the data.
pub fn in_place<R>(output: GuestSlice<u8>, f: impl FnOnce(&mut [u8]) -> R) -> R {
    // SAFETY: D688 rule 7's documented view for these five paths. `output`
    // is in the program's `pbOutput`, and of its length at most, which each
    // caller has touched for writing (`probe_write`) and filled from the
    // input before this call: the program hands that buffer to the
    // `BCryptEncrypt`/`BCryptDecrypt` call, which owns it until it returns,
    // as Windows' does when it works in place. The view lives only while
    // `f` runs minwine's cipher code: no program code runs, nothing calls
    // out of the DLL and nothing writes the bytes through a `GuestPtr`
    // meanwhile. Bytes need no alignment; a length of 0 forms no view of
    // the address.
    let data = unsafe { output.as_mut_unchecked() };
    f(data)
}

/// The page size the probes step by.
const PAGE: u64 = 0x1000;

/// Touch one byte of every page of `range` (`f` reads or rewrites it), the last byte included, so a range that faults does so
/// before bcrypt.dll allocates anything (D593: a fault then unwinds past
/// nothing to free). A NULL range with a length raises the access
/// violation without dereferencing NULL.
fn probe(range: GuestSlice<u8>, f: impl Fn(u64)) {
    let (addr, len) = (range.ptr().addr(), range.len() as u64);
    if len == 0 {
        return;
    }
    if addr == 0 {
        crate::imports::RtlRaiseStatus(cng::status::ACCESS_VIOLATION);
        return;
    }
    let last = addr.saturating_add(len - 1);
    let mut a = addr;
    loop {
        f(a);
        let next = (a | (PAGE - 1)).wrapping_add(1);
        if next == 0 || next > last {
            break;
        }
        a = next;
    }
    f(last);
}

/// [`probe`] for reading.
pub fn probe_read(range: GuestSlice<u8>) {
    probe(range, |a| {
        read_u8(a);
    });
}

/// [`probe`] for writing: each touched byte is read and written back.
pub fn probe_write(range: GuestSlice<u8>) {
    probe(range, |a| write_u8(a, read_u8(a)));
}

// ------------------------------------------------------------ the router

/// A function in a third-party provider's image: an entry of its table, or
/// its `Get*Interface` export.
#[derive(Clone, Copy)]
pub struct Entry(u64);

impl Entry {
    /// The function at `at`, which the image's table or export directory gave.
    pub fn new(at: u64) -> Entry {
        Entry(at)
    }

    pub fn addr(self) -> u64 {
        self.0
    }
}

/// One argument of a provider's entry, as its slot holds it: a pointer or a
/// handle, or a `ULONG` zero-extended, as the callee reads its low half.
pub trait Slot {
    fn slot(self) -> u64;
}

impl Slot for u32 {
    fn slot(self) -> u64 {
        u64::from(self)
    }
}

impl<T> Slot for GuestPtr<T> {
    fn slot(self) -> u64 {
        self.addr()
    }
}

macro_rules! handle_slots {
    ($($h:ty)*) => { $(
        impl Slot for $h {
            fn slot(self) -> u64 {
                HandleValue::wide(self)
            }
        }
    )* };
}
handle_slots!(HBcryptObject HBcryptAlg HBcryptHash HBcryptKey HBcryptSecret HProvider);

/// The arguments of a provider's entry, each in its slot.
macro_rules! args {
    ($($a:expr),* $(,)?) => { [$($crate::ptr::Slot::slot($a)),*] };
}
pub(crate) use args;

/// Call a provider's `f` (Task 39 slice 3, D641) with the Win64 convention:
/// `a` is [`args!`], ten at most (`Encrypt`/`Decrypt`), and the NTSTATUS
/// comes in EAX.
#[cfg(not(target_arch = "x86"))]
pub fn call(f: Entry, a: &[u64]) -> u32 {
    type Ten = extern "system" fn(u64, u64, u64, u64, u64, u64, u64, u64, u64, u64) -> u32;
    let mut x = [0u64; 10];
    let n = a.len().min(10);
    x[..n].copy_from_slice(&a[..n]);
    // `f` is an entry of a provider image the configuration registered and
    // bcrypt.dll loaded, called with its header's prototype as Windows'
    // router does. Passing unused trailing arguments as zeros is harmless
    // under the Win64 convention: the caller owns the argument slots and
    // the callee reads only its own.
    GuestFn::<Ten>::new(f.0).call((x[0], x[1], x[2], x[3], x[4], x[5], x[6], x[7], x[8], x[9]))
}

/// [`call`] for x86: `stdcall`, whose callee removes its arguments, so `a`
/// has exactly the prototype's (every one a 4-byte slot).
#[cfg(target_arch = "x86")]
pub fn call(f: Entry, a: &[u64]) -> u32 {
    macro_rules! by_count {
        ($($n:literal: [$($i:tt)*])*) => {
            match a.len() {
                $( $n => GuestFn::<extern "system" fn($(by_count!(@ $i)),*) -> u32>::new(f.0)
                    .call(($(nt_types::narrow(a[$i]),)*)), )*
                _ => INVALID_PARAMETER,
            }
        };
        (@ $i:tt) => { Ptr };
    }
    by_count! {
        1: [0]
        2: [0 1]
        3: [0 1 2]
        4: [0 1 2 3]
        5: [0 1 2 3 4]
        6: [0 1 2 3 4 5]
        7: [0 1 2 3 4 5 6]
        8: [0 1 2 3 4 5 6 7]
        9: [0 1 2 3 4 5 6 7 8]
        10: [0 1 2 3 4 5 6 7 8 9]
    }
}
