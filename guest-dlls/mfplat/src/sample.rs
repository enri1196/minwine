//! IMFMediaBuffer (MFCreateMemoryBuffer, MFCreateAlignedMemoryBuffer) and
//! IMFSample (MFCreateSample), for mfreadwrite's source reader (D1005).
//!
//! A buffer is system memory on the process heap. A sample is an
//! attribute store ([`crate::attrs`]'s layout, its IMFAttributes methods
//! shared) followed by its time, duration, flags and up to
//! [`MAX_BUFFERS`] buffers.

use core::sync::atomic::{AtomicU64, Ordering};

use mfcore::Guid;
use mfcore::hr;
use mfcore::ids::{IID_IMFATTRIBUTES, IID_IUNKNOWN};

use crate::attrs::{self, Obj};
use crate::com;
use crate::f;
use crate::imports::HeapBlock;
use crate::ptr;
use crate::ptr::GuestPtr;
use guest_common::field;
use nt_types::narrow;

pub const IID_IMFMEDIABUFFER: Guid =
    mfcore::guid(0x045fa593, 0x8799, 0x42b8, [0xbc, 0x8d, 0x89, 0x68, 0xc6, 0x45, 0x35, 0x07]);
pub const IID_IMFSAMPLE: Guid =
    mfcore::guid(0xc40a00f2, 0xb93a, 0x4d80, [0xae, 0x8c, 0x5a, 0x1c, 0x63, 0x4f, 0x58, 0xe4]);

const E_UNEXPECTED: u32 = 0x8000_FFFF;
const MF_E_NO_SAMPLE_TIMESTAMP: u32 = 0xC00D_36C8;
const MF_E_NO_SAMPLE_DURATION: u32 = 0xC00D_36C9;
const MF_E_BUFFERTOOSMALL: u32 = 0xC00D_36B1;

// ------------------------------------------------------------ buffers

/// A memory buffer: a zeroed process-heap block the program holds.
#[repr(C)]
pub struct Buf {
    pub vtbl: u64,
    pub refs: u32,
    pub cur: u32,
    pub max: u32,
    pub _pad: u32,
    /// The data's first byte (aligned), and the block holding it.
    pub data: u64,
    pub block: u64,
}

fn buf_at(o: u64) -> GuestPtr<Buf> {
    GuestPtr::new(o)
}

static BUF_VTBL: AtomicU64 = AtomicU64::new(0);
static SAMPLE_VTBL: AtomicU64 = AtomicU64::new(0);

pub fn init() -> bool {
    let b = com::vtable(&[
        f!(buf_qi),
        f!(buf_add_ref),
        f!(buf_release),
        f!(buf_lock),
        f!(buf_unlock),
        f!(buf_get_current_length),
        f!(buf_set_current_length),
        f!(buf_get_max_length),
    ]);
    BUF_VTBL.store(b, Ordering::Release);
    let a = attrs::attribute_methods();
    let mut t = [0u64; 47];
    t[..33].copy_from_slice(&a);
    t[0] = f!(sample_qi);
    t[2] = f!(sample_release);
    t[33..].copy_from_slice(&[
        f!(get_sample_flags),
        f!(set_sample_flags),
        f!(get_sample_time),
        f!(set_sample_time),
        f!(get_sample_duration),
        f!(set_sample_duration),
        f!(get_buffer_count),
        f!(get_buffer_by_index),
        f!(convert_to_contiguous_buffer),
        f!(add_buffer),
        f!(remove_buffer_by_index),
        f!(remove_all_buffers),
        f!(get_total_length),
        f!(copy_to_buffer),
    ]);
    SAMPLE_VTBL.store(com::vtable(&t), Ordering::Release);
    b != 0 && SAMPLE_VTBL.load(Ordering::Acquire) != 0
}

/// A new buffer of `max` bytes whose data is aligned to `align + 1`
/// (`align` one of the MF_*_BYTE_ALIGNMENT masks); 0 without memory.
pub fn new_buffer(max: u32, align: u32) -> u64 {
    let align = u64::from(align.min(0xFFF));
    // Past an x86 SIZE_T: more than the address space holds.
    if usize::try_from(u64::from(max) + align + 1).is_err() {
        return 0;
    }
    let Some(block) = HeapBlock::new_zeroed(u64::from(max) + align + 1) else { return 0 };
    let Some(o) = HeapBlock::new_zeroed(size_of::<Buf>() as u64) else { return 0 };
    let (o, block) = (o.into_raw(), block.into_raw());
    ptr::write_ptr(o, BUF_VTBL.load(Ordering::Acquire));
    let b = buf_at(o);
    field!(b, Buf.refs).write(1);
    field!(b, Buf.max).write(max);
    field!(b, Buf.block).write(block);
    field!(b, Buf.data).write((block + align) & !align);
    o
}

/// `HRESULT MFCreateMemoryBuffer(DWORD cbMaxLength, IMFMediaBuffer **ppBuffer)`.
pub fn create_memory_buffer(max: u32, out: u64) -> u32 {
    create_aligned(max, 0, out)
}

/// `HRESULT MFCreateAlignedMemoryBuffer(DWORD cbMaxLength, DWORD
/// cbAligment, IMFMediaBuffer **ppBuffer)`.
pub fn create_aligned(max: u32, align: u32, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    let o = new_buffer(max, align);
    ptr::write_ptr(out, o);
    if o == 0 { hr::E_OUTOFMEMORY } else { hr::S_OK }
}

fn is_buffer(o: u64) -> bool {
    o != 0 && ptr::read_ptr(o) == BUF_VTBL.load(Ordering::Acquire)
}

extern "system" fn buf_qi(this: nt_types::Ptr, iid: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, iid, out) = (nt_types::wide(this), nt_types::wide(iid), nt_types::wide(out));
    com::qi(this, iid, out, &[IID_IUNKNOWN, IID_IMFMEDIABUFFER], buf_add_ref)
}

extern "system" fn buf_add_ref(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    ptr::fetch_add_u32(field!(buf_at(this), Buf.refs).addr(), 1).wrapping_add(1)
}

extern "system" fn buf_release(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    let n = ptr::fetch_add_u32(field!(buf_at(this), Buf.refs).addr(), u32::MAX).wrapping_sub(1);
    if n == 0 {
        drop(HeapBlock::from_raw(field!(buf_at(this), Buf.block).read()));
        drop(HeapBlock::from_raw(this));
    }
    n
}

extern "system" fn buf_lock(this: nt_types::Ptr, data: nt_types::Ptr, max: nt_types::Ptr, cur: nt_types::Ptr) -> u32 {
    let (this, data, max, cur) = (nt_types::wide(this), nt_types::wide(data), nt_types::wide(max), nt_types::wide(cur));
    if data == 0 {
        return hr::E_POINTER;
    }
    let b = buf_at(this);
    ptr::write_ptr(data, field!(b, Buf.data).read());
    if max != 0 {
        ptr::write_u32(max, field!(b, Buf.max).read());
    }
    if cur != 0 {
        ptr::write_u32(cur, field!(b, Buf.cur).read());
    }
    hr::S_OK
}

extern "system" fn buf_unlock(_this: nt_types::Ptr) -> u32 {
    hr::S_OK
}

extern "system" fn buf_get_current_length(this: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    ptr::write_u32(out, field!(buf_at(this), Buf.cur).read());
    hr::S_OK
}

extern "system" fn buf_set_current_length(this: nt_types::Ptr, len: u32) -> u32 {
    let this = nt_types::wide(this);
    let b = buf_at(this);
    if len > field!(b, Buf.max).read() {
        return hr::E_INVALIDARG;
    }
    field!(b, Buf.cur).write(len);
    hr::S_OK
}

extern "system" fn buf_get_max_length(this: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    ptr::write_u32(out, field!(buf_at(this), Buf.max).read());
    hr::S_OK
}

/// The data and current length of `buffer`, ours or the program's.
fn lock(buffer: u64) -> Option<(u64, u32)> {
    let (mut data, mut cur) = (0u64, 0u32);
    let r = ptr::call4(com::method(buffer, 3), buffer, ptr::addr_of(&mut data), 0, ptr::addr_of(&mut cur)) as u32;
    (r == hr::S_OK).then_some((data, cur))
}

fn unlock(buffer: u64) {
    ptr::call1(com::method(buffer, 4), buffer);
}

// ------------------------------------------------------------ samples

/// The most buffers a sample holds.
pub const MAX_BUFFERS: usize = 16;

#[repr(C)]
pub struct Sample {
    pub obj: Obj,
    pub flags: u32,
    /// Bit 0: a time is set; bit 1: a duration is set.
    pub set: u32,
    pub time: i64,
    pub duration: i64,
    pub count: u64,
    pub buffers: [u64; MAX_BUFFERS],
}

fn at(o: u64) -> GuestPtr<Sample> {
    GuestPtr::new(o)
}

/// `HRESULT MFCreateSample(IMFSample **ppIMFSample)`.
pub fn create_sample(out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    let o = attrs::create_sized(SAMPLE_VTBL.load(Ordering::Acquire), size_of::<Sample>() as u64);
    ptr::write_ptr(out, o);
    if o == 0 { hr::E_OUTOFMEMORY } else { hr::S_OK }
}

extern "system" fn sample_qi(this: nt_types::Ptr, iid: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, iid, out) = (nt_types::wide(this), nt_types::wide(iid), nt_types::wide(out));
    com::qi(this, iid, out, &[IID_IUNKNOWN, IID_IMFATTRIBUTES, IID_IMFSAMPLE], attrs::add_ref)
}

extern "system" fn sample_release(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    let n = ptr::fetch_add_u32(field!(GuestPtr::<Obj>::new(this), Obj.refs).addr(), u32::MAX).wrapping_sub(1);
    if n == 0 {
        remove_all_buffers(narrow(this));
        attrs::destroy(this);
    }
    n
}

extern "system" fn get_sample_flags(this: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    ptr::write_u32(out, field!(at(this), Sample.flags).read());
    hr::S_OK
}

extern "system" fn set_sample_flags(this: nt_types::Ptr, flags: u32) -> u32 {
    let this = nt_types::wide(this);
    field!(at(this), Sample.flags).write(flags);
    hr::S_OK
}

extern "system" fn get_sample_time(this: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    if field!(at(this), Sample.set).read() & 1 == 0 {
        return MF_E_NO_SAMPLE_TIMESTAMP;
    }
    ptr::write_u64(out, field!(at(this), Sample.time).read() as u64);
    hr::S_OK
}

extern "system" fn set_sample_time(this: nt_types::Ptr, t: i64) -> u32 {
    let this = nt_types::wide(this);
    field!(at(this), Sample.time).write(t);
    field!(at(this), Sample.set).write(field!(at(this), Sample.set).read() | 1);
    hr::S_OK
}

extern "system" fn get_sample_duration(this: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    if field!(at(this), Sample.set).read() & 2 == 0 {
        return MF_E_NO_SAMPLE_DURATION;
    }
    ptr::write_u64(out, field!(at(this), Sample.duration).read() as u64);
    hr::S_OK
}

extern "system" fn set_sample_duration(this: nt_types::Ptr, d: i64) -> u32 {
    let this = nt_types::wide(this);
    field!(at(this), Sample.duration).write(d);
    field!(at(this), Sample.set).write(field!(at(this), Sample.set).read() | 2);
    hr::S_OK
}

extern "system" fn get_buffer_count(this: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    ptr::write_u32(out, field!(at(this), Sample.count).read() as u32);
    hr::S_OK
}

fn buffer(this: u64, i: usize) -> u64 {
    GuestPtr::<u64>::new(field!(at(this), Sample.buffers).addr()).add(i).read()
}

fn set_buffer(this: u64, i: usize, b: u64) {
    GuestPtr::<u64>::new(field!(at(this), Sample.buffers).addr()).add(i).write(b);
}

extern "system" fn get_buffer_by_index(this: nt_types::Ptr, i: u32, out: nt_types::Ptr) -> u32 {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    if u64::from(i) >= field!(at(this), Sample.count).read() {
        return hr::E_INVALIDARG;
    }
    let b = buffer(this, i as usize);
    com::add_ref(b);
    ptr::write_ptr(out, b);
    hr::S_OK
}

extern "system" fn get_total_length(this: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    let mut total = 0u32;
    for i in 0..field!(at(this), Sample.count).read() as usize {
        let b = buffer(this, i);
        let mut cur = 0u32;
        ptr::call2(com::method(b, 5), b, ptr::addr_of(&mut cur));
        total = total.saturating_add(cur);
    }
    ptr::write_u32(out, total);
    hr::S_OK
}

/// Copy every buffer's current bytes to `dst` (room for `room`); the bytes.
fn gather(this: u64, dst: u64, room: u32) -> Result<u32, u32> {
    let mut at_ = 0u32;
    for i in 0..field!(at(this), Sample.count).read() as usize {
        let b = buffer(this, i);
        let Some((data, cur)) = lock(b) else { return Err(hr::E_FAIL) };
        if at_ + cur > room {
            unlock(b);
            return Err(MF_E_BUFFERTOOSMALL);
        }
        ptr::copy(dst + u64::from(at_), data, u64::from(cur));
        unlock(b);
        at_ += cur;
    }
    Ok(at_)
}

extern "system" fn convert_to_contiguous_buffer(this: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    let n = field!(at(this), Sample.count).read();
    if n == 0 {
        return E_UNEXPECTED;
    }
    if n == 1 {
        return get_buffer_by_index(narrow(this), 0, narrow(out));
    }
    let mut total = 0u32;
    get_total_length(narrow(this), narrow(ptr::addr_of(&mut total)));
    let b = new_buffer(total, 0);
    if b == 0 {
        return hr::E_OUTOFMEMORY;
    }
    let data = field!(buf_at(b), Buf.data).read();
    match gather(this, data, total) {
        Ok(len) => field!(buf_at(b), Buf.cur).write(len),
        Err(e) => {
            buf_release(narrow(b));
            return e;
        }
    }
    remove_all_buffers(narrow(this));
    set_buffer(this, 0, b);
    field!(at(this), Sample.count).write(1);
    buf_add_ref(narrow(b));
    ptr::write_ptr(out, b);
    hr::S_OK
}

extern "system" fn add_buffer(this: nt_types::Ptr, b: nt_types::Ptr) -> u32 {
    let (this, b) = (nt_types::wide(this), nt_types::wide(b));
    if b == 0 {
        return hr::E_POINTER;
    }
    let n = field!(at(this), Sample.count).read() as usize;
    if n == MAX_BUFFERS {
        com::once(16, &[b"mfplat: a sample with more than 16 buffers (D1005)"]);
        return hr::E_OUTOFMEMORY;
    }
    com::add_ref(b);
    set_buffer(this, n, b);
    field!(at(this), Sample.count).write(n as u64 + 1);
    hr::S_OK
}

extern "system" fn remove_buffer_by_index(this: nt_types::Ptr, i: u32) -> u32 {
    let this = nt_types::wide(this);
    let n = field!(at(this), Sample.count).read() as usize;
    let i = i as usize;
    if i >= n {
        return hr::E_INVALIDARG;
    }
    com::release(buffer(this, i));
    for k in i..n - 1 {
        set_buffer(this, k, buffer(this, k + 1));
    }
    set_buffer(this, n - 1, 0);
    field!(at(this), Sample.count).write(n as u64 - 1);
    hr::S_OK
}

extern "system" fn remove_all_buffers(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    let n = field!(at(this), Sample.count).read() as usize;
    for i in 0..n {
        com::release(buffer(this, i));
        set_buffer(this, i, 0);
    }
    field!(at(this), Sample.count).write(0);
    hr::S_OK
}

extern "system" fn copy_to_buffer(this: nt_types::Ptr, dst: nt_types::Ptr) -> u32 {
    let (this, dst) = (nt_types::wide(this), nt_types::wide(dst));
    if dst == 0 {
        return hr::E_POINTER;
    }
    let (mut data, mut max) = (0u64, 0u32);
    let r = ptr::call4(com::method(dst, 3), dst, ptr::addr_of(&mut data), ptr::addr_of(&mut max), 0) as u32;
    if r != hr::S_OK {
        return r;
    }
    let got = gather(this, data, max);
    unlock(dst);
    match got {
        Ok(len) => {
            ptr::call2(com::method(dst, 6), dst, u64::from(len));
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// Whether `o` is one of our buffers, for the source reader's fast path.
pub fn ours(o: u64) -> bool {
    is_buffer(o)
}
