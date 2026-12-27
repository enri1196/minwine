//! What OLE notes in an object's storage or stream: its class, its user
//! type and clipboard format, whether it is a link or to be converted
//! (D1318; the streams' formats are `ole_core::oleds`').

use com::hr;
use guest_common::invoke;
use guest_common::object::{self, Answer, Com, OK, read_guid, received, write_guid};
use guest_common::ptr::Arg64;
use nt_types::Ptr;
use nt_types::abi::{ISequentialStreamVtbl, IStorageVtbl, IStreamVtbl, StatStg};
use ole_core::doc;
use ole_core::oleds::{self, CompObj, FLAG_CONVERT, Format, Ole, UserType};

use crate::base::{self, HEAP, Vector, append, task_text, text, to_bytes, to_units, with_nul};
use crate::imports::{self as k, CoTaskBlock};
use crate::ptr::{self, addr_of};
use crate::storage::write_all;

const CP_ACP: u32 = 0;
const STATFLAG_NONAME: u32 = 1;
pub const READ: u32 = doc::STGM_READ | doc::STGM_SHARE_EXCLUSIVE;
pub const CHANGE: u32 = doc::STGM_READWRITE | doc::STGM_SHARE_EXCLUSIVE;
pub const REPLACE: u32 = CHANGE | doc::STGM_CREATE;

/// Read up to `buf`'s size: how many bytes there were.
pub fn read_some(stream: u64, buf: &mut [u8]) -> Result<usize, u32> {
    let mut done = 0;
    while done < buf.len() {
        let mut got = 0u32;
        let to = buf[done..].as_mut_ptr() as u64;
        invoke!(stream, ISequentialStreamVtbl.read(to, (buf.len() - done) as u32, addr_of(&mut got)))?;
        if got == 0 {
            break;
        }
        done += (got as usize).min(buf.len() - done);
    }
    Ok(done)
}

/// Read all of `buf`; `STG_E_READFAULT` when the stream ends before.
pub fn read_all(stream: u64, buf: &mut [u8]) -> Result<(), u32> {
    if read_some(stream, buf)? < buf.len() { Err(hr::STG_E_READFAULT) } else { Ok(()) }
}

/// The rest of the stream. What it says of its own size is not believed:
/// the memory grows with what was read.
pub fn read_rest(stream: u64) -> Result<Vector<u8>, u32> {
    let mut v = Vector::new_in(HEAP);
    let mut buf = base::zeroed(4096)?;
    loop {
        let n = read_some(stream, &mut buf)?;
        append(&mut v, &buf[..n])?;
        if n < buf.len() {
            return Ok(v);
        }
    }
}

fn named(name: &str) -> [u16; 32] {
    let mut v = [0; 32];
    for (d, c) in v.iter_mut().zip(name.bytes()) {
        *d = u16::from(c);
    }
    v
}

pub fn open_stream(storage: u64, name: &str, mode: u32) -> Result<Com, u32> {
    open_named(storage, &mut named(name), mode)
}

pub fn open_named(storage: u64, name: &mut [u16; 32], mode: u32) -> Result<Com, u32> {
    let name = addr_of(name);
    received(|p| invoke!(storage, IStorageVtbl.open_stream(name, 0u64, mode, 0u32, p)))
}

/// Stream `name` with `data` and nothing else.
pub fn put_stream(storage: u64, name: &str, data: &[u8]) -> Result<(), u32> {
    put_named(storage, &mut named(name), data)
}

pub fn put_named(storage: u64, name: &mut [u16; 32], data: &[u8]) -> Result<(), u32> {
    let name = addr_of(name);
    let s = received(|p| invoke!(storage, IStorageVtbl.create_stream(name, REPLACE, 0u32, 0u32, p)))?;
    write_all(s.addr(), data).map(|_| ())
}

// ------------------------------------------------------------ classes

pub fn class_of_storage(storage: u64) -> Result<[u8; 16], u32> {
    let mut st = StatStg::default();
    invoke!(storage, IStorageVtbl.stat(addr_of(&mut st), STATFLAG_NONAME))?;
    Ok(st.clsid.to_bytes())
}

/// `HRESULT ReadClassStg(LPSTORAGE pStg, CLSID *pclsid)`
#[unsafe(no_mangle)]
pub extern "system" fn ReadClassStg(storage: Ptr, clsid: Ptr) -> u32 {
    let (storage, clsid) = (nt_types::wide(storage), nt_types::wide(clsid));
    if storage == 0 || clsid == 0 {
        return hr::E_INVALIDARG;
    }
    match class_of_storage(storage) {
        Ok(c) => {
            write_guid(clsid, &c);
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// `HRESULT WriteClassStg(LPSTORAGE pStg, REFCLSID rclsid)`: what
/// `SetClass` answers, also for a NULL class. The answer for a NULL storage
/// is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn WriteClassStg(storage: Ptr, clsid: Ptr) -> u32 {
    let (storage, clsid) = (nt_types::wide(storage), nt_types::wide(clsid));
    if storage == 0 {
        return hr::E_INVALIDARG;
    }
    object::code(invoke!(storage, IStorageVtbl.set_class(clsid)))
}

pub fn class_in_stream(stream: u64) -> Result<[u8; 16], u32> {
    let mut c = [0; 16];
    read_all(stream, &mut c)?;
    Ok(c)
}

/// `HRESULT ReadClassStm(LPSTREAM pStm, CLSID *pclsid)`: a stream that ends
/// before is `STG_E_READFAULT`, with `CLSID_NULL`.
#[unsafe(no_mangle)]
pub extern "system" fn ReadClassStm(stream: Ptr, clsid: Ptr) -> u32 {
    let (stream, clsid) = (nt_types::wide(stream), nt_types::wide(clsid));
    if stream == 0 || clsid == 0 {
        return hr::E_INVALIDARG;
    }
    write_guid(clsid, &[0; 16]);
    match class_in_stream(stream) {
        Ok(c) => {
            write_guid(clsid, &c);
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// `HRESULT WriteClassStm(LPSTREAM pStm, REFCLSID rclsid)`
#[unsafe(no_mangle)]
pub extern "system" fn WriteClassStm(stream: Ptr, clsid: Ptr) -> u32 {
    let (stream, clsid) = (nt_types::wide(stream), nt_types::wide(clsid));
    if stream == 0 || clsid == 0 {
        return hr::E_INVALIDARG;
    }
    write_all(stream, &read_guid(clsid)).map_or_else(|e| e, |_| hr::S_OK)
}

// ------------------------------------------------------------ user type and format

/// The name of clipboard format `cf`, when it is a registered one.
pub fn format_name(cf: u32) -> Result<Option<Vector<u16>>, u32> {
    if cf < 0xC000 {
        return Ok(None);
    }
    let mut buf = [0u16; 256];
    let n = k::GetClipboardFormatNameW(cf, addr_of(&mut buf), 256);
    if n <= 0 {
        return Err(hr::DV_E_CLIPFORMAT);
    }
    base::copied(&buf[..n as usize]).map(Some)
}

/// The format named `name`, registered now if nobody did.
pub fn format_of(name: &[u8]) -> Result<u32, u32> {
    let name = with_nul(&to_units(CP_ACP, name)?)?;
    match k::RegisterClipboardFormatW(name.as_ptr() as u64) {
        0 => Err(hr::DV_E_CLIPFORMAT),
        cf => Ok(cf),
    }
}

/// The ProgID of `clsid`, empty when it has none.
pub fn prog_id(clsid: &[u8; 16]) -> Result<Vector<u16>, u32> {
    let (mut c, mut out): (_, Ptr) = (*clsid, 0);
    if k::ProgIDFromCLSID(addr_of(&mut c), addr_of(&mut out)) != hr::S_OK {
        return Ok(Vector::new_in(HEAP));
    }
    let Some(b) = CoTaskBlock::from_raw(nt_types::wide(out)) else { return Ok(Vector::new_in(HEAP)) };
    text(b.addr())
}

/// `HRESULT WriteFmtUserTypeStg(LPSTORAGE pstg, CLIPFORMAT cf, LPOLESTR
/// lpszUserType)`
#[unsafe(no_mangle)]
pub extern "system" fn WriteFmtUserTypeStg(storage: Ptr, cf: u16, user: Ptr) -> u32 {
    let (storage, user) = (nt_types::wide(storage), nt_types::wide(user));
    if storage == 0 || user == 0 {
        return hr::E_INVALIDARG;
    }
    match text(user).and_then(|u| write_user_type(storage, u32::from(cf), &u)) {
        Ok(()) => hr::S_OK,
        Err(e) => e,
    }
}

pub fn write_user_type(storage: u64, cf: u32, user: &[u16]) -> Result<(), u32> {
    let clsid = class_of_storage(storage)?;
    let prog = prog_id(&clsid)?;
    let (user_a, prog_a) = (to_bytes(CP_ACP, user)?, to_bytes(CP_ACP, &prog)?);
    let name = format_name(cf)?;
    let name_a = name.as_deref().map(|n| to_bytes(CP_ACP, n)).transpose()?;
    let standard = || if cf == 0 { (Format::None, Format::None) } else { (Format::Standard(cf), Format::Standard(cf)) };
    let (ansi, wide) = match (&name_a, &name) {
        (Some(a), Some(w)) => (Format::Named(&a[..]), Format::Named(&w[..])),
        _ => standard(),
    };
    let b = oleds::write_comp_obj(&HEAP, &clsid, (&user_a, &ansi, &prog_a), (user, &wide, &prog))?;
    put_stream(storage, oleds::COMP_OBJ, &b)
}

/// `HRESULT ReadFmtUserTypeStg(LPSTORAGE pstg, CLIPFORMAT *pcf, LPOLESTR
/// *lplpszUserType)`
#[unsafe(no_mangle)]
pub extern "system" fn ReadFmtUserTypeStg(storage: Ptr, cf: Ptr, user: Ptr) -> u32 {
    let (storage, cf, user) = (nt_types::wide(storage), nt_types::wide(cf), nt_types::wide(user));
    if storage == 0 {
        return hr::E_INVALIDARG;
    }
    let read = || {
        let s = open_stream(storage, oleds::COMP_OBJ, READ)?;
        let c = CompObj::parse(&HEAP, &read_rest(s.addr())?)?;
        let format = match &c.format {
            Format::None => 0,
            Format::Standard(f) => *f,
            Format::Named(n) => format_of(n)?,
        };
        let name = match c.user_type {
            _ if user == 0 => 0,
            UserType::Wide(w) => task_text(&w)?,
            UserType::Ansi(a) => task_text(&to_units(CP_ACP, &a)?)?,
        };
        if cf != 0 {
            ptr::write_u16(cf, format as u16);
        }
        if user != 0 {
            ptr::write_ptr(user, name);
        }
        OK
    };
    object::code(read())
}

// ------------------------------------------------------------ "\1Ole"

/// `HRESULT GetConvertStg(LPSTORAGE pStg)`: `S_OK` when the object is to be
/// converted, `S_FALSE` when not.
#[unsafe(no_mangle)]
pub extern "system" fn GetConvertStg(storage: Ptr) -> u32 {
    let storage = nt_types::wide(storage);
    if storage == 0 {
        return hr::E_INVALIDARG;
    }
    object::code(converts(storage).map(|c| u32::from(!c)))
}

pub fn converts(storage: u64) -> Result<bool, u32> {
    let s = open_stream(storage, oleds::OLE, READ)?;
    Ok(Ole::parse(&read_rest(s.addr())?)?.flags & FLAG_CONVERT != 0)
}

/// `HRESULT SetConvertStg(LPSTORAGE pStg, BOOL fConvert)`
#[unsafe(no_mangle)]
pub extern "system" fn SetConvertStg(storage: Ptr, convert: u32) -> u32 {
    let storage = nt_types::wide(storage);
    if storage == 0 {
        return hr::E_INVALIDARG;
    }
    let old = match open_stream(storage, oleds::OLE, READ) {
        Ok(s) => read_rest(s.addr()),
        Err(hr::STG_E_FILENOTFOUND) => Ole::default().write(&HEAP),
        Err(e) => Err(e),
    };
    let set = || {
        let old = old?;
        let mut ole = Ole::parse(&old)?;
        ole.flags = ole.flags & !FLAG_CONVERT | if convert != 0 { FLAG_CONVERT } else { 0 };
        put_stream(storage, oleds::OLE, &ole.write(&HEAP)?)?;
        OK
    };
    object::code(set())
}

/// `HRESULT ReadOleStg(LPSTORAGE pstg, DWORD *pdwFlags, DWORD *pdwOptUpdate,
/// DWORD *pdwReserved, LPMONIKER *ppmk, LPSTREAM *ppstmOut)`: the head of
/// "\1Ole", and the stream at what follows it. Not on Learn: the arguments
/// are the old SDK's, the behaviour is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn ReadOleStg(
    storage: Ptr,
    flags: Ptr,
    update: Ptr,
    reserved: Ptr,
    moniker: Ptr,
    rest: Ptr,
) -> u32 {
    let storage = nt_types::wide(storage);
    if storage == 0 {
        return hr::E_INVALIDARG;
    }
    for out in [moniker, rest] {
        if out != 0 {
            ptr::write_ptr(nt_types::wide(out), 0);
        }
    }
    let read = || -> Answer {
        let s = open_stream(storage, oleds::OLE, READ)?;
        let ole_bytes = read_rest(s.addr())?;
        let ole = Ole::parse(&ole_bytes)?;
        for (out, v) in [(flags, ole.flags), (update, ole.update), (reserved, 0)] {
            if out != 0 {
                ptr::write_u32(nt_types::wide(out), v);
            }
        }
        if rest != 0 {
            // Past the head and the reserved moniker.
            let at = 20 + ole.reserved.map_or(0, <[u8]>::len) as u64;
            invoke!(s.addr(), IStreamVtbl.seek(Arg64(at), 0u32, 0u64))?;
            s.give(nt_types::wide(rest));
        }
        OK
    };
    object::code(read())
}

/// `HRESULT WriteOleStg(LPSTORAGE pstg, IOleObject *pOleObj, DWORD
/// dwReserved, LPSTREAM *ppstmOut)`: "\1Ole" of an embedded object, the bit
/// for conversion kept, and the stream at its end. Not on Learn, as
/// [`ReadOleStg`].
#[unsafe(no_mangle)]
pub extern "system" fn WriteOleStg(storage: Ptr, _object: Ptr, _reserved: u32, rest: Ptr) -> u32 {
    let (storage, rest) = (nt_types::wide(storage), nt_types::wide(rest));
    if storage == 0 {
        return hr::E_INVALIDARG;
    }
    let write = || {
        let flags = if converts(storage).unwrap_or(false) { FLAG_CONVERT } else { 0 };
        let b = Ole { flags, ..Ole::default() }.write(&HEAP)?;
        put_stream(storage, oleds::OLE, &b)?;
        if rest != 0 {
            let s = open_stream(storage, oleds::OLE, CHANGE)?;
            invoke!(s.addr(), IStreamVtbl.seek(Arg64(b.len() as u64), 0u32, 0u64))?;
            s.give(rest);
        }
        OK
    };
    object::code(write())
}

// ------------------------------------------------------------ texts in streams

/// `HRESULT ReadStringStream(LPSTREAM pstm, LPOLESTR *ppsz)`: a count of
/// characters with the NUL, and those characters; a count of 0 is no text.
/// Not on Learn: inferred from [MS-OLEDS]'s LengthPrefixedUnicodeString.
#[unsafe(no_mangle)]
pub extern "system" fn ReadStringStream(stream: Ptr, out: Ptr) -> u32 {
    let (stream, out) = (nt_types::wide(stream), nt_types::wide(out));
    if stream == 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    ptr::write_ptr(out, 0);
    let read = || {
        let mut n = [0; 4];
        read_all(stream, &mut n)?;
        let mut left = u64::from(u32::from_le_bytes(n)) * 2;
        if left == 0 {
            return OK;
        }
        let mut b = Vector::new_in(HEAP);
        let mut buf = [0; 1024];
        while left > 0 {
            let n = left.min(1024) as usize;
            read_all(stream, &mut buf[..n])?;
            append(&mut b, &buf[..n])?;
            left -= n as u64;
        }
        let units = b.as_chunks().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&c| c != 0);
        let t = CoTaskBlock::from_units(units).ok_or(hr::E_OUTOFMEMORY)?;
        ptr::write_ptr(out, t.into_raw());
        OK
    };
    object::code(read())
}

/// `HRESULT WriteStringStream(LPSTREAM pstm, LPCOLESTR psz)`: what
/// [`ReadStringStream`] reads; NULL is a count of 0.
#[unsafe(no_mangle)]
pub extern "system" fn WriteStringStream(stream: Ptr, s: Ptr) -> u32 {
    let (stream, s) = (nt_types::wide(stream), nt_types::wide(s));
    if stream == 0 {
        return hr::E_INVALIDARG;
    }
    let write = || {
        let mut b = Vector::new_in(HEAP);
        if s == 0 {
            append(&mut b, &[0; 4])?;
        } else {
            let t = with_nul(&text(s)?)?;
            append(&mut b, &(t.len() as u32).to_le_bytes())?;
            for c in &t {
                append(&mut b, &c.to_le_bytes())?;
            }
        }
        write_all(stream, &b)?;
        OK
    };
    object::code(write())
}
