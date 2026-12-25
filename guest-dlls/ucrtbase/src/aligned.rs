//! UCRT-owned aligned allocations: the exports over `crt_text::memory`
//! (D181, D1329).
use crate::errno::State;
use crt_text::memory::{
    aligned_free, aligned_malloc_in, aligned_msize_in, aligned_offset_malloc_in, aligned_offset_realloc_in,
    aligned_offset_recalloc_in, aligned_realloc_in, aligned_recalloc_in,
};
use nt_types::Ptr;

twin! {
    /// `void *_aligned_malloc(size_t size, size_t alignment)`
    _aligned_malloc, _o__aligned_malloc => aligned_malloc_in(size: Ptr, align: Ptr) -> u64
}
twin! {
    /// `void *_aligned_offset_malloc(size_t size, size_t alignment, size_t offset)`
    _aligned_offset_malloc, _o__aligned_offset_malloc => aligned_offset_malloc_in(size: Ptr, align: Ptr, offset: Ptr) -> u64
}
#[unsafe(no_mangle)]
pub extern "C" fn _aligned_free(p: Ptr) {
    aligned_free(State::App, nt_types::wide(p));
}
twin! {
    /// `size_t _aligned_msize(void *p, size_t alignment, size_t offset)`
    _aligned_msize, _o__aligned_msize => aligned_msize_in(p: Ptr, align: Ptr, offset: Ptr) -> u64
}
twin! {
    /// `void *_aligned_realloc(void *memblock, size_t size, size_t alignment)`
    _aligned_realloc, _o__aligned_realloc => aligned_realloc_in(p: Ptr, size: Ptr, align: Ptr) -> u64
}
twin! {
    /// `void *_aligned_offset_realloc(void *memblock, size_t size, size_t
    /// alignment, size_t offset)`
    _aligned_offset_realloc, _o__aligned_offset_realloc =>
        aligned_offset_realloc_in(p: Ptr, size: Ptr, align: Ptr, offset: Ptr) -> u64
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
        aligned_offset_recalloc_in(p: Ptr, n: Ptr, size: Ptr, align: Ptr, offset: Ptr) -> u64
}
