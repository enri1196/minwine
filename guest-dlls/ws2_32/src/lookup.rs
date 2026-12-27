//! Name-space queries (P17, D1325): `GetAddrInfoEx` with its asynchronous
//! forms, `SetAddrInfoEx`, and the `WSALookupService` calls. The one name
//! space is DNS, asked through the host's resolver as `getaddrinfo` does
//! (`names::resolve`).
//!
//! An asynchronous lookup is an entry of [`PENDING`]: where its result goes.
//! Its thread, its time limit and `GetAddrInfoExCancel` each end it by
//! taking the entry, so exactly one of them completes it. The host's lookup
//! itself cannot be stopped; its thread runs on and finds the entry gone
//! (Learn allows this: "these operations will continue running").

use core::mem::size_of;
use core::sync::atomic::{AtomicU32, Ordering};
use nt_types::{Ptr, narrow};

use alloc::boxed::Box;
use alloc::vec::Vec;

use guest_common::field;
use guest_common::handles::Table;
use guest_common::sync::SpinLock;
use nt_types::abi::{AddrInfoEx, CsAddrInfo, Guid, Overlapped, SocketAddress, TimeVal, WsaQuerySet};
use nt_types::socket::{Addr, HOST_NAME, ai, family, kind, ni, proto as np};
use winsock::connect::millis;
use winsock::error::*;
use winsock::namespace::{self, Class, PROVIDER};
use winsock::overlapped::{self as ov, STATUS_PENDING};
use winsock::proto::{self, SOCKADDR_IN6_SIZE};
use winsock::text;

use crate::catalog::{guid, write_text};
use crate::imports::{self as im, HeapBlock, ProcessHeap};
use crate::names::{self, Bytes, Resolved};
use crate::ptr::GuestPtr;
use crate::{R, int, ptr, started};

/// The name asked for: an empty one, and `..localmachine`, is this
/// computer's (Learn).
fn host_or_own(name: Bytes) -> R<Bytes> {
    if !name.is_empty() && !name.eq_ignore_ascii_case(b"..localmachine") {
        return Ok(name);
    }
    let mut own = names::bytes();
    own.try_reserve_exact(HOST_NAME.len()).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
    own.extend_from_slice(HOST_NAME.as_bytes());
    Ok(own)
}

/// What a `GetAddrInfoEx` asks.
struct Query {
    node: Option<Bytes>,
    service: Option<Bytes>,
    /// Neutral flags, family, kind and protocol.
    hints: (u32, u32, u32, u32),
    wide: bool,
}

impl Query {
    /// The host's lookup; the first node of the answer.
    fn run(&self) -> R<u64> {
        let r = names::resolve(self.node.as_deref(), self.service.as_deref(), self.hints)?;
        chain(&r, self.hints.0 & ai::CANONNAME != 0, self.wide)
    }
}

/// The `addrinfoex` chain of `r`, one process-heap block per node: the
/// node, its `sockaddr`, its provider's GUID and, in the first with
/// `AI_CANONNAME`, the canonical name.
fn chain(r: &Resolved, canon: bool, wide: bool) -> R<u64> {
    const SOCKADDR_AT: u64 = size_of::<AddrInfoEx>() as u64;
    const PROVIDER_AT: u64 = SOCKADDR_AT + SOCKADDR_IN6_SIZE as u64 + 4;
    const NAME_AT: u64 = PROVIDER_AT + size_of::<Guid>() as u64;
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
        let Some(block) = HeapBlock::new_zeroed(NAME_AT + if with_name { name_size } else { 0 }) else {
            free_chain(head);
            return Err(WSA_NOT_ENOUGH_MEMORY);
        };
        let node = block.into_raw();
        ptr::write_out(node + SOCKADDR_AT, &sa[..salen]);
        GuestPtr::<Guid>::new(node + PROVIDER_AT).write(PROVIDER);
        if with_name {
            write_text(node + NAME_AT, name, wide);
        }
        GuestPtr::<AddrInfoEx>::new(node).write(AddrInfoEx {
            family: proto::family_to(f),
            socktype: proto::kind_to(k),
            protocol: proto::protocol_to(p),
            addrlen: narrow(salen as u64),
            canonname: narrow(if with_name { node + NAME_AT } else { 0 }),
            addr: narrow(node + SOCKADDR_AT),
            provider: narrow(node + PROVIDER_AT),
            ..AddrInfoEx::default()
        });
        if head == 0 {
            head = node;
        } else {
            field!(GuestPtr::<AddrInfoEx>::new(prev), AddrInfoEx.next).write(narrow(node));
        }
        prev = node;
    }
    if head == 0 { Err(WSAHOST_NOT_FOUND) } else { Ok(head) }
}

fn free_chain(mut p: u64) {
    while p != 0 {
        let next = nt_types::wide(field!(GuestPtr::<AddrInfoEx>::new(p), AddrInfoEx.next).read());
        drop(HeapBlock::from_raw(p));
        p = next;
    }
}

/// `FreeAddrInfoEx` and `FreeAddrInfoExW`: one function, as on Windows.
pub extern "system" fn FreeAddrInfoEx(info: Ptr) {
    free_chain(nt_types::wide(info));
}

/// Where an asynchronous lookup's result goes.
#[derive(Clone, Copy)]
struct Pending {
    id: u32,
    overlapped: u64,
    routine: u64,
    /// `ppResult`.
    result: u64,
}

/// The lookups that nothing has completed yet. One more is
/// `WSA_NOT_ENOUGH_MEMORY`.
static PENDING: SpinLock<[Option<Pending>; 256]> = SpinLock::new([None; 256]);

/// The last lookup's number, which is its handle: a number is not used
/// again, so a late thread never takes another lookup's entry.
static LAST: AtomicU32 = AtomicU32::new(0);

fn register(overlapped: u64, routine: u64, result: u64) -> R<u32> {
    let id = loop {
        let n = LAST.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        if n != 0 {
            break n;
        }
    };
    let mut list = PENDING.lock();
    let free = list.iter_mut().find(|p| p.is_none()).ok_or(WSA_NOT_ENOUGH_MEMORY)?;
    *free = Some(Pending { id, overlapped, routine, result });
    Ok(id)
}

/// Take lookup `id`: whoever gets it completes it.
fn claim(id: u32) -> Option<Pending> {
    PENDING.lock().iter_mut().find(|p| p.is_some_and(|p| p.id == id))?.take()
}

/// Complete lookup `id` with `r`: the result written, `Pointer` set to
/// `ppResult` (Learn), then the completion routine called on this thread or
/// the event set. The answer of a lookup that is already completed is freed.
fn complete(id: u32, r: R<u64>) -> bool {
    let Some(p) = claim(id) else {
        free_chain(r.unwrap_or(0));
        return false;
    };
    ptr::write_ptr(p.result, r.unwrap_or(0));
    let o = GuestPtr::<Overlapped>::new(p.overlapped);
    field!(o, Overlapped.offset).cast::<Ptr>().write(narrow(p.result));
    let status = ov::completion_status(r.map(|_| ()).map_err(Some));
    let event = nt_types::wide_s(field!(o, Overlapped.event).read()) & !1;
    ptr::store_ptr_release(field!(o, Overlapped.internal).addr(), u64::from(status));
    if p.routine != 0 {
        ptr::call3(p.routine, u64::from(r.err().unwrap_or(0)), 0, p.overlapped);
    } else if event != 0 {
        im::NtSetEvent(event, 0);
    }
    true
}

/// A lookup on its way to its thread.
struct Job {
    query: Query,
    id: u32,
    /// The time limit in milliseconds; the thread that gets the job watches
    /// it and hands the lookup itself to a second one.
    limit: Option<u32>,
}

static JOBS: Table<Box<Job, ProcessHeap>, 256> = Table::new();

/// `GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS`.
const PIN_FROM_ADDRESS: u32 = 1 | 4;

/// Start `job` on a thread; the thread's handle. ws2_32 stays loaded from
/// then on: a cancelled lookup's thread may run on for long.
fn start(job: Job) -> R<u64> {
    let mut module = 0u64;
    im::GetModuleHandleExW(PIN_FROM_ADDRESS, ptr::fn_addr(lookup_thread as *const ()), ptr::addr_of(&mut module));
    let h = JOBS.insert(Box::new_in(job, ProcessHeap::new())).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
    match im::CreateThread(0, 0, ptr::fn_addr(lookup_thread as *const ()), h, 0, 0) {
        0 => {
            drop(JOBS.remove(h));
            Err(WSA_NOT_ENOUGH_MEMORY)
        }
        t => Ok(t),
    }
}

extern "system" fn lookup_thread(h: Ptr) -> u32 {
    let Some(mut job) = JOBS.remove(nt_types::wide(h)) else { return 0 };
    let id = job.id;
    let Some(ms) = job.limit.take() else {
        complete(id, job.query.run());
        return 0;
    };
    match start(*job) {
        Ok(t) => {
            /// `WAIT_OBJECT_0`
            const DONE: u32 = 0;
            // Anything but the end of the lookup, a failed wait too, ends it
            // here.
            if im::WaitForSingleObject(t, ms) != DONE {
                complete(id, Err(WSAETIMEDOUT));
            }
            im::NtClose(t);
        }
        Err(e) => {
            complete(id, Err(e));
        }
    }
    0
}

/// `GetAddrInfoEx`'s arguments after the names.
struct Extra {
    name_space: u32,
    provider: u64,
    hints: u64,
    result: u64,
    timeout: u64,
    overlapped: u64,
    routine: u64,
    handle: u64,
}

fn addrinfo(names: R<(Option<Bytes>, Option<Bytes>)>, x: &Extra, wide: bool) -> R<()> {
    started()?;
    if x.result == 0 {
        return Err(WSAEINVAL);
    }
    ptr::write_ptr(x.result, 0);
    // The ANSI form takes none of the four (Learn). Without an overlapped
    // structure a routine has nothing to complete (inferred); with one, a
    // routine and an event exclude each other (Learn).
    let given = [x.timeout, x.overlapped, x.routine, x.handle];
    if !wide && given.iter().any(|v| *v != 0) || x.overlapped == 0 && x.routine != 0 {
        return Err(WSAEINVAL);
    }
    let o = GuestPtr::<Overlapped>::new(x.overlapped);
    if x.routine != 0 && field!(o, Overlapped.event).read() != 0 {
        return Err(WSAEINVAL);
    }
    namespace::select(x.name_space, guid(x.provider))?;
    let (flags, af, ty, protocol) = match x.hints {
        0 => (0, 0, 0, 0),
        at => {
            let h = GuestPtr::<AddrInfoEx>::new(at).read();
            if [h.addrlen, h.canonname, h.addr, h.next].iter().any(|v| *v != 0) {
                return Err(WSANO_RECOVERY);
            }
            (h.flags, h.family, h.socktype, h.protocol)
        }
    };
    let hints = proto::hints(flags, af, ty, protocol)?;
    let limit = match x.timeout {
        0 => None,
        t => Some(millis(GuestPtr::<TimeVal>::new(t).read())?),
    };
    let (node, service) = names?;
    if node.is_none() && service.is_none() {
        return Err(WSAHOST_NOT_FOUND);
    }
    let node = node.map(host_or_own).transpose()?;
    let query = Query { node, service, hints, wide };
    if x.overlapped != 0 {
        return pending(query, x, limit);
    }
    let head = match limit {
        None => query.run()?,
        Some(ms) => limited(query, ms)?,
    };
    ptr::write_ptr(x.result, head);
    Ok(())
}

/// Start an asynchronous lookup: always `WSA_IO_PENDING`, or why it did not
/// start.
fn pending(query: Query, x: &Extra, limit: Option<u32>) -> R<()> {
    let o = GuestPtr::<Overlapped>::new(x.overlapped);
    let event = nt_types::wide_s(field!(o, Overlapped.event).read()) & !1;
    let id = register(x.overlapped, x.routine, x.result)?;
    if event != 0 {
        im::NtResetEvent(event, 0);
    }
    ptr::store_ptr_release(field!(o, Overlapped.internal).addr(), u64::from(STATUS_PENDING));
    // Before the thread runs: its completion may read it.
    if x.handle != 0 {
        ptr::write_ptr(x.handle, u64::from(id));
    }
    match start(Job { query, id, limit }) {
        Ok(t) => {
            im::NtClose(t);
            Err(ov::WSA_IO_PENDING)
        }
        Err(e) => {
            claim(id);
            if x.handle != 0 {
                ptr::write_ptr(x.handle, 0);
            }
            Err(e)
        }
    }
}

/// A synchronous lookup that gives up after `ms` with `WSAETIMEDOUT`.
fn limited(query: Query, ms: u32) -> R<u64> {
    /// `WAIT_OBJECT_0`; `INFINITE`.
    const DONE: u32 = 0;
    const INFINITE: u32 = u32::MAX;
    let mut o = Overlapped::default();
    let mut head = 0u64;
    let at = ptr::addr_of(&mut o);
    let result = ptr::addr_of(&mut head);
    let id = register(at, 0, result)?;
    let t = start(Job { query, id, limit: None }).inspect_err(|_| {
        claim(id);
    })?;
    let late = im::WaitForSingleObject(t, ms) != DONE && claim(id).is_some();
    if !late {
        // The thread has the entry, and with it these two locals, until it
        // ends.
        im::WaitForSingleObject(t, INFINITE);
    }
    im::NtClose(t);
    if late {
        return Err(WSAETIMEDOUT);
    }
    match ov::completion_error(ptr::load_ptr(field!(GuestPtr::<Overlapped>::new(at), Overlapped.internal).addr()) as u32)
    {
        0 => Ok(ptr::read_ptr(result)),
        e => Err(e),
    }
}

/// A name and a service, each NULL or read with `read`.
fn pair(node: Ptr, service: Ptr, read: fn(u64) -> R<Bytes>) -> R<(Option<Bytes>, Option<Bytes>)> {
    let one = |at: Ptr| if at == 0 { Ok(None) } else { read(nt_types::wide(at)).map(Some) };
    Ok((one(node)?, one(service)?))
}

/// `INT GetAddrInfoExW(PCWSTR pName, PCWSTR pServiceName, DWORD dwNameSpace,
/// LPGUID lpNspId, const ADDRINFOEXW *hints, PADDRINFOEXW *ppResult, struct
/// timeval *timeout, LPOVERLAPPED lpOverlapped,
/// LPLOOKUPSERVICE_COMPLETION_ROUTINE lpCompletionRoutine, LPHANDLE
/// lpHandle)`. The completion routine runs on a thread of this DLL (which
/// thread is not documented).
#[allow(clippy::too_many_arguments)]
pub extern "system" fn GetAddrInfoExW(
    node: Ptr,
    service: Ptr,
    name_space: u32,
    provider: Ptr,
    hints: Ptr,
    result: Ptr,
    timeout: Ptr,
    overlapped: Ptr,
    routine: Ptr,
    handle: Ptr,
) -> i32 {
    let x = extra(name_space, [provider, hints, result, timeout, overlapped, routine, handle]);
    names::resolver_result(addrinfo(pair(node, service, names::wide_string), &x, true))
}

#[allow(clippy::too_many_arguments)]
pub extern "system" fn GetAddrInfoExA(
    node: Ptr,
    service: Ptr,
    name_space: u32,
    provider: Ptr,
    hints: Ptr,
    result: Ptr,
    timeout: Ptr,
    overlapped: Ptr,
    routine: Ptr,
    handle: Ptr,
) -> i32 {
    let x = extra(name_space, [provider, hints, result, timeout, overlapped, routine, handle]);
    names::resolver_result(addrinfo(pair(node, service, names::c_string), &x, false))
}

fn extra(name_space: u32, a: [Ptr; 7]) -> Extra {
    let [provider, hints, result, timeout, overlapped, routine, handle] = a.map(nt_types::wide);
    Extra { name_space, provider, hints, result, timeout, overlapped, routine, handle }
}

/// `INT GetAddrInfoExCancel(LPHANDLE lpHandle)`: the lookup completes at
/// once with `WSA_E_CANCELLED`; one that has completed, or no lookup, is
/// `WSA_INVALID_HANDLE` (Learn).
pub extern "system" fn GetAddrInfoExCancel(handle: Ptr) -> i32 {
    let handle = nt_types::wide(handle);
    let r = started().and_then(|()| {
        let id = if handle == 0 { 0 } else { ptr::read_ptr(handle) };
        let id = u32::try_from(id).map_err(|_| WSA_INVALID_HANDLE)?;
        if complete(id, Err(WSA_E_CANCELLED)) { Ok(()) } else { Err(WSA_INVALID_HANDLE) }
    });
    names::resolver_result(r)
}

/// `INT GetAddrInfoExOverlappedResult(LPOVERLAPPED lpOverlapped)`: the
/// lookup's error, or `WSAEINPROGRESS` before its end (Learn).
pub extern "system" fn GetAddrInfoExOverlappedResult(overlapped: Ptr) -> i32 {
    let overlapped = nt_types::wide(overlapped);
    if overlapped == 0 {
        return WSAEINVAL as i32;
    }
    let o = GuestPtr::<Overlapped>::new(overlapped);
    match ptr::load_ptr(field!(o, Overlapped.internal).addr()) as u32 {
        STATUS_PENDING => WSAEINPROGRESS as i32,
        status => ov::completion_error(status) as i32,
    }
}

/// `SetAddrInfoExA` and `W(pName, pServiceName, pAddresses, dwAddressCount,
/// lpBlob, dwFlags, dwNameSpace, lpNspId, timeout, lpOverlapped,
/// lpCompletionRoutine, lpNameHandle)`: the DNS provider does "not currently
/// support name registration" (Learn): `WSAEOPNOTSUPP` (the code is
/// inferred). The last four are reserved.
#[allow(clippy::too_many_arguments)]
pub extern "system" fn set_addrinfo(
    name: Ptr,
    _service: Ptr,
    _addresses: Ptr,
    _count: u32,
    _blob: Ptr,
    _flags: u32,
    name_space: u32,
    provider: Ptr,
    timeout: Ptr,
    overlapped: Ptr,
    routine: Ptr,
    handle: Ptr,
) -> i32 {
    names::resolver_result(started().and_then(|()| {
        if name == 0 || [timeout, overlapped, routine, handle].iter().any(|v| *v != 0) {
            return Err(WSAEINVAL);
        }
        namespace::select(name_space, guid(nt_types::wide(provider)))?;
        Err(WSAEOPNOTSUPP)
    }))
}

/// A query of `WSALookupServiceBegin`: its one result, made by the call.
struct Lookup {
    flags: u32,
    class: Guid,
    name: Bytes,
    /// Each address with Windows' type and protocol numbers.
    addrs: Vec<(Addr, i32, i32), ProcessHeap>,
    /// The result was returned or discarded.
    given: bool,
}

static LOOKUPS: Table<Box<Lookup, ProcessHeap>, 256> = Table::new();

/// The addresses of an answer, each with its socket type and protocol.
type Found = Vec<(Addr, i32, i32), ProcessHeap>;

/// The one result of a query of `class` for `name` (NULL: this computer's),
/// its addresses restricted to `allowed`.
fn answer(class: Class, name: Option<Bytes>, allowed: &[(i32, i32)]) -> R<(Bytes, Found)> {
    let mut addrs = Vec::new_in(ProcessHeap::new());
    let (udp, port) = match class {
        Class::Port { udp, port } => (udp, port),
        _ => (false, 0),
    };
    if class == Class::HostByText {
        let name = name.ok_or(WSAEINVAL)?;
        let a = [family::V4, family::V6].iter().find_map(|f| text::sockaddr_parse(&name, *f)).ok_or(WSAEINVAL)?;
        let (host, _) = names::name_info(&a, ni::NAMEREQD | ni::NUMERICSERV)?;
        addrs.try_reserve_exact(1).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
        addrs.push((a, proto::SOCK_STREAM, proto::IPPROTO_TCP));
        return Ok((host, addrs));
    }
    // SVCID_HOSTNAME asks for this computer's name, whatever name it gives.
    let given = if class == Class::HostName { None } else { name };
    let name = host_or_own(given.unwrap_or_else(names::bytes))?;
    let (k, p) = if udp { (kind::DGRAM, np::UDP) } else { (kind::STREAM, np::TCP) };
    let r = names::resolve(Some(&name), None, (0, family::UNSPEC, k, p))?;
    addrs.try_reserve_exact(r.count).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
    let (ty, protocol) = (proto::kind_to(k), proto::protocol_to(p));
    for a in (0..r.count).filter_map(|i| Some(r.entry(i)?.3)) {
        if namespace::admits(allowed.iter().copied(), proto::family_to(a.family), protocol) {
            addrs.push((Addr { port, ..a }, ty, protocol));
        }
    }
    if addrs.is_empty() { Err(WSANO_DATA) } else { Ok((name, addrs)) }
}

/// `INT WSALookupServiceBegin(LPWSAQUERYSET lpqsRestrictions, DWORD
/// dwControlFlags, LPHANDLE lphLookup)`.
fn begin(query: u64, flags: u32, handle: u64, read: fn(u64) -> R<Bytes>) -> R<i32> {
    started()?;
    if query == 0 || handle == 0 {
        return Err(WSAEINVAL);
    }
    let q = GuestPtr::<WsaQuerySet>::new(query).read();
    if q.size as usize != size_of::<WsaQuerySet>() {
        return Err(WSAEINVAL);
    }
    // Learn: the class is required.
    let class = guid(nt_types::wide(q.class_id)).ok_or(WSAEINVAL)?;
    namespace::select(q.name_space, guid(nt_types::wide(q.provider)))?;
    if flags & namespace::LUP_CONTAINERS != 0 {
        // Learn: the answer of a name space without containers.
        return Err(WSANO_DATA);
    }
    let known = namespace::class(&class).ok_or(WSASERVICE_NOT_FOUND)?;
    let name = if q.instance_name == 0 { None } else { Some(read(nt_types::wide(q.instance_name))?) };
    let mut allowed: Vec<(i32, i32), ProcessHeap> = Vec::new_in(ProcessHeap::new());
    let count = q.protocol_count as usize;
    if count != 0 {
        if q.protocols == 0 {
            return Err(WSAEINVAL);
        }
        allowed.try_reserve_exact(count).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
        let list = GuestPtr::<[i32; 2]>::new(nt_types::wide(q.protocols));
        allowed.extend((0..count).map(|i| <(i32, i32)>::from(list.add(i).read())));
    }
    let (name, addrs) = answer(known, name, &allowed)?;
    let lookup = Box::new_in(Lookup { flags, class, name, addrs, given: false }, ProcessHeap::new());
    let h = LOOKUPS.insert(lookup).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
    ptr::write_ptr(handle, h);
    Ok(0)
}

pub extern "system" fn WSALookupServiceBeginW(query: Ptr, flags: u32, handle: Ptr) -> i32 {
    int(begin(nt_types::wide(query), flags, nt_types::wide(handle), names::wide_string))
}

pub extern "system" fn WSALookupServiceBeginA(query: Ptr, flags: u32, handle: Ptr) -> i32 {
    int(begin(nt_types::wide(query), flags, nt_types::wide(handle), names::c_string))
}

/// `INT WSALookupServiceNext(HANDLE hLookup, DWORD dwControlFlags, LPDWORD
/// lpdwBufferLength, LPWSAQUERYSET lpqsResults)`: the result with what both
/// calls' flags ask for, then `WSA_E_NO_MORE`. A buffer too small is
/// `WSAEFAULT` with the length needed, and the result stays for the next
/// call. A version, a comment, aliases and the private blob are never there.
fn next(h: u64, flags: u32, len: u64, out: u64, wide: bool) -> R<i32> {
    started()?;
    if !LOOKUPS.contains(h) {
        return Err(WSA_INVALID_HANDLE);
    }
    if len == 0 {
        return Err(WSAEINVAL);
    }
    let room = ptr::read_u32(len) as usize;
    // The result as bytes: filled in under the table's lock, copied out after.
    let mut image: Vec<u8, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    let need = LOOKUPS
        .with(h, |l| {
            let flags = namespace::restricted(l.flags, flags);
            if flags & namespace::LUP_FLUSHPREVIOUS != 0 {
                l.given = true;
            }
            if l.given {
                return Err(WSA_E_NO_MORE);
            }
            let need = Shape::new(l, flags, wide).size;
            if out != 0 && room >= need {
                image.try_reserve_exact(need).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
                image.resize(need, 0);
                Shape::new(l, flags, wide).fill(l, flags, wide, out, ptr::buf_addr_mut(&mut image));
                l.given = true;
            }
            Ok(need)
        })
        .ok_or(WSA_INVALID_HANDLE)??;
    if image.is_empty() {
        ptr::write_u32(len, need as u32);
        return Err(WSAEFAULT);
    }
    ptr::write_out(out, &image);
    Ok(0)
}

/// The places in a result: the structure, the two GUIDs, the addresses'
/// records, their `sockaddr`s (two of 28 bytes and 4 of padding each), the
/// name.
struct Shape {
    provider: usize,
    class: usize,
    records: usize,
    sockaddrs: usize,
    name: usize,
    size: usize,
}

impl Shape {
    const SOCKADDR: usize = SOCKADDR_IN6_SIZE + 4;

    fn new(l: &Lookup, flags: u32, wide: bool) -> Shape {
        let n = if flags & namespace::LUP_RETURN_ADDR != 0 { l.addrs.len() } else { 0 };
        let provider = size_of::<WsaQuerySet>();
        let class = provider + size_of::<Guid>();
        let records = class + size_of::<Guid>();
        let sockaddrs = records + n * size_of::<CsAddrInfo>();
        let name = sockaddrs + 2 * n * Self::SOCKADDR;
        let text = core::str::from_utf8(&l.name).unwrap_or("");
        let size = match (flags & namespace::LUP_RETURN_NAME != 0, wide) {
            (false, _) => name,
            (true, true) => name + 2 * (text.encode_utf16().count() + 1),
            (true, false) => name + text.len() + 1,
        };
        Shape { provider, class, records, sockaddrs, name, size }
    }

    /// The result in the image at `at`, its pointers those of the program's
    /// buffer at `out`.
    fn fill(&self, l: &Lookup, flags: u32, wide: bool, out: u64, at: u64) {
        let has = |f: u32| flags & f != 0;
        let place = |offset: usize, there: bool| narrow(if there { out + offset as u64 } else { 0 });
        let with_addrs = has(namespace::LUP_RETURN_ADDR);
        GuestPtr::<Guid>::new(at + self.provider as u64).write(PROVIDER);
        GuestPtr::<Guid>::new(at + self.class as u64).write(l.class);
        if has(namespace::LUP_RETURN_NAME) {
            write_text(at + self.name as u64, core::str::from_utf8(&l.name).unwrap_or(""), wide);
        }
        for (i, (a, ty, protocol)) in l.addrs.iter().enumerate().take(if with_addrs { usize::MAX } else { 0 }) {
            let place = |which: usize| self.sockaddrs + (2 * i + which) * Self::SOCKADDR;
            // The service is the remote side, or with LUP_RES_SERVICE the
            // local one; the other side is any address (Learn: it "needs to
            // be usable in either case").
            let any = Addr { port: 0, ip: [0; 16], flowinfo: 0, scope_id: 0, ..*a };
            let mut length = 0;
            for (which, a) in [(0, a), (1, &any)] {
                let (sa, n) = proto::sockaddr_to(a);
                ptr::write_out(at + place(which) as u64, &sa[..n]);
                length = n as i32;
            }
            let side = |which: usize| SocketAddress { sockaddr: narrow(out + place(which) as u64), length };
            let (local, remote) = if has(namespace::LUP_RES_SERVICE) { (side(0), side(1)) } else { (side(1), side(0)) };
            let record = CsAddrInfo { local, remote, socket_type: *ty, protocol: *protocol };
            GuestPtr::<CsAddrInfo>::new(at + self.records as u64).add(i).write(record);
        }
        GuestPtr::<WsaQuerySet>::new(at).write(WsaQuerySet {
            size: size_of::<WsaQuerySet>() as u32,
            instance_name: place(self.name, has(namespace::LUP_RETURN_NAME)),
            class_id: place(self.class, has(namespace::LUP_RETURN_TYPE)),
            name_space: namespace::NS_DNS,
            provider: place(self.provider, true),
            address_count: if with_addrs { l.addrs.len() as u32 } else { 0 },
            addresses: place(self.records, with_addrs),
            ..WsaQuerySet::default()
        });
    }
}

pub extern "system" fn WSALookupServiceNextW(h: Ptr, flags: u32, len: Ptr, out: Ptr) -> i32 {
    int(next(nt_types::wide(h), flags, nt_types::wide(len), nt_types::wide(out), true))
}

pub extern "system" fn WSALookupServiceNextA(h: Ptr, flags: u32, len: Ptr, out: Ptr) -> i32 {
    int(next(nt_types::wide(h), flags, nt_types::wide(len), nt_types::wide(out), false))
}

/// `INT WSALookupServiceEnd(HANDLE hLookup)`.
pub extern "system" fn WSALookupServiceEnd(h: Ptr) -> i32 {
    int(started().and_then(|()| LOOKUPS.remove(nt_types::wide(h)).map(|_| 0).ok_or(WSA_INVALID_HANDLE)))
}

/// `INT WSANSPIoctl(HANDLE hLookup, DWORD dwControlCode, ...)`: the DNS
/// provider has no control codes, `SIO_NSP_NOTIFY_CHANGE` included, which
/// Learn gives to other providers: `WSAEOPNOTSUPP`.
#[allow(clippy::too_many_arguments)]
pub extern "system" fn WSANSPIoctl(
    h: Ptr,
    _code: u32,
    _input: Ptr,
    _input_len: u32,
    _output: Ptr,
    _output_len: u32,
    _returned: Ptr,
    _completion: Ptr,
) -> i32 {
    int(started()
        .and_then(|()| Err(if LOOKUPS.contains(nt_types::wide(h)) { WSAEOPNOTSUPP } else { WSA_INVALID_HANDLE })))
}
