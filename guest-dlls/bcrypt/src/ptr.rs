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

/// `len` bytes of 0, or `STATUS_NO_MEMORY`.
pub fn zeros(len: usize) -> Result<Vec<u8>, u32> {
    let mut v = Vec::new();
    v.try_reserve_exact(len).map_err(|_| NO_MEMORY)?;
    v.resize(len, 0);
    Ok(v)
}

/// The bytes of the program's memory at `src` copied into a `Vec`
/// (copy-in, D688 rule 7): touched first, so a fault there allocates
/// nothing (D593); `STATUS_NO_MEMORY` if the heap refuses. A length of 0
/// touches nothing.
pub fn copy_in(src: GuestSlice<u8>) -> Result<Vec<u8>, u32> {
    if src.is_empty() {
        return Ok(Vec::new());
    }
    probe_read(src);
    Ok(keeping(zeros(src.len())?, |v| src.read_into(v)).0)
}

/// [`copy_in`] of several texts, in their order.
pub fn copies<const N: usize>(from: [GuestSlice<u8>; N]) -> Result<[Vec<u8>; N], u32> {
    let got = gather(from, |src| copy_in(src).ok());
    if got.iter().any(Option::is_none) { Err(NO_MEMORY) } else { Ok(got.map(Option::unwrap_or_default)) }
}

/// `body` with a copy of each of `from`, copied in their order: on the stack if
/// all are short, which takes neither the heap nor a frame of [`keeping`]'s.
/// For texts that are not secret, as the stack's are not wiped.
pub fn with_copies<const N: usize, R>(from: [GuestSlice<u8>; N], body: impl FnOnce([&[u8]; N]) -> R) -> Result<R, u32> {
    const SHORT: usize = 64;
    if from.iter().all(|text| text.len() <= SHORT) {
        let mut short = [[0; SHORT]; N];
        for (copy, text) in short.iter_mut().zip(from) {
            if !text.is_empty() {
                probe_read(text);
                text.read_into(&mut copy[..text.len()]);
            }
        }
        return Ok(body(core::array::from_fn(|i| &short[i][..from[i].len()])));
    }
    let (_, result) = keeping(copies(from)?, |copies| body(core::array::from_fn(|i| copies[i].as_slice())));
    Ok(result)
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

// ------------------------------------------------------------ what a call owns

/// The functions of a [`Kept`], its first field: what the stub calls, and what
/// the handler of the stub's frame does.
#[repr(C)]
struct Frame {
    run: extern "system" fn(GuestPtr<Frame>),
    give_up: extern "system" fn(GuestPtr<Frame>),
}

/// A call of [`keeping`]'s: a local of its own.
#[repr(C)]
struct Kept<S, R, F> {
    frame: Frame,
    owned: Option<S>,
    body: Option<F>,
    result: Option<R>,
}

impl<S, R, F: FnOnce(&mut S) -> R> Kept<S, R, F> {
    fn view(at: GuestPtr<Frame>) -> *mut Self {
        at.addr() as *mut Self // raw-address: a local of ours, not the program's
    }

    extern "system" fn run(at: GuestPtr<Frame>) {
        // SAFETY: `at` is the `kept` of the `keeping` that made this function's
        // address, which nothing else uses until this returns.
        let kept = unsafe { &mut *Self::view(at) };
        if let (Some(owned), Some(body)) = (&mut kept.owned, kept.body.take()) {
            kept.result = Some(body(owned));
        }
    }

    /// Drop what the abandoned call owned.
    extern "system" fn give_up(at: GuestPtr<Frame>) {
        // SAFETY: as above, and `keeping`'s frame is above the stub's and not
        // unwound yet; `run`, which had a reference to `owned`, is gone.
        drop(unsafe { (*Self::view(at)).owned.take() });
    }
}

/// `body`, during which the call owns `owned`, and `owned` again after it.
///
/// If `body` faults at the program's memory, the exception is the program's to
/// handle, as on Windows. A program that repairs the memory and goes on is not
/// disturbed. One that does not abandons the frames of the call, whose owners
/// Rust does not drop then; `owned` is dropped, as by C's `__finally` (D1434,
/// D1435). So everything that a call has in the heap while it uses the program's
/// memory is in the `owned` of a `keeping`.
///
/// `body` may change the bytes that `owned` has, not which memory it has: the
/// compiler does not know that a fault ends `body`, and may store that later.
pub fn keeping<S, R, F: FnOnce(&mut S) -> R>(owned: S, body: F) -> (S, R) {
    let frame = Frame { run: Kept::<S, R, F>::run, give_up: Kept::<S, R, F>::give_up };
    let mut kept = Kept { frame, owned: Some(owned), body: Some(body), result: None };
    let at = GuestPtr::of(&mut kept).cast::<Frame>();
    #[cfg(all(windows, not(target_arch = "x86")))]
    // SAFETY: the stub calls `run` with `at`, which outlives the call, and returns
    // normally or is unwound with this function's frame.
    unsafe {
        minwine_bcrypt_keeping(at);
    }
    #[cfg(all(windows, target_arch = "x86"))]
    {
        // `unwound` never ends the call, so there is no `Err`.
        let _ = guarded_call32(unwound, Kept::<S, R, F>::run as *const () as u64, [nt_types::narrow(at.addr())]); // raw-address: `guarded_call32` has numbers
    }
    #[cfg(not(windows))]
    (kept.frame.run)(at);
    match (kept.owned, kept.result) {
        (Some(owned), Some(result)) => (owned, result),
        _ => guest_common::rt::fail_fast(nt_types::NtStatus::INTERNAL_ERROR),
    }
}

#[cfg(all(windows, not(target_arch = "x86")))]
core::arch::global_asm!(
    r#"
    .text

    // void minwine_bcrypt_keeping(Frame *at): at->run(at) under a frame whose
    // handler runs when the frame is unwound, and finds `at` in it (StubFrame).
    .globl minwine_bcrypt_keeping
    .def minwine_bcrypt_keeping; .scl 2; .type 32; .endef
    .p2align 4
minwine_bcrypt_keeping:
    .seh_proc minwine_bcrypt_keeping
    .seh_handler {unwound}, @unwind
    sub rsp, 0x38
    .seh_stackalloc 0x38
    .seh_endprologue
    mov [rsp + 0x20], rcx
    call [rcx + {run}]
    nop
    add rsp, 0x38
    ret
    .seh_endproc
"#,
    unwound = sym unwound,
    run = const core::mem::offset_of!(Frame, run),
);

#[cfg(all(windows, not(target_arch = "x86")))]
unsafe extern "system" {
    fn minwine_bcrypt_keeping(at: GuestPtr<Frame>);
}

/// What the stub's frame has above RSP.
#[cfg(not(target_arch = "x86"))]
#[repr(C)]
struct StubFrame {
    /// The callee's home space.
    _home: [u64; 4],
    /// The stub's argument.
    at: GuestPtr<Frame>,
}
#[cfg(not(target_arch = "x86"))]
const _: () = assert!(core::mem::offset_of!(StubFrame, at) == 0x20);

/// The exception handler of [`keeping`]'s frame.
#[cfg(not(target_arch = "x86"))]
extern "system" fn unwound(
    record: GuestPtr<ExceptionRecord>,
    frame: GuestPtr<StubFrame>,
    _context: GuestPtr<c_void>,
    _dispatcher: GuestPtr<c_void>,
) -> u32 {
    give_up(record, || field!(frame, StubFrame.at).read())
}

/// The exception handler of [`keeping`]'s frame, as `Handler32` has it.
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

/// Once the frame is given up, what its call owned is too.
fn give_up(record: GuestPtr<ExceptionRecord>, call: impl FnOnce() -> GuestPtr<Frame>) -> u32 {
    if field!(record, ExceptionRecord.exception_flags).read() & ExceptionRecord::UNWIND != 0 {
        let at = call();
        // SAFETY: the stub's frame has the address of `keeping`'s `kept`, whose
        // frame is above it and not unwound yet, and which begins with a `Frame`.
        let give_up = unsafe { (*(at.addr() as *const Frame)).give_up }; // raw-address: a local of ours, not the program's
        give_up(at);
    }
    nt_types::abi::disposition::CONTINUE_SEARCH
}

/// What `each` makes of every one of `from`, in their order. Those that are made
/// are the call's while the next one is.
pub fn gather<A, B: Default, const N: usize>(from: [A; N], mut each: impl FnMut(A) -> B) -> [B; N] {
    let mut got = [const { None }; N];
    for (i, one) in from.into_iter().enumerate() {
        let (mut all, made) = keeping(got, |_| each(one));
        all[i] = Some(made);
        got = all;
    }
    got.map(Option::unwrap_or_default)
}

/// [`gather`] for as many as the program says, but for those that are `None`.
pub fn collect<A, B>(from: impl Iterator<Item = A>, mut each: impl FnMut(A) -> Option<B>) -> Vec<B> {
    from.fold(Vec::new(), |got, one| {
        let (mut got, made) = keeping(got, |_| each(one));
        got.extend(made);
        got
    })
}

/// Write `secret` at `dst`, which is touched to its end before any of it is
/// written, and free ours, which wipes it.
pub fn write_secret(dst: GuestPtr<u8>, secret: Vec<u8>) {
    keeping(secret, |secret| {
        probe_write(GuestSlice::new(dst, secret.len()));
        write_bytes(dst, secret);
    });
}

/// Give the program the new handle `h` at `out`. `end` ends what it names, if
/// the program does not get it because `out` is bad.
pub fn give<H: Pod>(out: GuestPtr<H>, h: H, end: impl FnOnce()) {
    give_by(|| out.write(h), end);
}

/// [`give`] of a handle that takes more than one write: the last one gives it.
pub fn give_by(write: impl FnOnce(), end: impl FnOnce()) {
    /// What the program has no handle of.
    struct Unclaimed<F: FnOnce()>(Option<F>);
    impl<F: FnOnce()> Drop for Unclaimed<F> {
        fn drop(&mut self) {
            if let Some(end) = self.0.take() {
                end();
            }
        }
    }
    let (mut unclaimed, ()) = keeping(Unclaimed(Some(end)), |_| write());
    unclaimed.0 = None;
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
