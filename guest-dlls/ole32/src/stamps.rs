//! What OLE notes in an object's storage or stream: its class, its user
//! type and clipboard format, whether it is a link or to be converted
//! (D1318, D1482; the streams' formats are `ole_core::oleds`').

use com::hr;
use guest_common::com::{Com, Guid, IMoniker, IOleObject, ISequentialStream, IStorage, IStream, received, stream_seek};
use guest_common::object::{Answer, OK, check, code};
use nt_types::abi::StatStg;
use ole_core::doc;
use ole_core::oleds::{self, CompObj, FLAG_CONVERT, Format, Ole, UserType};

use crate::base::{self, HEAP, Vector, Wide, append, handed, place, push, taken, task_text, text, to_bytes, to_units};
use crate::imports::{self as k, CoTaskBlock};
use crate::ptr::{GuestPtr, start_of_mut};
use crate::storage::write_all;

const CP_ACP: u32 = 0;
const STATFLAG_NONAME: u32 = 1;
pub const READ: u32 = doc::STGM_READ | doc::STGM_SHARE_EXCLUSIVE;
pub const CHANGE: u32 = doc::STGM_READWRITE | doc::STGM_SHARE_EXCLUSIVE;
pub const REPLACE: u32 = CHANGE | doc::STGM_CREATE;

/// Read up to `buf`'s size: how many bytes there were.
fn read_some(stream: GuestPtr<ISequentialStream>, buf: &mut [u8]) -> Result<usize, u32> {
    let mut done = 0;
    while done < buf.len() {
        let mut got = 0u32;
        let left = buf.len() - done;
        check(stream.read_bytes(start_of_mut(&mut buf[done..]), left as u32, GuestPtr::of(&mut got)))?;
        if got == 0 {
            break;
        }
        done += (got as usize).min(left);
    }
    Ok(done)
}

/// Read all of `buf`; `STG_E_READFAULT` when the stream ends before.
pub fn read_all(stream: GuestPtr<IStream>, buf: &mut [u8]) -> Result<(), u32> {
    if read_some(stream.base(), buf)? < buf.len() { Err(hr::STG_E_READFAULT) } else { Ok(()) }
}

/// The rest of the stream. What it says of its own size is not believed:
/// the memory grows with what was read.
pub fn read_rest(stream: GuestPtr<IStream>) -> Result<Vector<u8>, u32> {
    let mut v = Vector::new_in(HEAP);
    let mut buf = base::zeroed(4096)?;
    loop {
        let n = read_some(stream.base(), &mut buf)?;
        append(&mut v, &buf[..n])?;
        if n < buf.len() {
            return Ok(v);
        }
    }
}

/// Go to byte `at` of the stream.
pub fn go_to(stream: GuestPtr<IStream>, at: u64) -> Result<(), u32> {
    check(stream.seek(at as i64, stream_seek::SET, GuestPtr::null())).map(|_| ())
}

pub fn open_stream(storage: GuestPtr<IStorage>, name: &Wide, mode: u32) -> Result<Com<IStream>, u32> {
    received(|out| storage.open_stream(name.ptr(), GuestPtr::null(), mode, 0, out))
}

/// Stream `name` with `data` and nothing else.
pub fn put_stream(storage: GuestPtr<IStorage>, name: &Wide, data: &[u8]) -> Result<(), u32> {
    let s = received(|out| storage.create_stream(name.ptr(), REPLACE, 0, 0, out))?;
    write_all(s.ptr().base(), data).map(|_| ())
}

// ------------------------------------------------------------ classes

pub fn class_of_storage(storage: GuestPtr<IStorage>) -> Result<Guid, u32> {
    let mut st = StatStg::default();
    check(storage.stat(GuestPtr::of(&mut st), STATFLAG_NONAME))?;
    Ok(st.clsid.to_bytes())
}

/// `HRESULT ReadClassStg(LPSTORAGE pStg, CLSID *pclsid)`
#[unsafe(no_mangle)]
pub extern "system" fn ReadClassStg(storage: GuestPtr<IStorage>, clsid: GuestPtr<Guid>) -> u32 {
    if storage.is_null() || clsid.is_null() {
        return hr::E_INVALIDARG;
    }
    match class_of_storage(storage) {
        Ok(c) => {
            clsid.write(c);
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// `HRESULT WriteClassStg(LPSTORAGE pStg, REFCLSID rclsid)`: what
/// `SetClass` answers, also for a NULL class. The answer for a NULL storage
/// is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn WriteClassStg(storage: GuestPtr<IStorage>, clsid: GuestPtr<Guid>) -> u32 {
    if storage.is_null() { hr::E_INVALIDARG } else { storage.set_class(clsid) }
}

pub fn class_in_stream(stream: GuestPtr<IStream>) -> Result<Guid, u32> {
    let mut c = [0; 16];
    read_all(stream, &mut c)?;
    Ok(c)
}

/// `HRESULT ReadClassStm(LPSTREAM pStm, CLSID *pclsid)`: a stream that ends
/// before is `STG_E_READFAULT`, with `CLSID_NULL`.
#[unsafe(no_mangle)]
pub extern "system" fn ReadClassStm(stream: GuestPtr<IStream>, clsid: GuestPtr<Guid>) -> u32 {
    if stream.is_null() || clsid.is_null() {
        return hr::E_INVALIDARG;
    }
    clsid.write([0; 16]);
    match class_in_stream(stream) {
        Ok(c) => {
            clsid.write(c);
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// `HRESULT WriteClassStm(LPSTREAM pStm, REFCLSID rclsid)`
#[unsafe(no_mangle)]
pub extern "system" fn WriteClassStm(stream: GuestPtr<IStream>, clsid: GuestPtr<Guid>) -> u32 {
    if stream.is_null() || clsid.is_null() {
        return hr::E_INVALIDARG;
    }
    write_all(stream.base(), &clsid.read()).map_or_else(|e| e, |_| hr::S_OK)
}

// ------------------------------------------------------------ user type and format

/// The name of clipboard format `cf`, when it is a registered one.
pub fn format_name(cf: u32) -> Result<Option<Vector<u16>>, u32> {
    if cf < 0xC000 {
        return Ok(None);
    }
    let mut buf = [0u16; 256];
    let n = k::GetClipboardFormatNameW(cf, start_of_mut(&mut buf), 256);
    if n <= 0 {
        return Err(hr::DV_E_CLIPFORMAT);
    }
    base::copied(&buf[..n as usize]).map(Some)
}

/// The format named `name`, registered now if nobody did.
pub fn format_of(name: &[u8]) -> Result<u32, u32> {
    let name = Wide::of(&to_units(CP_ACP, name)?)?;
    match k::RegisterClipboardFormatW(name.ptr()) {
        0 => Err(hr::DV_E_CLIPFORMAT),
        cf => Ok(cf),
    }
}

/// The ProgID of `clsid`, empty when it has none.
fn prog_id(clsid: &Guid) -> Result<Vector<u16>, u32> {
    let (mut c, mut out) = (*clsid, GuestPtr::null());
    if k::ProgIDFromCLSID(GuestPtr::of(&mut c), GuestPtr::of(&mut out)) != hr::S_OK {
        return Ok(Vector::new_in(HEAP));
    }
    match taken(out) {
        Some(id) => text(place(&id)),
        None => Ok(Vector::new_in(HEAP)),
    }
}

/// `HRESULT WriteFmtUserTypeStg(LPSTORAGE pstg, CLIPFORMAT cf, LPOLESTR
/// lpszUserType)`
#[unsafe(no_mangle)]
pub extern "system" fn WriteFmtUserTypeStg(storage: GuestPtr<IStorage>, cf: u16, user: GuestPtr<u16>) -> u32 {
    if storage.is_null() || user.is_null() {
        return hr::E_INVALIDARG;
    }
    match text(user).and_then(|u| write_user_type(storage, u32::from(cf), &u)) {
        Ok(()) => hr::S_OK,
        Err(e) => e,
    }
}

pub fn write_user_type(storage: GuestPtr<IStorage>, cf: u32, user: &[u16]) -> Result<(), u32> {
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
    put_stream(storage, &Wide::from_str(oleds::COMP_OBJ)?, &b)
}

/// The clipboard format in `storage`, and the name of its user type.
pub fn read_user_type(storage: GuestPtr<IStorage>) -> Result<(u16, Vector<u16>), u32> {
    let s = open_stream(storage, &Wide::from_str(oleds::COMP_OBJ)?, READ)?;
    let c = CompObj::parse(&HEAP, &read_rest(s.ptr())?)?;
    let format = match &c.format {
        Format::None => 0,
        Format::Standard(f) => *f,
        Format::Named(n) => format_of(n)?,
    };
    let name = match c.user_type {
        UserType::Wide(w) => w,
        UserType::Ansi(a) => to_units(CP_ACP, &a)?,
    };
    Ok((format as u16, name))
}

/// `HRESULT ReadFmtUserTypeStg(LPSTORAGE pstg, CLIPFORMAT *pcf, LPOLESTR
/// *lplpszUserType)`
#[unsafe(no_mangle)]
pub extern "system" fn ReadFmtUserTypeStg(
    storage: GuestPtr<IStorage>,
    cf: GuestPtr<u16>,
    user: GuestPtr<GuestPtr<u16>>,
) -> u32 {
    if storage.is_null() {
        return hr::E_INVALIDARG;
    }
    let read = || {
        let (format, name) = read_user_type(storage)?;
        if !cf.is_null() {
            cf.probe_write();
        }
        if !user.is_null() {
            user.probe_write();
            user.write(handed(task_text(&name)?));
        }
        if !cf.is_null() {
            cf.write(format);
        }
        OK
    };
    code(read())
}

// ------------------------------------------------------------ "\1Ole"

/// `HRESULT GetConvertStg(LPSTORAGE pStg)`: `S_OK` when the object is to be
/// converted, `S_FALSE` when not.
#[unsafe(no_mangle)]
pub extern "system" fn GetConvertStg(storage: GuestPtr<IStorage>) -> u32 {
    if storage.is_null() {
        return hr::E_INVALIDARG;
    }
    code(converts(storage).map(|c| u32::from(!c)))
}

/// The stream that says what the object in `storage` is.
fn ole_stream(storage: GuestPtr<IStorage>, mode: u32) -> Result<Com<IStream>, u32> {
    open_stream(storage, &Wide::from_str(oleds::OLE)?, mode)
}

fn converts(storage: GuestPtr<IStorage>) -> Result<bool, u32> {
    let s = ole_stream(storage, READ)?;
    Ok(Ole::parse(&read_rest(s.ptr())?)?.flags & FLAG_CONVERT != 0)
}

/// `HRESULT SetConvertStg(LPSTORAGE pStg, BOOL fConvert)`
#[unsafe(no_mangle)]
pub extern "system" fn SetConvertStg(storage: GuestPtr<IStorage>, convert: u32) -> u32 {
    if storage.is_null() {
        return hr::E_INVALIDARG;
    }
    let set = || {
        let old = match ole_stream(storage, READ) {
            Ok(s) => read_rest(s.ptr()),
            Err(hr::STG_E_FILENOTFOUND) => Ole::default().write(&HEAP),
            Err(e) => Err(e),
        }?;
        let mut ole = Ole::parse(&old)?;
        ole.flags = ole.flags & !FLAG_CONVERT | if convert != 0 { FLAG_CONVERT } else { 0 };
        put_stream(storage, &Wide::from_str(oleds::OLE)?, &ole.write(&HEAP)?)?;
        OK
    };
    code(set())
}

/// `HRESULT ReadOleStg(LPSTORAGE pstg, DWORD *pdwFlags, DWORD *pdwOptUpdate,
/// DWORD *pdwReserved, LPMONIKER *ppmk, LPSTREAM *ppstmOut)`: the head of
/// "\1Ole", and the stream at what follows it. Not on Learn: the arguments
/// are the old SDK's, the behaviour is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn ReadOleStg(
    storage: GuestPtr<IStorage>,
    flags: GuestPtr<u32>,
    update: GuestPtr<u32>,
    reserved: GuestPtr<u32>,
    moniker: GuestPtr<GuestPtr<IMoniker>>,
    rest: GuestPtr<GuestPtr<IStream>>,
) -> u32 {
    if storage.is_null() {
        return hr::E_INVALIDARG;
    }
    if !moniker.is_null() {
        moniker.write(GuestPtr::null());
    }
    if !rest.is_null() {
        rest.write(GuestPtr::null());
    }
    let read = || -> Answer {
        let s = ole_stream(storage, READ)?;
        let ole_bytes = read_rest(s.ptr())?;
        let ole = Ole::parse(&ole_bytes)?;
        for (out, v) in [(flags, ole.flags), (update, ole.update), (reserved, 0)] {
            if !out.is_null() {
                out.write(v);
            }
        }
        if !rest.is_null() {
            // Past the head and the reserved moniker.
            go_to(s.ptr(), 20 + ole.reserved.map_or(0, <[u8]>::len) as u64)?;
            s.give(rest);
        }
        OK
    };
    code(read())
}

/// `HRESULT WriteOleStg(LPSTORAGE pstg, IOleObject *pOleObj, DWORD
/// dwReserved, LPSTREAM *ppstmOut)`: "\1Ole" of an embedded object, the bit
/// for conversion kept, and the stream at its end. Not on Learn, as
/// [`ReadOleStg`].
#[unsafe(no_mangle)]
pub extern "system" fn WriteOleStg(
    storage: GuestPtr<IStorage>,
    _object: GuestPtr<IOleObject>,
    _reserved: u32,
    rest: GuestPtr<GuestPtr<IStream>>,
) -> u32 {
    if storage.is_null() {
        return hr::E_INVALIDARG;
    }
    let write = || {
        let flags = if converts(storage).unwrap_or(false) { FLAG_CONVERT } else { 0 };
        let b = Ole { flags, ..Ole::default() }.write(&HEAP)?;
        put_stream(storage, &Wide::from_str(oleds::OLE)?, &b)?;
        if !rest.is_null() {
            let s = ole_stream(storage, CHANGE)?;
            go_to(s.ptr(), b.len() as u64)?;
            s.give(rest);
        }
        OK
    };
    code(write())
}

// ------------------------------------------------------------ texts in streams

/// `HRESULT ReadStringStream(LPSTREAM pstm, LPOLESTR *ppsz)`: a count of
/// characters with the NUL, and those characters; a count of 0 is no text.
/// Not on Learn: inferred from [MS-OLEDS]'s LengthPrefixedUnicodeString.
#[unsafe(no_mangle)]
pub extern "system" fn ReadStringStream(stream: GuestPtr<IStream>, out: GuestPtr<GuestPtr<u16>>) -> u32 {
    if stream.is_null() || out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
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
        out.write(handed(CoTaskBlock::from_units(units).ok_or(hr::E_OUTOFMEMORY)?));
        OK
    };
    code(read())
}

/// `HRESULT WriteStringStream(LPSTREAM pstm, LPCOLESTR psz)`: what
/// [`ReadStringStream`] reads; NULL is a count of 0.
#[unsafe(no_mangle)]
pub extern "system" fn WriteStringStream(stream: GuestPtr<IStream>, s: GuestPtr<u16>) -> u32 {
    if stream.is_null() {
        return hr::E_INVALIDARG;
    }
    let write = || {
        let mut b = Vector::new_in(HEAP);
        if s.is_null() {
            append(&mut b, &[0; 4])?;
        } else {
            let mut t = text(s)?;
            push(&mut t, 0)?;
            append(&mut b, &(t.len() as u32).to_le_bytes())?;
            for c in &t {
                append(&mut b, &c.to_le_bytes())?;
            }
        }
        write_all(stream.base(), &b)?;
        OK
    };
    code(write())
}
