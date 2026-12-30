//! `IMFByteStream` over a program's `IStream` (MFCreateMFByteStreamOnStream,
//! D1640): each method is the stream's own, and the asynchronous ones do their
//! work in the call and report it through the callback.
//!
//! Learn describes the methods; what an `IStream`'s failure becomes (itself) and
//! the capabilities (from the stream's access mode) are inferred.

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::com::{IMFAsyncCallback, IMFAsyncResult, IMFByteStream, IStream, IUnknown, stream_seek};
use guest_common::field;
use mfcore::ids::IID_IUNKNOWN;
use mfcore::{Guid, hr};
use nt_types::Ptr;
use nt_types::abi::StatStg;

use crate::imports::HeapBlock;
use crate::ptr::{self, GuestPtr};
use crate::{asyncres, com, f};

const IID_IMFBYTESTREAM: Guid =
    mfcore::guid(0xad4c1b00, 0x4bf7, 0x422f, [0x91, 0x75, 0x75, 0x66, 0x93, 0xd9, 0x13, 0x0d]);

/// `MFBYTESTREAM_IS_READABLE`, `_WRITABLE`, `_SEEKABLE` (`mfobjects.h`).
const IS_READABLE: u32 = 1;
const IS_WRITABLE: u32 = 2;
const IS_SEEKABLE: u32 = 4;

/// A byte stream: a zeroed process-heap block the program holds. Its fields are
/// set before the program has it, except `refs`, which changes atomically.
#[repr(C)]
pub struct ByteStream {
    vtbl: Ptr, // raw-address: com::vtable gives the table by its number
    refs: u32,
    stream: GuestPtr<IStream>,
}

type This = GuestPtr<ByteStream>;

static VTBL: AtomicU64 = AtomicU64::new(0);

pub fn init() -> bool {
    let v = com::vtable(&[
        f!(query_interface),
        f!(add_ref),
        f!(release),
        f!(get_capabilities),
        f!(get_length),
        f!(set_length),
        f!(get_current_position),
        f!(set_current_position),
        f!(is_end_of_stream),
        f!(read),
        f!(begin_read),
        f!(end_transfer),
        f!(write),
        f!(begin_write),
        f!(end_transfer),
        f!(seek),
        f!(flush),
        f!(close),
    ]);
    VTBL.store(v, Ordering::Release);
    v != 0
}

pub fn create(stream: GuestPtr<IStream>, out: GuestPtr<GuestPtr<IMFByteStream>>) -> u32 {
    if stream.is_null() || out.is_null() {
        return hr::E_POINTER;
    }
    out.write(GuestPtr::null());
    let Some(block) = HeapBlock::new_zeroed(size_of::<ByteStream>() as u64) else { return hr::E_OUTOFMEMORY };
    let this = This::new(block.into_raw());
    field!(this, ByteStream.vtbl).write(nt_types::narrow(VTBL.load(Ordering::Acquire)));
    field!(this, ByteStream.refs).write(1);
    stream.add_ref();
    field!(this, ByteStream.stream).write(stream);
    out.write(this.cast());
    hr::S_OK
}

/// `r` when it is a failure; an `IStream` can answer `S_FALSE` for fewer bytes.
fn check(r: u32) -> Result<(), u32> {
    if r & 0x8000_0000 == 0 { Ok(()) } else { Err(r) }
}

fn code(r: Result<(), u32>) -> u32 {
    r.map_or_else(|e| e, |()| hr::S_OK)
}

/// Store what `get` gives; `E_POINTER` when there is no place for it.
fn give<T: ptr::Pod>(out: GuestPtr<T>, get: impl FnOnce() -> Result<T, u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    code(get().map(|v| out.write(v)))
}

fn stream(this: This) -> GuestPtr<IStream> {
    field!(this, ByteStream.stream).read()
}

fn stat(this: This) -> Result<StatStg, u32> {
    /// `STATFLAG_NONAME`.
    const NO_NAME: u32 = 1;
    let mut stat = StatStg::default();
    check(stream(this).stat(GuestPtr::of(&mut stat), NO_NAME))?;
    Ok(stat)
}

fn move_to(this: This, distance: i64, origin: u32) -> Result<u64, u32> {
    let mut position = 0;
    check(stream(this).seek(distance, origin, GuestPtr::of(&mut position)))?;
    Ok(position)
}

extern "system" fn query_interface(this: This, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    com::qi(this, iid, out, &[IID_IUNKNOWN, IID_IMFBYTESTREAM], add_ref)
}

extern "system" fn add_ref(this: This) -> u32 {
    field!(this, ByteStream.refs).fetch_add(1).wrapping_add(1)
}

extern "system" fn release(this: This) -> u32 {
    let n = field!(this, ByteStream.refs).fetch_sub(1).wrapping_sub(1);
    if n == 0 {
        stream(this).release();
        drop(HeapBlock::from_raw(this.addr())); // raw-address: a heap block is given back by its number
    }
    n
}

extern "system" fn get_capabilities(this: This, out: GuestPtr<u32>) -> u32 {
    give(out, || {
        // `STGM_READ`, `STGM_WRITE` and `STGM_READWRITE`.
        let access = match stat(this)?.mode & 3 {
            0 => IS_READABLE,
            1 => IS_WRITABLE,
            _ => IS_READABLE | IS_WRITABLE,
        };
        Ok(access | IS_SEEKABLE)
    })
}

extern "system" fn get_length(this: This, out: GuestPtr<u64>) -> u32 {
    give(out, || Ok(stat(this)?.size))
}

extern "system" fn set_length(this: This, length: u64) -> u32 {
    code(check(stream(this).set_size(length)))
}

extern "system" fn get_current_position(this: This, out: GuestPtr<u64>) -> u32 {
    give(out, || move_to(this, 0, stream_seek::CUR))
}

/// Where `position` is in an `IStream`.
fn offset(position: u64) -> Result<i64, u32> {
    i64::try_from(position).map_err(|_| hr::E_INVALIDARG)
}

extern "system" fn set_current_position(this: This, position: u64) -> u32 {
    code(offset(position).and_then(|p| move_to(this, p, stream_seek::SET)).map(|_| ()))
}

extern "system" fn is_end_of_stream(this: This, out: GuestPtr<u32>) -> u32 {
    give(out, || Ok((move_to(this, 0, stream_seek::CUR)? >= stat(this)?.size).into()))
}

/// Read or write `len` bytes at `data`: how many were.
fn transfer(this: This, data: GuestPtr<u8>, len: u32, write: bool) -> Result<u32, u32> {
    if data.is_null() {
        return Err(hr::E_POINTER);
    }
    let (mut done, stream) = (0, stream(this).base());
    let count = GuestPtr::of(&mut done);
    check(if write { stream.write_bytes(data, len, count) } else { stream.read_bytes(data, len, count) })?;
    Ok(done)
}

extern "system" fn read(this: This, data: GuestPtr<u8>, len: u32, out: GuestPtr<u32>) -> u32 {
    give(out, || transfer(this, data, len, false))
}

extern "system" fn write(this: This, data: GuestPtr<u8>, len: u32, out: GuestPtr<u32>) -> u32 {
    give(out, || transfer(this, data, len, true))
}

fn begin(
    this: This,
    data: GuestPtr<u8>,
    len: u32,
    callback: GuestPtr<IMFAsyncCallback>,
    state: GuestPtr<IUnknown>,
    write: bool,
) -> u32 {
    if data.is_null() || callback.is_null() {
        return hr::E_POINTER;
    }
    // A failure of the transfer is the operation's, which `End…` gives.
    let (status, bytes) = match transfer(this, data, len, write) {
        Ok(bytes) => (hr::S_OK, bytes),
        Err(e) => (e, 0),
    };
    asyncres::complete(this.cast(), callback, state, status, bytes)
}

extern "system" fn begin_read(
    this: This,
    data: GuestPtr<u8>,
    len: u32,
    callback: GuestPtr<IMFAsyncCallback>,
    state: GuestPtr<IUnknown>,
) -> u32 {
    begin(this, data, len, callback, state, false)
}

extern "system" fn begin_write(
    this: This,
    data: GuestPtr<u8>,
    len: u32,
    callback: GuestPtr<IMFAsyncCallback>,
    state: GuestPtr<IUnknown>,
) -> u32 {
    begin(this, data, len, callback, state, true)
}

/// `EndRead` and `EndWrite`.
extern "system" fn end_transfer(this: This, result: GuestPtr<IMFAsyncResult>, out: GuestPtr<u32>) -> u32 {
    give(out, || {
        let (status, bytes) = asyncres::outcome(this.cast(), result).ok_or(hr::E_INVALIDARG)?;
        check(status).map(|()| bytes)
    })
}

/// `Seek(MFBYTESTREAM_SEEK_ORIGIN SeekOrigin, LONGLONG llSeekOffset, DWORD
/// dwSeekFlags, QWORD *pqwCurrentPosition)`: from the start (0) or from the
/// current position (1). No read is pending that the flag could cancel. The
/// position may be NULL (inferred).
extern "system" fn seek(this: This, origin: u32, distance: i64, _flags: u32, out: GuestPtr<u64>) -> u32 {
    let origin = match origin {
        0 => stream_seek::SET,
        1 => stream_seek::CUR,
        _ => return hr::E_INVALIDARG,
    };
    code(move_to(this, distance, origin).map(|position| {
        if !out.is_null() {
            out.write(position);
        }
    }))
}

extern "system" fn flush(this: This) -> u32 {
    code(check(stream(this).commit(0)))
}

/// `Close()`: the stream is the program's, which ends with its last reference.
extern "system" fn close(_this: This) -> u32 {
    hr::S_OK
}
