//! IMFMediaBuffer (MFCreateMemoryBuffer, MFCreateAlignedMemoryBuffer) and
//! IMFSample (MFCreateSample), for mfreadwrite's source reader (D1005).
//!
//! A buffer is system memory on the process heap. A sample is an
//! attribute store ([`crate::attrs`]'s layout, its IMFAttributes methods
//! shared) followed by its time, duration, flags and up to
//! [`MAX_BUFFERS`] buffers.

use core::mem::offset_of;
use core::sync::atomic::{AtomicU64, Ordering};

use mfcore::Guid;
use mfcore::hr;
use mfcore::ids::{IID_IMFATTRIBUTES, IID_IUNKNOWN};

use crate::attrs::{self, Items, Obj};
use crate::com;
use crate::f;
use crate::imports::{GuestMutex, GuestMutexGuard, HeapBlock};
use crate::ptr::{self, GuestPtr};
use guest_common::com::{IMFMediaBuffer, IMFSample, IUnknown};
use guest_common::{field, locked_field};

pub const IID_IMFMEDIABUFFER: Guid =
    mfcore::guid(0x045fa593, 0x8799, 0x42b8, [0xbc, 0x8d, 0x89, 0x68, 0xc6, 0x45, 0x35, 0x07]);
pub const IID_IMFSAMPLE: Guid =
    mfcore::guid(0xc40a00f2, 0xb93a, 0x4d80, [0xae, 0x8c, 0x5a, 0x1c, 0x63, 0x4f, 0x58, 0xe4]);

const E_UNEXPECTED: u32 = 0x8000_FFFF;
const MF_E_NO_SAMPLE_TIMESTAMP: u32 = 0xC00D_36C8;
const MF_E_NO_SAMPLE_DURATION: u32 = 0xC00D_36C9;
const MF_E_BUFFERTOOSMALL: u32 = 0xC00D_36B1;

// ------------------------------------------------------------ buffers

/// A memory buffer: a zeroed process-heap block the program holds. Its
/// fields are set before the program has it, except `refs`, which changes
/// atomically, and `cur`, one word that SetCurrentLength stores.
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
/// (`align` one of the MF_*_BYTE_ALIGNMENT masks); `None` without memory.
pub fn new_buffer(max: u32, align: u32) -> Option<GuestPtr<Buf>> {
    let align = u64::from(align.min(0xFFF));
    // Past an x86 SIZE_T: more than the address space holds.
    if usize::try_from(u64::from(max) + align + 1).is_err() {
        return None;
    }
    let block = HeapBlock::new_zeroed(u64::from(max) + align + 1)?;
    let o = HeapBlock::new_zeroed(size_of::<Buf>() as u64)?;
    let (b, block) = (GuestPtr::<Buf>::new(o.into_raw()), block.into_raw());
    ptr::write_ptr(b.addr(), BUF_VTBL.load(Ordering::Acquire));
    field!(b, Buf.refs).write(1);
    field!(b, Buf.max).write(max);
    field!(b, Buf.block).write(block);
    field!(b, Buf.data).write((block + align) & !align);
    Some(b)
}

/// `HRESULT MFCreateMemoryBuffer(DWORD cbMaxLength, IMFMediaBuffer **ppBuffer)`.
pub fn create_memory_buffer(max: u32, out: GuestPtr<GuestPtr<IMFMediaBuffer>>) -> u32 {
    create_aligned(max, 0, out)
}

/// `HRESULT MFCreateAlignedMemoryBuffer(DWORD cbMaxLength, DWORD
/// cbAligment, IMFMediaBuffer **ppBuffer)`.
pub fn create_aligned(max: u32, align: u32, out: GuestPtr<GuestPtr<IMFMediaBuffer>>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let o = new_buffer(max, align);
    out.write(o.map_or(GuestPtr::null(), GuestPtr::cast));
    if o.is_none() { hr::E_OUTOFMEMORY } else { hr::S_OK }
}

fn is_buffer(o: u64) -> bool {
    o != 0 && ptr::read_ptr(o) == BUF_VTBL.load(Ordering::Acquire)
}

extern "system" fn buf_qi(this: GuestPtr<Buf>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    com::qi(this, iid, out, &[IID_IUNKNOWN, IID_IMFMEDIABUFFER], buf_add_ref)
}

extern "system" fn buf_add_ref(this: GuestPtr<Buf>) -> u32 {
    ptr::fetch_add_u32(field!(this, Buf.refs).addr(), 1).wrapping_add(1)
}

extern "system" fn buf_release(this: GuestPtr<Buf>) -> u32 {
    let n = ptr::fetch_add_u32(field!(this, Buf.refs).addr(), u32::MAX).wrapping_sub(1);
    if n == 0 {
        drop(HeapBlock::from_raw(field!(this, Buf.block).read()));
        drop(HeapBlock::from_raw(this.addr()));
    }
    n
}

extern "system" fn buf_lock(
    this: GuestPtr<Buf>,
    data: GuestPtr<GuestPtr<u8>>,
    max: GuestPtr<u32>,
    cur: GuestPtr<u32>,
) -> u32 {
    if data.is_null() {
        return hr::E_POINTER;
    }
    data.write(GuestPtr::new(field!(this, Buf.data).read()));
    if !max.is_null() {
        max.write(field!(this, Buf.max).read());
    }
    if !cur.is_null() {
        cur.write(field!(this, Buf.cur).read());
    }
    hr::S_OK
}

extern "system" fn buf_unlock(_this: GuestPtr<Buf>) -> u32 {
    hr::S_OK
}

extern "system" fn buf_get_current_length(this: GuestPtr<Buf>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(field!(this, Buf.cur).read());
    hr::S_OK
}

extern "system" fn buf_set_current_length(this: GuestPtr<Buf>, len: u32) -> u32 {
    if len > field!(this, Buf.max).read() {
        return hr::E_INVALIDARG;
    }
    field!(this, Buf.cur).write(len);
    hr::S_OK
}

extern "system" fn buf_get_max_length(this: GuestPtr<Buf>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(field!(this, Buf.max).read());
    hr::S_OK
}

// ------------------------------------------------------------ samples

/// The most buffers a sample holds.
pub const MAX_BUFFERS: usize = 16;

/// What a sample's lock protects: its attributes, as in an [`Obj`], then what
/// a sample adds.
#[repr(C)]
pub struct State {
    pub items: Items,
    pub flags: u32,
    /// Bit 0: a time is set; bit 1: a duration is set.
    pub set: u32,
    pub time: i64,
    pub duration: i64,
    pub count: u64,
    /// The buffers, referenced; NULL past `count`.
    pub buffers: [GuestPtr<IMFMediaBuffer>; MAX_BUFFERS],
    /// Keeps the block's size, from when each buffer took 8 bytes.
    #[cfg(target_arch = "x86")]
    pub _pad: [u32; MAX_BUFFERS],
}

/// A sample: a zeroed process-heap block the program holds. `vtbl` is set
/// before the program has it, `refs` changes atomically, and `state` needs its
/// lock (D1331).
#[repr(C)]
pub struct Sample {
    pub vtbl: u64,
    pub refs: u32,
    pub _pad: u32,
    pub state: GuestMutex<State>,
}

/// The program can see the block's size (D688 rule 3).
const _: () = assert!(size_of::<Sample>() == 224);

/// A sample starts as an [`Obj`] does, with one lock for both, so IMFAttributes'
/// methods work on it.
const _: () = assert!(
    offset_of!(Sample, refs) == offset_of!(Obj, refs)
        && offset_of!(Sample, state) == offset_of!(Obj, items)
        && offset_of!(State, items) == 0
);

fn obj(this: GuestPtr<Sample>) -> GuestPtr<Obj> {
    this.cast()
}

/// A sample's buffers with a reference each, released on drop: calling a
/// buffer, which may be the program's, then needs no lock.
struct Buffers {
    list: [GuestPtr<IMFMediaBuffer>; MAX_BUFFERS],
    count: usize,
}

impl Buffers {
    /// The buffers the sample has now.
    fn of(this: GuestPtr<Sample>) -> Buffers {
        let state = field!(this, Sample.state).lock();
        let held = Buffers::in_state(&state);
        held.iter().for_each(|buffer| buffer.add_ref());
        held
    }

    /// The buffers, taken out of the sample with their references.
    fn take(state: &GuestMutexGuard<State>) -> Buffers {
        let held = Buffers::in_state(state);
        locked_field!(state, State.buffers).write([GuestPtr::null(); MAX_BUFFERS]);
        locked_field!(state, State.count).write(0);
        held
    }

    fn in_state(state: &GuestMutexGuard<State>) -> Buffers {
        let count = locked_field!(state, State.count).read() as usize;
        Buffers { list: locked_field!(state, State.buffers).read(), count: count.min(MAX_BUFFERS) }
    }

    fn iter(&self) -> impl Iterator<Item = GuestPtr<IMFMediaBuffer>> {
        self.list.into_iter().take(self.count)
    }
}

impl Drop for Buffers {
    fn drop(&mut self) {
        self.iter().for_each(|buffer| buffer.release());
    }
}

/// `HRESULT MFCreateSample(IMFSample **ppIMFSample)`.
pub fn create_sample(out: GuestPtr<GuestPtr<IMFSample>>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let o = attrs::create_sized(SAMPLE_VTBL.load(Ordering::Acquire), size_of::<Sample>() as u64);
    out.write(o.map_or(GuestPtr::null(), GuestPtr::cast));
    if o.is_none() { hr::E_OUTOFMEMORY } else { hr::S_OK }
}

extern "system" fn sample_qi(this: GuestPtr<Sample>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    com::qi(obj(this), iid, out, &[IID_IUNKNOWN, IID_IMFATTRIBUTES, IID_IMFSAMPLE], attrs::add_ref)
}

extern "system" fn sample_release(this: GuestPtr<Sample>) -> u32 {
    let n = ptr::fetch_add_u32(field!(this, Sample.refs).addr(), u32::MAX).wrapping_sub(1);
    if n == 0 {
        remove_all_buffers(this);
        attrs::destroy(obj(this));
    }
    n
}

extern "system" fn get_sample_flags(this: GuestPtr<Sample>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let state = field!(this, Sample.state).lock();
    let flags = locked_field!(state, State.flags).read();
    drop(state);
    out.write(flags);
    hr::S_OK
}

extern "system" fn set_sample_flags(this: GuestPtr<Sample>, flags: u32) -> u32 {
    let state = field!(this, Sample.state).lock();
    locked_field!(state, State.flags).write(flags);
    hr::S_OK
}

extern "system" fn get_sample_time(this: GuestPtr<Sample>, out: GuestPtr<i64>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let state = field!(this, Sample.state).lock();
    if locked_field!(state, State.set).read() & 1 == 0 {
        return MF_E_NO_SAMPLE_TIMESTAMP;
    }
    let time = locked_field!(state, State.time).read();
    drop(state);
    out.write(time);
    hr::S_OK
}

extern "system" fn set_sample_time(this: GuestPtr<Sample>, t: i64) -> u32 {
    let state = field!(this, Sample.state).lock();
    locked_field!(state, State.time).write(t);
    let set = locked_field!(state, State.set);
    set.write(set.read() | 1);
    hr::S_OK
}

extern "system" fn get_sample_duration(this: GuestPtr<Sample>, out: GuestPtr<i64>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let state = field!(this, Sample.state).lock();
    if locked_field!(state, State.set).read() & 2 == 0 {
        return MF_E_NO_SAMPLE_DURATION;
    }
    let duration = locked_field!(state, State.duration).read();
    drop(state);
    out.write(duration);
    hr::S_OK
}

extern "system" fn set_sample_duration(this: GuestPtr<Sample>, d: i64) -> u32 {
    let state = field!(this, Sample.state).lock();
    locked_field!(state, State.duration).write(d);
    let set = locked_field!(state, State.set);
    set.write(set.read() | 2);
    hr::S_OK
}

extern "system" fn get_buffer_count(this: GuestPtr<Sample>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let state = field!(this, Sample.state).lock();
    let count = locked_field!(state, State.count).read();
    drop(state);
    out.write(count as u32);
    hr::S_OK
}

extern "system" fn get_buffer_by_index(this: GuestPtr<Sample>, i: u32, out: GuestPtr<GuestPtr<IMFMediaBuffer>>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let state = field!(this, Sample.state).lock();
    if u64::from(i) >= locked_field!(state, State.count).read() {
        return hr::E_INVALIDARG;
    }
    let buffer = locked_field!(state, State.buffers).element(i as usize).read();
    // Under the lock, or another thread could release it first.
    buffer.add_ref();
    drop(state);
    out.write(buffer);
    hr::S_OK
}

extern "system" fn get_total_length(this: GuestPtr<Sample>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let mut total = 0u32;
    for buffer in Buffers::of(this).iter() {
        let mut cur = 0u32;
        buffer.get_current_length(GuestPtr::of(&mut cur));
        total = total.saturating_add(cur);
    }
    out.write(total);
    hr::S_OK
}

/// Copy every buffer's current bytes to `dst` (room for `room`); the bytes.
fn gather(this: GuestPtr<Sample>, dst: GuestPtr<u8>, room: u32) -> Result<u32, u32> {
    let mut at = 0u32;
    for buffer in Buffers::of(this).iter() {
        let (mut data, mut cur) = (GuestPtr::null(), 0u32);
        if buffer.lock(GuestPtr::of(&mut data), GuestPtr::null(), GuestPtr::of(&mut cur)) != hr::S_OK {
            return Err(hr::E_FAIL);
        }
        if at + cur > room {
            buffer.unlock();
            return Err(MF_E_BUFFERTOOSMALL);
        }
        ptr::copy(dst.addr() + u64::from(at), data.addr(), u64::from(cur));
        buffer.unlock();
        at += cur;
    }
    Ok(at)
}

extern "system" fn convert_to_contiguous_buffer(
    this: GuestPtr<Sample>,
    out: GuestPtr<GuestPtr<IMFMediaBuffer>>,
) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    // Held to the end, so that no buffer added meanwhile is lost.
    let state = field!(this, Sample.state).lock();
    match locked_field!(state, State.count).read() {
        0 => return E_UNEXPECTED,
        1 => return get_buffer_by_index(this, 0, out),
        _ => {}
    }
    let mut total = 0u32;
    get_total_length(this, GuestPtr::of(&mut total));
    let Some(b) = new_buffer(total, 0) else { return hr::E_OUTOFMEMORY };
    let data = GuestPtr::new(field!(b, Buf.data).read());
    match gather(this, data, total) {
        Ok(len) => field!(b, Buf.cur).write(len),
        Err(e) => {
            buf_release(b);
            return e;
        }
    }
    let old = Buffers::take(&state);
    locked_field!(state, State.buffers).element(0).write(b.cast());
    locked_field!(state, State.count).write(1);
    buf_add_ref(b);
    drop(state);
    drop(old);
    out.write(b.cast());
    hr::S_OK
}

extern "system" fn add_buffer(this: GuestPtr<Sample>, buffer: GuestPtr<IMFMediaBuffer>) -> u32 {
    if buffer.is_null() {
        return hr::E_POINTER;
    }
    let state = field!(this, Sample.state).lock();
    let n = locked_field!(state, State.count).read() as usize;
    if n == MAX_BUFFERS {
        com::once(16, &[b"mfplat: a sample with more than 16 buffers (D1005)"]);
        return hr::E_OUTOFMEMORY;
    }
    buffer.add_ref();
    locked_field!(state, State.buffers).element(n).write(buffer);
    locked_field!(state, State.count).write(n as u64 + 1);
    hr::S_OK
}

extern "system" fn remove_buffer_by_index(this: GuestPtr<Sample>, i: u32) -> u32 {
    let state = field!(this, Sample.state).lock();
    let n = locked_field!(state, State.count).read() as usize;
    let i = i as usize;
    if i >= n {
        return hr::E_INVALIDARG;
    }
    let buffers = locked_field!(state, State.buffers);
    let removed = buffers.element(i).read();
    for k in i..n - 1 {
        buffers.element(k).write(buffers.element(k + 1).read());
    }
    buffers.element(n - 1).write(GuestPtr::null());
    locked_field!(state, State.count).write(n as u64 - 1);
    drop(state);
    removed.release();
    hr::S_OK
}

extern "system" fn remove_all_buffers(this: GuestPtr<Sample>) -> u32 {
    let state = field!(this, Sample.state).lock();
    let old = Buffers::take(&state);
    drop(state);
    drop(old);
    hr::S_OK
}

extern "system" fn copy_to_buffer(this: GuestPtr<Sample>, dst: GuestPtr<IMFMediaBuffer>) -> u32 {
    if dst.is_null() {
        return hr::E_POINTER;
    }
    let (mut data, mut max) = (GuestPtr::null(), 0u32);
    let r = dst.lock(GuestPtr::of(&mut data), GuestPtr::of(&mut max), GuestPtr::null());
    if r != hr::S_OK {
        return r;
    }
    let got = gather(this, data, max);
    dst.unlock();
    match got {
        Ok(len) => {
            dst.set_current_length(len);
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// Whether `o` is one of our buffers, for the source reader's fast path.
pub fn ours(o: u64) -> bool {
    is_buffer(o)
}
