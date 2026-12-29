//! What the program has in its memory, copied to the process heap (D1429): each
//! byte is read once, so that a program that changes it while a call reads it gets
//! the answer for one state or another, never a block that is written past its end.
//!
//! A copy that faults frees its room with the call's frames.

use alloc::vec::Vec;

use nt_types::NtStatus;
use nt_types::abi::Acl;
use nt_types::layout::PAGE_SIZE;

use crate::heap::{self, HeapBlock, ProcessHeap};
use crate::ptr::{self, GuestPtr, GuestSlice, Pod};
use crate::secabi::{BoundaryHead, Sid};

/// Things in the process heap, freed on drop.
pub(crate) type Things<T> = Vec<T, ProcessHeap>;
pub(crate) type Bytes = Things<u8>;

/// None yet.
pub(crate) fn none<T>() -> Things<T> {
    Vec::new_in(ProcessHeap::new())
}

/// `n` empty things.
pub(crate) fn zeroed<T: Clone + Default>(n: usize) -> Result<Things<T>, NtStatus> {
    let mut all = none();
    all.try_reserve_exact(n).map_err(|_| NtStatus::NO_MEMORY)?;
    all.resize(n, T::default());
    Ok(all)
}

/// Add `thing` to `all`.
pub(crate) fn push<T>(all: &mut Things<T>, thing: T) -> Result<(), NtStatus> {
    all.try_reserve(1).map_err(|_| NtStatus::NO_MEMORY)?;
    all.push(thing);
    Ok(())
}

/// A byte of every page that `range` has a part of.
fn pages<T>(range: GuestSlice<T>) -> impl Iterator<Item = GuestPtr<u8>> {
    let (start, len) = (range.ptr().cast::<u8>(), range.byte_len());
    (0..len).step_by(PAGE_SIZE as usize).chain(len.checked_sub(1)).map(move |i| start.add(i))
}

/// Read a byte of every page of `range`, for a fault now.
pub(crate) fn touch<T>(range: GuestSlice<T>) {
    pages(range).for_each(|p| {
        p.read_once();
    });
}

/// The program's `from`, copied. A count that is no true one raises its exception
/// before memory is taken for it.
pub(crate) fn copied<T: Pod + Clone + Default>(from: GuestSlice<T>) -> Result<Things<T>, NtStatus> {
    touch(from);
    let (all, ()) = ptr::keeping(zeroed(from.len())?, |all| from.read_into(all));
    Ok(all)
}

/// Move the bytes of `from` to `to`, which may lie over them.
pub(crate) fn move_to<T: Pod>(to: GuestPtr<T>, from: GuestSlice<T>) {
    ptr::copy(to.addr(), from.ptr().addr(), from.byte_len() as u64); // raw-address: `ptr::copy` has numbers
}

/// The head of something of the program's that says how long all of it is.
pub(crate) trait Headed: Pod {
    /// The bytes of all of it, the head's among them.
    fn length(&self) -> usize;
}

impl Headed for Sid {
    fn length(&self) -> usize {
        rtl::sid::length(self.sub_authority_count)
    }
}

/// At least the header, which one that says less has too.
impl Headed for Acl {
    fn length(&self) -> usize {
        usize::from(self.acl_size).max(size_of::<Acl>())
    }
}

impl Headed for BoundaryHead {
    fn length(&self) -> usize {
        (self.total_size as usize).max(size_of::<BoundaryHead>())
    }
}

fn all_of<T: Headed>(p: GuestPtr<T>, head: &T) -> GuestSlice<u8> {
    GuestSlice::new(p.cast(), head.length())
}

/// The head of what is at `p`, all of which can be read.
pub(crate) fn settled<T: Headed>(p: GuestPtr<T>) -> T {
    touch(all_of(p, &p.read_once()));
    // The head is read again after the fault that the touch may make: the program
    // can have another one there then.
    p.read_once()
}

/// Copy what is at `p` to `to`, which has the length that `head` says: nothing of it
/// is checked, and what the copy's head says is what the copy has.
pub(crate) fn copy_to<T: Headed>(to: &mut [u8], p: GuestPtr<T>, head: T) {
    all_of(p, &head).read_into(to);
    ptr::start_of_mut(to).cast::<T>().write(head);
}

/// All of what is at `p`, copied by [`copy_to`].
pub(crate) fn whole<T: Headed>(p: GuestPtr<T>) -> Result<Bytes, NtStatus> {
    let head = settled(p);
    let (all, ()) = ptr::keeping(zeroed(head.length())?, |all| copy_to(all, p, head));
    Ok(all)
}

/// Make `all` at least `len` bytes, the new ones 0.
fn grown(all: &mut Bytes, len: usize) -> Result<(), NtStatus> {
    /// Room for most descriptors, so that they take one block.
    const FIRST: usize = 512;
    let more = len.saturating_sub(all.len());
    all.try_reserve(if all.capacity() == 0 { more.max(FIRST) } else { more }).map_err(|_| NtStatus::NO_MEMORY)?;
    all.resize(all.len() + more, 0);
    Ok(())
}

/// What one of `rtl`'s builders writes through `put(offset, bytes)`; it answers the
/// size. What it leaves out, such as the room up to a multiple of 4, is 0.
pub(crate) fn built(
    write: impl FnOnce(&mut dyn FnMut(usize, &[u8])) -> Result<usize, NtStatus>,
) -> Result<Bytes, NtStatus> {
    let mut all = none();
    let mut done = Ok(());
    let size = write(&mut |at, bytes| {
        let end = at + bytes.len();
        done = done.and_then(|()| grown(&mut all, end));
        if let (Ok(()), Some(to)) = (done, all.get_mut(at..end)) {
            to.copy_from_slice(bytes);
        }
    })?;
    done?;
    grown(&mut all, size)?;
    all.truncate(size);
    Ok(all)
}

/// Give the program `bytes` at `out`, in a block of the process heap that it frees.
pub(crate) fn give<T>(out: GuestPtr<GuestPtr<T>>, bytes: Bytes) -> Result<(), NtStatus> {
    let block = HeapBlock::from_bytes(&bytes);
    drop(bytes);
    heap::give(out, block.ok_or(NtStatus::NO_MEMORY)?);
    Ok(())
}

/// Write `bytes`, made for the program, at `out`, whose room it has checked.
pub(crate) fn put(out: GuestPtr<u8>, bytes: Bytes) {
    ptr::keeping(bytes, |bytes| ptr::write_bytes(out, bytes));
}
