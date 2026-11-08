//! Original Unicode user32 foundation (D233–D236). All pointer validation and
//! Windows identities live behind the private, copied bridge.
#![no_std]
#![allow(non_snake_case)]
use guest_common::ptr;
use nt_types::{RawCall, Sysno, window as op};
fn call(operation: u32, args: &[u64]) -> u64 {
    let mut slots = [0u64; 12];
    slots[..args.len()].copy_from_slice(args);
    let mut result = [0u64; 2];
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(operation), slots.as_ptr() as u64, result.as_mut_ptr() as u64],
    ));
    if status != nt_types::NtStatus::SUCCESS {
        ptr::set_last_error(998);
        return if operation == op::GET { u64::MAX } else { 0 };
    }
    if result[1] != 0 {
        ptr::set_last_error(result[1] as u32);
    }
    result[0]
}

#[unsafe(no_mangle)]
pub extern "system" fn RegisterClassExW(class: u64) -> u16 {
    call(op::REGISTER, &[class]) as u16
}

#[unsafe(no_mangle)]
pub extern "system" fn UnregisterClassW(class: u64, instance: u64) -> u32 {
    call(op::UNREGISTER, &[class, instance]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateWindowExW(
    ex_style: u32,
    class: u64,
    title: u64,
    style: u32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    parent: u64,
    menu: u64,
    instance: u64,
    param: u64,
) -> u64 {
    // CREATESTRUCTW stays on this Windows thread's guest stack until callbacks return.
    let mut cs = [0u8; 80];
    for (offset, value) in [(0, param), (8, instance), (16, menu), (24, parent), (56, title), (64, class)] {
        cs[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
    }
    for (offset, value) in
        [(32, height as u32), (36, width as u32), (40, y as u32), (44, x as u32), (48, style), (72, ex_style)]
    {
        cs[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    call(op::CREATE, &[cs.as_ptr() as u64])
}

#[unsafe(no_mangle)]
pub extern "system" fn DefWindowProcW(hwnd: u64, message: u32, wparam: u64, lparam: u64) -> u64 {
    call(op::DEFAULT, &[hwnd, u64::from(message), wparam, lparam])
}

#[unsafe(no_mangle)]
pub extern "system" fn DestroyWindow(hwnd: u64) -> u32 {
    call(op::DESTROY, &[hwnd]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn ShowWindow(hwnd: u64, command: i32) -> u32 {
    call(op::SHOW, &[hwnd, command as u64]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn PostMessageW(hwnd: u64, message: u32, wparam: u64, lparam: u64) -> u32 {
    call(op::POST, &[hwnd, u64::from(message), wparam, lparam]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn PostQuitMessage(code: i32) -> () {
    let _ = call(op::QUIT, &[code as u32 as u64]);
}

#[unsafe(no_mangle)]
pub extern "system" fn PeekMessageW(msg: u64, hwnd: u64, min: u32, max: u32, flags: u32) -> u32 {
    call(op::PEEK, &[msg, hwnd, u64::from(min), u64::from(max), u64::from(flags)]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMessageW(msg: u64, hwnd: u64, min: u32, max: u32) -> i32 {
    call(op::GET, &[msg, hwnd, u64::from(min), u64::from(max), 1]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn TranslateMessage(msg: u64) -> u32 {
    call(op::TRANSLATE, &[msg]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn DispatchMessageW(msg: u64) -> u64 {
    call(op::DISPATCH, &[msg])
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWindowLongPtrW(hwnd: u64, index: i32) -> u64 {
    call(op::LONG, &[hwnd, index as u64, 0, 0, 8]) as u64
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWindowLongW(hwnd: u64, index: i32) -> u32 {
    call(op::LONG, &[hwnd, index as u64, 0, 0, 4]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClassLongPtrW(hwnd: u64, index: i32) -> u64 {
    call(op::CLASS_LONG, &[hwnd, index as u64, 0, 0, 8]) as u64
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClassLongW(hwnd: u64, index: i32) -> u32 {
    call(op::CLASS_LONG, &[hwnd, index as u64, 0, 0, 4]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetWindowLongPtrW(hwnd: u64, index: i32, value: u64) -> u64 {
    call(op::LONG, &[hwnd, index as u64, 1, value as u64, 8]) as u64
}

#[unsafe(no_mangle)]
pub extern "system" fn SetWindowLongW(hwnd: u64, index: i32, value: u32) -> u32 {
    call(op::LONG, &[hwnd, index as u64, 1, value as u64, 4]) as u32
}

guest_common::dll_entry!();
#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));
