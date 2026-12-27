//! UCRT-owned aligned allocations: the exports over `crt_text::memory`
//! (D181, D1329).
use crate::errno::State;
use crt_text::memory::{
    aligned_free, aligned_malloc_in, aligned_msize_in, aligned_offset_malloc_in, aligned_offset_realloc_in,
    aligned_offset_recalloc_in, aligned_realloc_in, aligned_recalloc_in,
};
use guest_common::ptr::GuestPtr;

twin! {
    /// `void *_aligned_malloc(size_t size, size_t alignment)`
    _aligned_malloc, _o__aligned_malloc => aligned_malloc_in(size: usize, align: usize) -> GuestPtr<u8>
}
twin! {
    /// `void *_aligned_offset_malloc(size_t size, size_t alignment, size_t offset)`
    _aligned_offset_malloc, _o__aligned_offset_malloc => aligned_offset_malloc_in(size: usize, align: usize, offset: usize) -> GuestPtr<u8>
}
#[unsafe(no_mangle)]
pub extern "C" fn _aligned_free(p: GuestPtr<u8>) {
    aligned_free(State::App, p);
}
twin! {
    /// `size_t _aligned_msize(void *p, size_t alignment, size_t offset)`
    _aligned_msize, _o__aligned_msize => aligned_msize_in(p: GuestPtr<u8>, align: usize, offset: usize) -> usize
}
twin! {
    /// `void *_aligned_realloc(void *memblock, size_t size, size_t alignment)`
    _aligned_realloc, _o__aligned_realloc => aligned_realloc_in(p: GuestPtr<u8>, size: usize, align: usize) -> GuestPtr<u8>
}
twin! {
    /// `void *_aligned_offset_realloc(void *memblock, size_t size, size_t
    /// alignment, size_t offset)`
    _aligned_offset_realloc, _o__aligned_offset_realloc =>
        aligned_offset_realloc_in(p: GuestPtr<u8>, size: usize, align: usize, offset: usize) -> GuestPtr<u8>
}
twin! {
    /// `void *_aligned_recalloc(void *memblock, size_t num, size_t size,
    /// size_t alignment)`
    _aligned_recalloc, _o__aligned_recalloc => aligned_recalloc_in(p: GuestPtr<u8>, n: usize, size: usize, align: usize) -> GuestPtr<u8>
}
twin! {
    /// `void *_aligned_offset_recalloc(void *memblock, size_t num, size_t
    /// size, size_t alignment, size_t offset)`
    _aligned_offset_recalloc, _o__aligned_offset_recalloc =>
        aligned_offset_recalloc_in(p: GuestPtr<u8>, n: usize, size: usize, align: usize, offset: usize) -> GuestPtr<u8>
}
