//! The free-threaded marshaler (D320, D1481, native runs D1 and D2): objects
//! that aggregate it are used from every apartment as they are, so their marshal
//! data is the interface pointer.

use com::guid::CLSID_FREEMARSHALER;
use com::hr;
use com::objref::{self, FreeData};
use guest_common::com::{Com, Guid, IMarshal, IStream, IUnknown};
use guest_common::object::{Answer, OK, Shared, code, create};
use guest_common::{class, implement};

use crate::guid;
use crate::imports::{ProcessHeap, RwLock};
use crate::marshal::{self, give_class, give_size};
use crate::ptr::GuestPtr;

/// The marshaler, a part of the object that aggregates it; one without an outer
/// object is its own.
#[derive(Debug)]
struct FreeMarshaler {
    /// It outlives the marshaler; NULL for none.
    outer: GuestPtr<IUnknown>,
}

class! { FreeMarshaler in ProcessHeap { IUnknown, IMarshal }
    fn outer(&self) -> u64 {
        self.outer.addr()
    }
    /// Its end may call its marshaler once more, and Windows' takes no reference
    /// then (native run 52174655094).
    const HOLDS_OUTER: bool = false;
}

implement! {
    /// What it marshals is the data alone; `CoMarshalInterface` writes the head
    /// before it that names the class (native run D2, 52150303458).
    IMarshal for FreeMarshaler {
        fn get_unmarshal_class(
            s: Uncounted, _iid: GuestPtr<Guid>, _object: GuestPtr<IUnknown>, _context: u32, _dest: GuestPtr<u8>, _flags: u32,
            out: GuestPtr<Guid>,
        ) {
            give_class(out, CLSID_FREEMARSHALER)
        }
        fn get_marshal_size_max(
            s: Uncounted, _iid: GuestPtr<Guid>, _object: GuestPtr<IUnknown>, _context: u32, _dest: GuestPtr<u8>, _flags: u32,
            out: GuestPtr<u32>,
        ) {
            give_size(out, objref::FREE_SIZE)
        }
        fn marshal_interface(
            s, stream: GuestPtr<IStream>, iid: GuestPtr<Guid>, object: GuestPtr<IUnknown>, _context: u32,
            _dest: GuestPtr<u8>, flags: u32,
        ) {
            let object = object.non_null().or(s.outer.non_null()).ok_or(hr::E_INVALIDARG)?;
            if stream.is_null() || iid.is_null() || !objref::flags_known(flags) {
                return Err(hr::E_INVALIDARG);
            }
            let (data, object) = data(object, &iid.read(), flags)?;
            marshal::write(stream, data.encode())?;
            written(&data, object);
            OK
        }
        fn unmarshal_interface(
            s, stream: GuestPtr<IStream>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>,
        ) {
            if stream.is_null() || iid.is_null() || out.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            out.write(GuestPtr::null());
            unmarshal(&marshal::read_free(stream)?, &iid.read())?.give(out);
            OK
        }
        fn release_marshal_data(s, stream: GuestPtr<IStream>) {
            if stream.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            release(&marshal::read_free(stream)?)
        }
        fn disconnect_object(s: Uncounted, _reserved: u32) {
            OK
        }
    }
}

/// Whether `object` marshals with this marshaler.
pub fn is_free(object: GuestPtr<IUnknown>) -> bool {
    object.query::<IMarshal>().is_ok_and(|m| Shared::<FreeMarshaler>::of_ptr(m.ptr()).is_some())
}

// ------------------------------------------------------------ the data

/// What proves that data was made in this process, so that its address is one.
fn secret() -> Result<Guid, u32> {
    static SECRET: RwLock<Option<Guid>> = RwLock::new(None);
    let known = {
        let secret = SECRET.read();
        *secret
    };
    if let Some(known) = known {
        return Ok(known);
    }
    let new = guid::random().ok_or(hr::E_UNEXPECTED)?;
    let mut secret = SECRET.write();
    Ok(*secret.get_or_insert(new))
}

/// The data for interface `iid` of `object` and `flags`, a `MSHLFLAGS`; and the
/// reference that it has once it is [`written`].
pub fn data(object: GuestPtr<IUnknown>, iid: &Guid, flags: u32) -> Result<(FreeData, Com<IUnknown>), u32> {
    let object = object.query_as(iid)?;
    Ok((FreeData { flags, object: object.ptr().addr(), secret: secret()? }, object))
}

/// `data` is in the stream, and has its reference: weak data none (native run
/// D1, 52144094260).
pub fn written(data: &FreeData, object: Com<IUnknown>) {
    if data.has_reference() {
        let _the_data_s = object.into_raw();
    }
}

/// The interface pointer in `data`.
fn object(data: &FreeData) -> Result<GuestPtr<IUnknown>, u32> {
    let object = GuestPtr::new(data.object);
    if data.secret != secret()? || object.is_null() {
        return Err(hr::RPC_E_INVALID_OBJREF);
    }
    Ok(object)
}

/// Interface `iid` of the object in `data`; normal data is used up.
pub fn unmarshal(data: &FreeData, iid: &Guid) -> Result<Com<IUnknown>, u32> {
    let object = object(data)?;
    let _the_data_s = if data.is_table() { None } else { Com::from_raw(object) };
    object.query_as(iid)
}

/// The data is not used any more.
pub fn release(data: &FreeData) -> Answer {
    let object = object(data)?;
    if data.has_reference() {
        drop(Com::from_raw(object));
    }
    OK
}

/// `HRESULT CoCreateFreeThreadedMarshaler(LPUNKNOWN punkOuter, LPUNKNOWN *ppunkMarshal)`
#[unsafe(no_mangle)]
pub extern "system" fn CoCreateFreeThreadedMarshaler(
    outer: GuestPtr<IUnknown>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    code(create(FreeMarshaler { outer }).and_then(|marshaler| {
        marshaler.into_com::<IUnknown>().give(out);
        OK
    }))
}
