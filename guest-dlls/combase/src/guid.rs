//! GUID text and ProgIDs (D318, run r2's guid family, run r4's actctx).

use com::guid::{self as g, Clsid};
use com::hr;
use manifest::blob::{self, Blob};

use crate::activate::{self, HKCR};
use crate::base::{self, Wide, read_guid, write_guid};
use crate::imports as k;
use crate::memory::CoTaskBlock;
use crate::ptr::{self, addr_of, read_u16, write_u16, write_u64};

/// `int StringFromGUID2(REFGUID rguid, LPOLESTR lpsz, int cchMax)`: 39, or 0
/// when the buffer is smaller (nothing written).
#[unsafe(no_mangle)]
pub extern "system" fn StringFromGUID2(guid: u64, out: u64, cch: i32) -> i32 {
    if cch < g::TEXT_UNITS as i32 || out == 0 {
        return 0;
    }
    let t = g::format(&read_guid(guid));
    for (i, &u) in t.iter().enumerate() {
        write_u16(out + 2 * i as u64, u);
    }
    g::TEXT_UNITS as i32
}

/// `HRESULT StringFromCLSID(REFCLSID rclsid, LPOLESTR *lplpsz)`
#[unsafe(no_mangle)]
pub extern "system" fn StringFromCLSID(guid: u64, out: u64) -> u32 {
    if guid == 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    let t = g::format(&read_guid(guid));
    let s = CoTaskBlock::from_units(t[..38].iter().copied());
    let ok = s.is_some();
    write_u64(out, s.map_or(0, CoTaskBlock::into_raw));
    if ok { hr::S_OK } else { hr::E_OUTOFMEMORY }
}

/// `HRESULT StringFromIID(REFIID rclsid, LPOLESTR *lplpsz)`
#[unsafe(no_mangle)]
pub extern "system" fn StringFromIID(guid: u64, out: u64) -> u32 {
    StringFromCLSID(guid, out)
}

fn at(s: u64) -> impl Fn(usize) -> u16 {
    let n = ptr::wcslen(s);
    move |i| if i < n { read_u16(s + 2 * i as u64) } else { 0 }
}

/// The CLSID of ProgID `name` in the registry (following `CurVer` once).
fn progid_registry(name: u64, depth: u32) -> Option<[u8; 16]> {
    let sub = Wide::of(base::units(name).chain("\\CLSID".encode_utf16()))?;
    let mut h = 0u64;
    if k::RegOpenKeyExW(HKCR, sub.addr(), 0, 0x2_0019, addr_of(&mut h)) == 0 {
        let text = activate::reg_string(h, 0);
        k::RegCloseKey(h);
        let mut out = [0u8; 16];
        return (text.is_some_and(|t| g::parse_braced(at(t.addr()), &mut out))).then_some(out);
    }
    if depth > 0 {
        return None;
    }
    let cur = Wide::of(base::units(name).chain("\\CurVer".encode_utf16()))?;
    if k::RegOpenKeyExW(HKCR, cur.addr(), 0, 0x2_0019, addr_of(&mut h)) != 0 {
        return None;
    }
    let next = activate::reg_string(h, 0);
    k::RegCloseKey(h);
    progid_registry(next?.addr(), depth + 1)
}

/// The CLSID of ProgID `name` in the active context's ProgID section.
fn progid_context(name: u64) -> Option<[u8; 16]> {
    let mut data = [0u8; 0x48];
    data[..4].copy_from_slice(&0x48u32.to_le_bytes());
    if k::FindActCtxSectionStringW(0, 0, blob::SECTION_COM_PROGID_REDIRECTION, name, addr_of(&mut data)) == 0 {
        return None;
    }
    let p = u64::from_le_bytes(data[8..16].try_into().ok()?);
    (p != 0).then(|| read_guid(p))
}

fn progid_lookup(name: u64, context: bool) -> Result<[u8; 16], u32> {
    if ptr::read_u16(name) == 0 {
        return Err(hr::CO_E_CLASSSTRING);
    }
    let r = if context { progid_context(name) } else { None };
    r.or_else(|| progid_registry(name, 0)).ok_or(hr::CO_E_CLASSSTRING)
}

fn clsid_from_progid(name: u64, out: u64) -> u32 {
    if name == 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    match progid_lookup(name, true) {
        Ok(c) => {
            write_guid(out, &c);
            hr::S_OK
        }
        Err(e) => {
            write_guid(out, &[0; 16]);
            e
        }
    }
}

/// `HRESULT CLSIDFromProgID(LPCOLESTR lpszProgID, LPCLSID lpclsid)`
#[unsafe(no_mangle)]
pub extern "system" fn CLSIDFromProgID(name: u64, out: u64) -> u32 {
    clsid_from_progid(name, out)
}

/// `HRESULT CLSIDFromProgIDEx(LPCOLESTR lpszProgID, LPCLSID lpclsid)`
#[unsafe(no_mangle)]
pub extern "system" fn CLSIDFromProgIDEx(name: u64, out: u64) -> u32 {
    clsid_from_progid(name, out)
}

/// `HRESULT CLSIDFromString(LPCOLESTR lpsz, LPCLSID pclsid)`: braced text
/// parsed with Windows' partial writes, other text as a registry ProgID
/// (run r4: not the context's), NULL as `GUID_NULL`.
#[unsafe(no_mangle)]
pub extern "system" fn CLSIDFromString(s: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    if s == 0 {
        write_guid(out, &[0; 16]);
        return hr::S_OK;
    }
    let mut cur = read_guid(out);
    match g::clsid_from_string(at(s), &mut cur) {
        Clsid::Parsed => {
            write_guid(out, &cur);
            hr::S_OK
        }
        Clsid::Bad => {
            write_guid(out, &cur);
            hr::CO_E_CLASSSTRING
        }
        Clsid::Empty => hr::CO_E_CLASSSTRING,
        Clsid::ProgId => match progid_lookup(s, false) {
            Ok(c) => {
                write_guid(out, &c);
                hr::S_OK
            }
            Err(e) => {
                write_guid(out, &[0; 16]);
                e
            }
        },
    }
}

/// `HRESULT IIDFromString(LPCOLESTR lpsz, LPIID lpiid)`
#[unsafe(no_mangle)]
pub extern "system" fn IIDFromString(s: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    if s == 0 {
        write_guid(out, &[0; 16]);
        return hr::S_OK;
    }
    let mut cur = read_guid(out);
    let r = g::iid_from_string(at(s), ptr::wcslen(s), &mut cur);
    write_guid(out, &cur);
    r
}

/// The `progid` attribute of the context's `comClass` for `clsid`.
fn progid_of_context(clsid: &[u8; 16]) -> Option<u64> {
    let mut data = [0u8; 0x48];
    data[..4].copy_from_slice(&0x48u32.to_le_bytes());
    let mut c = *clsid;
    if k::FindActCtxSectionGuid(0, 0, blob::SECTION_COM_SERVER_REDIRECTION, addr_of(&mut c), addr_of(&mut data)) == 0 {
        return None;
    }
    let addr = u64::from_le_bytes(data[24..32].try_into().ok()?);
    let len = u32::from_le_bytes(data[32..36].try_into().ok()?) as usize;
    let b = Blob::new(ptr::bytes(addr, len)).ok()?;
    let f = b.find_com(clsid)?;
    let (_, progid, _) = b.com_entry(&f);
    (progid.len > 0).then(|| CoTaskBlock::from_units(b.units(progid)).map_or(0, CoTaskBlock::into_raw))
}

/// `HRESULT ProgIDFromCLSID(REFCLSID clsid, LPOLESTR *lplpszProgID)`
#[unsafe(no_mangle)]
pub extern "system" fn ProgIDFromCLSID(clsid: u64, out: u64) -> u32 {
    if clsid == 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    let c = read_guid(clsid);
    if let Some(s) = progid_of_context(&c) {
        write_u64(out, s);
        return hr::S_OK;
    }
    let text = g::format(&c);
    let path = Wide::of("CLSID\\".encode_utf16().chain(text[..38].iter().copied()).chain("\\ProgID".encode_utf16()));
    let mut h = 0u64;
    let found = path.and_then(|p| {
        (k::RegOpenKeyExW(HKCR, p.addr(), 0, 0x2_0019, addr_of(&mut h)) == 0).then(|| {
            let v = activate::reg_string(h, 0);
            k::RegCloseKey(h);
            v
        })
    });
    match found.flatten() {
        Some(v) => {
            write_u64(out, CoTaskBlock::from_units(base::units(v.addr())).map_or(0, CoTaskBlock::into_raw));
            hr::S_OK
        }
        None => {
            write_u64(out, 0);
            hr::REGDB_E_CLASSNOTREG
        }
    }
}

/// `HRESULT CoCreateGuid(GUID *pguid)`: a version-4 GUID from the
/// processor's DRBG.
#[unsafe(no_mangle)]
pub extern "system" fn CoCreateGuid(out: u64) -> u32 {
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    let (Some(a), Some(b)) = (crate::ptr::rdrand64(), crate::ptr::rdrand64()) else {
        return hr::E_UNEXPECTED;
    };
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&a.to_le_bytes());
    bytes[8..].copy_from_slice(&b.to_le_bytes());
    bytes[7] = bytes[7] & 0x0F | 0x40; // Data3's version nibble
    bytes[8] = bytes[8] & 0x3F | 0x80; // the variant
    write_guid(out, &bytes);
    hr::S_OK
}
