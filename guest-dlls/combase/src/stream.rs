//! `CreateStreamOnHGlobal`'s stream (D321, run r5's stream family; D1480).
//!
//! Several threads may use one stream, and a stream with its clones, which
//! have the same bytes and a position each: two calls never have the same part
//! of the stream (native run D1, 52144094260). The program's memory is read and
//! written with no lock held: a buffer that faults, or a stream of its own,
//! stops nobody else, and it leaves the position where it was, as on Windows.

use core::mem::MaybeUninit;

use com::hr;
use guest_common::com::{Com, ISequentialStream, IStream, IUnknown, stream_seek};
use guest_common::object::{Answer, OK, Shared, check, code, create};
use guest_common::{class, implement};
use nt_types::abi::StatStg;

use crate::handle::HGlobal;
use crate::imports::{self as k, GlobalBlock, HeapBlock, ProcessHeap, RwLock};
use crate::ptr::{self, GuestPtr, GuestSlice};

const GMEM_MOVEABLE: u32 = 2;
const PAGE: usize = 4096;
const STGTY_STREAM: u32 = 2;

// ------------------------------------------------------------ the bytes

/// The bytes a stream and its clones share. Its lock is taken after a
/// stream's position, never before.
struct Contents {
    memory: RwLock<Memory>,
}

class! { Contents in ProcessHeap { IUnknown } }

impl Contents {
    fn size(&self) -> u64 {
        let memory = self.memory.read();
        memory.size
    }

    fn handle(&self) -> HGlobal {
        let memory = self.memory.read();
        memory.handle()
    }

    fn set_size(&self, size: u64) -> Result<(), u32> {
        let mut memory = self.memory.write();
        memory.set_size(size)
    }

    /// The bytes from `at` on into `to`, memory of combase's; how many there
    /// were.
    fn copy_out(&self, at: u64, to: GuestSlice<u8>) -> usize {
        let memory = self.memory.read();
        memory.copy_out(at, to)
    }

    /// `from`, memory of combase's, over the bytes from `at` on; what is past
    /// the end, because another thread made the stream shorter, is dropped.
    fn copy_in(&self, at: u64, from: GuestSlice<u8>) {
        let memory = self.memory.write();
        memory.copy_in(at, from);
    }
}

/// An HGLOBAL and how much of it is the stream's.
struct Memory {
    /// `None` only while it drops.
    block: Option<GlobalBlock>,
    size: u64,
    /// Is the HGLOBAL freed with the last stream? If not it is the program's.
    delete: bool,
}

impl Memory {
    fn handle(&self) -> HGlobal {
        HGlobal::from_wide(self.block.as_ref().map_or(0, GlobalBlock::addr))
    }

    fn lock(&self) -> Bytes {
        let hglobal = self.handle();
        Bytes { hglobal, start: GuestPtr::new(k::GlobalLock(hglobal)) }
    }

    /// How many of the `len` bytes from `at` on there are. The program can
    /// have resized or freed the HGLOBAL itself.
    fn span(&self, at: u64, len: usize) -> usize {
        let end = self.size.min(k::GlobalSize(self.handle()));
        end.saturating_sub(at).min(len as u64) as usize
    }

    fn copy_out(&self, at: u64, to: GuestSlice<u8>) -> usize {
        let n = self.span(at, to.len());
        if n != 0 {
            let bytes = self.lock();
            ptr::copy(to.ptr().addr(), bytes.start.add(at as usize).addr(), n as u64);
        }
        n
    }

    fn copy_in(&self, at: u64, from: GuestSlice<u8>) {
        self.put(at, GuestSlice::new(from.ptr(), self.span(at, from.len())));
    }

    /// `from` over the bytes from `at` on, which are there.
    fn put(&self, at: u64, from: GuestSlice<u8>) {
        if !from.is_empty() {
            let bytes = self.lock();
            ptr::copy(bytes.start.add(at as usize).addr(), from.ptr().addr(), from.len() as u64);
        }
    }

    fn resize(&mut self, size: u64) -> Result<(), u32> {
        let done = self.block.as_mut().is_some_and(|b| b.reallocate(GMEM_MOVEABLE, size));
        if done { Ok(()) } else { Err(hr::E_OUTOFMEMORY) }
    }

    /// Make the HGLOBAL hold at least `size` bytes. The new ones read as zeros
    /// (run r5's garbage case: nothing old comes back).
    fn reserve(&mut self, size: u64) -> Result<(), u32> {
        let old = k::GlobalSize(self.handle());
        if size > old {
            self.resize(size)?;
            let bytes = self.lock();
            ptr::fill(bytes.start.addr() + old, size - old, 0);
        }
        Ok(())
    }

    /// The HGLOBAL follows the size (run r5: GlobalSize 4 after SetSize(4)).
    fn set_size(&mut self, size: u64) -> Result<(), u32> {
        if size < k::GlobalSize(self.handle()) {
            // One that cannot shrink stays as it is.
            let _ = self.resize(size);
        } else {
            self.reserve(size)?;
        }
        self.size = size;
        Ok(())
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        if !self.delete {
            core::mem::forget(self.block.take());
        }
    }
}

/// The memory of an HGLOBAL, locked until this drops.
struct Bytes {
    hglobal: HGlobal,
    start: GuestPtr<u8>,
}

impl Drop for Bytes {
    fn drop(&mut self) {
        k::GlobalUnlock(self.hglobal);
    }
}

// ------------------------------------------------------------ between the program and the bytes

/// Memory of combase's that a read or a write goes through, a piece at a time.
struct Bounce {
    small: MaybeUninit<[u8; Self::SMALL]>,
    large: Option<HeapBlock>,
}

impl Bounce {
    const SMALL: usize = 4096;
    const LARGE: usize = 0x1_0000;

    /// For `len` bytes in all. Without memory the pieces are small ones.
    fn new(len: usize) -> Bounce {
        let large = if len > Self::SMALL { HeapBlock::new(len.min(Self::LARGE) as u64) } else { None };
        Bounce { small: MaybeUninit::uninit(), large }
    }

    /// Room for the next piece when `left` bytes are left.
    fn piece(&mut self, left: usize) -> GuestSlice<u8> {
        match &self.large {
            Some(b) => GuestSlice::new(GuestPtr::new(b.addr()), left.min(Self::LARGE)),
            None => GuestSlice::new(GuestPtr::of(&mut self.small).cast(), left.min(Self::SMALL)),
        }
    }
}

// ------------------------------------------------------------ the stream

/// One stream: a position in the bytes.
struct Stream {
    contents: Shared<Contents>,
    position: RwLock<u64>,
}

class! { Stream in ProcessHeap { IStream } }

impl Stream {
    fn position(&self) -> u64 {
        let position = self.position.read();
        *position
    }

    /// The next `len` bytes, or those that are left: where they are, how many,
    /// and how many of them `first`, memory of combase's, now has. The position
    /// stays where it is until [`pass`](Self::pass).
    fn next(&self, len: u64, first: GuestSlice<u8>) -> (u64, u64, usize) {
        let position = self.position.read();
        let at = *position;
        let memory = self.contents.memory.read();
        let n = memory.size.saturating_sub(at).min(len);
        (at, n, memory.copy_out(at, first))
    }

    /// Go over the `n` bytes from `at` on; false when another call has moved
    /// the position since.
    fn pass(&self, at: u64, n: u64) -> bool {
        let mut position = self.position.write();
        let there = *position == at;
        if there {
            *position += n;
        }
        there
    }

    /// Make room for `len` bytes, go over them, and copy `first`, memory of
    /// combase's, over the first ones: where they are.
    fn make(&self, len: u64, first: GuestSlice<u8>) -> Result<u64, u32> {
        let mut position = self.position.write();
        let at = *position;
        let mut memory = self.contents.memory.write();
        memory.reserve(at + len)?;
        memory.size = memory.size.max(at + len);
        *position += len;
        memory.put(at, first);
        Ok(at)
    }
}

implement! {
    IStream for Stream {
        ISequentialStream {
            fn read_bytes(s: Uncounted, data: GuestPtr<u8>, len: u32, read: GuestPtr<u32>) {
                let mut bounce = Bounce::new(len as usize);
                let mut done;
                loop {
                    let mut piece = bounce.piece(len as usize);
                    let (at, there, mut n) = s.next(len.into(), piece);
                    done = 0;
                    // No bytes: all are read, or another thread made the stream
                    // shorter.
                    while n != 0 {
                        ptr::copy(data.add(done).addr(), piece.ptr().addr(), n as u64);
                        done += n;
                        piece = bounce.piece(there as usize - done);
                        n = if piece.is_empty() { 0 } else { s.contents.copy_out(at + done as u64, piece) };
                    }
                    // Another call can have read or written these meanwhile: then
                    // this one's are the next ones.
                    if s.pass(at, there) {
                        break;
                    }
                }
                if !read.is_null() {
                    read.write(done as u32);
                }
                OK
            }
            fn write_bytes(s: Uncounted, data: GuestPtr<u8>, len: u32, written: GuestPtr<u32>) {
                let all = len as usize;
                let mut bounce = Bounce::new(all);
                let mut piece = bounce.piece(all);
                // A fault past the first piece comes here too, before anything
                // has changed.
                for rest in GuestSlice::new(data, all).chunks(PAGE).skip(1) {
                    let _ = core::hint::black_box((rest.ptr().read(), rest.ptr().add(rest.len() - 1).read()));
                }
                ptr::copy(piece.ptr().addr(), data.addr(), piece.len() as u64);
                let at = s.make(len.into(), piece)?;
                let mut done = piece.len();
                while done < all {
                    piece = bounce.piece(all - done);
                    ptr::copy(piece.ptr().addr(), data.add(done).addr(), piece.len() as u64);
                    s.contents.copy_in(at + done as u64, piece);
                    done += piece.len();
                }
                if !written.is_null() {
                    written.write(len);
                }
                OK
            }
        }
        IStream {
            /// A bad origin or a position before the start leaves the position
            /// and reports it (run r5).
            fn seek(s: Uncounted, distance: i64, origin: u32, to: GuestPtr<u64>) {
                let (position, answer) = {
                    let mut position = s.position.write();
                    let from = match origin {
                        stream_seek::SET => Some(0),
                        stream_seek::CUR => Some(*position),
                        stream_seek::END => Some(s.contents.size()),
                        _ => None,
                    };
                    let new = from.and_then(|p| (p as i64).checked_add(distance)).filter(|p| *p >= 0);
                    match new {
                        Some(p) => {
                            *position = p as u64;
                            (*position, OK)
                        }
                        None => (*position, Err(hr::STG_E_SEEKERROR)),
                    }
                };
                if !to.is_null() {
                    to.write(position);
                }
                answer
            }
            fn set_size(s: Uncounted, size: u64) {
                s.contents.set_size(size)?;
                OK
            }
            /// As if the bytes were read into memory and then written (Learn),
            /// so `to` can be a clone of this stream. The position moves after
            /// the write: a stream copied onto itself has each byte written
            /// where it came from, and goes over them twice (native run D1).
            fn copy_to(s, to: GuestPtr<IStream>, len: u64, read: GuestPtr<u64>, written: GuestPtr<u64>) {
                if to.is_null() {
                    return Err(hr::STG_E_INVALIDPOINTER);
                }
                let room = s.contents.size().saturating_sub(s.position()).min(len);
                let block = HeapBlock::new(room).ok_or(hr::E_OUTOFMEMORY)?;
                let copy = GuestPtr::<u8>::new(block.addr());
                let (_, _, n) = s.next(room, GuestSlice::new(copy, room as usize));
                let (mut put, mut answer) = (0u64, OK);
                // One call, but for more than a call can write.
                for part in GuestSlice::new(copy, n).chunks(PART) {
                    let mut wrote = 0u32;
                    answer = check(to.base().write_bytes(part.ptr(), part.len() as u32, GuestPtr::of(&mut wrote)));
                    put += u64::from(wrote);
                    if answer.is_err() || (wrote as usize) < part.len() {
                        break;
                    }
                }
                {
                    let mut position = s.position.write();
                    *position += n as u64;
                }
                if !read.is_null() {
                    read.write(n as u64);
                }
                if !written.is_null() {
                    written.write(put);
                }
                answer
            }
            fn commit(s: Uncounted, _flags: u32) {
                OK
            }
            fn revert(s: Uncounted) {
                OK
            }
            fn lock_region(s: Uncounted, _at: u64, _len: u64, _kind: u32) {
                Err(hr::STG_E_INVALIDFUNCTION)
            }
            fn unlock_region(s: Uncounted, _at: u64, _len: u64, _kind: u32) {
                Err(hr::STG_E_INVALIDFUNCTION)
            }
            /// No name, type `STGTY_STREAM`, the size; whatever the flag.
            fn stat(s: Uncounted, out: GuestPtr<StatStg>, _flag: u32) {
                if out.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                out.write(StatStg { kind: STGTY_STREAM, size: s.contents.size(), ..Default::default() });
                OK
            }
            fn clone(s: Uncounted, out: GuestPtr<GuestPtr<IStream>>) {
                if out.is_null() {
                    return Err(hr::E_INVALIDARG);
                }
                out.write(GuestPtr::null());
                let clone = Stream { contents: s.contents.clone(), position: RwLock::new(s.position()) };
                create(clone)?.into_com::<IStream>().give(out);
                OK
            }
        }
    }
}

/// The most that [`IStream::copy_to`] writes with one call.
const PART: usize = 0x4000_0000;

/// A stream over `hglobal`, or over an HGLOBAL made here for NULL, which a
/// failure frees again. One of the program's it leaves alone then.
fn on_hglobal(hglobal: HGlobal, delete: bool) -> Result<Com<IStream>, u32> {
    let made = hglobal.is_null();
    let block = if made { GlobalBlock::with_flags(GMEM_MOVEABLE, 0) } else { GlobalBlock::from_raw(hglobal.wide()) };
    let size = if made { 0 } else { k::GlobalSize(hglobal) };
    let memory = Memory { block: Some(block.ok_or(hr::E_OUTOFMEMORY)?), size, delete: made };
    let contents = create(Contents { memory: RwLock::new(memory) })?;
    let stream = create(Stream { contents: contents.clone(), position: RwLock::new(0) })?;
    // The program has both now, and says who frees the HGLOBAL.
    let mut memory = contents.memory.write();
    memory.delete = delete;
    Ok(stream.into_com())
}

/// A stream over an HGLOBAL of its own, which goes with it.
pub fn on_new_hglobal() -> Result<Com<IStream>, u32> {
    on_hglobal(HGlobal::NULL, true)
}

/// `HRESULT CreateStreamOnHGlobal(HGLOBAL hGlobal, BOOL fDeleteOnRelease, LPSTREAM *ppstm)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateStreamOnHGlobal(hglobal: HGlobal, delete: u32, out: GuestPtr<GuestPtr<IStream>>) -> u32 {
    if out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    code(on_hglobal(hglobal, delete != 0).and_then(|s| {
        s.give(out);
        OK
    }))
}

/// `HRESULT GetHGlobalFromStream(LPSTREAM pstm, HGLOBAL *phglobal)`: our
/// streams only (run r5: another object is `E_INVALIDARG`).
#[unsafe(no_mangle)]
pub extern "system" fn GetHGlobalFromStream(stream: GuestPtr<IStream>, out: GuestPtr<HGlobal>) -> u32 {
    let answer = || -> Answer {
        let stream = Shared::<Stream>::of_ptr(stream).filter(|_| !out.is_null()).ok_or(hr::E_INVALIDARG)?;
        out.write(stream.contents.handle());
        OK
    };
    code(answer())
}
