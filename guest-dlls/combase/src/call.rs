//! Cross-apartment calls and waits (D320, D1481): what a call asks, its way to
//! an STA's queue or to an MTA worker, the wait for its answer,
//! `CoWaitForMultipleHandles`/`Objects`, the pump hook for Task 23.

use com::hr;
use com::wait::{self as cw, Check};
use guest_common::atomic::Atomic;
use guest_common::class;
use guest_common::com::{Com, ComCallData, ContextCall, Guid, IUnknown};
use guest_common::field;
use guest_common::hwnd::Hwnd;
use guest_common::message::LResult;
use guest_common::object::{Class, Implements, Shared, check, create};
use guest_common::sync::SpinLock;
use nt_types::Ptr;
use nt_types::abi::{ExceptionRecord, Msg, disposition as disp};

use crate::activate::{self, Server};
use crate::apt::{self, Apt, Work};
use crate::base::{self, ts};
use crate::context::{self, Refusal};
use crate::handle::{Event, Handle, export, handles};
use crate::imports::{self as k, ProcessHeap, RwLock};
use crate::marshal::Crossing;
use crate::ptr::{self, FnPtr, GuestFn, GuestPtr};
use crate::stub::{Method, Stub};

// ------------------------------------------------------------ calls

/// What a call asks of an apartment.
#[derive(Debug)]
pub enum Ask {
    /// An object of a class, or for `factory` its class object.
    Activate { class: Guid, server: Server, factory: bool },
    /// `IContextCallback`: the program's function.
    Callback { f: GuestFn<ContextCall>, data: GuestPtr<ComCallData> },
    /// A method of the object behind a stub.
    Method { stub: Shared<Stub>, method: Method },
}

/// The answer to a call that succeeded.
#[derive(Debug, Default)]
pub struct Reply {
    pub hr: u32,
    /// The object that the call made, on its way to the caller.
    pub object: Option<Crossing>,
}

impl From<u32> for Reply {
    fn from(hr: u32) -> Reply {
        Reply { hr, object: None }
    }
}

impl From<Crossing> for Reply {
    fn from(object: Crossing) -> Reply {
        Reply { hr: hr::S_OK, object: Some(object) }
    }
}

/// What became of a call.
#[derive(Debug)]
enum Outcome {
    Answered(Result<Reply, u32>),
    /// A message filter did not let it in.
    Refused(Refusal),
}

/// A call from one apartment to another. The caller waits for its outcome; the
/// thread that serves it has a reference of its own, so neither depends on the
/// other's being done with it.
#[derive(Debug)]
pub struct Call {
    pub ask: Ask,
    /// The calling thread if it is an STA's, else 0.
    pub caller: u32,
    /// The caller's logical thread.
    pub logical: Guid,
    outcome: SpinLock<Option<Outcome>>,
    /// Set when there is an outcome. A caller that saw it without waiting leaves
    /// the signal behind, for a wait that finds nothing and waits again.
    done: Event,
}

class! { Call in ProcessHeap { IUnknown } }

/// Which apartment a call goes to.
#[derive(Clone, Copy, Debug)]
pub enum To {
    Apartment(Apt),
    /// The multithreaded apartment, which begins if there is none.
    Mta,
}

impl Call {
    fn end_with(&self, outcome: Outcome) {
        // There was none: nothing drops with the lock held.
        self.outcome.with(|o| *o = Some(outcome));
        self.done.set();
    }

    /// It cannot be served.
    pub fn fail(&self, why: u32) {
        self.end_with(Outcome::Answered(Err(why)));
    }

    /// Serve it on this thread, its target apartment's.
    pub fn run(&self) {
        let outcome = match context::refusal(self) {
            Some(refusal) => Outcome::Refused(refusal),
            None => {
                let _outside = context::enter(self.caller, self.logical);
                Outcome::Answered(self.ask.serve())
            }
        };
        self.end_with(outcome);
    }

    /// Wait for the outcome, serving incoming calls when the caller is an STA
    /// (D320).
    fn wait(&self) -> Outcome {
        loop {
            if let Some(outcome) = self.outcome.with(Option::take) {
                return outcome;
            }
            let Some(a) = apt::own_sta() else {
                self.done.wait(INFINITE);
                continue;
            };
            drain();
            // What ran here may have left the apartment.
            let mut wakes = [self.done.handle(), apt::wake_of(a).unwrap_or(self.done.handle())];
            let wakes = GuestPtr::of(&mut wakes).cast::<Handle>();
            // Sent messages are served while the STA waits (Task 23).
            match ui() {
                Some(ui) => ui.wait.call((2, wakes, INFINITE, QS_SENDMESSAGE, 0)),
                None => k::WaitForMultipleObjectsEx(2, wakes, 0, INFINITE, 0),
            };
        }
    }
}

impl Ask {
    fn serve(&self) -> Result<Reply, u32> {
        match self {
            Ask::Activate { class, server, factory } => activate::serve(class, server, *factory).map(Reply::from),
            Ask::Callback { f, data } => called(|| f.call((*data,))).map(Reply::from),
            Ask::Method { stub, method } => stub.serve(method),
        }
    }
}

/// The `HRESULT` of `f`, a call of the program's: an exception that leaves it is
/// `RPC_E_SERVERFAULT` (run r3).
pub fn called(f: impl FnOnce() -> u32) -> Result<u32, u32> {
    check(ptr::guarded(f).unwrap_or(hr::RPC_E_SERVERFAULT))
}

/// A thread's function; it takes the reference over that it is given.
pub type Start = extern "system" fn(GuestPtr<IUnknown>) -> u32;

/// Start a thread that runs `main` with `given`; false without memory.
pub fn start(main: Start, given: Com<IUnknown>) -> bool {
    let given = given.into_raw();
    let thread = k::CreateThread(GuestPtr::null(), 0, main, given, 0, GuestPtr::null());
    if thread.is_null() {
        drop(Com::from_raw(given));
        return false;
    }
    k::CloseHandle(thread);
    true
}

/// What [`start`] gave the thread that calls this.
pub fn started_with<T: Class + Implements<IUnknown>>(given: GuestPtr<IUnknown>) -> Option<Shared<T>> {
    let given = Com::from_raw(given)?;
    Shared::of_ptr(given.ptr())
}

extern "system" fn mta_worker(call: GuestPtr<IUnknown>) -> u32 {
    let user = apt::begin_worker();
    if let Some(call) = started_with::<Call>(call) {
        call.run();
    }
    apt::CoUninitialize();
    drop(user);
    0
}

/// Send `call` to an STA's queue, or to an MTA worker thread.
fn post(to: To, call: &Shared<Call>) -> Result<(), u32> {
    match to {
        // What comes back is only this reference.
        To::Apartment(a) if a.is_sta() => apt::give(a, Work::Call(call.clone())).map_err(|(why, _call)| why),
        To::Apartment(a) => apt::start_worker(Some(a), mta_worker, call.clone().into_com()),
        To::Mta => apt::start_worker(None, mta_worker, call.clone().into_com()),
    }
}

/// Call another apartment and wait for its answer. A call that a message filter
/// of the apartment does not let in is made again as long as the caller's own
/// filter says so.
pub fn make(to: To, ask: Ask) -> Result<Reply, u32> {
    let call = create(Call {
        ask,
        caller: if apt::own_sta().is_some() { k::GetCurrentThreadId() } else { 0 },
        logical: context::logical_id(),
        outcome: SpinLock::new(None),
        done: Event::new().ok_or(hr::E_OUTOFMEMORY)?,
    })?;
    let started = k::GetTickCount64();
    loop {
        post(to, &call)?;
        let outcome = {
            let _waiting = Waiting::begin();
            call.wait()
        };
        let refusal = match outcome {
            Outcome::Answered(answer) => return answer,
            Outcome::Refused(refusal) => refusal,
        };
        let Some(pause) = context::retry(to, &refusal, started) else { return Err(refusal.hr) };
        let until = k::GetTickCount64() + u64::from(pause);
        while let Some(left) = until.checked_sub(k::GetTickCount64()).filter(|n| *n != 0) {
            serve(left as u32);
        }
    }
}

/// The thread waits for the answer to a call of its own.
#[must_use = "the wait is over when it drops"]
struct Waiting(());

impl Waiting {
    fn begin() -> Waiting {
        base::ts_set(ts::waiting, base::ts_get(ts::waiting) + 1);
        Waiting(())
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        base::ts_set(ts::waiting, base::ts_get(ts::waiting) - 1);
    }
}

/// Do all the work that the calling thread's STA was given; then the pump hook.
pub fn drain() {
    let Some(a) = apt::own_sta() else { return };
    while let Some(work) = apt::next_work(a) {
        match work {
            Work::Call(call) => call.run(),
            Work::Release(object) => drop(object),
        }
    }
    if let Some(pump) = PUMP.load().get() {
        pump.call(());
    }
    serve_sent();
}

/// An STA host's loop step: serve calls for up to `ms`.
pub fn serve(ms: u32) {
    drain();
    match apt::own_sta().and_then(apt::wake_of) {
        Some(wake) => {
            k::WaitForSingleObject(wake, ms);
        }
        None => k::Sleep(ms.min(1000)),
    }
}

// ------------------------------------------------------------ the guarded caller

/// The handler of `minwine_com_call`'s frame (ptr.rs): any exception
/// leaving the called method is caught, its frames unwound, and the call
/// returns the exception code (D320: `RPC_E_SERVERFAULT` to the caller).
#[cfg_attr(not(windows), allow(dead_code))] // named by ptr.rs's assembly, Windows-only
pub(crate) extern "system" fn guard_handler(record: Ptr, frame: Ptr, context: Ptr, _dc: Ptr) -> u32 {
    let (record, frame) = (GuestPtr::<ExceptionRecord>::new(nt_types::wide(record)), nt_types::wide(frame));
    if field!(record, ExceptionRecord.exception_flags).read() & ExceptionRecord::UNWIND != 0 {
        return disp::CONTINUE_SEARCH;
    }
    let code = field!(record, ExceptionRecord.exception_code).read();
    #[cfg(target_arch = "x86")]
    {
        let _ = context;
        k::RtlUnwind(frame, 0, record, 0);
        ptr::guarded_caught32(frame, code)
    }
    #[cfg(not(target_arch = "x86"))]
    {
        k::RtlUnwindEx(frame, ptr::caught_landing(), record, u64::from(code), nt_types::wide(context), 0);
        disp::CONTINUE_SEARCH
    }
}

// ------------------------------------------------------------ the pump hook

type Pump = extern "system" fn();

static PUMP: Atomic<FnPtr<Pump>> = Atomic::zero();
static PUMP_EVENT: Atomic<Handle> = Atomic::zero();

/// `HANDLE minwine_com_set_pump(void (*pump)(void))`: minwine's private
/// hook (D320) through which Task 23 gives STAs a message pump. An STA's
/// waits call `pump` each time they wake and wake when the returned event
/// is signalled. NULL removes the pump.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_com_set_pump(pump: FnPtr<Pump>) -> Handle {
    if PUMP_EVENT.load().is_null()
        && let Some(new) = Event::new()
        // The first of several threads makes it, for the process.
        && PUMP_EVENT.compare_exchange(Handle::NULL, new.handle()).is_ok()
    {
        let _kept = new.into_raw();
    }
    PUMP.store(pump);
    PUMP_EVENT.load()
}

// ------------------------------------------------------------ the message pump

/// What an STA's waits use of user32 (M9 Task 23). A thread can only have a
/// message queue once user32 is in the process, so it is looked up (not loaded)
/// when a wait needs it.
#[derive(Clone, Copy, Debug)]
struct Ui {
    /// `MsgWaitForMultipleObjectsEx`.
    wait: GuestFn<extern "system" fn(u32, GuestPtr<Handle>, u32, u32, u32) -> u32>,
    /// `PeekMessageW`.
    peek: GuestFn<extern "system" fn(GuestPtr<Msg>, Hwnd, u32, u32, u32) -> i32>,
    /// `GetQueueStatus`.
    status: GuestFn<extern "system" fn(u32) -> u32>,
    /// `DispatchMessageW`.
    dispatch: GuestFn<extern "system" fn(GuestPtr<Msg>) -> LResult>,
    /// `PostQuitMessage`.
    quit: GuestFn<extern "system" fn(i32)>,
}

const INFINITE: u32 = u32::MAX;
const QS_SENDMESSAGE: u32 = 0x40;
const QS_ALLINPUT: u32 = 0x1CFF;
const MWMO_ALERTABLE: u32 = 2;
const MWMO_INPUTAVAILABLE: u32 = 4;
const PM_REMOVE: u32 = 1;
/// PM_NOREMOVE | PM_QS_SENDMESSAGE: serve sent messages, take nothing.
const PM_QS_SENDMESSAGE: u32 = QS_SENDMESSAGE << 16;
const WM_QUIT: u32 = 0x12;

fn ui() -> Option<Ui> {
    static UI: RwLock<Option<Ui>> = RwLock::new(None);
    let known = {
        let ui = UI.read();
        *ui
    };
    if known.is_some() {
        return known;
    }
    let mut name = [0u16; 11];
    name.iter_mut().zip("user32.dll".encode_utf16()).for_each(|(to, unit)| *to = unit);
    let user32 = k::GetModuleHandleW(GuestPtr::of(&mut name).cast());
    if user32.is_null() {
        return None;
    }
    let found = Ui {
        wait: export(user32, c"MsgWaitForMultipleObjectsEx")?,
        peek: export(user32, c"PeekMessageW")?,
        status: export(user32, c"GetQueueStatus")?,
        dispatch: export(user32, c"DispatchMessageW")?,
        quit: export(user32, c"PostQuitMessage")?,
    };
    let mut ui = UI.write();
    *ui = Some(found);
    Some(found)
}

impl Ui {
    fn take(&self, msg: &mut Msg, how: u32) -> bool {
        self.peek.call((GuestPtr::of(msg), Hwnd::NULL, 0, 0, how)) != 0
    }

    /// Serve the sent messages queued for the calling thread (an STA's pump:
    /// run r2, com-sta-sent; posted messages stay, com-sta-thread-message).
    fn serve_sent(&self) {
        self.take(&mut Msg::default(), PM_QS_SENDMESSAGE);
    }

    /// COWAIT_DISPATCH_CALLS | COWAIT_DISPATCH_WINDOW_MESSAGES: new input woke
    /// the wait; dispatch every queued message (a WM_QUIT is put back for the
    /// thread's own loop, as Windows' modal loops do).
    fn dispatch_all(&self) {
        let mut msg = Msg::default();
        while self.take(&mut msg, PM_REMOVE) {
            if msg.message == WM_QUIT {
                self.quit.call((msg.w_param as i32,));
                break;
            }
            self.dispatch.call((GuestPtr::of(&mut msg),));
        }
    }

    /// Whether there is input other than sent messages.
    fn has_input(&self) -> bool {
        self.status.call((QS_ALLINPUT & !QS_SENDMESSAGE,)) >> 16 != 0
    }
}

fn serve_sent() {
    if let Some(ui) = ui() {
        ui.serve_sent();
    }
}

// ------------------------------------------------------------ CoWait

const WAIT_ABANDONED_0: u32 = 0x80;
const MAXIMUM_WAIT_OBJECTS: usize = 64;

/// What a wait of the program's asks for.
struct Wait {
    /// `COWAIT_*`.
    flags: u32,
    ms: u32,
    count: u32,
    handles: GuestPtr<Handle>,
    index: GuestPtr<u32>,
}

impl Wait {
    fn has(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }

    /// What is left of its time, which began at tick `start`.
    fn left(&self, start: u64) -> u32 {
        if self.ms == INFINITE {
            return INFINITE;
        }
        u64::from(self.ms).saturating_sub(k::GetTickCount64() - start) as u32
    }

    fn run(&self) -> u32 {
        match apt::own_sta() {
            Some(a) => self.in_sta(a),
            None => self.outside_sta(),
        }
    }

    fn outside_sta(&self) -> u32 {
        let r = if self.count as usize > MAXIMUM_WAIT_OBJECTS {
            const ERROR_INVALID_PARAMETER: u32 = 87;
            k::SetLastError(ERROR_INVALID_PARAMETER);
            cw::WAIT_FAILED
        } else {
            let mut list = handles::<MAXIMUM_WAIT_OBJECTS>(self.handles, self.count as usize);
            let list = GuestPtr::of(&mut list).cast();
            let (all, alertable) = (self.has(cw::COWAIT_WAITALL), self.has(cw::COWAIT_ALERTABLE));
            k::WaitForMultipleObjectsEx(self.count, list, u32::from(all), self.ms, u32::from(alertable))
        };
        let (hr, index) = cw::outside_sta(r, k::GetLastError());
        self.index.write(index);
        hr
    }

    /// An STA's wait: serve calls and the pump until a handle signals or the
    /// time runs out (run r5's STA rules).
    fn in_sta(&self, a: Apt) -> u32 {
        let count = self.count as usize;
        if count > MAXIMUM_WAIT_OBJECTS {
            // More than a wait can take: Windows' STA wait times out (run r5).
            if self.ms != INFINITE {
                k::Sleep(self.ms);
            }
            return hr::RPC_S_CALLPENDING;
        }
        let start = k::GetTickCount64();
        let mut list = handles::<MAXIMUM_WAIT_OBJECTS>(self.handles, count);
        let input = self.has(cw::COWAIT_INPUTAVAILABLE);
        // With COWAIT_DISPATCH_WINDOW_MESSAGES (which needs
        // COWAIT_DISPATCH_CALLS) new input of any kind wakes the wait, which
        // then dispatches what is queued; input already seen when it started
        // does not (D333).
        let pump_all = self.has(cw::COWAIT_DISPATCH_WINDOW_MESSAGES);
        let alertable = self.has(cw::COWAIT_ALERTABLE);
        loop {
            drain();
            let left = self.left(start);
            // With room for the queue's (and the pump's) event, wait on all of
            // them at once; otherwise in slices, serving between them.
            let all = self.has(cw::COWAIT_WAITALL);
            let sliced = all || count + 2 > 63;
            let mut n = count;
            if !sliced {
                let pump = if PUMP.load().is_null() { None } else { Some(PUMP_EVENT.load()) };
                // What ran above may have left the apartment, and its event is
                // gone then.
                for event in [apt::wake_of(a), pump.filter(|p| !p.is_null())].into_iter().flatten() {
                    list[n] = event;
                    n += 1;
                }
            }
            let slice = if sliced { left.min(10) } else { left };
            let events = GuestPtr::of(&mut list).cast();
            let r = match if sliced { None } else { ui() } {
                // The queue is the wait's last slot: sent messages wake it and
                // are served; with COWAIT_INPUTAVAILABLE any input does.
                Some(ui) => {
                    let mask = if input || pump_all { QS_ALLINPUT } else { QS_SENDMESSAGE };
                    let how = if alertable { MWMO_ALERTABLE } else { 0 } | if input { MWMO_INPUTAVAILABLE } else { 0 };
                    let r = ui.wait.call((n as u32, events, slice, mask, how));
                    if r == n as u32 {
                        ui.serve_sent();
                        if pump_all {
                            ui.dispatch_all();
                        }
                        // Input other than sent messages ends the wait
                        // (Microsoft's documented COWAIT_INPUTAVAILABLE; native
                        // Windows did not return in run r2, D333).
                        if input && ui.has_input() {
                            self.index.write(self.count);
                            return hr::S_OK;
                        }
                        continue;
                    }
                    r
                }
                None => k::WaitForMultipleObjectsEx(n as u32, events, u32::from(all), slice, u32::from(alertable)),
            };
            match r {
                _ if r < self.count || (WAIT_ABANDONED_0..WAIT_ABANDONED_0 + self.count).contains(&r) => {
                    self.index.write(r);
                    return hr::S_OK;
                }
                cw::WAIT_IO_COMPLETION => {
                    self.index.write(r);
                    return hr::S_OK;
                }
                cw::WAIT_FAILED => {
                    // Windows waits out the time and reports a timeout (run r5).
                    k::Sleep(left);
                    return hr::RPC_S_CALLPENDING;
                }
                cw::WAIT_TIMEOUT if left == 0 || !sliced => return hr::RPC_S_CALLPENDING,
                _ if self.left(start) == 0 => return hr::RPC_S_CALLPENDING,
                _ => {}
            }
        }
    }
}

/// `HRESULT CoWaitForMultipleHandles(DWORD dwFlags, DWORD dwTimeout, ULONG cHandles,
/// LPHANDLE pHandles, LPDWORD lpdwindex)`
#[unsafe(no_mangle)]
pub extern "system" fn CoWaitForMultipleHandles(
    flags: u32,
    ms: u32,
    count: u32,
    handles: GuestPtr<Handle>,
    index: GuestPtr<u32>,
) -> u32 {
    match cw::check_handles(flags, count, handles.is_null(), index.is_null()) {
        Check::NoIndex => hr::E_INVALIDARG,
        Check::Untouched(h) => h,
        Check::Fail(h) => {
            index.write(0);
            h
        }
        Check::Wait(flags) => Wait { flags, ms, count, handles, index }.run(),
    }
}

/// `HRESULT CoWaitForMultipleObjects(DWORD dwFlags, DWORD dwTimeout, ULONG cHandles,
/// const HANDLE *pHandles, LPDWORD lpdwindex)`: the index is set to 0 first
/// (a NULL one faults, run r5).
#[unsafe(no_mangle)]
pub extern "system" fn CoWaitForMultipleObjects(
    flags: u32,
    ms: u32,
    count: u32,
    handles: GuestPtr<Handle>,
    index: GuestPtr<u32>,
) -> u32 {
    index.write(0);
    match cw::check_objects(flags, count) {
        Check::NoIndex => hr::E_INVALIDARG,
        Check::Fail(h) | Check::Untouched(h) => h,
        Check::Wait(_) if handles.is_null() => hr::E_INVALIDARG,
        Check::Wait(flags) => Wait { flags, ms, count, handles, index }.run(),
    }
}
