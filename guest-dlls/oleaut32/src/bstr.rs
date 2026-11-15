//! BSTRs (D321, run r5's bstr family): process-heap blocks in
//! `com::bstr`'s layout, the length 4 bytes before the string.

use com::bstr::{HEADER, block_size};
use guest_common::ptr::{self, read_u32, read_u64, write_u32, write_u64};

use crate::imports as k;

fn heap() -> u64 {
    k::GetProcessHeap()
}

/// A BSTR of `bytes` bytes copied from `src` (`copy` of them; 0 copies
/// nothing), NUL-terminated; 0 if it cannot be.
pub fn make(src: u64, bytes: u64, copy: u64) -> u64 {
    let Some(size) = block_size(bytes) else { return 0 };
    let b = k::RtlAllocateHeap(heap(), 0x8, size);
    if b == 0 {
        return 0;
    }
    write_u32(b + 4, bytes as u32);
    let p = b + HEADER;
    if src != 0 && copy > 0 {
        ptr::copy(p, src, copy.min(bytes));
    }
    ptr::write_u16(p + bytes, 0);
    p
}

pub fn free(p: u64) {
    if p != 0 {
        k::RtlFreeHeap(heap(), 0, p - HEADER);
    }
}

pub fn byte_len(p: u64) -> u32 {
    if p == 0 { 0 } else { read_u32(p - 4) }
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
        for (i, &u) in s.iter().enumerate() {
            ptr::write_u16(p + 2 * i as u64, u);
        }
    }
    p
}

/// `BSTR SysAllocString(const OLECHAR *psz)`
pub extern "system" fn SysAllocString(s: u64) -> u64 {
    if s == 0 {
        return 0;
    }
    let n = 2 * ptr::wcslen(s) as u64;
    make(s, n, n)
}

/// `BSTR SysAllocStringLen(const OLECHAR *strIn, UINT ui)`
pub extern "system" fn SysAllocStringLen(s: u64, n: u32) -> u64 {
    let bytes = 2 * u64::from(n);
    make(s, bytes, bytes)
}

/// `BSTR SysAllocStringByteLen(LPCSTR psz, UINT len)`
pub extern "system" fn SysAllocStringByteLen(s: u64, n: u32) -> u64 {
    make(s, u64::from(n), u64::from(n))
}

/// `void SysFreeString(BSTR bstrString)`
pub extern "system" fn SysFreeString(p: u64) {
    free(p);
}

/// `UINT SysStringLen(BSTR pbstr)`
pub extern "system" fn SysStringLen(p: u64) -> u32 {
    byte_len(p) / 2
}

/// `UINT SysStringByteLen(BSTR bstr)`
pub extern "system" fn SysStringByteLen(p: u64) -> u32 {
    byte_len(p)
}

/// `INT SysReAllocString(BSTR *pbstr, const OLECHAR *psz)`: NULL frees and
/// stores NULL; the source may lie in the old string. A NULL `pbstr`
/// faults, as on Windows.
pub extern "system" fn SysReAllocString(pb: u64, s: u64) -> i32 {
    let old = read_u64(pb);
    if s == 0 {
        free(old);
        write_u64(pb, 0);
        return 1;
    }
    let new = SysAllocString(s);
    if new == 0 {
        return 0;
    }
    free(old);
    write_u64(pb, new);
    1
}

/// `INT SysReAllocStringLen(BSTR *pbstr, const OLECHAR *psz, unsigned int len)`:
/// a NULL source keeps the old content up to `len`.
pub extern "system" fn SysReAllocStringLen(pb: u64, s: u64, n: u32) -> i32 {
    let old = read_u64(pb);
    let bytes = 2 * u64::from(n);
    let new = if s == 0 { make(old, bytes, u64::from(byte_len(old))) } else { make(s, bytes, bytes) };
    if new == 0 {
        return 0;
    }
    free(old);
    write_u64(pb, new);
    1
}
