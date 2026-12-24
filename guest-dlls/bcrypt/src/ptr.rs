//! bcrypt.dll's guest-memory boundary (D581 item 1, D586 item 6):
//! guest_common's helpers, the copies in and out of the program's memory
//! (D688 rule 7), the states inside an object buffer, and the only `unsafe`
//! of bcrypt.dll. The Rust allocator (D623) is guest-common's `SecretHeap`
//! (D682 item 2), so a `Vec` here is wiped before it is freed.
//!
//! A hash object's state is a value of one of `crates/cng`'s state types
//! (`cng::with_engine!` names it from the object's kind), and a cipher
//! key's RC4 position a `cng::cipher::Rc4`: written in place by [`init`] at
//! creation or duplication, and copied out, changed and copied back by
//! [`with_state`] while the object's busy word is held. The object lies in
//! memory the program can reach, so no reference is formed over it (D688
//! rule 1). Both check that the value is aligned for its type and lies
//! before `end`, the end of the bytes the object uses from its buffer; a
//! violation is minwine's own bug and fails fast.

pub use guest_common::ptr::*;

use alloc::vec::Vec;
#[cfg(target_arch = "x86")]
use cng::status::INVALID_PARAMETER;
use cng::status::NO_MEMORY;

fn check<T>(addr: u64, end: u64) {
    let fits = addr.checked_add(core::mem::size_of::<T>() as u64).is_some_and(|e| e <= end);
    if !addr.is_multiple_of(core::mem::align_of::<T>() as u64) || !fits {
        guest_common::rt::fail_fast(nt_types::NtStatus::INTERNAL_ERROR);
    }
}

/// Write `v` at `addr` (aligned for `T`, ending before `end`) without
/// reading or dropping what was there.
pub fn init<T>(addr: u64, end: u64, v: T) {
    check::<T>(addr, end);
    // SAFETY: guest-pointer contract; `addr` is aligned and in the object's
    // buffer (checked above), which this call owns while it builds the
    // object (its tag is written only afterwards).
    unsafe { core::ptr::write(addr as *mut T, v) }
}

/// Run `f` on a copy of the `T` that [`init`] wrote at `addr`, then store
/// the copy back; the copy on the stack is wiped after (D586 item 1). The
/// caller holds the object's busy word (D581 item 8), so no other copy of
/// the state is taken or stored meanwhile.
pub fn with_state<T, R>(addr: u64, end: u64, f: impl FnOnce(&mut T) -> R) -> R {
    check::<T>(addr, end);
    let mut copy = core::mem::MaybeUninit::<T>::uninit();
    // SAFETY: guest-pointer contract; `addr` is aligned, in the object's
    // buffer, and holds a `T` written by `init` (the object's tag and kind
    // were checked by the caller). The bitwise copy moves the value out and
    // the copy back moves it in again, so it is never dropped twice and no
    // reference over the object is formed; the busy word makes the two
    // copies the only accesses to the state meanwhile.
    let r = unsafe {
        core::ptr::copy_nonoverlapping(addr as *const T, copy.as_mut_ptr(), 1);
        let r = f(copy.assume_init_mut());
        core::ptr::copy_nonoverlapping(copy.as_ptr(), addr as *mut T, 1);
        r
    };
    GuestSlice::new(GuestPtr::<u8>::new(copy.as_mut_ptr() as u64), core::mem::size_of::<T>()).wipe();
    r
}

/// `len` bytes of the program's memory at `addr` copied into a `Vec`
/// (copy-in, D688 rule 7): touched first, so a fault there allocates
/// nothing (D593); `STATUS_NO_MEMORY` if the heap refuses. A length of 0
/// touches nothing.
pub fn copy_in(addr: u64, len: usize) -> Result<Vec<u8>, u32> {
    probe_read(addr, len as u64);
    let mut v = Vec::new();
    v.try_reserve_exact(len).map_err(|_| NO_MEMORY)?;
    v.resize(len, 0);
    GuestSlice::new(GuestPtr::<u8>::new(addr), len).read_into(&mut v);
    Ok(v)
}

/// `len` bytes built by `f` in a zeroed buffer of bcrypt.dll's, then
/// copied to `dst` (copy-out, D688 rule 7): a short one on the stack, a
/// longer one in the heap (`STATUS_NO_MEMORY` if it refuses). The buffer
/// is wiped after (D586 item 1): it may hold a derived key.
pub fn copy_out<R>(dst: u64, len: usize, f: impl FnOnce(&mut [u8]) -> R) -> Result<R, u32> {
    let mut small = [0u8; 256];
    let mut large = Vec::new();
    let buf = if len <= small.len() {
        &mut small[..len]
    } else {
        large.try_reserve_exact(len).map_err(|_| NO_MEMORY)?;
        large.resize(len, 0);
        &mut large[..]
    };
    let r = f(buf);
    write_bytes(GuestPtr::new(dst), buf);
    cng::hash::wipe(&mut small);
    Ok(r)
}

/// `len` bytes of the program's output buffer at `output`, handed to `f`,
/// which transforms them in place: bcrypt.dll's five bulk cipher and AEAD
/// paths only, D688 rule 7's first named hot path (`key.rs`: the XTS run,
/// the unpadding run, the block cipher run, GCM and CCM in `auth_run`,
/// ChaCha20-Poly1305 encryption). A copy would double the memory traffic
/// and need a buffer as large as the data.
pub fn in_place<R>(output: u64, len: usize, f: impl FnOnce(&mut [u8]) -> R) -> R {
    // SAFETY: D688 rule 7's documented view for these five paths. `output`
    // is the program's `pbOutput` of at least `len` bytes, which each
    // caller has touched for writing (`probe_write`) and filled from the
    // input before this call: the program hands that buffer to the
    // `BCryptEncrypt`/`BCryptDecrypt` call, which owns it until it returns,
    // as Windows' does when it works in place. The view lives only while
    // `f` runs minwine's cipher code: no program code runs, nothing calls
    // out of the DLL and nothing writes the bytes through a `GuestPtr`
    // meanwhile. Bytes need no alignment; a length of 0 forms no view of
    // the address.
    let data = unsafe { GuestSlice::new(GuestPtr::<u8>::new(output), len).as_mut_unchecked() };
    f(data)
}

/// The page size the probes step by.
const PAGE: u64 = 0x1000;

/// Touch one byte of every page of `len` bytes at `addr` (`f` reads or
/// rewrites it), the last byte included, so a range that faults does so
/// before bcrypt.dll allocates anything (D593: a fault then unwinds past
/// nothing to free). A NULL range with a length raises the access
/// violation without dereferencing NULL.
fn probe(addr: u64, len: u64, f: impl Fn(u64)) {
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
pub fn probe_read(addr: u64, len: u64) {
    probe(addr, len, |a| {
        read_u8(a);
    });
}

/// [`probe`] for writing: each touched byte is read and written back.
pub fn probe_write(addr: u64, len: u64) {
    probe(addr, len, |a| write_u8(a, read_u8(a)));
}

// ------------------------------------------------------------ the router

/// Call a provider's table entry or `Get*Interface` export at `f` (Task 39
/// slice 3, D641) with the Win64 convention: every argument an integer or
/// a guest pointer in a 64-bit slot (a `ULONG` is passed zero-extended, as
/// the callee reads its low half), the NTSTATUS in EAX. Ten arguments at
/// most (`Encrypt`/`Decrypt`).
#[cfg(not(target_arch = "x86"))]
pub fn call(f: u64, a: &[u64]) -> u32 {
    type Ten = extern "system" fn(u64, u64, u64, u64, u64, u64, u64, u64, u64, u64) -> u32;
    let mut x = [0u64; 10];
    let n = a.len().min(10);
    x[..n].copy_from_slice(&a[..n]);
    // `f` is an entry of a provider image the configuration registered and
    // bcrypt.dll loaded, called with its header's prototype as Windows'
    // router does. Passing unused trailing arguments as zeros is harmless
    // under the Win64 convention: the caller owns the argument slots and
    // the callee reads only its own.
    GuestFn::<Ten>::new(f).call((x[0], x[1], x[2], x[3], x[4], x[5], x[6], x[7], x[8], x[9]))
}

/// [`call`] for x86: `stdcall`, whose callee removes its arguments, so `a`
/// has exactly the prototype's (every one a 4-byte slot).
#[cfg(target_arch = "x86")]
pub fn call(f: u64, a: &[u64]) -> u32 {
    use nt_types::Ptr;
    macro_rules! by_count {
        ($($n:literal: [$($i:tt)*])*) => {
            match a.len() {
                $( $n => GuestFn::<extern "system" fn($(by_count!(@ $i)),*) -> u32>::new(f)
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
