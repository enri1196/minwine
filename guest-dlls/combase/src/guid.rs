//! GUID text and ProgIDs (D318, run r2's guid family, run r4's actctx).

use com::guid::{self as g, Clsid, TEXT_UNITS};
use com::hr;
use guest_common::com::Guid;
use guest_common::object::{Answer, OK, code};
use manifest::blob;

use crate::activate::{in_context, keyed_data};
use crate::base::{path_with, units};
use crate::handle::Key;
use crate::imports as k;
use crate::memory::CoTaskBlock;
use crate::ptr::{self, GuestPtr, GuestSlice, wide_str};

const NULL: Guid = [0; 16];

// ------------------------------------------------------------ text

/// Unit `i` of the string at `text`, 0 past its end, for any `i`.
fn at(text: GuestPtr<u16>) -> impl Fn(usize) -> u16 {
    let text = wide_str(text);
    move |i| if i < text.len() { text.get(i) } else { 0 }
}

/// The GUID that the text at `text` is, with its braces.
pub fn parsed(text: GuestPtr<u16>) -> Option<Guid> {
    let mut id = NULL;
    g::parse_braced(at(text), &mut id).then_some(id)
}

/// Give the program a string in CoTaskMem.
fn give(out: GuestPtr<GuestPtr<u16>>, text: impl Iterator<Item = u16> + Clone) -> Answer {
    let text = CoTaskBlock::from_units(text);
    let is_there = text.is_some();
    out.write(GuestPtr::new(text.map_or(0, CoTaskBlock::into_raw)));
    if is_there { OK } else { Err(hr::E_OUTOFMEMORY) }
}

/// `int StringFromGUID2(REFGUID rguid, LPOLESTR lpsz, int cchMax)`: 39, or 0
/// when the buffer is smaller (nothing written).
#[unsafe(no_mangle)]
pub extern "system" fn StringFromGUID2(id: GuestPtr<Guid>, out: GuestPtr<u16>, size: i32) -> i32 {
    if size < TEXT_UNITS as i32 || out.is_null() {
        return 0;
    }
    GuestSlice::new(out, TEXT_UNITS).copy_from(&g::format(&id.read()));
    TEXT_UNITS as i32
}

/// `HRESULT StringFromCLSID(REFCLSID rclsid, LPOLESTR *lplpsz)`
#[unsafe(no_mangle)]
pub extern "system" fn StringFromCLSID(id: GuestPtr<Guid>, out: GuestPtr<GuestPtr<u16>>) -> u32 {
    if id.is_null() || out.is_null() {
        return hr::E_INVALIDARG;
    }
    code(give(out, path_with("", &id.read(), "")))
}

/// `HRESULT StringFromIID(REFIID rclsid, LPOLESTR *lplpsz)`
#[unsafe(no_mangle)]
pub extern "system" fn StringFromIID(id: GuestPtr<Guid>, out: GuestPtr<GuestPtr<u16>>) -> u32 {
    StringFromCLSID(id, out)
}

/// `HRESULT CLSIDFromString(LPCOLESTR lpsz, LPCLSID pclsid)`: braced text
/// parsed with Windows' partial writes, other text as a registry ProgID
/// (run r4: not the context's), NULL as `GUID_NULL`.
#[unsafe(no_mangle)]
pub extern "system" fn CLSIDFromString(text: GuestPtr<u16>, out: GuestPtr<Guid>) -> u32 {
    if out.is_null() {
        return hr::E_INVALIDARG;
    }
    if text.is_null() {
        out.write(NULL);
        return hr::S_OK;
    }
    let mut id = out.read();
    let answer = match g::clsid_from_string(at(text), &mut id) {
        Clsid::Parsed => OK,
        Clsid::Bad => Err(hr::CO_E_CLASSSTRING),
        Clsid::Empty => return hr::CO_E_CLASSSTRING,
        Clsid::ProgId => return give_class(out, in_registry(text)),
    };
    out.write(id);
    code(answer)
}

/// `HRESULT IIDFromString(LPCOLESTR lpsz, LPIID lpiid)`
#[unsafe(no_mangle)]
pub extern "system" fn IIDFromString(text: GuestPtr<u16>, out: GuestPtr<Guid>) -> u32 {
    if out.is_null() {
        return hr::E_INVALIDARG;
    }
    if text.is_null() {
        out.write(NULL);
        return hr::S_OK;
    }
    let mut id = out.read();
    let r = g::iid_from_string(at(text), wide_str(text).len(), &mut id);
    out.write(id);
    r
}

// ------------------------------------------------------------ ProgIDs

/// The class that ProgID `name` has in the registry (following `CurVer` once).
fn in_registry(name: GuestPtr<u16>) -> Option<Guid> {
    let key = |sub: &'static str| Key::class(units(name).chain(sub.encode_utf16()));
    if let Some(class) = key("\\CLSID") {
        return parsed(class.string(GuestPtr::null())?.ptr());
    }
    let current = key("\\CurVer")?.string(GuestPtr::null())?;
    let class = Key::class(current.units().chain("\\CLSID".encode_utf16()))?;
    parsed(class.string(GuestPtr::null())?.ptr())
}

/// The class that ProgID `name` has in the active context.
fn in_active_context(name: GuestPtr<u16>) -> Option<Guid> {
    let mut data = keyed_data();
    let section = blob::SECTION_COM_PROGID_REDIRECTION;
    let found = k::FindActCtxSectionStringW(0, GuestPtr::null(), section, name, GuestPtr::of(&mut data));
    let class = GuestPtr::<Guid>::new(nt_types::wide(data.data));
    (found != 0 && !class.is_null()).then(|| class.read())
}

/// Give the program a ProgID's class, or the null one.
fn give_class(out: GuestPtr<Guid>, class: Option<Guid>) -> u32 {
    out.write(class.unwrap_or(NULL));
    if class.is_some() { hr::S_OK } else { hr::CO_E_CLASSSTRING }
}

/// `HRESULT CLSIDFromProgID(LPCOLESTR lpszProgID, LPCLSID lpclsid)`
#[unsafe(no_mangle)]
pub extern "system" fn CLSIDFromProgID(name: GuestPtr<u16>, out: GuestPtr<Guid>) -> u32 {
    if name.is_null() || out.is_null() {
        return hr::E_INVALIDARG;
    }
    let find = || in_active_context(name).or_else(|| in_registry(name));
    give_class(out, if name.read() == 0 { None } else { find() })
}

/// `HRESULT CLSIDFromProgIDEx(LPCOLESTR lpszProgID, LPCLSID lpclsid)`
#[unsafe(no_mangle)]
pub extern "system" fn CLSIDFromProgIDEx(name: GuestPtr<u16>, out: GuestPtr<Guid>) -> u32 {
    CLSIDFromProgID(name, out)
}

/// `HRESULT ProgIDFromCLSID(REFCLSID clsid, LPOLESTR *lplpszProgID)`: the
/// active context's, else the registry's.
#[unsafe(no_mangle)]
pub extern "system" fn ProgIDFromCLSID(class: GuestPtr<Guid>, out: GuestPtr<GuestPtr<u16>>) -> u32 {
    if class.is_null() || out.is_null() {
        return hr::E_INVALIDARG;
    }
    let class = class.read();
    let given = in_context(&class, |blob, found| {
        let (_model, name, _dll) = blob.com_entry(found);
        (name.len > 0).then(|| give(out, blob.units(name)))
    });
    if let Some(answer) = given {
        return code(answer);
    }
    let name = Key::class(path_with("CLSID\\", &class, "\\ProgID")).and_then(|key| key.string(GuestPtr::null()));
    match name {
        Some(name) => code(give(out, name.units())),
        None => {
            out.write(GuestPtr::null());
            hr::REGDB_E_CLASSNOTREG
        }
    }
}

// ------------------------------------------------------------ new ones

/// A version-4 GUID from the processor's random numbers; `None` if it has none.
pub fn random() -> Option<Guid> {
    let id = u128::from(ptr::rdrand64()?) | u128::from(ptr::rdrand64()?) << 64;
    let mut id = nt_types::abi::Guid::from_bytes(id.to_le_bytes());
    id.data3 = id.data3 & 0x0FFF | 0x4000; // the version
    id.data4[0] = id.data4[0] & 0x3F | 0x80; // the variant
    Some(id.to_bytes())
}

/// `HRESULT CoCreateGuid(GUID *pguid)`
#[unsafe(no_mangle)]
pub extern "system" fn CoCreateGuid(out: GuestPtr<Guid>) -> u32 {
    if out.is_null() {
        return hr::E_INVALIDARG;
    }
    let Some(new) = random() else { return hr::E_UNEXPECTED };
    out.write(new);
    hr::S_OK
}
