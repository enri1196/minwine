//! The classes `CoCreateInstance` finds in oleaut32: the standard font and
//! picture (D1320).

use com::guid::{self, CLSID_STDFONT, CLSID_STDPICTURE, IID_ICLASSFACTORY};
use com::hr;
use guest_common::interface;
use guest_common::object::{Answer, Class, Com, OK, code, create, read_guid};
use nt_types::abi::IClassFactoryVtbl;
use nt_types::{Ptr, wide};

use crate::base::{HEAP, Vector, append, clear, hand_out, with_nul};
use crate::font;
use crate::imports::{self as k, ProcessHeap};
use crate::picture;

struct Factory(fn() -> Result<Com, u32>);

impl Class for Factory {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [FactoryVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        (*iid == IID_ICLASSFACTORY).then_some(0)
    }
}

interface! {
    FactoryVt: IClassFactoryVtbl for Factory[0] {
        fn create_instance(s, outer: P, iid: P, out: P) {
            let out = clear(out)?;
            if outer != 0 {
                return Err(hr::CLASS_E_NOAGGREGATION);
            }
            if iid == 0 {
                return Err(hr::E_INVALIDARG);
            }
            hand_out((s.0)()?, iid, out)
        }
        fn lock_server(s, lock: u32) { OK }
    }
}

/// `HRESULT DllGetClassObject(REFCLSID rclsid, REFIID riid, LPVOID *ppv)`
pub extern "system" fn DllGetClassObject(clsid: Ptr, iid: Ptr, out: Ptr) -> u32 {
    code((|| {
        let out = clear(wide(out))?;
        if clsid == 0 || iid == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let make = match read_guid(wide(clsid)) {
            CLSID_STDFONT => font::blank,
            CLSID_STDPICTURE => picture::blank,
            _ => return Err(hr::CLASS_E_CLASSNOTAVAILABLE),
        };
        hand_out(create(Factory(make))?.into_interface(0), wide(iid), out)
    })())
}

/// `HRESULT DllCanUnloadNow(void)`: never, as a program that has a BSTR or a
/// VARIANT of oleaut32's has no object of it.
pub extern "system" fn DllCanUnloadNow() -> u32 {
    hr::S_FALSE
}

// ------------------------------------------------------------ registration

pub const HKEY_CLASSES_ROOT: u64 = 0xFFFF_FFFF_8000_0000;
const CLASSES: [([u8; 16], &str); 2] = [(CLSID_STDFONT, "Standard Font"), (CLSID_STDPICTURE, "Standard Picture")];

pub fn joined(parts: &[&[u16]]) -> Result<Vector<u16>, u32> {
    let mut v = Vector::new_in(HEAP);
    for p in parts {
        append(&mut v, p)?;
    }
    with_nul(&v)
}

pub fn text(s: &str) -> Result<Vector<u16>, u32> {
    let mut v = Vector::new_in(HEAP);
    v.try_reserve(s.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
    v.extend(s.encode_utf16());
    Ok(v)
}

fn class_key(clsid: &[u8; 16], sub: &str) -> Result<Vector<u16>, u32> {
    let id = guid::format(clsid);
    joined(&[&text("CLSID\\")?, &id[..guid::TEXT_UNITS - 1], &text(sub)?])
}

/// A `HRESULT` of a registry function's answer.
pub fn registry(e: i32) -> Answer {
    if e == 0 { OK } else { Err(0x8007_0000 | (e as u32 & 0xFFFF)) }
}

/// Set value `name` of the key under `root`, and make the key first.
pub fn set(root: u64, key: &[u16], name: Option<&[u16]>, value: &[u16]) -> Answer {
    const KEY_SET_VALUE: u32 = 2;
    const REG_SZ: u32 = 1;
    let (mut h, value): (Ptr, _) = (0, with_nul(value)?);
    let out = guest_common::ptr::addr_of(&mut h);
    let at = key.as_ptr() as u64;
    registry(k::RegCreateKeyExW(root, at, 0, 0, 0, KEY_SET_VALUE, 0, out, 0))?;
    let name = name.map_or(0, |n| n.as_ptr() as u64);
    let r = k::RegSetValueExW(wide(h), name, 0, REG_SZ, value.as_ptr() as u64, 2 * value.len() as u32);
    k::RegCloseKey(wide(h));
    registry(r)
}

/// `HRESULT DllRegisterServer(void)`: the entries of the two classes, which
/// combase finds here without them too.
pub extern "system" fn DllRegisterServer() -> u32 {
    code((|| {
        let model = with_nul(&text("ThreadingModel")?)?;
        for (clsid, name) in &CLASSES {
            set(HKEY_CLASSES_ROOT, &class_key(clsid, "")?, None, &text(name)?)?;
            let server = class_key(clsid, "\\InprocServer32")?;
            set(HKEY_CLASSES_ROOT, &server, None, &text("oleaut32.dll")?)?;
            set(HKEY_CLASSES_ROOT, &server, Some(&model), &text("Both")?)?;
        }
        OK
    })())
}

/// `HRESULT DllUnregisterServer(void)`
pub extern "system" fn DllUnregisterServer() -> u32 {
    const ERROR_FILE_NOT_FOUND: i32 = 2;
    code((|| {
        for (clsid, _) in &CLASSES {
            let key = class_key(clsid, "")?;
            match k::RegDeleteTreeW(HKEY_CLASSES_ROOT, key.as_ptr() as u64) {
                ERROR_FILE_NOT_FOUND => {}
                e => _ = registry(e)?,
            }
        }
        OK
    })())
}
