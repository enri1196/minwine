//! Icons from files (D1139): ExtractIcon and ExtractIconEx, over user32's
//! PrivateExtractIcons, which reads the program and `.ico` files.

use nt_types::{Ptr, narrow, wide};

use crate::execute::widened;
use crate::imports as k;
use guest_common::ptr::{GuestPtr, addr_of};

/// PrivateExtractIcons' answer for a file that is not there.
const NO_FILE: u32 = u32::MAX;
const LARGE: i32 = 32;
const SMALL: i32 = 16;

fn count(file: u64) -> u32 {
    k::PrivateExtractIconsW(file, 0, 0, 0, 0, 0, 0, 0)
}

/// `HICON ExtractIconW(HINSTANCE, LPCWSTR file, UINT index)`: the icon at
/// the default size; NULL when the file has none there, 1 when it is not
/// a file with icons. Index -1 asks for the number of icons, another
/// negative one for a resource id.
#[unsafe(no_mangle)]
pub extern "system" fn ExtractIconW(_instance: Ptr, file: Ptr, index: u32) -> u64 {
    let file = wide(file);
    if file == 0 {
        return 0;
    }
    let n = count(file);
    if index == u32::MAX {
        return if n == NO_FILE { 0 } else { u64::from(n) };
    }
    if n == NO_FILE || n == 0 {
        return 1;
    }
    let mut icon: Ptr = narrow(0);
    match k::PrivateExtractIconsW(file, index as i32, LARGE, LARGE, addr_of(&mut icon), 0, 1, 0) {
        0 | NO_FILE => 0,
        _ => wide(icon),
    }
}

/// `HICON ExtractIconA(HINSTANCE, LPCSTR file, UINT index)`
#[unsafe(no_mangle)]
pub extern "system" fn ExtractIconA(instance: Ptr, file: Ptr, index: u32) -> u64 {
    match widened(wide(file)) {
        Ok(Some(w)) => ExtractIconW(instance, narrow(w.addr()), index),
        _ => 0,
    }
}

/// `UINT ExtractIconExW(LPCWSTR file, int index, HICON *large, HICON
/// *small, UINT count)`: the icons made for the larger of the two arrays;
/// with index -1 and no array the number of icons in the file, and
/// UINT_MAX for a file that is not there.
#[unsafe(no_mangle)]
pub extern "system" fn ExtractIconExW(file: Ptr, index: i32, large: Ptr, small: Ptr, n: u32) -> u32 {
    let (file, arrays) = (wide(file), [(wide(large), LARGE), (wide(small), SMALL)]);
    if file == 0 {
        return 0;
    }
    if arrays.iter().all(|&(at, _)| at == 0) {
        return match count(file) {
            NO_FILE if index == -1 => 0,
            n => n,
        };
    }
    let mut made = 0;
    for (at, size) in arrays.into_iter().filter(|&(at, _)| at != 0) {
        for i in 0..n as usize {
            GuestPtr::<Ptr>::new(at).add(i).write(narrow(0));
        }
        match k::PrivateExtractIconsW(file, index, size, size, at, 0, n, 0) {
            NO_FILE => return NO_FILE,
            m => made = m.max(made),
        }
    }
    made
}

/// `UINT ExtractIconExA(LPCSTR file, int, HICON *, HICON *, UINT)`
#[unsafe(no_mangle)]
pub extern "system" fn ExtractIconExA(file: Ptr, index: i32, large: Ptr, small: Ptr, n: u32) -> u32 {
    match widened(wide(file)) {
        Ok(Some(w)) => ExtractIconExW(narrow(w.addr()), index, large, small, n),
        _ => 0,
    }
}

/// `HRESULT SHGetMalloc(IMalloc **)`: the task allocator, which the
/// shell's ID lists come from.
#[unsafe(no_mangle)]
pub extern "system" fn SHGetMalloc(out: Ptr) -> u32 {
    k::CoGetMalloc(1, wide(out))
}

/// `void SHChangeNotify(LONG event, UINT flags, LPCVOID, LPCVOID)`: tells
/// the windows SHChangeNotifyRegister registered, and there is no such
/// function here, so no one is there to tell.
#[unsafe(no_mangle)]
pub extern "system" fn SHChangeNotify(_event: i32, _flags: u32, _a: Ptr, _b: Ptr) {}
