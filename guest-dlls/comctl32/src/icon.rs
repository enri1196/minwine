//! LoadIconWithScaleDown, ordinal 381 (D434): an icon of the size asked,
//! scaled down from a larger image rather than up from a smaller one
//! (Windows' documentation; the choice is `controls::icons`).
//!
//! The icon comes from a module's icon group, from a `.ico` file (no
//! module, a name), or from the system's icons (no module, an IDI_*
//! ordinal), always as a new icon the caller destroys. The images go
//! through user32's CreateIconFromResourceEx, DIBs and PNG images alike
//! (D441).

use controls::icons::{self, DirHeader, FileEntry, GroupEntry, Image};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::BitmapInfoHeader;

use crate::data::{Bytes, ERROR_INVALID_DATA, File};
use crate::handle::{HIcon, HModule, Handle};
use crate::imports as im;

const S_OK: u32 = 0;
const E_FAIL: u32 = 0x8000_4005;
const E_INVALIDARG: u32 = 0x8007_0057;
const IMAGE_ICON: u32 = 1;
const RT_ICON: GuestPtr<u16> = GuestPtr::new(3);
const RT_GROUP_ICON: GuestPtr<u16> = GuestPtr::new(14);
/// The largest icon file read (4 MB).
const MAX_FILE: u64 = 4 << 20;

fn hresult_from_last_error() -> u32 {
    match ptr::last_error() {
        0 => E_FAIL,
        e if e & 0xFFFF_0000 != 0 => e,
        e => 0x8007_0000 | (e & 0xFFFF),
    }
}

/// An image's size, and its colour depth from its own header: a DIB's bit
/// count, 32 for a PNG image (always decoded to 32 bpp with alpha, D441).
fn image_of(bits: Bytes, (w, h): (u32, u32)) -> Image {
    let png = bits.len >= 8 && bits.at.cast::<u32>().read() == 0x474E_5089;
    let depth = if !png && bits.len >= 16 {
        field!(bits.at.cast::<BitmapInfoHeader>(), BitmapInfoHeader.bit_count).read()
    } else {
        32
    };
    Image { w, h, bits: depth, missing: false }
}

/// A missing image: never chosen.
const MISSING: Image = Image { w: 0, h: 0, bits: 0, missing: true };

/// An icon of `size` from an image of an icon.
fn make(bits: Bytes, (cx, cy): (i32, i32)) -> HIcon {
    im::CreateIconFromResourceEx(bits.at, bits.len as u32, 1, 0x0003_0000, cx, cy, 0)
}

/// The image for `size` of the `n` that `image` tells of.
fn choose(n: usize, image: impl Fn(usize) -> Image, (cx, cy): (i32, i32)) -> Option<usize> {
    icons::scale_down_choice(n, image, cx as u32, cy as u32)
}

/// A directory's header and how many of its entries, each `entry` bytes, are
/// in `dir`: parsed from copies (D688 rule 12).
fn directory(dir: Bytes, entry: usize) -> Option<(DirHeader, usize)> {
    let head = size_of::<DirHeader>();
    let there = !dir.at.is_null() && dir.len >= head as u64;
    let header = there.then(|| DirHeader::parse(&dir.at.cast::<[u8; size_of::<DirHeader>()]>().read()))??;
    let room = (dir.len - head as u64) / entry as u64;
    (header.ty == DirHeader::ICON).then_some((header, u64::from(header.count).min(room) as usize))
}

/// A module's RT_GROUP_ICON `name`.
fn from_module(module: HModule, name: GuestPtr<u16>, size: (i32, i32)) -> Option<HIcon> {
    const ENTRY: usize = size_of::<GroupEntry>();
    let dir = Bytes::resource(module, name, RT_GROUP_ICON)?;
    let Some((_, n)) = directory(dir, ENTRY) else {
        ptr::set_last_error(ERROR_INVALID_DATA);
        return None;
    };
    let entries = dir.at.add(size_of::<DirHeader>()).cast::<[u8; ENTRY]>();
    let entry = |i: usize| GroupEntry::parse(&entries.add(i).read()).unwrap_or_default();
    let bits = |i: usize| Bytes::resource(module, GuestPtr::new(entry(i).id.into()), RT_ICON);
    let image = |i: usize| bits(i).map_or(MISSING, |b| image_of(b, entry(i).icon_size()));
    let Some(i) = choose(n, image, size) else {
        // No entry, or none whose RT_ICON exists (FindResource's error
        // stays).
        if n == 0 {
            ptr::set_last_error(ERROR_INVALID_DATA);
        }
        return None;
    };
    Some(make(bits(i)?, size))
}

/// A `.ico` file.
fn from_file(name: GuestPtr<u16>, size: (i32, i32)) -> Option<HIcon> {
    let file = match File::read(name, 6..=MAX_FILE) {
        Ok(file) => file,
        Err(error) => {
            ptr::set_last_error(error);
            return None;
        }
    };
    let icon = from_ico(file.bytes(), size);
    if icon.is_none() {
        ptr::set_last_error(ERROR_INVALID_DATA);
    }
    icon
}

/// An ICONDIR in memory: ICONDIRENTRY is width, height, colours,
/// reserved, planes, bit count, bytes, offset (16 bytes). `None` for no such
/// thing.
fn from_ico(file: Bytes, size: (i32, i32)) -> Option<HIcon> {
    const ENTRY: usize = size_of::<FileEntry>();
    let (_, n) = directory(file, ENTRY).filter(|(h, _)| h.reserved == 0)?;
    let entries = file.at.add(size_of::<DirHeader>()).cast::<[u8; ENTRY]>();
    let entry = |i: usize| FileEntry::parse(&entries.add(i).read()).unwrap_or_default();
    let bits = |i: usize| entry(i).span(file.len).map(|(from, len)| file.part(from, len));
    let image = |i: usize| bits(i).map_or(MISSING, |b| image_of(b, entry(i).size()));
    Some(make(bits(choose(n, image, size)?)?, size))
}

/// `HRESULT LoadIconWithScaleDown(HINSTANCE hinst, PCWSTR pszName, int cx,
/// int cy, HICON *phico)`: S_OK and a new icon of cx by cy, or the error
/// as an HRESULT with `*phico` NULL. A NULL `phico` or name is
/// E_INVALIDARG.
pub extern "system" fn LoadIconWithScaleDown(
    module: HModule,
    name: GuestPtr<u16>,
    cx: i32,
    cy: i32,
    out: GuestPtr<HIcon>,
) -> u32 {
    if out.is_null() {
        return E_INVALIDARG;
    }
    out.write(HIcon::NULL);
    if name.is_null() {
        return E_INVALIDARG;
    }
    // A size of 0 is the system's icon size (SM_CXICON at 96 DPI).
    let size = (if cx > 0 { cx } else { 32 }, if cy > 0 { cy } else { 32 });
    let icon = if !module.is_null() {
        from_module(module, name, size)
    } else if name.addr() > 0xFFFF {
        from_file(name, size)
    } else {
        // A system icon: a new copy at the size asked, not the shared one.
        let shared = im::LoadIconW(HModule::NULL, name);
        let copy = || im::CopyImage(Handle::from_wide(shared.wide()), IMAGE_ICON, size.0, size.1, 0);
        (!shared.is_null()).then(|| HIcon::from_wide(copy().wide()))
    };
    match icon.filter(|i| !i.is_null()) {
        Some(icon) => {
            out.write(icon);
            S_OK
        }
        None => hresult_from_last_error(),
    }
}
