//! Resource wrappers over ntdll (D181). Loaded modules only; MUI remains partial.
use crate::base::{self, Block, Wide, err};
use crate::imports;
use guest_common::ptr::{self, addr_of, read_u16, read_u64, write_u16};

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
        let c = read_u16(p + 2 * i);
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
    let mut info = [t, n, l as u64];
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
fn callback_key(key: u64, ansi: bool) -> Option<(Option<Block>, u64)> {
    if key >> 16 == 0 {
        return Some((None, key));
    }
    let n = read_u16(key) as u64;
    let b = Block::new(2 * (n + 1))?;
    for i in 0..n {
        write_u16(b.0 + 2 * i, read_u16(key + 2 + 2 * i));
    }
    write_u16(b.0 + 2 * n, 0);
    if !ansi {
        let p = b.0;
        return Some((Some(b), p));
    }
    let a = Block::new(n + 1)?;
    base::to_ansi(b.0, n as usize, a.0, (n + 1) as usize);
    let p = a.0;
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
    let mut info = [tid, nid, 0];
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
    let Some(entries) = Block::new(40 * count as u64) else {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    };
    let s = imports::LdrEnumResources(h, addr_of(&mut info), level, addr_of(&mut count), entries.0);
    if s != 0 {
        return base::fail(base::nt_error(s));
    }
    let mut previous = None;
    for i in 0..count {
        let e = entries.0 + 40 * i as u64;
        let key = read_u64(e + 8 * level as u64);
        // Traversal emits adjacent languages/names for each directory key.
        if level < 2 && previous == Some(key) {
            continue;
        }
        previous = Some(key);
        if flags & 8 != 0 && level < 2 && key >> 16 != 0 && read_u16(key) > 260 {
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
