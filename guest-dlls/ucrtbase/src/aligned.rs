//! UCRT-owned aligned allocations. Header: backing, requested size, alignment,
//! offset. Never interpret the public pointer as an ordinary heap block.
use crate::{errno, heap, invalid};
use errno::{EINVAL, ENOMEM};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::Ptr;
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
fn bad_in(st: errno::State) -> u64 {
    invalid::parameter_for(st);
    errno::set_in(st, EINVAL);
    0
}
/// The aligned block in `st`: its errors in `st` and the heap's retry under
/// `st`'s new mode and handler (D154, D888).
fn allocate_in(st: errno::State, size: u64, align: u64, offset: u64) -> u64 {
    let total = match crt::aligned::allocation(size, align, offset) {
        Ok(n) => n,
        Err(crt::aligned::Error::Invalid) => return bad_in(st),
        Err(_) => {
            errno::set_in(st, ENOMEM);
            return 0;
        }
    };
    let b = heap::alloc_in(st, total, false);
    if b == 0 {
        return 0;
    }
    let Some(p) = crt::aligned::address(b, align, offset) else {
        heap::release(b);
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
fn aligned_malloc_in(st: errno::State, size: u64, align: u64) -> u64 {
    allocate_in(st, size, align, 0)
}
twin! {
    /// `void *_aligned_malloc(size_t size, size_t alignment)`
    _aligned_malloc, _o__aligned_malloc => aligned_malloc_in(size: Ptr, align: Ptr) -> u64
}
twin! {
    /// `void *_aligned_offset_malloc(size_t size, size_t alignment, size_t offset)`
    _aligned_offset_malloc, _o__aligned_offset_malloc => allocate_in(size: Ptr, align: Ptr, offset: Ptr) -> u64
}
#[unsafe(no_mangle)]
pub extern "C" fn _aligned_free(p: Ptr) {
    let p = nt_types::wide(p);
    if p != 0 {
        heap::release(field!(header(p), Header.block).read());
    }
}
twin! {
    /// `size_t _aligned_msize(void *p, size_t alignment, size_t offset)`
    _aligned_msize, _o__aligned_msize => aligned_msize_in(p: Ptr, align: Ptr, offset: Ptr) -> u64
}
fn aligned_msize_in(st: errno::State, p: u64, align: u64, offset: u64) -> u64 {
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
fn resize(st: errno::State, p: u64, size: u64, align: u64, offset: u64, zero: bool) -> u64 {
    if !align.is_power_of_two() || (offset != 0 && offset >= size) {
        return bad_in(st);
    }
    if p != 0 && size == 0 {
        _aligned_free(nt_types::narrow(p));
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
    let q = allocate_in(st, size, align, offset);
    if q == 0 {
        return 0;
    }
    ptr::copy(q, p, old.min(size));
    if zero && size > old {
        ptr::fill(q + old, size - old, 0);
    }
    _aligned_free(nt_types::narrow(p));
    q
}
fn aligned_realloc_in(st: errno::State, p: u64, size: u64, align: u64) -> u64 {
    resize(st, p, size, align, 0, false)
}
twin! {
    /// `void *_aligned_realloc(void *memblock, size_t size, size_t alignment)`
    _aligned_realloc, _o__aligned_realloc => aligned_realloc_in(p: Ptr, size: Ptr, align: Ptr) -> u64
}
fn aligned_offset_realloc_in(st: errno::State, p: u64, size: u64, align: u64, offset: u64) -> u64 {
    resize(st, p, size, align, offset, false)
}
twin! {
    /// `void *_aligned_offset_realloc(void *memblock, size_t size, size_t
    /// alignment, size_t offset)`
    _aligned_offset_realloc, _o__aligned_offset_realloc =>
        aligned_offset_realloc_in(p: Ptr, size: Ptr, align: Ptr, offset: Ptr) -> u64
}
fn recalloc(st: errno::State, p: u64, n: u64, size: u64, align: u64, offset: u64) -> u64 {
    let Some(total) = n.checked_mul(size) else {
        errno::set_in(st, ENOMEM);
        return 0;
    };
    resize(st, p, total, align, offset, true)
}
fn aligned_recalloc_in(st: errno::State, p: u64, n: u64, size: u64, align: u64) -> u64 {
    recalloc(st, p, n, size, align, 0)
}
twin! {
    /// `void *_aligned_recalloc(void *memblock, size_t num, size_t size,
    /// size_t alignment)`
    _aligned_recalloc, _o__aligned_recalloc => aligned_recalloc_in(p: Ptr, n: Ptr, size: Ptr, align: Ptr) -> u64
}
twin! {
    /// `void *_aligned_offset_recalloc(void *memblock, size_t num, size_t
    /// size, size_t alignment, size_t offset)`
    _aligned_offset_recalloc, _o__aligned_offset_recalloc =>
        recalloc(p: Ptr, n: Ptr, size: Ptr, align: Ptr, offset: Ptr) -> u64
}
