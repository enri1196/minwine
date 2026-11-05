//! UCRT-owned aligned allocations. Header: backing, requested size, alignment,
//! offset. Never interpret the public pointer as an ordinary heap block.
use crate::{errno, heap, invalid};
use errno::{EINVAL, ENOMEM};
use guest_common::ptr;
fn bad() -> u64 {
    invalid::parameter();
    errno::set(EINVAL);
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
    ptr::write_u64(p - 32, b);
    ptr::write_u64(p - 24, size);
    ptr::write_u64(p - 16, align);
    ptr::write_u64(p - 8, offset);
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
        heap::release(ptr::read_u64(p - 32));
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn _aligned_msize(p: u64, align: u64, offset: u64) -> u64 {
    if p == 0 || !align.is_power_of_two() {
        bad();
        return u64::MAX;
    }
    if ptr::read_u64(p - 16) != align || ptr::read_u64(p - 8) != offset {
        bad();
        return u64::MAX;
    }
    ptr::read_u64(p - 24)
}
fn resize(p: u64, size: u64, align: u64, offset: u64, zero: bool) -> u64 {
    if !align.is_power_of_two() || (offset != 0 && offset >= size) {
        return bad();
    }
    if p != 0 && size == 0 {
        _aligned_free(p);
        return 0;
    }
    if p != 0 && (ptr::read_u64(p - 16) != align || ptr::read_u64(p - 8) != offset) {
        return bad();
    }
    let old = if p == 0 { 0 } else { ptr::read_u64(p - 24) };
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
