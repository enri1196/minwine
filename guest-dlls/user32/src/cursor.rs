//! Cursors, icons and the caret (M9 Task 26, D369). The objects live in
//! the host's USER object table; module resources are read here through
//! kernelbase and their images handed to the host.

use crate::old::imports as k;
use crate::old::imports::HeapBlock;
use crate::old::proc;
use crate::old::ptr::GuestPtr;
use crate::old::{call, call_e, ptr};
use controls::icons::{DirHeader, FileEntry, GroupEntry};
use nt_types::abi::Plain;
use nt_types::window::{self as op, CaretRecord, cursor as c};
use nt_types::{Ptr, SPtr, winevent as we};

const IMAGE_BITMAP: u32 = 0;
const IMAGE_ICON: u32 = 1;
const IMAGE_CURSOR: u32 = 2;
const LR_DEFAULTSIZE: u32 = 0x40;
const LR_LOADFROMFILE: u32 = 0x10;
const LR_SHARED: u32 = 0x8000;
const RT_CURSOR: u64 = 1;
const RT_ICON: u64 = 3;
const RT_GROUP_CURSOR: u64 = 12;
const RT_GROUP_ICON: u64 = 14;
/// SM_CXICON and SM_CXCURSOR at 96 DPI.
const DEFAULT_SIZE: i32 = 32;
const ERROR_FILE_NOT_FOUND: u32 = 2;

pub(crate) fn cur(selector: u64, args: &[u64]) -> u64 {
    let mut v = [0u64; 8];
    v[0] = selector;
    v[1..1 + args.len()].copy_from_slice(args);
    call(op::CURSOR, &v[..1 + args.len()])
}

/// A resource name argument in UTF-16 (an ordinal passes as it is).
fn wide_name(name: u64, ansi: bool) -> Option<(u64, Option<HeapBlock>)> {
    if !ansi || name <= 0xFFFF {
        return Some((name, None));
    }
    let b = proc::a_to_w(name)?;
    Some((b.addr(), Some(b)))
}

/// LookupIconIdFromDirectoryEx: the entry of a group directory whose size
/// is closest to `cx` by `cy` (0: the default size), the deepest colour
/// among equals (Windows' documentation); 0 for a bad directory.
#[unsafe(no_mangle)]
pub extern "system" fn LookupIconIdFromDirectoryEx(dir: Ptr, icon: u32, cx: i32, cy: i32, _flags: u32) -> i32 {
    let dir = nt_types::wide(dir);
    if dir == 0 {
        return 0;
    }
    // The program's group directory, parsed from copies of its header and
    // of each entry (D688 rule 12).
    let header = GuestPtr::<[u8; size_of::<DirHeader>()]>::new(dir);
    let Some(head) = DirHeader::parse(&header.read()) else { return 0 };
    let n = head.count;
    if head.ty != if icon != 0 { DirHeader::ICON } else { DirHeader::CURSOR } || n == 0 {
        return 0;
    }
    let (cx, cy) = (if cx > 0 { cx } else { DEFAULT_SIZE }, if cy > 0 { cy } else { DEFAULT_SIZE });
    let entries = header.add(1).cast::<[u8; size_of::<GroupEntry>()]>();
    let mut best: Option<(i64, u16, u16)> = None;
    for i in 0..usize::from(n) {
        let Some(e) = GroupEntry::parse(&entries.add(i).read()) else { return 0 };
        let (w, h) = if icon != 0 { e.icon_size() } else { e.cursor_size() };
        let (w, h) = (w as i32, h as i32);
        let (bits, id) = (e.bit_count, e.id);
        let d = i64::from((w - cx).abs() + (h - cy).abs());
        let better = match best {
            None => true,
            Some((bd, bb, _)) => d < bd || (d == bd && bits > bb && bits <= 32),
        };
        if better {
            best = Some((d, bits, id));
        }
    }
    best.map_or(0, |(_, _, id)| i32::from(id))
}

#[unsafe(no_mangle)]
pub extern "system" fn LookupIconIdFromDirectory(dir: Ptr, icon: u32) -> i32 {
    let dir = nt_types::wide(dir);
    LookupIconIdFromDirectoryEx(nt_types::narrow(dir), icon, 0, 0, 0)
}

/// CreateIconFromResourceEx: an RT_ICON or RT_CURSOR image, a DIB
/// (Windows 3.x format) or a whole PNG file (D441, decoded on the host);
/// cx and cy 0 keep the image's own size (a PNG's from its IHDR, whatever
/// its directory entry said) unless LR_DEFAULTSIZE asks for the default.
/// An image that does not decode is NULL.
#[unsafe(no_mangle)]
pub extern "system" fn CreateIconFromResourceEx(
    bits: Ptr,
    size: u32,
    icon: u32,
    _version: u32,
    cx: i32,
    cy: i32,
    flags: u32,
) -> u64 {
    let bits = nt_types::wide(bits);
    if bits == 0 || size < 4 {
        return 0;
    }
    let d = |v: i32| if v == 0 && flags & LR_DEFAULTSIZE != 0 { DEFAULT_SIZE } else { v };
    cur(c::FROM_RESOURCE, &[bits, u64::from(size), u64::from(icon != 0), d(cx) as i64 as u64, d(cy) as i64 as u64])
}

/// CreateIconFromResource: at the default size (run r3
/// icon-info-from-resource: a 16 x 16 image becomes 32 x 32).
#[unsafe(no_mangle)]
pub extern "system" fn CreateIconFromResource(bits: Ptr, size: u32, icon: u32, version: u32) -> u64 {
    let bits = nt_types::wide(bits);
    CreateIconFromResourceEx(nt_types::narrow(bits), size, icon, version, 0, 0, LR_DEFAULTSIZE)
}

/// A module's icon or cursor group `name`, at `cx` by `cy`.
pub(crate) fn from_module(module: u64, name: u64, icon: bool, cx: i32, cy: i32) -> u64 {
    let group = if icon { RT_GROUP_ICON } else { RT_GROUP_CURSOR };
    let res = k::FindResourceW(module, name, group);
    if res == 0 {
        // FindResource's error (ERROR_RESOURCE_DATA_NOT_FOUND and the
        // others) stays (run r3 cur-load-own-module 0 1812).
        return 0;
    }
    let dir = k::LockResource(k::LoadResource(module, res));
    let id = LookupIconIdFromDirectoryEx(nt_types::narrow(dir), u32::from(icon), cx, cy, 0);
    if id == 0 {
        return 0;
    }
    let image = k::FindResourceW(module, id as u64, if icon { RT_ICON } else { RT_CURSOR });
    if image == 0 {
        return 0;
    }
    let size = k::SizeofResource(module, image);
    let bits = k::LockResource(k::LoadResource(module, image));
    let h = CreateIconFromResourceEx(nt_types::narrow(bits), size, u32::from(icon), 0x0003_0000, cx, cy, 0);
    if h != 0 {
        // For GetIconInfoEx (D1314).
        call_e(op::CURSOR, &[c::ORIGIN, h, 0, module, name]);
    }
    h
}

fn load(module: u64, name: u64, icon: bool, ansi: bool) -> u64 {
    if module == 0 {
        if name > 0xFFFF {
            ptr::set_last_error(if icon { 1813 } else { 1814 });
            return 0;
        }
        return cur(c::SYSTEM, &[u64::from(icon), name]);
    }
    let Some((n, _keep)) = wide_name(name, ansi) else {
        ptr::set_last_error(8);
        return 0;
    };
    from_module(module, n, icon, DEFAULT_SIZE, DEFAULT_SIZE)
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadCursorW(module: Ptr, name: Ptr) -> u64 {
    let module = nt_types::wide(module);
    let name = nt_types::wide(name);
    load(module, name, false, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadCursorA(module: Ptr, name: Ptr) -> u64 {
    let module = nt_types::wide(module);
    let name = nt_types::wide(name);
    load(module, name, false, true)
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadIconW(module: Ptr, name: Ptr) -> u64 {
    let module = nt_types::wide(module);
    let name = nt_types::wide(name);
    load(module, name, true, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadIconA(module: Ptr, name: Ptr) -> u64 {
    let module = nt_types::wide(module);
    let name = nt_types::wide(name);
    load(module, name, true, true)
}

const RT_BITMAP: u64 = 2;

/// A bitmap: a system one (OBM_*, minwine's images) or a module's RT_BITMAP
/// as a new 32-bpp device bitmap (D369); a module without it keeps
/// FindResource's error (run r3 bitmap-load-missing 0 1812).
fn load_bitmap(module: u64, name: u64, ansi: bool) -> u64 {
    if module == 0 {
        if name > 0xFFFF {
            ptr::set_last_error(1812);
            return 0;
        }
        return cur(c::BITMAP, &[0, name]);
    }
    let Some((n, _keep)) = wide_name(name, ansi) else {
        ptr::set_last_error(8);
        return 0;
    };
    let res = k::FindResourceW(module, n, RT_BITMAP);
    if res == 0 {
        return 0;
    }
    let size = k::SizeofResource(module, res);
    let bits = k::LockResource(k::LoadResource(module, res));
    bitmap_from_dib(bits, u64::from(size))
}

/// The packed DIB (`BITMAPINFO`, then the pixels) of `size` bytes at
/// `bits` as a new device bitmap.
pub(crate) fn bitmap_from_dib(bits: u64, size: u64) -> u64 {
    cur(c::BITMAP, &[1, bits, size])
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadBitmapW(module: Ptr, name: Ptr) -> u64 {
    let module = nt_types::wide(module);
    let name = nt_types::wide(name);
    load_bitmap(module, name, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadBitmapA(module: Ptr, name: Ptr) -> u64 {
    let module = nt_types::wide(module);
    let name = nt_types::wide(name);
    load_bitmap(module, name, true)
}

/// LoadImage (D369, D380): a system icon or cursor needs LR_SHARED
/// (Windows' documentation; run r3 cur-loadimage-unshared zero) and then
/// is the shared object at its own size; a bitmap is LoadBitmap's; another
/// type is NULL. LR_LOADFROMFILE reads the `.ico`, `.cur`, `.ani` or `.bmp`
/// file `name` (D1139), an icon without a size at the default one with
/// LR_DEFAULTSIZE and at its image's without.
fn load_image(module: u64, name: u64, ty: u32, cx: i32, cy: i32, flags: u32, ansi: bool) -> u64 {
    let d = |v: i32| if v == 0 && flags & LR_DEFAULTSIZE != 0 { DEFAULT_SIZE } else { v };
    if flags & LR_LOADFROMFILE != 0 {
        let Some((path, _keep)) = wide_name(name, ansi).filter(|(p, _)| *p > 0xFFFF) else {
            ptr::set_last_error(87);
            return 0;
        };
        return match ty {
            IMAGE_BITMAP => crate::old::iconfile::bitmap(path),
            IMAGE_ICON => crate::old::iconfile::icon(path, d(cx), d(cy)),
            IMAGE_CURSOR => LoadCursorFromFileW(nt_types::narrow(path)),
            _ => 0,
        };
    }
    if ty == IMAGE_BITMAP {
        return load_bitmap(module, name, ansi);
    }
    if ty != IMAGE_ICON && ty != IMAGE_CURSOR {
        return 0;
    }
    let icon = ty == IMAGE_ICON;
    if module == 0 {
        if flags & LR_SHARED == 0 {
            return 0;
        }
        let h = load(0, name, icon, ansi);
        if h == 0 {
            return 0;
        }
        return cur(c::COPY, &[h, d(cx) as i64 as u64, d(cy) as i64 as u64, 1]);
    }
    let Some((n, _keep)) = wide_name(name, ansi) else {
        ptr::set_last_error(8);
        return 0;
    };
    let (w, h) = (d(cx), d(cy));
    from_module(module, n, icon, if w > 0 { w } else { 0 }, if h > 0 { h } else { 0 })
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadImageW(module: Ptr, name: Ptr, ty: u32, cx: i32, cy: i32, flags: u32) -> u64 {
    let module = nt_types::wide(module);
    let name = nt_types::wide(name);
    load_image(module, name, ty, cx, cy, flags, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadImageA(module: Ptr, name: Ptr, ty: u32, cx: i32, cy: i32, flags: u32) -> u64 {
    let module = nt_types::wide(module);
    let name = nt_types::wide(name);
    load_image(module, name, ty, cx, cy, flags, true)
}

/// The largest cursor file read (a whole .ani's frames included).
const MAX_CURSOR_FILE: u64 = 16 << 20;

/// The whole file at `path`, in a heap block, and its size; `Err` is the
/// Win32 error (CreateFileW's for a file that cannot be opened).
pub(crate) fn read_file(path: u64) -> Result<(HeapBlock, usize), u32> {
    const GENERIC_READ: u32 = 0x8000_0000;
    const FILE_SHARE_READ: u32 = 1;
    const OPEN_EXISTING: u32 = 3;
    let h = k::CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if h == u64::MAX {
        return Err(ptr::last_error());
    }
    let r = (|| {
        let mut size = 0u64;
        if k::GetFileSizeEx(h, ptr::addr_of(&mut size)) == 0 {
            return Err(ptr::last_error());
        }
        if size > MAX_CURSOR_FILE {
            return Err(ERROR_INVALID_DATA);
        }
        let block = HeapBlock::new_zeroed(size.max(1)).ok_or(8u32)?;
        let mut at = 0u64;
        while at < size {
            let mut got = 0u32;
            if k::ReadFile(h, block.addr() + at, (size - at) as u32, ptr::addr_of(&mut got), 0) == 0 {
                return Err(ptr::last_error());
            }
            if got == 0 {
                break;
            }
            at += u64::from(got);
        }
        Ok((block, at as usize))
    })();
    k::CloseHandle(h);
    r
}

/// `ERROR_INVALID_DATA`: a file that is not a cursor (inferred).
const ERROR_INVALID_DATA: u32 = 13;

nt_types::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// A RIFF chunk's header: its four-character id and the length of the
    /// data that follows (padded to an even length).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    struct RiffChunk {
        id: [u8; 4] = 0,
        len: u32 = 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 4, no_padding, plain)]
    /// `LOCALHEADER`: the hot spot that starts an RT_CURSOR image.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    struct CursorHotSpot {
        x: u16 = 0,
        y: u16 = 2,
    }
}

/// The chunks of `f` from `at` to `end`: each one's id, and its data's
/// offset and length (cut at `end`).
fn riff_chunks(f: &[u8], mut at: usize, end: usize) -> impl Iterator<Item = ([u8; 4], usize, usize)> + '_ {
    core::iter::from_fn(move || {
        let c = RiffChunk::read_from(f.get(at..end)?)?;
        let body = at + RiffChunk::SIZE;
        let len = (c.len as usize).min(end - body);
        at = body.checked_add(len)?.checked_add(len & 1)?;
        Some((c.id, body, len))
    })
}

/// The `.cur` file inside a `.ani` (a RIFF `ACON`): its first frame, the
/// first `icon` chunk of its `fram` list, as (offset, length) in `f`.
fn ani_first_frame(f: &[u8]) -> Option<(usize, usize)> {
    let (id, body, len) = riff_chunks(f, 0, f.len()).next()?;
    if &id != b"RIFF" || f.get(body..body + 4)? != b"ACON" {
        return None;
    }
    let (_, list, n) = riff_chunks(f, body + 4, body + len)
        .find(|&(id, b, n)| &id == b"LIST" && n >= 4 && f.get(b..b + 4) == Some(b"fram"))?;
    riff_chunks(f, list + 4, list + n).find(|&(id, _, _)| &id == b"icon").map(|(_, b, n)| (b, n))
}

/// A cursor image in a `.cur` file: its hot spot, offset and length.
type CurEntry = (CursorHotSpot, usize, usize);

/// The directory entry of `.cur` file `f` closest to `size` pixels square
/// (a true-colour entry among equals): a `.cur` entry is an ICONDIRENTRY
/// whose planes and bit count words hold the hot spot.
fn cur_entry(f: &[u8], size: i32) -> Option<CurEntry> {
    let head = DirHeader::parse(f)?;
    if head.reserved != 0 || head.ty != DirHeader::CURSOR {
        return None;
    }
    let entries = f.get(size_of::<DirHeader>()..)?;
    let mut best: Option<(i32, u8, CurEntry)> = None;
    for e in entries.chunks(size_of::<FileEntry>()).take(usize::from(head.count)) {
        let e = FileEntry::parse(e)?;
        let (w, h) = e.size();
        let (off, len) = e.span(f.len() as u64)?;
        let d = (w as i32 - size).abs() + (h as i32 - size).abs();
        let better = match best {
            None => true,
            Some((bd, bc, _)) => d < bd || (d == bd && e.color_count == 0 && bc != 0),
        };
        if better {
            let spot = CursorHotSpot { x: e.planes, y: e.bit_count };
            best = Some((d, e.color_count, (spot, off as usize, len as usize)));
        }
    }
    best.map(|(_, _, e)| e)
}

/// `HCURSOR LoadCursorFromFileW(LPCWSTR lpFileName)` (D905): a `.cur`
/// file's cursor at the default cursor size (its directory entry closest
/// to it, made as CreateIconFromResourceEx makes an RT_CURSOR image), or
/// a `.ani` file's first frame, without its animation (`limit
/// user32-ani`). A file that cannot be opened keeps CreateFileW's error; one
/// that is neither format is NULL with ERROR_INVALID_DATA (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn LoadCursorFromFileW(path: Ptr) -> u64 {
    let path = nt_types::wide(path);
    let (block, n) = match read_file(path) {
        Ok(v) => v,
        Err(e) => {
            ptr::set_last_error(e);
            return 0;
        }
    };
    let all = ptr::bytes(block.addr(), n);
    let (base, len) = ani_first_frame(all).unwrap_or((0, n));
    let Some((spot, off, size)) = cur_entry(&all[base..base + len], DEFAULT_SIZE) else {
        ptr::set_last_error(ERROR_INVALID_DATA);
        return 0;
    };
    // The RT_CURSOR image: the hot spot, then the file's image.
    let head = CursorHotSpot::SIZE;
    let Some(res) = HeapBlock::new_zeroed((head + size) as u64) else {
        ptr::set_last_error(8);
        return 0;
    };
    let mut spot_bytes = [0u8; CursorHotSpot::SIZE];
    spot.write_to(&mut spot_bytes);
    let image = &all[base + off..base + off + size];
    ptr::write_bytes(GuestPtr::new(res.addr()), &spot_bytes);
    ptr::write_bytes(GuestPtr::new(res.addr()).add(head), image);
    let h = CreateIconFromResourceEx(
        nt_types::narrow(res.addr()),
        (head + size) as u32,
        0,
        0x0003_0000,
        0,
        0,
        LR_DEFAULTSIZE,
    );
    if h == 0 {
        ptr::set_last_error(ERROR_INVALID_DATA);
    }
    h
}

/// LoadCursorFromFileA: the name in the ANSI code page (D1314). A name below
/// 0x10000 was a system cursor's number once; no file has it.
#[unsafe(no_mangle)]
pub extern "system" fn LoadCursorFromFileA(path: Ptr) -> u64 {
    let path = nt_types::wide(path);
    if path >> 16 == 0 {
        ptr::set_last_error(ERROR_FILE_NOT_FOUND);
        return 0;
    }
    let Some(w) = crate::old::proc::a_to_w(path) else {
        ptr::set_last_error(8);
        return 0;
    };
    LoadCursorFromFileW(nt_types::narrow(w.addr()))
}

/// CopyImage of an icon or cursor: a new object at the size asked (run r3
/// icon-copyimage other, icon-info-copy16).
#[unsafe(no_mangle)]
pub extern "system" fn CopyImage(h: SPtr, ty: u32, cx: i32, cy: i32, _flags: u32) -> u64 {
    let h = nt_types::wide_s(h);
    if ty != IMAGE_ICON && ty != IMAGE_CURSOR {
        ptr::set_last_error(50);
        return 0;
    }
    cur(c::COPY, &[h, cx as i64 as u64, cy as i64 as u64, 0])
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateCursor(_module: Ptr, hx: i32, hy: i32, w: i32, h: i32, and: Ptr, xor: Ptr) -> u64 {
    let _module = nt_types::wide(_module);
    let and = nt_types::wide(and);
    let xor = nt_types::wide(xor);
    cur(c::CREATE, &[0, hx as i64 as u64, hy as i64 as u64, w as i64 as u64, h as i64 as u64, and, xor])
}

/// CreateIcon: monochrome planes only here (1 plane, 1 bit).
#[unsafe(no_mangle)]
pub extern "system" fn CreateIcon(_module: Ptr, w: i32, h: i32, planes: u8, bits: u8, and: Ptr, xor: Ptr) -> u64 {
    let _module = nt_types::wide(_module);
    let and = nt_types::wide(and);
    let xor = nt_types::wide(xor);
    if planes != 1 || bits != 1 {
        ptr::set_last_error(50);
        return 0;
    }
    cur(c::CREATE, &[1, (w / 2) as i64 as u64, (h / 2) as i64 as u64, w as i64 as u64, h as i64 as u64, and, xor])
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateIconIndirect(info: Ptr) -> u64 {
    let info = nt_types::wide(info);
    cur(c::INDIRECT, &[info])
}

#[unsafe(no_mangle)]
pub extern "system" fn GetIconInfo(h: SPtr, info: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let info = nt_types::wide(info);
    cur(c::INFO, &[h, info]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn DestroyCursor(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    cur(c::DESTROY, &[h]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn DestroyIcon(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    cur(c::DESTROY, &[h]) as u32
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn DrawIconEx(
    hdc: SPtr,
    x: i32,
    y: i32,
    h: SPtr,
    cx: i32,
    cy: i32,
    _step: u32,
    _brush: SPtr,
    flags: u32,
) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let h = nt_types::wide_s(h);
    let _brush = nt_types::wide_s(_brush);
    cur(c::DRAW, &[hdc, x as i64 as u64, y as i64 as u64, h, cx as i64 as u64, cy as i64 as u64, u64::from(flags)])
        as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn DrawIcon(hdc: SPtr, x: i32, y: i32, h: SPtr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let h = nt_types::wide_s(h);
    DrawIconEx(nt_types::narrow(hdc), x, y, nt_types::narrow(h), 0, 0, 0, 0, 3)
}

/// SetCursor: the previous cursor; a bad handle keeps the current one
/// (ERROR_INVALID_CURSOR_HANDLE).
#[unsafe(no_mangle)]
pub extern "system" fn SetCursor(h: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    cur(c::SET, &[h])
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCursor() -> u64 {
    cur(c::GET, &[])
}

/// ShowCursor: the new display count (from 0, run r3 cur-show-*).
#[unsafe(no_mangle)]
pub extern "system" fn ShowCursor(show: u32) -> i32 {
    cur(c::SHOW, &[u64::from(show != 0)]) as i32
}

/// `BOOL GetCursorInfo(PCURSORINFO pci)` (D798): `cbSize` must be the
/// structure's 24 bytes (Learn says the caller sets it; another size is
/// `ERROR_INVALID_PARAMETER`, inferred). `flags` is `CURSOR_SHOWING` while
/// ShowCursor's count is 0 or more (Learn), `hCursor` GetCursor's cursor,
/// `ptScreenPos` GetCursorPos's point. That `flags` follows only the
/// count (not a NULL cursor, nor `CURSOR_SUPPRESSED`, which needs touch or
/// pen input) is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn GetCursorInfo(pci: Ptr) -> u32 {
    let pci = nt_types::wide(pci);
    use guest_common::field;
    use nt_types::abi::CursorInfo;
    /// `CURSOR_SHOWING`.
    const CURSOR_SHOWING: u32 = 1;
    let p = GuestPtr::<CursorInfo>::new(pci);
    if p.is_null() {
        ptr::set_last_error(998);
        return 0;
    }
    if field!(p, CursorInfo.cb_size).read() as usize != core::mem::size_of::<CursorInfo>() {
        ptr::set_last_error(87);
        return 0;
    }
    let showing = cur(c::SHOW_COUNT, &[]) as i64 as i32 >= 0;
    field!(p, CursorInfo.flags).write(if showing { CURSOR_SHOWING } else { 0 });
    field!(p, CursorInfo.h_cursor).write(nt_types::narrow(GetCursor()));
    let mut pt = nt_types::abi::Point::default();
    let ok = crate::old::mouse::GetCursorPos(nt_types::narrow(ptr::addr_of(&mut pt)));
    field!(p, CursorInfo.pt_screen_pos).write(pt);
    ok
}

/// A cursor or icon object (no error otherwise).
pub(crate) fn is_image(h: u64) -> bool {
    call_e(op::CURSOR, &[c::VALID, h]).0 != 0
}

/// MessageBeep: no sound device is used; TRUE with ERROR_NOT_SUPPORTED, as
/// Windows answers without one (D374, run r3 cur-wm-setcursor-error).
#[unsafe(no_mangle)]
pub extern "system" fn MessageBeep(kind: u32) -> u32 {
    crate::old::winevents::raise_child(we::event::SOUND, 0, we::objid::SOUND, kind as i32);
    ptr::set_last_error(50);
    1
}

/// DefWindowProc's WM_SETCURSOR (D369, run r3 cur-wm-setcursor-*): a
/// child asks its parent first; the client gets the class cursor, a
/// sizing border its sizing cursor (TRUE), HTERROR with a button press a
/// beep and the arrow, anything else the arrow.
pub(crate) fn default_setcursor(hwnd: u64, lparam: u64) -> u64 {
    let hit = lparam as u16 as i16;
    let mouse = (lparam >> 16) as u16;
    let parent = crate::old::state::GetParent(nt_types::narrow(hwnd));
    let child = call_e(op::LONG, &[hwnd, (-16i64) as u64, 0, 0, 4, 0]).0 & 0x4000_0000 != 0;
    if child
        && parent != 0
        && crate::old::SendMessageW(nt_types::narrow(parent), 0x20, nt_types::narrow(hwnd), nt_types::narrow(lparam))
            != 0
    {
        return 1;
    }
    let arrow = || cur(c::SYSTEM, &[0, 32512]);
    match hit {
        1 => {
            let class = crate::old::GetClassLongPtrW(hwnd, -12);
            if class != 0 {
                SetCursor(nt_types::narrow(class));
            }
            0
        }
        10..=17 => {
            let id = match hit {
                10 | 11 => 32644,
                12 | 15 => 32645,
                13 | 17 => 32642,
                _ => 32643,
            };
            SetCursor(nt_types::narrow(cur(c::SYSTEM, &[0, id])));
            1
        }
        -2 => {
            if matches!(mouse, 0x201 | 0x204 | 0x207 | 0x20B) {
                MessageBeep(0);
            }
            SetCursor(nt_types::narrow(arrow()));
            0
        }
        _ => {
            SetCursor(nt_types::narrow(arrow()));
            0
        }
    }
}

/// DefWindowProc's WM_SETICON (`set`) and WM_GETICON.
pub(crate) fn default_icon(hwnd: u64, which: u64, set: bool, value: u64) -> u64 {
    call_e(op::CURSOR, &[c::WINDOW_ICON, hwnd, which, u64::from(set), value]).0
}

// ------------------------------------------------------------ the caret

/// GetCaretBlinkTime: 530 ms (run r3 caret-blink-time) until
/// SetCaretBlinkTime; INFINITE for a caret that does not blink (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetCaretBlinkTime() -> u32 {
    crate::old::settings::caret_time()
}

const DSTINVERT: u64 = 0x0055_0009;
const CARET_ERASE: u64 = 0;
const CARET_BLINK: u64 = 1;
const CARET_DRAW: u64 = 2;
const CARET_ERASE_IN: u64 = 3;

/// The caret's drawing (D369): the host says whether to invert and where;
/// the rectangle is inverted in the caret window's DC. The caret's window.
pub(crate) fn caret_paint(mode: u64, hwnd: u64) -> u64 {
    let mut r = CaretRecord::default();
    let (flip, _) = call_e(op::CURSOR, &[c::CARET_INVERT, mode, hwnd, ptr::addr_of(&mut r)]);
    if flip != 0 {
        let dc = call_e(op::GET_DC, &[r.hwnd, 0]).0;
        if dc != 0 {
            call_e(op::GDI_PATBLT, &[dc, r.x, r.y, r.width, r.height, DSTINVERT]);
            call_e(op::RELEASE_DC, &[r.hwnd, dc]);
        }
    }
    r.hwnd
}

/// The caret's blink, due on its internal timer.
pub(crate) fn caret_blink() {
    caret_paint(CARET_BLINK, 0);
}

/// Before a window is painted its caret is erased (D369).
pub(crate) fn caret_before_paint(hwnd: u64) {
    caret_paint(CARET_ERASE_IN, hwnd);
}

fn caret_timer(hwnd: u64, on: bool) {
    if hwnd == 0 {
        return;
    }
    if on {
        if GetCaretBlinkTime() != u32::MAX {
            call_e(op::SET_TIMER, &[hwnd, c::CARET_TIMER, u64::from(GetCaretBlinkTime()), 0]);
        }
    } else {
        call_e(op::KILL_TIMER, &[hwnd, c::CARET_TIMER]);
    }
}

/// A WinEvent about the caret of window `hwnd` (D1316).
fn caret_event(event: u32, hwnd: u64) {
    crate::old::winevents::raise(event, hwnd, we::objid::CARET);
}

/// CreateCaret: the previous caret is erased and goes; the new one starts
/// hidden, blinking on its window's internal timer (D369).
#[unsafe(no_mangle)]
pub extern "system" fn CreateCaret(hwnd: SPtr, bitmap: SPtr, w: i32, h: i32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let bitmap = nt_types::wide_s(bitmap);
    let old = caret_paint(CARET_ERASE, 0);
    let ok = cur(c::CARET_CREATE, &[hwnd, bitmap, w as i64 as u64, h as i64 as u64]) as u32;
    if ok != 0 {
        caret_timer(old, false);
        caret_timer(hwnd, true);
        caret_event(we::event::CREATE, hwnd);
    }
    ok
}

#[unsafe(no_mangle)]
pub extern "system" fn DestroyCaret() -> u32 {
    let hwnd = caret_paint(CARET_ERASE, 0);
    let ok = cur(c::CARET_DESTROY, &[]) as u32;
    if ok != 0 {
        caret_timer(hwnd, false);
        caret_event(we::event::DESTROY, hwnd);
    }
    ok
}

/// ShowCaret: shown at once when its count reaches 0.
#[unsafe(no_mangle)]
pub extern "system" fn ShowCaret(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let ok = cur(c::CARET_SHOW, &[hwnd, 1]) as u32;
    if ok != 0 {
        let on = caret_paint(CARET_DRAW, 0);
        caret_event(we::event::SHOW, on);
    }
    ok
}

/// HideCaret: erased at once.
#[unsafe(no_mangle)]
pub extern "system" fn HideCaret(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let ok = cur(c::CARET_SHOW, &[hwnd, 0]) as u32;
    if ok != 0 {
        let on = caret_paint(CARET_ERASE, 0);
        caret_event(we::event::HIDE, on);
    }
    ok
}

/// SetCaretPos: erased where it was, drawn where it goes while shown.
#[unsafe(no_mangle)]
pub extern "system" fn SetCaretPos(x: i32, y: i32) -> u32 {
    caret_paint(CARET_ERASE, 0);
    let ok = cur(c::CARET_SET_POS, &[x as i64 as u64, y as i64 as u64]) as u32;
    if ok != 0 {
        let on = caret_paint(CARET_DRAW, 0);
        caret_event(we::event::LOCATION_CHANGE, on);
    }
    ok
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCaretPos(pt: Ptr) -> u32 {
    let pt = nt_types::wide(pt);
    cur(c::CARET_GET_POS, &[pt]) as u32
}
