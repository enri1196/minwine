//! The exports that make streams, and those that read and write any stream (M11,
//! D1324, D1466).

use com::hr;
use guest_common::com::{Com, IStream, stream_seek};
use guest_common::object::{Answer, OK, check, code};
use nt_types::abi::StatStg;
use shell::stgm::{self, Refused};

use crate::handle::HKey;
use crate::imports::{CoTaskBlock, ProcessHeap};
use crate::memory::{self, Bytes};
use crate::ptr::{self, GuestPtr, GuestSlice, keeping};
use crate::text::{Text, Unit};
use crate::widths;
use crate::{file, nokey, value};

const STATFLAG_NONAME: u32 = 1;

/// The program gets the stream, and its reference.
pub fn hand_out(out: GuestPtr<GuestPtr<IStream>>, stream: Com<IStream>) {
    let stream = stream.into_raw();
    ptr::give(out, stream, || drop(Com::from_raw(stream)));
}

// ------------------------------------------------------------ new streams

/// `IStream *SHCreateMemStream(const BYTE *pInit, UINT cbInit)`: without `pInit` the
/// count is not looked at (run C38).
#[unsafe(no_mangle)]
pub extern "system" fn SHCreateMemStream(from: GuestPtr<u8>, count: u32) -> GuestPtr<IStream> {
    const STGM_READWRITE: u32 = 2;
    let from = GuestSlice::new(from, if from.is_null() { 0 } else { count as usize });
    ptr::touch(from);
    let mut bytes = Bytes::new_in(ProcessHeap::new());
    if memory::reserve(&mut bytes, from.len()).is_err() {
        return GuestPtr::null();
    }
    bytes.resize(from.len(), 0);
    from.read_into(&mut bytes);
    memory::stream(bytes, None, STGM_READWRITE).map_or(GuestPtr::null(), Com::into_raw)
}

/// `out` gets a stream over the file `path`, or NULL. It is written before the file
/// is opened, so that a bad address leaves no file open (run C37).
fn on_file<T: Unit>(
    path: GuestPtr<T>,
    mode: u32,
    accepted: Result<(), Refused>,
    (attributes, create): (u32, bool),
    out: GuestPtr<GuestPtr<IStream>>,
) -> Answer {
    if out.is_null() || path.is_null() {
        return Err(hr::E_INVALIDARG);
    }
    let path = T::measure(path);
    out.write(GuestPtr::null());
    accepted.map_err(|refused| match refused {
        Refused::Invalid => hr::E_INVALIDARG,
        Refused::Transacted => hr::STG_E_INVALIDFLAG,
    })?;
    let path: Text = T::copied(path).ok_or(hr::E_OUTOFMEMORY)?;
    hand_out(out, file::stream(path, stgm::open(mode, create, attributes), mode)?);
    OK
}

/// `HRESULT SHCreateStreamOnFileEx(PCWSTR pszFile, DWORD grfMode, DWORD dwAttributes,
/// BOOL fCreate, IStream *pstmTemplate, IStream **ppstm)`: a stream that
/// `STGM_TRANSACTED` would have to keep apart from the file until `Commit` is
/// `STG_E_INVALIDFLAG`.
#[unsafe(no_mangle)]
pub extern "system" fn SHCreateStreamOnFileEx(
    path: GuestPtr<u16>,
    mode: u32,
    attributes: u32,
    create: u32,
    _template: GuestPtr<IStream>,
    out: GuestPtr<GuestPtr<IStream>>,
) -> u32 {
    code(on_file(path, mode, stgm::accepted(mode), (attributes, create != 0), out))
}

widths! {
    /// `HRESULT SHCreateStreamOnFile(PCTSTR pszFile, DWORD grfMode, IStream **ppstm)`
    fn SHCreateStreamOnFileA/SHCreateStreamOnFileW(
        path: GuestPtr<T>, mode: u32, out: GuestPtr<GuestPtr<IStream>>,
    ) -> u32 {
        code(on_file(path, mode, stgm::accepted_by_old(mode), (0, false), out))
    }
    /// `IStream *SHOpenRegStream2(HKEY hkey, PCTSTR pszSubkey, PCTSTR pszValue, DWORD
    /// grfMode)`: NULL without the key.
    fn SHOpenRegStream2A/SHOpenRegStream2W(
        key: HKey, sub: GuestPtr<T>, name: GuestPtr<T>, mode: u32,
    ) -> GuestPtr<IStream> {
        value::open(key, sub, name, mode).map_or(GuestPtr::null(), Com::into_raw)
    }
    /// `IStream *SHOpenRegStream(HKEY hkey, PCTSTR pszSubkey, PCTSTR pszValue, DWORD
    /// grfMode)`: never NULL (runs C37 to C39).
    fn SHOpenRegStreamA/SHOpenRegStreamW(
        key: HKey, sub: GuestPtr<T>, name: GuestPtr<T>, mode: u32,
    ) -> GuestPtr<IStream> {
        value::open(key, sub, name, mode).map_or_else(nokey::stream, Com::into_raw)
    }
}

// ------------------------------------------------------------ any stream

/// A `Read` or `Write` of `count` bytes, all of them or `E_FAIL`. Another success
/// than `S_OK` passes (run C39).
fn whole(count: u32, transfer: impl FnOnce(GuestPtr<u32>) -> u32) -> Answer {
    let mut n = 0u32;
    let answer = check(transfer(GuestPtr::of(&mut n)))?;
    if n == count { Ok(answer) } else { Err(hr::E_FAIL) }
}

fn read_all(s: GuestPtr<IStream>, to: GuestPtr<u8>, count: u32) -> Answer {
    whole(count, |n| s.base().read_bytes(to, count, n))
}

/// `HRESULT IStream_Read(IStream *pstm, void *pv, ULONG cb)`
#[unsafe(no_mangle)]
pub extern "system" fn IStream_Read(s: GuestPtr<IStream>, to: GuestPtr<u8>, count: u32) -> u32 {
    code(read_all(s, to, count))
}

/// `HRESULT IStream_Write(IStream *pstm, const void *pv, ULONG cb)`
#[unsafe(no_mangle)]
pub extern "system" fn IStream_Write(s: GuestPtr<IStream>, from: GuestPtr<u8>, count: u32) -> u32 {
    code(whole(count, |n| s.base().write_bytes(from, count, n)))
}

/// `HRESULT IStream_Reset(IStream *pstm)`
#[unsafe(no_mangle)]
pub extern "system" fn IStream_Reset(s: GuestPtr<IStream>) -> u32 {
    s.seek(0, stream_seek::SET, GuestPtr::null())
}

/// `HRESULT IStream_Size(IStream *pstm, ULARGE_INTEGER *pui)`: a failure leaves the
/// answer (run C39).
#[unsafe(no_mangle)]
pub extern "system" fn IStream_Size(s: GuestPtr<IStream>, out: GuestPtr<u64>) -> u32 {
    let mut stat = StatStg::default();
    let answer = check(s.stat(GuestPtr::of(&mut stat), STATFLAG_NONAME));
    if answer.is_ok() {
        out.write(stat.size);
    }
    code(answer)
}

/// `HRESULT IStream_Copy(IStream *pstmFrom, IStream *pstmTo, DWORD cb)`: the source's
/// `CopyTo`; less than `cb` is `E_FAIL` (run C39).
#[unsafe(no_mangle)]
pub extern "system" fn IStream_Copy(from: GuestPtr<IStream>, to: GuestPtr<IStream>, count: u32) -> u32 {
    let (mut read, mut written) = (0u64, 0u64);
    let answer = check(from.copy_to(to, count.into(), GuestPtr::of(&mut read), GuestPtr::of(&mut written)));
    code(answer.and_then(|a| if written == u64::from(count) { Ok(a) } else { Err(hr::E_FAIL) }))
}

/// `HRESULT IStream_WriteStr(IStream *pstm, PCWSTR psz)`: the count of characters
/// without the NUL in 16 bits, then as many characters. 65536 of them are none, as
/// on Windows (run C39).
#[unsafe(no_mangle)]
pub extern "system" fn IStream_WriteStr(s: GuestPtr<IStream>, text: GuestPtr<u16>) -> u32 {
    let mut n = crate::text::optional(text).map_or(0, |t| t.len() as u16);
    let none = GuestPtr::null();
    let to = s.base();
    let answer = check(to.write_bytes(GuestPtr::of(&mut n).cast(), size_of::<u16>() as u32, none));
    code(answer.and_then(|_| check(to.write_bytes(text.cast(), 2 * u32::from(n), none))))
}

/// `HRESULT IStream_ReadStr(IStream *pstm, PWSTR *ppsz)`: what `IStream_WriteStr`
/// wrote, in task memory.
#[unsafe(no_mangle)]
pub extern "system" fn IStream_ReadStr(s: GuestPtr<IStream>, out: GuestPtr<GuestPtr<u16>>) -> u32 {
    out.write(GuestPtr::null());
    let read = || -> Answer {
        let mut n = 0u16;
        read_all(s, GuestPtr::of(&mut n).cast(), size_of::<u16>() as u32)?;
        let block = CoTaskBlock::new(2 * (u64::from(n) + 1)).ok_or(hr::E_OUTOFMEMORY)?;
        let (block, answer) = keeping(block, |b| read_all(s, b.ptr(), 2 * u32::from(n)));
        let answer = answer?;
        block.ptr::<u16>().add(n.into()).write(0);
        let text = block.into_ptr();
        ptr::give(out, text, || drop(CoTaskBlock::from_ptr(text)));
        Ok(answer)
    };
    code(read())
}
