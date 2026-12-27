//! Contexts and the calls of a thread (P14, D1319): the apartment's context
//! object, the context of the call being served, cancellation, message
//! filters, the logical thread, and the standard marshaler as an object.

use core::sync::atomic::{AtomicU32, Ordering};

use com::guid::CLSID_STDMARSHAL;
use com::hr;
use com::objref;
use guest_common::com::{
    Com, ComCallData, ContextCall, Guid, HTask, ICancelMethodCalls, IComThreadingInfo, IContextCallback, IMarshal,
    IMessageFilter, IServerSecurity, IStream, IUnknown,
};
use guest_common::object::{Answer, OK, Shared, check, code, create};
use guest_common::sync::SpinLock;
use guest_common::{class, field, implement};
use nt_types::abi::{self, CallInterfaceInfo};
use nt_types::narrow;

use crate::apt::{self, CONTEXT, GEN, KIND, MTA, NA, TID};
use crate::base::{self, ts};
use crate::call::{self, CallRecord};
use crate::imports::{self as k, ProcessHeap};
use crate::marshal;
use crate::ptr::{GuestFn, GuestPtr, addr_of};

// ------------------------------------------------------------ the apartment's context

/// An apartment's context object, the default context of its COM objects:
/// minwine makes no others.
#[derive(Debug)]
struct Context {
    apt: usize,
    /// The apartment's generation, 0 for one that comes back as itself.
    generation: u32,
}

/// A context object, kept for the rest of the process; NULL without memory.
pub fn new(apt: usize, generation: u32) -> GuestPtr<IUnknown> {
    create(Context { apt, generation }).map_or(GuestPtr::null(), |c| c.into_com().into_raw())
}

class! { Context in ProcessHeap { IUnknown, IComThreadingInfo, IContextCallback } }

const APTTYPE_STA: u32 = 0;
const APTTYPE_MTA: u32 = 1;
const APTTYPE_NA: u32 = 2;
const APTTYPE_MAINSTA: u32 = 3;
const THDTYPE_BLOCKMESSAGES: u32 = 0;
const THDTYPE_PROCESSMESSAGES: u32 = 1;

implement! {
    /// What the apartment and the calling thread are.
    IComThreadingInfo for Context {
        fn get_current_apartment_type(s: Uncounted, out: GuestPtr<u32>) {
            if out.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            out.write(match s.apt {
                MTA => APTTYPE_MTA,
                NA => APTTYPE_NA,
                i if apt::is_main(i) => APTTYPE_MAINSTA,
                _ => APTTYPE_STA,
            });
            OK
        }
        fn get_current_thread_type(s: Uncounted, out: GuestPtr<u32>) {
            if out.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            let sta = apt::own().is_some_and(apt::is_sta);
            out.write(if sta { THDTYPE_PROCESSMESSAGES } else { THDTYPE_BLOCKMESSAGES });
            OK
        }
        fn get_current_logical_thread_id(s: Uncounted, out: GuestPtr<Guid>) {
            check(CoGetCurrentLogicalThreadId(out))
        }
        fn set_current_logical_thread_id(s: Uncounted, id: GuestPtr<Guid>) {
            if id.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            let id = u128::from_le_bytes(id.read());
            base::ts_set(ts::logical, [id as u64, (id >> 64) as u64]);
            OK
        }
    }
}

implement! {
    /// A function to run in the context's apartment.
    IContextCallback for Context {
        fn context_callback(
            s, f: GuestFn<ContextCall>, data: GuestPtr<ComCallData>, _iid: GuestPtr<Guid>, _method: i32,
            _object: GuestPtr<IUnknown>,
        ) {
            if f.addr() == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let here = apt::current().ok_or(hr::CO_E_NOTINITIALIZED)?;
            let gone = s.generation != 0 && GEN[s.apt].load(Ordering::Acquire) != s.generation;
            if gone || KIND[s.apt].load(Ordering::Acquire) == apt::FREE {
                return Err(hr::RPC_E_DISCONNECTED);
            }
            if here == s.apt || s.apt == NA {
                return check(f.call((data,)));
            }
            let r = call::new_record(marshal::M_CALLBACK).ok_or(hr::E_OUTOFMEMORY)?;
            call::set_arg(r.addr(), 0, f.addr());
            call::set_arg(r.addr(), 1, data.addr());
            check(call::call(s.apt, &r))
        }
    }
}

/// The context object of apartment `a` as `iid`.
fn give_context(a: usize, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> Answer {
    let context = CONTEXT[a].load();
    if context.is_null() {
        return Err(hr::E_OUTOFMEMORY);
    }
    context.query_as(&iid.read())?.give(out);
    OK
}

/// `HRESULT CoGetObjectContext(REFIID riid, LPVOID *ppv)`: the calling
/// apartment's context, which has `IComThreadingInfo` and
/// `IContextCallback`; `IContext` and COM+'s interfaces are not there.
#[unsafe(no_mangle)]
pub extern "system" fn CoGetObjectContext(iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    if iid.is_null() || out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    code(apt::current().ok_or(hr::CO_E_NOTINITIALIZED).and_then(|a| give_context(a, iid, out)))
}

/// `HRESULT CoGetDefaultContext(APTTYPE aptType, REFIID riid, void **ppv)`
#[unsafe(no_mangle)]
pub extern "system" fn CoGetDefaultContext(kind: i32, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    if iid.is_null() || out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    let Some(here) = apt::current() else { return hr::CO_E_NOTINITIALIZED };
    let a = match kind {
        -1 => Some(here),
        1 => Some(MTA).filter(|a| KIND[*a].load(Ordering::Acquire) != apt::FREE),
        2 => Some(NA),
        3 => (apt::MAIN.load(Ordering::Acquire) as usize).checked_sub(1),
        _ => return hr::E_INVALIDARG,
    };
    code(a.ok_or(hr::CO_E_NOTINITIALIZED).and_then(|a| give_context(a, iid, out)))
}

/// `HRESULT CoDisconnectContext(DWORD dwTimeout)`: a default context cannot
/// be disconnected, and minwine has no others.
#[unsafe(no_mangle)]
pub extern "system" fn CoDisconnectContext(_timeout: u32) -> u32 {
    if apt::current().is_none() { hr::CO_E_NOTINITIALIZED } else { hr::CO_E_NOT_SUPPORTED }
}

// ------------------------------------------------------------ the logical thread

/// The thread's logical thread, made when first asked for.
pub fn logical_id() -> [u64; 2] {
    let mut id = base::ts_get(ts::logical);
    if id == [0; 2] {
        crate::guid::CoCreateGuid(narrow(addr_of(&mut id)));
        base::ts_set(ts::logical, id);
    }
    id
}

/// `HRESULT CoGetCurrentLogicalThreadId(GUID *pguid)`: the caller's while
/// the thread serves a call.
#[unsafe(no_mangle)]
pub extern "system" fn CoGetCurrentLogicalThreadId(out: GuestPtr<Guid>) -> u32 {
    if out.is_null() {
        return hr::E_INVALIDARG;
    }
    let [a, b] = logical_id();
    out.write((u128::from(a) | u128::from(b) << 64).to_le_bytes());
    hr::S_OK
}

// ------------------------------------------------------------ the call being served

/// What a thread's state was before it began to serve a call.
pub struct Outside {
    caller: u32,
    context: GuestPtr<IUnknown>,
    call_object: GuestPtr<IUnknown>,
    logical: [u64; 2],
}

/// The thread begins to serve call `r`.
pub fn enter(r: GuestPtr<CallRecord>) -> Outside {
    let outside = Outside {
        caller: base::ts_get(ts::caller),
        context: base::ts_get(ts::context),
        call_object: base::ts_get(ts::call_object),
        logical: base::ts_get(ts::logical),
    };
    base::ts_set(ts::caller, field!(r, CallRecord.caller).read());
    let logical = field!(r, CallRecord.logical).read();
    if logical != [0; 2] {
        base::ts_set(ts::logical, logical);
    }
    base::ts_set(ts::context, GuestPtr::null());
    base::ts_set(ts::call_object, GuestPtr::null());
    base::ts_set(ts::serving, base::ts_get(ts::serving) + 1);
    outside
}

pub fn leave(outside: Outside) {
    let own = Com::from_raw(base::ts_get(ts::call_object));
    base::ts_set(ts::caller, outside.caller);
    base::ts_set(ts::context, outside.context);
    base::ts_set(ts::call_object, outside.call_object);
    base::ts_set(ts::logical, outside.logical);
    base::ts_set(ts::serving, base::ts_get(ts::serving) - 1);
    drop(own);
}

/// COM's own call context: who calls. The caller is a thread of the same
/// process, so to impersonate it changes nothing but the answer of
/// `IsImpersonating`.
#[derive(Debug)]
struct CallObject {
    impersonating: AtomicU32,
}

class! { CallObject in ProcessHeap { IServerSecurity, ICancelMethodCalls } }

const RPC_C_AUTHN_WINNT: u32 = 10;
const RPC_C_AUTHZ_NONE: u32 = 0;
const RPC_C_IMP_LEVEL_DEFAULT: u32 = 0;
const RPC_C_AUTHN_LEVEL_PKT_PRIVACY: u32 = 6;

implement! {
    /// The blanket is the proxy's (run r3).
    IServerSecurity for CallObject {
        fn query_blanket(
            s: Uncounted, authn: GuestPtr<u32>, authz: GuestPtr<u32>, name: GuestPtr<GuestPtr<u16>>, level: GuestPtr<u32>,
            imp: GuestPtr<u32>, privileges: GuestPtr<GuestPtr<u8>>, caps: GuestPtr<u32>,
        ) {
            // Learn wants no `imp`, Windows takes one (native run r2). What it
            // writes there was not seen: the default level is inferred.
            for (p, v) in [
                (authn, RPC_C_AUTHN_WINNT),
                (authz, RPC_C_AUTHZ_NONE),
                (level, RPC_C_AUTHN_LEVEL_PKT_PRIVACY),
                (imp, RPC_C_IMP_LEVEL_DEFAULT),
                (caps, 0),
            ] {
                if !p.is_null() {
                    p.write(v);
                }
            }
            if !name.is_null() {
                name.write(GuestPtr::null());
            }
            if !privileges.is_null() {
                privileges.write(GuestPtr::null());
            }
            OK
        }
        fn impersonate_client(s: Uncounted) {
            s.impersonating.store(1, Ordering::Relaxed);
            OK
        }
        fn revert_to_self(s: Uncounted) {
            s.impersonating.store(0, Ordering::Relaxed);
            OK
        }
        fn is_impersonating(s: Uncounted) -> u32 {
            s.impersonating.load(Ordering::Relaxed)
        }
    }
}

implement! {
    /// Calls between apartments cannot be cancelled.
    ICancelMethodCalls for CallObject {
        fn cancel(s: Uncounted, _seconds: u32) {
            Err(hr::E_NOTIMPL)
        }
        fn test_cancel(s: Uncounted) {
            Err(hr::RPC_S_CALLPENDING)
        }
    }
}

/// The current call context, without a reference; NULL outside a call.
fn current_context() -> Result<GuestPtr<IUnknown>, u32> {
    let switched = base::ts_get(ts::context);
    if !switched.is_null() || base::ts_get(ts::serving) == 0 {
        return Ok(switched);
    }
    let own = base::ts_get(ts::call_object);
    if !own.is_null() {
        return Ok(own);
    }
    let own = create(CallObject { impersonating: AtomicU32::new(0) })?.into_com::<IServerSecurity>();
    let own = own.into_base().into_raw();
    base::ts_set(ts::call_object, own);
    Ok(own)
}

/// The current call context; `RPC_E_CALL_COMPLETE` outside a call.
fn call_context() -> Result<GuestPtr<IUnknown>, u32> {
    current_context()?.non_null().ok_or(hr::RPC_E_CALL_COMPLETE)
}

/// `HRESULT CoGetCallContext(REFIID riid, void **ppInterface)`: outside a
/// call `RPC_E_CALL_COMPLETE`.
#[unsafe(no_mangle)]
pub extern "system" fn CoGetCallContext(iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    if iid.is_null() || out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    code(call_context().and_then(|c| c.query_as(&iid.read())).and_then(|c| {
        c.give(out);
        OK
    }))
}

/// `HRESULT CoSwitchCallContext(IUnknown *pNewObject, IUnknown
/// **ppOldObject)`: no references change hands.
#[unsafe(no_mangle)]
pub extern "system" fn CoSwitchCallContext(new: GuestPtr<IUnknown>, old: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    if old.is_null() {
        return hr::E_INVALIDARG;
    }
    match current_context() {
        Ok(c) => {
            old.write(c);
            let own = base::ts_get(ts::call_object);
            base::ts_set(ts::context, if new == own { GuestPtr::null() } else { new });
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// `HRESULT CoQueryClientBlanket(DWORD *pAuthnSvc, DWORD *pAuthzSvc,
/// OLECHAR **pServerPrincName, DWORD *pAuthnLevel, DWORD *pImpLevel,
/// RPC_AUTHZ_HANDLE *pPrivs, DWORD *pCapabilities)`
#[unsafe(no_mangle)]
pub extern "system" fn CoQueryClientBlanket(
    authn: GuestPtr<u32>,
    authz: GuestPtr<u32>,
    name: GuestPtr<GuestPtr<u16>>,
    level: GuestPtr<u32>,
    imp: GuestPtr<u32>,
    privileges: GuestPtr<GuestPtr<u8>>,
    caps: GuestPtr<u32>,
) -> u32 {
    code(server_security().and_then(|s| check(s.ptr().query_blanket(authn, authz, name, level, imp, privileges, caps))))
}

fn server_security() -> Result<Com<IServerSecurity>, u32> {
    call_context()?.query()
}

/// `HRESULT CoImpersonateClient(void)`
#[unsafe(no_mangle)]
pub extern "system" fn CoImpersonateClient() -> u32 {
    code(server_security().and_then(|s| check(s.ptr().impersonate_client())))
}

/// `HRESULT CoRevertToSelf(void)`
#[unsafe(no_mangle)]
pub extern "system" fn CoRevertToSelf() -> u32 {
    code(server_security().and_then(|s| check(s.ptr().revert_to_self())))
}

// ------------------------------------------------------------ cancellation

/// What another thread may ask of a thread's cancellation: how often it was
/// enabled, and its cancel object. A thread has one from its first need to
/// its end, in a list without a limit.
#[derive(Debug)]
struct Cancel {
    tid: u32,
    on: AtomicU32,
    object: SpinLock<Option<Shared<Held>>>,
    next: Link,
}
type Link = SpinLock<Option<Shared<Cancel>>>;

/// The first of the list. Its lock is the whole list's; nothing of the
/// program's runs and nothing is allocated while it is held.
static CANCEL: Link = SpinLock::new(None);

/// A program's cancel object behind a count of combase's own, which a lock
/// can be held for: the object's `AddRef` and `Release` are the program's.
#[derive(Debug)]
struct Held(Com<ICancelMethodCalls>);

class! { Cancel in ProcessHeap { IUnknown } }
class! { Held in ProcessHeap { IUnknown } }

/// Thread `tid`'s, from the list that begins with `first`; the one before it
/// too.
fn find_cancel(first: &Option<Shared<Cancel>>, tid: u32) -> Option<(Option<Shared<Cancel>>, Shared<Cancel>)> {
    let (mut before, mut at) = (None, first.clone());
    while let Some(c) = at {
        if c.tid == tid {
            return Some((before, c));
        }
        at = c.next.with(|n| n.clone());
        before = Some(c);
    }
    None
}

fn cancel_of(tid: u32) -> Option<Shared<Cancel>> {
    CANCEL.with(|first| find_cancel(first, tid)).map(|(_, c)| c)
}

/// This thread's, made when there is none.
fn own_cancel() -> Result<Shared<Cancel>, u32> {
    let tid = k::GetCurrentThreadId();
    if let Some(c) = cancel_of(tid) {
        return Ok(c);
    }
    let new = Cancel { tid, on: AtomicU32::new(0), object: SpinLock::new(None), next: SpinLock::new(None) };
    let c = create(new)?;
    CANCEL.with(|first| {
        let rest = first.replace(c.clone());
        c.next.with(|n| *n = rest);
    });
    Ok(c)
}

/// `HRESULT CoSetCancelObject(IUnknown *pUnk)`: an object needs
/// ICancelMethodCalls (run r5); NULL clears.
#[unsafe(no_mangle)]
pub extern "system" fn CoSetCancelObject(object: GuestPtr<IUnknown>) -> u32 {
    let new = match object.non_null().map(GuestPtr::query::<ICancelMethodCalls>).transpose() {
        Ok(n) => n,
        Err(e) => return e,
    };
    let set = || {
        let c = match cancel_of(k::GetCurrentThreadId()) {
            None if new.is_none() => return OK,
            None => own_cancel()?,
            Some(c) => c,
        };
        let new = new.map(|n| create(Held(n))).transpose()?;
        // The old one's release is the program's code: outside the lock.
        let old = c.object.with(|o| core::mem::replace(o, new));
        drop(old);
        OK
    };
    code(set())
}

/// `HRESULT CoEnableCallCancellation(LPVOID pReserved)`
#[unsafe(no_mangle)]
pub extern "system" fn CoEnableCallCancellation(reserved: GuestPtr<u8>) -> u32 {
    if !reserved.is_null() {
        return hr::E_INVALIDARG;
    }
    match own_cancel() {
        Ok(c) => {
            c.on.fetch_add(1, Ordering::AcqRel);
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// `HRESULT CoDisableCallCancellation(LPVOID pReserved)`:
/// `CO_E_CANCEL_DISABLED` when it was not enabled; `S_OK` for one of several
/// (native runs r1 and r2).
#[unsafe(no_mangle)]
pub extern "system" fn CoDisableCallCancellation(reserved: GuestPtr<u8>) -> u32 {
    if !reserved.is_null() {
        return hr::E_INVALIDARG;
    }
    // Only the thread itself changes its count.
    let left = cancel_of(k::GetCurrentThreadId())
        .and_then(|c| c.on.load(Ordering::Acquire).checked_sub(1).inspect(|n| c.on.store(*n, Ordering::Release)));
    if left.is_some() { hr::S_OK } else { hr::CO_E_CANCEL_DISABLED }
}

/// The cancel object of thread `tid` (0: this one). A thread without one makes
/// no call, `RPC_E_NO_CONTEXT`, enabled or not, living or not (native run
/// r2). It is held while the program's code runs: its thread may replace it.
fn cancel_object(tid: u32) -> Result<Shared<Held>, u32> {
    let tid = if tid == 0 { k::GetCurrentThreadId() } else { tid };
    let c = cancel_of(tid).ok_or(hr::RPC_E_NO_CONTEXT)?;
    let held = c.object.with(|o| o.clone()).ok_or(hr::RPC_E_NO_CONTEXT)?;
    if c.on.load(Ordering::Acquire) == 0 {
        return Err(hr::CO_E_CANCEL_DISABLED);
    }
    Ok(held)
}

/// `HRESULT CoGetCancelObject(DWORD dwThreadId, REFIID iid, void **ppUnk)`:
/// what the thread registered with `CoSetCancelObject`; COM's own calls
/// between apartments have no cancel object.
#[unsafe(no_mangle)]
pub extern "system" fn CoGetCancelObject(tid: u32, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    if iid.is_null() || out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    code(cancel_object(tid).and_then(|held| held.0.ptr().query_as(&iid.read())).and_then(|c| {
        c.give(out);
        OK
    }))
}

/// `HRESULT CoCancelCall(DWORD dwThreadId, ULONG ulTimeout)`:
/// `RPC_E_NO_CONTEXT` when the thread makes no call (native run r1).
#[unsafe(no_mangle)]
pub extern "system" fn CoCancelCall(tid: u32, seconds: u32) -> u32 {
    code(cancel_object(tid).and_then(|held| check(held.0.ptr().cancel(seconds))))
}

/// `HRESULT CoTestCancel(void)`: of the call being served.
#[unsafe(no_mangle)]
pub extern "system" fn CoTestCancel() -> u32 {
    let call = || check(call_context()?.query::<ICancelMethodCalls>()?.ptr().test_cancel());
    code(call())
}

/// The thread left its apartment.
pub fn uninitialized() {
    if let Some(c) = cancel_of(k::GetCurrentThreadId()) {
        c.on.store(0, Ordering::Release);
    }
    base::ts_set(ts::logical, [0; 2]);
    let filter = Com::from_raw(base::ts_get(ts::filter));
    base::ts_set(ts::filter, GuestPtr::null());
    drop(filter);
}

/// The thread ends: nobody can cancel its calls any more. An object it leaves
/// behind is not released (native run r2: it keeps its references).
pub fn thread_ended() {
    let tid = k::GetCurrentThreadId();
    let gone = CANCEL.with(|first| {
        let (before, c) = find_cancel(first, tid)?;
        let next = c.next.with(|n| n.take());
        match before {
            Some(b) => b.next.with(|n| *n = next),
            None => *first = next,
        }
        Some(c)
    });
    let Some(c) = gone else { return };
    c.on.store(0, Ordering::Release);
    core::mem::forget(c.object.with(|o| o.take()));
}

// ------------------------------------------------------------ message filters

/// `HRESULT CoRegisterMessageFilter(LPMESSAGEFILTER lpMessageFilter,
/// LPMESSAGEFILTER *lplpMessageFilter)`: `CO_E_NOT_SUPPORTED` on a thread
/// that has no single-threaded apartment, and nothing written (native run r1;
/// Learn has `S_FALSE`). The filter is asked about calls that come in
/// (`HandleInComingCall`) and calls another filter did not let in
/// (`RetryRejectedCall`); `MessagePending` is never called.
#[unsafe(no_mangle)]
pub extern "system" fn CoRegisterMessageFilter(
    new: GuestPtr<IMessageFilter>,
    old: GuestPtr<GuestPtr<IMessageFilter>>,
) -> u32 {
    if !apt::own().is_some_and(apt::is_sta) {
        return hr::CO_E_NOT_SUPPORTED;
    }
    // The old one is no longer registered when the new one's `AddRef` runs,
    // which may register one itself (native run D1, 52144094260).
    let was = base::ts_replace(ts::filter, GuestPtr::null());
    let new = Com::of(new).map_or(GuestPtr::null(), Com::into_raw);
    drop(Com::from_raw(base::ts_replace(ts::filter, new)));
    if old.is_null() {
        drop(Com::from_raw(was));
    } else {
        old.write(was);
    }
    hr::S_OK
}

const CALLTYPE_TOPLEVEL: u32 = 1;
const CALLTYPE_NESTED: u32 = 2;
const CALLTYPE_TOPLEVEL_CALLPENDING: u32 = 4;
const SERVERCALL_REJECTED: u32 = 1;
const SERVERCALL_RETRYLATER: u32 = 2;

/// The result of call `r` when this thread's message filter does not let
/// it in.
pub fn rejected(r: GuestPtr<CallRecord>) -> Option<u32> {
    let filter = Com::of(base::ts_get(ts::filter))?;
    let (iid, method) = marshal::slot_of(field!(r, CallRecord.method).read())?;
    let kind = if base::ts_get(ts::waiting) == 0 {
        CALLTYPE_TOPLEVEL
    } else if field!(r, CallRecord.logical).read() == base::ts_get(ts::logical) {
        CALLTYPE_NESTED
    } else {
        CALLTYPE_TOPLEVEL_CALLPENDING
    };
    let iid = abi::Guid::from_bytes(iid);
    let object = narrow(marshal::object_of(r.addr()));
    let mut info = CallInterfaceInfo { object, iid, method, ..Default::default() };
    let caller = task(field!(r, CallRecord.caller).read());
    let answer = filter.ptr().handle_in_coming_call(kind, caller, 0, GuestPtr::of(&mut info));
    let result = match answer {
        SERVERCALL_REJECTED => hr::RPC_E_CALL_REJECTED,
        SERVERCALL_RETRYLATER => hr::RPC_E_SERVERCALL_RETRYLATER,
        _ => return None,
    };
    field!(r, CallRecord.rejected).write(answer);
    Some(result)
}

/// Thread `tid`, as a message filter knows it.
fn task(tid: u32) -> HTask {
    HTask::from_wide(tid.into())
}

/// How many milliseconds to wait before a call that apartment `a` did not
/// let in is made again; `None` to give it up.
pub fn retry(a: usize, why: u32, started: u64) -> Option<u32> {
    let filter = Com::of(base::ts_get(ts::filter))?;
    let callee = task(TID[a].load(Ordering::Acquire));
    let passed = k::GetTickCount64().saturating_sub(started) as u32;
    match filter.ptr().retry_rejected_call(callee, passed, why) {
        u32::MAX => None,
        0..100 => Some(0),
        later => Some(later),
    }
}

// ------------------------------------------------------------ the standard marshaler

/// `CoGetStandardMarshal`'s object, for one object of the program's, or the
/// part of the object that aggregates it.
#[derive(Debug)]
struct Marshaler {
    object: Option<Com<IUnknown>>,
    /// The object that aggregates this one and outlives it; NULL for none.
    outer: GuestPtr<IUnknown>,
}

class! { Marshaler in ProcessHeap { IUnknown, IMarshal }
    fn outer(&self) -> u64 {
        self.outer.addr()
    }
}

impl Marshaler {
    /// The object that this one marshals: its own, or `passed`.
    fn object(&self, passed: GuestPtr<IUnknown>) -> Result<GuestPtr<IUnknown>, u32> {
        let own = self.object.as_ref().map_or(self.outer, Com::ptr);
        own.non_null().or(passed.non_null()).ok_or(hr::E_UNEXPECTED)
    }
}

implement! {
    IMarshal for Marshaler {
        fn get_unmarshal_class(
            s: Uncounted, _iid: GuestPtr<Guid>, _object: GuestPtr<IUnknown>, _context: u32, _dest: GuestPtr<u8>, _flags: u32,
            out: GuestPtr<Guid>,
        ) {
            if out.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            out.write(CLSID_STDMARSHAL);
            OK
        }
        fn get_marshal_size_max(
            s, iid: GuestPtr<Guid>, object: GuestPtr<IUnknown>, context: u32, dest: GuestPtr<u8>, flags: u32,
            out: GuestPtr<u32>,
        ) {
            check(CoGetMarshalSizeMax(out, iid, s.object(object)?, context, dest, flags))
        }
        fn marshal_interface(
            s, stream: GuestPtr<IStream>, iid: GuestPtr<Guid>, object: GuestPtr<IUnknown>, context: u32,
            dest: GuestPtr<u8>, flags: u32,
        ) {
            let object = s.object(object)?;
            check(marshal::CoMarshalInterface(stream.arg(), iid.arg(), object.arg(), context, dest.arg(), flags))
        }
        fn unmarshal_interface(
            s, stream: GuestPtr<IStream>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>,
        ) {
            check(marshal::CoUnmarshalInterface(stream.arg(), iid.arg(), out.arg()))
        }
        fn release_marshal_data(s, stream: GuestPtr<IStream>) {
            check(marshal::CoReleaseMarshalData(stream.arg()))
        }
        fn disconnect_object(s, reserved: u32) {
            check(marshal::CoDisconnectObject(s.object(GuestPtr::null())?.arg(), reserved))
        }
    }
}

/// `HRESULT CoGetMarshalSizeMax(ULONG *pulSize, REFIID riid, LPUNKNOWN pUnk,
/// DWORD dwDestContext, LPVOID pvDestContext, DWORD mshlflags)`: an
/// interface `CoMarshalInterface` cannot marshal fails as it does there.
#[unsafe(no_mangle)]
pub extern "system" fn CoGetMarshalSizeMax(
    out: GuestPtr<u32>,
    iid: GuestPtr<Guid>,
    object: GuestPtr<IUnknown>,
    context: u32,
    _dest: GuestPtr<u8>,
    flags: u32,
) -> u32 {
    let null = out.is_null() || iid.is_null() || object.is_null();
    if null || !objref::context_known(context) || !objref::flags_known(flags) {
        return hr::E_INVALIDARG;
    }
    if apt::current().is_none() {
        return hr::CO_E_NOTINITIALIZED;
    }
    match marshal::can_marshal(object.addr(), &iid.read()) {
        Ok(()) => {
            out.write(objref::SIZE as u32);
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// `HRESULT CoGetStandardMarshal(REFIID riid, LPUNKNOWN pUnk, DWORD
/// dwDestContext, LPVOID pvDestContext, DWORD mshlflags, LPMARSHAL
/// *ppMarshal)`: NULL for `pUnk` gives one that can only unmarshal.
#[unsafe(no_mangle)]
pub extern "system" fn CoGetStandardMarshal(
    iid: GuestPtr<Guid>,
    object: GuestPtr<IUnknown>,
    context: u32,
    _dest: GuestPtr<u8>,
    flags: u32,
    out: GuestPtr<GuestPtr<IMarshal>>,
) -> u32 {
    if out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    if iid.is_null() || !objref::context_known(context) || !objref::flags_known(flags) {
        return hr::E_INVALIDARG;
    }
    if apt::current().is_none() {
        return hr::CO_E_NOTINITIALIZED;
    }
    code(create(Marshaler { object: Com::of(object), outer: GuestPtr::null() }).and_then(|m| {
        m.into_com::<IMarshal>().give(out);
        OK
    }))
}

/// `HRESULT CoGetStdMarshalEx(LPUNKNOWN pUnkOuter, DWORD smexflags,
/// LPUNKNOWN *ppUnkInner)`: the server's side. A handler's side would be a
/// proxy inside the program's object, which minwine's proxies cannot be:
/// `E_INVALIDARG`, as Windows answers for one without an outer object (native
/// run r2).
#[unsafe(no_mangle)]
pub extern "system" fn CoGetStdMarshalEx(
    outer: GuestPtr<IUnknown>,
    flags: u32,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    const SMEXF_SERVER: u32 = 1;
    match flags {
        SMEXF_SERVER if !outer.is_null() => {}
        // A handler's side has no server that made one here (native run r2).
        _ => return hr::E_INVALIDARG,
    }
    code(create(Marshaler { object: None, outer }).and_then(|m| {
        m.into_com::<IUnknown>().give(out);
        OK
    }))
}
