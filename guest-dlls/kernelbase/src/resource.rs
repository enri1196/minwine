//! Resource wrappers over ntdll (D181). The language order and MUI
//! satellites are ntdll's (M9 Task 41 slice 3, D668 item 3); the string
//! loaders `LoadStringA/W` are kernelbase's own (D667 item 1).
use crate::base::{self, Wide, err};
use crate::imports::{self, HeapBlock};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice, addr_of, read_u16, write_u8, write_u64};
use nt_types::abi::{LdrEnumResourceEntry, LdrResourceInfo};
use pe_core::image::ImageResourceDirStringU;

fn module(h: u64) -> u64 {
    if h == 0 { crate::module::GetModuleHandleW(0) } else { h }
}
fn id(p: u64) -> Option<u64> {
    if p >> 16 == 0 || read_u16(p) != b'#' as u16 {
        return Some(p);
    }
    let mut n = 0u64;
    let mut i = 1;
    loop {
        let c = GuestPtr::<u16>::new(p).add(i as usize).read();
        if c == 0 {
            return (i > 1).then_some(n);
        }
        if !(48..=57).contains(&c) {
            return None;
        }
        n = n.checked_mul(10)?.checked_add((c - 48) as u64)?;
        if n > 65535 {
            return None;
        }
        i += 1;
    }
}
fn find(h: u64, t: u64, n: u64, l: u16) -> u64 {
    let (Some(t), Some(n)) = (id(t), id(n)) else {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    };
    let mut info = LdrResourceInfo { type_: t, name: n, language: u64::from(l) };
    let mut entry = 0u64;
    let s = imports::LdrFindResource_U(module(h), addr_of(&mut info), 3, addr_of(&mut entry));
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    entry
}
#[unsafe(no_mangle)]
pub extern "system" fn FindResourceExW(h: u64, t: u64, n: u64, l: u16) -> u64 {
    find(h, t, n, l)
}
#[unsafe(no_mangle)]
pub extern "system" fn FindResourceW(h: u64, n: u64, t: u64) -> u64 {
    find(h, t, n, 0)
}

struct AnsiId(Option<Wide>, u64);
impl AnsiId {
    fn new(p: u64) -> Option<Self> {
        if p >> 16 == 0 {
            Some(Self(None, p))
        } else {
            let w = Wide::from_ansi(p)?;
            let a = w.ptr();
            Some(Self(Some(w), a))
        }
    }
    fn ptr(&self) -> u64 {
        let _keep = &self.0;
        self.1
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn FindResourceExA(h: u64, t: u64, n: u64, l: u16) -> u64 {
    let (Some(t), Some(n)) = (AnsiId::new(t), AnsiId::new(n)) else {
        base::set_error(err::NOT_ENOUGH_MEMORY);
        return 0;
    };
    find(h, t.ptr(), n.ptr(), l)
}
#[unsafe(no_mangle)]
pub extern "system" fn FindResourceA(h: u64, n: u64, t: u64) -> u64 {
    FindResourceExA(h, t, n, 0)
}
#[unsafe(no_mangle)]
pub extern "system" fn LoadResource(h: u64, r: u64) -> u64 {
    if r == 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    let mut data = 0u64;
    let s = imports::LdrAccessResource(module(h), r, addr_of(&mut data), 0);
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    data
}
#[unsafe(no_mangle)]
pub extern "system" fn SizeofResource(h: u64, r: u64) -> u32 {
    if r == 0 {
        return base::fail(err::INVALID_PARAMETER);
    }
    let mut size = 0u32;
    let s = imports::LdrAccessResource(module(h), r, 0, addr_of(&mut size));
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    size
}
#[unsafe(no_mangle)]
pub extern "system" fn LockResource(r: u64) -> u64 {
    r
}
#[unsafe(no_mangle)]
pub extern "system" fn FreeResource(_r: u64) -> u32 {
    0
}

/// Convert a counted resource key into a temporary, writable, terminated
/// callback argument. The string never aliases the module's read-only pages.
fn callback_key(key: u64, ansi: bool) -> Option<(Option<HeapBlock>, u64)> {
    if key >> 16 == 0 {
        return Some((None, key));
    }
    let key = GuestPtr::<ImageResourceDirStringU>::new(key);
    let n = u64::from(field!(key, ImageResourceDirStringU.length).read());
    let name = GuestSlice::new(field!(key, ImageResourceDirStringU.name_string).cast::<u16>(), n as usize);
    let b = HeapBlock::new(2 * (n + 1))?;
    let copy = GuestSlice::new(GuestPtr::<u16>::new(b.addr()), n as usize + 1);
    for (i, c) in name.iter().enumerate() {
        copy.set(i, c);
    }
    copy.set(n as usize, 0);
    if !ansi {
        let p = b.addr();
        return Some((Some(b), p));
    }
    let a = HeapBlock::new(n + 1)?;
    base::to_ansi(b.addr(), n as usize, a.addr(), (n + 1) as usize);
    let p = a.addr();
    Some((Some(a), p))
}
#[allow(clippy::too_many_arguments)]
fn enumerate(
    h: u64,
    t: u64,
    n: u64,
    cb: u64,
    param: u64,
    flags: u32,
    _lang: u16,
    level: u32,
    ansi: bool,
    original: (u64, u64),
) -> u32 {
    if cb == 0 {
        return base::fail(err::INVALID_PARAMETER);
    }
    if flags & !0xf != 0 {
        return base::fail(err::INVALID_PARAMETER);
    }
    // MUI-only/system-MUI searches cannot be satisfied by a loaded-image scan.
    if flags & 4 != 0 || flags & 3 == 2 {
        return base::fail(err::CALL_NOT_IMPLEMENTED);
    }
    let (Some(tid), Some(nid)) = (id(t), id(n)) else {
        return base::fail(err::INVALID_PARAMETER);
    };
    let h = module(h);
    let mut info = LdrResourceInfo { type_: tid, name: nid, language: 0 };
    let mut count = 0u32;
    let s = imports::LdrEnumResources(h, addr_of(&mut info), level, addr_of(&mut count), 0);
    if s != 0 && s != nt_types::NtStatus::INFO_LENGTH_MISMATCH.to_raw() {
        return base::fail(base::nt_error(s));
    }
    if count == 0 {
        return base::fail(if level == 0 {
            1812
        } else if level == 1 {
            1813
        } else {
            1814
        });
    }
    let Some(entries) = HeapBlock::new(size_of::<LdrEnumResourceEntry>() as u64 * u64::from(count)) else {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    };
    let s = imports::LdrEnumResources(h, addr_of(&mut info), level, addr_of(&mut count), entries.addr());
    if s != 0 {
        return base::fail(base::nt_error(s));
    }
    let mut previous = None;
    let first = GuestPtr::<LdrEnumResourceEntry>::new(entries.addr());
    for i in 0..count {
        let e = first.add(i as usize);
        // The key at this level: the type, the name or the language.
        let key = GuestSlice::from(field!(e, LdrEnumResourceEntry.path)).get(level as usize);
        // Traversal emits adjacent languages/names for each directory key.
        if level < 2 && previous == Some(key) {
            continue;
        }
        previous = Some(key);
        if flags & 8 != 0
            && level < 2
            && key >> 16 != 0
            && field!(GuestPtr::<ImageResourceDirStringU>::new(key), ImageResourceDirStringU.length).read() > 260
        {
            return base::fail(13);
        }
        let Some((_storage, arg)) = callback_key(key, ansi) else {
            return base::fail(err::NOT_ENOUGH_MEMORY);
        };
        let result = match level {
            0 => ptr::call3(cb, h, arg, param),
            1 => ptr::call4(cb, h, original.0, arg, param),
            _ => ptr::call5(cb, h, original.0, original.1, key, param),
        };
        if result as u32 == 0 {
            return base::fail(15106);
        }
    }
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn EnumResourceTypesExA(h: u64, cb: u64, param: u64, flags: u32, lang: u16) -> u32 {
    enumerate(h, 0, 0, cb, param, flags, lang, 0, true, (0, 0))
}
#[unsafe(no_mangle)]
pub extern "system" fn EnumResourceTypesA(h: u64, cb: u64, param: u64) -> u32 {
    EnumResourceTypesExA(h, cb, param, 0, 0)
}
#[unsafe(no_mangle)]
pub extern "system" fn EnumResourceTypesExW(h: u64, cb: u64, param: u64, flags: u32, lang: u16) -> u32 {
    enumerate(h, 0, 0, cb, param, flags, lang, 0, false, (0, 0))
}
#[unsafe(no_mangle)]
pub extern "system" fn EnumResourceTypesW(h: u64, cb: u64, param: u64) -> u32 {
    EnumResourceTypesExW(h, cb, param, 0, 0)
}
#[unsafe(no_mangle)]
pub extern "system" fn EnumResourceNamesExA(h: u64, t: u64, cb: u64, param: u64, flags: u32, lang: u16) -> u32 {
    let Some(tw) = AnsiId::new(t) else {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    };
    enumerate(h, tw.ptr(), 0, cb, param, flags, lang, 1, true, (t, 0))
}
#[unsafe(no_mangle)]
pub extern "system" fn EnumResourceNamesA(h: u64, t: u64, cb: u64, param: u64) -> u32 {
    EnumResourceNamesExA(h, t, cb, param, 0, 0)
}
#[unsafe(no_mangle)]
pub extern "system" fn EnumResourceNamesExW(h: u64, t: u64, cb: u64, param: u64, flags: u32, lang: u16) -> u32 {
    enumerate(h, t, 0, cb, param, flags, lang, 1, false, (t, 0))
}
#[unsafe(no_mangle)]
pub extern "system" fn EnumResourceNamesW(h: u64, t: u64, cb: u64, param: u64) -> u32 {
    EnumResourceNamesExW(h, t, cb, param, 0, 0)
}
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn EnumResourceLanguagesExA(
    h: u64,
    t: u64,
    n: u64,
    cb: u64,
    param: u64,
    flags: u32,
    lang: u16,
) -> u32 {
    let Some(tw) = AnsiId::new(t) else {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    };
    let Some(nw) = AnsiId::new(n) else {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    };
    enumerate(h, tw.ptr(), nw.ptr(), cb, param, flags, lang, 2, true, (t, n))
}
#[unsafe(no_mangle)]
pub extern "system" fn EnumResourceLanguagesA(h: u64, t: u64, n: u64, cb: u64, param: u64) -> u32 {
    EnumResourceLanguagesExA(h, t, n, cb, param, 0, 0)
}
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn EnumResourceLanguagesExW(
    h: u64,
    t: u64,
    n: u64,
    cb: u64,
    param: u64,
    flags: u32,
    lang: u16,
) -> u32 {
    enumerate(h, t, n, cb, param, flags, lang, 2, false, (t, n))
}
#[unsafe(no_mangle)]
pub extern "system" fn EnumResourceLanguagesW(h: u64, t: u64, n: u64, cb: u64, param: u64) -> u32 {
    EnumResourceLanguagesExW(h, t, n, cb, param, 0, 0)
}

// ------------------------------------------------------------ string tables

const RT_STRING: u64 = 6;

/// String `id` of `h`'s RT_STRING block `id / 16 + 1` in language `lang`
/// (the lookup's order, satellites included): its units and their count
/// (0 for an empty slot). `None` when the block is missing, the error set
/// by `FindResourceExW`.
pub(crate) fn string_of(h: u64, id: u32, lang: u16) -> Option<(u64, u32)> {
    let r = FindResourceExW(h, RT_STRING, u64::from((id >> 4) + 1), lang);
    if r == 0 {
        return None;
    }
    let size = u64::from(SizeofResource(h, r));
    let mut p = LoadResource(h, r);
    if p == 0 {
        return None;
    }
    let end = p + size;
    for _ in 0..(id & 15) {
        if p + 2 > end {
            return Some((0, 0));
        }
        p += 2 + 2 * u64::from(read_u16(p));
    }
    if p + 2 > end {
        return Some((0, 0));
    }
    let n = u32::from(read_u16(p));
    if p + 2 + 2 * u64::from(n) > end {
        return Some((0, 0));
    }
    Some((p + 2, n))
}

/// `LoadStringW` with a language: a NULL buffer is
/// `ERROR_INVALID_PARAMETER`; a missing block is 0 with FindResource's
/// error; an empty string is 0 with the last error untouched (r2
/// `fallback-*-lsw-*`: `2:0!0`); a zero size gives the string's read-only
/// address and its length.
pub(crate) fn load_string_w(h: u64, id: u32, buf: u64, max: i32, lang: u16) -> i32 {
    if buf == 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    let Some((s, n)) = string_of(h, id, lang) else { return 0 };
    if max == 0 {
        write_u64(buf, s);
        return n as i32;
    }
    if max < 0 {
        return 0;
    }
    let k = (n as i32).min(max - 1);
    ptr::copy(buf, s, 2 * k as u64);
    GuestPtr::<u16>::new(buf).add(k as usize).write(0);
    k
}

/// `int LoadStringW(HINSTANCE hInstance, UINT uID, LPWSTR lpBuffer, int
/// cchBufferMax)`: kernelbase's own (D667 item 1), as user32's.
#[unsafe(no_mangle)]
pub extern "system" fn LoadStringW(h: u64, id: u32, buf: u64, max: i32) -> i32 {
    load_string_w(h, id, buf, max, 0)
}

/// `int LoadStringA(HINSTANCE hInstance, UINT uID, LPSTR lpBuffer, int
/// cchBufferMax)`: the string converted whole in the ANSI code page, then
/// cut to the buffer.
#[unsafe(no_mangle)]
pub extern "system" fn LoadStringA(h: u64, id: u32, buf: u64, max: i32) -> i32 {
    if buf == 0 || max <= 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    let Some((s, n)) = string_of(h, id, 0) else { return 0 };
    if n == 0 {
        write_u8(buf, 0);
        return 0;
    }
    let Some(t) = HeapBlock::new(2 * u64::from(n)) else {
        base::set_error(err::NOT_ENOUGH_MEMORY);
        return 0;
    };
    let all = crate::string::WideCharToMultiByte(0, 0, s, n as i32, t.addr(), 2 * n as i32, 0, 0).max(0);
    let bytes = all.min(max - 1);
    ptr::copy(buf, t.addr(), bytes as u64);
    GuestPtr::<u8>::new(buf).add(bytes as usize).write(0);
    bytes
}
