//! BSTRs (D321, run r5's bstr family): process-heap blocks in
//! `com::bstr`'s layout, the length in the [`Header`] before the string
//! (D693). NULL is a BSTR too, the empty string.

use com::bstr::{HEADER, Header, block_size};
use com::hr;
use guest_common::com::BStr;
use guest_common::field;
use guest_common::object::{Answer, OK, code};
use guest_common::ptr::{self, GuestPtr, GuestSlice, start_of, wide_str};

use crate::base::touch;
use crate::imports::{self as k, HeapBlock};

/// How many bytes the BSTR `p` has.
pub fn byte_len(p: GuestPtr<BStr>) -> u32 {
    if p.is_null() { 0 } else { field!(GuestPtr::new(p.addr() - HEADER), Header.byte_len).read_once() }
}

/// The bytes of the BSTR `p`.
pub fn bytes(p: GuestPtr<BStr>) -> GuestSlice<u8> {
    GuestSlice::new(p.cast(), byte_len(p) as usize)
}

/// The text of the BSTR `p`, without a last byte that is half a unit.
pub fn units(p: GuestPtr<BStr>) -> GuestSlice<u16> {
    GuestSlice::new(p.cast(), byte_len(p) as usize / 2)
}

/// Find a bad address of the program's bytes before there is something that a
/// crash would lose, or leave locked: the first and the last one are read.
fn look_at(s: GuestSlice<u8>) {
    if let Some(last) = s.len().checked_sub(1)
        && !s.is_null()
    {
        _ = (s.ptr().read_once(), s.ptr().add(last).read_once());
    }
}

/// The same for the BSTR `p`.
pub fn look_at_text(p: GuestPtr<BStr>) {
    look_at(bytes(p));
}

/// A BSTR of this DLL's own, which is freed when it drops, until it is given
/// away. It is never NULL.
#[derive(Debug)]
pub struct Bstr(HeapBlock);

impl Bstr {
    /// A BSTR of `len` bytes, of which the first are those at `from`, as many as
    /// there are; the rest is zero, and so is the NUL.
    fn starting(len: u64, from: GuestSlice<u8>) -> Option<Bstr> {
        let size = block_size(len)?;
        let from = GuestSlice::new(from.ptr(), from.len().min(len as usize));
        look_at(from);
        let block = HeapBlock::new_zeroed(size)?;
        field!(GuestPtr::new(block.addr()), Header.byte_len).write(len as u32);
        let b = Bstr(block);
        if !from.is_null() {
            ptr::copy(b.ptr().addr(), from.ptr().addr(), from.len() as u64);
        }
        Some(b)
    }

    /// The program's text or bytes; those at NULL are zero.
    fn of_slice<T>(s: GuestSlice<T>) -> Option<Bstr> {
        let n = s.len() * size_of::<T>();
        Bstr::starting(n as u64, GuestSlice::new(s.ptr().cast(), n))
    }

    pub fn new(s: &[u16]) -> Result<Bstr, u32> {
        Bstr::of_slice(GuestSlice::new(start_of(s), s.len())).ok_or(hr::E_OUTOFMEMORY)
    }

    /// The program's `s`.
    pub fn of_bytes(s: GuestSlice<u8>) -> Result<Bstr, u32> {
        Bstr::of_slice(s).ok_or(hr::E_OUTOFMEMORY)
    }

    /// A copy of the BSTR `p`: of NULL, an empty one that is not.
    pub fn copy(p: GuestPtr<BStr>) -> Result<Bstr, u32> {
        Bstr::of_bytes(bytes(p))
    }

    /// The bytes of two BSTRs.
    pub fn joined(left: GuestPtr<BStr>, right: GuestPtr<BStr>) -> Result<Bstr, u32> {
        let (l, r) = (bytes(left), bytes(right));
        look_at(r);
        let b = Bstr::starting(l.len() as u64 + r.len() as u64, l).ok_or(hr::E_OUTOFMEMORY)?;
        ptr::copy(b.ptr().addr() + l.len() as u64, r.ptr().addr(), r.len() as u64);
        Ok(b)
    }

    /// Take over the BSTR `p`; `None` for NULL.
    pub fn from_raw(p: GuestPtr<BStr>) -> Option<Bstr> {
        if p.is_null() { None } else { HeapBlock::from_raw(p.addr() - HEADER).map(Bstr) }
    }

    pub fn ptr(&self) -> GuestPtr<BStr> {
        GuestPtr::new(self.0.addr() + HEADER)
    }

    /// The BSTR is somebody else's from now on.
    #[must_use = "nobody else frees it"]
    pub fn into_raw(self) -> GuestPtr<BStr> {
        let p = self.ptr();
        self.0.into_raw();
        p
    }

    /// Give it to the program, in its out-parameter, which was probed before
    /// this was made.
    pub fn give(self, out: GuestPtr<GuestPtr<BStr>>) {
        out.write(self.into_raw());
    }
}

/// What a function that returns a BSTR gives: NULL without memory.
fn handed(b: Option<Bstr>) -> GuestPtr<BStr> {
    b.map_or(GuestPtr::null(), Bstr::into_raw)
}

/// `BSTR SysAllocString(const OLECHAR *psz)`
pub extern "system" fn SysAllocString(s: GuestPtr<u16>) -> GuestPtr<BStr> {
    if s.is_null() { GuestPtr::null() } else { handed(Bstr::of_slice(wide_str(s))) }
}

/// `BSTR SysAllocStringLen(const OLECHAR *strIn, UINT ui)`
pub extern "system" fn SysAllocStringLen(s: GuestPtr<u16>, n: u32) -> GuestPtr<BStr> {
    let len = 2 * u64::from(n);
    handed(Bstr::starting(len, GuestSlice::new(s.cast(), len as usize)))
}

/// `BSTR SysAllocStringByteLen(LPCSTR psz, UINT len)`
pub extern "system" fn SysAllocStringByteLen(s: GuestPtr<u8>, n: u32) -> GuestPtr<BStr> {
    handed(Bstr::of_slice(GuestSlice::new(s, n as usize)))
}

/// `void SysFreeString(BSTR bstrString)`
pub extern "system" fn SysFreeString(p: GuestPtr<BStr>) {
    drop(Bstr::from_raw(p));
}

/// `UINT SysStringLen(BSTR pbstr)`
pub extern "system" fn SysStringLen(p: GuestPtr<BStr>) -> u32 {
    byte_len(p) / 2
}

/// `UINT SysStringByteLen(BSTR bstr)`
pub extern "system" fn SysStringByteLen(p: GuestPtr<BStr>) -> u32 {
    byte_len(p)
}

/// Put `new` in the program's variable and free what was there. The callers have
/// probed the variable before `new` was made: one that cannot be written keeps a
/// text that is good (D1489).
fn exchange(at: GuestPtr<GuestPtr<BStr>>, old: GuestPtr<BStr>, new: Option<Bstr>) -> i32 {
    at.write(handed(new));
    drop(Bstr::from_raw(old));
    1
}

/// `INT SysReAllocString(BSTR *pbstr, const OLECHAR *psz)`: NULL frees and
/// stores NULL; the source may lie in the old string. A NULL `pbstr`
/// faults, as on Windows.
pub extern "system" fn SysReAllocString(at: GuestPtr<GuestPtr<BStr>>, s: GuestPtr<u16>) -> i32 {
    touch(at);
    let old = at.read_once();
    if s.is_null() {
        return exchange(at, old, None);
    }
    Bstr::of_slice(wide_str(s)).map_or(0, |new| exchange(at, old, Some(new)))
}

/// `INT SysReAllocStringLen(BSTR *pbstr, const OLECHAR *psz, unsigned int len)`:
/// a NULL source keeps the old content up to `len`.
pub extern "system" fn SysReAllocStringLen(at: GuestPtr<GuestPtr<BStr>>, s: GuestPtr<u16>, n: u32) -> i32 {
    touch(at);
    let (old, len) = (at.read_once(), 2 * u64::from(n));
    let from = if s.is_null() { bytes(old) } else { GuestSlice::new(s.cast(), len as usize) };
    Bstr::starting(len, from).map_or(0, |new| exchange(at, old, Some(new)))
}

/// Store the BSTR that `f` makes at `out`.
pub fn give_text(out: GuestPtr<GuestPtr<BStr>>, f: impl FnOnce() -> Result<Bstr, u32>) -> Answer {
    if out.is_null() {
        return Err(hr::E_INVALIDARG);
    }
    // Before there is a text that nobody would free.
    touch(out);
    f()?.give(out);
    OK
}

/// `HRESULT VarBstrCat(BSTR bstrLeft, BSTR bstrRight, LPBSTR pbstrResult)`
pub extern "system" fn VarBstrCat(left: GuestPtr<BStr>, right: GuestPtr<BStr>, out: GuestPtr<GuestPtr<BStr>>) -> u32 {
    code(give_text(out, || Bstr::joined(left, right)))
}

/// `HRESULT VarBstrCmp(BSTR bstrLeft, BSTR bstrRight, LCID lcid, ULONG
/// dwFlags)`: VARCMP_LT (0), VARCMP_EQ (1) or VARCMP_GT (2) of
/// `CompareString` in `lcid` with `dwFlags` (Learn), NULL being the empty
/// string. By code units for `lcid` 0, and then whichever has a byte more is
/// the greater one (native run D15). `CompareString`'s error as an HRESULT.
pub extern "system" fn VarBstrCmp(left: GuestPtr<BStr>, right: GuestPtr<BStr>, lcid: u32, flags: u32) -> u32 {
    let (l, r) = (bytes(left), bytes(right));
    let whole = |s: GuestSlice<u8>| GuestSlice::<u16>::new(s.ptr().cast(), s.len() / 2);
    let (lu, ru) = (whole(l), whole(r));
    if lcid == 0 {
        return (lu.iter().cmp(ru.iter()).then(l.len().cmp(&r.len())) as i32 + 1) as u32;
    }
    if lu.is_empty() || ru.is_empty() {
        return 1 + u32::from(!lu.is_empty()) - u32::from(!ru.is_empty());
    }
    match k::CompareStringW(lcid, flags, lu.ptr(), lu.len() as i32, ru.ptr(), ru.len() as i32) {
        0 => hr::from_win32(k::GetLastError()),
        c => c as u32 - 1,
    }
}
