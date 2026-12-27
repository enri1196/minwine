//! The ANSI forms of advapi32's security functions (M11, D1281): the names
//! converted through the ANSI code page (1252, D48), and the W form's
//! answer converted back.

use guest_common::ptr::{GuestPtr, addr_of, read_ptr, read_u32, write_ptr, write_u32};
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

use crate::old::Wide;
use crate::old::{self as k, LocalBlock};
use crate::{account, security};

const TRUE: u32 = 1;
const FALSE: u32 = 0;
const NOT_ENOUGH_MEMORY: u32 = 8;
const INVALID_PARAMETER: u32 = 87;
const INSUFFICIENT_BUFFER: u32 = 122;
/// `CP_ACP`.
const CP_ACP: u32 = 0;

pub(crate) fn fail(e: u32) -> u32 {
    k::SetLastError(e);
    FALSE
}

/// The bytes the NUL-terminated `s` takes in ANSI, NUL included, written to
/// `out` when it has room for them.
pub(crate) fn to_ansi(s: u64, out: u64, room: u32) -> u32 {
    k::WideCharToMultiByte(CP_ACP, 0, s, -1, out, i32::try_from(room).unwrap_or(i32::MAX), 0, 0).max(0) as u32
}

/// The string a W form stored in its `LocalAlloc` block at `w`, as an ANSI
/// one in a block of its own; the W one is freed.
pub(crate) fn local_ansi(w: u64) -> Option<LocalBlock> {
    let n = to_ansi(w, 0, 0);
    let block = (n != 0).then(|| LocalBlock::new(n.into())).flatten();
    if let Some(b) = &block {
        to_ansi(w, b.addr(), n);
    }
    drop(LocalBlock::from_raw(w));
    block
}

/// The A form of a function that stores a string's address at `out`.
fn string_out(out: Ptr, get: impl FnOnce(Ptr) -> u32) -> u32 {
    if out == 0 {
        return fail(INVALID_PARAMETER);
    }
    let mut w = 0u64;
    if get(narrow(addr_of(&mut w))) == 0 {
        return FALSE;
    }
    let w = read_ptr(addr_of(&mut w));
    let Some(block) = local_ansi(w) else { return fail(NOT_ENOUGH_MEMORY) };
    write_ptr(wide(out), block.into_raw());
    TRUE
}

#[unsafe(no_mangle)]
pub extern "system" fn ConvertSidToStringSidA(sid: Ptr, out: Ptr) -> u32 {
    string_out(out, |w| account::ConvertSidToStringSidW(sid, w))
}

#[unsafe(no_mangle)]
pub extern "system" fn ConvertStringSidToSidA(s: Ptr, out: Ptr) -> u32 {
    let Some(s) = Wide::from_ansi(wide(s)) else { return fail(NOT_ENOUGH_MEMORY) };
    account::ConvertStringSidToSidW(narrow(s.ptr()), out)
}

/// The length is the W form's: an SDDL string is ASCII.
#[unsafe(no_mangle)]
pub extern "system" fn ConvertSecurityDescriptorToStringSecurityDescriptorA(
    sd: Ptr,
    revision: u32,
    info: u32,
    out: Ptr,
    length: Ptr,
) -> u32 {
    string_out(out, |w| security::ConvertSecurityDescriptorToStringSecurityDescriptorW(sd, revision, info, w, length))
}

#[unsafe(no_mangle)]
pub extern "system" fn GetFileSecurityA(name: Ptr, info: u32, sd: Ptr, length: u32, needed: Ptr) -> u32 {
    let Some(name) = Wide::from_ansi(wide(name)) else { return fail(NOT_ENOUGH_MEMORY) };
    k::GetFileSecurityW(name.ptr(), info, wide(sd), length, wide(needed))
}

#[unsafe(no_mangle)]
pub extern "system" fn SetFileSecurityA(name: Ptr, info: u32, sd: Ptr) -> u32 {
    let Some(name) = Wide::from_ansi(wide(name)) else { return fail(NOT_ENOUGH_MEMORY) };
    k::SetFileSecurityW(name.ptr(), info, wide(sd))
}

// ---------------------------------------------------------------------------
// Account names. The W form is asked with buffers every name fits in; the
// caller's are then judged by its rules, over the ANSI lengths.

/// Units of a name or a domain (`UNLEN`, `DNLEN`), and of a SID in bytes.
const NAME: usize = 257;
type NameBuf = [u16; NAME];
const SID: usize = rtl::sid::length(rtl::sid::MAX_SUB_AUTHORITIES);

/// Is there room at `out` for the `need` bytes of a string?
fn fits(out: Ptr, room: u32, need: u32) -> bool {
    out != 0 && room >= need
}

#[unsafe(no_mangle)]
pub extern "system" fn LookupAccountSidA(
    system: Ptr,
    sid: Ptr,
    name: Ptr,
    name_size: Ptr,
    domain: Ptr,
    domain_size: Ptr,
    ty: Ptr,
) -> u32 {
    if sid == 0 || name_size == 0 || domain_size == 0 {
        return fail(INVALID_PARAMETER);
    }
    let (mut n, mut d): (NameBuf, NameBuf) = ([0; NAME], [0; NAME]);
    let (mut nn, mut dn, mut use_) = (NAME as u32, NAME as u32, 0u32);
    let at = |p: u64| narrow(p);
    let (n, d) = (addr_of(&mut n), addr_of(&mut d));
    let (np, dp, up) = (at(addr_of(&mut nn)), at(addr_of(&mut dn)), at(addr_of(&mut use_)));
    if account::LookupAccountSidW(system, sid, at(n), np, at(d), dp, up) == 0 {
        return FALSE;
    }
    let (name_need, domain_need) = (to_ansi(n, 0, 0), to_ansi(d, 0, 0));
    let (name_size, domain_size) = (wide(name_size), wide(domain_size));
    if !fits(name, read_u32(name_size), name_need) || !fits(domain, read_u32(domain_size), domain_need) {
        write_u32(name_size, name_need);
        write_u32(domain_size, domain_need);
        return fail(INSUFFICIENT_BUFFER);
    }
    to_ansi(n, wide(name), name_need);
    to_ansi(d, wide(domain), domain_need);
    write_u32(name_size, name_need - 1);
    write_u32(domain_size, domain_need - 1);
    if ty != 0 {
        write_u32(wide(ty), use_);
    }
    TRUE
}

#[unsafe(no_mangle)]
pub extern "system" fn LookupAccountNameA(
    system: Ptr,
    name: Ptr,
    sid: Ptr,
    sid_size: Ptr,
    domain: Ptr,
    domain_size: Ptr,
    ty: Ptr,
) -> u32 {
    if name == 0 || sid_size == 0 || domain_size == 0 {
        return fail(INVALID_PARAMETER);
    }
    let Some(name) = Wide::from_ansi(wide(name)) else { return fail(NOT_ENOUGH_MEMORY) };
    let (mut s, mut d): ([u8; SID], NameBuf) = ([0; SID], [0; NAME]);
    let (mut sn, mut dn, mut use_) = (SID as u32, NAME as u32, 0u32);
    let at = |p: u64| narrow(p);
    let dom = addr_of(&mut d);
    let (sp, dp, up) = (at(addr_of(&mut sn)), at(addr_of(&mut dn)), at(addr_of(&mut use_)));
    if account::LookupAccountNameW(system, at(name.ptr()), at(addr_of(&mut s)), sp, at(dom), dp, up) == 0 {
        return FALSE;
    }
    let (sid_need, domain_need) = (rtl::sid::length(s[1]) as u32, to_ansi(dom, 0, 0));
    let (sid_size, domain_size) = (wide(sid_size), wide(domain_size));
    if !fits(sid, read_u32(sid_size), sid_need) || !fits(domain, read_u32(domain_size), domain_need) {
        write_u32(sid_size, sid_need);
        write_u32(domain_size, domain_need);
        return fail(INSUFFICIENT_BUFFER);
    }
    let out = GuestPtr::<u8>::new(wide(sid));
    for (i, &b) in s[..sid_need as usize].iter().enumerate() {
        out.add(i).write(b);
    }
    to_ansi(dom, wide(domain), domain_need);
    write_u32(domain_size, domain_need - 1);
    if ty != 0 {
        write_u32(wide(ty), use_);
    }
    TRUE
}

// ---------------------------------------------------------------------------
// Audits: kernelbase's `audit.rs` answers for all of them.

macro_rules! audits {
    ($($name:ident($($a:ident: $t:ident),*) = $w:ident;)*) => {$(
        #[unsafe(no_mangle)]
        #[allow(clippy::too_many_arguments)]
        pub extern "system" fn $name($($a: audits!(@ty $t)),*) -> u32 {
            $(audits!(@from $t $a);)*
            k::$w($(audits!(@arg $t $a)),*)
        }
    )*};
    (@ty Str) => { Ptr };
    (@ty $t:ident) => { $t };
    (@from Str $a:ident) => { let Some($a) = Wide::from_ansi(wide($a)) else { return fail(NOT_ENOUGH_MEMORY) }; };
    (@from $t:ident $a:ident) => {};
    (@arg Str $a:ident) => { $a.ptr() };
    (@arg Ptr $a:ident) => { wide($a) };
    (@arg SPtr $a:ident) => { wide_s($a) };
    (@arg $t:ident $a:ident) => { $a };
}

audits! {
    AccessCheckAndAuditAlarmA(subsystem: Str, id: Ptr, type_name: Str, name: Str, sd: Ptr, desired: u32, mapping: Ptr, creation: u32, granted: Ptr, status: Ptr, on_close: Ptr) = AccessCheckAndAuditAlarmW;
    AccessCheckByTypeAndAuditAlarmA(subsystem: Str, id: Ptr, type_name: Str, name: Str, sd: Ptr, principal: Ptr, desired: u32, audit: u32, flags: u32, types: Ptr, count: u32, mapping: Ptr, creation: u32, granted: Ptr, status: Ptr, on_close: Ptr) = AccessCheckByTypeAndAuditAlarmW;
    AccessCheckByTypeResultListAndAuditAlarmA(subsystem: Str, id: Ptr, type_name: Str, name: Str, sd: Ptr, principal: Ptr, desired: u32, audit: u32, flags: u32, types: Ptr, count: u32, mapping: Ptr, creation: u32, granted: Ptr, status: Ptr, on_close: Ptr) = AccessCheckByTypeResultListAndAuditAlarmW;
    AccessCheckByTypeResultListAndAuditAlarmByHandleA(subsystem: Str, id: Ptr, token: SPtr, type_name: Str, name: Str, sd: Ptr, principal: Ptr, desired: u32, audit: u32, flags: u32, types: Ptr, count: u32, mapping: Ptr, creation: u32, granted: Ptr, status: Ptr, on_close: Ptr) = AccessCheckByTypeResultListAndAuditAlarmByHandleW;
    ObjectOpenAuditAlarmA(subsystem: Str, id: Ptr, type_name: Str, name: Str, sd: Ptr, token: SPtr, desired: u32, granted: u32, privileges: Ptr, creation: u32, allowed: u32, on_close: Ptr) = ObjectOpenAuditAlarmW;
    ObjectCloseAuditAlarmA(subsystem: Str, id: Ptr, on_close: u32) = ObjectCloseAuditAlarmW;
    ObjectDeleteAuditAlarmA(subsystem: Str, id: Ptr, on_close: u32) = ObjectDeleteAuditAlarmW;
    ObjectPrivilegeAuditAlarmA(subsystem: Str, id: Ptr, token: SPtr, desired: u32, privileges: Ptr, allowed: u32) = ObjectPrivilegeAuditAlarmW;
}
