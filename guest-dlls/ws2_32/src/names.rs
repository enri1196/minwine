//! Names (D749 items 8 and 10): the resolver (`getaddrinfo`,
//! `GetAddrInfoW`, `getnameinfo`, `GetNameInfoW`, `freeaddrinfo`), the
//! old `gethostbyname`/`gethostbyaddr`, `gethostname`, the protocol and
//! service lookups (D1074), and the text forms of addresses (`inet_addr`,
//! `inet_ntoa`, `inet_ntop`, `inet_pton`, `WSAAddressToStringW`,
//! `WSAStringToAddressW`).
//!
//! A lookup is one `op::RESOLVE` or `op::NAME_INFO` request, run by the NT
//! layer off its lock with the host's glibc. Its answer is a flat neutral
//! list, of which [`crate::chain`] makes the program's `addrinfo` chain.

use guest_common::field;
use nt_types::abi::{AddrInfo, HostEnt, Plain, ProtoEnt, ServEnt, WsaProtocolInfoW};
use nt_types::socket::{self as ns, Addr, HOST_NAME, MAX_TRANSFER, ai, family, kind, ni, op, proto as np};
use nt_types::{NtStatus, Ptr};
use winsock::database::{self, Protocol, Service};
use winsock::proto::{self, AF_INET, AF_INET6, SOCKADDR_IN_SIZE, SOCKADDR_IN6_SIZE};
use winsock::text::{self, Stored};

use crate::address::{self, SockAddr};
use crate::chain::Chain;
use crate::error::*;
use crate::ptr::{self, GuestPtr};
use crate::request::ask_host;
use crate::started;
use crate::text::{Bytes, Place, Unit, bytes, copy_of, needed, optional, str_of, touch};
use crate::thread::{self, Buffers};

/// What a lookup is asked for: the flags and the family in the host's neutral
/// numbers, and the two that only come back with each address in Windows'.
#[derive(Clone, Copy)]
pub struct Hints {
    pub flags: u32,
    pub family: u32,
    pub socket_type: i32,
    pub protocol: i32,
}

impl Hints {
    /// The hints of an `addrinfo` or `addrinfoex`: its four numbers.
    pub fn new(flags: i32, af: i32, socket_type: i32, protocol: i32) -> R<Hints> {
        let (flags, family) = proto::hints(flags, af)?;
        Ok(Hints { flags, family, socket_type, protocol })
    }

    /// Whether the canonical name is asked for.
    pub fn canonical(self) -> bool {
        self.flags & ai::CANONNAME != 0
    }
}

/// An address of an answer, with Windows' numbers of its socket.
pub struct Found {
    pub addr: Addr,
    pub socket_type: i32,
    pub protocol: i32,
}

/// One `op::RESOLVE` answer, the canonical name and the addresses, and what they
/// were asked for with.
pub struct Resolved {
    out: Bytes,
    pub count: usize,
    canon_len: usize,
    port: u16,
    socket_type: i32,
    protocol: i32,
    /// No host was named: the addresses are this one's own.
    own: bool,
    /// The host's address, if it was given as a number.
    number: Option<Addr>,
    /// The name asked for was `localhost`.
    localhost: bool,
}

impl Resolved {
    /// The canonical name follows the [`ns::ResolvedHeader`].
    const NAME_AT: usize = <ns::ResolvedHeader as Plain>::SIZE;

    /// The canonical name: a number's is the text of the address with the port
    /// (native run B15), and `localhost` is a name of this computer (B12).
    pub fn canonical(&self) -> R<Bytes> {
        if let Some(addr) = self.number {
            let (text, n) = text::sockaddr_text(&Addr { port: self.port, ..addr }).ok_or(WSANO_RECOVERY)?;
            return copy_of(&text[..n]);
        }
        copy_of(if self.localhost && self.canon_len != 0 {
            HOST_NAME.as_bytes()
        } else {
            &self.out[Self::NAME_AT..Self::NAME_AT + self.canon_len]
        })
    }

    /// The flags of the entry of `addr`: `AI_NUMERICHOST` for a numeric host
    /// (native run B9), but not for one mapped into IPv6 (B15).
    pub fn flags(&self, addr: &Addr) -> i32 {
        if self.number.is_some_and(|n| n.family == addr.family) { proto::AI_NUMERICHOST } else { 0 }
    }

    fn address(&self, i: usize) -> Option<Addr> {
        let at = Self::NAME_AT + self.canon_len + i * ns::RESOLVED_SIZE;
        Some(ns::Resolved::read_from(self.out.get(at..)?)?.addr)
    }

    /// The addresses, each with the port asked for: this host's own IPv6 first,
    /// whatever they are for (native run B9).
    pub fn entries(&self) -> impl Iterator<Item = Found> {
        let own_v4_last = |a: &Addr, last: bool| (self.own && a.family == family::V4) == last;
        let of = move |last| (0..self.count).map_while(|i| self.address(i)).filter(move |a| own_v4_last(a, last));
        of(false).chain(of(true)).filter(|a| proto::sockaddr_to(a).1 != 0).map(|a| Found {
            addr: Addr { port: self.port, ..a },
            socket_type: self.socket_type,
            protocol: self.protocol,
        })
    }
}

/// `op::RESOLVE` of `node`, and the port of `service`. The host is asked for one
/// type of socket, for each address to come once. A reply longer than the first
/// buffer is asked again with the length it needs.
pub fn resolve(node: Option<&[u8]>, service: Option<&[u8]>, hints: Hints) -> R<Resolved> {
    let numeric_service = hints.flags & ai::NUMERICSERV != 0;
    let (port, socket_type) = database::service(service.unwrap_or(&[]), hints.socket_type, numeric_service)?;
    let number = node.and_then(text::numeric_host);
    if let Some(node) = node
        && !is_host(node, hints)
    {
        return Err(WSAHOST_NOT_FOUND);
    }
    let localhost = node.is_some_and(is_localhost);
    let own = node.is_none();
    let node = number.map(|n| n.text).or(node);
    // The host wants one of the two.
    let service: Option<&[u8]> = own.then_some(b"0");
    let len = |s: Option<&[u8]>| s.map_or(ns::NO_STRING, |s| s.len() as u32);
    let header = ns::ResolveHeader {
        flags: hints.flags,
        family: hints.family,
        kind: kind::STREAM,
        protocol: np::TCP,
        node_len: len(node),
        service_len: len(service),
    };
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
        let (status, need) = ask_host(op::RESOLVE, &input, &mut out);
        if status == NtStatus::BUFFER_TOO_SMALL && need as usize > size && need <= MAX_TRANSFER {
            size = need as usize;
            continue;
        }
        // A number of the other family is no host of this one (native run B10).
        check(status).map_err(|e| if number.is_some() && e == WSANO_DATA { WSAHOST_NOT_FOUND } else { e })?;
        break;
    }
    let h = ns::ResolvedHeader::read_from(&out).ok_or(WSANO_RECOVERY)?;
    let (count, canon_len) = (h.count as usize, h.canon_len as usize);
    if Resolved::NAME_AT + canon_len + count * ns::RESOLVED_SIZE > out.len() {
        return Err(WSANO_RECOVERY);
    }
    let number = number.map(|n| n.addr);
    Ok(Resolved { out, count, canon_len, port, socket_type, protocol: hints.protocol, own, number, localhost })
}

/// Whether `node` can be a host at all: with `AI_NUMERICHOST` only a number is
/// one, and without it a number in one of the loose forms is not (native run
/// B15).
fn is_host(node: &[u8], hints: Hints) -> bool {
    let numeric = hints.flags & ai::NUMERICHOST != 0;
    text::numeric_host(node).map_or(!numeric, |n| numeric || !n.loose)
}

fn is_localhost(name: &[u8]) -> bool {
    name.strip_suffix(b".").unwrap_or(name).eq_ignore_ascii_case(b"localhost")
}

/// The name that a host of the name `name` has: this computer's for `localhost`
/// (native runs B8 and B12).
pub fn official(name: Bytes) -> R<Bytes> {
    if is_localhost(&name) { copy_of(HOST_NAME.as_bytes()) } else { Ok(name) }
}

/// The name asked for: an empty one, and `..localmachine`, is this
/// computer's (Learn).
pub fn host_or_own(name: Bytes) -> R<Bytes> {
    if name.is_empty() || name.eq_ignore_ascii_case(b"..localmachine") {
        copy_of(HOST_NAME.as_bytes())
    } else {
        Ok(name)
    }
}

/// `AI_CANONNAME` without a node, which has no name to give, is `WSAEINVAL` before
/// the other hints are judged (native run B15).
pub fn named(node: Option<&[u8]>, flags: i32) -> R<()> {
    if node.is_none() && flags & proto::AI_CANONNAME != 0 { Err(WSAEINVAL) } else { Ok(()) }
}

/// [`host_or_own`], but with `AI_NUMERICHOST` an empty name stays one, and is no
/// number (native run B15).
pub fn asked(name: Bytes, hints: Hints) -> R<Bytes> {
    if hints.flags & ai::NUMERICHOST != 0 { Ok(name) } else { host_or_own(name) }
}

/// `getaddrinfo`'s and `GetAddrInfoW`'s work: the hints checked (each
/// field past `ai_protocol` must be 0, else `WSANO_RECOVERY`, Learn), the
/// lookup made, the chain built at `*res`.
fn addrinfo<T: Unit>(
    node: GuestPtr<T>,
    service: GuestPtr<T>,
    hints: GuestPtr<AddrInfo>,
    res: GuestPtr<GuestPtr<AddrInfo>>,
) -> R<()> {
    started()?;
    if res.is_null() {
        return Err(WSAEINVAL);
    }
    res.write(GuestPtr::null());
    // Read before the names are copied: a bad pointer faults here.
    let h = if hints.is_null() { AddrInfo::default() } else { hints.read() };
    touch([node, service]);
    let (node, service) = (optional(node)?, optional(service)?);
    if [h.addrlen, h.canonname, h.addr, h.next].iter().any(|v| *v != 0) {
        return Err(WSANO_RECOVERY);
    }
    if node.is_none() && service.is_none() {
        return Err(WSAHOST_NOT_FOUND);
    }
    named(node.as_deref(), h.flags)?;
    let hints = Hints::new(h.flags, h.family, h.socktype, h.protocol)?;
    proto::hinted_type(h.socktype)?;
    let node = node.map(|n| asked(n, hints)).transpose()?;
    let r = resolve(node.as_deref(), service.as_deref(), hints)?;
    res.write(Chain::of::<T>(&r, hints.canonical())?.give());
    Ok(())
}

pub extern "system" fn getaddrinfo(
    node: GuestPtr<u8>,
    service: GuestPtr<u8>,
    hints: GuestPtr<AddrInfo>,
    res: GuestPtr<GuestPtr<AddrInfo>>,
) -> WsaError {
    resolver_result(addrinfo(node, service, hints, res))
}

pub extern "system" fn GetAddrInfoW(
    node: GuestPtr<u16>,
    service: GuestPtr<u16>,
    hints: GuestPtr<AddrInfo>,
    res: GuestPtr<GuestPtr<AddrInfo>>,
) -> WsaError {
    resolver_result(addrinfo(node, service, hints, res))
}

/// `freeaddrinfo` and `FreeAddrInfoW`: one function, as on Windows.
pub extern "system" fn freeaddrinfo(info: GuestPtr<AddrInfo>) {
    drop(Chain::given_back(info));
}

/// `op::NAME_INFO` of `a`: the host and service names.
pub fn name_info(a: &Addr, flags: u32) -> R<(Bytes, Bytes)> {
    const LENGTHS: usize = <ns::NameInfoLengths as Plain>::SIZE;
    let input: [u8; <ns::NameInfoRequest as Plain>::SIZE] = ns::encoded(&ns::NameInfoRequest { flags, addr: *a });
    // The lengths, then a host name of up to `NI_MAXHOST` and a service.
    let mut out = [0u8; LENGTHS + 1025 + 32];
    check(ask_host(op::NAME_INFO, &input, &mut out).0)?;
    let l = ns::NameInfoLengths::read_from(&out).ok_or(WSANO_RECOVERY)?;
    let (h, s) = (l.host as usize, l.service as usize);
    let host = copy_of(out.get(LENGTHS..LENGTHS + h).ok_or(WSANO_RECOVERY)?)?;
    let service = copy_of(out.get(LENGTHS + h..LENGTHS + h + s).ok_or(WSANO_RECOVERY)?)?;
    Ok((host, service))
}

/// One of `getnameinfo`'s two outputs and its characters.
struct Output<T> {
    to: GuestPtr<T>,
    len: u32,
}

impl<T: Unit> Output<T> {
    /// Whether the program wants it: not one that is NULL or empty.
    fn wanted(&self) -> bool {
        !self.to.is_null() && self.len != 0
    }

    /// `name`, if wanted. In less room than for it and its NUL there is as much
    /// of it as there is room, without a NUL, or nothing if that is `short`'s
    /// error (native run B10).
    fn put(&self, name: &[u8], short: WsaError) -> R<()> {
        if !self.wanted() {
            return Ok(());
        }
        let text = core::str::from_utf8(name).map_err(|_| WSANO_RECOVERY)?;
        if T::count(text) < self.len as usize {
            T::put(self.to, text);
            return Ok(());
        }
        if short == ERROR_INSUFFICIENT_BUFFER {
            T::cut(self.to, text, self.len as usize);
        }
        Err(short)
    }
}

/// `getnameinfo`'s and `GetNameInfoW`'s work: an output that is not wanted is
/// not looked up (its numeric form is asked for instead).
fn nameinfo<T: Unit>(addr: (GuestPtr<SockAddr>, i32), host: Output<T>, service: Output<T>, flags: i32) -> WsaError {
    resolver_result(started().and_then(|()| {
        let a = address::read(addr.0, addr.1)?;
        let mut flags = proto::name_flags(flags);
        if !host.wanted() && !service.wanted() {
            return Err(WSAHOST_NOT_FOUND);
        }
        if !host.wanted() {
            flags |= ni::NUMERICHOST;
        }
        if !service.wanted() {
            flags |= ni::NUMERICSERV;
        }
        let (h, number) = name_info(&a, flags | ni::NUMERICSERV)?;
        host.put(&h, T::SHORT_HOST)?;
        // The names are those of `getservbyport`, not of the host's file (native
        // run B15).
        let over: &[u8] = if flags & ni::DGRAM != 0 { b"udp" } else { b"tcp" };
        let named = if flags & ni::NUMERICSERV != 0 { None } else { database::service_by_port(a.port, Some(over)) };
        service.put(named.map_or(&number, |e| e.name.as_bytes()), ERROR_INSUFFICIENT_BUFFER)
    }))
}

pub extern "system" fn getnameinfo(
    addr: GuestPtr<SockAddr>,
    len: i32,
    host: GuestPtr<u8>,
    host_len: u32,
    service: GuestPtr<u8>,
    service_len: u32,
    flags: i32,
) -> WsaError {
    let service = Output { to: service, len: service_len };
    nameinfo((addr, len), Output { to: host, len: host_len }, service, flags)
}

pub extern "system" fn GetNameInfoW(
    addr: GuestPtr<SockAddr>,
    len: i32,
    host: GuestPtr<u16>,
    host_len: u32,
    service: GuestPtr<u16>,
    service_len: u32,
    flags: i32,
) -> WsaError {
    let service = Output { to: service, len: service_len };
    nameinfo((addr, len), Output { to: host, len: host_len }, service, flags)
}

/// `gethostname`'s work: "MINWINE" (D749 item 10); a buffer of `len`
/// characters shorter than it and its NUL is `WSAEFAULT` (Learn).
fn host_name<T: Unit>(name: GuestPtr<T>, len: i32) -> i32 {
    done(started().and_then(|()| {
        if name.is_null() || usize::try_from(len).unwrap_or(0) <= T::count(HOST_NAME) {
            return Err(WSAEFAULT);
        }
        T::put(name, HOST_NAME);
        Ok(())
    }))
}

pub extern "system" fn gethostname(name: GuestPtr<u8>, len: i32) -> i32 {
    host_name(name, len)
}

/// `GetHostNameW(name, namelen)`: the length in characters (Learn).
pub extern "system" fn GetHostNameW(name: GuestPtr<u16>, len: i32) -> i32 {
    host_name(name, len)
}

/// The most addresses a `hostent` lists (Windows' `MAXADDRS` is 35).
const MAX_ADDRS: usize = 35;

/// The addresses of a host, all of one type, and its name, for a `hostent`.
pub struct Host {
    name: Bytes,
    /// `AF_*`, and the bytes of an address.
    af: i32,
    length: usize,
    addrs: [[u8; 16]; MAX_ADDRS],
    count: usize,
}

impl Host {
    /// Where the parts of its `hostent` are: the structure, an empty alias
    /// list, the address list and its NULL, the addresses, then the name.
    const ALIASES: usize = size_of::<HostEnt>();
    const LIST: usize = Self::ALIASES + size_of::<Ptr>();

    fn address_at(&self, i: usize) -> usize {
        Self::LIST + (self.count + 1) * size_of::<Ptr>() + i * self.length
    }

    /// The bytes [`write`](Self::write) needs.
    pub fn size(&self) -> usize {
        self.address_at(self.count) + self.name.len() + 1
    }

    /// The `hostent` at `to`, with what it points to.
    pub fn write(&self, to: Place) {
        self.write_named(to, &self.name);
    }

    fn write_named(&self, to: Place, name: &[u8]) {
        to.put::<Ptr>(Self::ALIASES, 0);
        let list_at = |i: usize| Self::LIST + i * size_of::<Ptr>();
        for (i, a) in self.addrs[..self.count].iter().enumerate() {
            to.put_bytes(self.address_at(i), &a[..self.length]);
            to.put(list_at(i), to.pointer(self.address_at(i)));
        }
        to.put::<Ptr>(list_at(self.count), 0);
        let name_at = self.address_at(self.count);
        to.put_bytes(name_at, name);
        to.put(name_at + name.len(), 0u8);
        to.put(
            0,
            HostEnt {
                name: to.pointer(name_at),
                aliases: to.pointer(Self::ALIASES),
                addrtype: self.af as i16,
                length: self.length as i16,
                addr_list: to.pointer(Self::LIST),
            },
        );
    }

    /// This thread's `hostent` of it, the name cut to fit.
    fn mine(&self) -> R<GuestPtr<HostEnt>> {
        let at = field!(thread::buffers()?, Buffers.host);
        let room = thread::HOST_SIZE - self.address_at(self.count) - 1;
        self.write_named(Place::here(at.into()), &self.name[..self.name.len().min(room)]);
        Ok(at.cast())
    }
}

/// The host name a lookup is for: NULL or empty is this host's (Learn).
pub fn queried(name: GuestPtr<u8>) -> R<Bytes> {
    match optional(name)? {
        Some(name) if !name.is_empty() => Ok(name),
        _ => copy_of(HOST_NAME.as_bytes()),
    }
}

/// The IPv4 addresses of `queried`.
pub fn lookup(queried: &[u8]) -> R<Host> {
    let hints = Hints { flags: ai::CANONNAME, family: family::V4, socket_type: 0, protocol: 0 };
    let r = resolve(Some(queried), None, hints)?;
    let mut addrs = [[0u8; 16]; MAX_ADDRS];
    let mut count = 0;
    for a in r.entries().map(|e| e.addr).filter(|a| a.family == family::V4) {
        let mut ip = [0u8; 16];
        ip[..4].copy_from_slice(&a.v4_ip());
        if count < MAX_ADDRS && !addrs[..count].contains(&ip) {
            addrs[count] = ip;
            count += 1;
        }
    }
    if count == 0 {
        return Err(WSANO_DATA);
    }
    let mut name = r.canonical()?;
    if name.is_empty() {
        name = copy_of(queried)?;
    }
    Ok(Host { name, af: AF_INET, length: 4, addrs, count })
}

/// `gethostbyname(name)`: the IPv4 addresses of `name` (NULL or empty:
/// this host's, Learn), in this thread's `hostent`.
pub extern "system" fn gethostbyname(name: GuestPtr<u8>) -> GuestPtr<HostEnt> {
    pointer(started().and_then(|()| lookup(&queried(name)?)?.mine()))
}

/// An address to look a host up by.
pub enum HostAddress {
    V4([u8; 4]),
    V6([u8; 16]),
}

impl HostAddress {
    /// The address of type `ty` in the `len` bytes at `addr`.
    pub fn read(addr: GuestPtr<u8>, len: i32, ty: i32) -> R<HostAddress> {
        if addr.is_null() {
            return Err(WSAEFAULT);
        }
        match ty {
            AF_INET if len >= 4 => Ok(HostAddress::V4(addr.cast().read())),
            AF_INET6 if len >= 16 => Ok(HostAddress::V6(addr.cast().read())),
            AF_INET | AF_INET6 => Err(WSAEFAULT),
            _ => Err(WSAEAFNOSUPPORT),
        }
    }

    /// The host of this address (`NI_NAMEREQD`).
    pub fn lookup(&self) -> R<Host> {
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
        Ok(Host { name: official(name)?, af, length, addrs, count: 1 })
    }
}

/// `gethostbyaddr(addr, len, type)`: the host name of an IPv4 or IPv6
/// address, in this thread's `hostent`.
pub extern "system" fn gethostbyaddr(addr: GuestPtr<u8>, len: i32, ty: i32) -> GuestPtr<HostEnt> {
    pointer(started().and_then(|()| HostAddress::read(addr, len, ty)?.lookup()?.mine()))
}

/// The pointers of an entry's strings.
struct Strings {
    aliases: Ptr,
    name: Ptr,
    proto: Ptr,
}

/// Write `aliases`' pointers and their NULL at `at`, then `name`, `proto` and
/// the aliases' text, [`strings_size`] bytes.
fn entry_strings(to: Place, at: usize, name: &str, proto: &str, aliases: &[&str]) -> Strings {
    let list_at = |i: usize| at + i * size_of::<Ptr>();
    let mut next = list_at(aliases.len() + 1);
    let mut put = |s: &str| {
        let start = next;
        to.put_text::<u8>(start, s);
        next += s.len() + 1;
        to.pointer(start)
    };
    let (name, proto) = (put(name), put(proto));
    for (i, a) in aliases.iter().enumerate() {
        to.put(list_at(i), put(a));
    }
    to.put::<Ptr>(list_at(aliases.len()), 0);
    Strings { aliases: to.pointer(at), name, proto }
}

/// The bytes [`entry_strings`] writes.
fn strings_size(name: &str, proto: &str, aliases: &[&str]) -> usize {
    let text = |s: &str| s.len() + 1;
    (aliases.len() + 1) * size_of::<Ptr>() + text(name) + text(proto) + aliases.iter().map(|a| text(a)).sum::<usize>()
}

/// An entry of the protocol or the service database. This thread's areas,
/// `ENTRY_SIZE` bytes each, hold every one (a test of `winsock::database`).
pub enum Entry {
    Protocol(&'static Protocol),
    Service(&'static Service),
}

impl Entry {
    /// The entry found; `WSANO_DATA` for none (inferred).
    pub fn protocol(found: Option<&'static Protocol>) -> R<Entry> {
        found.map(Entry::Protocol).ok_or(WSANO_DATA)
    }

    pub fn service(found: Option<&'static Service>) -> R<Entry> {
        found.map(Entry::Service).ok_or(WSANO_DATA)
    }

    /// The bytes [`write`](Self::write) needs.
    pub fn size(&self) -> usize {
        match self {
            Entry::Protocol(e) => size_of::<ProtoEnt>() + strings_size(e.name, "", e.aliases),
            Entry::Service(e) => size_of::<ServEnt>() + strings_size(e.name, e.proto, e.aliases),
        }
    }

    /// The `protoent` or `servent` at `to` with all it points to.
    pub fn write(&self, to: Place) {
        match self {
            Entry::Protocol(e) => {
                let Strings { aliases, name, .. } = entry_strings(to, size_of::<ProtoEnt>(), e.name, "", e.aliases);
                to.put(0, ProtoEnt { name, aliases, proto: e.number });
            }
            Entry::Service(e) => {
                let Strings { aliases, name, proto } =
                    entry_strings(to, size_of::<ServEnt>(), e.name, e.proto, e.aliases);
                to.put(0, ServEnt { name, aliases, proto, port: e.port.to_be_bytes() });
            }
        }
    }
}

/// This thread's `protoent` of `found`.
fn my_protocol(found: Option<&'static Protocol>) -> R<GuestPtr<ProtoEnt>> {
    let entry = Entry::protocol(found)?;
    let at = field!(thread::buffers()?, Buffers.protocol);
    entry.write(Place::here(at.into()));
    Ok(at.cast())
}

/// This thread's `servent` of `found`.
fn my_service(found: Option<&'static Service>) -> R<GuestPtr<ServEnt>> {
    let entry = Entry::service(found)?;
    let at = field!(thread::buffers()?, Buffers.service);
    entry.write(Place::here(at.into()));
    Ok(at.cast())
}

/// `getprotobyname(name)`: a NULL name is `WSAEFAULT`.
pub extern "system" fn getprotobyname(name: GuestPtr<u8>) -> GuestPtr<ProtoEnt> {
    pointer(started().and_then(|()| my_protocol(database::protocol_by_name(&needed(name)?))))
}

/// `getprotobynumber(number)`: the number in host order.
pub extern "system" fn getprotobynumber(number: i32) -> GuestPtr<ProtoEnt> {
    pointer(started().and_then(|()| my_protocol(database::protocol_by_number(number))))
}

/// The service `name` over `proto`, NULL for any (Learn); a NULL name is
/// `WSAEFAULT`.
pub fn service_named(name: GuestPtr<u8>, proto: GuestPtr<u8>) -> R<Option<&'static Service>> {
    if name.is_null() {
        return Err(WSAEFAULT);
    }
    touch([name, proto]);
    let (name, proto) = (needed(name)?, optional(proto)?);
    Ok(database::service_by_name(&name, proto.as_deref()))
}

/// `getservbyname(name, proto)`: a NULL name is `WSAEFAULT`, a NULL protocol
/// is any (Learn).
pub extern "system" fn getservbyname(name: GuestPtr<u8>, proto: GuestPtr<u8>) -> GuestPtr<ServEnt> {
    pointer(started().and_then(|()| my_service(service_named(name, proto)?)))
}

/// `getservbyport(port, proto)`: the port in network order, in the low 16
/// bits (the rest is not looked at, inferred).
pub extern "system" fn getservbyport(port: i32, proto: GuestPtr<u8>) -> GuestPtr<ServEnt> {
    pointer(started().and_then(|()| {
        let proto = optional(proto)?;
        my_service(database::service_by_port(u16::from_be(port as u16), proto.as_deref()))
    }))
}

/// `inet_addr(cp)`: `INADDR_NONE` for NULL or anything not an address.
pub extern "system" fn inet_addr(cp: GuestPtr<u8>) -> u32 {
    if cp.is_null() {
        return text::INADDR_NONE;
    }
    // Text past 256 bytes ends the address anyway.
    let mut b = [0u8; 256];
    let mut n = 0;
    while n < b.len() {
        b[n] = cp.add(n).read();
        if b[n] == 0 {
            break;
        }
        n += 1;
    }
    text::inet_addr(&b[..n])
}

/// `inet_ntoa(in)`: this thread's 16-byte buffer; NULL without memory.
pub extern "system" fn inet_ntoa(addr: u32) -> GuestPtr<u8> {
    pointer(thread::buffers().map(|mine| {
        let mut b = [0u8; 16];
        let n = text::ntop4(addr.to_le_bytes(), &mut b).unwrap_or(0);
        let to = field!(mine, Buffers.address);
        Place::here(to.into()).put_text::<u8>(0, str_of(&b[..n]));
        to.cast()
    }))
}

/// `inet_ntop`'s and `InetNtopW`'s work: the text of `af`'s address at
/// `addr` in `buf`, of `size` characters. A NULL buffer or one too small is
/// `WSAEINVAL` (native run B9; Learn has `WSA_INVALID_PARAMETER`), another family
/// `WSAEAFNOSUPPORT`.
fn ntop<T: Unit>(af: i32, addr: GuestPtr<u8>, buf: GuestPtr<T>, size: Ptr) -> GuestPtr<T> {
    let mut out = [0u8; 46];
    let n = match af {
        AF_INET => text::ntop4(addr.cast().read(), &mut out),
        AF_INET6 => text::ntop6(addr.cast().read(), &mut out),
        _ => return pointer(Err(WSAEAFNOSUPPORT)),
    };
    let Some(n) = n.filter(|n| !buf.is_null() && nt_types::wide(size) > *n as u64) else {
        return pointer(Err(WSAEINVAL));
    };
    T::put(buf, str_of(&out[..n]));
    buf
}

/// `inet_ntop(Family, pAddr, pStringBuf, StringBufSize)`.
pub extern "system" fn inet_ntop(af: i32, addr: GuestPtr<u8>, buf: GuestPtr<u8>, size: Ptr) -> GuestPtr<u8> {
    ntop(af, addr, buf, size)
}

/// `InetNtopW(Family, pAddr, pStringBuf, StringBufSize)` (D907): the size in
/// characters (Learn).
pub extern "system" fn InetNtopW(af: i32, addr: GuestPtr<u8>, buf: GuestPtr<u16>, size: Ptr) -> GuestPtr<u16> {
    ntop(af, addr, buf, size)
}

/// `inet_pton`'s and `InetPtonW`'s work: 1 with the address of `af` at `dst`,
/// 0 for text that is none, which the wide form alone calls `WSAEINVAL`
/// (native run B15), or -1 with `WSAEAFNOSUPPORT` (another family) or
/// `WSAEFAULT` (a NULL pointer). What could be read of an address before the text
/// went wrong is stored too (B15).
fn pton<T: Unit>(af: i32, src: GuestPtr<T>, dst: GuestPtr<u8>) -> i32 {
    if af != AF_INET && af != AF_INET6 {
        return int(Err(WSAEAFNOSUPPORT));
    }
    if src.is_null() || dst.is_null() {
        return int(Err(WSAEFAULT));
    }
    let family = if af == AF_INET { family::V4 } else { family::V6 };
    let read = T::short::<64>(src).map_or_else(|_| Stored::default(), |s| Stored::of(s.as_bytes(), family));
    ptr::write_bytes(dst, read.bytes());
    if !read.whole && T::NO_ADDRESS != WsaError::NONE {
        T::NO_ADDRESS.set();
    }
    i32::from(read.whole)
}

/// `inet_pton(Family, pszAddrString, pAddrBuf)`.
pub extern "system" fn inet_pton(af: i32, src: GuestPtr<u8>, dst: GuestPtr<u8>) -> i32 {
    pton(af, src, dst)
}

/// `InetPtonW(Family, pszAddrString, pAddrBuf)`.
pub extern "system" fn InetPtonW(af: i32, src: GuestPtr<u16>, dst: GuestPtr<u8>) -> i32 {
    pton(af, src, dst)
}

/// `WSAAddressToString`'s work (D1075): the text of an IPv4 or IPv6
/// `sockaddr` with its scope and port. The length, in characters with the
/// NUL, is written back, also when the buffer is too small (`WSAEFAULT`,
/// Learn).
fn address_text<T: Unit>(addr: GuestPtr<SockAddr>, addr_len: u32, buf: GuestPtr<T>, len: GuestPtr<u32>) -> i32 {
    done(started().and_then(|()| {
        if len.is_null() {
            return Err(WSAEFAULT);
        }
        // Learn: `WSAEINVAL` for a family no provider has, whatever the length;
        // no length at all is that too (native run B15).
        if addr_len == 0 || !addr.is_null() && !matches!(address::family_at(addr), AF_INET | AF_INET6) {
            return Err(WSAEINVAL);
        }
        let a = address::read(addr, i32::try_from(addr_len).unwrap_or(i32::MAX))?;
        let (text, n) = text::sockaddr_text(&a).ok_or(WSAEINVAL)?;
        let room = len.read();
        len.write(n as u32 + 1);
        if buf.is_null() || (room as usize) <= n {
            return Err(WSAEFAULT);
        }
        T::put(buf, str_of(&text[..n]));
        Ok(())
    }))
}

/// `WSAAddressToStringW(lpsaAddress, dwAddressLength, lpProtocolInfo,
/// lpszAddressString, lpdwAddressStringLength)`. The protocol information is
/// not looked at: every provider here writes the same text.
pub extern "system" fn WSAAddressToStringW(
    addr: GuestPtr<SockAddr>,
    addr_len: u32,
    _info: GuestPtr<WsaProtocolInfoW>,
    buf: GuestPtr<u16>,
    len: GuestPtr<u32>,
) -> i32 {
    address_text(addr, addr_len, buf, len)
}

/// `WSAAddressToStringA`: [`WSAAddressToStringW`] in bytes.
pub extern "system" fn WSAAddressToStringA(
    addr: GuestPtr<SockAddr>,
    addr_len: u32,
    _info: GuestPtr<crate::sock::WsaProtocolInfoA>,
    buf: GuestPtr<u8>,
    len: GuestPtr<u32>,
) -> i32 {
    address_text(addr, addr_len, buf, len)
}

/// `WSAStringToAddress`'s work (D1075): the `sockaddr` of a numeric address
/// with an optional scope and port; anything else is `WSAEINVAL`. The room comes
/// first: if it is too small, the length it needs is written back (`WSAEFAULT`,
/// Learn) and the text is not looked at. Text that is no address leaves a
/// `sockaddr` of zeroes (native run B15; Windows leaves there also the parts of
/// the address that it has read).
fn text_address<T: Unit>(string: GuestPtr<T>, af: i32, addr: GuestPtr<SockAddr>, len: GuestPtr<i32>) -> i32 {
    done(started().and_then(|()| {
        if string.is_null() || len.is_null() {
            return Err(WSAEFAULT);
        }
        let (family, size) = match af {
            AF_INET => (family::V4, SOCKADDR_IN_SIZE),
            AF_INET6 => (family::V6, SOCKADDR_IN6_SIZE),
            _ => return Err(WSAEINVAL),
        };
        if addr.is_null() || usize::try_from(len.read()).map_or(true, |room| room < size) {
            len.write(size as i32);
            return Err(WSAEFAULT);
        }
        ptr::write_bytes(addr.cast(), &[0; SOCKADDR_IN6_SIZE][..size]);
        let s = T::short::<{ 2 * text::SOCKADDR_TEXT }>(string)?;
        let a = text::sockaddr_parse(s.as_bytes(), family).ok_or(WSAEINVAL)?;
        len.write(size as i32);
        ptr::write_bytes(addr.cast(), &proto::sockaddr_to(&a).0[..size]);
        Ok(())
    }))
}

/// `WSAStringToAddressW(AddressString, AddressFamily, lpProtocolInfo,
/// lpAddress, lpAddressLength)`.
pub extern "system" fn WSAStringToAddressW(
    string: GuestPtr<u16>,
    af: i32,
    _info: GuestPtr<WsaProtocolInfoW>,
    addr: GuestPtr<SockAddr>,
    len: GuestPtr<i32>,
) -> i32 {
    text_address(string, af, addr, len)
}

/// `WSAStringToAddressA`: [`WSAStringToAddressW`] of byte text.
pub extern "system" fn WSAStringToAddressA(
    string: GuestPtr<u8>,
    af: i32,
    _info: GuestPtr<crate::sock::WsaProtocolInfoA>,
    addr: GuestPtr<SockAddr>,
    len: GuestPtr<i32>,
) -> i32 {
    text_address(string, af, addr, len)
}
