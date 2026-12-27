//! The heap's functions beyond `malloc` and its kin, and the aligned blocks
//! (D181, D865, D1329). Both runtimes allocate from the process heap (D104,
//! D115), so these read it directly; what fails is told to the calling one.

use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::ProcessHeapEntry;

use crate::errno::{self, ENOMEM};
use crate::imports::{GetLastError, GetProcessHeap, HeapBlock, HeapWalk, RtlSizeHeap, RtlValidateHeap};
use crate::invalid;
use crate::runtime::Runtime;

/// `_msize` in `st`: the block's size; NULL is an invalid parameter and
/// `(size_t)-1`, which is also the answer for what is no block.
pub fn msize_in(st: impl Runtime, block: GuestPtr<u8>) -> usize {
    if block.is_null() {
        return invalid::fail_in(st, usize::MAX);
    }
    RtlSizeHeap(GetProcessHeap(), 0, block)
}

/// `HEAP_REALLOC_IN_PLACE_ONLY`.
const IN_PLACE_ONLY: u32 = 0x10;

/// `_expand` in `st` (D865, Learn "_expand"): the block resized without moving, `HeapReAlloc` with
/// `HEAP_REALLOC_IN_PLACE_ONLY`. The heap shrinks a block in place, and
/// grows it within the room its size class leaves; past that the answer is
/// NULL with `ENOMEM` (Learn: "errno indicates the nature of the failure";
/// `ENOMEM` inferred). A NULL block is an invalid parameter (`EINVAL`); a
/// size above `_HEAP_MAXREQ` is `ENOMEM`. The block is resized in place,
/// so the new handler is never called and its twin (D154, D887) differs
/// only in the `errno` and handler it reports to.
pub fn expand_in(st: impl Runtime, block: GuestPtr<u8>, size: usize) -> GuestPtr<u8> {
    if block.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    let Some(n) = crt::allocation::expand_bytes(size as u64) else {
        errno::set_in(st, ENOMEM);
        return GuestPtr::null();
    };
    // The program's block: resized, never owned here.
    match HeapBlock::borrowed(block.addr(), |b| b.reallocate(IN_PLACE_ONLY, n)) {
        Some((p, true)) => GuestPtr::new(p),
        _ => {
            errno::set_in(st, ENOMEM);
            GuestPtr::null()
        }
    }
}

/// `_HEAPOK`, `_HEAPBADNODE` (`malloc.h`).
pub const HEAPOK: i32 = -2;
const HEAPBADNODE: i32 = -4;

/// `_heapchk` (D892): `_HEAPOK` when the heap's validation
/// (`RtlValidateHeap`, `HeapValidate`'s) passes, else `_HEAPBADNODE`.
/// Learn's `ENOSYS` is for a heap that cannot be validated, which never
/// happens here, so no CRT state is touched.
pub fn heapchk() -> i32 {
    if RtlValidateHeap(GetProcessHeap(), 0, GuestPtr::null()) != 0 { HEAPOK } else { HEAPBADNODE }
}

/// `_HEAPBADBEGIN`, `_HEAPEND`, `_HEAPBADPTR` (`malloc.h`).
const HEAPBADBEGIN: i32 = -3;
const HEAPEND: i32 = -5;
const HEAPBADPTR: i32 = -6;
/// `ERROR_NO_MORE_ITEMS`.
const NO_MORE_ITEMS: u32 = 259;

/// `_HEAPINFO` (`malloc.h`).
#[repr(C)]
pub struct HeapInfo {
    /// `_pentry`: the block, NULL to begin.
    entry: GuestPtr<u8>,
    /// `_size`: its size.
    size: usize,
    /// `_useflag`: `_FREEENTRY` 0 or `_USEDENTRY` 1.
    used: i32,
}

/// `_heapwalk` for `st` (D1271, Learn "_heapwalk"): the block after
/// `entryinfo`'s, `_HEAPOK`; `_HEAPEND` after the last. The walk is `HeapWalk`'s over the CRT's heap, the process heap, its blocks
/// only: a segment and its uncommitted end are no blocks. A used block that
/// is none of the heap's is `_HEAPBADNODE`, a heap that cannot be begun
/// `_HEAPBADBEGIN`, a NULL argument an invalid parameter (`_HEAPBADPTR`).
pub fn heapwalk_in(st: impl Runtime, info: GuestPtr<HeapInfo>) -> i32 {
    if info.is_null() {
        return invalid::fail_in(st, HEAPBADPTR);
    }
    let from = field!(info, HeapInfo.entry).read();
    let mut e = ProcessHeapEntry { data: from.arg(), ..Default::default() };
    if !from.is_null() && field!(info, HeapInfo.used).read() == 1 {
        if RtlValidateHeap(GetProcessHeap(), 0, from) == 0 {
            return HEAPBADNODE;
        }
        e.flags = ProcessHeapEntry::BUSY;
    }
    loop {
        if HeapWalk(GetProcessHeap(), GuestPtr::of(&mut e)) == 0 {
            return match GetLastError() {
                NO_MORE_ITEMS => HEAPEND,
                _ if from.is_null() => HEAPBADBEGIN,
                _ => HEAPBADNODE,
            };
        }
        if e.flags & (ProcessHeapEntry::REGION | ProcessHeapEntry::UNCOMMITTED_RANGE) == 0 {
            field!(info, HeapInfo.entry).write(GuestPtr::new(nt_types::wide(e.data)));
            field!(info, HeapInfo.size).write(e.cb_data as usize);
            field!(info, HeapInfo.used).write(i32::from(e.flags & ProcessHeapEntry::BUSY != 0));
            return HEAPOK;
        }
    }
}

// ------------------------------------------------ aligned blocks

/// The header just before an aligned block's public pointer, in the
/// `crt::aligned::HEADER` bytes the heap block the program's block lies in has
/// for it (D181; reached by address only, D688 rule 1).
#[repr(C)]
struct Header {
    /// The heap block, which `_aligned_free` releases.
    block: GuestPtr<u8>,
    /// The requested size, which `_aligned_msize` returns.
    size: usize,
    align: usize,
    offset: usize,
}
const _: () = assert!(size_of::<Header>() as u64 <= crt::aligned::HEADER);

/// The header of the aligned block at `p`.
fn header(p: GuestPtr<u8>) -> GuestPtr<Header> {
    GuestPtr::new(p.addr() - crt::aligned::HEADER)
}

/// The alignment asked for: 0, no power of 2 to Learn, is as good as 1 to msvcrt
/// (known only from Wine).
fn alignment<R: Runtime>(_: R, align: usize) -> usize {
    if R::LEGACY { align.max(1) } else { align }
}

/// The aligned block in `st`: its errors in `st` and the heap's retry under
/// `st`'s new mode and handler (D154, D888).
pub fn aligned_offset_malloc_in(st: impl Runtime, size: usize, align: usize, offset: usize) -> GuestPtr<u8> {
    let align = alignment(st, align);
    let total = match crt::aligned::allocation(size as u64, align as u64, offset as u64) {
        Ok(n) => n as usize,
        Err(crt::aligned::Error::Invalid) => return invalid::fail_in(st, GuestPtr::null()),
        Err(_) => {
            errno::set_in(st, ENOMEM);
            return GuestPtr::null();
        }
    };
    let block = st.alloc(total, false);
    if block.is_null() {
        return block;
    }
    let Some(p) = crt::aligned::address(block.addr(), align as u64, offset as u64) else {
        st.free(block);
        errno::set_in(st, ENOMEM);
        return GuestPtr::null();
    };
    let p = GuestPtr::new(p);
    let h = header(p);
    field!(h, Header.block).write(block);
    field!(h, Header.size).write(size);
    field!(h, Header.align).write(align);
    field!(h, Header.offset).write(offset);
    p
}

pub fn aligned_malloc_in(st: impl Runtime, size: usize, align: usize) -> GuestPtr<u8> {
    aligned_offset_malloc_in(st, size, align, 0)
}

/// The size of the aligned block `p`; `None` when `align` and `offset` are not
/// those it was made with.
fn size_of_aligned(p: GuestPtr<u8>, align: usize, offset: usize) -> Option<usize> {
    let h = header(p);
    let same = field!(h, Header.align).read() == align && field!(h, Header.offset).read() == offset;
    same.then(|| field!(h, Header.size).read())
}

pub fn aligned_msize_in(st: impl Runtime, p: GuestPtr<u8>, align: usize, offset: usize) -> usize {
    let align = alignment(st, align);
    if p.is_null() || !align.is_power_of_two() {
        return invalid::fail_in(st, usize::MAX);
    }
    match size_of_aligned(p, align, offset) {
        Some(size) => size,
        None => invalid::fail_in(st, usize::MAX),
    }
}

fn resize(st: impl Runtime, p: GuestPtr<u8>, size: usize, align: usize, offset: usize, zero: bool) -> GuestPtr<u8> {
    let align = alignment(st, align);
    if !align.is_power_of_two() || (offset != 0 && offset >= size) {
        return invalid::fail_in(st, GuestPtr::null());
    }
    if !p.is_null() && size == 0 {
        aligned_free(st, p);
        return GuestPtr::null();
    }
    let old = match p.is_null() {
        true => 0,
        false => match size_of_aligned(p, align, offset) {
            Some(old) => old,
            None => return invalid::fail_in(st, GuestPtr::null()),
        },
    };
    let q = aligned_offset_malloc_in(st, size, align, offset);
    if q.is_null() {
        return q;
    }
    ptr::copy(q.addr(), p.addr(), old.min(size) as u64);
    if zero && size > old {
        ptr::fill(q.add(old).addr(), (size - old) as u64, 0);
    }
    aligned_free(st, p);
    q
}

pub fn aligned_realloc_in(st: impl Runtime, p: GuestPtr<u8>, size: usize, align: usize) -> GuestPtr<u8> {
    resize(st, p, size, align, 0, false)
}

pub fn aligned_offset_realloc_in(
    st: impl Runtime,
    p: GuestPtr<u8>,
    size: usize,
    align: usize,
    offset: usize,
) -> GuestPtr<u8> {
    resize(st, p, size, align, offset, false)
}

pub fn aligned_offset_recalloc_in(
    st: impl Runtime,
    p: GuestPtr<u8>,
    n: usize,
    size: usize,
    align: usize,
    offset: usize,
) -> GuestPtr<u8> {
    let Some(total) = n.checked_mul(size) else {
        errno::set_in(st, ENOMEM);
        return GuestPtr::null();
    };
    resize(st, p, total, align, offset, true)
}

pub fn aligned_recalloc_in(st: impl Runtime, p: GuestPtr<u8>, n: usize, size: usize, align: usize) -> GuestPtr<u8> {
    aligned_offset_recalloc_in(st, p, n, size, align, 0)
}

/// `_aligned_free`: the heap block `p` lies in is released; NULL is none.
pub fn aligned_free(st: impl Runtime, p: GuestPtr<u8>) {
    if !p.is_null() {
        st.free(field!(header(p), Header.block).read());
    }
}
