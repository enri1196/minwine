//! The A forms of the registry functions (M9 Task 19, D307): names and
//! string data through the process's ANSI code page (1252, D48).
//!
//! - Writes: `REG_SZ`, `REG_EXPAND_SZ` and `REG_MULTI_SZ` data is
//!   converted, and a string without its NUL gets one.
//! - Reads: the ANSI size with the NUL is reported and copied; the data is
//!   converted in the caller's buffer when the UTF-16 data fits there, and
//!   an odd trailing byte is dropped (r3 `ansi-query-w`).

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of, copy, read_u32, write_u32, write_u64};
use nt_types::abi::ValentA;
use nt_types::registry::value_type as ty;

use crate::base::Wide;
use crate::registry::{self as r, Buf, e};
use nt_types::{Ptr, SPtr};

fn is_string(t: u32) -> bool {
    matches!(t, ty::SZ | ty::EXPAND_SZ | ty::MULTI_SZ)
}

/// An ANSI name as UTF-16 (`None`: out of memory).
fn w(s: u64) -> Option<Wide> {
    Wide::from_ansi(s)
}

macro_rules! wide {
    ($($v:ident),*) => {
        $(let Some($v) = w($v) else { return e::NOT_ENOUGH_MEMORY };)*
    };
}

/// String data from the caller as UTF-16 with its NUL.
fn data_to_wide(t: u32, data: u64, size: u32) -> Option<Buf> {
    let mut b = Buf::new();
    let n = size as usize;
    // In the ANSI code page (D314).
    crate::ansi::decode(data, n, |u| {
        b.push_u16(u);
    });
    if (n == 0 || GuestPtr::<u8>::new(data).add(n - 1).read() != 0) && is_string(t) {
        b.push_u16(0);
    }
    b.reserve(b.len + 2).then_some(b)
}

/// The size string data has in ANSI: a unit each; even data without its
/// NUL gets one, odd data loses its last byte and gets none (r3
/// `ansi-query-w-nonul`, `ansi-query-w-odd`; r7).
fn ansi_len(p: u64, n: usize) -> usize {
    let u = n / 2;
    if n % 2 == 1 || (u > 0 && GuestPtr::<u16>::new(p).add(u - 1).read() == 0) { u } else { u + 1 }
}

/// Convert UTF-16 string data to ANSI at `dst` (`dst` may be `src`).
fn to_ansi(src: u64, n: usize, dst: u64) -> usize {
    let u = n / 2;
    for i in 0..u {
        let c = GuestPtr::<u16>::new(src).add(i).read();
        GuestPtr::<u8>::new(dst).add(i).write(rtl::cp1252::from_unicode(c).unwrap_or(rtl::cp1252::DEFAULT_CHAR));
    }
    let len = ansi_len(src, n);
    if len > u {
        GuestPtr::<u8>::new(dst).add(u).write(0);
    }
    len
}

/// Copy value data to a caller's A buffer: `r3`'s rules for strings.
fn put_data(t: u32, raw: u64, n: usize, data: u64, size: u64) -> u32 {
    if !is_string(t) {
        let fits = data == 0 || n <= read_u32(size) as usize;
        if size != 0 {
            write_u32(size, n as u32);
        }
        if !fits {
            return e::MORE_DATA;
        }
        if data != 0 {
            copy(data, raw, n as u64);
        }
        return e::SUCCESS;
    }
    let len = ansi_len(raw, n);
    if data == 0 {
        if size != 0 {
            write_u32(size, len as u32);
        }
        return e::SUCCESS;
    }
    let cap = read_u32(size) as usize;
    write_u32(size, len as u32);
    if n <= cap {
        // Converted in place, as Windows leaves the UTF-16 tail.
        copy(data, raw, n as u64);
        to_ansi(data, n, data);
    } else if len <= cap {
        to_ansi(raw, n, data);
    } else {
        return e::MORE_DATA;
    }
    e::SUCCESS
}

/// Copy `n` UTF-16 units as an ANSI name with its NUL to `dst` of `*cch`.
fn put_name(src: u64, n: usize, dst: u64, cch: u64) -> bool {
    if crate::base::to_ansi(src, n, dst, read_u32(cch) as usize) != n || n + 1 > read_u32(cch) as usize {
        return false;
    }
    write_u32(cch, n as u32);
    true
}

/// `LSTATUS RegOpenKeyExA(HKEY hKey, LPCSTR lpSubKey, DWORD ulOptions, REGSAM samDesired,
/// PHKEY phkResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RegOpenKeyExA(hkey: SPtr, sub: Ptr, options: u32, sam: u32, out: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let out = nt_types::wide(out);
    wide!(sub);
    r::RegOpenKeyExW(nt_types::narrow(hkey), nt_types::narrow(sub.ptr()), options, sam, nt_types::narrow(out))
}

/// `LSTATUS RegCreateKeyExA(HKEY hKey, LPCSTR lpSubKey, DWORD Reserved, LPSTR lpClass,
/// DWORD dwOptions, REGSAM samDesired, const LPSECURITY_ATTRIBUTES lpSecurityAttributes,
/// PHKEY phkResult, LPDWORD lpdwDisposition)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegCreateKeyExA(
    hkey: SPtr,
    sub: Ptr,
    reserved: u32,
    class: Ptr,
    options: u32,
    sam: u32,
    sa: Ptr,
    out: Ptr,
    disposition: Ptr,
) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let class = nt_types::wide(class);
    let sa = nt_types::wide(sa);
    let out = nt_types::wide(out);
    let disposition = nt_types::wide(disposition);
    wide!(sub, class);
    r::RegCreateKeyExW(
        nt_types::narrow(hkey),
        nt_types::narrow(sub.ptr()),
        reserved,
        nt_types::narrow(class.ptr()),
        options,
        sam,
        nt_types::narrow(sa),
        nt_types::narrow(out),
        nt_types::narrow(disposition),
    )
}

/// `LSTATUS RegDeleteKeyExA(HKEY hKey, LPCSTR lpSubKey, REGSAM samDesired, DWORD Reserved)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteKeyExA(hkey: SPtr, sub: Ptr, sam: u32, reserved: u32) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    wide!(sub);
    r::RegDeleteKeyExW(nt_types::narrow(hkey), nt_types::narrow(sub.ptr()), sam, reserved)
}

/// `LSTATUS RegDeleteTreeA(HKEY hKey, LPCSTR lpSubKey)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteTreeA(hkey: SPtr, sub: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    wide!(sub);
    r::RegDeleteTreeW(nt_types::narrow(hkey), nt_types::narrow(sub.ptr()))
}

/// `LSTATUS RegDeleteValueA(HKEY hKey, LPCSTR lpValueName)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteValueA(hkey: SPtr, name: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let name = nt_types::wide(name);
    wide!(name);
    r::RegDeleteValueW(nt_types::narrow(hkey), nt_types::narrow(name.ptr()))
}

/// `LSTATUS RegDeleteKeyValueA(HKEY hKey, LPCSTR lpSubKey, LPCSTR lpValueName)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteKeyValueA(hkey: SPtr, sub: Ptr, name: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let name = nt_types::wide(name);
    wide!(sub, name);
    r::RegDeleteKeyValueW(nt_types::narrow(hkey), nt_types::narrow(sub.ptr()), nt_types::narrow(name.ptr()))
}

/// `LSTATUS RegSetValueExA(HKEY hKey, LPCSTR lpValueName, DWORD Reserved, DWORD dwType,
/// const BYTE *lpData, DWORD cbData)`
#[unsafe(no_mangle)]
pub extern "system" fn RegSetValueExA(hkey: SPtr, name: Ptr, reserved: u32, t: u32, data: Ptr, size: u32) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let name = nt_types::wide(name);
    let data = nt_types::wide(data);
    if reserved != 0 {
        return e::INVALID_PARAMETER;
    }
    if data == 0 && size != 0 {
        return e::NOACCESS;
    }
    wide!(name);
    if !is_string(t) || data == 0 {
        return r::RegSetValueExW(
            nt_types::narrow(hkey),
            nt_types::narrow(name.ptr()),
            0,
            t,
            nt_types::narrow(data),
            size,
        );
    }
    let Some(d) = data_to_wide(t, data, size) else { return e::NOT_ENOUGH_MEMORY };
    r::RegSetValueExW(nt_types::narrow(hkey), nt_types::narrow(name.ptr()), 0, t, nt_types::narrow(d.p()), d.len as u32)
}

/// `LSTATUS RegSetKeyValueA(HKEY hKey, LPCSTR lpSubKey, LPCSTR lpValueName, DWORD dwType,
/// LPCVOID lpData, DWORD cbData)`
#[unsafe(no_mangle)]
pub extern "system" fn RegSetKeyValueA(hkey: SPtr, sub: Ptr, name: Ptr, t: u32, data: Ptr, size: u32) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let name = nt_types::wide(name);
    let data = nt_types::wide(data);
    if data == 0 && size != 0 {
        return e::NOACCESS;
    }
    wide!(sub, name);
    if !is_string(t) || data == 0 {
        return r::RegSetKeyValueW(
            nt_types::narrow(hkey),
            nt_types::narrow(sub.ptr()),
            nt_types::narrow(name.ptr()),
            t,
            nt_types::narrow(data),
            size,
        );
    }
    let Some(d) = data_to_wide(t, data, size) else { return e::NOT_ENOUGH_MEMORY };
    r::RegSetKeyValueW(
        nt_types::narrow(hkey),
        nt_types::narrow(sub.ptr()),
        nt_types::narrow(name.ptr()),
        t,
        nt_types::narrow(d.p()),
        d.len as u32,
    )
}

/// `LSTATUS RegQueryValueExA(HKEY hKey, LPCSTR lpValueName, LPDWORD lpReserved,
/// LPDWORD lpType, LPBYTE lpData, LPDWORD lpcbData)`
#[unsafe(no_mangle)]
pub extern "system" fn RegQueryValueExA(hkey: SPtr, name: Ptr, reserved: Ptr, t: Ptr, data: Ptr, size: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let name = nt_types::wide(name);
    let reserved = nt_types::wide(reserved);
    let t = nt_types::wide(t);
    let data = nt_types::wide(data);
    let size = nt_types::wide(size);
    if reserved != 0 || (data != 0 && size == 0) {
        return e::INVALID_PARAMETER;
    }
    wide!(name);
    let k = match r::key(hkey) {
        Ok(k) => k,
        Err(x) => return x,
    };
    let (vt, b, off, n) = match r::read_value(k, name.ptr()) {
        Ok(v) => v,
        Err(s) => return r::st(s),
    };
    if t != 0 {
        write_u32(t, vt);
    }
    put_data(vt, b.p() + off as u64, n, data, size)
}

/// `LSTATUS RegEnumValueA(HKEY hKey, DWORD dwIndex, LPSTR lpValueName,
/// LPDWORD lpcchValueName, LPDWORD lpReserved, LPDWORD lpType, LPBYTE lpData,
/// LPDWORD lpcbData)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegEnumValueA(
    hkey: SPtr,
    index: u32,
    name: Ptr,
    cch: Ptr,
    reserved: Ptr,
    t: Ptr,
    data: Ptr,
    size: Ptr,
) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let name = nt_types::wide(name);
    let cch = nt_types::wide(cch);
    let reserved = nt_types::wide(reserved);
    let t = nt_types::wide(t);
    let data = nt_types::wide(data);
    let size = nt_types::wide(size);
    if name == 0 || cch == 0 || reserved != 0 || (data != 0 && size == 0) {
        return e::INVALID_PARAMETER;
    }
    let (vt, b, nlen, doff, dlen) = match r::enum_value(hkey, index) {
        Ok(v) => v,
        Err(x) => return x,
    };
    if nlen + 1 > read_u32(cch) as usize {
        return e::MORE_DATA;
    }
    if t != 0 {
        write_u32(t, vt);
    }
    let res = put_data(vt, b.p() + doff as u64, dlen, data, size);
    if res == e::SUCCESS {
        put_name(r::full_name(&b), nlen, name, cch);
    }
    res
}

/// `LSTATUS RegEnumKeyExA(HKEY hKey, DWORD dwIndex, LPSTR lpName, LPDWORD lpcchName,
/// LPDWORD lpReserved, LPSTR lpClass, LPDWORD lpcchClass, PFILETIME lpftLastWriteTime)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegEnumKeyExA(
    hkey: SPtr,
    index: u32,
    name: Ptr,
    cch: Ptr,
    reserved: Ptr,
    class: Ptr,
    cch_class: Ptr,
    time: Ptr,
) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let name = nt_types::wide(name);
    let cch = nt_types::wide(cch);
    let reserved = nt_types::wide(reserved);
    let class = nt_types::wide(class);
    let cch_class = nt_types::wide(cch_class);
    let time = nt_types::wide(time);
    if name == 0 || cch == 0 || reserved != 0 || (class != 0 && cch_class == 0) {
        return e::INVALID_PARAMETER;
    }
    let (Some(nb), Some(cb)) = (Buf::with(2 * 260), Buf::with(2 * 32768)) else { return e::NOT_ENOUGH_MEMORY };
    let (mut ncch, mut ccch) = (260u32, 32768u32);
    let res = r::RegEnumKeyExW(
        nt_types::narrow(hkey),
        index,
        nt_types::narrow(nb.p()),
        nt_types::narrow(addr_of(&mut ncch)),
        0,
        if class != 0 { nt_types::narrow(cb.p()) } else { 0 },
        if class != 0 { nt_types::narrow(addr_of(&mut ccch)) } else { 0 },
        nt_types::narrow(time),
    );
    if res != e::SUCCESS {
        return res;
    }
    if !put_name(nb.p(), ncch as usize, name, cch) {
        return e::MORE_DATA;
    }
    if class != 0 && !put_name(cb.p(), ccch as usize, class, cch_class) {
        return e::MORE_DATA;
    }
    e::SUCCESS
}

/// `LSTATUS RegQueryInfoKeyA(...)`: as the W form; the class in ANSI and the
/// data maximum in UTF-16 bytes (r3 `ansi-info`).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegQueryInfoKeyA(
    hkey: SPtr,
    class: Ptr,
    cch_class: Ptr,
    reserved: Ptr,
    subkeys: Ptr,
    max_sub: Ptr,
    max_class: Ptr,
    values: Ptr,
    max_name: Ptr,
    max_data: Ptr,
    sd: Ptr,
    time: Ptr,
) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let class = nt_types::wide(class);
    let cch_class = nt_types::wide(cch_class);
    let reserved = nt_types::wide(reserved);
    let subkeys = nt_types::wide(subkeys);
    let max_sub = nt_types::wide(max_sub);
    let max_class = nt_types::wide(max_class);
    let values = nt_types::wide(values);
    let max_name = nt_types::wide(max_name);
    let max_data = nt_types::wide(max_data);
    let sd = nt_types::wide(sd);
    let time = nt_types::wide(time);
    if reserved != 0 || (class != 0 && cch_class == 0) {
        return e::INVALID_PARAMETER;
    }
    let ki = match r::query_info(hkey) {
        Ok(v) => v,
        Err(x) => return x,
    };
    let mut res = e::SUCCESS;
    let n = ki.class.units();
    if class != 0 && !put_name(ki.class.p(), n, class, cch_class) {
        write_u32(cch_class, n as u32);
        res = e::MORE_DATA;
    } else if class == 0 && cch_class != 0 {
        write_u32(cch_class, n as u32);
    }
    for (p, v) in [
        (subkeys, ki.n[0]),
        (max_sub, ki.n[1]),
        (max_class, ki.n[2]),
        (values, ki.n[3]),
        (max_name, ki.n[4]),
        (max_data, ki.n[5]),
        (sd, ki.sd),
    ] {
        if p != 0 {
            write_u32(p, v);
        }
    }
    if time != 0 {
        write_u64(time, ki.time);
    }
    res
}

/// `LSTATUS RegGetValueA(HKEY hkey, LPCSTR lpSubKey, LPCSTR lpValue, DWORD dwFlags,
/// LPDWORD pdwType, PVOID pvData, LPDWORD pcbData)`: the W form's rules,
/// string results converted.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegGetValueA(hkey: SPtr, sub: Ptr, name: Ptr, flags: u32, t: Ptr, data: Ptr, size: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let name = nt_types::wide(name);
    let t = nt_types::wide(t);
    let data = nt_types::wide(data);
    let size = nt_types::wide(size);
    if flags & r::rrf::RT_ANY == 0 || (data != 0 && size == 0) {
        return e::INVALID_PARAMETER;
    }
    wide!(sub, name);
    let cap = if data != 0 { read_u32(size) as usize } else { 0 };
    let (mut vt, mut need) = (0u32, 0u32);
    let res = r::RegGetValueW(
        nt_types::narrow(hkey),
        nt_types::narrow(sub.ptr()),
        nt_types::narrow(name.ptr()),
        flags & !r::rrf::ZEROONFAILURE,
        nt_types::narrow(addr_of(&mut vt)),
        0,
        nt_types::narrow(addr_of(&mut need)),
    );
    let res = if res != e::SUCCESS {
        if t != 0 && res == e::FILE_NOT_FOUND {
            write_u32(t, 0);
        }
        res
    } else {
        match Buf::with(need as usize + 4) {
            None => e::NOT_ENOUGH_MEMORY,
            Some(b) => {
                let mut got = need + 4;
                let res = r::RegGetValueW(
                    nt_types::narrow(hkey),
                    nt_types::narrow(sub.ptr()),
                    nt_types::narrow(name.ptr()),
                    flags & !r::rrf::ZEROONFAILURE,
                    nt_types::narrow(addr_of(&mut vt)),
                    nt_types::narrow(b.p()),
                    nt_types::narrow(addr_of(&mut got)),
                );
                if t != 0 {
                    write_u32(t, vt);
                }
                if res != e::SUCCESS {
                    res
                } else if !is_string(vt) {
                    if size != 0 {
                        write_u32(size, got);
                    }
                    if data != 0 && got as usize > cap {
                        e::MORE_DATA
                    } else {
                        if data != 0 {
                            copy(data, b.p(), got as u64);
                        }
                        e::SUCCESS
                    }
                } else {
                    let len = ansi_len(b.p(), got as usize);
                    if size != 0 {
                        write_u32(size, len as u32);
                    }
                    if data == 0 {
                        e::SUCCESS
                    } else if len > cap {
                        e::MORE_DATA
                    } else {
                        to_ansi(b.p(), got as usize, data);
                        e::SUCCESS
                    }
                }
            }
        }
    };
    if res != e::SUCCESS && data != 0 && flags & r::rrf::ZEROONFAILURE != 0 {
        ptr::fill(data, cap as u64, 0);
    }
    res
}

/// `LSTATUS RegQueryMultipleValuesA(HKEY hKey, PVALENTA val_list, DWORD num_vals,
/// LPSTR lpValueBuf, LPDWORD ldwTotsize)`: each value as `RegQueryValueExA`
/// reads it, packed in order.
#[unsafe(no_mangle)]
pub extern "system" fn RegQueryMultipleValuesA(hkey: SPtr, list: Ptr, count: u32, buffer: Ptr, total: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let list = nt_types::wide(list);
    let buffer = nt_types::wide(buffer);
    let total = nt_types::wide(total);
    if total == 0 {
        return e::INVALID_PARAMETER;
    }
    if buffer == 0 {
        return e::NOACCESS;
    }
    let k = match r::key(hkey) {
        Ok(k) => k,
        Err(x) => return x,
    };
    let cap = read_u32(total) as usize;
    let mut at = 0usize;
    let mut fits = true;
    let list = GuestPtr::<ValentA>::new(list);
    for i in 0..count as usize {
        let v = list.add(i);
        let Some(name) = w(nt_types::wide(field!(v, ValentA.valuename).read())) else { return e::NOT_ENOUGH_MEMORY };
        let (vt, b, off, n) = match r::read_value(k, name.ptr()) {
            Ok(x) => x,
            Err(s) => return r::st(s),
        };
        let raw = b.p() + off as u64;
        let len = if is_string(vt) { ansi_len(raw, n) } else { n };
        if at + len <= cap && fits {
            if is_string(vt) {
                to_ansi(raw, n, buffer + at as u64);
            } else {
                copy(buffer + at as u64, raw, n as u64);
            }
            // The three fields in this order, never the name or the holes.
            field!(v, ValentA.valuelen).write(len as u32);
            field!(v, ValentA.valueptr).write(nt_types::narrow(buffer + at as u64));
            field!(v, ValentA.type_).write(vt);
        } else {
            fits = false;
        }
        at += len;
    }
    write_u32(total, at as u32);
    if fits { e::SUCCESS } else { e::MORE_DATA }
}

/// `LSTATUS RegLoadKeyA(HKEY hKey, LPCSTR lpSubKey, LPCSTR lpFile)`
#[unsafe(no_mangle)]
pub extern "system" fn RegLoadKeyA(hkey: SPtr, sub: Ptr, file: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let file = nt_types::wide(file);
    wide!(sub, file);
    r::RegLoadKeyW(nt_types::narrow(hkey), nt_types::narrow(sub.ptr()), nt_types::narrow(file.ptr()))
}

/// `LSTATUS RegUnLoadKeyA(HKEY hKey, LPCSTR lpSubKey)` (D1175)
#[unsafe(no_mangle)]
pub extern "system" fn RegUnLoadKeyA(hkey: SPtr, sub: Ptr) -> u32 {
    let sub = nt_types::wide(sub);
    wide!(sub);
    r::RegUnLoadKeyW(hkey, nt_types::narrow(sub.ptr()))
}

/// `LSTATUS RegLoadAppKeyA(LPCSTR lpFile, PHKEY phkResult, REGSAM samDesired,
/// DWORD dwOptions, DWORD Reserved)`
#[unsafe(no_mangle)]
pub extern "system" fn RegLoadAppKeyA(file: Ptr, out: Ptr, sam: u32, options: u32, reserved: u32) -> u32 {
    let file = nt_types::wide(file);
    let out = nt_types::wide(out);
    wide!(file);
    r::RegLoadAppKeyW(nt_types::narrow(file.ptr()), nt_types::narrow(out), sam, options, reserved)
}

/// `LSTATUS RegRestoreKeyA(HKEY hKey, LPCSTR lpFile, DWORD dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn RegRestoreKeyA(hkey: SPtr, file: Ptr, flags: u32) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let file = nt_types::wide(file);
    wide!(file);
    r::RegRestoreKeyW(nt_types::narrow(hkey), nt_types::narrow(file.ptr()), flags)
}

/// `LSTATUS RegSaveKeyExA(HKEY hKey, LPCSTR lpFile, const LPSECURITY_ATTRIBUTES
/// lpSecurityAttributes, DWORD Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn RegSaveKeyExA(hkey: SPtr, file: Ptr, sa: Ptr, flags: u32) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let file = nt_types::wide(file);
    let sa = nt_types::wide(sa);
    wide!(file);
    r::RegSaveKeyExW(nt_types::narrow(hkey), nt_types::narrow(file.ptr()), nt_types::narrow(sa), flags)
}
