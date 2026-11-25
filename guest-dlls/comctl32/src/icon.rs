//! LoadIconWithScaleDown, ordinal 381 (D434): an icon of the size asked,
//! scaled down from a larger image rather than up from a smaller one
//! (Windows' documentation; the choice is `controls::icons`).
//!
//! The icon comes from a module's icon group, from a `.ico` file (no
//! module, a name), or from the system's icons (no module, an IDI_*
//! ordinal), always as a new icon the caller destroys. The images go
//! through user32's CreateIconFromResourceEx, which cannot decode PNG
//! images yet: those are left out, with a diagnostic when one would have
//! been chosen.

use crate::imports as im;
use controls::icons::{self, Image};
use core::sync::atomic::{AtomicBool, Ordering};
use guest_common::ptr;

const E_INVALIDARG: u32 = 0x8007_0057;
const IMAGE_ICON: u32 = 1;
const RT_ICON: u64 = 3;
const RT_GROUP_ICON: u64 = 14;
const GENERIC_READ: u32 = 0x8000_0000;
const FILE_SHARE_READ: u32 = 1;
const OPEN_EXISTING: u32 = 3;
const INVALID_HANDLE: u64 = u64::MAX;
const ERROR_INVALID_DATA: u32 = 13;
const ERROR_NOT_SUPPORTED: u32 = 50;
/// The largest icon file read (4 MB).
const MAX_FILE: u64 = 4 << 20;

/// The PNG-skipped diagnostic was written.
static PNG_NOTED: AtomicBool = AtomicBool::new(false);

fn hresult_from_last_error() -> u32 {
    match ptr::last_error() {
        0 => 0x8000_4005, // E_FAIL
        e if e & 0xFFFF_0000 != 0 => e,
        e => 0x8007_0000 | (e & 0xFFFF),
    }
}

/// An image's own header: PNG, or a DIB's colour depth.
fn image_of(bits: u64, size: u64, w: u32, h: u32) -> Image {
    let png = size >= 8 && ptr::read_u32(bits) == 0x474E_5089;
    let depth = if !png && size >= 16 { ptr::read_u16(bits + 14) } else { 32 };
    Image { w, h, bits: depth, png }
}

/// The choice among `n` images, leaving out PNG ones; the diagnostic when
/// a PNG image would have been taken.
fn choose(n: usize, image: impl Fn(usize) -> Image, cx: u32, cy: u32) -> Option<usize> {
    let any = icons::scale_down_choice(n, &image, cx, cy, false);
    let chosen = icons::scale_down_choice(n, &image, cx, cy, true);
    if any != chosen && !PNG_NOTED.swap(true, Ordering::Relaxed) {
        crate::log(&[b"comctl32: LoadIconWithScaleDown: a PNG icon image was passed over; \
                       PNG images are not decoded yet (D434)"]);
    }
    chosen
}

fn make(bits: u64, size: u32, cx: i32, cy: i32) -> u64 {
    im::CreateIconFromResourceEx(bits, size, 1, 0x0003_0000, cx, cy, 0)
}

/// A module's RT_GROUP_ICON `name`.
fn from_module(module: u64, name: u64, cx: i32, cy: i32) -> u64 {
    let res = im::FindResourceW(module, name, RT_GROUP_ICON);
    if res == 0 {
        return 0;
    }
    let dir = im::LockResource(im::LoadResource(module, res));
    let len = u64::from(im::SizeofResource(module, res));
    if dir == 0 || len < 6 || ptr::read_u16(dir + 2) != 1 {
        ptr::set_last_error(ERROR_INVALID_DATA);
        return 0;
    }
    let n = u64::from(ptr::read_u16(dir + 4)).min((len - 6) / 14) as usize;
    // GRPICONDIRENTRY: width, height, colours, reserved, planes, bit
    // count, bytes, id (14 bytes).
    let image_res =
        |i: usize| im::FindResourceW(module, u64::from(ptr::read_u16(dir + 6 + 14 * i as u64 + 12)), RT_ICON);
    let image = |i: usize| {
        let e = dir + 6 + 14 * i as u64;
        let (w, h) = (icons::dir_size(ptr::read_u8(e)), icons::dir_size(ptr::read_u8(e + 1)));
        let r = image_res(i);
        if r == 0 {
            // A missing image is never chosen over a present one.
            return Image { w: 0, h: 0, bits: 0, png: true };
        }
        let bits = im::LockResource(im::LoadResource(module, r));
        image_of(bits, u64::from(im::SizeofResource(module, r)), w, h)
    };
    let Some(i) = choose(n, image, cx as u32, cy as u32) else {
        ptr::set_last_error(if n == 0 { ERROR_INVALID_DATA } else { ERROR_NOT_SUPPORTED });
        return 0;
    };
    let r = image_res(i);
    if r == 0 {
        return 0;
    }
    make(im::LockResource(im::LoadResource(module, r)), im::SizeofResource(module, r), cx, cy)
}

/// A `.ico` file.
fn from_file(name: u64, cx: i32, cy: i32) -> u64 {
    let f = im::CreateFileW(name, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if f == INVALID_HANDLE || f == 0 {
        return 0;
    }
    let mut size = 0u64;
    let ok = im::GetFileSizeEx(f, ptr::addr_of(&mut size)) != 0;
    if !ok || !(6..=MAX_FILE).contains(&size) {
        im::CloseHandle(f);
        ptr::set_last_error(ERROR_INVALID_DATA);
        return 0;
    }
    let buf = crate::alloc(size);
    if buf == 0 {
        im::CloseHandle(f);
        ptr::set_last_error(8);
        return 0;
    }
    let mut got = 0u32;
    let read = im::ReadFile(f, buf, size as u32, ptr::addr_of(&mut got), 0) != 0 && u64::from(got) == size;
    im::CloseHandle(f);
    let icon = if read { from_ico(buf, size, cx, cy) } else { 0 };
    if !read {
        ptr::set_last_error(ERROR_INVALID_DATA);
    }
    crate::free(buf);
    icon
}

/// An ICONDIR in memory: ICONDIRENTRY is width, height, colours,
/// reserved, planes, bit count, bytes, offset (16 bytes).
fn from_ico(buf: u64, size: u64, cx: i32, cy: i32) -> u64 {
    if ptr::read_u16(buf) != 0 || ptr::read_u16(buf + 2) != 1 {
        ptr::set_last_error(ERROR_INVALID_DATA);
        return 0;
    }
    let n = u64::from(ptr::read_u16(buf + 4)).min((size - 6) / 16) as usize;
    let span = |i: usize| {
        let e = buf + 6 + 16 * i as u64;
        let (len, off) = (u64::from(ptr::read_u32(e + 8)), u64::from(ptr::read_u32(e + 12)));
        (off.checked_add(len).is_some_and(|end| end <= size) && len >= 8).then_some((off, len))
    };
    let image = |i: usize| {
        let e = buf + 6 + 16 * i as u64;
        let (w, h) = (icons::dir_size(ptr::read_u8(e)), icons::dir_size(ptr::read_u8(e + 1)));
        match span(i) {
            Some((off, len)) => image_of(buf + off, len, w, h),
            None => Image { w: 0, h: 0, bits: 0, png: true },
        }
    };
    let Some((off, len)) = choose(n, image, cx as u32, cy as u32).and_then(span) else {
        ptr::set_last_error(ERROR_INVALID_DATA);
        return 0;
    };
    make(buf + off, len as u32, cx, cy)
}

/// `HRESULT LoadIconWithScaleDown(HINSTANCE hinst, PCWSTR pszName, int cx,
/// int cy, HICON *phico)`: S_OK and a new icon of cx by cy, or the error
/// as an HRESULT with `*phico` NULL. A NULL `phico` or name is
/// E_INVALIDARG.
pub extern "system" fn LoadIconWithScaleDown(module: u64, name: u64, cx: i32, cy: i32, out: u64) -> u32 {
    if out == 0 {
        return E_INVALIDARG;
    }
    ptr::write_u64(out, 0);
    if name == 0 {
        return E_INVALIDARG;
    }
    // A size of 0 is the system's icon size (SM_CXICON at 96 DPI).
    let (cx, cy) = (if cx > 0 { cx } else { 32 }, if cy > 0 { cy } else { 32 });
    let icon = if module != 0 {
        from_module(module, name, cx, cy)
    } else if name > 0xFFFF {
        from_file(name, cx, cy)
    } else {
        // A system icon: a new copy at the size asked, not the shared one.
        let shared = im::LoadIconW(0, name);
        if shared == 0 { 0 } else { im::CopyImage(shared, IMAGE_ICON, cx, cy, 0) }
    };
    if icon == 0 {
        return hresult_from_last_error();
    }
    ptr::write_u64(out, icon);
    0
}
