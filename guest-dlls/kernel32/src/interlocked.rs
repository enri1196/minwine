//! The `Interlocked*` functions that only a 32-bit kernel32 exports: x64
//! compilers make them intrinsics, and old 32-bit programs (Inno Setup's
//! loader) import them (D1118). `exports32.def` lists them.

use guest_common::ptr;
use nt_types::Ptr;

/// `LONG InterlockedExchange(LONG volatile *, LONG)`: the old value.
#[unsafe(no_mangle)]
pub extern "system" fn InterlockedExchange(target: Ptr, value: i32) -> i32 {
    ptr::swap_u32(nt_types::wide(target), value as u32) as i32
}

/// `LONG InterlockedExchangeAdd(LONG volatile *, LONG)`: the old value.
#[unsafe(no_mangle)]
pub extern "system" fn InterlockedExchangeAdd(target: Ptr, value: i32) -> i32 {
    ptr::atomic_add_i32(nt_types::wide(target), value).wrapping_sub(value)
}

/// `LONG InterlockedIncrement(LONG volatile *)`: the new value.
#[unsafe(no_mangle)]
pub extern "system" fn InterlockedIncrement(target: Ptr) -> i32 {
    ptr::atomic_add_i32(nt_types::wide(target), 1)
}

/// `LONG InterlockedDecrement(LONG volatile *)`: the new value.
#[unsafe(no_mangle)]
pub extern "system" fn InterlockedDecrement(target: Ptr) -> i32 {
    ptr::atomic_add_i32(nt_types::wide(target), -1)
}

/// `LONG InterlockedCompareExchange(LONG volatile *, LONG exchange, LONG
/// comparand)`: the old value.
#[unsafe(no_mangle)]
pub extern "system" fn InterlockedCompareExchange(target: Ptr, exchange: i32, comparand: i32) -> i32 {
    ptr::compare_swap_i32(nt_types::wide(target), comparand, exchange)
}

/// `LONGLONG InterlockedCompareExchange64(LONGLONG volatile *, LONGLONG
/// exchange, LONGLONG comparand)`: the old value.
#[unsafe(no_mangle)]
pub extern "system" fn InterlockedCompareExchange64(target: Ptr, exchange: u64, comparand: u64) -> u64 {
    ptr::compare_exchange_u64(nt_types::wide(target), comparand, exchange)
}
