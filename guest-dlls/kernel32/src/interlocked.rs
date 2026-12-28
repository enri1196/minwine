//! The `Interlocked*` functions that only a 32-bit kernel32 exports: x64
//! compilers make them intrinsics, and old 32-bit programs (Inno Setup's
//! loader) import them (D1136). `exports32.def` lists them.

use crate::ptr::{self, GuestPtr};

/// `LONG InterlockedExchange(LONG volatile *, LONG)`: the old value.
#[unsafe(no_mangle)]
pub extern "system" fn InterlockedExchange(target: GuestPtr<i32>, value: i32) -> i32 {
    ptr::swap_u32(target.addr(), value as u32) as i32
}

/// `LONG InterlockedExchangeAdd(LONG volatile *, LONG)`: the old value.
#[unsafe(no_mangle)]
pub extern "system" fn InterlockedExchangeAdd(target: GuestPtr<i32>, value: i32) -> i32 {
    ptr::atomic_add_i32(target.addr(), value).wrapping_sub(value)
}

/// `LONG InterlockedIncrement(LONG volatile *)`: the new value.
#[unsafe(no_mangle)]
pub extern "system" fn InterlockedIncrement(target: GuestPtr<i32>) -> i32 {
    ptr::atomic_add_i32(target.addr(), 1)
}

/// `LONG InterlockedDecrement(LONG volatile *)`: the new value.
#[unsafe(no_mangle)]
pub extern "system" fn InterlockedDecrement(target: GuestPtr<i32>) -> i32 {
    ptr::atomic_add_i32(target.addr(), -1)
}

/// `LONG InterlockedCompareExchange(LONG volatile *, LONG exchange, LONG
/// comparand)`: the old value.
#[unsafe(no_mangle)]
pub extern "system" fn InterlockedCompareExchange(target: GuestPtr<i32>, exchange: i32, comparand: i32) -> i32 {
    ptr::compare_swap_i32(target.addr(), comparand, exchange)
}

/// `LONGLONG InterlockedCompareExchange64(LONGLONG volatile *, LONGLONG
/// exchange, LONGLONG comparand)`: the old value.
#[unsafe(no_mangle)]
pub extern "system" fn InterlockedCompareExchange64(target: GuestPtr<u64>, exchange: u64, comparand: u64) -> u64 {
    ptr::compare_exchange_u64(target.addr(), comparand, exchange)
}
