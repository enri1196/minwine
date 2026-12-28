//! The classes `CoCreateInstance` finds in oleaut32: the standard font and
//! picture (D1320).

use com::guid::{self, CLSID_STDFONT, CLSID_STDPICTURE};
use com::hr;
use guest_common::com::{Com, Guid, IClassFactory, IDispatch, IFont, IUnknown, Identified};
use guest_common::object::{OK, code, create};
use guest_common::ptr::GuestPtr;
use guest_common::{class, implement};

use crate::base::{HEAP, Vector, append, cleared};
use crate::font;
use crate::handle::HKey;
use crate::imports::ProcessHeap;
use crate::picture;
use crate::system::{remove, set};

/// What a class makes: an object with nothing in it yet.
struct Factory(fn() -> Result<Com<IUnknown>, u32>);

class! { Factory in ProcessHeap { IClassFactory } }

/// Give the program interface `iid` of `object`.
fn hand_out(object: &Com<IUnknown>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> Result<u32, u32> {
    object.ptr().query_as(&iid.read())?.give(out);
    OK
}

implement! {
    IClassFactory for Factory {
        fn create_instance(
            s, outer: GuestPtr<IUnknown>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>,
        ) {
            cleared(out)?;
            if !outer.is_null() {
                return Err(hr::CLASS_E_NOAGGREGATION);
            }
            if iid.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            hand_out(&(s.0)()?, iid, out)
        }
        fn lock_server(s: Uncounted, lock: u32) { OK }
    }
}

/// Whether oleaut32 of Windows has a proxy factory at `clsid`: Automation's own ids
/// (`PSDispatch` to `PSTypeComp`), and those of the interfaces they serve.
fn is_proxies(clsid: &Guid) -> bool {
    // They are IDispatch's but for the first number: 00020420 to 00020425.
    let own = matches!(clsid, [0x20..=0x25, 4, 2, 0, rest @ ..] if *rest == IDispatch::IID[4..]);
    own || [IDispatch::IID, IFont::IID].contains(clsid)
}

/// `HRESULT DllGetClassObject(REFCLSID rclsid, REFIID riid, LPVOID *ppv)`
pub extern "system" fn DllGetClassObject(
    clsid: GuestPtr<Guid>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    code((|| {
        cleared(out)?;
        if clsid.is_null() || iid.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let make: fn() -> _ = match clsid.read() {
            CLSID_STDFONT => font::blank,
            CLSID_STDPICTURE => picture::blank,
            // As Windows' answer to who asks one for `IClassFactory` (native run D25).
            // Proxies are combase's here.
            id if is_proxies(&id) => return Err(hr::E_NOINTERFACE),
            _ => return Err(hr::CLASS_E_CLASSNOTAVAILABLE),
        };
        hand_out(&create(Factory(make))?.into_com::<IClassFactory>().into_base(), iid, out)
    })())
}

/// `HRESULT DllCanUnloadNow(void)`: never, as a program that has a BSTR or a
/// VARIANT of oleaut32's has no object of it.
pub extern "system" fn DllCanUnloadNow() -> u32 {
    hr::S_FALSE
}

// ------------------------------------------------------------ registration

const CLASSES: [(Guid, &str); 2] = [(CLSID_STDFONT, "Standard Font"), (CLSID_STDPICTURE, "Standard Picture")];

pub fn joined(parts: &[&[u16]]) -> Result<Vector<u16>, u32> {
    let mut v = Vector::new_in(HEAP);
    parts.iter().try_for_each(|p| append(&mut v, p))?;
    Ok(v)
}

pub fn text(s: &str) -> Result<Vector<u16>, u32> {
    let mut v = Vector::new_in(HEAP);
    v.try_reserve(s.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
    v.extend(s.encode_utf16());
    Ok(v)
}

fn class_key(clsid: &Guid, sub: &str) -> Result<Vector<u16>, u32> {
    let id = guid::format(clsid);
    joined(&[&text("CLSID\\")?, &id[..guid::TEXT_UNITS - 1], &text(sub)?])
}

/// `HRESULT DllRegisterServer(void)`: the entries of the two classes, which
/// combase finds here without them too.
pub extern "system" fn DllRegisterServer() -> u32 {
    code((|| {
        let model = text("ThreadingModel")?;
        for (clsid, name) in &CLASSES {
            set(HKey::CLASSES_ROOT, &class_key(clsid, "")?, None, &text(name)?)?;
            let server = class_key(clsid, "\\InprocServer32")?;
            set(HKey::CLASSES_ROOT, &server, None, &text("oleaut32.dll")?)?;
            set(HKey::CLASSES_ROOT, &server, Some(&model), &text("Both")?)?;
        }
        OK
    })())
}

/// `HRESULT DllUnregisterServer(void)`
pub extern "system" fn DllUnregisterServer() -> u32 {
    code((|| {
        CLASSES.iter().try_for_each(|(clsid, _)| remove(HKey::CLASSES_ROOT, &class_key(clsid, "")?))?;
        OK
    })())
}
