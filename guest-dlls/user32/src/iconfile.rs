//! Icons and images in files (D1139): PrivateExtractIcons, which the
//! shell's ExtractIcon functions are built on, and LoadImage's
//! LR_LOADFROMFILE. A program file's icons are its RT_GROUP_ICON resources
//! in their order; an `.ico` file holds one icon.

use controls::icons::{DirHeader, FileEntry};
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

use crate::old::cursor::{self, CreateIconFromResourceEx, read_file};
use crate::old::imports as k;
use crate::old::proc;
use crate::old::ptr::{self, GuestPtr};

const RT_GROUP_ICON: u64 = 14;
/// `LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE`.
const AS_RESOURCES: u32 = 0x22;
const FILE_NOT_FOUND: u32 = 2;
const PATH_NOT_FOUND: u32 = 3;
const NOT_ENOUGH_MEMORY: u32 = 8;
/// PrivateExtractIcons' answer for a file that is not there.
const NO_FILE: u32 = u32::MAX;

/// What an enumeration of a module's icon groups looks for and has found.
#[derive(Clone, Copy, Default)]
struct Search {
    /// Groups to pass over, then groups to take.
    skip: u64,
    take: u64,
    seen: u64,
    size: Sizes,
    icons: u64,
    ids: u64,
    made: u64,
}

/// The two sizes `cx` and `cy` name in their halves; the second is 0 when
/// only one is wanted.
#[derive(Clone, Copy, Default)]
struct Sizes {
    first: (i32, i32),
    second: (i32, i32),
}

impl Sizes {
    fn new(cx: i32, cy: i32) -> Sizes {
        let half = |v: i32, k: u32| i32::from((v as u32 >> k) as u16);
        Sizes { first: (half(cx, 0), half(cy, 0)), second: (half(cx, 16), half(cy, 16)) }
    }

    /// The sizes to make, one or two.
    fn each(self) -> impl Iterator<Item = (i32, i32)> {
        [Some(self.first), Some(self.second).filter(|&s| s != (0, 0))].into_iter().flatten()
    }
}

/// A [`Search`] in memory, as the enumeration passes it by address.
type Words = [u64; 8];

impl Search {
    fn to_words(self) -> Words {
        let pair = |(a, b): (i32, i32)| u64::from(a as u32) | u64::from(b as u32) << 32;
        let z = &self.size;
        [self.skip, self.take, self.seen, pair(z.first), pair(z.second), self.icons, self.ids, self.made]
    }

    fn from_words(w: Words) -> Search {
        let pair = |v: u64| (v as u32 as i32, (v >> 32) as i32);
        let [skip, take, seen, first, second, icons, ids, made] = w;
        Search { skip, take, seen, size: Sizes { first: pair(first), second: pair(second) }, icons, ids, made }
    }

    /// Put an icon, and its resource id, in the caller's arrays.
    fn give(&mut self, icon: u64, id: u32) {
        if icon == 0 {
            return;
        }
        let i = self.made as usize;
        if self.icons != 0 {
            ptr::write_ptr(GuestPtr::<Ptr>::new(self.icons).add(i).addr(), icon);
        }
        if self.ids != 0 {
            GuestPtr::<u32>::new(self.ids).add(i).write(id);
        }
        self.made += 1;
    }
}

/// EnumResourceNames' procedure over the icon groups: `param` is the
/// caller's [`Search`].
extern "system" fn on_group(module: Ptr, _ty: Ptr, name: Ptr, param: SPtr) -> u32 {
    let at = GuestPtr::<Words>::new(wide_s(param));
    let mut s = Search::from_words(at.read());
    let i = s.seen;
    s.seen += 1;
    // Without an array the groups are only counted.
    let mut more = true;
    if s.icons != 0 || s.ids != 0 {
        if i >= s.skip && i - s.skip < s.take {
            let id = if wide(name) <= 0xFFFF { wide(name) as u32 } else { 0 };
            for (w, h) in s.size.each() {
                s.give(cursor::from_module(wide(module), wide(name), true, w, h), id);
            }
        }
        more = i + 1 < s.skip + s.take;
    }
    at.write(s.to_words());
    u32::from(more)
}

/// The entry of `.ico` file `f` closest to `cx` by `cy`, the deepest
/// colour among equals: its offset and length.
fn ico_entry(f: &[u8], cx: i32, cy: i32) -> Option<(usize, usize)> {
    let head = DirHeader::parse(f)?;
    if head.reserved != 0 || head.ty != DirHeader::ICON {
        return None;
    }
    let (cx, cy) = (if cx > 0 { cx } else { 32 }, if cy > 0 { cy } else { 32 });
    let entries = f.get(size_of::<DirHeader>()..)?;
    let mut best: Option<(i32, u16, usize, usize)> = None;
    for e in entries.chunks(size_of::<FileEntry>()).take(usize::from(head.count)) {
        let e = FileEntry::parse(e)?;
        let (off, len) = e.span(f.len() as u64)?;
        let (w, h) = e.size();
        let d = (w as i32 - cx).abs() + (h as i32 - cy).abs();
        if best.is_none_or(|(bd, bits, ..)| d < bd || (d == bd && e.bit_count > bits)) {
            best = Some((d, e.bit_count, off as usize, len as usize));
        }
    }
    best.map(|(_, _, off, len)| (off, len))
}

fn from_ico(base: u64, f: &[u8], cx: i32, cy: i32) -> u64 {
    let Some((off, len)) = ico_entry(f, cx, cy) else { return 0 };
    CreateIconFromResourceEx(narrow(base + off as u64), len as u32, 1, 0x0003_0000, cx, cy, 0)
}

/// `UINT PrivateExtractIconsW(LPCWSTR file, int index, int cx, int cy,
/// HICON *, UINT *ids, UINT count, UINT flags)`: `count` icons of the file
/// from the `index`-th on (a negative index is a resource id), at `cx` by
/// `cy`; two sizes in the words of `cx` and `cy` make two icons of each.
/// The number made; without an array the number of icons in the file; and
/// 0xFFFFFFFF for a file that is not there. The files are programs' (PE)
/// and `.ico`.
#[unsafe(no_mangle)]
pub extern "system" fn PrivateExtractIconsW(
    file: Ptr,
    index: i32,
    cx: i32,
    cy: i32,
    icons: Ptr,
    ids: Ptr,
    count: u32,
    _flags: u32,
) -> u32 {
    let (path, icons, ids) = (wide(file), wide(icons), wide(ids));
    if path == 0 {
        return 0;
    }
    let count_only = icons == 0 && ids == 0;
    let mut s = Search {
        skip: index.max(0) as u64,
        take: u64::from(count),
        size: Sizes::new(cx, cy),
        icons,
        ids,
        ..Search::default()
    };
    let module = k::LoadLibraryExW(path, 0, AS_RESOURCES);
    if module != 0 {
        if index < 0 && !count_only {
            let id = index.unsigned_abs();
            for (w, h) in s.size.each() {
                s.give(cursor::from_module(module, u64::from(id), true, w, h), id);
            }
        } else {
            let cb: extern "system" fn(Ptr, Ptr, Ptr, SPtr) -> u32 = on_group;
            let mut words = s.to_words();
            k::EnumResourceNamesW(module, RT_GROUP_ICON, cb as usize as u64, ptr::addr_of(&mut words));
            s = Search::from_words(words);
        }
        k::FreeLibrary(module);
        return if count_only { s.seen } else { s.made } as u32;
    }
    match read_file(path) {
        Ok((block, n)) => {
            let f = ptr::bytes(block.addr(), n);
            if count_only {
                return u32::from(ico_entry(f, 0, 0).is_some());
            }
            if index == 0 && count > 0 {
                for (w, h) in s.size.each() {
                    s.give(from_ico(block.addr(), f, w, h), 0);
                }
            }
            s.made as u32
        }
        Err(FILE_NOT_FOUND | PATH_NOT_FOUND) => NO_FILE,
        Err(_) => 0,
    }
}

/// `UINT PrivateExtractIconsA(...)`: PrivateExtractIconsW with the name in
/// the ANSI code page.
#[unsafe(no_mangle)]
pub extern "system" fn PrivateExtractIconsA(
    file: Ptr,
    index: i32,
    cx: i32,
    cy: i32,
    icons: Ptr,
    ids: Ptr,
    count: u32,
    flags: u32,
) -> u32 {
    if wide(file) == 0 {
        return 0;
    }
    let Some(w) = proc::a_to_w(wide(file)) else {
        ptr::set_last_error(NOT_ENOUGH_MEMORY);
        return 0;
    };
    PrivateExtractIconsW(narrow(w.addr()), index, cx, cy, icons, ids, count, flags)
}

/// LoadImage of the `.ico` file `path`: the image nearest to `cx` by `cy`;
/// NULL with CreateFile's error for a file that cannot be read.
pub(crate) fn icon(path: u64, cx: i32, cy: i32) -> u64 {
    match read_file(path) {
        Ok((block, n)) => from_ico(block.addr(), ptr::bytes(block.addr(), n), cx, cy),
        Err(e) => {
            ptr::set_last_error(e);
            0
        }
    }
}

/// LoadImage of the `.bmp` file `path`: a BITMAPFILEHEADER, then what an
/// RT_BITMAP resource holds.
pub(crate) fn bitmap(path: u64) -> u64 {
    const FILE_HEADER: usize = 14;
    match read_file(path) {
        Ok((block, n)) => {
            let f = ptr::bytes(block.addr(), n);
            if n <= FILE_HEADER || &f[..2] != b"BM" {
                return 0;
            }
            cursor::bitmap_from_dib(block.addr() + FILE_HEADER as u64, (n - FILE_HEADER) as u64)
        }
        Err(e) => {
            ptr::set_last_error(e);
            0
        }
    }
}
