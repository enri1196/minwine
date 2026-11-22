//! Key state (M9 Task 27, D406): the calling thread's input state's keys
//! and the process's asynchronous view, through bridge operation 104.

use crate::call;
use nt_types::window::{self as op, keyboard as k};

/// A key-state byte as GetKeyState's SHORT: down -128, toggled 1 (run r2
/// `ks-q -127`).
fn short(b: u8) -> i16 {
    let down = if b & 0x80 != 0 { -128 } else { 0 };
    down | i16::from(b & 1)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetKeyState(vk: i32) -> i16 {
    short(call(op::KEYBOARD, &[k::GET_KEY_STATE, i64::from(vk) as u64]) as u8)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetAsyncKeyState(vk: i32) -> i16 {
    call(op::KEYBOARD, &[k::GET_ASYNC, i64::from(vk) as u64]) as u16 as i16
}

/// FALSE and ERROR_NOACCESS for a bad buffer.
#[unsafe(no_mangle)]
pub extern "system" fn GetKeyboardState(keys: u64) -> u32 {
    call(op::KEYBOARD, &[k::GET_STATE, keys]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetKeyboardState(keys: u64) -> u32 {
    call(op::KEYBOARD, &[k::SET_STATE, keys]) as u32
}
