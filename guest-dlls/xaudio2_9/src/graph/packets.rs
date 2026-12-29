//! `XAUDIO2_BUFFER_WMA` (D1602): what the program's says, and what FAudio is
//! given of it.

use nt_types::abi::Xaudio2BufferWma;
use xaudio2::buffer::{MAX_PACKETS, Packets};
use xaudio2::hr::{E_OUTOFMEMORY, XAUDIO2_E_INVALID_CALL};

use super::List;
use crate::imports::{HeapBlock, ProcessHeap, RwLock};
use crate::ptr::GuestPtr;

/// What the program's structure at `wma` says of a buffer that holds `whole`
/// packets; `None` for NULL. Entries past those say nothing (Windows takes a
/// longer array, D1604).
pub fn read(wma: GuestPtr<Xaudio2BufferWma>, whole: u32) -> Result<Option<Packets>, u32> {
    if wma.is_null() {
        return Ok(None);
    }
    let Xaudio2BufferWma { decoded_packet_cumulative_bytes, packet_count: count } = wma.read();
    let sizes = GuestPtr::<u32>::new(nt_types::wide(decoded_packet_cumulative_bytes));
    if sizes.is_null() || !(1..=MAX_PACKETS).contains(&count) {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    let count = count.min(whole.max(1));
    Ok(Some(Packets { count, decoded: sizes.add(count as usize - 1).read() }))
}

/// Each decoded size that a buffer has had, in order, in a block of its own.
///
/// FAudio reads a buffer's array as long as it has the buffer, and only its
/// last entry, the decoded size of the whole buffer. A program may free its
/// array after SubmitSourceBuffer, so FAudio gets a copy of that entry. Which
/// buffers FAudio still has is known to FAudio alone, so the copies stay for
/// the rest of the process; buffers of one size share one, and a program has
/// few sizes.
/// `None` until the first.
static SIZES: RwLock<Option<List<(u32, HeapBlock)>>> = RwLock::new(None);

/// An `XAUDIO2_BUFFER_WMA` for FAudio: one packet of `decoded` bytes.
pub fn for_faudio(decoded: u32) -> Result<Xaudio2BufferWma, u32> {
    let known = SIZES.read().as_ref().and_then(|sizes| {
        let i = sizes.binary_search_by_key(&decoded, |e| e.0).ok()?;
        Some(sizes[i].1.addr())
    });
    let at = match known {
        Some(at) => at,
        None => keep(decoded)?,
    };
    Ok(Xaudio2BufferWma { decoded_packet_cumulative_bytes: nt_types::narrow(at), packet_count: 1 })
}

/// The address of `decoded` in [`SIZES`], which gets it if no other thread was
/// first.
fn keep(decoded: u32) -> Result<u64, u32> {
    let mut sizes = SIZES.write();
    let sizes = sizes.get_or_insert_with(|| List::new_in(ProcessHeap::new()));
    match sizes.binary_search_by_key(&decoded, |e| e.0) {
        Ok(i) => Ok(sizes[i].1.addr()),
        Err(i) => {
            sizes.try_reserve(1).map_err(|_| E_OUTOFMEMORY)?;
            let block = HeapBlock::new(size_of::<u32>() as u64).ok_or(E_OUTOFMEMORY)?;
            let at = block.addr();
            GuestPtr::<u32>::new(at).write(decoded);
            sizes.insert(i, (decoded, block));
            Ok(at)
        }
    }
}
