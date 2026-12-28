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

use core::sync::atomic::{AtomicU32, Ordering};

use alloc::boxed::Box;
use alloc::vec::Vec;

use guest_common::field;
use guest_common::handles::HandleTable;
use guest_common::sync::SpinLock;
use nt_types::Ptr;
use nt_types::abi::{AddrInfoEx, CsAddrInfo, Guid, Overlapped, SocketAddress, TimeVal, WsaQuerySet};
use nt_types::socket::{Addr, ai, family, ni};
use winsock::connect::millis;
use winsock::namespace::{self, Class, PROVIDER};
use winsock::proto::{self, SOCKADDR_IN6_SIZE};
use winsock::text;

use crate::catalog::{guid, unregistered};
use crate::completion::{self, Event, ended_with};
use crate::error::*;
use crate::imports::ProcessHeap;
use crate::kernel;
use crate::names::{self, Found, Hints, Resolved, asked, host_or_own, named, official};
use crate::ptr::{self, FnPtr, GuestFn, GuestPtr, GuestSlice};
use crate::started;
use crate::text::{Bytes, Place, Unit, bytes, optional, str_of, touch};

guest_common::handle_types! {
    /// An asynchronous `GetAddrInfoEx`, as `lpHandle` names it: its number,
    /// which is not used again.
    HNameLookup;
    /// A query of `WSALookupServiceBegin`.
    HLookup;
    /// A lookup on its way to its thread.
    HJob;
}

/// The `addrinfoex` chain that a `GetAddrInfoEx` gives.
type Chain = crate::chain::Chain<AddrInfoEx>;

/// What a `GetAddrInfoEx` asks.
struct Query {
    node: Option<Bytes>,
    service: Option<Bytes>,
    hints: Hints,
    /// Makes the chain, its name in the characters of the export.
    chain: fn(&Resolved, bool) -> R<Chain>,
}

impl Query {
    /// The host's lookup, with `hints`, and its chain.
    fn run(&self, hints: Hints) -> R<Chain> {
        let r = names::resolve(self.node.as_deref(), self.service.as_deref(), hints)?;
        (self.chain)(&r, hints.canonical())
    }
}

/// `FreeAddrInfoEx` and `FreeAddrInfoExW`: one function, as on Windows.
pub extern "system" fn FreeAddrInfoEx(info: GuestPtr<AddrInfoEx>) {
    drop(Chain::given_back(info));
}

/// `VOID CALLBACK LookupserviceCompletionRoutine(DWORD dwError, DWORD
/// dwBytes, LPWSAOVERLAPPED lpOverlapped)`.
pub type Routine = extern "system" fn(WsaError, u32, GuestPtr<Overlapped>);

/// How the program hears of a lookup's end.
enum Notify {
    /// The event that the block names when the lookup ends (native run B6), if
    /// it names one.
    Event,
    Routine(GuestFn<Routine>),
}

/// Where the program wants an asynchronous lookup's result.
struct Destination {
    block: GuestPtr<Overlapped>,
    /// `ppResult`.
    result: GuestPtr<GuestPtr<AddrInfoEx>>,
    notify: Notify,
}

impl Destination {
    /// The lookup ended with `r`: the result written, `Pointer` set to
    /// `ppResult` (Learn), then the completion routine called on this thread
    /// or the event set. A result that is not there any more is `WSAEFAULT`.
    fn complete(self, r: R<Chain>) {
        let r = r.and_then(|chain| {
            let first = chain.give();
            if completion::write_value(self.result.cast(), first.arg()) {
                Ok(())
            } else {
                drop(Chain::given_back(first));
                Err(WSAEFAULT)
            }
        });
        completion::write_value(field!(self.block, Overlapped.offset).cast(), self.result.arg());
        // Once the block says that the lookup has ended, it may be gone.
        let event = Event::now_in(self.block);
        completion::end(self.block, ended_with(r));
        match self.notify {
            Notify::Event => {
                if let Some(event) = event {
                    event.set();
                }
            }
            Notify::Routine(routine) => {
                routine.call((r.err().unwrap_or(WsaError::NONE), 0, self.block));
            }
        }
    }
}

struct Pending {
    id: HNameLookup,
    to: Destination,
}

/// The lookups that nothing has completed yet. One more is
/// `WSA_NOT_ENOUGH_MEMORY`.
static PENDING: SpinLock<[Option<Pending>; 256]> = SpinLock::new([const { None }; 256]);

/// The last lookup's number: one is not used again, so a late thread never
/// takes another lookup's entry.
static LAST: AtomicU32 = AtomicU32::new(0);

fn register(to: Destination) -> R<HNameLookup> {
    let id = loop {
        let n = LAST.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        if n != 0 {
            break HNameLookup::from_wide(u64::from(n));
        }
    };
    let mut list = PENDING.lock();
    let free = list.iter_mut().find(|p| p.is_none()).ok_or(WSA_NOT_ENOUGH_MEMORY)?;
    *free = Some(Pending { id, to });
    Ok(id)
}

/// Take lookup `id`: whoever gets it completes it.
fn claim(id: HNameLookup) -> Option<Destination> {
    let mut list = PENDING.lock();
    Some(list.iter_mut().find(|p| p.as_ref().is_some_and(|p| p.id == id))?.take()?.to)
}

/// Complete lookup `id` with `r`; whether it was still pending. The answer of a
/// lookup that is already completed is freed.
fn complete(id: HNameLookup, r: R<Chain>) -> bool {
    let Some(to) = claim(id) else { return false };
    to.complete(r);
    true
}

/// A lookup on its way to its thread.
struct Job {
    query: Query,
    id: HNameLookup,
    /// The time limit in milliseconds; the thread that gets the job watches
    /// it and hands the lookup itself to a second one.
    limit: Option<u32>,
}

static JOBS: HandleTable<Box<Job, ProcessHeap>, 256, HJob> = HandleTable::new();

/// Start `job` on a thread; the thread's handle. ws2_32 stays loaded from
/// then on: a cancelled lookup's thread may run on for long.
fn start(job: Box<Job, ProcessHeap>) -> R<kernel::Owned> {
    let h = JOBS.insert(job).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
    kernel::pin();
    kernel::thread(lookup_thread, h.wide()).ok_or_else(|| {
        drop(JOBS.remove(h));
        WSA_NOT_ENOUGH_MEMORY
    })
}

extern "system" fn lookup_thread(h: Ptr) -> u32 {
    let Some(mut job) = JOBS.remove(HJob::new(h)) else { return 0 };
    let id = job.id;
    let Some(ms) = job.limit.take() else {
        complete(id, job.query.run(job.query.hints));
        return 0;
    };
    match start(job) {
        Ok(t) => {
            // Anything but the end of the lookup, a failed wait too, ends it
            // here.
            if !t.wait(ms) {
                complete(id, Err(WSAETIMEDOUT));
            }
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
    provider: GuestPtr<Guid>,
    hints: GuestPtr<AddrInfoEx>,
    result: GuestPtr<GuestPtr<AddrInfoEx>>,
    timeout: GuestPtr<TimeVal>,
    block: GuestPtr<Overlapped>,
    routine: FnPtr<Routine>,
    handle: GuestPtr<HNameLookup>,
}

/// A limit of time in milliseconds: neither nothing nor with a negative part
/// (native run B14).
fn limit(t: TimeVal) -> R<u32> {
    match millis(t)? {
        0 => Err(WSAEINVAL),
        ms => Ok(ms),
    }
}

/// `asynchronous`: whether the export takes the last four arguments at all;
/// the ANSI form does not (Learn).
fn addrinfo<T: Unit>(node: GuestPtr<T>, service: GuestPtr<T>, x: &Extra, asynchronous: bool) -> R<()> {
    started()?;
    // NULL is as bad as any other (native run B11).
    x.result.write(GuestPtr::null());
    let has_routine = !x.routine.is_null();
    let any = !x.timeout.is_null() || !x.block.is_null() || has_routine || !x.handle.is_null();
    // Without an overlapped structure a routine has nothing to complete
    // (inferred); with one, a routine and an event exclude each other (Learn).
    if any && !asynchronous || x.block.is_null() && has_routine {
        return Err(WSAEINVAL);
    }
    if has_routine && field!(x.block, Overlapped.event).read() != 0 {
        return Err(WSAEINVAL);
    }
    // A limit of time is for a lookup that does not keep the caller (native run
    // B14).
    let limit = match (x.timeout.is_null(), x.block.is_null()) {
        (true, _) => None,
        (false, true) => return Err(WSAEINVAL),
        (false, false) => Some(limit(x.timeout.read())?),
    };
    let h = if x.hints.is_null() { AddrInfoEx::default() } else { x.hints.read() };
    if [h.addrlen, h.canonname, h.addr, h.next].iter().any(|v| *v != 0) {
        return Err(WSANO_RECOVERY);
    }
    touch([node, service]);
    let (node, service) = (optional(node)?, optional(service)?);
    if node.is_none() && service.is_none() {
        return Err(WSAHOST_NOT_FOUND);
    }
    named(node.as_deref(), h.flags)?;
    // Any type of socket will do here (native run B10).
    let hints = Hints::new(h.flags, h.family, h.socktype, h.protocol)?;
    // What needs no lookup is answered in no matter what name space, if the hints
    // name a family (native run B15).
    let numeric = hints.flags & ai::NUMERICHOST != 0;
    let number = node.as_deref().is_none_or(|n| text::numeric_host(n).is_some_and(|n| numeric || !n.loose));
    if hints.family == family::UNSPEC || !(number || numeric) {
        namespace::select(x.name_space, guid(x.provider))?;
    }
    let node = node.map(|n| asked(n, hints)).transpose()?;
    let query = Query { node, service, hints, chain: Chain::of::<T> };
    if !x.block.is_null() {
        // The call has the answer, or knows that there is none, and nobody is told
        // of an end (native runs B6 and B12).
        if !x.handle.is_null() {
            // There is nothing to cancel, unless it waits.
            x.handle.write(HNameLookup::NULL);
        }
        if !(number || numeric) {
            return pending(query, x, limit);
        }
        x.result.write(query.run(hints)?.give());
        return Ok(());
    }
    x.result.write(query.run(hints)?.give());
    Ok(())
}

/// Start an asynchronous lookup: always `WSA_IO_PENDING`, or why it did not
/// start.
fn pending(query: Query, x: &Extra, limit: Option<u32>) -> R<()> {
    // A bad pointer faults before anything is registered.
    if !x.handle.is_null() {
        x.handle.probe_write();
    }
    x.block.probe_write();
    let notify = if let Some(routine) = x.routine.get() {
        Notify::Routine(routine)
    } else {
        completion::reset_event(x.block)?;
        Notify::Event
    };
    let job = Job { query, id: HNameLookup::NULL, limit };
    let mut job = guest_common::try_box!(job, ProcessHeap::new()).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
    let id = register(Destination { block: x.block, result: x.result, notify })?;
    job.id = id;
    // Before the thread runs: its completion may read them. Not with an exception
    // if they are gone by now, which would leave the lookup registered.
    let there =
        completion::begin(x.block) && (x.handle.is_null() || completion::write_value(x.handle.cast(), id.raw()));
    match if there { start(job) } else { Err(WSAEFAULT) } {
        Ok(_) => Err(WSA_IO_PENDING),
        Err(e) => {
            claim(id);
            completion::end(x.block, ended_with(Err(e)));
            if !x.handle.is_null() {
                x.handle.write(HNameLookup::NULL);
            }
            Err(e)
        }
    }
}

/// `INT GetAddrInfoExW(PCWSTR pName, PCWSTR pServiceName, DWORD dwNameSpace,
/// LPGUID lpNspId, const ADDRINFOEXW *hints, PADDRINFOEXW *ppResult, struct
/// timeval *timeout, LPOVERLAPPED lpOverlapped,
/// LPLOOKUPSERVICE_COMPLETION_ROUTINE lpCompletionRoutine, LPHANDLE
/// lpHandle)`. The completion routine runs on a thread of this DLL (which
/// thread is not documented).
#[allow(clippy::too_many_arguments)]
pub extern "system" fn GetAddrInfoExW(
    node: GuestPtr<u16>,
    service: GuestPtr<u16>,
    name_space: u32,
    provider: GuestPtr<Guid>,
    hints: GuestPtr<AddrInfoEx>,
    result: GuestPtr<GuestPtr<AddrInfoEx>>,
    timeout: GuestPtr<TimeVal>,
    block: GuestPtr<Overlapped>,
    routine: FnPtr<Routine>,
    handle: GuestPtr<HNameLookup>,
) -> WsaError {
    let x = Extra { name_space, provider, hints, result, timeout, block, routine, handle };
    resolver_result(addrinfo(node, service, &x, true))
}

#[allow(clippy::too_many_arguments)]
pub extern "system" fn GetAddrInfoExA(
    node: GuestPtr<u8>,
    service: GuestPtr<u8>,
    name_space: u32,
    provider: GuestPtr<Guid>,
    hints: GuestPtr<AddrInfoEx>,
    result: GuestPtr<GuestPtr<AddrInfoEx>>,
    timeout: GuestPtr<TimeVal>,
    block: GuestPtr<Overlapped>,
    routine: FnPtr<Routine>,
    handle: GuestPtr<HNameLookup>,
) -> WsaError {
    let x = Extra { name_space, provider, hints, result, timeout, block, routine, handle };
    resolver_result(addrinfo(node, service, &x, false))
}

/// `INT GetAddrInfoExCancel(LPHANDLE lpHandle)`: the lookup completes at
/// once with `WSA_E_CANCELLED`; one that has completed, or no lookup, is
/// `WSA_INVALID_HANDLE` (Learn).
pub extern "system" fn GetAddrInfoExCancel(handle: GuestPtr<HNameLookup>) -> WsaError {
    resolver_result(started().and_then(|()| {
        if !handle.is_null() && complete(handle.read(), Err(WSA_E_CANCELLED)) {
            Ok(())
        } else {
            Err(WSA_INVALID_HANDLE)
        }
    }))
}

/// `INT GetAddrInfoExOverlappedResult(LPOVERLAPPED lpOverlapped)`: the
/// lookup's error, or `WSAEINPROGRESS` before its end (Learn).
pub extern "system" fn GetAddrInfoExOverlappedResult(block: GuestPtr<Overlapped>) -> WsaError {
    if block.is_null() {
        return WSAEINVAL;
    }
    match completion::ended(block) {
        None => WSAEINPROGRESS,
        Some(ended) => ended.error().into(),
    }
}

/// `SetAddrInfoExA` and `W(pName, pServiceName, pAddresses, dwAddressCount,
/// lpBlob, dwFlags, dwNameSpace, lpNspId, timeout, lpOverlapped,
/// lpCompletionRoutine, lpNameHandle)`: the DNS provider does "not currently
/// support name registration" (Learn). The last four are reserved. The names are
/// not looked at, so both forms are one function.
#[allow(clippy::too_many_arguments)]
pub extern "system" fn set_addrinfo(
    _name: GuestPtr<u8>,
    _service: GuestPtr<u8>,
    _addresses: GuestPtr<SocketAddress>,
    _count: u32,
    _blob: Ptr,
    _flags: u32,
    name_space: u32,
    provider: GuestPtr<Guid>,
    timeout: GuestPtr<TimeVal>,
    block: GuestPtr<Overlapped>,
    routine: FnPtr<Routine>,
    handle: GuestPtr<HNameLookup>,
) -> WsaError {
    resolver_result(started().and_then(|()| {
        let reserved = !timeout.is_null() || !block.is_null() || !routine.is_null() || !handle.is_null();
        Err(if reserved { WSAEINVAL } else { unregistered(name_space, guid(provider)) })
    }))
}

/// The name and the addresses of an answer.
struct Answer {
    name: Bytes,
    addrs: Vec<Found, ProcessHeap>,
}

/// A query of `WSALookupServiceBegin`: its one result, made by the call.
struct Lookup {
    flags: u32,
    class: Guid,
    answer: Answer,
    /// The result was returned or discarded.
    given: bool,
}

static LOOKUPS: HandleTable<Box<Lookup, ProcessHeap>, 256, HLookup> = HandleTable::new();

/// The one result of a query of `class` for `name` (NULL: this computer's),
/// its addresses restricted to the pairs of family and protocol in `allowed`. A
/// `service` of the program's own keeps the name it gives.
fn answer(class: Class, name: Option<Bytes>, allowed: &[(i32, i32)], service: bool) -> R<Answer> {
    let mut addrs = Vec::new_in(ProcessHeap::new());
    let (udp, port) = match class {
        Class::Port { udp, port } => (udp, port),
        // Datagrams, unless the program names others (native run B12).
        _ => (!allowed.iter().any(|(_, p)| [0, proto::IPPROTO_TCP].contains(p)), 0),
    };
    if class == Class::HostByText {
        let name = name.ok_or(WSAEINVAL)?;
        let addr = [family::V4, family::V6].iter().find_map(|f| text::sockaddr_parse(&name, *f)).ok_or(WSAEINVAL)?;
        let (name, _) = names::name_info(&addr, ni::NAMEREQD | ni::NUMERICSERV)?;
        addrs.try_reserve_exact(1).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
        addrs.push(Found { addr, socket_type: proto::SOCK_STREAM, protocol: proto::IPPROTO_TCP });
        return Ok(Answer { name, addrs });
    }
    // SVCID_HOSTNAME asks for this computer's name, whatever name it gives.
    let given = if class == Class::HostName { None } else { name };
    let name = host_or_own(given.unwrap_or_else(bytes))?;
    let (socket_type, protocol) =
        if udp { (proto::SOCK_DGRAM, proto::IPPROTO_UDP) } else { (proto::SOCK_STREAM, proto::IPPROTO_TCP) };
    // Of IPv4, unless the program names others (native run B12).
    let family = if allowed.is_empty() { family::V4 } else { family::UNSPEC };
    let r = names::resolve(Some(&name), None, Hints { flags: 0, family, socket_type, protocol })?;
    addrs.try_reserve_exact(r.count).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
    for found in r.entries() {
        if namespace::admits(allowed.iter().copied(), proto::family_to(found.addr.family), protocol) {
            addrs.push(Found { addr: Addr { port, ..found.addr }, ..found });
        }
    }
    if addrs.is_empty() {
        return Err(WSANO_DATA);
    }
    Ok(Answer { name: if service { name } else { official(name)? }, addrs })
}

/// `INT WSALookupServiceBegin(LPWSAQUERYSET lpqsRestrictions, DWORD
/// dwControlFlags, LPHANDLE lphLookup)`.
fn begin<T: Unit>(query: GuestPtr<WsaQuerySet>, flags: u32, handle: GuestPtr<HLookup>) -> i32 {
    done(started().and_then(|()| {
        // The errors here are those of native run B12.
        if query.is_null() {
            return Err(WSAEFAULT);
        }
        if handle.is_null() {
            return Err(WSAEINVAL);
        }
        let q = query.read();
        if (q.size as usize) < size_of::<WsaQuerySet>() {
            return Err(WSAEFAULT);
        }
        // Learn: the class is required.
        let class = guid(GuestPtr::new(nt_types::wide(q.class_id))).ok_or(WSA_INVALID_PARAMETER)?;
        namespace::select(q.name_space, guid(GuestPtr::new(nt_types::wide(q.provider))))?;
        if flags & namespace::LUP_CONTAINERS != 0 {
            // Learn: the answer of a name space without containers.
            return Err(WSANO_DATA);
        }
        let known = namespace::class(&class).ok_or(WSASERVICE_NOT_FOUND)?;
        // A bad pointer faults before this call has memory of its own.
        handle.probe_write();
        let protocols = GuestPtr::<[i32; 2]>::new(nt_types::wide(q.protocols));
        // A count without a list is none.
        let count = if protocols.is_null() { 0 } else { q.protocol_count as usize };
        let size = count.checked_mul(size_of::<[i32; 2]>()).ok_or(WSA_NOT_ENOUGH_MEMORY)?;
        for byte in one_of_each_page(GuestSlice::new(protocols.cast(), size)) {
            // A `read` that nobody looks at is not in a release build.
            byte.read_once();
        }
        let name = optional(GuestPtr::<T>::new(nt_types::wide(q.instance_name)))?;
        let mut allowed: Vec<(i32, i32), ProcessHeap> = Vec::new_in(ProcessHeap::new());
        allowed.try_reserve_exact(count).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
        allowed.extend((0..count).map(|i| <(i32, i32)>::from(protocols.add(i).read())));
        let answer = answer(known, name, &allowed, flags & namespace::LUP_RES_SERVICE != 0)?;
        let lookup = Lookup { flags, class, answer, given: false };
        let lookup = guest_common::try_box!(lookup, ProcessHeap::new()).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
        handle.write(LOOKUPS.insert(lookup).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?);
        Ok(())
    }))
}

pub extern "system" fn WSALookupServiceBeginW(
    query: GuestPtr<WsaQuerySet>,
    flags: u32,
    handle: GuestPtr<HLookup>,
) -> i32 {
    begin::<u16>(query, flags, handle)
}

pub extern "system" fn WSALookupServiceBeginA(
    query: GuestPtr<WsaQuerySet>,
    flags: u32,
    handle: GuestPtr<HLookup>,
) -> i32 {
    begin::<u8>(query, flags, handle)
}

/// Look at the query `h`, whose result is still to be given, with the flags of
/// both calls. No other thread is at it meanwhile.
fn ungiven<V>(h: HLookup, flags: u32, f: impl FnOnce(&mut Lookup, u32) -> V) -> R<V> {
    let mut lookups = LOOKUPS.lock();
    let l = lookups.get(h).ok_or(WSA_INVALID_HANDLE)?;
    let flags = namespace::restricted(l.flags, flags);
    if flags & namespace::LUP_FLUSHPREVIOUS != 0 {
        l.given = true;
    }
    if l.given { Err(WSA_E_NO_MORE) } else { Ok(f(l, flags)) }
}

/// `INT WSALookupServiceNext(HANDLE hLookup, DWORD dwControlFlags, LPDWORD
/// lpdwBufferLength, LPWSAQUERYSET lpqsResults)`: the result with what both
/// calls' flags ask for, then `WSA_E_NO_MORE`. A buffer too small is
/// `WSAEFAULT` with the length needed, and the result stays for the next
/// call. A version, a comment, aliases and the private blob are never there.
fn next<T: Unit>(h: HLookup, flags: u32, len: GuestPtr<u32>, out: GuestPtr<WsaQuerySet>) -> i32 {
    done(started().and_then(|()| {
        if !LOOKUPS.contains(h) {
            return Err(WSA_INVALID_HANDLE);
        }
        if len.is_null() {
            return Err(WSAEINVAL);
        }
        let room = len.read() as usize;
        let mut need = ungiven(h, flags, |l, flags| Shape::new::<T>(l, flags).size)?;
        loop {
            if out.is_null() || room < need {
                len.write(need as u32);
                return Err(WSAEFAULT);
            }
            // A bad buffer faults here, before the result counts as given.
            for byte in one_of_each_page(GuestSlice::new(out.cast(), need)) {
                byte.probe_write();
            }
            // Filled in under the table's lock, copied out after.
            let mut image = bytes();
            image.try_reserve_exact(need).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
            image.resize(need, 0);
            // The handle may be another query's by now: a thread that ended the
            // first one began it, and it got the same memory.
            let size = ungiven(h, flags, |l, flags| {
                let shape = Shape::new::<T>(l, flags);
                if shape.size == need {
                    shape.fill::<T>(l, flags, Place::image(&mut image, out.cast()));
                    l.given = true;
                }
                shape.size
            })?;
            if size == need {
                ptr::write_bytes(out.cast(), &image);
                return Ok(());
            }
            need = size;
        }
    }))
}

/// A page of memory, the unit in which some of a buffer may be missing.
const PAGE: usize = 4096;

/// What to touch of `bytes` for a bad buffer to fault.
fn one_of_each_page(bytes: GuestSlice<u8>) -> impl Iterator<Item = GuestPtr<u8>> {
    (0..bytes.len()).step_by(PAGE).chain(bytes.len().checked_sub(1)).map(move |at| bytes.ptr().add(at))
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

    fn new<T: Unit>(l: &Lookup, flags: u32) -> Shape {
        let n = if flags & namespace::LUP_RETURN_ADDR != 0 { l.answer.addrs.len() } else { 0 };
        let provider = size_of::<WsaQuerySet>();
        let class = provider + size_of::<Guid>();
        let records = class + size_of::<Guid>();
        let sockaddrs = records + n * size_of::<CsAddrInfo>();
        let name = sockaddrs + 2 * n * Self::SOCKADDR;
        let text = if flags & namespace::LUP_RETURN_NAME != 0 {
            (T::count(str_of(&l.answer.name)) + 1) * size_of::<T>()
        } else {
            0
        };
        Shape { provider, class, records, sockaddrs, name, size: name + text }
    }

    /// The result at `to`.
    fn fill<T: Unit>(&self, l: &Lookup, flags: u32, to: Place) {
        let has = |f: u32| flags & f != 0;
        let pointer = |offset: usize, there: bool| if there { to.pointer(offset) } else { 0 };
        let with_addrs = has(namespace::LUP_RETURN_ADDR);
        let addrs = if with_addrs { &l.answer.addrs[..] } else { &[] };
        to.put(self.provider, PROVIDER);
        to.put(self.class, l.class);
        if has(namespace::LUP_RETURN_NAME) {
            to.put_text::<T>(self.name, str_of(&l.answer.name));
        }
        for (i, found) in addrs.iter().enumerate() {
            // The host is the remote side, and the local one any address (Learn:
            // it "needs to be usable in either case"). With LUP_RES_SERVICE the
            // remote side is any address too, at the port (native run B12).
            let any = Addr { port: 0, ip: [0; 16], flowinfo: 0, scope_id: 0, ..found.addr };
            let side = |which: usize, addr: &Addr| {
                let at = self.sockaddrs + (2 * i + which) * Self::SOCKADDR;
                let (sockaddr, length) = proto::sockaddr_to(addr);
                to.put_bytes(at, &sockaddr[..length]);
                SocketAddress { sockaddr: to.pointer(at), length: length as i32 }
            };
            let own = Addr { port: found.addr.port, ..any };
            let host = if has(namespace::LUP_RES_SERVICE) { &own } else { &found.addr };
            let (remote, local) = (side(0, host), side(1, &any));
            to.put(
                self.records + i * size_of::<CsAddrInfo>(),
                CsAddrInfo { local, remote, socket_type: found.socket_type, protocol: found.protocol },
            );
        }
        to.put(
            0,
            WsaQuerySet {
                size: size_of::<WsaQuerySet>() as u32,
                instance_name: pointer(self.name, has(namespace::LUP_RETURN_NAME)),
                class_id: pointer(self.class, has(namespace::LUP_RETURN_TYPE)),
                name_space: namespace::NS_DNS,
                provider: pointer(self.provider, true),
                address_count: addrs.len() as u32,
                addresses: pointer(self.records, with_addrs),
                ..WsaQuerySet::default()
            },
        );
    }
}

pub extern "system" fn WSALookupServiceNextW(
    h: HLookup,
    flags: u32,
    len: GuestPtr<u32>,
    out: GuestPtr<WsaQuerySet>,
) -> i32 {
    next::<u16>(h, flags, len, out)
}

pub extern "system" fn WSALookupServiceNextA(
    h: HLookup,
    flags: u32,
    len: GuestPtr<u32>,
    out: GuestPtr<WsaQuerySet>,
) -> i32 {
    next::<u8>(h, flags, len, out)
}

/// `INT WSALookupServiceEnd(HANDLE hLookup)`.
pub extern "system" fn WSALookupServiceEnd(h: HLookup) -> i32 {
    done(started().and_then(|()| LOOKUPS.remove(h).map(drop).ok_or(WSA_INVALID_HANDLE)))
}

/// `INT WSANSPIoctl(HANDLE hLookup, DWORD dwControlCode, ...)`: the DNS
/// provider has no control codes, `SIO_NSP_NOTIFY_CHANGE` included, which
/// Learn gives to other providers: `WSAEOPNOTSUPP`.
#[allow(clippy::too_many_arguments)]
pub extern "system" fn WSANSPIoctl(
    h: HLookup,
    _code: u32,
    _input: GuestPtr<u8>,
    _input_len: u32,
    _output: GuestPtr<u8>,
    _output_len: u32,
    _returned: GuestPtr<u32>,
    _completion: FnPtr<completion::Routine>,
) -> i32 {
    int(started().and(Err(if LOOKUPS.contains(h) { WSAEOPNOTSUPP } else { WSA_INVALID_HANDLE })))
}
