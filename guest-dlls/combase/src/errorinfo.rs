//! Error objects (D321, run r5's errorinfo family, D1481): `CreateErrorInfo`,
//! and each thread's error object for `SetErrorInfo`/`GetErrorInfo`.

use com::hr;
use guest_common::com::{Com, Guid, ICreateErrorInfo, IErrorInfo};
use guest_common::object::{Answer, OK, code, create};
use guest_common::{class, implement};

use crate::base::{self, ts};
use crate::bstr::Bstr;
use crate::imports::{ProcessHeap, RwLock};
use crate::ptr::GuestPtr;

/// An error object, which several threads may have.
#[derive(Debug)]
struct ErrorObject {
    details: RwLock<Details>,
}

#[derive(Debug, Default)]
struct Details {
    guid: Guid,
    source: Option<Bstr>,
    description: Option<Bstr>,
    help_file: Option<Bstr>,
    help_context: u32,
}

class! { ErrorObject in ProcessHeap { ICreateErrorInfo, IErrorInfo } }

/// One of the strings.
type Text = fn(&mut Details) -> &mut Option<Bstr>;

impl ErrorObject {
    /// Set a string to a copy of the one at `from`; NULL clears it.
    fn set(&self, text: Text, from: GuestPtr<u16>) -> Answer {
        let new = if from.is_null() { None } else { Some(Bstr::of(from).ok_or(hr::E_OUTOFMEMORY)?) };
        let old = {
            let mut details = self.details.write();
            core::mem::replace(text(&mut details), new)
        };
        drop(old);
        OK
    }

    /// Give the program a copy of a string, or NULL for one that was not set.
    fn give(&self, text: Text, out: GuestPtr<GuestPtr<u16>>) -> Answer {
        if out.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let copy = {
            let mut details = self.details.write();
            match text(&mut details) {
                Some(text) => Bstr::copy(text.ptr()).ok_or(hr::E_OUTOFMEMORY).map(Some),
                None => Ok(None),
            }
        };
        out.write(copy?.map_or(GuestPtr::null(), Bstr::into_raw));
        OK
    }
}

implement! {
    ICreateErrorInfo for ErrorObject {
        fn set_guid(s: Uncounted, iid: GuestPtr<Guid>) {
            let guid = iid.read();
            let mut details = s.details.write();
            details.guid = guid;
            OK
        }
        fn set_source(s: Uncounted, text: GuestPtr<u16>) {
            s.set(|d| &mut d.source, text)
        }
        fn set_description(s: Uncounted, text: GuestPtr<u16>) {
            s.set(|d| &mut d.description, text)
        }
        fn set_help_file(s: Uncounted, text: GuestPtr<u16>) {
            s.set(|d| &mut d.help_file, text)
        }
        fn set_help_context(s: Uncounted, id: u32) {
            let mut details = s.details.write();
            details.help_context = id;
            OK
        }
    }
}

implement! {
    IErrorInfo for ErrorObject {
        fn get_guid(s: Uncounted, out: GuestPtr<Guid>) {
            if out.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            let guid = {
                let details = s.details.read();
                details.guid
            };
            out.write(guid);
            OK
        }
        fn get_source(s: Uncounted, out: GuestPtr<GuestPtr<u16>>) {
            s.give(|d| &mut d.source, out)
        }
        fn get_description(s: Uncounted, out: GuestPtr<GuestPtr<u16>>) {
            s.give(|d| &mut d.description, out)
        }
        fn get_help_file(s: Uncounted, out: GuestPtr<GuestPtr<u16>>) {
            s.give(|d| &mut d.help_file, out)
        }
        fn get_help_context(s: Uncounted, out: GuestPtr<u32>) {
            if out.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            let id = {
                let details = s.details.read();
                details.help_context
            };
            out.write(id);
            OK
        }
    }
}

/// `HRESULT CreateErrorInfo(ICreateErrorInfo **pperrinfo)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateErrorInfo(out: GuestPtr<GuestPtr<ICreateErrorInfo>>) -> u32 {
    if out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    code(create(ErrorObject { details: RwLock::new(Details::default()) }).and_then(|object| {
        object.into_com::<ICreateErrorInfo>().give(out);
        OK
    }))
}

/// Make an error object with a description, the thread's from now on (D1640).
pub fn originate(description: Bstr) -> Result<(), u32> {
    if base::state().is_null() {
        return Err(hr::E_OUTOFMEMORY);
    }
    let details = Details { description: Some(description), ..Details::default() };
    let object = create(ErrorObject { details: RwLock::new(details) })?;
    // The old one's `Release` may set another.
    drop(Com::from_raw(base::ts_replace(ts::errinfo, object.into_com::<IErrorInfo>().into_raw())));
    Ok(())
}

/// The thread's error object, which it no longer has. Its `Release` may set
/// another.
pub fn taken() -> Option<Com<IErrorInfo>> {
    if base::state_if_any().is_null() {
        return None;
    }
    Com::from_raw(base::ts_replace(ts::errinfo, GuestPtr::null()))
}

/// `HRESULT SetErrorInfo(ULONG dwReserved, IErrorInfo *perrinfo)`
#[unsafe(no_mangle)]
pub extern "system" fn SetErrorInfo(reserved: u32, info: GuestPtr<IErrorInfo>) -> u32 {
    if reserved != 0 {
        return hr::E_INVALIDARG;
    }
    if base::state().is_null() {
        return hr::E_OUTOFMEMORY;
    }
    let new = Com::of(info).map_or(GuestPtr::null(), Com::into_raw);
    // The old one's `Release` may set another.
    drop(Com::from_raw(base::ts_replace(ts::errinfo, new)));
    hr::S_OK
}

/// `HRESULT GetErrorInfo(ULONG dwReserved, IErrorInfo **pperrinfo)`: hands
/// the thread's object over, `S_FALSE` with NULL when there is none.
#[unsafe(no_mangle)]
pub extern "system" fn GetErrorInfo(reserved: u32, out: GuestPtr<GuestPtr<IErrorInfo>>) -> u32 {
    if reserved != 0 || out.is_null() {
        return hr::E_INVALIDARG;
    }
    // The object stays the thread's if this faults.
    out.probe_write();
    let info = base::ts_get(ts::errinfo);
    if !info.is_null() {
        base::ts_set(ts::errinfo, GuestPtr::null());
    }
    out.write(info);
    if info.is_null() { hr::S_FALSE } else { hr::S_OK }
}
