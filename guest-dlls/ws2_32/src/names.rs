//! Names (D749 items 8 and 10): the resolver (`getaddrinfo`,
//! `GetAddrInfoW`, `getnameinfo`, `GetNameInfoW`, `freeaddrinfo`), the
//! old `gethostbyname`/`gethostbyaddr`, `gethostname`, the protocol and
//! service lookups (D1074), and the text forms of addresses (`inet_addr`,
//! `inet_ntoa`, `inet_ntop`, `inet_pton`, `WSAAddressToStringW`,
//! `WSAStringToAddressW`).
//!
//! A lookup is one `op::RESOLVE` or `op::NAME_INFO` request, run by the NT
//! layer off its lock with the host's glibc. Its answer is a flat neutral
//! list; the `addrinfo` chain is built here, one process-heap block per
//! node holding the node, its `sockaddr` and (on the first) the canonical
//! name, so `freeaddrinfo` frees each node from the one it is given.

use core::mem::size_of;
use nt_types::{Ptr, narrow};

use alloc::vec::Vec;

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{AddrInfo, HostEnt, Plain, ProtoEnt, ServEnt};
use nt_types::socket::{self as ns, Addr, HOST_NAME, MAX_TRANSFER, ai, family, kind, ni, op, proto as np};
use winsock::database::{self, Protocol, Service};
use winsock::proto::{self, AF_INET, AF_INET6, SOCKADDR_IN6_SIZE};
use winsock::text;

use crate::error::*;
use crate::imports::{HeapBlock, ProcessHeap};
use crate::thread::{self, Buffers};
use crate::{check, fail, gate, pointer, ptr, started};

pub(crate) type Bytes = Vec<u8, ProcessHeap>;

pub(crate) fn bytes() -> Bytes {
    Vec::new_in(ProcessHeap::new())
}

/// The NUL-terminated byte string at `at`, copied in.
pub(crate) fn c_string(at: ptr::GuestPtr<u8>) -> R<Bytes> {
    let at = at.addr();
    let n = ptr::strlen(at);
    if n > MAX_TRANSFER as usize / 2 {
        return Err(WSAEINVAL);
    }
    let mut v = bytes();
    v.try_reserve_exact(n).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
    v.resize(n, 0);
    ptr::read_in(at, &mut v);
    Ok(v)
}

/// The NUL-terminated UTF-16 string at `at` as UTF-8; unpaired
/// surrogates are `WSAHOST_NOT_FOUND`, a name no host has (inferred).
pub(crate) fn wide_string(at: ptr::GuestPtr<u16>) -> R<Bytes> {
    let units = ptr::wide_str(at);
    if units.len() > MAX_TRANSFER as usize / 8 {
        return Err(WSAEINVAL);
    }
    let mut v = bytes();
    v.try_reserve_exact(3 * units.len()).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
    for c in char::decode_utf16(units.iter()) {
        let c = c.map_err(|_| WSAHOST_NOT_FOUND)?;
        let mut b = [0u8; 4];
        v.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
    }
    Ok(v)
}

/// One `op::RESOLVE` answer: the canonical name and the entries.
pub(crate) struct Resolved {
    out: Bytes,
    pub(crate) count: usize,
    canon_len: usize,
}

impl Resolved {
    /// The canonical name follows the [`ns::ResolvedHeader`].
    const NAME_AT: usize = <ns::ResolvedHeader as Plain>::SIZE;

    pub(crate) fn canonical(&self) -> &[u8] {
        &self.out[Self::NAME_AT..Self::NAME_AT + self.canon_len]
    }

    /// Entry `i`: neutral family, kind, protocol and address.
    pub(crate) fn entry(&self, i: usize) -> Option<(u32, u32, u32, Addr)> {
        let at = Self::NAME_AT + self.canon_len + i * ns::RESOLVED_SIZE;
        let e = ns::Resolved::read_from(self.out.get(at..)?)?;
        Some((e.family, e.kind, e.protocol, e.addr))
    }
}

/// `op::RESOLVE` of `node` and `service` with neutral hints. A reply
/// longer than the first buffer is asked again with the length it needs.
pub(crate) fn resolve(node: Option<&[u8]>, service: Option<&[u8]>, hints: (u32, u32, u32, u32)) -> R<Resolved> {
    let (flags, fam, k, p) = hints;
    let len = |s: Option<&[u8]>| s.map_or(ns::NO_STRING, |s| s.len() as u32);
    let header =
        ns::ResolveHeader { flags, family: fam, kind: k, protocol: p, node_len: len(node), service_len: len(service) };
    let mut input = bytes();
    let total = ns::ResolveHeader::SIZE + node.map_or(0, <[u8]>::len) + service.map_or(0, <[u8]>::len);
    if total > MAX_TRANSFER as usize {
        return Err(WSAEINVAL);
    }
    input.try_reserve_exact(total).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
    input.extend_from_slice(&header.encode());
    input.extend_from_slice(node.unwrap_or(&[]));
    input.extend_from_slice(service.unwrap_or(&[]));
    let mut out = bytes();
    let mut size = 4096usize;
    loop {
        out.clear();
        out.try_reserve_exact(size).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
        out.resize(size, 0);
        let mut need = 0u32;
        let st = gate(0, op::RESOLVE, &input, ptr::buf_addr_mut(&mut out), size as u32, ptr::addr_of(&mut need));
        if NtStatus(st) == NtStatus::BUFFER_TOO_SMALL && need as usize > size && need <= MAX_TRANSFER {
            size = need as usize;
            continue;
        }
        check(st)?;
        break;
    }
    let h = ns::ResolvedHeader::read_from(&out).ok_or(WSANO_RECOVERY)?;
    let (count, canon_len) = (h.count as usize, h.canon_len as usize);
    if Resolved::NAME_AT + canon_len + count * ns::RESOLVED_SIZE > out.len() {
        return Err(WSANO_RECOVERY);
    }
    Ok(Resolved { out, count, canon_len })
}

/// Free an `addrinfo` chain from `p`.
fn free_chain(mut p: u64) {
    while p != 0 {
        let next = nt_types::wide(field!(ptr::GuestPtr::<AddrInfo>::new(p), AddrInfo.next).read());
        drop(HeapBlock::from_raw(p));
        p = next;
    }
}

/// The `addrinfo` chain of `r` (`wide`: `ADDRINFOW`, its canonical name
/// UTF-16). The canonical name is the first node's, with `AI_CANONNAME`.
fn chain(r: &Resolved, canon: bool, wide: bool) -> R<u64> {
    // Each block: the node, its `sockaddr`, then (the first) the name.
    const SOCKADDR_AT: u64 = size_of::<AddrInfo>() as u64;
    const NAME_AT: u64 = SOCKADDR_AT + SOCKADDR_IN6_SIZE as u64 + 4;
    let name = core::str::from_utf8(r.canonical()).unwrap_or("");
    let name_size = if wide { 2 * (name.encode_utf16().count() + 1) } else { name.len() + 1 } as u64;
    let (mut head, mut prev) = (0u64, 0u64);
    for i in 0..r.count {
        let Some((f, k, p, a)) = r.entry(i) else { break };
        let (sa, salen) = proto::sockaddr_to(&a);
        if salen == 0 {
            continue;
        }
        let with_name = canon && head == 0 && !name.is_empty();
        let size = NAME_AT + if with_name { name_size } else { 0 };
        let Some(block) = HeapBlock::new_zeroed(size) else {
            free_chain(head);
            return Err(WSA_NOT_ENOUGH_MEMORY);
        };
        let node = block.into_raw();
        ptr::write_out(node + SOCKADDR_AT, &sa[..salen]);
        // The block is zeroed: the name's NUL is there already.
        let canonname = if with_name { node + NAME_AT } else { 0 };
        if with_name && wide {
            let units = ptr::GuestPtr::<u16>::new(canonname);
            for (j, u) in name.encode_utf16().enumerate() {
                units.add(j).write(u);
            }
        } else if with_name {
            ptr::write_out(canonname, name.as_bytes());
        }
        ptr::GuestPtr::<AddrInfo>::new(node).write(AddrInfo {
            flags: 0,
            family: proto::family_to(f),
            socktype: proto::kind_to(k),
            protocol: proto::protocol_to(p),
            addrlen: narrow(salen as u64),
            canonname: narrow(canonname),
            addr: narrow(node + SOCKADDR_AT),
            next: 0,
        });
        if head == 0 {
            head = node;
        } else {
            field!(ptr::GuestPtr::<AddrInfo>::new(prev), AddrInfo.next).write(narrow(node));
        }
        prev = node;
    }
    if head == 0 {
        return Err(WSAHOST_NOT_FOUND);
    }
    Ok(head)
}

/// `getaddrinfo`'s and `GetAddrInfoW`'s work: the hints checked (each
/// field past `ai_protocol` must be 0, else `WSANO_RECOVERY`, Learn), the
/// lookup made, the chain built at `*res`.
fn addrinfo(node: Option<Bytes>, service: Option<Bytes>, hints: u64, res: u64, wide: bool) -> R<()> {
    let (flags, af, ty, protocol) = if hints == 0 {
        (0, 0, 0, 0)
    } else {
        let h = ptr::GuestPtr::<AddrInfo>::new(hints).read();
        if [h.addrlen, h.canonname, h.addr, h.next].iter().any(|v| *v != 0) {
            return Err(WSANO_RECOVERY);
        }
        (h.flags, h.family, h.socktype, h.protocol)
    };
    let h = proto::hints(flags, af, ty, protocol)?;
    if node.is_none() && service.is_none() {
        return Err(WSAHOST_NOT_FOUND);
    }
    let r = resolve(node.as_deref(), service.as_deref(), h)?;
    let head = chain(&r, h.0 & ai::CANONNAME != 0, wide)?;
    ptr::write_ptr(res, head);
    Ok(())
}

pub extern "system" fn getaddrinfo(node: Ptr, service: Ptr, hints: Ptr, res: Ptr) -> WsaError {
    let node = nt_types::wide(node);
    let service = nt_types::wide(service);
    let hints = nt_types::wide(hints);
    let res = nt_types::wide(res);
    resolver_result(started().and_then(|()| {
        if res == 0 {
            return Err(WSAEINVAL);
        }
        ptr::write_ptr(res, 0);
        let node = if node == 0 { None } else { Some(c_string(ptr::GuestPtr::new(node))?) };
        let service = if service == 0 { None } else { Some(c_string(ptr::GuestPtr::new(service))?) };
        addrinfo(node, service, hints, res, false)
    }))
}

pub extern "system" fn GetAddrInfoW(node: Ptr, service: Ptr, hints: Ptr, res: Ptr) -> WsaError {
    let node = nt_types::wide(node);
    let service = nt_types::wide(service);
    let hints = nt_types::wide(hints);
    let res = nt_types::wide(res);
    resolver_result(started().and_then(|()| {
        if res == 0 {
            return Err(WSAEINVAL);
        }
        ptr::write_ptr(res, 0);
        let node = if node == 0 { None } else { Some(wide_string(ptr::GuestPtr::new(node))?) };
        let service = if service == 0 { None } else { Some(wide_string(ptr::GuestPtr::new(service))?) };
        addrinfo(node, service, hints, res, true)
    }))
}

/// `freeaddrinfo` and `FreeAddrInfoW`: one function, as on Windows.
pub extern "system" fn freeaddrinfo(ai: Ptr) {
    let ai = nt_types::wide(ai);
    free_chain(ai);
}

/// `op::NAME_INFO` of `a`: the host and service names.
pub(crate) fn name_info(a: &Addr, flags: u32) -> R<(Bytes, Bytes)> {
    const LENGTHS: usize = <ns::NameInfoLengths as Plain>::SIZE;
    let input: [u8; <ns::NameInfoRequest as Plain>::SIZE] = ns::encoded(&ns::NameInfoRequest { flags, addr: *a });
    // The lengths, then a host name of up to `NI_MAXHOST` and a service.
    let mut out = [0u8; LENGTHS + 1025 + 32];
    let mut n = 0u32;
    check(gate(0, op::NAME_INFO, &input, ptr::buf_addr_mut(&mut out), out.len() as u32, ptr::addr_of(&mut n)))?;
    let l = ns::NameInfoLengths::read_from(&out).ok_or(WSANO_RECOVERY)?;
    let (h, s) = (l.host as usize, l.service as usize);
    let (mut host, mut serv) = (bytes(), bytes());
    host.try_reserve_exact(h).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
    serv.try_reserve_exact(s).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
    host.extend_from_slice(out.get(LENGTHS..LENGTHS + h).ok_or(WSANO_RECOVERY)?);
    serv.extend_from_slice(out.get(LENGTHS + h..LENGTHS + h + s).ok_or(WSANO_RECOVERY)?);
    Ok((host, serv))
}

/// `getnameinfo`'s and `GetNameInfoW`'s work: a NULL or empty output is
/// not looked up (its numeric form is asked for instead); one too small
/// for its name and NUL is `WSAEFAULT`.
#[allow(clippy::too_many_arguments)]
fn nameinfo(sa: u64, salen: i32, host: u64, hostlen: u32, serv: u64, servlen: u32, flags: i32, wide: bool) -> R<()> {
    started()?;
    let a = crate::address::read(ptr::GuestPtr::new(sa), salen)?;
    let mut f = proto::name_flags(flags)?;
    let (want_host, want_serv) = (host != 0 && hostlen != 0, serv != 0 && servlen != 0);
    if !want_host && !want_serv {
        return Err(WSAHOST_NOT_FOUND);
    }
    if !want_host {
        f |= ni::NUMERICHOST;
    }
    if !want_serv {
        f |= ni::NUMERICSERV;
    }
    let (h, s) = name_info(&a, f)?;
    for (want, at, len, name) in [(want_host, host, hostlen, &h), (want_serv, serv, servlen, &s)] {
        if !want {
            continue;
        }
        let text = core::str::from_utf8(name).map_err(|_| WSANO_RECOVERY)?;
        if wide {
            let units = text.encode_utf16().count();
            if units + 1 > len as usize {
                return Err(WSAEFAULT);
            }
            let units = ptr::GuestPtr::<u16>::new(at);
            for (j, u) in text.encode_utf16().chain([0]).enumerate() {
                units.add(j).write(u);
            }
        } else {
            if text.len() + 1 > len as usize {
                return Err(WSAEFAULT);
            }
            ptr::write_out(at, text.as_bytes());
            ptr::GuestPtr::<u8>::new(at).add(text.len()).write(0);
        }
    }
    Ok(())
}

pub extern "system" fn getnameinfo(
    sa: Ptr,
    salen: i32,
    host: Ptr,
    hostlen: u32,
    serv: Ptr,
    servlen: u32,
    flags: i32,
) -> WsaError {
    let sa = nt_types::wide(sa);
    let host = nt_types::wide(host);
    let serv = nt_types::wide(serv);
    resolver_result(nameinfo(sa, salen, host, hostlen, serv, servlen, flags, false))
}

pub extern "system" fn GetNameInfoW(
    sa: Ptr,
    salen: i32,
    host: Ptr,
    hostlen: u32,
    serv: Ptr,
    servlen: u32,
    flags: i32,
) -> WsaError {
    let sa = nt_types::wide(sa);
    let host = nt_types::wide(host);
    let serv = nt_types::wide(serv);
    resolver_result(nameinfo(sa, salen, host, hostlen, serv, servlen, flags, true))
}

/// `gethostname(name, namelen)`: "MINWINE" (D749 item 10); a buffer
/// shorter than it and its NUL is `WSAEFAULT` (Learn).
pub extern "system" fn gethostname(name: Ptr, namelen: i32) -> i32 {
    let name = nt_types::wide(name);
    int(started().and_then(|()| {
        if name == 0 || namelen < 0 || (namelen as usize) < HOST_NAME.len() + 1 {
            return Err(WSAEFAULT);
        }
        ptr::write_out(name, HOST_NAME.as_bytes());
        ptr::GuestPtr::<u8>::new(name).add(HOST_NAME.len()).write(0);
        Ok(0)
    }))
}

/// `GetHostNameW(name, namelen)`: `gethostname` in UTF-16, the length in
/// characters (Learn).
pub extern "system" fn GetHostNameW(name: Ptr, namelen: i32) -> i32 {
    let name = nt_types::wide(name);
    int(started().and_then(|()| {
        if name == 0 || namelen < 0 || (namelen as usize) < HOST_NAME.len() + 1 {
            return Err(WSAEFAULT);
        }
        let to = ptr::GuestPtr::<u16>::new(name);
        for (i, u) in HOST_NAME.encode_utf16().chain([0]).enumerate() {
            to.add(i).write(u);
        }
        Ok(0)
    }))
}

/// The most addresses a `hostent` lists (Windows' `MAXADDRS` is 35).
const MAX_ADDRS: usize = 35;

/// The bytes a `hostent` of `count` addresses of `length` bytes each and a
/// name of `name` bytes takes with all it points to.
fn hostent_size(name: usize, length: usize, count: usize) -> u64 {
    // The `hostent`, an empty alias list, the address list and its NULL,
    // the addresses, then the name and its NUL.
    (size_of::<HostEnt>() + (2 + count) * size_of::<Ptr>() + count * length + name + 1) as u64
}

/// Write a `hostent` and what it points to, [`hostent_size`] bytes, at
/// `base`: `name`, no aliases, `addrs` of `length` bytes each of type `af`.
fn write_hostent(base: u64, name: &[u8], af: i32, length: usize, addrs: &[[u8; 16]]) {
    let entry = ptr::GuestPtr::<HostEnt>::new(base);
    let aliases = entry.add(1).cast::<Ptr>();
    let list = aliases.add(1);
    let data = list.add(addrs.len() + 1).cast::<u8>();
    let name_at = data.add(length * addrs.len());
    aliases.write(0);
    for (i, a) in addrs.iter().enumerate() {
        let at = data.add(i * length);
        ptr::write_bytes(at, &a[..length]);
        list.add(i).write(narrow(at.addr()));
    }
    list.add(addrs.len()).write(0);
    ptr::write_bytes(name_at, name);
    name_at.add(name.len()).write(0);
    entry.write(HostEnt {
        name: narrow(name_at.addr()),
        aliases: narrow(aliases.addr()),
        addrtype: af as i16,
        length: length as i16,
        addr_list: narrow(list.addr()),
    });
}

/// Write this thread's `hostent`. The name is cut to fit the buffer.
fn hostent(name: &[u8], af: i32, length: usize, addrs: &[[u8; 16]]) -> R<u64> {
    let base = field!(thread::buffers()?, Buffers.host).addr();
    let room = thread::HOST_SIZE as u64 - hostent_size(0, length, addrs.len());
    write_hostent(base, &name[..name.len().min(room as usize)], af, length, addrs);
    Ok(base)
}

/// The addresses of a host, all of one type, and its name, for a `hostent`.
pub(crate) struct Host {
    name: Bytes,
    /// `AF_*`, and the bytes of an address.
    af: i32,
    length: usize,
    addrs: [[u8; 16]; MAX_ADDRS],
    count: usize,
}

impl Host {
    /// The bytes [`write`](Self::write) needs.
    pub(crate) fn size(&self) -> u64 {
        hostent_size(self.name.len(), self.length, self.count)
    }

    /// The `hostent` at `base`, whole.
    pub(crate) fn write(&self, base: u64) {
        write_hostent(base, &self.name, self.af, self.length, &self.addrs[..self.count]);
    }

    /// This thread's `hostent` of it.
    fn thread(&self) -> R<u64> {
        hostent(&self.name, self.af, self.length, &self.addrs[..self.count])
    }
}

/// The host name a lookup is for: NULL or empty is this host's (Learn).
pub(crate) fn queried(name: u64) -> R<Bytes> {
    let mut queried = if name == 0 { bytes() } else { c_string(ptr::GuestPtr::new(name))? };
    if queried.is_empty() {
        queried.try_reserve_exact(HOST_NAME.len()).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
        queried.extend_from_slice(HOST_NAME.as_bytes());
    }
    Ok(queried)
}

/// The IPv4 addresses of `queried`.
pub(crate) fn lookup(queried: &[u8]) -> R<Host> {
    let r = resolve(Some(queried), None, (ai::CANONNAME, family::V4, kind::STREAM, np::TCP))?;
    let mut addrs = [[0u8; 16]; MAX_ADDRS];
    let mut count = 0;
    for i in 0..r.count {
        let Some((_, _, _, a)) = r.entry(i) else { break };
        let mut ip = [0u8; 16];
        ip[..4].copy_from_slice(&a.v4_ip());
        if a.family == family::V4 && count < MAX_ADDRS && !addrs[..count].contains(&ip) {
            addrs[count] = ip;
            count += 1;
        }
    }
    if count == 0 {
        return Err(WSANO_DATA);
    }
    let canon = r.canonical();
    let shown = if canon.is_empty() { queried } else { canon };
    let mut name = bytes();
    name.try_reserve_exact(shown.len()).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
    name.extend_from_slice(shown);
    Ok(Host { name, af: AF_INET, length: 4, addrs, count })
}

/// `gethostbyname(name)`: the IPv4 addresses of `name` (NULL or empty:
/// this host's, Learn), in this thread's `hostent`.
pub extern "system" fn gethostbyname(name: Ptr) -> u64 {
    let name = nt_types::wide(name);
    pointer(started().and_then(|()| lookup(&queried(name)?)?.thread()))
}

/// An address to look a host up by.
pub(crate) enum HostAddress {
    V4([u8; 4]),
    V6([u8; 16]),
}

impl HostAddress {
    /// The address of type `ty` in the `len` bytes at `addr`.
    pub(crate) fn read(addr: u64, len: i32, ty: i32) -> R<HostAddress> {
        if addr == 0 {
            return Err(WSAEFAULT);
        }
        match ty {
            AF_INET if len >= 4 => {
                let mut ip = [0u8; 4];
                ptr::read_in(addr, &mut ip);
                Ok(HostAddress::V4(ip))
            }
            AF_INET6 if len >= 16 => {
                let mut ip = [0u8; 16];
                ptr::read_in(addr, &mut ip);
                Ok(HostAddress::V6(ip))
            }
            AF_INET | AF_INET6 => Err(WSAEFAULT),
            _ => Err(WSAEAFNOSUPPORT),
        }
    }

    /// The host of this address (`NI_NAMEREQD`).
    pub(crate) fn lookup(&self) -> R<Host> {
        let mut addrs = [[0u8; 16]; MAX_ADDRS];
        let (a, af, length) = match *self {
            HostAddress::V4(ip) => {
                addrs[0][..4].copy_from_slice(&ip);
                (Addr::v4(ip, 0), AF_INET, 4)
            }
            HostAddress::V6(ip) => {
                addrs[0] = ip;
                (Addr::v6(ip, 0, 0, 0), AF_INET6, 16)
            }
        };
        let (name, _) = name_info(&a, ni::NAMEREQD | ni::NUMERICSERV)?;
        Ok(Host { name, af, length, addrs, count: 1 })
    }
}

/// `gethostbyaddr(addr, len, type)`: the host name of an IPv4 or IPv6
/// address, in this thread's `hostent`.
pub extern "system" fn gethostbyaddr(addr: Ptr, len: i32, ty: i32) -> u64 {
    let addr = nt_types::wide(addr);
    pointer(started().and_then(|()| HostAddress::read(addr, len, ty)?.lookup()?.thread()))
}

/// Write `aliases`' pointers and their NULL at `list`, then `name`,
/// `proto` and the aliases' text, [`strings_size`] bytes: the addresses of
/// `name` and `proto`.
fn entry_strings(list: ptr::GuestPtr<Ptr>, name: &str, proto: &str, aliases: &[&str]) -> (u64, u64) {
    let mut at = list.add(aliases.len() + 1).cast::<u8>();
    let mut put = |s: &str| {
        let start = at;
        ptr::write_bytes(start, s.as_bytes());
        start.add(s.len()).write(0);
        at = start.add(s.len() + 1);
        start.addr()
    };
    let found = (put(name), put(proto));
    for (i, a) in aliases.iter().enumerate() {
        list.add(i).write(narrow(put(a)));
    }
    list.add(aliases.len()).write(0);
    found
}

/// The bytes [`entry_strings`] writes.
fn strings_size(name: &str, proto: &str, aliases: &[&str]) -> usize {
    let text = |s: &str| s.len() + 1;
    (aliases.len() + 1) * size_of::<Ptr>() + text(name) + text(proto) + aliases.iter().map(|a| text(a)).sum::<usize>()
}

/// An entry of the protocol or the service database. This thread's areas,
/// `ENTRY_SIZE` bytes each, hold every one (a test of `winsock::database`).
pub(crate) enum Entry {
    Protocol(&'static Protocol),
    Service(&'static Service),
}

impl Entry {
    /// The entry found; `WSANO_DATA` for none (inferred).
    pub(crate) fn protocol(found: Option<&'static Protocol>) -> R<Entry> {
        found.map(Entry::Protocol).ok_or(WSANO_DATA)
    }

    pub(crate) fn service(found: Option<&'static Service>) -> R<Entry> {
        found.map(Entry::Service).ok_or(WSANO_DATA)
    }

    /// The bytes [`write`](Self::write) needs.
    pub(crate) fn size(&self) -> u64 {
        (match self {
            Entry::Protocol(e) => size_of::<ProtoEnt>() + strings_size(e.name, "", e.aliases),
            Entry::Service(e) => size_of::<ServEnt>() + strings_size(e.name, e.proto, e.aliases),
        }) as u64
    }

    /// The `protoent` or `servent` at `base` with all it points to.
    pub(crate) fn write(&self, base: u64) {
        match self {
            Entry::Protocol(e) => write_protoent(base, e),
            Entry::Service(e) => write_servent(base, e),
        }
    }

    /// This thread's structure of it.
    fn thread(&self) -> R<u64> {
        let mine = thread::buffers()?;
        let base = match self {
            Entry::Protocol(_) => field!(mine, Buffers.protocol),
            Entry::Service(_) => field!(mine, Buffers.service),
        }
        .addr();
        self.write(base);
        Ok(base)
    }
}

fn write_protoent(base: u64, e: &Protocol) {
    let entry = ptr::GuestPtr::<ProtoEnt>::new(base);
    let aliases = entry.add(1).cast::<Ptr>();
    let (name, _) = entry_strings(aliases, e.name, "", e.aliases);
    entry.write(ProtoEnt { name: narrow(name), aliases: narrow(aliases.addr()), proto: e.number });
}

fn write_servent(base: u64, e: &Service) {
    let entry = ptr::GuestPtr::<ServEnt>::new(base);
    let aliases = entry.add(1).cast::<Ptr>();
    let (name, proto) = entry_strings(aliases, e.name, e.proto, e.aliases);
    entry.write(ServEnt {
        name: narrow(name),
        aliases: narrow(aliases.addr()),
        proto: narrow(proto),
        port: e.port.to_be_bytes(),
    });
}

/// The protocol a service lookup names: NULL is any (Learn).
pub(crate) fn service_proto(proto: u64) -> R<Option<Bytes>> {
    if proto == 0 { Ok(None) } else { c_string(ptr::GuestPtr::new(proto)).map(Some) }
}

/// `getprotobyname(name)`: a NULL name is `WSAEFAULT`.
pub extern "system" fn getprotobyname(name: Ptr) -> u64 {
    let name = nt_types::wide(name);
    pointer(started().and_then(|()| {
        if name == 0 {
            return Err(WSAEFAULT);
        }
        Entry::protocol(database::protocol_by_name(&c_string(ptr::GuestPtr::new(name))?))?.thread()
    }))
}

/// `getprotobynumber(number)`: the number in host order.
pub extern "system" fn getprotobynumber(number: i32) -> u64 {
    pointer(started().and_then(|()| Entry::protocol(database::protocol_by_number(number))?.thread()))
}

/// `getservbyname(name, proto)`: a NULL name is `WSAEFAULT`.
pub extern "system" fn getservbyname(name: Ptr, proto: Ptr) -> u64 {
    let name = nt_types::wide(name);
    let proto = nt_types::wide(proto);
    pointer(started().and_then(|()| {
        if name == 0 {
            return Err(WSAEFAULT);
        }
        let (name, proto) = (c_string(ptr::GuestPtr::new(name))?, service_proto(proto)?);
        Entry::service(database::service_by_name(&name, proto.as_deref()))?.thread()
    }))
}

/// `getservbyport(port, proto)`: the port in network order, in the low 16
/// bits (the rest is not looked at, inferred).
pub extern "system" fn getservbyport(port: i32, proto: Ptr) -> u64 {
    let proto = nt_types::wide(proto);
    pointer(started().and_then(|()| {
        let proto = service_proto(proto)?;
        Entry::service(database::service_by_port(u16::from_be(port as u16), proto.as_deref()))?.thread()
    }))
}

/// The bytes of the NUL-terminated text at `at`, at most `N`; `None` when
/// no NUL comes within `N` bytes.
fn short_text<const N: usize>(at: u64) -> Option<([u8; N], usize)> {
    let mut b = [0u8; N];
    let text = ptr::GuestPtr::<u8>::new(at);
    for (i, c) in b.iter_mut().enumerate() {
        *c = text.add(i).read();
        if *c == 0 {
            return Some((b, i));
        }
    }
    None
}

/// `inet_addr(cp)`: `INADDR_NONE` for NULL or anything not an address.
pub extern "system" fn inet_addr(cp: Ptr) -> u32 {
    let cp = nt_types::wide(cp);
    if cp == 0 {
        return text::INADDR_NONE;
    }
    // Text past 256 bytes ends the address anyway.
    let mut b = [0u8; 256];
    let text = ptr::GuestPtr::<u8>::new(cp);
    let mut n = 0;
    while n < b.len() {
        b[n] = text.add(n).read();
        if b[n] == 0 {
            break;
        }
        n += 1;
    }
    text::inet_addr(&b[..n])
}

/// `inet_ntoa(in)`: this thread's 16-byte buffer; NULL without memory.
pub extern "system" fn inet_ntoa(addr: u32) -> u64 {
    pointer(thread::buffers().map(|mine| {
        let mut b = [0u8; 16];
        let n = text::ntop4(addr.to_le_bytes(), &mut b).unwrap_or(0);
        let at = field!(mine, Buffers.address).addr();
        ptr::write_out(at, &b[..n + 1]);
        at
    }))
}

/// `inet_ntop(Family, pAddr, pStringBuf, StringBufSize)`: a NULL buffer or
/// one too small is `WSA_INVALID_PARAMETER` (Learn), another family
/// `WSAEAFNOSUPPORT`.
pub extern "system" fn inet_ntop(af: i32, addr: Ptr, buf: Ptr, size: Ptr) -> u64 {
    let addr = nt_types::wide(addr);
    let buf = nt_types::wide(buf);
    let size = nt_types::wide(size);
    pointer((|| {
        let (out, n) = ntop_text(af, addr, buf, size)?;
        ptr::write_out(buf, &out[..n + 1]);
        Ok(buf)
    })())
}

/// The text of `af`'s address at `addr` with its NUL, after
/// `inet_ntop`'s checks of the family and of a buffer of `size` units.
fn ntop_text(af: i32, addr: u64, buf: u64, size: u64) -> R<([u8; 46], usize)> {
    let mut out = [0u8; 46];
    let n = match af {
        AF_INET => {
            let mut ip = [0u8; 4];
            ptr::read_in(addr, &mut ip);
            text::ntop4(ip, &mut out)
        }
        AF_INET6 => {
            let mut ip = [0u8; 16];
            ptr::read_in(addr, &mut ip);
            text::ntop6(ip, &mut out)
        }
        _ => return Err(WSAEAFNOSUPPORT),
    }
    .ok_or(WSA_INVALID_PARAMETER)?;
    if buf == 0 || size < n as u64 + 1 {
        return Err(WSA_INVALID_PARAMETER);
    }
    Ok((out, n))
}

/// `inet_pton(Family, pszAddrString, pAddrBuf)`: 1, 0 for text that is not
/// an address of the family, or -1 with `WSAEAFNOSUPPORT` (another family)
/// or `WSAEFAULT` (a NULL pointer).
pub extern "system" fn inet_pton(af: i32, src: Ptr, dst: Ptr) -> i32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    if let Err(e) = pton_checks(af, src, dst) {
        return e;
    }
    let Some((b, n)) = short_text::<64>(src) else { return 0 };
    pton(af, &b[..n], dst)
}

/// `inet_pton`'s and `InetPtonW`'s errors: the value to return, the error
/// set.
fn pton_checks(af: i32, src: u64, dst: u64) -> Result<(), i32> {
    let e = if af != AF_INET && af != AF_INET6 {
        WSAEAFNOSUPPORT
    } else if src == 0 || dst == 0 {
        WSAEFAULT
    } else {
        return Ok(());
    };
    fail(e);
    Err(-1)
}

/// The address `s` of `af` to `dst`: 1, or 0 for text that is none.
fn pton(af: i32, s: &[u8], dst: u64) -> i32 {
    match af {
        AF_INET => text::pton4(s).map(|ip| ptr::write_out(dst, &ip)),
        _ => text::pton6(s).map(|ip| ptr::write_out(dst, &ip)),
    }
    .map_or(0, |()| 1)
}

/// `InetPtonW(Family, pszAddrString, pAddrBuf)`: `inet_pton` of UTF-16
/// text (Learn).
pub extern "system" fn InetPtonW(af: i32, src: Ptr, dst: Ptr) -> i32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    if let Err(e) = pton_checks(af, src, dst) {
        return e;
    }
    match ascii::<64>(src) {
        Ok((b, n)) => pton(af, &b[..n], dst),
        Err(_) => 0,
    }
}

/// The NUL-terminated UTF-16 text at `at` as ASCII: `WSAEINVAL` for another
/// character or more than `N` of them, which no address has.
fn ascii<const N: usize>(at: u64) -> R<([u8; N], usize)> {
    let mut b = [0u8; N];
    let mut n = 0;
    for u in ptr::wide_str(ptr::GuestPtr::new(at)).iter() {
        *b.get_mut(n).ok_or(WSAEINVAL)? = u8::try_from(u).map_err(|_| WSAEINVAL)?;
        n += 1;
    }
    Ok((b, n))
}

/// `InetNtopW(Family, pAddr, pStringBuf, StringBufSize)` (D907): as
/// `inet_ntop`, the text in UTF-16 and the size in characters (Learn).
pub extern "system" fn InetNtopW(af: i32, addr: Ptr, buf: Ptr, size: Ptr) -> u64 {
    let addr = nt_types::wide(addr);
    let buf = nt_types::wide(buf);
    let size = nt_types::wide(size);
    pointer((|| {
        let (out, n) = ntop_text(af, addr, buf, size)?;
        let to = ptr::GuestPtr::<u16>::new(buf);
        for (i, &c) in out[..n + 1].iter().enumerate() {
            to.add(i).write(u16::from(c));
        }
        Ok(buf)
    })())
}

/// `WSAAddressToStringW(lpsaAddress, dwAddressLength, lpProtocolInfo,
/// lpszAddressString, lpdwAddressStringLength)` (D1075): the text of an
/// IPv4 or IPv6 `sockaddr` with its scope and port. The length, in
/// characters with the NUL, is written back, also when the buffer is too
/// small (`WSAEFAULT`, Learn). The protocol information is not looked at:
/// every provider here writes the same text.
pub extern "system" fn WSAAddressToStringW(sa: Ptr, salen: u32, _info: Ptr, buf: Ptr, len: Ptr) -> i32 {
    let buf = nt_types::wide(buf);
    int(address_text(nt_types::wide(sa), salen, buf, nt_types::wide(len)).map(|(text, n)| {
        let to = ptr::GuestPtr::<u16>::new(buf);
        for (i, &c) in text[..n + 1].iter().enumerate() {
            to.add(i).write(u16::from(c));
        }
        0
    }))
}

/// `WSAAddressToStringA`: [`WSAAddressToStringW`] in bytes.
pub extern "system" fn WSAAddressToStringA(sa: Ptr, salen: u32, _info: Ptr, buf: Ptr, len: Ptr) -> i32 {
    let buf = nt_types::wide(buf);
    int(address_text(nt_types::wide(sa), salen, buf, nt_types::wide(len)).map(|(text, n)| {
        ptr::write_out(buf, &text[..n + 1]);
        0
    }))
}

/// The text both forms write at `buf`, checked to fit `*len` characters,
/// and its length without the NUL.
fn address_text(sa: u64, salen: u32, buf: u64, len: u64) -> R<([u8; text::SOCKADDR_TEXT], usize)> {
    started()?;
    if len == 0 {
        return Err(WSAEFAULT);
    }
    let salen = i32::try_from(salen).unwrap_or(i32::MAX);
    let a = crate::address::read(ptr::GuestPtr::new(sa), salen).map_err(not_supported_is_invalid)?;
    let (text, n) = text::sockaddr_text(&a).ok_or(WSAEINVAL)?;
    let len = ptr::GuestPtr::<u32>::new(len);
    let room = len.read();
    len.write(n as u32 + 1);
    if buf == 0 || (room as usize) < n + 1 { Err(WSAEFAULT) } else { Ok((text, n)) }
}

/// Both calls give `WSAEINVAL` for a family no provider has (Learn).
fn not_supported_is_invalid(e: WsaError) -> WsaError {
    if e == WSAEAFNOSUPPORT { WSAEINVAL } else { e }
}

/// `WSAStringToAddressW(AddressString, AddressFamily, lpProtocolInfo,
/// lpAddress, lpAddressLength)` (D1075): the `sockaddr` of a numeric
/// address with an optional scope and port; anything else is `WSAEINVAL`.
/// The length is written back, also when the buffer is too small
/// (`WSAEFAULT`, Learn).
pub extern "system" fn WSAStringToAddressW(string: Ptr, af: i32, _info: Ptr, sa: Ptr, salen: Ptr) -> i32 {
    let string = nt_types::wide(string);
    int(started().and_then(|()| {
        text_address(string, af, nt_types::wide(sa), nt_types::wide(salen), ascii::<{ 2 * text::SOCKADDR_TEXT }>)
    }))
}

/// `WSAStringToAddressA`: [`WSAStringToAddressW`] of byte text.
pub extern "system" fn WSAStringToAddressA(string: Ptr, af: i32, _info: Ptr, sa: Ptr, salen: Ptr) -> i32 {
    let string = nt_types::wide(string);
    int(started().and_then(|()| {
        text_address(string, af, nt_types::wide(sa), nt_types::wide(salen), |at| {
            short_text::<{ 2 * text::SOCKADDR_TEXT }>(at).ok_or(WSAEINVAL)
        })
    }))
}

/// Both forms' work; `read` copies the text in.
fn text_address<const N: usize>(
    string: u64,
    af: i32,
    sa: u64,
    salen: u64,
    read: impl FnOnce(u64) -> R<([u8; N], usize)>,
) -> R<i32> {
    if string == 0 || salen == 0 {
        return Err(WSAEFAULT);
    }
    let family = match af {
        AF_INET => family::V4,
        AF_INET6 => family::V6,
        _ => return Err(WSAEINVAL),
    };
    let (b, n) = read(string)?;
    let a = text::sockaddr_parse(&b[..n], family).ok_or(WSAEINVAL)?;
    let (bytes, size) = proto::sockaddr_to(&a);
    let len = ptr::GuestPtr::<i32>::new(salen);
    let room = len.read();
    len.write(size as i32);
    if sa == 0 || room < size as i32 {
        return Err(WSAEFAULT);
    }
    ptr::write_out(sa, &bytes[..size]);
    Ok(0)
}
