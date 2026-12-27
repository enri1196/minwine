//! IXAudio2 (with its IUnknown and IXAudio2Extension pointers, D554 item
//! 3), the engine's processing thread (D550 items 2 and 6) and the engine
//! callbacks' list.
//!
//! **The object** is a heap block, an [`Engine`]; its words are loaded and
//! stored atomically (several threads use it).
//!
//! **The thread.** XAudio2Create makes one thread per engine, XAudio2's
//! "audio processing thread". It initializes its own MTA, registers the
//! engine's callback context (operation 115 `THREAD_REGISTER`) for
//! [`crate::thunk`], then waits on its command event and, once a mastering
//! voice exists, the client's buffer event. A command (made by a program
//! thread, which waits for it; inline when the engine thread itself asks,
//! from a callback) creates or destroys the mastering voice's client,
//! starts or stops the engine, or ends the thread. A buffer event runs
//! `PASS` for as many whole quanta as the buffer has room for.
//!
//! **COM** (D557, D561): CreateMasteringVoice answers `CO_E_NOTINITIALIZED`
//! when its calling thread is in no apartment (native run r2), or only in
//! the implicit MTA while no program thread holds the MTA (r3) and no
//! engine has a mastering voice (r5, D563), after the flags, channels, rate
//! and a second voice and before the category.
//!
//! **Device loss** (D550 item 2, D561): when the client answers
//! `AUDCLNT_E_DEVICE_INVALIDATED` (its fixed endpoint went), the thread
//! calls each registered engine callback's OnCriticalError
//! (`XAUDIO2_E_DEVICE_INVALIDATED`) once, as from a callback, and runs no
//! pass while the mastering voice lasts; StartEngine then answers
//! `XAUDIO2_E_DEVICE_INVALIDATED` (to check). DestroyVoice and Release
//! work as before.
//!
//! **Calls from a callback** (D550 item 7, D554 item 9) are recognized by
//! the calling thread being the engine's while a pass is in progress:
//! RegisterForCallbacks and CreateMasteringVoice answer
//! `XAUDIO2_E_INVALID_CALL`; UnregisterForCallbacks takes the entry out at
//! once (the walk, which holds the list's lock on that same thread, skips it);
//! the mastering voice's DestroyVoice and the
//! engine's last Release are done by the thread after the pass.

use guest_common::com::{
    Guid, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator, IUnknown, IXAudio2EngineCallback, IXAudio2Extension,
    IXAudio2VoiceCallback, guid_at,
};
use guest_common::field;
use nt_types::Ptr;
use nt_types::abi::{EffectChain, PerformanceData, VoiceSends, WaveFormatEx, WaveFormatExtensible};
use nt_types::window::xaudio2::{self as sel, MasterAnswer};
use xaudio2::flags::{VIRTUAL_CLIENT_DETAIL, XAUDIO2_1024_QUANTUM, XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT};
use xaudio2::guid;
use xaudio2::hr::*;

use crate::Handle;
use crate::base::{self, answer, check, x, xh};
use crate::com::CoTaskBlock;
use crate::imports::{self as k, GuestMutex, HeapBlock};
use crate::ptr::GuestPtr;
use crate::voice::Voice;
use crate::{com, f, voice};

/// An engine: a zeroed 528-byte process-heap block whose address the
/// program holds as its IXAudio2 pointer, with its IUnknown pointer 8
/// bytes on and its IXAudio2Extension pointer 16 bytes on (D554 item
/// 3; the pointer differences stay, D688 rule 2). The runtime holds the
/// address as an opaque value it never dereferences (ENGINE_CREATE).
/// The program's threads and the engine thread use it at once, so it
/// is reached only through `GuestPtr` projections (D688 rule 1): a word is
/// loaded, stored or updated atomically, except those that are written once
/// before another thread has the object, and the callbacks, which their lock
/// protects. `RtlWaitOnAddress` waits on `ready` and `cmd_done`.
#[repr(C)]
pub struct Engine {
    /// The IXAudio2 vtable.
    pub vtbl_xaudio2: u64,
    /// The IUnknown vtable.
    pub vtbl_unknown: u64,
    /// The IXAudio2Extension vtable.
    pub vtbl_extension: u64,
    pub refs: u32,
    /// 0 while the thread starts, 1 ready, 2 failed (waited on).
    pub ready: u32,
    /// The operation 115 engine id.
    pub id: u32,
    /// XAudio2Create's `XAUDIO2_PROCESSOR`.
    pub processor: u32,
    /// XAudio2Create's flags.
    pub flags: u32,
    /// The engine thread's id.
    pub tid: u32,
    /// The engine thread.
    pub thread: Handle,
    /// The event that wakes the engine thread for a command.
    pub cmd_event: Handle,
    /// The client's buffer event.
    pub buf_event: Handle,
    /// The command's [`MasterRequest`], if it has one.
    pub cmd_request: GuestPtr<MasterRequest>,
    /// Held by the thread whose command it is until that is done, so there is
    /// one at a time. It guards no field: the engine thread, which does not
    /// take it, reads the command once `cmd_seq` changes.
    pub cmd_turn: GuestMutex<()>,
    /// The [`Command`]'s number, and what it answered.
    pub cmd: u32,
    pub cmd_result: u32,
    /// How many commands were given, and how many of them are done (waited
    /// on).
    pub cmd_seq: u32,
    pub cmd_done: u32,
    /// The mastering voice's audio client and render client.
    pub client: GuestPtr<IAudioClient>,
    pub render: GuestPtr<IAudioRenderClient>,
    /// The engine thread's device enumerator.
    pub enumerator: GuestPtr<IMMDeviceEnumerator>,
    /// The mastering voice's object (NULL: none).
    pub master: GuestPtr<Voice>,
    /// The client's buffer, in frames.
    pub capacity: u32,
    /// The engine's quantum, in frames.
    pub quantum: u32,
    pub running: u32,
    /// The client is started.
    pub started: u32,
    /// A pass is in progress on the engine thread.
    pub in_pass: u32,
    /// `QUIT_ASKED` or `QUIT_IN_CALLBACK`.
    pub quit: u32,
    /// The mastering voice's DestroyVoice, deferred from a callback.
    pub master_pending: u32,
    /// The mastering voice's endpoint went (D561): OnCriticalError was
    /// made and no pass runs until the voice is destroyed.
    pub lost: u32,
    /// The passes that found the endpoint buffer empty while running,
    /// and whether the buffer was filled since the client started
    /// (D558 item 8).
    pub glitches: u32,
    pub primed: u32,
    /// How many callbacks are registered. It changes under the callbacks'
    /// lock and is read without it.
    pub callback_count: u32,
    /// The registered engine callbacks, NULL for a free slot. The engine
    /// thread holds the lock while it calls them.
    pub callbacks: GuestMutex<[GuestPtr<IXAudio2EngineCallback>; MAX_CALLBACKS]>,
    /// Keeps the block's size (D1337).
    pub _pad: [u32; PAD],
}

const PAD: usize = if size_of::<Ptr>() == 4 { 44 } else { 4 };

/// The program can see the block's size and the distances between its three
/// interface pointers (D688 rules 2 and 3, D554 item 3).
const _: () = assert!(size_of::<Engine>() == 528);
const _: () = assert!(core::mem::offset_of!(Engine, vtbl_xaudio2) == 0);
const _: () = assert!(core::mem::offset_of!(Engine, vtbl_unknown) == 8);
const _: () = assert!(core::mem::offset_of!(Engine, vtbl_extension) == 16);

/// The most engine callbacks registered at once.
const MAX_CALLBACKS: usize = 32;

/// The engine whose IUnknown pointer is `this`.
fn of_unknown(this: GuestPtr<IUnknown>) -> GuestPtr<Engine> {
    GuestPtr::new(this.addr() - core::mem::offset_of!(Engine, vtbl_unknown) as u64)
}

/// The engine whose IXAudio2Extension pointer is `this`.
fn of_extension(this: GuestPtr<IXAudio2Extension>) -> GuestPtr<Engine> {
    GuestPtr::new(this.addr() - core::mem::offset_of!(Engine, vtbl_extension) as u64)
}

const QUIT_ASKED: u32 = 1;
const QUIT_IN_CALLBACK: u32 = 2;

/// `AUTOCONVERTPCM | SRC_DEFAULT_QUALITY | EVENTCALLBACK` (D550 item 2).
const STREAM_FLAGS: u32 = 0x8000_0000 | 0x0800_0000 | 0x0004_0000;
/// The client's buffer: four quanta (D554 item 10, `perf-latency-samples`).
const BUFFER_QUANTA: u64 = 4;
const AUDCLNT_SHAREMODE_SHARED: u32 = 0;
const AUDCLNT_BUFFERFLAGS_SILENT: u32 = 2;
const THREAD_PRIORITY_HIGHEST: i32 = 2;
/// How long a Release waits for the engine thread to end (ms).
const QUIT_WAIT_MS: u32 = 10_000;

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

static VT_XAUDIO2: AtomicU64 = AtomicU64::new(0);
static VT_UNKNOWN: AtomicU64 = AtomicU64::new(0);
static VT_EXTENSION: AtomicU64 = AtomicU64::new(0);

/// The process's engines with a mastering voice (D563).
static MASTERS: AtomicU32 = AtomicU32::new(0);

/// Does any engine of the process have a mastering voice? Windows' own
/// threads then hold the MTA, so a caller in the implicit MTA is accepted
/// (r5 `nocom internal-mta-only 0`, D563).
pub fn any_master() -> bool {
    MASTERS.load(Ordering::Acquire) != 0
}

/// Engine `e`'s mastering voice object (NULL: none), counted in [`MASTERS`].
/// Only one thread at a time sets an engine's (its own thread, or the
/// releasing thread once that one ended).
fn set_master(e: GuestPtr<Engine>, voice: GuestPtr<Voice>) {
    let old = field!(e, Engine.master).load();
    field!(e, Engine.master).store(voice);
    if old.is_null() && !voice.is_null() {
        MASTERS.fetch_add(1, Ordering::AcqRel);
    } else if !old.is_null() && voice.is_null() {
        MASTERS.fetch_sub(1, Ordering::AcqRel);
    }
}

/// The vtables, in `xaudio2.h`'s order (`xaudio2::slots`).
pub fn init() -> bool {
    let xa = base::vtable(&[
        f!(qi),
        f!(add_ref),
        f!(release),
        f!(register),
        f!(unregister),
        f!(create_source_voice),
        f!(create_submix_voice),
        f!(create_mastering_voice),
        f!(start_engine),
        f!(stop_engine),
        f!(commit_changes),
        f!(get_performance_data),
        f!(set_debug_configuration),
    ]);
    let unk = base::vtable(&[f!(unk_qi), f!(unk_add_ref), f!(unk_release)]);
    let ext =
        base::vtable(&[f!(ext_qi), f!(ext_add_ref), f!(ext_release), f!(get_processing_quantum), f!(get_processor)]);
    VT_XAUDIO2.store(xa, Ordering::Release);
    VT_UNKNOWN.store(unk, Ordering::Release);
    VT_EXTENSION.store(ext, Ordering::Release);
    xa != 0 && unk != 0 && ext != 0
}

/// Engine `e`'s id, as operation 115 takes it.
pub fn id(e: GuestPtr<Engine>) -> u64 {
    u64::from(field!(e, Engine.id).load())
}

/// Is the caller the engine's thread, inside a pass (so inside a callback)?
pub fn in_callback(e: GuestPtr<Engine>) -> bool {
    field!(e, Engine.in_pass).load() != 0 && on_thread(e)
}

fn on_thread(e: GuestPtr<Engine>) -> bool {
    field!(e, Engine.tid).load() == k::GetCurrentThreadId()
}

// ------------------------------------------------------------ creation

/// XAudio2Create and XAudio2CreateWithVersionInfo (D554 item 2).
pub fn create(out: GuestPtr<GuestPtr<Engine>>, flags: u32, processor: u32) -> u32 {
    if out.is_null() || xaudio2::voice::create_flags(flags).is_err() {
        return XAUDIO2_E_INVALID_CALL;
    }
    let Some(object) = HeapBlock::new_zeroed(size_of::<Engine>() as u64) else {
        return E_OUTOFMEMORY;
    };
    let e = GuestPtr::<Engine>::new(object.addr());
    field!(e, Engine.vtbl_xaudio2).write(VT_XAUDIO2.load(Ordering::Acquire));
    field!(e, Engine.vtbl_unknown).write(VT_UNKNOWN.load(Ordering::Acquire));
    field!(e, Engine.vtbl_extension).write(VT_EXTENSION.load(Ordering::Acquire));
    field!(e, Engine.cmd_turn).init();
    field!(e, Engine.callbacks).init();
    field!(e, Engine.refs).store(1);
    field!(e, Engine.processor).store(processor);
    field!(e, Engine.flags).store(flags);
    field!(e, Engine.running).store(1);
    let (h, eid) = x(sel::ENGINE_CREATE, &[u64::from(flags), u64::from(processor), e.addr()]);
    if h != S_OK {
        free(object);
        return h;
    }
    field!(e, Engine.id).store(eid);
    let cmd = Handle::from_wide(k::CreateEventW(0, 0, 0, 0));
    let buf = Handle::from_wide(k::CreateEventW(0, 0, 0, 0));
    field!(e, Engine.cmd_event).store(cmd);
    field!(e, Engine.buf_event).store(buf);
    let thread = if !cmd.is_null() && !buf.is_null() {
        Handle::from_wide(k::CreateThread(0, 0, f!(engine_thread), e.addr(), 0, 0))
    } else {
        Handle::NULL
    };
    if thread.is_null() {
        base::log(&[b"xaudio2: the engine thread could not start; XAudio2Create failed"]);
        xh(sel::ENGINE_RELEASE, &[u64::from(eid)]);
        close(cmd);
        close(buf);
        free(object);
        return E_FAIL;
    }
    k::SetThreadPriority(thread, THREAD_PRIORITY_HIGHEST);
    field!(e, Engine.thread).store(thread);
    let ready = field!(e, Engine.ready);
    while ready.load() == 0 {
        wait_while(ready, 0, GuestPtr::null());
    }
    if ready.load() != 1 {
        // The thread released the engine and ended.
        k::WaitForSingleObject(thread, QUIT_WAIT_MS);
        close(thread);
        close(cmd);
        close(buf);
        free(object);
        return E_FAIL;
    }
    // The program's until its last `Release` (or the engine thread's, for a
    // release from inside a callback), which takes it back to [`free`] it.
    object.into_raw();
    out.write(e);
    S_OK
}

fn close(h: Handle) {
    if !h.is_null() {
        k::CloseHandle(h);
    }
}

/// Sleep while `word` holds `value`: until a wake, or `timeout` (NULL: none),
/// and at times for no reason.
fn wait_while(word: GuestPtr<u32>, mut value: u32, timeout: GuestPtr<i64>) {
    k::RtlWaitOnAddress(word, GuestPtr::of(&mut value), size_of::<u32>() as u64, timeout);
}

fn ready(e: GuestPtr<Engine>, v: u32) {
    field!(e, Engine.ready).store(v);
    k::RtlWakeAddressAll(field!(e, Engine.ready));
}

/// The engine's processing thread (see the module docs).
extern "system" fn engine_thread(e: GuestPtr<Engine>) -> u32 {
    field!(e, Engine.tid).store(k::GetCurrentThreadId());
    let enumerator = match com::init() {
        Ok(en) => en,
        Err(_) => {
            base::log(&[b"xaudio2: COM or mmdevapi is not available to the engine thread; XAudio2Create failed"]);
            xh(sel::ENGINE_RELEASE, &[id(e)]);
            ready(e, 2);
            return 0;
        }
    };
    field!(e, Engine.enumerator).store(enumerator);
    let thunk = f!(crate::thunk::thunk);
    let mut module: Ptr = 0;
    // GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | UNCHANGED_REFCOUNT: the
    // context's registration pins the DLL itself (D232).
    k::GetModuleHandleExW(0x4 | 0x2, thunk, GuestPtr::of(&mut module));
    if xh(sel::THREAD_REGISTER, &[id(e), thunk, nt_types::wide(module)]) != S_OK {
        base::log(&[b"xaudio2: the engine thread's callback context was refused; XAudio2Create failed"]);
        xh(sel::ENGINE_RELEASE, &[id(e)]);
        com::uninit(enumerator);
        ready(e, 2);
        return 0;
    }
    ready(e, 1);
    loop {
        let mut events = [field!(e, Engine.cmd_event).load(), field!(e, Engine.buf_event).load()];
        // A lost client's event is not waited on (it may never or always
        // be set).
        let playing = !field!(e, Engine.client).load().is_null() && field!(e, Engine.lost).load() == 0;
        let n = if playing { 2 } else { 1 };
        k::WaitForMultipleObjects(n, GuestPtr::of(&mut events).cast(), 0, u32::MAX);
        let seq = field!(e, Engine.cmd_seq).load();
        if seq != field!(e, Engine.cmd_done).load() {
            let answer = Command::given_to(e).map_or(E_FAIL, |c| c.perform(e));
            field!(e, Engine.cmd_result).store(answer);
            field!(e, Engine.cmd_done).store(seq);
            k::RtlWakeAddressAll(field!(e, Engine.cmd_done));
        }
        if field!(e, Engine.quit).load() == 0
            && field!(e, Engine.started).load() != 0
            && field!(e, Engine.lost).load() == 0
        {
            fill(e);
        }
        after_pass(e);
        if field!(e, Engine.quit).load() != 0 {
            break;
        }
    }
    end(e);
    com::uninit(enumerator);
    if field!(e, Engine.quit).load() == QUIT_IN_CALLBACK {
        // Released from inside a callback: nobody waits for the thread.
        close(field!(e, Engine.thread).load());
        close_and_free(e);
    }
    0
}

/// The engine ends: the client (its stream drains, D531), the mastering
/// voice's object, then FAudio, outside any pass (D550 item 9).
fn end(e: GuestPtr<Engine>) {
    release_client(e);
    voice::free(field!(e, Engine.master).load());
    set_master(e, GuestPtr::null());
    xh(sel::ENGINE_RELEASE, &[id(e)]);
}

/// The ended engine's events, then its object, which [`create`] made.
fn close_and_free(e: GuestPtr<Engine>) {
    close(field!(e, Engine.cmd_event).load());
    close(field!(e, Engine.buf_event).load());
    if let Some(object) = HeapBlock::from_raw(e.addr()) {
        free(object);
    }
}

/// Free the engine `object`, which nothing uses any more.
fn free(object: HeapBlock) {
    let e = GuestPtr::<Engine>::new(object.addr());
    field!(e, Engine.cmd_turn).delete();
    field!(e, Engine.callbacks).delete();
}

// ------------------------------------------------------------ commands

/// What a thread of the program asks the engine's thread to do.
#[derive(Clone, Copy)]
enum Command {
    CreateMaster(GuestPtr<MasterRequest>),
    DestroyMaster,
    Start,
    Stop,
    Quit,
}

const CREATE_MASTER: u32 = 1;
const DESTROY_MASTER: u32 = 2;
const START: u32 = 3;
const STOP: u32 = 4;
const QUIT: u32 = 5;

impl Command {
    /// Put it where the engine thread finds it.
    fn give_to(self, e: GuestPtr<Engine>) {
        let (cmd, request) = match self {
            Command::CreateMaster(request) => (CREATE_MASTER, request),
            Command::DestroyMaster => (DESTROY_MASTER, GuestPtr::null()),
            Command::Start => (START, GuestPtr::null()),
            Command::Stop => (STOP, GuestPtr::null()),
            Command::Quit => (QUIT, GuestPtr::null()),
        };
        field!(e, Engine.cmd).store(cmd);
        field!(e, Engine.cmd_request).store(request);
    }

    /// The one that [`give_to`](Self::give_to) put there.
    fn given_to(e: GuestPtr<Engine>) -> Option<Command> {
        Some(match field!(e, Engine.cmd).load() {
            CREATE_MASTER => Command::CreateMaster(field!(e, Engine.cmd_request).load()),
            DESTROY_MASTER => Command::DestroyMaster,
            START => Command::Start,
            STOP => Command::Stop,
            QUIT => Command::Quit,
            _ => return None,
        })
    }

    /// Do it, on the engine thread.
    fn perform(self, e: GuestPtr<Engine>) -> u32 {
        match self {
            Command::CreateMaster(request) => answer(|| create_master(e, request.read())),
            Command::DestroyMaster => {
                master_gone(e);
                S_OK
            }
            Command::Start => start(e),
            Command::Stop => {
                stop(e);
                S_OK
            }
            Command::Quit => {
                field!(e, Engine.quit).store(QUIT_ASKED);
                S_OK
            }
        }
    }
}

/// Have the engine's thread perform `command` and give its answer (inline on
/// that thread itself).
fn run(e: GuestPtr<Engine>, command: Command) -> u32 {
    if on_thread(e) {
        return command.perform(e);
    }
    let _turn = field!(e, Engine.cmd_turn).lock();
    command.give_to(e);
    let seq = field!(e, Engine.cmd_seq).load().wrapping_add(1);
    field!(e, Engine.cmd_seq).store(seq);
    k::SetEvent(field!(e, Engine.cmd_event).load());
    // A thread a callback ended (ExitThread inside a callback) runs no
    // command: wait in slices and give up when it is gone.
    let mut slice: i64 = -500_000;
    loop {
        let done = field!(e, Engine.cmd_done).load();
        if done == seq {
            return field!(e, Engine.cmd_result).load();
        }
        if thread_ended(e) {
            return E_FAIL;
        }
        wait_while(field!(e, Engine.cmd_done), done, GuestPtr::of(&mut slice));
    }
}

/// Has the engine thread ended?
fn thread_ended(e: GuestPtr<Engine>) -> bool {
    let thread = field!(e, Engine.thread).load();
    !thread.is_null() && k::WaitForSingleObject(thread, 0) == 0
}

// ------------------------------------------------------------ passes

/// Passes for as many whole quanta as the client's buffer has room for.
fn fill(e: GuestPtr<Engine>) {
    let (client, render) = (field!(e, Engine.client).load(), field!(e, Engine.render).load());
    let (capacity, quantum) = (field!(e, Engine.capacity).load(), field!(e, Engine.quantum).load());
    if client.is_null() || render.is_null() || quantum == 0 {
        return;
    }
    let mut padding = 0u32;
    let h = client.get_current_padding(GuestPtr::of(&mut padding));
    if h != S_OK {
        lost_if_invalidated(e, h);
        return;
    }
    if padding == 0 && field!(e, Engine.primed).load() != 0 {
        field!(e, Engine.glitches).fetch_add(1);
    }
    field!(e, Engine.primed).store(1);
    // One quantum per buffer and per PASS: a callback that stops or
    // releases the engine ends the passes at once (r1
    // `lifetime-cb-passes-after-release 0`).
    for _ in 0..capacity.saturating_sub(padding) / quantum {
        if field!(e, Engine.quit).load() != 0
            || field!(e, Engine.running).load() == 0
            || field!(e, Engine.master_pending).load() != 0
        {
            return;
        }
        let mut data = GuestPtr::<u8>::null();
        let h = render.get_buffer(quantum, GuestPtr::of(&mut data));
        if h != S_OK || data.is_null() {
            lost_if_invalidated(e, h);
            return;
        }
        field!(e, Engine.in_pass).store(1);
        let h = xh(sel::PASS, &[id(e), data.addr(), 1]);
        field!(e, Engine.in_pass).store(0);
        render.release_buffer(quantum, if failed(h) { AUDCLNT_BUFFERFLAGS_SILENT } else { 0 });
    }
}

/// The client answered `h`: on `AUDCLNT_E_DEVICE_INVALIDATED`, the
/// mastering voice's endpoint is gone (D561): OnCriticalError once on each
/// registered engine callback, made as from inside a pass (so a Release or
/// DestroyVoice there is deferred, D550 item 7), then no more passes.
fn lost_if_invalidated(e: GuestPtr<Engine>, h: u32) {
    if h != wasapi::hr::AUDCLNT_E_DEVICE_INVALIDATED || field!(e, Engine.lost).load() != 0 {
        return;
    }
    field!(e, Engine.lost).store(1);
    field!(e, Engine.in_pass).store(1);
    each_callback(e, |callback| callback.on_critical_error(XAUDIO2_E_DEVICE_INVALIDATED));
    field!(e, Engine.in_pass).store(0);
}

/// After a pass or a command: what a callback deferred, and the client
/// started exactly while the engine runs (D554 item 6).
fn after_pass(e: GuestPtr<Engine>) {
    if field!(e, Engine.master_pending).load() != 0 {
        field!(e, Engine.master_pending).store(0);
        master_gone(e);
    }
    let client = field!(e, Engine.client).load();
    let want = !client.is_null()
        && field!(e, Engine.running).load() != 0
        && field!(e, Engine.quit).load() == 0
        && field!(e, Engine.lost).load() == 0;
    let started = field!(e, Engine.started).load() != 0;
    if want && !started {
        field!(e, Engine.started).store(1);
        fill(e);
        client.start();
    } else if !want && started {
        field!(e, Engine.started).store(0);
        field!(e, Engine.primed).store(0);
        if !client.is_null() {
            client.stop();
        }
    }
}

fn release_client(e: GuestPtr<Engine>) {
    let client = field!(e, Engine.client).load();
    if !client.is_null() && field!(e, Engine.started).load() != 0 {
        client.stop();
    }
    field!(e, Engine.started).store(0);
    field!(e, Engine.render).load().release();
    client.release();
    field!(e, Engine.render).store(GuestPtr::null());
    field!(e, Engine.client).store(GuestPtr::null());
}

// ------------------------------------------------------------ the mastering voice

/// CreateMasteringVoice's request, on the calling thread's stack while
/// the engine thread runs [`create_master`] (the caller waits).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MasterRequest {
    /// The endpoint's ID (NULL: the default one).
    pub device: GuestPtr<u16>,
    /// The program's, which gets the voice.
    pub out: GuestPtr<GuestPtr<Voice>>,
    pub flags: u32,
    /// 0: the endpoint's.
    pub channels: u32,
    /// 0: the endpoint's.
    pub rate: u32,
}

/// On the engine thread: the client, the FAudio voice, the client's
/// format and buffer, the voice's object.
fn create_master(e: GuestPtr<Engine>, request: MasterRequest) -> Result<(), u32> {
    if !field!(e, Engine.master).load().is_null() {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    let enumerator = field!(e, Engine.enumerator).load();
    let follows = request.device.is_null() && request.flags & XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT == 0;
    let client = if !request.device.is_null() {
        com::activate_fixed(enumerator, request.device)
    } else if follows {
        com::activate_following()
    } else {
        com::activate_default(enumerator)
    }?;
    let (channels, rate) = mix_format(client).inspect_err(|_| client.release())?;
    let channels = if request.channels == 0 { channels } else { request.channels };
    let rate = if request.rate == 0 { rate } else { request.rate };
    let details = if follows { u64::from(VIRTUAL_CLIENT_DETAIL) } else { 0 };
    let mut created = MasterAnswer::default();
    let (h, vid) = x(
        sel::MASTER_CREATE,
        &[id(e), u64::from(channels), u64::from(rate), details, GuestPtr::of(&mut created).addr()],
    );
    check(h).inspect_err(|_| client.release())?;
    let made =
        open(e, client, channels, rate, created.quantum).and_then(|(render, capacity)| {
            match voice::make_master(e, vid, channels, rate) {
                Some(voice) => Ok((render, capacity, voice)),
                None => {
                    render.release();
                    Err(E_OUTOFMEMORY)
                }
            }
        });
    let (render, capacity, voice) = made.inspect_err(|_| {
        client.release();
        xh(sel::VOICE_DESTROY, &[u64::from(vid)]);
    })?;
    field!(e, Engine.client).store(client);
    field!(e, Engine.render).store(render);
    field!(e, Engine.capacity).store(capacity);
    field!(e, Engine.quantum).store(created.quantum);
    set_master(e, voice);
    request.out.write(voice);
    after_pass(e);
    Ok(())
}

/// The channels and rate of `client`'s mix format.
fn mix_format(client: GuestPtr<IAudioClient>) -> Result<(u32, u32), u32> {
    let mut format = GuestPtr::<WaveFormatEx>::null();
    let h = client.get_mix_format(GuestPtr::of(&mut format));
    // The format is this call's to free.
    let _block = CoTaskBlock::from_raw(format.addr()).filter(|_| h == S_OK).ok_or(E_FAIL)?;
    Ok((u32::from(field!(format, WaveFormatEx.channels).read()), field!(format, WaveFormatEx.samples_per_sec).read()))
}

/// Set `client` up to play `channels` at `rate`, a buffer of
/// [`BUFFER_QUANTA`] quanta with the engine's event: its render client and
/// the buffer's frames.
fn open(
    e: GuestPtr<Engine>,
    client: GuestPtr<IAudioClient>,
    channels: u32,
    rate: u32,
    quantum: u32,
) -> Result<(GuestPtr<IAudioRenderClient>, u32), u32> {
    let mut format = float_format(channels as u16, rate);
    let duration = (BUFFER_QUANTA * u64::from(quantum) * 10_000_000).div_ceil(u64::from(rate.max(1))) as i64;
    check(client.initialize(
        AUDCLNT_SHAREMODE_SHARED,
        STREAM_FLAGS,
        duration,
        0,
        GuestPtr::of(&mut format).cast(),
        GuestPtr::null(),
    ))?;
    let mut capacity = 0u32;
    check(client.get_buffer_size(GuestPtr::of(&mut capacity)))?;
    check(client.set_event_handle(field!(e, Engine.buf_event).load()))?;
    let mut render = GuestPtr::<IAudioRenderClient>::null();
    let iid = guid_at(&wasapi::guid::IID_IAUDIORENDERCLIENT);
    check(client.get_service(iid, GuestPtr::of(&mut render).cast()))?;
    if render.is_null() { Err(E_OUTOFMEMORY) } else { Ok((render, capacity)) }
}

/// `WAVEFORMATEXTENSIBLE`, 32-bit float, FAudio's mix format (D550 item 2).
fn float_format(channels: u16, rate: u32) -> WaveFormatExtensible {
    let align = channels * 4;
    WaveFormatExtensible {
        format: WaveFormatEx {
            format_tag: xaudio2::format::WAVE_FORMAT_EXTENSIBLE,
            channels,
            samples_per_sec: rate,
            avg_bytes_per_sec: rate * u32::from(align),
            block_align: align,
            bits_per_sample: 32,
            cb_size: xaudio2::format::EXTENSIBLE_CB,
        },
        valid_bits_per_sample: 32,
        channel_mask: wasapi::format::speaker_mask(channels),
        sub_format: nt_types::abi::Guid::from_bytes(guid::subtype(xaudio2::format::WAVE_FORMAT_IEEE_FLOAT)),
    }
}

/// On the engine thread, outside a pass: the mastering voice goes if no
/// voice sends to it (Windows' DestroyVoice otherwise does nothing, D554
/// item 10), with its client.
fn master_gone(e: GuestPtr<Engine>) {
    let voice = field!(e, Engine.master).load();
    if voice.is_null() || xh(sel::VOICE_DESTROY, &[voice::id(voice)]) != S_OK {
        return;
    }
    release_client(e);
    set_master(e, GuestPtr::null());
    field!(e, Engine.lost).store(0);
    voice::free(voice);
}

/// The mastering voice's DestroyVoice (from `voice`).
pub fn destroy_master(e: GuestPtr<Engine>) {
    if in_callback(e) {
        field!(e, Engine.master_pending).store(1);
    } else {
        run(e, Command::DestroyMaster);
    }
}

fn start(e: GuestPtr<Engine>) -> u32 {
    if field!(e, Engine.lost).load() != 0 {
        // D561: the lost endpoint's engine does not start (to check).
        return XAUDIO2_E_DEVICE_INVALIDATED;
    }
    let h = xh(sel::ENGINE_START, &[id(e)]);
    if h == S_OK {
        field!(e, Engine.running).store(1);
        if field!(e, Engine.in_pass).load() == 0 {
            after_pass(e);
        }
    }
    h
}

fn stop(e: GuestPtr<Engine>) {
    xh(sel::ENGINE_STOP, &[id(e)]);
    field!(e, Engine.running).store(0);
    if field!(e, Engine.in_pass).load() == 0 {
        after_pass(e);
    }
}

// ------------------------------------------------------------ IUnknown

extern "system" fn qi(this: GuestPtr<Engine>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    if out.is_null() {
        return XAUDIO2_E_INVALID_CALL;
    }
    let want = iid.read();
    let interface = if want == guid::IID_IXAUDIO2 {
        this.cast()
    } else if want == guid::IID_IUNKNOWN {
        field!(this, Engine.vtbl_unknown).cast()
    } else if want == guid::IID_IXAUDIO2_EXTENSION {
        field!(this, Engine.vtbl_extension).cast()
    } else {
        out.write(GuestPtr::null());
        return E_NOINTERFACE;
    };
    add_ref(this);
    out.write(interface);
    S_OK
}

extern "system" fn add_ref(this: GuestPtr<Engine>) -> u32 {
    field!(this, Engine.refs).fetch_add(1).wrapping_add(1)
}

extern "system" fn release(this: GuestPtr<Engine>) -> u32 {
    let n = field!(this, Engine.refs).fetch_sub(1).wrapping_sub(1);
    if n != 0 {
        return n;
    }
    if on_thread(this) {
        // From a callback (D550 item 7): the thread ends the engine after
        // its pass.
        field!(this, Engine.quit).store(QUIT_IN_CALLBACK);
        return 0;
    }
    let thread = field!(this, Engine.thread).load();
    if thread_ended(this) {
        // A callback ended the thread (ExitThread): nothing ended the
        // engine, so this thread does.
        end(this);
    } else {
        run(this, Command::Quit);
    }
    if k::WaitForSingleObject(thread, QUIT_WAIT_MS) != 0 {
        base::log(&[b"xaudio2: the engine thread did not end within 10 s; its engine is left"]);
        return 0;
    }
    close(thread);
    close_and_free(this);
    0
}

extern "system" fn unk_qi(this: GuestPtr<IUnknown>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    qi(of_unknown(this), iid, out)
}
extern "system" fn unk_add_ref(this: GuestPtr<IUnknown>) -> u32 {
    add_ref(of_unknown(this))
}
extern "system" fn unk_release(this: GuestPtr<IUnknown>) -> u32 {
    release(of_unknown(this))
}
extern "system" fn ext_qi(
    this: GuestPtr<IXAudio2Extension>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    qi(of_extension(this), iid, out)
}
extern "system" fn ext_add_ref(this: GuestPtr<IXAudio2Extension>) -> u32 {
    add_ref(of_extension(this))
}
extern "system" fn ext_release(this: GuestPtr<IXAudio2Extension>) -> u32 {
    release(of_extension(this))
}

/// `void GetProcessingQuantum(UINT32 *num, UINT32 *den)`: 1/100 s (r1
/// `ext-quantum 1 100`); with `XAUDIO2_1024_QUANTUM`, 1024/48000 (to
/// check, D554 item 2).
extern "system" fn get_processing_quantum(this: GuestPtr<IXAudio2Extension>, num: GuestPtr<u32>, den: GuestPtr<u32>) {
    let flags = field!(of_extension(this), Engine.flags).load();
    let (n, d) = if flags & XAUDIO2_1024_QUANTUM != 0 { (1024, 48_000) } else { (1, 100) };
    num.write(n);
    den.write(d);
}

/// `void GetProcessor(XAUDIO2_PROCESSOR *)`: the creation's.
extern "system" fn get_processor(this: GuestPtr<IXAudio2Extension>, out: GuestPtr<u32>) {
    out.write(field!(of_extension(this), Engine.processor).load());
}

// ------------------------------------------------------------ IXAudio2

extern "system" fn register(this: GuestPtr<Engine>, callback: GuestPtr<IXAudio2EngineCallback>) -> u32 {
    if callback.is_null() || in_callback(this) {
        return XAUDIO2_E_INVALID_CALL;
    }
    let h = add_callback(this, callback);
    tell_events(this);
    h
}

/// `callback` into a free slot, unless it has one.
fn add_callback(e: GuestPtr<Engine>, callback: GuestPtr<IXAudio2EngineCallback>) -> u32 {
    let callbacks = field!(e, Engine.callbacks).lock();
    let mut slots = (0..MAX_CALLBACKS).map(|i| callbacks.fields().element(i));
    if slots.clone().any(|s| s.read() == callback) {
        return S_OK;
    }
    let Some(free) = slots.find(|s| s.read().is_null()) else { return E_OUTOFMEMORY };
    free.write(callback);
    field!(e, Engine.callback_count).fetch_add(1);
    S_OK
}

/// From inside a callback the walk holds the lock, on this very thread, which
/// may take it again: the entry goes at once.
extern "system" fn unregister(this: GuestPtr<Engine>, callback: GuestPtr<IXAudio2EngineCallback>) {
    if callback.is_null() {
        return;
    }
    let callbacks = field!(this, Engine.callbacks).lock();
    for slot in (0..MAX_CALLBACKS).map(|i| callbacks.fields().element(i)) {
        if slot.read() == callback {
            slot.write(GuestPtr::null());
            field!(this, Engine.callback_count).fetch_sub(1);
        }
    }
    drop(callbacks);
    tell_events(this);
}

/// Tell the runtime whether anyone wants the engine's callbacks: not under
/// their lock, which a pass takes.
fn tell_events(e: GuestPtr<Engine>) {
    let wanted = field!(e, Engine.callback_count).load() != 0;
    xh(sel::ENGINE_EVENTS, &[id(e), u64::from(wanted)]);
}

/// Call `call` with each registered engine callback, on the engine thread
/// inside its pass (from [`crate::thunk`]). A callback may unregister any of
/// them, so each slot is read at its turn.
pub fn each_callback(e: GuestPtr<Engine>, call: impl Fn(GuestPtr<IXAudio2EngineCallback>)) {
    let callbacks = field!(e, Engine.callbacks).lock();
    for i in 0..MAX_CALLBACKS {
        let callback = callbacks.fields().element(i).read();
        if !callback.is_null() {
            call(callback);
        }
    }
}

/// `HRESULT CreateSourceVoice(IXAudio2SourceVoice **, const WAVEFORMATEX *,
/// UINT32 Flags, float MaxFrequencyRatio, IXAudio2VoiceCallback *, const
/// XAUDIO2_VOICE_SENDS *, const XAUDIO2_EFFECT_CHAIN *)`.
extern "system" fn create_source_voice(
    this: GuestPtr<Engine>,
    out: GuestPtr<GuestPtr<Voice>>,
    format: GuestPtr<WaveFormatEx>,
    flags: u32,
    max_ratio: f32,
    callback: GuestPtr<IXAudio2VoiceCallback>,
    sends: GuestPtr<VoiceSends>,
    chain: GuestPtr<EffectChain>,
) -> u32 {
    answer(|| voice::create_source(this, out, format, flags, max_ratio, callback, sends, chain))
}

/// `HRESULT CreateSubmixVoice(IXAudio2SubmixVoice **, UINT32
/// InputChannels, UINT32 InputSampleRate, UINT32 Flags, UINT32
/// ProcessingStage, const XAUDIO2_VOICE_SENDS *, const
/// XAUDIO2_EFFECT_CHAIN *)` (D558 item 1).
#[allow(clippy::too_many_arguments)]
extern "system" fn create_submix_voice(
    this: GuestPtr<Engine>,
    out: GuestPtr<GuestPtr<Voice>>,
    channels: u32,
    rate: u32,
    flags: u32,
    stage: u32,
    sends: GuestPtr<VoiceSends>,
    chain: GuestPtr<EffectChain>,
) -> u32 {
    answer(|| voice::create_submix(this, out, channels, rate, flags, stage, sends, chain))
}

/// `HRESULT CreateMasteringVoice(IXAudio2MasteringVoice **, UINT32
/// InputChannels, UINT32 InputSampleRate, UINT32 Flags, LPCWSTR
/// szDeviceId, const XAUDIO2_EFFECT_CHAIN *, AUDIO_STREAM_CATEGORY)`
/// (D554 item 5).
extern "system" fn create_mastering_voice(
    this: GuestPtr<Engine>,
    out: GuestPtr<GuestPtr<Voice>>,
    channels: u32,
    rate: u32,
    flags: u32,
    device: GuestPtr<u16>,
    chain: GuestPtr<EffectChain>,
    category: u32,
) -> u32 {
    answer(|| {
        if out.is_null() || in_callback(this) {
            return Err(XAUDIO2_E_INVALID_CALL);
        }
        // r2's order (D557): the flags, channels and rate, the caller's COM
        // state, then the category; a second mastering voice before the COM
        // state (r3 `com-master-second-nocom`, D561).
        let (channels, rate) = xaudio2::voice::master_shape(channels, rate, flags)?;
        if !field!(this, Engine.master).load().is_null() {
            return Err(XAUDIO2_E_INVALID_CALL);
        }
        if !com::caller_in_apartment() {
            return Err(CO_E_NOTINITIALIZED);
        }
        xaudio2::voice::category(category)?;
        // D560 item 4: the chain's effects are checked first, set once the
        // voice exists.
        let fx = voice::chain_ids(chain)?;
        if !device.is_null() {
            match wasapi::id::parse(|i| device.add(i).read()) {
                Some((wasapi::device::Flow::Render, _)) => {}
                _ => return Err(E_INVALIDARG),
            }
        }
        let mut request = MasterRequest { device, out, flags, channels, rate };
        check(run(this, Command::CreateMaster(GuestPtr::of(&mut request))))?;
        if fx.count() == 0 {
            return Ok(());
        }
        let voice = field!(this, Engine.master).load();
        check(xh(sel::CHAIN, &[voice::id(voice), fx.at(), fx.count()])).inspect_err(|_| {
            run(this, Command::DestroyMaster);
            out.write(GuestPtr::null());
        })
    })
}

extern "system" fn start_engine(this: GuestPtr<Engine>) -> u32 {
    run(this, Command::Start)
}

extern "system" fn stop_engine(this: GuestPtr<Engine>) {
    run(this, Command::Stop);
}

extern "system" fn commit_changes(this: GuestPtr<Engine>, set: u32) -> u32 {
    xh(sel::COMMIT, &[id(this), u64::from(set)])
}

/// `void GetPerformanceData(XAUDIO2_PERFORMANCE_DATA *)` (D558 item 8):
/// the runtime's fields, then the latency (the endpoint buffer, in frames)
/// and the glitches this thread counted. NULL: nothing (r1 `perf-null`).
extern "system" fn get_performance_data(this: GuestPtr<Engine>, out: GuestPtr<PerformanceData>) {
    if out.is_null() || xh(sel::PERF, &[id(this), out.addr()]) != S_OK {
        return;
    }
    let has_master = !field!(this, Engine.master).load().is_null();
    let latency = if has_master { field!(this, Engine.capacity).load() } else { 0 };
    field!(out, PerformanceData.current_latency_in_samples).write(latency);
    field!(out, PerformanceData.glitches_since_engine_started).write(field!(this, Engine.glitches).load());
}

/// `void SetDebugConfiguration(...)`: accepted and ignored, NULL included
/// (r1 `debug-config`; FAudio's Release build compiles its own out, D558
/// item 9).
extern "system" fn set_debug_configuration(_this: GuestPtr<Engine>, _config: GuestPtr<u8>, _reserved: GuestPtr<u8>) {}
