//! UCRT-owned aligned allocations. Header: backing, requested size, alignment,
//! offset. Never interpret the public pointer as an ordinary heap block.
use crate::{errno, heap, invalid};
use errno::{EINVAL, ENOMEM};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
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
fn bad() -> u64 {
    bad_in(errno::State::App)
}
/// [`bad`] in `st` (D154).
fn bad_in(st: errno::State) -> u64 {
    invalid::parameter_for(st);
    errno::set_in(st, EINVAL);
    0
}
fn allocate(size: u64, align: u64, offset: u64) -> u64 {
    let total = match crt::aligned::allocation(size, align, offset) {
        Ok(n) => n,
        Err(crt::aligned::Error::Invalid) => return bad(),
        Err(_) => {
            errno::set(ENOMEM);
            return 0;
        }
    };
    let b = heap::alloc(total, false);
    if b == 0 {
        return 0;
    }
    let Some(p) = crt::aligned::address(b, align, offset) else {
        heap::release(b);
        errno::set(ENOMEM);
        return 0;
    };
    let h = header(p);
    field!(h, Header.block).write(b);
    field!(h, Header.size).write(size);
    field!(h, Header.align).write(align);
    field!(h, Header.offset).write(offset);
    p
}
#[unsafe(no_mangle)]
pub extern "C" fn _aligned_malloc(size: u64, align: u64) -> u64 {
    allocate(size, align, 0)
}
#[unsafe(no_mangle)]
pub extern "C" fn _aligned_offset_malloc(size: u64, align: u64, offset: u64) -> u64 {
    allocate(size, align, offset)
}
#[unsafe(no_mangle)]
pub extern "C" fn _aligned_free(p: u64) {
    if p != 0 {
        heap::release(field!(header(p), Header.block).read());
    }
}
twin! {
    /// `size_t _aligned_msize(void *p, size_t alignment, size_t offset)`
    _aligned_msize, _o__aligned_msize => aligned_msize_in(p: u64, align: u64, offset: u64) -> u64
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
fn resize(p: u64, size: u64, align: u64, offset: u64, zero: bool) -> u64 {
    if !align.is_power_of_two() || (offset != 0 && offset >= size) {
        return bad();
    }
    if p != 0 && size == 0 {
        _aligned_free(p);
        return 0;
    }
    let old = if p == 0 {
        0
    } else {
        let h = header(p);
        if field!(h, Header.align).read() != align || field!(h, Header.offset).read() != offset {
            return bad();
        }
        field!(h, Header.size).read()
    };
    let q = allocate(size, align, offset);
    if q == 0 {
        return 0;
    }
    ptr::copy(q, p, old.min(size));
    if zero && size > old {
        ptr::fill(q + old, size - old, 0);
    }
    _aligned_free(p);
    q
}
#[unsafe(no_mangle)]
pub extern "C" fn _aligned_realloc(p: u64, size: u64, align: u64) -> u64 {
    resize(p, size, align, 0, false)
}
#[unsafe(no_mangle)]
pub extern "C" fn _aligned_offset_realloc(p: u64, size: u64, align: u64, offset: u64) -> u64 {
    resize(p, size, align, offset, false)
}
fn recalloc(p: u64, n: u64, size: u64, align: u64, offset: u64) -> u64 {
    let Some(total) = n.checked_mul(size) else {
        errno::set(ENOMEM);
        return 0;
    };
    resize(p, total, align, offset, true)
}
#[unsafe(no_mangle)]
pub extern "C" fn _aligned_recalloc(p: u64, n: u64, size: u64, align: u64) -> u64 {
    recalloc(p, n, size, align, 0)
}
#[unsafe(no_mangle)]
pub extern "C" fn _aligned_offset_recalloc(p: u64, n: u64, size: u64, align: u64, offset: u64) -> u64 {
    recalloc(p, n, size, align, offset)
}
