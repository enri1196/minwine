//! The server half (D964, D966, D967): endpoints, registered interfaces and
//! listening. [`connection`] has the threads that serve the clients and
//! dispatch calls to the interfaces' stubs, [`attributes`] what a manager
//! routine can ask about its call.
//!
//! Each endpoint has a listening thread from `RpcServerUseProtseqEp` on:
//! it accepts connections on the endpoint's pipe and gives each to a
//! worker thread.

mod attributes;
mod connection;

use alloc::vec::Vec;
use core::ops::{Deref, DerefMut};

use guest_common::field;
use nt_types::abi::{Guid, SecurityDescriptor};
use rpc::status::*;
use rpc::{NDR20, NDR64, SyntaxId};

use crate::abi::{IfSpec, RpcInterface};
use crate::binding::{BINDINGS, authn_service};
use crate::handle::{BindingHandle, Event, Handle, signal};
use crate::imports::{self as k, ProcessHeap, RwLock};
use crate::pipe::Pipe;
use crate::ptr::{GuestPtr, GuestSlice};
use crate::stub::{ManagerRoutine, MidlServerInfo, RpcDispatchTable, SecurityCallback};
use crate::text::{Char, Units, push, text_in};
use crate::{Shown, heap, log, status};

/// `RPC_IF_AUTOLISTEN`.
const RPC_IF_AUTOLISTEN: u32 = 0x1;
/// `RPCFLG_HAS_MULTI_SYNTAXES` in `RPC_SERVER_INTERFACE.Flags`.
const RPCFLG_HAS_MULTI_SYNTAXES: u32 = 0x0200_0000;

/// The process's server. Nothing reads or writes the program's memory, or
/// waits for another thread's work, while it is locked.
struct Server {
    endpoints: List<Endpoint>,
    interfaces: List<Interface>,
    /// The number of the last registration, endpoint or listening period: none
    /// is given twice.
    last: u64,
    /// The period of listening that lasts, from `RpcServerListen` to
    /// `RpcMgmtStopServerListening`, or the last one.
    period: Period,
    listening: bool,
    /// The calls in progress.
    running: List<Running>,
    waiting: List<Waiting>,
}

/// A `Vec` that a `static` can start with.
struct List<T>(Option<Vec<T, ProcessHeap>>);

impl<T> List<T> {
    fn push(&mut self, x: T) -> Result<(), u32> {
        push(self.0.get_or_insert_with(|| Vec::new_in(heap())), x)
    }

    /// Take out the first one that `f` picks. The others keep their order.
    fn take(&mut self, f: impl FnMut(&T) -> bool) -> Option<T> {
        let i = self.iter().position(f)?;
        self.0.as_mut().map(|v| v.remove(i))
    }
}

impl<T> Deref for List<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        self.0.as_deref().unwrap_or_default()
    }
}

impl<T> DerefMut for List<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        self.0.as_deref_mut().unwrap_or_default()
    }
}

/// A period of listening.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Period(u64);

/// A registration of an interface; registered again, it is another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Registration(u64);

struct Endpoint {
    number: u64,
    name: Units,
    /// What its listening thread starts with, until that takes it.
    start: Option<Listener>,
}

/// An endpoint's pipe: its name, and the instance the next client gets.
struct Listener {
    name: Units,
    instance: Pipe,
}

#[derive(Clone, Copy)]
struct Interface {
    registration: Registration,
    spec: IfSpec,
    id: SyntaxId,
    /// Of the two transfer syntaxes that the stubs know, those it has.
    syntaxes: [Option<SyntaxId>; 2],
    epv: GuestPtr<ManagerRoutine>,
    flags: u32,
    callback: SecurityCallback,
}

/// A call in progress, which [`Admitted`] ends.
struct Running {
    thread: u32,
    call: BindingHandle,
    registration: Registration,
    /// The period it belongs to; an auto-listen interface's is of none.
    period: Option<Period>,
}

/// A thread that waits for calls to complete.
struct Waiting {
    /// The thread's own; it lives until the thread is woken.
    event: Handle,
    until: Until,
    /// Whether it is in `RpcMgmtWaitServerListen`, as one thread at a time can
    /// be (Learn).
    waits_for_listen: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Until {
    /// The period is over, and its calls are.
    Over(Period),
    /// No call runs on what was registered.
    Unused(Registration),
}

static SERVER: RwLock<Server> = RwLock::new(Server {
    endpoints: List(None),
    interfaces: List(None),
    last: 0,
    period: Period(0),
    listening: false,
    running: List(None),
    waiting: List(None),
});

impl Server {
    fn number(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    fn interface(&self, id: SyntaxId) -> Option<&Interface> {
        self.interfaces.iter().find(|i| rpc::pdu::interface_matches(i.id, id))
    }

    /// Whether `until` holds.
    fn holds(&self, until: Until) -> bool {
        match until {
            Until::Over(period) => {
                !(self.listening && self.period == period) && !self.running.iter().any(|r| r.period == Some(period))
            }
            Until::Unused(registration) => !self.running.iter().any(|r| r.registration == registration),
        }
    }

    /// Have `event` signalled once `until` holds, for a thread that then waits
    /// for it.
    fn wake(&mut self, event: &Event, until: Until) -> Result<(), u32> {
        self.waiting.push(Waiting { event: event.handle(), until, waits_for_listen: false })
    }

    /// Take out a thread whose wait is over.
    fn woken(&mut self) -> Option<Waiting> {
        let until = self.waiting.iter().map(|w| w.until).find(|&until| self.holds(until))?;
        self.waiting.take(|w| w.until == until)
    }
}

/// Wake the threads whose wait a change of [`SERVER`] ended.
fn wake() {
    loop {
        let woken = SERVER.write().woken();
        let Some(woken) = woken else { return };
        signal(woken.event);
    }
}

pub(crate) fn listening() -> bool {
    SERVER.read().listening
}

/// The calling thread's call in progress, or NULL.
pub(crate) fn current_call() -> BindingHandle {
    let thread = k::GetCurrentThreadId();
    SERVER.read().running.iter().find(|r| r.thread == thread).map_or(BindingHandle::NULL, |r| r.call)
}

/// Start a thread at `routine`; false when there can be none.
fn start_thread(routine: u64, param: u64) -> bool {
    let thread = k::CreateThread(GuestPtr::null(), 0, routine, param, 0, GuestPtr::null());
    if !thread.is_null() {
        k::CloseHandle(thread);
    }
    !thread.is_null()
}

// ------------------------------------------------------------ endpoints

fn use_protseq_ep<C: Char>(protseq: GuestPtr<C>, endpoint: GuestPtr<C>) -> Result<(), u32> {
    const ERROR_ACCESS_DENIED: u32 = 5;
    let protseq = text_in(protseq)?;
    let endpoint = text_in(endpoint)?;
    rpc::strbind::check_protseq(&protseq.ok_or(RPC_S_INVALID_RPC_PROTSEQ)?)?;
    let endpoint = endpoint.ok_or(RPC_S_INVALID_ENDPOINT_FORMAT)?;
    let name = rpc::strbind::pipe_name(&endpoint, &heap())?;
    if SERVER.read().endpoints.iter().any(|e| rpc::strbind::same_endpoint(&e.name, &endpoint)) {
        return Err(RPC_S_DUPLICATE_ENDPOINT);
    }
    // Of two threads that get here with one name, one gets the first instance.
    let instance = Pipe::instance(&name, true).map_err(|e| match e {
        ERROR_ACCESS_DENIED => RPC_S_DUPLICATE_ENDPOINT,
        _ => RPC_S_CANT_CREATE_ENDPOINT,
    })?;
    let shown = Shown::new(&endpoint);
    let number = {
        let mut server = SERVER.write();
        let number = server.number();
        let start = Some(Listener { name, instance });
        server.endpoints.push(Endpoint { number, name: endpoint, start })?;
        number
    };
    if !start_thread(guest_common::fn_addr!(listener), number) {
        let unserved = SERVER.write().endpoints.take(|e| e.number == number);
        drop(unserved);
        return Err(RPC_S_OUT_OF_RESOURCES);
    }
    log(&[b"endpoint ncalrpc:[", shown.bytes(), b"]"]);
    Ok(())
}

/// `RPC_STATUS RpcServerUseProtseqEpA(RPC_CSTR Protseq, unsigned int MaxCalls,
/// RPC_CSTR Endpoint, void *SecurityDescriptor)`: `ncalrpc` only (D964);
/// an endpoint another server (in this process or another) has is
/// `RPC_S_DUPLICATE_ENDPOINT`. The security descriptor is not applied (D89).
#[unsafe(no_mangle)]
pub extern "system" fn RpcServerUseProtseqEpA(
    protseq: GuestPtr<u8>,
    _max: u32,
    endpoint: GuestPtr<u8>,
    _sd: GuestPtr<SecurityDescriptor>,
) -> u32 {
    status(use_protseq_ep(protseq, endpoint))
}

/// `RPC_STATUS RpcServerUseProtseqEpW(RPC_WSTR Protseq, unsigned int MaxCalls,
/// RPC_WSTR Endpoint, void *SecurityDescriptor)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcServerUseProtseqEpW(
    protseq: GuestPtr<u16>,
    _max: u32,
    endpoint: GuestPtr<u16>,
    _sd: GuestPtr<SecurityDescriptor>,
) -> u32 {
    status(use_protseq_ep(protseq, endpoint))
}

/// Held to change it while a listening thread has given a client away and makes
/// the instance for the next one. No connection closes meanwhile: it can be the
/// endpoint's only instance, and a client that comes when there is none finds
/// no server.
static HANDOVER: RwLock<()> = RwLock::new(());

/// The listening thread of endpoint `number`: every connection gets a worker.
extern "system" fn listener(number: u64) -> u32 {
    let start = SERVER.write().endpoints.iter_mut().find(|e| e.number == number).and_then(|e| e.start.take());
    let Some(Listener { name, mut instance }) = start else { return 1 };
    loop {
        let next = if instance.accept() {
            let _handover = HANDOVER.write();
            connection::serve(instance);
            Pipe::instance(&name, false)
        } else {
            // The instance that failed closes once there is another.
            Pipe::instance(&name, false)
        };
        match next {
            Ok(next) => instance = next,
            Err(_) => {
                log(&[b"cannot make another pipe instance; the endpoint stops accepting"]);
                return 1;
            }
        }
    }
}

// ------------------------------------------------------------ interfaces

/// `RPC_SERVER_INTERFACE.InterfaceId`.
pub(crate) fn interface_id(spec: IfSpec) -> SyntaxId {
    field!(spec, RpcInterface.interface_id).read().id()
}

/// An interface's transfer syntaxes and their dispatch tables
/// (`RPC_SERVER_INTERFACE`, `MIDL_SERVER_INFO.pSyntaxInfo`).
fn syntaxes(spec: IfSpec) -> impl Iterator<Item = (SyntaxId, GuestPtr<RpcDispatchTable>)> {
    let interface = spec.read();
    let info = interface.interpreter_info;
    let more = if interface.flags & RPCFLG_HAS_MULTI_SYNTAXES != 0 && !info.is_null() {
        let info: MidlServerInfo = info.read();
        GuestSlice::new(info.p_syntax_info, info.n_count.min(8) as usize)
    } else {
        GuestSlice::new(GuestPtr::null(), 0)
    };
    core::iter::once((interface.transfer_syntax.id(), interface.dispatch_table))
        .chain(more.iter().map(|s| (s.transfer_syntax.id(), s.dispatch_table)))
}

fn register(
    spec: IfSpec,
    mgr_type: GuestPtr<Guid>,
    epv: GuestPtr<ManagerRoutine>,
    flags: u32,
    callback: SecurityCallback,
) -> Result<(), u32> {
    if spec.is_null() {
        return Err(RPC_S_INVALID_ARG);
    }
    if !mgr_type.is_null() && !crate::uuid_in(mgr_type).is_nil() {
        // Type managers by object type (RpcObjectSetType) are not
        // implemented: fail visibly (D966).
        return Err(RPC_S_CANNOT_SUPPORT);
    }
    let id = interface_id(spec);
    let has = |syntax| syntaxes(spec).any(|(s, _)| s == syntax).then_some(syntax);
    let syntaxes = [has(NDR20), has(NDR64)];
    {
        let mut server = SERVER.write();
        if server.interfaces.iter().any(|i| i.id == id) {
            return Err(RPC_S_ALREADY_REGISTERED);
        }
        let registration = Registration(server.number());
        server.interfaces.push(Interface { registration, spec, id, syntaxes, epv, flags, callback })?;
    }
    let mut a = [0u8; 16];
    log(&[b"interface ", &id.uuid.to_text(), b" flags ", crate::hex(u64::from(flags), &mut a)]);
    Ok(())
}

/// `RPC_STATUS RpcServerRegisterIf(RPC_IF_HANDLE IfSpec, UUID *MgrTypeUuid, RPC_MGR_EPV *MgrEpv)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcServerRegisterIf(
    spec: IfSpec,
    mgr_type: GuestPtr<Guid>,
    epv: GuestPtr<ManagerRoutine>,
) -> u32 {
    status(register(spec, mgr_type, epv, 0, SecurityCallback::NULL))
}

/// `RPC_STATUS RpcServerRegisterIfEx(RPC_IF_HANDLE IfSpec, UUID *MgrTypeUuid,
/// RPC_MGR_EPV *MgrEpv, unsigned int Flags, unsigned int MaxCalls, RPC_IF_CALLBACK_FN *IfCallback)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcServerRegisterIfEx(
    spec: IfSpec,
    mgr_type: GuestPtr<Guid>,
    epv: GuestPtr<ManagerRoutine>,
    flags: u32,
    _max: u32,
    callback: SecurityCallback,
) -> u32 {
    status(register(spec, mgr_type, epv, flags, callback))
}

/// `RPC_STATUS RpcServerRegisterIf2(RPC_IF_HANDLE IfSpec, UUID *MgrTypeUuid,
/// RPC_MGR_EPV *MgrEpv, unsigned int Flags, unsigned int MaxCalls, unsigned int MaxRpcSize,
/// RPC_IF_CALLBACK_FN *IfCallbackFn)`: the interface's calls go to its
/// stubs from now on (once listening, or at once with
/// `RPC_IF_AUTOLISTEN`). `RPC_IF_ALLOW_SECURE_ONLY` refuses
/// unauthenticated calls; the callback runs once per connection (D966).
#[unsafe(no_mangle)]
pub extern "system" fn RpcServerRegisterIf2(
    spec: IfSpec,
    mgr_type: GuestPtr<Guid>,
    epv: GuestPtr<ManagerRoutine>,
    flags: u32,
    _max: u32,
    _size: u32,
    callback: SecurityCallback,
) -> u32 {
    status(register(spec, mgr_type, epv, flags, callback))
}

/// Unregister the interface `id`, or every one that is not auto-listen; with
/// `wait`, return once their calls have completed.
fn unregister(id: Option<SyntaxId>, wait: bool) -> Result<(), u32> {
    let goes = |i: &Interface| id.map_or(i.flags & RPC_IF_AUTOLISTEN == 0, |id| i.id == id);
    // Made first, so that nothing fails once an interface is gone.
    let event = if wait { Some(Event::new().ok_or(RPC_S_OUT_OF_MEMORY)?) } else { None };
    loop {
        let in_use = {
            let mut server = SERVER.write();
            let Some(registration) = server.interfaces.iter().find(|i| goes(i)).map(|i| i.registration) else { break };
            let unused = Until::Unused(registration);
            let in_use = event.as_ref().filter(|_| !server.holds(unused));
            if let Some(event) = in_use {
                server.wake(event, unused)?;
            }
            server.interfaces.take(|i| i.registration == registration);
            in_use
        };
        if let Some(event) = in_use {
            event.wait();
        }
        if id.is_some() {
            return Ok(());
        }
    }
    if id.is_some() { Err(RPC_S_UNKNOWN_IF) } else { Ok(()) }
}

/// `RPC_STATUS RpcServerUnregisterIf(RPC_IF_HANDLE IfSpec, UUID *MgrTypeUuid,
/// unsigned int WaitForCallsToComplete)`: a NULL interface unregisters every
/// one but the auto-listen ones (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn RpcServerUnregisterIf(spec: IfSpec, _mgr_type: GuestPtr<Guid>, wait: u32) -> u32 {
    let id = if spec.is_null() { None } else { Some(interface_id(spec)) };
    status(unregister(id, wait != 0))
}

/// `RPC_STATUS RpcServerRegisterAuthInfoA(RPC_CSTR ServerPrincName, unsigned long AuthnSvc,
/// RPC_AUTH_KEY_RETRIEVAL_FN GetKeyFn, void *Arg)`: a local authentication
/// service is accepted (D966); no key is retrieved, so neither the function
/// nor its argument is used.
#[unsafe(no_mangle)]
pub extern "system" fn RpcServerRegisterAuthInfoA(_princ: GuestPtr<u8>, svc: u32, _get_key: u64, _arg: u64) -> u32 {
    status(authn_service(svc).map(drop))
}

/// `RPC_STATUS RpcServerRegisterAuthInfoW(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcServerRegisterAuthInfoW(_princ: GuestPtr<u16>, svc: u32, _get_key: u64, _arg: u64) -> u32 {
    status(authn_service(svc).map(drop))
}

// ------------------------------------------------------------ listening

fn listen(wait: bool) -> Result<(), u32> {
    let event = if wait { Some(Event::new().ok_or(RPC_S_OUT_OF_MEMORY)?) } else { None };
    {
        let mut server = SERVER.write();
        if server.endpoints.is_empty() {
            return Err(RPC_S_NO_PROTSEQS_REGISTERED);
        }
        if server.listening {
            return Err(RPC_S_ALREADY_LISTENING);
        }
        let period = Period(server.number());
        if let Some(event) = &event {
            server.wake(event, Until::Over(period))?;
        }
        server.period = period;
        server.listening = true;
    }
    log(&[b"listening"]);
    if let Some(event) = &event {
        event.wait();
    }
    Ok(())
}

/// `RPC_STATUS RpcServerListen(unsigned int MinimumCallThreads, unsigned int MaxCalls,
/// unsigned int DontWait)`: without `DontWait`, returns when
/// `RpcMgmtStopServerListening` was called and all calls have completed
/// (Learn), their replies sent.
#[unsafe(no_mangle)]
pub extern "system" fn RpcServerListen(min: u32, max: u32, dont_wait: u32) -> u32 {
    if max < min {
        return RPC_S_MAX_CALLS_TOO_SMALL;
    }
    status(listen(dont_wait == 0))
}

fn wait_listen() -> Result<(), u32> {
    let event = Event::new().ok_or(RPC_S_OUT_OF_MEMORY)?;
    {
        let mut server = SERVER.write();
        let over = Until::Over(server.period);
        if server.holds(over) {
            return Err(RPC_S_NOT_LISTENING);
        }
        if server.waiting.iter().any(|w| w.waits_for_listen) {
            return Err(RPC_S_ALREADY_LISTENING);
        }
        server.waiting.push(Waiting { event: event.handle(), until: over, waits_for_listen: true })?;
    }
    event.wait();
    Ok(())
}

/// `RPC_STATUS RpcMgmtWaitServerListen(void)`: returns as a waiting
/// `RpcServerListen` does; `RPC_S_NOT_LISTENING` if the server neither listens
/// nor has a call left from when it did, `RPC_S_ALREADY_LISTENING` if another
/// thread already waits here (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn RpcMgmtWaitServerListen() -> u32 {
    status(wait_listen())
}

/// `RPC_STATUS RpcMgmtStopServerListening(RPC_BINDING_HANDLE Binding)`:
/// NULL stops this process's server; stopping a remote server through a
/// binding is not implemented (`RPC_S_CANNOT_SUPPORT`, D966).
#[unsafe(no_mangle)]
pub extern "system" fn RpcMgmtStopServerListening(h: BindingHandle) -> u32 {
    if !h.is_null() {
        return if BINDINGS.contains(h) { RPC_S_CANNOT_SUPPORT } else { RPC_S_INVALID_BINDING };
    }
    let listened = core::mem::replace(&mut SERVER.write().listening, false);
    if !listened {
        return RPC_S_NOT_LISTENING;
    }
    wake();
    RPC_S_OK
}
