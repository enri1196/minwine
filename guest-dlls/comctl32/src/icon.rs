//! LoadIconWithScaleDown, ordinal 381 (D434): an icon of the size asked,
//! scaled down from a larger image rather than up from a smaller one
//! (Windows' documentation; the choice is `controls::icons`).
//!
//! The icon comes from a module's icon group, from a `.ico` file (no
//! module, a name), or from the system's icons (no module, an IDI_*
//! ordinal), always as a new icon the caller destroys. The images go
//! through user32's CreateIconFromResourceEx, DIBs and PNG images alike
//! (D441).

use crate::imports::{self as im, HeapBlock};
use controls::icons::{self, DirHeader, FileEntry, GroupEntry, Image};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::Ptr;
use nt_types::abi::BitmapInfoHeader;

const E_INVALIDARG: u32 = 0x8007_0057;
const IMAGE_ICON: u32 = 1;
const RT_ICON: u64 = 3;
const RT_GROUP_ICON: u64 = 14;
const GENERIC_READ: u32 = 0x8000_0000;
const FILE_SHARE_READ: u32 = 1;
const OPEN_EXISTING: u32 = 3;
const INVALID_HANDLE: u64 = u64::MAX;
const ERROR_INVALID_DATA: u32 = 13;
/// The largest icon file read (4 MB).
const MAX_FILE: u64 = 4 << 20;

fn hresult_from_last_error() -> u32 {
    match ptr::last_error() {
        0 => 0x8000_4005, // E_FAIL
        e if e & 0xFFFF_0000 != 0 => e,
        e => 0x8007_0000 | (e & 0xFFFF),
    }
}

/// An image's colour depth from its own header: a DIB's bit count, 32
/// for a PNG image (always decoded to 32 bpp with alpha, D441).
fn image_of(bits: u64, size: u64, w: u32, h: u32) -> Image {
    let png = size >= 8 && ptr::read_u32(bits) == 0x474E_5089;
    let header = GuestPtr::<BitmapInfoHeader>::new(bits);
    let depth = if !png && size >= 16 { field!(header, BitmapInfoHeader.bit_count).read() } else { 32 };
    Image { w, h, bits: depth, missing: false }
}

/// A missing image: never chosen.
const MISSING: Image = Image { w: 0, h: 0, bits: 0, missing: true };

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
    // The group directory, parsed from copies of its header and entries
    // (D688 rule 12), each within the resource's `len` bytes.
    let header = GuestPtr::<[u8; size_of::<DirHeader>()]>::new(dir);
    let head = (dir != 0 && len >= size_of::<DirHeader>() as u64)
        .then(|| DirHeader::parse(&header.read()))
        .flatten()
        .filter(|h| h.ty == DirHeader::ICON);
    let Some(head) = head else {
        ptr::set_last_error(ERROR_INVALID_DATA);
        return 0;
    };
    let room = (len - size_of::<DirHeader>() as u64) / size_of::<GroupEntry>() as u64;
    let n = u64::from(head.count).min(room) as usize;
    let entries = header.add(1).cast::<[u8; size_of::<GroupEntry>()]>();
    let entry = |i: usize| GroupEntry::parse(&entries.add(i).read()).unwrap_or_default();
    let image_res = |i: usize| im::FindResourceW(module, u64::from(entry(i).id), RT_ICON);
    let image = |i: usize| {
        let (w, h) = entry(i).icon_size();
        let r = image_res(i);
        if r == 0 {
            return MISSING;
        }
        let bits = im::LockResource(im::LoadResource(module, r));
        image_of(bits, u64::from(im::SizeofResource(module, r)), w, h)
    };
    let Some(i) = icons::scale_down_choice(n, image, cx as u32, cy as u32) else {
        // No entry, or none whose RT_ICON exists (FindResource's error
        // stays).
        if n == 0 {
            ptr::set_last_error(ERROR_INVALID_DATA);
        }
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
    let Some(file) = HeapBlock::new_zeroed(size) else {
        im::CloseHandle(f);
        ptr::set_last_error(8);
        return 0;
    };
    let buf = file.addr();
    let mut got = 0u32;
    let read = im::ReadFile(f, buf, size as u32, ptr::addr_of(&mut got), 0) != 0 && u64::from(got) == size;
    im::CloseHandle(f);
    let icon = if read { from_ico(buf, size, cx, cy) } else { 0 };
    if !read {
        ptr::set_last_error(ERROR_INVALID_DATA);
    }
    icon
}

/// An ICONDIR in memory: ICONDIRENTRY is width, height, colours,
/// reserved, planes, bit count, bytes, offset (16 bytes).
fn from_ico(buf: u64, size: u64, cx: i32, cy: i32) -> u64 {
    // The file's directory, parsed from copies of its header and entries
    // (D688 rule 12); the caller read at least the header's 6 bytes.
    let header = GuestPtr::<[u8; size_of::<DirHeader>()]>::new(buf);
    let head = DirHeader::parse(&header.read()).filter(|h| h.reserved == 0 && h.ty == DirHeader::ICON);
    let Some(head) = head else {
        ptr::set_last_error(ERROR_INVALID_DATA);
        return 0;
    };
    let room = (size - size_of::<DirHeader>() as u64) / size_of::<FileEntry>() as u64;
    let n = u64::from(head.count).min(room) as usize;
    let entries = header.add(1).cast::<[u8; size_of::<FileEntry>()]>();
    let entry = |i: usize| FileEntry::parse(&entries.add(i).read()).unwrap_or_default();
    let span = |i: usize| entry(i).span(size);
    let image = |i: usize| {
        let (w, h) = entry(i).size();
        match span(i) {
            Some((off, len)) => image_of(buf + off, len, w, h),
            None => MISSING,
        }
    };
    let Some((off, len)) = icons::scale_down_choice(n, image, cx as u32, cy as u32).and_then(span) else {
        ptr::set_last_error(ERROR_INVALID_DATA);
        return 0;
    };
    make(buf + off, len as u32, cx, cy)
}

/// `HRESULT LoadIconWithScaleDown(HINSTANCE hinst, PCWSTR pszName, int cx,
/// int cy, HICON *phico)`: S_OK and a new icon of cx by cy, or the error
/// as an HRESULT with `*phico` NULL. A NULL `phico` or name is
/// E_INVALIDARG.
pub extern "system" fn LoadIconWithScaleDown(module: Ptr, name: Ptr, cx: i32, cy: i32, out: Ptr) -> u32 {
    let module = nt_types::wide(module);
    let name = nt_types::wide(name);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_INVALIDARG;
    }
    ptr::write_ptr(out, 0);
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
    ptr::write_ptr(out, icon);
    0
}
