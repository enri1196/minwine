//! Names (D749 items 8 and 10): the resolver (`getaddrinfo`,
//! `GetAddrInfoW`, `getnameinfo`, `GetNameInfoW`, `freeaddrinfo`), the
//! old `gethostbyname`/`gethostbyaddr`, `gethostname`, and the text forms
//! of addresses (`inet_addr`, `inet_ntoa`, `inet_ntop`, `inet_pton`).
//!
//! A lookup is one `op::RESOLVE` or `op::NAME_INFO` request, run by the NT
//! layer off its lock with the host's glibc. Its answer is a flat neutral
//! list; the `addrinfo` chain is built here, one process-heap block per
//! node holding the node, its `sockaddr` and (on the first) the canonical
//! name, so `freeaddrinfo` frees each node from the one it is given.

use core::mem::size_of;

use alloc::vec::Vec;

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{AddrInfo, HostEnt, Plain};
use nt_types::socket::{self as ns, Addr, HOST_NAME, MAX_TRANSFER, ai, family, kind, ni, op, proto as np};
use winsock::error::*;
use winsock::proto::{self, AF_INET, AF_INET6, SOCKADDR_IN6_SIZE};
use winsock::text;

use crate::imports::{HeapBlock, ProcessHeap};
use crate::{R, check, fail, gate, int, pointer, ptr, started, thread};

type Bytes = Vec<u8, ProcessHeap>;

fn bytes() -> Bytes {
    Vec::new_in(ProcessHeap::new())
}

/// The NUL-terminated byte string at `at`, copied in.
fn c_string(at: u64) -> R<Bytes> {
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
fn wide_string(at: u64) -> R<Bytes> {
    let units = ptr::wide_str(ptr::GuestPtr::new(at));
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
struct Resolved {
    out: Bytes,
    count: usize,
    canon_len: usize,
}

impl Resolved {
    /// The canonical name follows the [`ns::ResolvedHeader`].
    const NAME_AT: usize = <ns::ResolvedHeader as Plain>::SIZE;

    fn canonical(&self) -> &[u8] {
        &self.out[Self::NAME_AT..Self::NAME_AT + self.canon_len]
    }

    /// Entry `i`: neutral family, kind, protocol and address.
    fn entry(&self, i: usize) -> Option<(u32, u32, u32, Addr)> {
        let at = Self::NAME_AT + self.canon_len + i * ns::RESOLVED_SIZE;
        let e = ns::Resolved::read_from(self.out.get(at..)?)?;
        Some((e.family, e.kind, e.protocol, e.addr))
    }
}

/// `op::RESOLVE` of `node` and `service` with neutral hints. A reply
/// longer than the first buffer is asked again with the length it needs.
fn resolve(node: Option<&[u8]>, service: Option<&[u8]>, hints: (u32, u32, u32, u32)) -> R<Resolved> {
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
        let next = field!(ptr::GuestPtr::<AddrInfo>::new(p), AddrInfo.next).read();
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
            addrlen: salen as u64,
            canonname,
            addr: node + SOCKADDR_AT,
            next: 0,
        });
        if head == 0 {
            head = node;
        } else {
            field!(ptr::GuestPtr::<AddrInfo>::new(prev), AddrInfo.next).write(node);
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
    ptr::write_u64(res, head);
    Ok(())
}

/// The return value of a resolver call: 0, or the error, also set (Learn).
fn resolver_result(r: R<()>) -> i32 {
    match r {
        Ok(()) => 0,
        Err(e) => {
            fail(e);
            e as i32
        }
    }
}

pub extern "system" fn getaddrinfo(node: u64, service: u64, hints: u64, res: u64) -> i32 {
    resolver_result(started().and_then(|()| {
        if res == 0 {
            return Err(WSAEINVAL);
        }
        ptr::write_u64(res, 0);
        let node = if node == 0 { None } else { Some(c_string(node)?) };
        let service = if service == 0 { None } else { Some(c_string(service)?) };
        addrinfo(node, service, hints, res, false)
    }))
}

pub extern "system" fn GetAddrInfoW(node: u64, service: u64, hints: u64, res: u64) -> i32 {
    resolver_result(started().and_then(|()| {
        if res == 0 {
            return Err(WSAEINVAL);
        }
        ptr::write_u64(res, 0);
        let node = if node == 0 { None } else { Some(wide_string(node)?) };
        let service = if service == 0 { None } else { Some(wide_string(service)?) };
        addrinfo(node, service, hints, res, true)
    }))
}

/// `freeaddrinfo` and `FreeAddrInfoW`: one function, as on Windows.
pub extern "system" fn freeaddrinfo(ai: u64) {
    free_chain(ai);
}

/// `op::NAME_INFO` of `a`: the host and service names.
fn name_info(a: &Addr, flags: u32) -> R<(Bytes, Bytes)> {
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
    let a = crate::sock::sockaddr_in(sa, salen)?;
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
    sa: u64,
    salen: i32,
    host: u64,
    hostlen: u32,
    serv: u64,
    servlen: u32,
    flags: i32,
) -> i32 {
    resolver_result(nameinfo(sa, salen, host, hostlen, serv, servlen, flags, false))
}

pub extern "system" fn GetNameInfoW(
    sa: u64,
    salen: i32,
    host: u64,
    hostlen: u32,
    serv: u64,
    servlen: u32,
    flags: i32,
) -> i32 {
    resolver_result(nameinfo(sa, salen, host, hostlen, serv, servlen, flags, true))
}

/// `gethostname(name, namelen)`: "MINWINE" (D749 item 10); a buffer
/// shorter than it and its NUL is `WSAEFAULT` (Learn).
pub extern "system" fn gethostname(name: u64, namelen: i32) -> i32 {
    int(started().and_then(|()| {
        if name == 0 || namelen < 0 || (namelen as usize) < HOST_NAME.len() + 1 {
            return Err(WSAEFAULT);
        }
        ptr::write_out(name, HOST_NAME.as_bytes());
        ptr::GuestPtr::<u8>::new(name).add(HOST_NAME.len()).write(0);
        Ok(0)
    }))
}

/// The most addresses a `hostent` lists (Windows' `MAXADDRS` is 35).
const MAX_ADDRS: usize = 35;

/// Write this thread's `hostent`: `name`, no aliases, `addrs` of `length`
/// bytes each of type `af`. The name is cut to fit the buffer.
fn hostent(name: &[u8], af: i32, length: usize, addrs: &[[u8; 16]]) -> R<u64> {
    // The `hostent`, an empty alias list, the address list and its NULL,
    // the addresses, then the name.
    let base = thread::buffers().ok_or(WSAENOBUFS)? + thread::HOSTENT;
    let end = base + thread::HOSTENT_SIZE;
    let entry = ptr::GuestPtr::<HostEnt>::new(base);
    let aliases = entry.add(1).cast::<u64>();
    let list = aliases.add(1);
    let data = list.add(addrs.len() + 1).cast::<u8>();
    let name_at = data.add(length * addrs.len());
    let room = (end - name_at.addr() - 1) as usize;
    let name = &name[..name.len().min(room)];
    aliases.write(0);
    for (i, a) in addrs.iter().enumerate() {
        let at = data.add(i * length);
        ptr::write_bytes(at, &a[..length]);
        list.add(i).write(at.addr());
    }
    list.add(addrs.len()).write(0);
    ptr::write_bytes(name_at, name);
    name_at.add(name.len()).write(0);
    entry.write(HostEnt {
        name: name_at.addr(),
        aliases: aliases.addr(),
        addrtype: af as i16,
        length: length as i16,
        addr_list: list.addr(),
    });
    Ok(base)
}

/// `gethostbyname(name)`: the IPv4 addresses of `name` (NULL or empty:
/// this host's, Learn), in this thread's `hostent`.
pub extern "system" fn gethostbyname(name: u64) -> u64 {
    pointer(started().and_then(|()| {
        let mut queried = if name == 0 { bytes() } else { c_string(name)? };
        if queried.is_empty() {
            queried.try_reserve_exact(HOST_NAME.len()).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
            queried.extend_from_slice(HOST_NAME.as_bytes());
        }
        let r = resolve(Some(&queried), None, (ai::CANONNAME, family::V4, kind::STREAM, np::TCP))?;
        let mut addrs = [[0u8; 16]; MAX_ADDRS];
        let mut n = 0;
        for i in 0..r.count {
            let Some((_, _, _, a)) = r.entry(i) else { break };
            let mut ip = [0u8; 16];
            ip[..4].copy_from_slice(&a.v4_ip());
            if a.family == family::V4 && n < MAX_ADDRS && !addrs[..n].contains(&ip) {
                addrs[n] = ip;
                n += 1;
            }
        }
        if n == 0 {
            return Err(WSANO_DATA);
        }
        let canon = r.canonical();
        let shown = if canon.is_empty() { &queried[..] } else { canon };
        hostent(shown, AF_INET, 4, &addrs[..n])
    }))
}

/// `gethostbyaddr(addr, len, type)`: the host name of an IPv4 or IPv6
/// address (`NI_NAMEREQD`), in this thread's `hostent`.
pub extern "system" fn gethostbyaddr(addr: u64, len: i32, ty: i32) -> u64 {
    pointer(started().and_then(|()| {
        if addr == 0 {
            return Err(WSAEFAULT);
        }
        let mut ip = [0u8; 16];
        let (a, length) = match ty {
            AF_INET if len >= 4 => {
                ptr::read_in(addr, &mut ip[..4]);
                (Addr::v4([ip[0], ip[1], ip[2], ip[3]], 0), 4)
            }
            AF_INET6 if len >= 16 => {
                ptr::read_in(addr, &mut ip);
                (Addr::v6(ip, 0, 0, 0), 16)
            }
            AF_INET | AF_INET6 => return Err(WSAEFAULT),
            _ => return Err(WSAEAFNOSUPPORT),
        };
        let (h, _) = name_info(&a, ni::NAMEREQD | ni::NUMERICSERV)?;
        hostent(&h, ty, length, &[ip])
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
pub extern "system" fn inet_addr(cp: u64) -> u32 {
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
    let Some(base) = thread::buffers() else {
        fail(WSAENOBUFS);
        return 0;
    };
    let mut b = [0u8; 16];
    let n = text::ntop4(addr.to_le_bytes(), &mut b).unwrap_or(0);
    let at = base + thread::NTOA;
    ptr::write_out(at, &b[..n + 1]);
    at
}

/// `inet_ntop(Family, pAddr, pStringBuf, StringBufSize)`: a NULL buffer or
/// one too small is `WSA_INVALID_PARAMETER` (Learn), another family
/// `WSAEAFNOSUPPORT`.
pub extern "system" fn inet_ntop(af: i32, addr: u64, buf: u64, size: u64) -> u64 {
    pointer((|| {
        let (out, n) = ntop_text(af, addr, buf, size)?;
        ptr::write_out(buf, &out[..n + 1]);
        Ok(buf)
    })())
}

/// The text of `af`'s address at `addr` with its NUL, after
/// `inet_ntop`'s checks of the family and of a buffer of `size` units.
fn ntop_text(af: i32, addr: u64, buf: u64, size: u64) -> Result<([u8; 46], usize), u32> {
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
pub extern "system" fn inet_pton(af: i32, src: u64, dst: u64) -> i32 {
    if af != AF_INET && af != AF_INET6 {
        fail(WSAEAFNOSUPPORT);
        return -1;
    }
    if src == 0 || dst == 0 {
        fail(WSAEFAULT);
        return -1;
    }
    let Some((b, n)) = short_text::<64>(src) else { return 0 };
    let s = &b[..n];
    match af {
        AF_INET => text::pton4(s).map(|ip| ptr::write_out(dst, &ip)),
        _ => text::pton6(s).map(|ip| ptr::write_out(dst, &ip)),
    }
    .map_or(0, |()| 1)
}

/// `InetNtopW(Family, pAddr, pStringBuf, StringBufSize)` (D907): as
/// `inet_ntop`, the text in UTF-16 and the size in characters (Learn).
pub extern "system" fn InetNtopW(af: i32, addr: u64, buf: u64, size: u64) -> u64 {
    pointer((|| {
        let (out, n) = ntop_text(af, addr, buf, size)?;
        let to = ptr::GuestPtr::<u16>::new(buf);
        for (i, &c) in out[..n + 1].iter().enumerate() {
            to.add(i).write(u16::from(c));
        }
        Ok(buf)
    })())
}
