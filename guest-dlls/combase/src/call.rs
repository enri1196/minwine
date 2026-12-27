//! Cross-apartment calls and waits (D320): call records, STA queues, MTA
//! workers, `CoWaitForMultipleHandles`/`Objects`, the pump hook for Task 23.

use core::sync::atomic::{AtomicU64, Ordering};

use core::mem::size_of;

use com::hr;
use com::wait::{self as cw, Check};
use guest_common::field;
use nt_types::abi::{ExceptionRecord, Msg, disposition as disp};

use crate::apt::{self, EVENT, MTA, QHEAD, QTAIL};
use crate::base::{self, lock, ts};
use crate::f;
use crate::imports::{self as k, HeapBlock};
use crate::ptr::{self, GuestPtr, GuestSlice, write_u32};
use nt_types::{Ptr, SPtr};

nt_types::abi_struct! {
    #[layout(size = 224, no_padding)]
    /// A call record: a zeroed 224-byte process-heap block that crosses
    /// threads. The caller fills it and posts it; the target apartment's
    /// thread runs it, writes `result` (and `objref`), then stores `state`
    /// (atomically) and signals `done`, after which the caller reads it. It is
    /// reached only through `GuestPtr` projections; `state`, which the caller
    /// polls, only atomically, through its field's address.
    #[repr(C)]
    pub struct CallRecord {
        /// The next record in an STA's queue.
        pub next: u64 = 0,
        pub method: u64 = 8,
        /// The stub's index (a method call) or 0.
        pub stub: u64 = 16,
        pub args: [u64; 8] = 24,
        pub result: u32 = 88,
        pub _pad0: [u32; 3] = 92,
        /// The reply event, 0 for an asynchronous call.
        pub done: u64 = 104,
        /// The calling thread if it is an STA's, else 0.
        pub caller: u32 = 112,
        /// 1 once the call ran (a synchronous call).
        pub state: u32 = 116,
        pub apt: u64 = 120,
        /// Marshal data returned by the call (`com::objref::SIZE` bytes).
        pub objref: [u8; 68] = 128,
        /// The `SERVERCALL` answer of a message filter that did not let the
        /// call in, 0 for none.
        pub rejected: u32 = 196,
        pub _pad1: u64 = 200,
        /// The caller's logical thread.
        pub logical: [u64; 2] = 208,
    }
}
const _: () = assert!(com::objref::SIZE == 68);

/// The call record at `r`.
pub fn rec(r: u64) -> GuestPtr<CallRecord> {
    GuestPtr::new(r)
}

fn args(r: u64) -> GuestSlice<u64> {
    GuestSlice::from(field!(rec(r), CallRecord.args))
}

/// A new call record for `method`: the caller's for a synchronous
/// [`call`]; [`post_async`] gives it to the apartment, which frees it once
/// it ran.
pub fn new_record(method: u64) -> Option<HeapBlock> {
    let r = HeapBlock::new_zeroed(size_of::<CallRecord>() as u64)?;
    field!(rec(r.addr()), CallRecord.method).write(method);
    Some(r)
}

pub fn arg(r: u64, i: u64) -> u64 {
    args(r).get(i as usize)
}

pub fn set_arg(r: u64, i: u64, v: u64) {
    args(r).set(i as usize, v);
}

/// Argument `i`'s address (an activation record keeps a CLSID in
/// arguments 1 and 2).
pub fn arg_ptr(r: u64, i: usize) -> GuestPtr<u64> {
    args(r).ptr().add(i)
}

/// Finish a record: the caller is told, or an asynchronous one is freed.
fn complete(r: u64, result: u32) {
    field!(rec(r), CallRecord.result).write(result);
    let done = field!(rec(r), CallRecord.done).read();
    if done == 0 {
        // Asynchronous: the record is the apartment's (`post_async`).
        drop(HeapBlock::from_raw(r));
        return;
    }
    ptr::store_u32(field!(rec(r), CallRecord.state).addr(), 1);
    k::SetEvent(done);
}

/// Run a record on this thread (its target apartment's).
pub fn run(r: u64) {
    let result = match crate::context::rejected(rec(r)) {
        Some(result) => result,
        None => {
            let saved = crate::context::enter(rec(r));
            let result = crate::marshal::dispatch(r);
            crate::context::leave(saved);
            result
        }
    };
    complete(r, result);
}

extern "system" fn mta_worker(r: Ptr) -> u32 {
    let r = nt_types::wide(r);
    apt::minwine_com_internal_thread();
    apt::CoInitializeEx(0, 0);
    base::ts_set(ts::worker, 1);
    run(r);
    apt::CoUninitialize();
    0
}

/// Post `r` to apartment `a` without waiting: the apartment frees it once
/// it ran.
pub fn post_async(a: usize, r: HeapBlock) {
    post(a, r.into_raw());
}

/// Post `r` to apartment `a`: an STA's queue, or an MTA worker thread.
fn post(a: usize, r: u64) {
    field!(rec(r), CallRecord.apt).write(a as u64);
    if a == MTA {
        let h = k::CreateThread(0, 0, f!(mta_worker), r, 0, 0);
        if h == 0 {
            complete(r, hr::E_OUTOFMEMORY);
        } else {
            k::CloseHandle(h);
        }
        return;
    }
    let e = {
        let _g = lock();
        if !apt::is_sta(a) {
            0
        } else {
            let tail = QTAIL[a].load(Ordering::Acquire);
            if tail == 0 {
                QHEAD[a].store(r, Ordering::Release);
            } else {
                field!(rec(tail), CallRecord.next).write(r);
            }
            QTAIL[a].store(r, Ordering::Release);
            EVENT[a].load(Ordering::Acquire)
        }
    };
    if e == 0 {
        complete(r, hr::RPC_E_SERVER_DIED_DNE);
    } else {
        k::SetEvent(e);
    }
}

fn pop(a: usize) -> u64 {
    let _g = lock();
    let r = QHEAD[a].load(Ordering::Acquire);
    if r != 0 {
        let next = field!(rec(r), CallRecord.next).read();
        QHEAD[a].store(next, Ordering::Release);
        if next == 0 {
            QTAIL[a].store(0, Ordering::Release);
        }
        field!(rec(r), CallRecord.next).write(0);
    }
    r
}

/// Run every call queued for the calling thread's STA; then the pump hook.
pub fn drain() {
    let Some(a) = apt::own() else { return };
    if !apt::is_sta(a) {
        return;
    }
    loop {
        let r = pop(a);
        if r == 0 {
            break;
        }
        run(r);
    }
    let cb = PUMP_CB.load(Ordering::Acquire);
    if cb != 0 {
        ptr::call0(cb);
    }
    serve_sent();
}

/// Apartment `a` ended: its queued calls fail.
pub fn apartment_ended(a: usize) {
    if a == MTA {
        return;
    }
    loop {
        let r = pop(a);
        if r == 0 {
            break;
        }
        complete(r, hr::RPC_E_SERVER_DIED_DNE);
    }
}

/// An STA host's loop step: serve calls for up to `ms`.
pub fn serve(ms: u32) {
    drain();
    let Some(a) = apt::own() else {
        k::Sleep(ms.min(1000));
        return;
    };
    let e = EVENT[a].load(Ordering::Acquire);
    k::WaitForSingleObject(e, ms);
}

/// Wait for the reply to `r`, serving incoming calls when the caller is an
/// STA (D320); returns the result.
pub fn wait_reply(r: u64) -> u32 {
    let done = field!(rec(r), CallRecord.done).read();
    match apt::own().filter(|&a| apt::is_sta(a)) {
        Some(a) => {
            let mut hs = [done, EVENT[a].load(Ordering::Acquire)].map(nt_types::narrow);
            while ptr::load_u32(field!(rec(r), CallRecord.state).addr()) == 0 {
                drain();
                // Sent messages are served while the STA waits (Task 23).
                match ui() {
                    Some(u) => {
                        ptr::call5(
                            u.msg_wait,
                            2,
                            ptr::addr_of(&mut hs),
                            u64::from(u32::MAX),
                            u64::from(QS_SENDMESSAGE),
                            0,
                        );
                    }
                    None => {
                        k::WaitForMultipleObjectsEx(2, ptr::addr_of(&mut hs), 0, u32::MAX, 0);
                    }
                }
            }
        }
        None => {
            k::WaitForSingleObject(done, u32::MAX);
        }
    }
    field!(rec(r), CallRecord.result).read()
}

/// Make a synchronous call: post `r` (its method and arguments set) to
/// apartment `a`, wait, and return the result; the record stays the
/// caller's, to read. A call that a message filter of the apartment does
/// not let in is made again as long as the caller's own filter says so.
pub fn call(a: usize, record: &HeapBlock) -> u32 {
    let r = record.addr();
    let done = k::CreateEventW(0, 1, 0, 0);
    if done == 0 {
        return hr::E_OUTOFMEMORY;
    }
    field!(rec(r), CallRecord.done).write(done);
    let caller = match apt::own() {
        Some(x) if apt::is_sta(x) => k::GetCurrentThreadId(),
        _ => 0,
    };
    field!(rec(r), CallRecord.caller).write(caller);
    field!(rec(r), CallRecord.logical).write(crate::context::logical_id());
    let started = k::GetTickCount64();
    let result = loop {
        post(a, r);
        base::ts_set(ts::waiting, base::ts_get(ts::waiting) + 1);
        let result = wait_reply(r);
        base::ts_set(ts::waiting, base::ts_get(ts::waiting) - 1);
        let why = field!(rec(r), CallRecord.rejected).read();
        if why == 0 {
            break result;
        }
        let Some(wait) = crate::context::retry(a, why, started) else { break result };
        let until = k::GetTickCount64() + u64::from(wait);
        while let Some(left) = until.checked_sub(k::GetTickCount64()).filter(|n| *n != 0) {
            serve(left as u32);
        }
        field!(rec(r), CallRecord.rejected).write(0);
        k::ResetEvent(done);
        ptr::store_u32(field!(rec(r), CallRecord.state).addr(), 0);
    };
    k::CloseHandle(done);
    result
}

// ------------------------------------------------------------ the guarded caller

/// The handler of `minwine_com_call`'s frame (ptr.rs): any exception
/// leaving the called method is caught, its frames unwound, and the call
/// returns the exception code (D320: `RPC_E_SERVERFAULT` to the caller).
#[cfg_attr(not(windows), allow(dead_code))] // named by ptr.rs's assembly, Windows-only
pub(crate) extern "system" fn guard_handler(record: Ptr, frame: Ptr, context: Ptr, _dc: Ptr) -> u32 {
    let record = nt_types::wide(record);
    let frame = nt_types::wide(frame);
    let context = nt_types::wide(context);
    let _dc = nt_types::wide(_dc);
    let r = GuestPtr::<ExceptionRecord>::new(record);
    if field!(r, ExceptionRecord.exception_flags).read() & ExceptionRecord::UNWIND != 0 {
        return disp::CONTINUE_SEARCH;
    }
    let code = field!(r, ExceptionRecord.exception_code).read();
    #[cfg(target_arch = "x86")]
    {
        let _ = context;
        k::RtlUnwind(frame, 0, record, 0);
        ptr::guarded_caught32(frame, code)
    }
    #[cfg(not(target_arch = "x86"))]
    {
        k::RtlUnwindEx(frame, ptr::caught_landing(), record, u64::from(code), context, 0);
        disp::CONTINUE_SEARCH
    }
}

// ------------------------------------------------------------ the pump hook

static PUMP_CB: AtomicU64 = AtomicU64::new(0);
static PUMP_EVENT: AtomicU64 = AtomicU64::new(0);

/// `HANDLE minwine_com_set_pump(void (*pump)(void))`: minwine's private
/// hook (D320) through which Task 23 gives STAs a message pump. An STA's
/// waits call `pump` each time they wake and wake when the returned event
/// is signalled. NULL removes the pump.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_com_set_pump(cb: Ptr) -> u64 {
    let cb = nt_types::wide(cb);
    let mut e = PUMP_EVENT.load(Ordering::Acquire);
    if e == 0 {
        e = k::CreateEventW(0, 0, 0, 0);
        PUMP_EVENT.store(e, Ordering::Release);
    }
    PUMP_CB.store(cb, Ordering::Release);
    e
}

// ------------------------------------------------------------ the message pump

/// What an STA's waits use of user32 (M9 Task 23): its
/// MsgWaitForMultipleObjectsEx, PeekMessageW and GetQueueStatus. A thread
/// can only have a message queue once user32 is in the process, so it is
/// looked up (not loaded) when a wait needs it.
#[derive(Clone, Copy)]
struct Ui {
    msg_wait: u64,
    peek: u64,
    status: u64,
    dispatch: u64,
    quit: u64,
}

static UI_MSG_WAIT: AtomicU64 = AtomicU64::new(0);
static UI_PEEK: AtomicU64 = AtomicU64::new(0);
static UI_STATUS: AtomicU64 = AtomicU64::new(0);
static UI_DISPATCH: AtomicU64 = AtomicU64::new(0);
static UI_QUIT: AtomicU64 = AtomicU64::new(0);

const QS_SENDMESSAGE: u32 = 0x40;
const QS_ALLINPUT: u32 = 0x1CFF;
const MWMO_ALERTABLE: u32 = 2;
const MWMO_INPUTAVAILABLE: u32 = 4;
/// PM_NOREMOVE | PM_QS_SENDMESSAGE: serve sent messages, take nothing.
const PM_QS_SENDMESSAGE: u32 = QS_SENDMESSAGE << 16;

fn ui() -> Option<Ui> {
    let p = UI_PEEK.load(Ordering::Acquire);
    if p != 0 {
        return Some(Ui {
            msg_wait: UI_MSG_WAIT.load(Ordering::Acquire),
            peek: p,
            status: UI_STATUS.load(Ordering::Acquire),
            dispatch: UI_DISPATCH.load(Ordering::Acquire),
            quit: UI_QUIT.load(Ordering::Acquire),
        });
    }
    let name: [u16; 11] = [117, 115, 101, 114, 51, 50, 46, 100, 108, 108, 0]; // "user32.dll"
    let mut name = name;
    let m = k::GetModuleHandleW(ptr::addr_of(&mut name));
    if m == 0 {
        return None;
    }
    let get = |n: &[u8]| {
        let mut b = [0u8; 32];
        b[..n.len()].copy_from_slice(n);
        k::GetProcAddress(m, ptr::addr_of(&mut b))
    };
    let u = Ui {
        msg_wait: get(b"MsgWaitForMultipleObjectsEx"),
        peek: get(b"PeekMessageW"),
        status: get(b"GetQueueStatus"),
        dispatch: get(b"DispatchMessageW"),
        quit: get(b"PostQuitMessage"),
    };
    if u.msg_wait == 0 || u.peek == 0 || u.status == 0 || u.dispatch == 0 || u.quit == 0 {
        return None;
    }
    UI_MSG_WAIT.store(u.msg_wait, Ordering::Release);
    UI_STATUS.store(u.status, Ordering::Release);
    UI_DISPATCH.store(u.dispatch, Ordering::Release);
    UI_QUIT.store(u.quit, Ordering::Release);
    UI_PEEK.store(u.peek, Ordering::Release);
    Some(u)
}

/// Serve the sent messages queued for the calling thread (an STA's pump:
/// run r2, com-sta-sent; posted messages stay, com-sta-thread-message).
fn serve_sent() {
    if let Some(u) = ui() {
        let mut msg = Msg::default();
        ptr::call5(u.peek, ptr::addr_of(&mut msg), 0, 0, 0, u64::from(PM_QS_SENDMESSAGE));
    }
}

/// COWAIT_DISPATCH_CALLS | COWAIT_DISPATCH_WINDOW_MESSAGES: new input woke
/// the wait; dispatch every queued message (a WM_QUIT is put back for the
/// thread's own loop, as Windows' modal loops do).
fn dispatch_all(u: Ui) {
    let mut msg = Msg::default();
    while ptr::call5(u.peek, ptr::addr_of(&mut msg), 0, 0, 0, 1) != 0 {
        if msg.message == 0x12 {
            ptr::call1(u.quit, nt_types::wide(msg.w_param));
            break;
        }
        ptr::call1(u.dispatch, ptr::addr_of(&mut msg));
    }
}

// ------------------------------------------------------------ CoWait

const WAIT_ABANDONED_0: u32 = 0x80;

/// An STA's wait: serve calls and the pump until a handle signals or the
/// time runs out (run r5's STA rules).
fn sta_wait(a: usize, flags: u32, ms: u32, count: u32, handles: u64, index: u64) -> u32 {
    let all = flags & cw::COWAIT_WAITALL != 0;
    let alertable = u32::from(flags & cw::COWAIT_ALERTABLE != 0);
    let start = k::GetTickCount64();
    // `HANDLE`s: 4 bytes each in a 32-bit process.
    let mut list = [0 as SPtr; 64];
    let handles = GuestPtr::<SPtr>::new(handles);
    for (i, slot) in list.iter_mut().take(count as usize).enumerate() {
        *slot = handles.add(i).read();
    }
    let queue = EVENT[a].load(Ordering::Acquire);
    let pump = if PUMP_CB.load(Ordering::Acquire) != 0 { PUMP_EVENT.load(Ordering::Acquire) } else { 0 };
    loop {
        drain();
        let elapsed = k::GetTickCount64() - start;
        let left = if ms == u32::MAX { u32::MAX } else { (u64::from(ms).saturating_sub(elapsed)) as u32 };
        // With room for the queue's (and the pump's) event, wait on all of
        // them at once; otherwise in slices, serving between them.
        let mut n = count;
        let sliced = all || count as usize + 2 > 63;
        if !sliced {
            list[n as usize] = nt_types::narrow(queue);
            n += 1;
            if pump != 0 {
                list[n as usize] = nt_types::narrow(pump);
                n += 1;
            }
        }
        let slice = if sliced { left.min(10) } else { left };
        let pump = if sliced { None } else { ui() };
        let r = match pump {
            // The queue is the wait's last slot: sent messages wake it and
            // are served; with COWAIT_INPUTAVAILABLE any input does.
            Some(u) => {
                let input = flags & cw::COWAIT_INPUTAVAILABLE != 0;
                // With COWAIT_DISPATCH_WINDOW_MESSAGES (which needs
                // COWAIT_DISPATCH_CALLS) new input of any kind wakes the
                // wait, which then dispatches what is queued; input already
                // seen when it started does not (D333).
                let pump_all = flags & cw::COWAIT_DISPATCH_WINDOW_MESSAGES != 0;
                let mask = if input || pump_all { QS_ALLINPUT } else { QS_SENDMESSAGE };
                let mwmo =
                    if alertable != 0 { MWMO_ALERTABLE } else { 0 } | if input { MWMO_INPUTAVAILABLE } else { 0 };
                let r = ptr::call5(
                    u.msg_wait,
                    u64::from(n),
                    ptr::addr_of(&mut list),
                    u64::from(slice),
                    u64::from(mask),
                    u64::from(mwmo),
                ) as u32;
                if r == n {
                    serve_sent();
                    if pump_all {
                        dispatch_all(u);
                    }
                    // Input other than sent messages ends the wait
                    // (Microsoft's documented COWAIT_INPUTAVAILABLE; native
                    // Windows did not return in run r2, D333).
                    if input && (ptr::call1(u.status, u64::from(QS_ALLINPUT & !QS_SENDMESSAGE)) >> 16) != 0 {
                        write_u32(index, count);
                        return hr::S_OK;
                    }
                    continue;
                }
                r
            }
            None => k::WaitForMultipleObjectsEx(n, ptr::addr_of(&mut list), u32::from(all), slice, alertable),
        };
        match r {
            _ if r < count || (WAIT_ABANDONED_0..WAIT_ABANDONED_0 + count).contains(&r) => {
                write_u32(index, r);
                return hr::S_OK;
            }
            cw::WAIT_IO_COMPLETION => {
                write_u32(index, r);
                return hr::S_OK;
            }
            cw::WAIT_FAILED => {
                // Windows waits out the time and reports a timeout (run r5).
                if left != u32::MAX {
                    k::Sleep(left);
                } else {
                    k::Sleep(u32::MAX);
                }
                return hr::RPC_S_CALLPENDING;
            }
            cw::WAIT_TIMEOUT if left == 0 || (!sliced && slice == left) => return hr::RPC_S_CALLPENDING,
            _ => {
                if ms != u32::MAX && k::GetTickCount64() - start >= u64::from(ms) {
                    return hr::RPC_S_CALLPENDING;
                }
            }
        }
    }
}

fn wait_common(flags: u32, ms: u32, count: u32, handles: u64, index: u64) -> u32 {
    if let Some(a) = apt::own().filter(|&a| apt::is_sta(a)) {
        if count > 64 {
            // More than a wait can take: Windows' STA wait times out (run r5).
            if ms != u32::MAX {
                k::Sleep(ms);
            }
            return hr::RPC_S_CALLPENDING;
        }
        return sta_wait(a, flags, ms, count, handles, index);
    }
    // `HANDLE`s: 4 bytes each in a 32-bit process.
    let mut list = [0 as SPtr; 64];
    let n = (count as usize).min(64);
    let handles = GuestPtr::<SPtr>::new(handles);
    for (i, slot) in list.iter_mut().take(n).enumerate() {
        *slot = handles.add(i).read();
    }
    let r = if count > 64 {
        k::SetLastError(87);
        cw::WAIT_FAILED
    } else {
        k::WaitForMultipleObjectsEx(
            count,
            ptr::addr_of(&mut list),
            u32::from(flags & cw::COWAIT_WAITALL != 0),
            ms,
            u32::from(flags & cw::COWAIT_ALERTABLE != 0),
        )
    };
    let (h, i) = cw::outside_sta(r, k::GetLastError());
    write_u32(index, i);
    h
}

/// `HRESULT CoWaitForMultipleHandles(DWORD dwFlags, DWORD dwTimeout, ULONG cHandles,
/// LPHANDLE pHandles, LPDWORD lpdwindex)`
#[unsafe(no_mangle)]
pub extern "system" fn CoWaitForMultipleHandles(flags: u32, ms: u32, count: u32, handles: Ptr, index: Ptr) -> u32 {
    let handles = nt_types::wide(handles);
    let index = nt_types::wide(index);
    match cw::check_handles(flags, count, handles == 0, index == 0) {
        Check::NoIndex => hr::E_INVALIDARG,
        Check::Untouched(h) => h,
        Check::Fail(h) => {
            write_u32(index, 0);
            h
        }
        Check::Wait(f) => wait_common(f, ms, count, handles, index),
    }
}

/// `HRESULT CoWaitForMultipleObjects(DWORD dwFlags, DWORD dwTimeout, ULONG cHandles,
/// const HANDLE *pHandles, LPDWORD lpdwindex)`: the index is set to 0 first
/// (a NULL one faults, run r5).
#[unsafe(no_mangle)]
pub extern "system" fn CoWaitForMultipleObjects(flags: u32, ms: u32, count: u32, handles: Ptr, index: Ptr) -> u32 {
    let handles = nt_types::wide(handles);
    let index = nt_types::wide(index);
    write_u32(index, 0);
    match cw::check_objects(flags, count) {
        Check::NoIndex => hr::E_INVALIDARG,
        Check::Fail(h) | Check::Untouched(h) => h,
        Check::Wait(f) => {
            if handles == 0 {
                return hr::E_INVALIDARG;
            }
            wait_common(f, ms, count, handles, index)
        }
    }
}
