//! Texts of ntdll's own (D1426): the units of a name or a path in the process
//! heap, copied once from where the program has them, or gathered from the
//! process parameters under the PEB lock.
//!
//! What the program gives is touched to its end before memory is taken, so a bad
//! pointer raises its exception while the call has nothing. While a call has a
//! text and uses the program's memory again, the text is [`ptr::keeping`]'s,
//! which frees it if that memory is bad.

use alloc::vec::Vec;

use nt_types::NtStatus;
use nt_types::abi::{BuffPtr, UnicodeString};

use crate::heap::{HeapBlock, ProcessHeap};
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::strings::set;

/// UTF-16 units in the process heap, freed on drop.
pub(crate) type Text = Vec<u16, ProcessHeap>;

/// An empty text with room for `units`.
pub(crate) fn with_room(units: usize) -> Result<Text, NtStatus> {
    let mut text = Vec::new_in(ProcessHeap::new());
    text.try_reserve_exact(units).map_err(|_| NtStatus::NO_MEMORY)?;
    Ok(text)
}

/// `units` units of 0.
pub(crate) fn zeroed(units: usize) -> Result<Text, NtStatus> {
    let mut text = with_room(units)?;
    text.resize(units, 0);
    Ok(text)
}

/// `parts`, one after another.
pub(crate) fn joined<const N: usize>(parts: [&[u16]; N]) -> Result<Text, NtStatus> {
    let mut text = with_room(parts.iter().map(|p| p.len()).sum())?;
    parts.iter().for_each(|p| text.extend_from_slice(p));
    Ok(text)
}

/// `units`, collected; they are counted first.
pub(crate) fn collected(units: impl Iterator<Item = u16> + Clone) -> Result<Text, NtStatus> {
    let mut text = with_room(units.clone().count())?;
    text.extend(units);
    Ok(text)
}

/// `units` as the bytes that `rtl` reads.
pub(crate) fn bytes(units: &[u16]) -> &[u8] {
    ptr::bytes(ptr::start_of(units).addr(), size_of_val(units)) // raw-address: `ptr::bytes` has numbers
}

/// The units a `UNICODE_STRING` counts; an odd last byte is left out.
pub(crate) fn counted(s: UnicodeString) -> GuestSlice<u16> {
    GuestSlice::new(GuestPtr::from(s.buffer), usize::from(s.length) / 2)
}

/// The units of the `UNICODE_STRING` at `s`; none for NULL.
pub(crate) fn optional(s: GuestPtr<UnicodeString>) -> GuestSlice<u16> {
    counted(if s.is_null() { UnicodeString::default() } else { s.read() })
}

/// The units of the NUL-terminated text at `at`; none for NULL.
pub(crate) fn terminated(at: GuestPtr<u16>) -> GuestSlice<u16> {
    if at.is_null() { GuestSlice::new(at, 0) } else { ptr::wide_str(at) }
}

/// Read a unit of every page of `units`, for a fault now.
fn touch(units: GuestSlice<u16>) {
    const PAGE: usize = nt_types::layout::PAGE_SIZE as usize / 2;
    let Some(last) = units.len().checked_sub(1) else { return };
    for i in (0..last).step_by(PAGE).chain([last]) {
        core::hint::black_box(units.get(i));
    }
}

/// The program's `units`, copied.
pub(crate) fn copied(units: GuestSlice<u16>) -> Result<Text, NtStatus> {
    let [text] = copied_all([units])?;
    Ok(text)
}

/// [`copied`] of several texts, all of which are touched before the first is
/// copied.
pub(crate) fn copied_all<const N: usize>(texts: [GuestSlice<u16>; N]) -> Result<[Text; N], NtStatus> {
    texts.into_iter().for_each(touch);
    let mut copies = core::array::from_fn(|_| Vec::new_in(ProcessHeap::new()));
    for (copy, units) in copies.iter_mut().zip(texts) {
        *copy = zeroed(units.len())?;
        units.read_into(copy);
    }
    Ok(copies)
}

/// A text that other threads may change. `copy` says how many units it has and
/// copies them if they fit, under the lock that they are changed under: the room
/// for them is taken before, without the lock.
pub(crate) fn gathered(mut copy: impl FnMut(&mut [u16]) -> usize) -> Result<Text, NtStatus> {
    let mut room = 260;
    loop {
        let mut text = zeroed(room)?;
        let n = copy(&mut text);
        if n <= room {
            text.truncate(n);
            return Ok(text);
        }
        room = n;
    }
}

/// Copy `units` to `room` if they fit, and say how many they are: what
/// [`gathered`] asks for.
pub(crate) fn fit(units: GuestSlice<u16>, room: &mut [u16]) -> usize {
    if let Some(to) = room.get_mut(..units.len()) {
        units.read_into(to);
    }
    units.len()
}

/// [`fit`] for units of ntdll's own.
pub(crate) fn fit_own(units: &[u16], room: &mut [u16]) -> usize {
    if let Some(to) = room.get_mut(..units.len()) {
        to.copy_from_slice(units);
    }
    units.len()
}

/// Answer `units` with a terminator in the string at `dst`: in a new buffer, which
/// the program frees with `RtlFreeUnicodeString`, or in the string's own. `small` is
/// the status of one without room for them.
pub(crate) fn answer(
    dst: GuestPtr<UnicodeString>,
    units: &[u16],
    allocate: bool,
    small: NtStatus,
) -> Result<(), NtStatus> {
    let store = |buffer: GuestPtr<u16>| {
        GuestSlice::new(buffer, units.len()).copy_from(units);
        buffer.add(units.len()).write(0);
    };
    let (own, length) = (dst.read(), size_of_val(units) as u16);
    let maximum_length = length + size_of::<u16>() as u16;
    if !allocate {
        if own.maximum_length < maximum_length {
            return Err(small);
        }
        store(own.buffer.into());
        set(dst, UnicodeString { length, ..own });
        return Ok(());
    }
    let block = HeapBlock::new(maximum_length.into()).ok_or(NtStatus::NO_MEMORY)?;
    store(block.start());
    let (block, ()) = ptr::keeping(block, |block| {
        let buffer = BuffPtr::new(block.addr()); // raw-address: `BuffPtr` is made of a number
        set(dst, UnicodeString { length, maximum_length, buffer });
    });
    let _ = block.into_raw();
    Ok(())
}
