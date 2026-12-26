//! Icons from files (D1139): ExtractIcon and ExtractIconEx, over user32's
//! PrivateExtractIcons, which reads the program and `.ico` files.

use nt_types::Ptr;

use crate::com::IMalloc;
use crate::execute::Widened;
use crate::handle::{HIcon, HModule};
use crate::imports as k;
use crate::ptr::{GuestPtr, GuestSlice};

/// PrivateExtractIcons' answer for a file that is not there.
const NO_FILE: u32 = u32::MAX;
const LARGE: i32 = 32;
const SMALL: i32 = 16;

fn count(file: GuestPtr<u16>) -> u32 {
    k::PrivateExtractIconsW(file, 0, 0, 0, GuestPtr::null(), GuestPtr::null(), 0, 0)
}

/// `HICON ExtractIconW(HINSTANCE, LPCWSTR file, UINT index)`: the icon at
/// the default size; NULL when the file has none there, 1 when it is not
/// a file with icons. Index -1 asks for the number of icons, another
/// negative one for a resource id.
#[unsafe(no_mangle)]
pub extern "system" fn ExtractIconW(_instance: HModule, file: GuestPtr<u16>, index: u32) -> HIcon {
    if file.is_null() {
        return HIcon::NULL;
    }
    let n = count(file);
    if index == u32::MAX {
        return if n == NO_FILE { HIcon::NULL } else { HIcon::from_wide(n.into()) };
    }
    if n == NO_FILE || n == 0 {
        return HIcon::from_wide(1);
    }
    let mut icon = HIcon::NULL;
    match k::PrivateExtractIconsW(file, index as i32, LARGE, LARGE, GuestPtr::of(&mut icon), GuestPtr::null(), 1, 0) {
        0 | NO_FILE => HIcon::NULL,
        _ => icon,
    }
}

/// `HICON ExtractIconA(HINSTANCE, LPCSTR file, UINT index)`
#[unsafe(no_mangle)]
pub extern "system" fn ExtractIconA(instance: HModule, file: GuestPtr<u8>, index: u32) -> HIcon {
    Widened::of(file).map_or(HIcon::NULL, |file| ExtractIconW(instance, file.ptr(), index))
}

/// `UINT ExtractIconExW(LPCWSTR file, int index, HICON *large, HICON
/// *small, UINT count)`: the icons made for the larger of the two arrays;
/// with index -1 and no array the number of icons in the file, and
/// UINT_MAX for a file that is not there.
#[unsafe(no_mangle)]
pub extern "system" fn ExtractIconExW(
    file: GuestPtr<u16>,
    index: i32,
    large: GuestPtr<HIcon>,
    small: GuestPtr<HIcon>,
    n: u32,
) -> u32 {
    let arrays = [(large, LARGE), (small, SMALL)];
    if file.is_null() {
        return 0;
    }
    if arrays.iter().all(|(at, _)| at.is_null()) {
        return match count(file) {
            NO_FILE if index == -1 => 0,
            n => n,
        };
    }
    let mut made = 0;
    for (at, size) in arrays.into_iter().filter(|(at, _)| !at.is_null()) {
        GuestSlice::new(at, n as usize).fill(HIcon::NULL);
        match k::PrivateExtractIconsW(file, index, size, size, at, GuestPtr::null(), n, 0) {
            NO_FILE => return NO_FILE,
            m => made = m.max(made),
        }
    }
    made
}

/// `UINT ExtractIconExA(LPCSTR file, int, HICON *, HICON *, UINT)`
#[unsafe(no_mangle)]
pub extern "system" fn ExtractIconExA(
    file: GuestPtr<u8>,
    index: i32,
    large: GuestPtr<HIcon>,
    small: GuestPtr<HIcon>,
    n: u32,
) -> u32 {
    Widened::of(file).map_or(0, |file| ExtractIconExW(file.ptr(), index, large, small, n))
}

/// `HRESULT SHGetMalloc(IMalloc **)`: the task allocator, which the
/// shell's ID lists come from.
#[unsafe(no_mangle)]
pub extern "system" fn SHGetMalloc(out: GuestPtr<GuestPtr<IMalloc>>) -> u32 {
    k::CoGetMalloc(1, out)
}

/// `void SHChangeNotify(LONG event, UINT flags, LPCVOID, LPCVOID)`: tells
/// the windows SHChangeNotifyRegister registered, and there is no such
/// function here, so no one is there to tell.
#[unsafe(no_mangle)]
pub extern "system" fn SHChangeNotify(_event: i32, _flags: u32, _a: Ptr, _b: Ptr) {}
