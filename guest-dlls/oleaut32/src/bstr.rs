//! BSTRs (D321, run r5's bstr family): process-heap blocks in
//! `com::bstr`'s layout, the length in the [`Header`] before the string
//! (D693).

use com::bstr::{HEADER, Header, block_size};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice, read_ptr, write_ptr};

use crate::imports as k;
use nt_types::Ptr;

fn heap() -> u64 {
    k::GetProcessHeap()
}

/// The header before the BSTR `p`.
fn header(p: u64) -> GuestPtr<Header> {
    GuestPtr::new(p - HEADER)
}

/// A BSTR of `bytes` bytes copied from `src` (`copy` of them; 0 copies
/// nothing), NUL-terminated; 0 if it cannot be.
pub fn make(src: u64, bytes: u64, copy: u64) -> u64 {
    let Some(size) = block_size(bytes) else { return 0 };
    let b = k::RtlAllocateHeap(heap(), 0x8, size);
    if b == 0 {
        return 0;
    }
    field!(GuestPtr::<Header>::new(b), Header.byte_len).write(bytes as u32);
    let p = b + HEADER;
    if src != 0 && copy > 0 {
        ptr::copy(p, src, copy.min(bytes));
    }
    // The NUL unit after the string's bytes (an odd count leaves it odd).
    GuestPtr::<u8>::new(p).add(bytes as usize).cast::<u16>().write(0);
    p
}

pub fn free(p: u64) {
    if p != 0 {
        k::RtlFreeHeap(heap(), 0, p - HEADER);
    }
}

pub fn byte_len(p: u64) -> u32 {
    if p == 0 { 0 } else { field!(header(p), Header.byte_len).read() }
}

/// A copy of BSTR `p` (NULL stays NULL).
pub fn dup(p: u64) -> u64 {
    if p == 0 {
        return 0;
    }
    let n = u64::from(byte_len(p));
    make(p, n, n)
}

/// A BSTR of the units `s`.
pub fn of_units(s: &[u16]) -> u64 {
    let p = make(0, 2 * s.len() as u64, 0);
    if p != 0 {
        GuestSlice::new(GuestPtr::<u16>::new(p), s.len()).copy_from(s);
    }
    p
}

/// A BSTR of this DLL's own until it is given away.
#[derive(Debug)]
pub struct Bstr(u64);

impl Bstr {
    pub fn new(s: &[u16]) -> Result<Bstr, u32> {
        Bstr::take(of_units(s)).ok_or(E_OUTOFMEMORY)
    }

    /// Take over a BSTR; `None` for NULL.
    pub fn take(p: u64) -> Option<Bstr> {
        (p != 0).then_some(Bstr(p))
    }

    pub fn addr(&self) -> u64 {
        self.0
    }

    pub fn into_raw(self) -> u64 {
        core::mem::ManuallyDrop::new(self).0
    }
}

impl Drop for Bstr {
    fn drop(&mut self) {
        free(self.0);
    }
}

/// `BSTR SysAllocString(const OLECHAR *psz)`
pub extern "system" fn SysAllocString(s: Ptr) -> u64 {
    let s = nt_types::wide(s);
    if s == 0 {
        return 0;
    }
    let n = 2 * ptr::wcslen(s) as u64;
    make(s, n, n)
}

/// `BSTR SysAllocStringLen(const OLECHAR *strIn, UINT ui)`
pub extern "system" fn SysAllocStringLen(s: Ptr, n: u32) -> u64 {
    let s = nt_types::wide(s);
    let bytes = 2 * u64::from(n);
    make(s, bytes, bytes)
}

/// `BSTR SysAllocStringByteLen(LPCSTR psz, UINT len)`
pub extern "system" fn SysAllocStringByteLen(s: Ptr, n: u32) -> u64 {
    let s = nt_types::wide(s);
    make(s, u64::from(n), u64::from(n))
}

/// `void SysFreeString(BSTR bstrString)`
pub extern "system" fn SysFreeString(p: Ptr) {
    let p = nt_types::wide(p);
    free(p);
}

/// `UINT SysStringLen(BSTR pbstr)`
pub extern "system" fn SysStringLen(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    byte_len(p) / 2
}

/// `UINT SysStringByteLen(BSTR bstr)`
pub extern "system" fn SysStringByteLen(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    byte_len(p)
}

/// `INT SysReAllocString(BSTR *pbstr, const OLECHAR *psz)`: NULL frees and
/// stores NULL; the source may lie in the old string. A NULL `pbstr`
/// faults, as on Windows.
pub extern "system" fn SysReAllocString(pb: Ptr, s: Ptr) -> i32 {
    let pb = nt_types::wide(pb);
    let s = nt_types::wide(s);
    let old = read_ptr(pb);
    if s == 0 {
        free(old);
        write_ptr(pb, 0);
        return 1;
    }
    let new = SysAllocString(nt_types::narrow(s));
    if new == 0 {
        return 0;
    }
    free(old);
    write_ptr(pb, new);
    1
}

/// `INT SysReAllocStringLen(BSTR *pbstr, const OLECHAR *psz, unsigned int len)`:
/// a NULL source keeps the old content up to `len`.
pub extern "system" fn SysReAllocStringLen(pb: Ptr, s: Ptr, n: u32) -> i32 {
    let pb = nt_types::wide(pb);
    let s = nt_types::wide(s);
    let old = read_ptr(pb);
    let bytes = 2 * u64::from(n);
    let new = if s == 0 { make(old, bytes, u64::from(byte_len(old))) } else { make(s, bytes, bytes) };
    if new == 0 {
        return 0;
    }
    free(old);
    write_ptr(pb, new);
    1
}

const S_OK: u32 = 0;
const E_INVALIDARG: u32 = 0x8007_0057;
const E_OUTOFMEMORY: u32 = 0x8007_000E;

/// The bytes of two BSTRs in a new one; NULL is the empty string.
pub fn joined(left: u64, right: u64) -> Result<Bstr, u32> {
    let (l, r) = (u64::from(byte_len(left)), u64::from(byte_len(right)));
    let b = Bstr::take(make(left, l + r, l)).ok_or(E_OUTOFMEMORY)?;
    if r > 0 {
        ptr::copy(b.addr() + l, right, r);
    }
    Ok(b)
}

/// `HRESULT VarBstrCat(BSTR bstrLeft, BSTR bstrRight, LPBSTR pbstrResult)`
pub extern "system" fn VarBstrCat(left: Ptr, right: Ptr, out: Ptr) -> u32 {
    if out == 0 {
        return E_INVALIDARG;
    }
    match joined(nt_types::wide(left), nt_types::wide(right)) {
        Ok(b) => {
            write_ptr(nt_types::wide(out), b.into_raw());
            S_OK
        }
        Err(e) => e,
    }
}

/// `HRESULT VarBstrCmp(BSTR bstrLeft, BSTR bstrRight, LCID lcid, ULONG
/// dwFlags)`: VARCMP_LT (0), VARCMP_EQ (1) or VARCMP_GT (2) of
/// `CompareString` in `lcid` with `dwFlags` (Learn), NULL being the empty
/// string. By code units for `lcid` 0 (inferred). `CompareString`'s error
/// as an HRESULT.
pub extern "system" fn VarBstrCmp(left: Ptr, right: Ptr, lcid: u32, flags: u32) -> u32 {
    let (left, right) = (nt_types::wide(left), nt_types::wide(right));
    let (l, r) = (byte_len(left) / 2, byte_len(right) / 2);
    if l == 0 || r == 0 {
        return 1 + u32::from(l > 0) - u32::from(r > 0);
    }
    if lcid == 0 {
        let units = |p: u64, n: u32| (0..n as usize).map(move |i| GuestPtr::<u16>::new(p).add(i).read());
        return (units(left, l).cmp(units(right, r)) as i32 + 1) as u32;
    }
    match k::CompareStringW(lcid, flags, left, l as i32, right, r as i32) {
        0 => 0x8007_0000 | k::GetLastError(),
        c => c as u32 - 1,
    }
}
