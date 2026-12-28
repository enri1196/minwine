//! `IStream` over memory: `SHCreateMemStream`'s, and a registry value's, which is
//! read whole when it is opened and written whole by the last `Release` (M11,
//! D1324, D1466). To Windows the two are one class: neither looks at the mode that
//! it was opened with (runs C37 and C38).
//!
//! Several threads may use one stream, and a stream with its clones, which have the
//! same bytes and a position each. The program's memory is read and written with no
//! lock held: a buffer that faults stops nobody else, and it leaves the position
//! where it was.

use alloc::vec::Vec;
use core::mem::{MaybeUninit, replace};

use com::hr;
use guest_common::com::{Com, ISequentialStream, IStream, IUnknown};
use guest_common::object::{FALSE, OK, Shared, check, create};
use guest_common::{class, implement};
use nt_types::abi::StatStg;
use shell::stgm::{self, NoSeek};

use crate::handle::RegKey;
use crate::imports::{self as k, ProcessHeap, RwLock};
use crate::ptr::{self, GuestPtr, GuestSlice, keeping, start_of};
use crate::text::{self, Text};

pub const STGTY_STREAM: u32 = 2;
const REG_BINARY: u32 = 3;

pub type Bytes = Vec<u8, ProcessHeap>;

/// `bytes` with room for `more`; the error is what a stream answers.
pub fn reserve(bytes: &mut Bytes, more: usize) -> Result<(), u32> {
    // Twice the room may be too much where the room itself is not.
    bytes.try_reserve(more).or_else(|_| bytes.try_reserve_exact(more)).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)
}

// ------------------------------------------------------------ the bytes

/// The registry value that the bytes become.
pub struct Value {
    pub key: RegKey,
    /// `None` for the default value.
    pub name: Option<Text>,
}

impl Value {
    /// Whether anybody wrote or not, the value is `REG_BINARY` afterwards, and none
    /// without a byte (run C38).
    fn save(self, bytes: &Bytes) {
        let (key, name) = (self.key.get(), text::at(&self.name));
        let saved = if bytes.is_empty() {
            k::RegDeleteValueW(key, name)
        } else {
            k::RegSetValueExW(key, name, 0, REG_BINARY, start_of(bytes), bytes.len() as u32)
        };
        if !saved.is_success() && !bytes.is_empty() {
            guest_common::log::log(&[b"shcore: a registry stream could not write its value on Release"]);
        }
    }
}

struct Memory {
    bytes: Bytes,
    value: Option<Value>,
}

impl Memory {
    /// Make it `size` bytes long, the new ones 0.
    fn resize(&mut self, size: usize) -> Result<(), u32> {
        let more = size.saturating_sub(self.bytes.len());
        reserve(&mut self.bytes, more)?;
        self.bytes.resize(size, 0);
        Ok(())
    }

    /// The first `most` bytes from `at` on, or those that there are.
    fn from(&self, at: u64, most: usize) -> &[u8] {
        let start = usize::try_from(at).map_or(self.bytes.len(), |at| at.min(self.bytes.len()));
        let rest = &self.bytes[start..];
        &rest[..rest.len().min(most)]
    }

    /// `from`, memory of shcore's, over the bytes from `at` on; what is past the end,
    /// because another thread made the stream shorter, is dropped.
    fn put(&mut self, at: usize, from: GuestSlice<u8>) {
        if let Some(to) = self.bytes.get_mut(at..) {
            let n = from.len().min(to.len());
            GuestSlice::new(from.ptr(), n).read_into(&mut to[..n]);
        }
    }
}

/// What a stream and its clones share. Its lock is taken after a stream's position,
/// never before.
struct Contents {
    memory: RwLock<Memory>,
}

class! { Contents in ProcessHeap { IUnknown }
    fn end(&self) {
        let (bytes, value) = {
            let mut memory = self.memory.write();
            (replace(&mut memory.bytes, Bytes::new_in(ProcessHeap::new())), memory.value.take())
        };
        if let Some(value) = value {
            value.save(&bytes);
        }
    }
}

impl Contents {
    fn size(&self) -> u64 {
        let memory = self.memory.read();
        memory.bytes.len() as u64
    }

    /// The bytes from `at` on into `to`, memory of shcore's; how many there were.
    fn copy_out(&self, at: u64, to: GuestSlice<u8>) -> usize {
        let memory = self.memory.read();
        let bytes = memory.from(at, to.len());
        ptr::write_bytes(to.ptr(), bytes);
        bytes.len()
    }
}

// ------------------------------------------------------------ the stream

/// Memory of shcore's that a read or a write goes through, a piece at a time.
struct Bounce(MaybeUninit<[u8; Self::SIZE]>);

impl Bounce {
    const SIZE: usize = 4096;

    fn new() -> Bounce {
        Bounce(MaybeUninit::uninit())
    }

    /// Room for the next piece when `left` bytes are left.
    fn piece(&mut self, left: usize) -> GuestSlice<u8> {
        GuestSlice::new(GuestPtr::of(&mut self.0).cast(), left.min(Self::SIZE))
    }
}

/// One stream: a position in the bytes.
struct MemoryStream {
    contents: Shared<Contents>,
    position: RwLock<u64>,
    /// `STGM_*`, for `Stat`.
    mode: u32,
}

class! { MemoryStream in ProcessHeap { IStream } }

impl MemoryStream {
    /// Go over the next `most` bytes, or those that are left, and copy the first ones
    /// to `first`, memory of shcore's: where they are and how many.
    fn take(&self, most: usize, first: GuestSlice<u8>) -> (u64, usize) {
        let mut position = self.position.write();
        let at = *position;
        let memory = self.contents.memory.read();
        ptr::write_bytes(first.ptr(), memory.from(at, first.len()));
        let n = memory.from(at, most).len();
        *position += n as u64;
        (at, n)
    }

    /// The program did not get the `n` bytes from `at` on: back to them, unless
    /// another call has moved the position since.
    fn give_back(&self, at: u64, n: usize) {
        let mut position = self.position.write();
        if *position == at + n as u64 {
            *position = at;
        }
    }

    /// Make room for `len` bytes, go over them, and copy `first`, memory of shcore's,
    /// over the first ones: where they are.
    fn make(&self, len: usize, first: GuestSlice<u8>) -> Result<usize, u32> {
        let mut position = self.position.write();
        let at = usize::try_from(*position).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
        let end = at.checked_add(len).ok_or(hr::STG_E_INSUFFICIENTMEMORY)?;
        let mut memory = self.contents.memory.write();
        if end > memory.bytes.len() {
            memory.resize(end)?;
        }
        memory.put(at, first);
        *position = end as u64;
        Ok(at)
    }

    /// A copy of the bytes that are left, but `most` at the most.
    fn rest(&self, most: u64) -> Result<Bytes, u32> {
        let mut copy = Bytes::new_in(ProcessHeap::new());
        let at = {
            let position = self.position.read();
            *position
        };
        let there = self.contents.size().saturating_sub(at).min(most).min(u32::MAX.into()) as usize;
        reserve(&mut copy, there)?;
        let position = self.position.read();
        let memory = self.contents.memory.read();
        copy.extend_from_slice(memory.from(*position, there));
        Ok(copy)
    }
}

implement! {
    IStream for MemoryStream {
        ISequentialStream {
            /// `S_FALSE` only when there is nothing left at all (run C37).
            fn read_bytes(s: Uncounted, data: GuestPtr<u8>, len: u32, read: GuestPtr<u32>) {
                let len = len as usize;
                let mut bounce = Bounce::new();
                let (at, all) = s.take(len, bounce.piece(len));
                let mut done = 0;
                ptr::give_by(
                    || {
                        let mut n = bounce.piece(all).len();
                        while n != 0 {
                            ptr::put(data.add(done), bounce.piece(n));
                            done += n;
                            // None, when another thread made the stream shorter.
                            n = match all - done {
                                0 => 0,
                                left => s.contents.copy_out(at + done as u64, bounce.piece(left)),
                            };
                        }
                    },
                    || s.give_back(at, all),
                );
                // The program has the bytes: a bad address here leaves them read (run C37).
                if !read.is_null() {
                    read.write(done as u32);
                }
                if done == 0 && len != 0 { FALSE } else { OK }
            }
            fn write_bytes(s: Uncounted, data: GuestPtr<u8>, len: u32, written: GuestPtr<u32>) {
                let all = len as usize;
                if all != 0 {
                    // Before anything changes.
                    ptr::touch(GuestSlice::new(data, all));
                    let mut bounce = Bounce::new();
                    let mut piece = bounce.piece(all);
                    ptr::put(piece.ptr(), GuestSlice::new(data, piece.len()));
                    let at = s.make(all, piece)?;
                    let mut done = piece.len();
                    while done < all {
                        piece = bounce.piece(all - done);
                        ptr::put(piece.ptr(), GuestSlice::new(data.add(done), piece.len()));
                        let mut memory = s.contents.memory.write();
                        memory.put(at + done, piece);
                        done += piece.len();
                    }
                }
                if !written.is_null() {
                    written.write(len);
                }
                OK
            }
        }
        IStream {
            /// To a place below 2 GB; a failure leaves the position, and the
            /// program's answer too (run C38).
            fn seek(s: Uncounted, distance: i64, origin: u32, to: GuestPtr<u64>) {
                let new = {
                    let mut position = s.position.write();
                    let new = stgm::seek_memory(*position, s.contents.size(), distance, origin).map_err(|e| match e {
                        NoSeek::Origin => hr::STG_E_INVALIDPARAMETER,
                        NoSeek::Place => hr::STG_E_INVALIDFUNCTION,
                    })?;
                    *position = new;
                    new
                };
                if !to.is_null() {
                    to.write(new);
                }
                OK
            }
            /// Only the low half of the size counts (run C37).
            fn set_size(s: Uncounted, size: u64) {
                let mut memory = s.contents.memory.write();
                memory.resize(size as u32 as usize)?;
                OK
            }
            /// One `Write` of what is left, whose answer it is. The position moves
            /// after it, over all of it: `to` may be this stream or a clone, and it may
            /// take less (runs C37 and C38).
            fn copy_to(s: Uncounted, to: GuestPtr<IStream>, len: u64, read: GuestPtr<u64>, written: GuestPtr<u64>) {
                let bytes = s.rest(len)?;
                let (all, mut wrote) = (bytes.len(), 0u32);
                let (mine, answer) = keeping((s.shared(), bytes), |(s, bytes)| {
                    if bytes.is_empty() {
                        return OK;
                    }
                    let answer = to.base().write_bytes(start_of(bytes), bytes.len() as u32, GuestPtr::of(&mut wrote));
                    let mut position = s.position.write();
                    *position += bytes.len() as u64;
                    check(answer)
                });
                drop(mine);
                for (count, n) in [(read, all as u64), (written, wrote.into())] {
                    if !count.is_null() {
                        count.write(n);
                    }
                }
                answer
            }
            /// A registry value is written by the last `Release` alone (run C37).
            fn commit(s: Uncounted, _flags: u32) {
                OK
            }
            fn revert(s: Uncounted) {
                Err(hr::E_NOTIMPL)
            }
            fn lock_region(s: Uncounted, _at: u64, _len: u64, _kind: u32) {
                Err(hr::E_NOTIMPL)
            }
            fn unlock_region(s: Uncounted, _at: u64, _len: u64, _kind: u32) {
                Err(hr::E_NOTIMPL)
            }
            /// There is no name.
            fn stat(s: Uncounted, out: GuestPtr<StatStg>, _flag: u32) {
                let size = s.contents.size();
                out.write(StatStg { kind: STGTY_STREAM, size, mode: s.mode, ..Default::default() });
                OK
            }
            /// At this one's position (run C37).
            fn clone(s: Uncounted, out: GuestPtr<GuestPtr<IStream>>) {
                out.write(GuestPtr::null());
                let position = {
                    let position = s.position.read();
                    *position
                };
                let clone = over(s.contents.clone(), position, s.mode)?;
                crate::stream::hand_out(out, clone);
                OK
            }
        }
    }
}

fn over(contents: Shared<Contents>, position: u64, mode: u32) -> Result<Com<IStream>, u32> {
    Ok(create(MemoryStream { contents, position: RwLock::new(position), mode })?.into_com())
}

/// A stream of `bytes`, which become `value` with the last `Release`. Without memory
/// for it the value stays as it is.
pub fn stream(bytes: Bytes, value: Option<Value>, mode: u32) -> Result<Com<IStream>, u32> {
    let contents = create(Contents { memory: RwLock::new(Memory { bytes, value: None }) })?;
    let stream = over(contents.clone(), 0, mode)?;
    let mut memory = contents.memory.write();
    memory.value = value;
    Ok(stream)
}
