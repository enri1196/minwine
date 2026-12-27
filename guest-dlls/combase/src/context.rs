//! Contexts and the calls of a thread (P14, D1319): the apartment's context
//! object, the context of the call being served, cancellation, message
//! filters, the logical thread, and the standard marshaler as an object.

use core::sync::atomic::{AtomicU32, Ordering};

use com::guid::{
    CLSID_STDMARSHAL, IID_ICANCELMETHODCALLS, IID_ICOMTHREADINGINFO, IID_ICONTEXTCALLBACK, IID_IMARSHAL,
    IID_ISERVERSECURITY,
};
use com::hr;
use com::objref;
use guest_common::field;
use guest_common::object::{self, Answer, Class, Com, OK, Shared, check, code, create};
use guest_common::sync::SpinLock;
use guest_common::{interface, invoke};
use nt_types::abi::{
    CallInterfaceInfo, Guid, ICancelMethodCallsVtbl, IComThreadingInfoVtbl, IContextCallbackVtbl, IMarshalVtbl,
    IMessageFilterVtbl, IServerSecurityVtbl,
};
use nt_types::{Ptr, narrow, wide};

use crate::apt::{self, CONTEXT, GEN, KIND, MTA, NA, TID};
use crate::base::{self, read_guid, ts, write_guid};
use crate::call::{self, CallRecord, rec};
use crate::imports::{self as k, ProcessHeap};
use crate::marshal;
use crate::ptr::{self, addr_of, write_ptr, write_u32};

// ------------------------------------------------------------ the apartment's context

/// An apartment's context object, the default context of its COM objects:
/// minwine makes no others.
#[derive(Debug)]
struct Context {
    apt: usize,
    /// The apartment's generation, 0 for one that comes back as itself.
    generation: u32,
}

/// A context object, kept for the rest of the process; 0 without memory.
pub fn new(apt: usize, generation: u32) -> u64 {
    create(Context { apt, generation }).map_or(0, |c| c.into_interface(0).into_raw())
}

impl Class for Context {
    type Heads = [Ptr; 3];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 3] {
        [object::inner_vtable::<Context>(), ThreadingVt::vtable(), CallbackVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        match *iid {
            IID_ICOMTHREADINGINFO => Some(1),
            IID_ICONTEXTCALLBACK => Some(2),
            _ => None,
        }
    }
}

const APTTYPE_STA: u32 = 0;
const APTTYPE_MTA: u32 = 1;
const APTTYPE_NA: u32 = 2;
const APTTYPE_MAINSTA: u32 = 3;
const THDTYPE_BLOCKMESSAGES: u32 = 0;
const THDTYPE_PROCESSMESSAGES: u32 = 1;

interface! {
    /// What the apartment and the calling thread are.
    ThreadingVt: IComThreadingInfoVtbl for Context[1] {
        fn get_current_apartment_type(s, out: P) {
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            write_u32(out, match s.apt {
                MTA => APTTYPE_MTA,
                NA => APTTYPE_NA,
                i if apt::is_main(i) => APTTYPE_MAINSTA,
                _ => APTTYPE_STA,
            });
            OK
        }
        fn get_current_thread_type(s, out: P) {
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let sta = apt::own().is_some_and(apt::is_sta);
            write_u32(out, if sta { THDTYPE_PROCESSMESSAGES } else { THDTYPE_BLOCKMESSAGES });
            OK
        }
        fn get_current_logical_thread_id(s, out: P) {
            check(CoGetCurrentLogicalThreadId(narrow(out)))
        }
        fn set_current_logical_thread_id(s, id: P) {
            if id == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let g = u128::from_le_bytes(read_guid(id));
            base::ts_set(ts::logical, [g as u64, (g >> 64) as u64]);
            OK
        }
    }
}

interface! {
    /// A function to run in the context's apartment.
    CallbackVt: IContextCallbackVtbl for Context[2] {
        fn context_callback(s, f: P, param: P, _iid: P, _method: i32, _object: P) {
            if f == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let here = apt::current().ok_or(hr::CO_E_NOTINITIALIZED)?;
            let gone = s.generation != 0 && GEN[s.apt].load(Ordering::Acquire) != s.generation;
            if gone || KIND[s.apt].load(Ordering::Acquire) == apt::FREE {
                return Err(hr::RPC_E_DISCONNECTED);
            }
            if here == s.apt || s.apt == NA {
                return check(ptr::call1(f, param) as u32);
            }
            let r = call::new_record(marshal::M_CALLBACK).ok_or(hr::E_OUTOFMEMORY)?;
            call::set_arg(r.addr(), 0, f);
            call::set_arg(r.addr(), 1, param);
            check(call::call(s.apt, &r))
        }
    }
}

/// The context object of apartment `a` as `iid`.
fn give_context(a: usize, iid: u64, out: u64) -> Answer {
    let c = CONTEXT[a].load(Ordering::Acquire);
    if c == 0 {
        return Err(hr::E_OUTOFMEMORY);
    }
    object::query(c, &read_guid(iid))?.give(out);
    OK
}

/// `HRESULT CoGetObjectContext(REFIID riid, LPVOID *ppv)`: the calling
/// apartment's context, which has `IComThreadingInfo` and
/// `IContextCallback`; `IContext` and COM+'s interfaces are not there.
#[unsafe(no_mangle)]
pub extern "system" fn CoGetObjectContext(iid: Ptr, out: Ptr) -> u32 {
    let (iid, out) = (wide(iid), wide(out));
    if iid == 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(out, 0);
    code(apt::current().ok_or(hr::CO_E_NOTINITIALIZED).and_then(|a| give_context(a, iid, out)))
}

/// `HRESULT CoGetDefaultContext(APTTYPE aptType, REFIID riid, void **ppv)`
#[unsafe(no_mangle)]
pub extern "system" fn CoGetDefaultContext(kind: i32, iid: Ptr, out: Ptr) -> u32 {
    let (iid, out) = (wide(iid), wide(out));
    if iid == 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(out, 0);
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
pub extern "system" fn CoGetCurrentLogicalThreadId(out: Ptr) -> u32 {
    let out = wide(out);
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    let [a, b] = logical_id();
    write_guid(out, &(u128::from(a) | u128::from(b) << 64).to_le_bytes());
    hr::S_OK
}

// ------------------------------------------------------------ the call being served

/// What a thread's state was before it began to serve a call.
pub struct Outside {
    caller: u32,
    context: u64,
    call_object: u64,
    logical: [u64; 2],
}

/// The thread begins to serve call `r`.
pub fn enter(r: u64) -> Outside {
    let outside = Outside {
        caller: base::ts_get(ts::caller),
        context: base::ts_get(ts::context),
        call_object: base::ts_get(ts::call_object),
        logical: base::ts_get(ts::logical),
    };
    base::ts_set(ts::caller, field!(rec(r), CallRecord.caller).read());
    let logical = field!(rec(r), CallRecord.logical).read();
    if logical != [0; 2] {
        base::ts_set(ts::logical, logical);
    }
    base::ts_set(ts::context, 0);
    base::ts_set(ts::call_object, 0);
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

impl Class for CallObject {
    type Heads = [Ptr; 2];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 2] {
        [SecurityVt::vtable(), CancelVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        match *iid {
            IID_ISERVERSECURITY => Some(0),
            IID_ICANCELMETHODCALLS => Some(1),
            _ => None,
        }
    }
}

const RPC_C_AUTHN_WINNT: u32 = 10;
const RPC_C_AUTHZ_NONE: u32 = 0;
const RPC_C_IMP_LEVEL_DEFAULT: u32 = 0;
const RPC_C_AUTHN_LEVEL_PKT_PRIVACY: u32 = 6;

interface! {
    /// The blanket is the proxy's (run r3).
    SecurityVt: IServerSecurityVtbl for CallObject[0] {
        fn query_blanket(s, authn: P, authz: P, name: P, level: P, imp: P, privileges: P, caps: P) {
            // Learn wants no `imp`, Windows takes one (native run r2). What it
            // writes there was not seen: the default level is inferred.
            for (p, v) in [(authn, RPC_C_AUTHN_WINNT), (authz, RPC_C_AUTHZ_NONE),
                (level, RPC_C_AUTHN_LEVEL_PKT_PRIVACY), (imp, RPC_C_IMP_LEVEL_DEFAULT), (caps, 0)]
            {
                if p != 0 {
                    write_u32(p, v);
                }
            }
            for p in [name, privileges] {
                if p != 0 {
                    write_ptr(p, 0);
                }
            }
            OK
        }
        fn impersonate_client(s) {
            s.impersonating.store(1, Ordering::Relaxed);
            OK
        }
        fn revert_to_self(s) {
            s.impersonating.store(0, Ordering::Relaxed);
            OK
        }
        fn is_impersonating(s) {
            Ok(s.impersonating.load(Ordering::Relaxed))
        }
    }
}

interface! {
    /// Calls between apartments cannot be cancelled.
    CancelVt: ICancelMethodCallsVtbl for CallObject[1] {
        fn cancel(s, _seconds: u32) {
            Err(hr::E_NOTIMPL)
        }
        fn test_cancel(s) {
            Err(hr::RPC_S_CALLPENDING)
        }
    }
}

/// The current call context's address, without a reference; 0 outside a
/// call.
fn current_context() -> Result<u64, u32> {
    let c = base::ts_get(ts::context);
    if c != 0 || base::ts_get(ts::serving) == 0 {
        return Ok(c);
    }
    let own = base::ts_get(ts::call_object);
    if own != 0 {
        return Ok(own);
    }
    let own = create(CallObject { impersonating: AtomicU32::new(0) })?.into_interface(0).into_raw();
    base::ts_set(ts::call_object, own);
    Ok(own)
}

fn call_context(iid: &[u8; 16]) -> Result<Com, u32> {
    match current_context()? {
        0 => Err(hr::RPC_E_CALL_COMPLETE),
        c => object::query(c, iid),
    }
}

/// `HRESULT CoGetCallContext(REFIID riid, void **ppInterface)`: outside a
/// call `RPC_E_CALL_COMPLETE`.
#[unsafe(no_mangle)]
pub extern "system" fn CoGetCallContext(iid: Ptr, out: Ptr) -> u32 {
    let (iid, out) = (wide(iid), wide(out));
    if iid == 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(out, 0);
    code(call_context(&read_guid(iid)).and_then(|c| {
        c.give(out);
        OK
    }))
}

/// `HRESULT CoSwitchCallContext(IUnknown *pNewObject, IUnknown
/// **ppOldObject)`: no references change hands.
#[unsafe(no_mangle)]
pub extern "system" fn CoSwitchCallContext(new: Ptr, old: Ptr) -> u32 {
    let (new, old) = (wide(new), wide(old));
    if old == 0 {
        return hr::E_INVALIDARG;
    }
    match current_context() {
        Ok(c) => {
            write_ptr(old, c);
            let own = base::ts_get(ts::call_object);
            base::ts_set(ts::context, if new == own { 0 } else { new });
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
    authn: Ptr,
    authz: Ptr,
    name: Ptr,
    level: Ptr,
    imp: Ptr,
    privileges: Ptr,
    caps: Ptr,
) -> u32 {
    let [authn, authz, name, level, imp, privileges, caps] =
        [authn, authz, name, level, imp, privileges, caps].map(wide);
    code(call_context(&IID_ISERVERSECURITY).and_then(|s| {
        invoke!(s.addr(), IServerSecurityVtbl.query_blanket(authn, authz, name, level, imp, privileges, caps))
    }))
}

/// `HRESULT CoImpersonateClient(void)`
#[unsafe(no_mangle)]
pub extern "system" fn CoImpersonateClient() -> u32 {
    code(call_context(&IID_ISERVERSECURITY).and_then(|s| invoke!(s.addr(), IServerSecurityVtbl.impersonate_client())))
}

/// `HRESULT CoRevertToSelf(void)`
#[unsafe(no_mangle)]
pub extern "system" fn CoRevertToSelf() -> u32 {
    code(call_context(&IID_ISERVERSECURITY).and_then(|s| invoke!(s.addr(), IServerSecurityVtbl.revert_to_self())))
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
struct Held(Com);

/// A counted value without an interface.
macro_rules! counted {
    ($($t:ty),*) => { $(impl Class for $t {
        type Heads = [Ptr; 1];
        type Heap = ProcessHeap;
        fn heads() -> [Ptr; 1] {
            [object::inner_vtable::<$t>()]
        }
        fn find(&self, _iid: &[u8; 16]) -> Option<usize> {
            None
        }
    })* };
}
counted!(Cancel, Held);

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
pub extern "system" fn CoSetCancelObject(object: Ptr) -> u32 {
    let object = wide(object);
    let new = match (object != 0).then(|| object::query(object, &IID_ICANCELMETHODCALLS)).transpose() {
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
pub extern "system" fn CoEnableCallCancellation(reserved: Ptr) -> u32 {
    if wide(reserved) != 0 {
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
pub extern "system" fn CoDisableCallCancellation(reserved: Ptr) -> u32 {
    if wide(reserved) != 0 {
        return hr::E_INVALIDARG;
    }
    // Only the thread itself changes its count.
    let left = cancel_of(k::GetCurrentThreadId())
        .and_then(|c| c.on.load(Ordering::Acquire).checked_sub(1).inspect(|n| c.on.store(*n, Ordering::Release)));
    if left.is_some() { hr::S_OK } else { hr::CO_E_CANCEL_DISABLED }
}

/// The cancel object of thread `tid` (0: this one) as `iid`. A thread without
/// one makes no call, `RPC_E_NO_CONTEXT`, enabled or not, living or not
/// (native run r2).
fn cancel_object(tid: u32, iid: &[u8; 16]) -> Result<Com, u32> {
    let tid = if tid == 0 { k::GetCurrentThreadId() } else { tid };
    let c = cancel_of(tid).ok_or(hr::RPC_E_NO_CONTEXT)?;
    // Held while the program's code runs: its thread may replace it.
    let held = c.object.with(|o| o.clone()).ok_or(hr::RPC_E_NO_CONTEXT)?;
    if c.on.load(Ordering::Acquire) == 0 {
        return Err(hr::CO_E_CANCEL_DISABLED);
    }
    held.0.query(iid)
}

/// `HRESULT CoGetCancelObject(DWORD dwThreadId, REFIID iid, void **ppUnk)`:
/// what the thread registered with `CoSetCancelObject`; COM's own calls
/// between apartments have no cancel object.
#[unsafe(no_mangle)]
pub extern "system" fn CoGetCancelObject(tid: u32, iid: Ptr, out: Ptr) -> u32 {
    let (iid, out) = (wide(iid), wide(out));
    if iid == 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(out, 0);
    code(cancel_object(tid, &read_guid(iid)).and_then(|c| {
        c.give(out);
        OK
    }))
}

/// `HRESULT CoCancelCall(DWORD dwThreadId, ULONG ulTimeout)`:
/// `RPC_E_NO_CONTEXT` when the thread makes no call (native run r1).
#[unsafe(no_mangle)]
pub extern "system" fn CoCancelCall(tid: u32, seconds: u32) -> u32 {
    code(match cancel_object(tid, &IID_ICANCELMETHODCALLS) {
        Ok(c) => invoke!(c.addr(), ICancelMethodCallsVtbl.cancel(seconds)),
        Err(e) => Err(e),
    })
}

/// `HRESULT CoTestCancel(void)`: of the call being served.
#[unsafe(no_mangle)]
pub extern "system" fn CoTestCancel() -> u32 {
    code(call_context(&IID_ICANCELMETHODCALLS).and_then(|c| invoke!(c.addr(), ICancelMethodCallsVtbl.test_cancel())))
}

/// The thread left its apartment.
pub fn uninitialized() {
    if let Some(c) = cancel_of(k::GetCurrentThreadId()) {
        c.on.store(0, Ordering::Release);
    }
    base::ts_set(ts::logical, [0; 2]);
    let filter = Com::from_raw(base::ts_get(ts::filter));
    base::ts_set(ts::filter, 0);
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
pub extern "system" fn CoRegisterMessageFilter(new: Ptr, old: Ptr) -> u32 {
    let old = wide(old);
    if !apt::own().is_some_and(apt::is_sta) {
        return hr::CO_E_NOT_SUPPORTED;
    }
    let was = Com::from_raw(base::ts_get(ts::filter));
    base::ts_set(ts::filter, Com::of(wide(new)).map_or(0, Com::into_raw));
    if old != 0 {
        write_ptr(old, was.map_or(0, Com::into_raw));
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
pub fn rejected(r: u64) -> Option<u32> {
    let filter = Com::of(base::ts_get(ts::filter))?;
    let (iid, method) = marshal::slot_of(field!(rec(r), CallRecord.method).read())?;
    let kind = if base::ts_get(ts::waiting) == 0 {
        CALLTYPE_TOPLEVEL
    } else if field!(rec(r), CallRecord.logical).read() == base::ts_get(ts::logical) {
        CALLTYPE_NESTED
    } else {
        CALLTYPE_TOPLEVEL_CALLPENDING
    };
    let iid = Guid::from_bytes(iid);
    let mut info = CallInterfaceInfo { object: narrow(marshal::object_of(r)), iid, method, ..Default::default() };
    let task = u64::from(field!(rec(r), CallRecord.caller).read());
    let answer =
        code(invoke!(filter.addr(), IMessageFilterVtbl.handle_in_coming_call(kind, task, 0u32, addr_of(&mut info))));
    let result = match answer {
        SERVERCALL_REJECTED => hr::RPC_E_CALL_REJECTED,
        SERVERCALL_RETRYLATER => hr::RPC_E_SERVERCALL_RETRYLATER,
        _ => return None,
    };
    field!(rec(r), CallRecord.rejected).write(answer);
    Some(result)
}

/// How many milliseconds to wait before a call that apartment `a` did not
/// let in is made again; `None` to give it up.
pub fn retry(a: usize, why: u32, started: u64) -> Option<u32> {
    let filter = Com::of(base::ts_get(ts::filter))?;
    let task = u64::from(TID[a].load(Ordering::Acquire));
    let passed = k::GetTickCount64().saturating_sub(started) as u32;
    match code(invoke!(filter.addr(), IMessageFilterVtbl.retry_rejected_call(task, passed, why))) {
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
    object: Option<Com>,
    outer: u64,
}

impl Class for Marshaler {
    type Heads = [Ptr; 2];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 2] {
        [object::inner_vtable::<Marshaler>(), MarshalVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        (*iid == IID_IMARSHAL).then_some(1)
    }
    fn outer(&self) -> u64 {
        self.outer
    }
}

impl Marshaler {
    fn object(&self, passed: u64) -> Result<u64, u32> {
        let own = self.object.as_ref().map_or(self.outer, Com::addr);
        [own, passed].into_iter().find(|p| *p != 0).ok_or(hr::E_UNEXPECTED)
    }
}

interface! {
    MarshalVt: IMarshalVtbl for Marshaler[1] {
        fn get_unmarshal_class(s, _iid: P, _p: P, _ctx: u32, _reserved: P, _flags: u32, out: P) {
            if out == 0 {
                return Err(hr::E_INVALIDARG);
            }
            write_guid(out, &CLSID_STDMARSHAL);
            OK
        }
        fn get_marshal_size_max(s, iid: P, p: P, ctx: u32, reserved: P, flags: u32, out: P) {
            check(CoGetMarshalSizeMax(narrow(out), narrow(iid), narrow(s.object(p)?), ctx, narrow(reserved), flags))
        }
        fn marshal_interface(s, stream: P, iid: P, p: P, ctx: u32, reserved: P, flags: u32) {
            let object = s.object(p)?;
            check(marshal::CoMarshalInterface(
                narrow(stream), narrow(iid), narrow(object), ctx, narrow(reserved), flags,
            ))
        }
        fn unmarshal_interface(s, stream: P, iid: P, out: P) {
            check(marshal::CoUnmarshalInterface(narrow(stream), narrow(iid), narrow(out)))
        }
        fn release_marshal_data(s, stream: P) {
            check(marshal::CoReleaseMarshalData(narrow(stream)))
        }
        fn disconnect_object(s, reserved: u32) {
            check(marshal::CoDisconnectObject(narrow(s.object(0)?), reserved))
        }
    }
}

/// `HRESULT CoGetMarshalSizeMax(ULONG *pulSize, REFIID riid, LPUNKNOWN pUnk,
/// DWORD dwDestContext, LPVOID pvDestContext, DWORD mshlflags)`: an
/// interface `CoMarshalInterface` cannot marshal fails as it does there.
#[unsafe(no_mangle)]
pub extern "system" fn CoGetMarshalSizeMax(out: Ptr, iid: Ptr, unk: Ptr, ctx: u32, _pv: Ptr, flags: u32) -> u32 {
    let (out, iid, unk) = (wide(out), wide(iid), wide(unk));
    if out == 0 || iid == 0 || unk == 0 || !objref::context_known(ctx) || !objref::flags_known(flags) {
        return hr::E_INVALIDARG;
    }
    if apt::current().is_none() {
        return hr::CO_E_NOTINITIALIZED;
    }
    match marshal::can_marshal(unk, &read_guid(iid)) {
        Ok(()) => {
            write_u32(out, objref::SIZE as u32);
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// `HRESULT CoGetStandardMarshal(REFIID riid, LPUNKNOWN pUnk, DWORD
/// dwDestContext, LPVOID pvDestContext, DWORD mshlflags, LPMARSHAL
/// *ppMarshal)`: NULL for `pUnk` gives one that can only unmarshal.
#[unsafe(no_mangle)]
pub extern "system" fn CoGetStandardMarshal(iid: Ptr, unk: Ptr, ctx: u32, _pv: Ptr, flags: u32, out: Ptr) -> u32 {
    let (iid, unk, out) = (wide(iid), wide(unk), wide(out));
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(out, 0);
    if iid == 0 || !objref::context_known(ctx) || !objref::flags_known(flags) {
        return hr::E_INVALIDARG;
    }
    if apt::current().is_none() {
        return hr::CO_E_NOTINITIALIZED;
    }
    code(create(Marshaler { object: Com::of(unk), outer: 0 }).and_then(|m| {
        m.into_interface(1).give(out);
        OK
    }))
}

/// `HRESULT CoGetStdMarshalEx(LPUNKNOWN pUnkOuter, DWORD smexflags,
/// LPUNKNOWN *ppUnkInner)`: the server's side. A handler's side would be a
/// proxy inside the program's object, which minwine's proxies cannot be:
/// `E_INVALIDARG`, as Windows answers for one without an outer object (native
/// run r2).
#[unsafe(no_mangle)]
pub extern "system" fn CoGetStdMarshalEx(outer: Ptr, flags: u32, out: Ptr) -> u32 {
    let (outer, out) = (wide(outer), wide(out));
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(out, 0);
    const SMEXF_SERVER: u32 = 1;
    match flags {
        SMEXF_SERVER if outer != 0 => {}
        // A handler's side has no server that made one here (native run r2).
        _ => return hr::E_INVALIDARG,
    }
    code(create(Marshaler { object: None, outer }).and_then(|m| {
        m.into_interface(0).give(out);
        OK
    }))
}
