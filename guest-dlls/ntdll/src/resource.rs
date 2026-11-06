//! Loaded-image resource directories (D181). No data-file or MUI loading.
//! All offsets are checked against the resource directory and SizeOfImage.
//! Undocumented Ldr fallback/flags remain partial pending Windows evidence.

use crate::image::{RtlImageDirectoryEntryToData, RtlImageNtHeader};
use crate::ptr::{addr_of, read_u16, read_u32, read_u64, write_u32, write_u64};
use nt_types::NtStatus;

const DATA: u32 = 0xC000_0089;
const TYPE: u32 = 0xC000_008A;
const NAME: u32 = 0xC000_008B;
const LANG: u32 = 0xC000_0204;
const BAD: u32 = 0xC000_007B;
const INVALID: u32 = 0xC000_000D;

struct Tree {
    base: u64,
    root: u64,
    end: u64,
    size: u64,
}

impl Tree {
    fn new(base: u64) -> Result<Self, u32> {
        if base == 0 || base & 3 != 0 {
            return Err(INVALID);
        }
        let nt = RtlImageNtHeader(base);
        if nt == 0 {
            return Err(BAD);
        }
        let size = read_u32(nt + 24 + 56) as u64;
        let mut len = 0u32;
        let root = RtlImageDirectoryEntryToData(base, 1, 2, addr_of(&mut len));
        if root == 0 || len == 0 {
            return Err(DATA);
        }
        if root < base || root - base > size || len as u64 > size - (root - base) {
            return Err(BAD);
        }
        Ok(Self { base, root, end: root + len as u64, size })
    }
    fn range(&self, p: u64, len: u64) -> Result<(), u32> {
        if p < self.root || p > self.end || len > self.end - p { Err(BAD) } else { Ok(()) }
    }
    fn count(&self, dir: u64) -> Result<u32, u32> {
        self.range(dir, 16)?;
        let count = read_u16(dir + 12) as u32 + read_u16(dir + 14) as u32;
        self.range(dir + 16, 8 * count as u64)?;
        Ok(count)
    }
    fn key(&self, e: u64) -> Result<u64, u32> {
        let key = read_u32(e);
        if key & 0x8000_0000 == 0 {
            return Ok(key as u64);
        }
        let p = self.root + (key & 0x7fff_ffff) as u64;
        self.range(p, 2)?;
        self.range(p + 2, 2 * read_u16(p) as u64)?;
        Ok(p)
    }
    fn child(&self, e: u64, directory: bool) -> Result<u64, u32> {
        let v = read_u32(e + 4);
        if (v & 0x8000_0000 != 0) != directory {
            return Err(BAD);
        }
        let p = self.root + (v & 0x7fff_ffff) as u64;
        self.range(p, 16)?;
        Ok(p)
    }
    fn find(&self, dir: u64, want: u64, directory: bool, missing: u32) -> Result<u64, u32> {
        for i in 0..self.count(dir)? {
            let e = dir + 16 + 8 * i as u64;
            let key = self.key(e)?;
            let matches = if key >> 16 == 0 || want >> 16 == 0 {
                key == want
            } else {
                let n = read_u16(key) as u64;
                (0..n)
                    .all(|j| rtl::case::upcase(read_u16(key + 2 + 2 * j)) == rtl::case::upcase(read_u16(want + 2 * j)))
                    && read_u16(want + 2 * n) == 0
            };
            if matches {
                return self.child(e, directory);
            }
        }
        Err(missing)
    }
    fn lookup(&self, info: u64, level: u32, directory: bool) -> Result<u64, u32> {
        if level > 3 || (info == 0 && level != 0) || (!directory && level != 3) {
            return Err(INVALID);
        }
        let mut at = self.root;
        for depth in 0..level {
            let want = read_u64(info + 8 * depth as u64);
            let isdir = depth < 2 || directory;
            let missing = [TYPE, NAME, LANG][depth as usize];
            at = match self.find(at, want, isdir, missing) {
                // Unverified choice (D181/D196): neutral, US English, then first.
                // Full Windows UI-language/MUI fallback is not claimed.
                Err(LANG) if want == 0 && self.count(at)? > 0 => {
                    self.find(at, 0x409, isdir, LANG).or_else(|_| self.child(at + 16, isdir))?
                }
                r => r?,
            };
        }
        Ok(at)
    }
    fn data(&self, entry: u64) -> Result<(u64, u32), u32> {
        self.range(entry, 16)?;
        let rva = read_u32(entry) as u64;
        let len = read_u32(entry + 4);
        if rva > self.size || len as u64 > self.size - rva {
            return Err(BAD);
        }
        Ok((self.base + rva, len))
    }
}

fn find(base: u64, info: u64, level: u32, out: u64, directory: bool) -> u32 {
    if out == 0 {
        return INVALID;
    }
    match Tree::new(base).and_then(|t| t.lookup(info, level, directory)) {
        Ok(p) => {
            write_u64(out, p);
            0
        }
        Err(s) => s,
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn LdrFindResource_U(base: u64, info: u64, level: u32, out: u64) -> u32 {
    find(base, info, level, out, false)
}
#[unsafe(no_mangle)]
pub extern "system" fn LdrFindResourceDirectory_U(base: u64, info: u64, level: u32, out: u64) -> u32 {
    find(base, info, level, out, true)
}
#[unsafe(no_mangle)]
pub extern "system" fn LdrFindResourceEx_U(flags: u32, base: u64, info: u64, level: u32, out: u64) -> u32 {
    if flags != 0 {
        return NtStatus::NOT_SUPPORTED.to_raw();
    }
    find(base, info, level, out, false)
}
#[unsafe(no_mangle)]
pub extern "system" fn LdrAccessResource(base: u64, entry: u64, out: u64, size: u64) -> u32 {
    match Tree::new(base).and_then(|t| t.data(entry)) {
        Ok((p, n)) => {
            if out != 0 {
                write_u64(out, p);
            }
            if size != 0 {
                write_u32(size, n);
            }
            0
        }
        Err(s) => s,
    }
}

/// LDR_ENUM_RESOURCE_INFO is three ULONG_PTR keys, a pointer, DWORD size,
/// and DWORD reserved (40 bytes on x64). Named keys point to counted UTF-16.
#[unsafe(no_mangle)]
pub extern "system" fn LdrEnumResources(base: u64, info: u64, level: u32, count: u64, out: u64) -> u32 {
    if count == 0 || level > 3 || (level != 0 && info == 0) {
        return INVALID;
    }
    let tree = match Tree::new(base) {
        Ok(t) => t,
        Err(s) => return s,
    };
    let cap = read_u32(count);
    let mut found = 0u32;
    let result = (|| -> Result<(), u32> {
        for i in 0..tree.count(tree.root)? {
            let e = tree.root + 16 + 8 * i as u64;
            let t = tree.key(e)?;
            if level > 0 && !key_matches(t, read_u64(info)) {
                continue;
            }
            let names = tree.child(e, true)?;
            for j in 0..tree.count(names)? {
                let e = names + 16 + 8 * j as u64;
                let n = tree.key(e)?;
                if level > 1 && !key_matches(n, read_u64(info + 8)) {
                    continue;
                }
                let langs = tree.child(e, true)?;
                for k in 0..tree.count(langs)? {
                    let e = langs + 16 + 8 * k as u64;
                    let l = tree.key(e)?;
                    if level > 2 && l != read_u64(info + 16) {
                        continue;
                    }
                    let (data, size) = tree.data(tree.child(e, false)?)?;
                    if found < cap && out != 0 {
                        let p = out + 40 * found as u64;
                        write_u64(p, t);
                        write_u64(p + 8, n);
                        write_u64(p + 16, l);
                        write_u64(p + 24, data);
                        write_u32(p + 32, size);
                        write_u32(p + 36, 0);
                    }
                    found = found.checked_add(1).ok_or(BAD)?;
                }
            }
        }
        Ok(())
    })();
    write_u32(count, found);
    if let Err(s) = result {
        return s;
    }
    if found > cap || (found != 0 && out == 0) { NtStatus::INFO_LENGTH_MISMATCH.to_raw() } else { 0 }
}
fn key_matches(key: u64, want: u64) -> bool {
    if key >> 16 == 0 || want >> 16 == 0 {
        return key == want;
    }
    let n = read_u16(key) as u64;
    (0..n).all(|j| rtl::case::upcase(read_u16(key + 2 + 2 * j)) == rtl::case::upcase(read_u16(want + 2 * j)))
        && read_u16(want + 2 * n) == 0
}

/// MESSAGE_RESOURCE_DATA lookup (D181). The resource name is 1. Return the
/// entry including its length/flags, not a converted or terminated string.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindMessage(base: u64, kind: u32, language: u32, id: u32, out: u64) -> u32 {
    if out == 0 {
        return INVALID;
    }
    let result = (|| -> Result<u64, u32> {
        let t = Tree::new(base)?;
        let mut info = [kind as u64, 1, language as u64];
        let e = t.lookup(addr_of(&mut info), 3, false)?;
        let (p, len) = t.data(e)?;
        if len < 4 {
            return Err(BAD);
        }
        let count = read_u32(p);
        if count as u64 > (len as u64 - 4) / 12 {
            return Err(BAD);
        }
        for i in 0..count {
            let b = p + 4 + 12 * i as u64;
            let lo = read_u32(b);
            let hi = read_u32(b + 4);
            if hi < lo {
                return Err(BAD);
            }
            if id < lo || id > hi {
                continue;
            }
            let mut offset = read_u32(b + 8) as u64;
            if (id - lo) as u64 > len as u64 / 4 {
                return Err(BAD);
            }
            for current in lo..=id {
                if offset > len as u64 || len as u64 - offset < 4 {
                    return Err(BAD);
                }
                let size = read_u16(p + offset) as u64;
                if size < 4 || size > len as u64 - offset {
                    return Err(BAD);
                }
                if current == id {
                    return Ok(p + offset);
                }
                offset += size;
            }
        }
        Err(0xC000_0109)
    })();
    match result {
        Ok(p) => {
            write_u64(out, p);
            0
        }
        Err(s) => s,
    }
}

/// `NTSTATUS RtlLoadString(PVOID module, ULONG id, PCWSTR language, ULONG
/// flags, PCWSTR *string, PUSHORT length, PWSTR language_name, PULONG
/// language_length)` (D183): string `id` of the loaded image's RT_STRING
/// table (block `id / 16 + 1`, sixteen counted strings, Learn's PE
/// format), as a pointer to the counted, unterminated string in the image
/// and its length in characters. Undocumented NT interface; Wine lacks it.
/// Only a NULL language with flags 0 and no language-name outputs is
/// retained (STATUS_NOT_IMPLEMENTED otherwise); a missing block gives the
/// resource lookup's status, an empty entry STATUS_RESOURCE_NAME_NOT_FOUND.
/// All unverified on Windows.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RtlLoadString(
    base: u64,
    id: u32,
    language: u64,
    flags: u32,
    string: u64,
    length: u64,
    language_name: u64,
    language_length: u64,
) -> u32 {
    if string == 0 {
        return INVALID;
    }
    if language != 0 || flags != 0 || language_name != 0 || language_length != 0 {
        return 0xC000_0002;
    }
    let result = (|| -> Result<(u64, u16), u32> {
        let t = Tree::new(base)?;
        let mut info = [6u64, u64::from(id / 16 + 1), 0];
        let e = t.lookup(addr_of(&mut info), 3, false)?;
        let (p, len) = t.data(e)?;
        let end = p + u64::from(len);
        let mut at = p;
        for k in 0..=id % 16 {
            if end - at < 2 {
                return Err(BAD);
            }
            let n = read_u16(at);
            if (end - at - 2) / 2 < u64::from(n) {
                return Err(BAD);
            }
            if k == id % 16 {
                return if n == 0 { Err(NAME) } else { Ok((at + 2, n)) };
            }
            at += 2 + 2 * u64::from(n);
        }
        Err(NAME)
    })();
    match result {
        Ok((p, n)) => {
            write_u64(string, p);
            if length != 0 {
                crate::ptr::write_u16(length, n);
            }
            0
        }
        Err(s) => s,
    }
}
