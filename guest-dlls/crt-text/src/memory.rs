//! The heap's functions beyond `malloc` and its kin, and the aligned blocks
//! (D181, D865, D1329). Both runtimes allocate from the process heap (D104,
//! D115), so these read it directly; what fails is told to the calling one.

use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::Ptr;
use nt_types::abi::ProcessHeapEntry;

use crate::errno::{self, EINVAL, ENOMEM};
use crate::imports::{GetLastError, GetProcessHeap, HeapBlock, HeapWalk, RtlSizeHeap, RtlValidateHeap};
use crate::invalid;
use crate::runtime::Runtime;

/// `_msize` in `st`: the block's size; NULL is an invalid parameter and
/// `(size_t)-1`, which is also the answer for what is no block.
pub fn msize_in(st: impl Runtime, block: u64) -> u64 {
    if block == 0 {
        invalid::parameter_for(st);
        errno::set_in(st, EINVAL);
        return u64::MAX;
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
pub fn expand_in(st: impl Runtime, block: u64, size: u64) -> u64 {
    if block == 0 {
        return invalid::fail_in(st, 0);
    }
    let Some(n) = crt::allocation::expand_bytes(size) else {
        errno::set_in(st, ENOMEM);
        return 0;
    };
    // The program's block: resized, never owned here.
    match HeapBlock::borrowed(block, |b| b.reallocate(IN_PLACE_ONLY, n)) {
        Some((p, true)) => p,
        _ => {
            errno::set_in(st, ENOMEM);
            0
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
    if RtlValidateHeap(GetProcessHeap(), 0, 0) != 0 { HEAPOK } else { HEAPBADNODE }
}

/// `_HEAPBADBEGIN`, `_HEAPEND`, `_HEAPBADPTR` (`malloc.h`).
const HEAPBADBEGIN: i32 = -3;
const HEAPEND: i32 = -5;
const HEAPBADPTR: i32 = -6;
/// `ERROR_NO_MORE_ITEMS`.
const NO_MORE_ITEMS: u32 = 259;

/// `_HEAPINFO` (`malloc.h`).
#[repr(C)]
struct HeapInfo {
    /// `_pentry`: the block, NULL to begin.
    entry: Ptr,
    /// `_size`: its size.
    size: Ptr,
    /// `_useflag`: `_FREEENTRY` 0 or `_USEDENTRY` 1.
    used: i32,
}

/// `_heapwalk` for `st` (D1271, Learn "_heapwalk"): the block after
/// `entryinfo`'s, `_HEAPOK`; `_HEAPEND` after the last. The walk is `HeapWalk`'s over the CRT's heap, the process heap, its blocks
/// only: a segment and its uncommitted end are no blocks. A used block that
/// is none of the heap's is `_HEAPBADNODE`, a heap that cannot be begun
/// `_HEAPBADBEGIN`, a NULL argument an invalid parameter (`_HEAPBADPTR`).
pub fn heapwalk_in(st: impl Runtime, info: u64) -> i32 {
    let info = GuestPtr::<HeapInfo>::new(info);
    if info.is_null() {
        return invalid::fail_in(st, HEAPBADPTR);
    }
    let from = field!(info, HeapInfo.entry).read();
    let mut e = ProcessHeapEntry { data: from, ..Default::default() };
    if from != 0 && field!(info, HeapInfo.used).read() == 1 {
        if RtlValidateHeap(GetProcessHeap(), 0, nt_types::wide(from)) == 0 {
            return HEAPBADNODE;
        }
        e.flags = ProcessHeapEntry::BUSY;
    }
    loop {
        if HeapWalk(GetProcessHeap(), ptr::addr_of(&mut e)) == 0 {
            return match GetLastError() {
                NO_MORE_ITEMS => HEAPEND,
                _ if from == 0 => HEAPBADBEGIN,
                _ => HEAPBADNODE,
            };
        }
        if e.flags & (ProcessHeapEntry::REGION | ProcessHeapEntry::UNCOMMITTED_RANGE) == 0 {
            field!(info, HeapInfo.entry).write(e.data);
            field!(info, HeapInfo.size).write(e.cb_data as Ptr);
            field!(info, HeapInfo.used).write(i32::from(e.flags & ProcessHeapEntry::BUSY != 0));
            return HEAPOK;
        }
    }
}

// ------------------------------------------------ aligned blocks

nt_types::abi_struct! {
    // Today's offsets before the public pointer (the former `p - 32` to
    // `p - 8`), `crt::aligned::HEADER` bytes (D181).
    #[layout(size = 32, no_padding)]
    /// The header just before an aligned block's public pointer, inside
    /// the heap block the program's block lies in (reached by address only,
    /// D688 rule 1).
    #[repr(C)]
    struct Header {
        /// The heap block, which `_aligned_free` releases.
        block: u64 = 0,
        /// The requested size, which `_aligned_msize` returns.
        size: u64 = 8,
        align: u64 = 16,
        offset: u64 = 24,
    }
}
const _: () = assert!(size_of::<Header>() as u64 == crt::aligned::HEADER);

/// The header of the aligned block at `p`.
fn header(p: u64) -> GuestPtr<Header> {
    GuestPtr::new(p - crt::aligned::HEADER)
}

/// An invalid parameter in `st` (D154): its handler, `EINVAL`, NULL.
fn bad_in(st: impl Runtime) -> u64 {
    invalid::parameter_for(st);
    errno::set_in(st, EINVAL);
    0
}

/// The alignment asked for: 0, no power of 2 to Learn, is as good as 1 to msvcrt
/// (known only from Wine).
fn alignment<R: Runtime>(_: R, align: u64) -> u64 {
    if R::LEGACY { align.max(1) } else { align }
}

/// The aligned block in `st`: its errors in `st` and the heap's retry under
/// `st`'s new mode and handler (D154, D888).
pub fn aligned_offset_malloc_in(st: impl Runtime, size: u64, align: u64, offset: u64) -> u64 {
    let align = alignment(st, align);
    let total = match crt::aligned::allocation(size, align, offset) {
        Ok(n) => n,
        Err(crt::aligned::Error::Invalid) => return bad_in(st),
        Err(_) => {
            errno::set_in(st, ENOMEM);
            return 0;
        }
    };
    let b = st.alloc(total, false);
    if b == 0 {
        return 0;
    }
    let Some(p) = crt::aligned::address(b, align, offset) else {
        st.release(b);
        errno::set_in(st, ENOMEM);
        return 0;
    };
    let h = header(p);
    field!(h, Header.block).write(b);
    field!(h, Header.size).write(size);
    field!(h, Header.align).write(align);
    field!(h, Header.offset).write(offset);
    p
}

pub fn aligned_malloc_in(st: impl Runtime, size: u64, align: u64) -> u64 {
    aligned_offset_malloc_in(st, size, align, 0)
}

pub fn aligned_msize_in(st: impl Runtime, p: u64, align: u64, offset: u64) -> u64 {
    let align = alignment(st, align);
    if p == 0 || !align.is_power_of_two() {
        bad_in(st);
        return u64::MAX;
    }
    let h = header(p);
    if field!(h, Header.align).read() != align || field!(h, Header.offset).read() != offset {
        bad_in(st);
        return u64::MAX;
    }
    field!(h, Header.size).read()
}

fn resize(st: impl Runtime, p: u64, size: u64, align: u64, offset: u64, zero: bool) -> u64 {
    let align = alignment(st, align);
    if !align.is_power_of_two() || (offset != 0 && offset >= size) {
        return bad_in(st);
    }
    if p != 0 && size == 0 {
        aligned_free(st, p);
        return 0;
    }
    let old = if p == 0 {
        0
    } else {
        let h = header(p);
        if field!(h, Header.align).read() != align || field!(h, Header.offset).read() != offset {
            return bad_in(st);
        }
        field!(h, Header.size).read()
    };
    let q = aligned_offset_malloc_in(st, size, align, offset);
    if q == 0 {
        return 0;
    }
    ptr::copy(q, p, old.min(size));
    if zero && size > old {
        ptr::fill(q + old, size - old, 0);
    }
    aligned_free(st, p);
    q
}

pub fn aligned_realloc_in(st: impl Runtime, p: u64, size: u64, align: u64) -> u64 {
    resize(st, p, size, align, 0, false)
}

pub fn aligned_offset_realloc_in(st: impl Runtime, p: u64, size: u64, align: u64, offset: u64) -> u64 {
    resize(st, p, size, align, offset, false)
}

pub fn aligned_offset_recalloc_in(st: impl Runtime, p: u64, n: u64, size: u64, align: u64, offset: u64) -> u64 {
    let Some(total) = n.checked_mul(size) else {
        errno::set_in(st, ENOMEM);
        return 0;
    };
    resize(st, p, total, align, offset, true)
}

pub fn aligned_recalloc_in(st: impl Runtime, p: u64, n: u64, size: u64, align: u64) -> u64 {
    aligned_offset_recalloc_in(st, p, n, size, align, 0)
}

/// `_aligned_free`: the heap block `p` lies in is released; NULL is none.
pub fn aligned_free(st: impl Runtime, p: u64) {
    if p != 0 {
        st.release(field!(header(p), Header.block).read());
    }
}
