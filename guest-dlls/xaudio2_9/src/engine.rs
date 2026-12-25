//! IXAudio2 (with its IUnknown and IXAudio2Extension pointers, D554 item
//! 3), the engine's processing thread (D550 items 2 and 6) and the engine
//! callbacks' list.
//!
//! **The object** is a heap block, an [`Engine`]; its words are read and
//! written atomically through their fields (several threads use it).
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
//! once (the walk skips it); the mastering voice's DestroyVoice and the
//! engine's last Release are done by the thread after the pass.

use xaudio2::flags::{VIRTUAL_CLIENT_DETAIL, XAUDIO2_1024_QUANTUM, XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT};
use xaudio2::guid;
use xaudio2::hr::*;

use guest_common::field;
use nt_types::abi::{
    IAudioClientVtbl, IAudioRenderClientVtbl, PerformanceData, Plain, WaveFormatEx, WaveFormatExtensible,
};
use nt_types::window::xaudio2::{self as sel, MasterAnswer};

use crate::base::{self, method, release, x, xh};
use crate::com::CoTaskBlock;
use crate::imports::{self as k, HeapBlock};
use crate::ptr::{
    self, GuestPtr, call1, call2, call3, call9, fetch_add_u32, load_u32, load_u64, store_u32, store_u64, vtbl,
    write_ptr, write_u32,
};
use crate::{com, f, voice};

nt_types::abi_struct! {
    // Before: `VT_XA` 0, `VT_UNK` 8, `VT_EXT` 16, `REFS` 24, `ID` 32,
    // `PROCESSOR` 40, `FLAGS` 48, `TID` 56, `THREAD` 64, `CMD_EVENT` 72,
    // `CMD_FN` 80, `CMD_ARG` 88, `CMD_RESULT` 96, `CMD_SEQ` 104, `CMD_DONE`
    // 112, `CMD_LOCK` 120, `READY` 128, `CLIENT` 136, `RENDER` 144,
    // `BUF_EVENT` 152, `CAPACITY` 160, `QUANTUM` 168, `MASTER` 176,
    // `RUNNING` 184, `STARTED` 192, `IN_PASS` 200, `QUIT` 208,
    // `MASTER_PENDING` 216, `CB_LOCK` 224, `CB_COUNT` 232, `ENUMERATOR` 240,
    // `GLITCHES` 248, `PRIMED` 252, `CBS` 256, `LOST` 512 and `SIZE` 528.
    #[layout(size = 528, no_padding)]
    /// An engine: a zeroed 528-byte process-heap block whose address the
    /// program holds as its IXAudio2 pointer, with its IUnknown pointer 8
    /// bytes on and its IXAudio2Extension pointer 16 bytes on (D554 item
    /// 3; the pointer differences stay, D688 rule 2). The runtime holds the
    /// address as an opaque value it never dereferences (ENGINE_CREATE).
    /// The program's threads and the engine thread use it at once, so it
    /// is reached only through `GuestPtr` projections (D688 rule 1): every
    /// word but the vtables is loaded, stored or updated atomically through
    /// its field's address, as before; `ready` and `cmd_done` are the words
    /// `RtlWaitOnAddress` waits on, and the two SRW locks are used at their
    /// fields' addresses. The `_reserved` words are never written (zero).
    #[repr(C)]
    pub struct Engine {
        /// The IXAudio2 vtable.
        pub vtbl_xaudio2: u64 = 0,
        /// The IUnknown vtable.
        pub vtbl_unknown: u64 = 8,
        /// The IXAudio2Extension vtable.
        pub vtbl_extension: u64 = 16,
        pub refs: u32 = 24,
        pub _reserved1: u32 = 28,
        /// The operation 115 engine id.
        pub id: u64 = 32,
        /// XAudio2Create's `XAUDIO2_PROCESSOR`.
        pub processor: u64 = 40,
        /// XAudio2Create's flags.
        pub flags: u64 = 48,
        /// The engine thread's id.
        pub tid: u64 = 56,
        /// The engine thread's handle.
        pub thread: u64 = 64,
        /// The command event, and the command [`run`] gives the thread.
        pub cmd_event: u64 = 72,
        pub cmd_fn: u64 = 80,
        pub cmd_arg: u64 = 88,
        pub cmd_result: u64 = 96,
        /// The last command's number, and the last one done (waited on).
        pub cmd_seq: u32 = 104,
        pub _reserved2: u32 = 108,
        pub cmd_done: u32 = 112,
        pub _reserved3: u32 = 116,
        /// The SRW lock one command at a time holds (SRWLOCK_INIT is 0).
        pub cmd_lock: u64 = 120,
        /// 0 while the thread starts, 1 ready, 2 failed (waited on).
        pub ready: u32 = 128,
        pub _reserved4: u32 = 132,
        /// The mastering voice's audio client and render client.
        pub client: u64 = 136,
        pub render: u64 = 144,
        /// The client's buffer event.
        pub buf_event: u64 = 152,
        /// The client's buffer, in frames.
        pub capacity: u64 = 160,
        /// The engine's quantum, in frames.
        pub quantum: u64 = 168,
        /// The mastering voice's object (0: none).
        pub master: u64 = 176,
        pub running: u32 = 184,
        pub _reserved5: u32 = 188,
        /// The client is started.
        pub started: u32 = 192,
        pub _reserved6: u32 = 196,
        /// A pass is in progress on the engine thread.
        pub in_pass: u32 = 200,
        pub _reserved7: u32 = 204,
        /// `QUIT_ASKED` or `QUIT_IN_CALLBACK`.
        pub quit: u32 = 208,
        pub _reserved8: u32 = 212,
        /// The mastering voice's DestroyVoice, deferred from a callback.
        pub master_pending: u32 = 216,
        pub _reserved9: u32 = 220,
        /// The SRW lock over [`cbs`](Self::cbs).
        pub cb_lock: u64 = 224,
        pub cb_count: u32 = 232,
        pub _reserved10: u32 = 236,
        /// The engine thread's device enumerator.
        pub enumerator: u64 = 240,
        /// The passes that found the endpoint buffer empty while running,
        /// and whether the buffer was filled since the client started
        /// (D558 item 8).
        pub glitches: u32 = 248,
        pub primed: u32 = 252,
        /// The registered engine callbacks, 0 for a free slot; each slot
        /// is loaded and stored atomically.
        pub cbs: [u64; MAX_CALLBACKS] = 256,
        /// The mastering voice's endpoint went (D561): OnCriticalError was
        /// made and no pass runs until the voice is destroyed.
        pub lost: u32 = 512,
        pub _reserved11: [u32; 3] = 516,
    }
}

/// The interface pointers' offsets in [`Engine`].
const VT_XA: u64 = core::mem::offset_of!(Engine, vtbl_xaudio2) as u64;
const VT_UNK: u64 = core::mem::offset_of!(Engine, vtbl_unknown) as u64;
const VT_EXT: u64 = core::mem::offset_of!(Engine, vtbl_extension) as u64;
/// The most engine callbacks registered at once.
const MAX_CALLBACKS: usize = 32;

/// Engine `e`'s fields.
fn at(e: u64) -> GuestPtr<Engine> {
    GuestPtr::new(e)
}

/// `w!(e, field)`: the `GuestPtr` to engine `e`'s `field`.
macro_rules! w {
    ($e:expr, $f:ident) => {
        field!(at($e), Engine.$f)
    };
}

/// The atomic load and store of an engine's 64-bit word.
fn ld(p: GuestPtr<u64>) -> u64 {
    load_u64(p.addr())
}

fn st(p: GuestPtr<u64>, v: u64) {
    store_u64(p.addr(), v);
}

/// The atomic load and store of an engine's 32-bit word.
fn ld32(p: GuestPtr<u32>) -> u32 {
    load_u32(p.addr())
}

fn st32(p: GuestPtr<u32>, v: u32) {
    store_u32(p.addr(), v);
}

/// Callback slot `i` of engine `e`.
fn cb_slot(e: u64, i: usize) -> GuestPtr<u64> {
    w!(e, cbs).cast::<u64>().add(i)
}

/// The `IAudioClient` vtable of `client`, and its render client's.
fn ac(client: u64) -> GuestPtr<IAudioClientVtbl> {
    vtbl(client)
}

fn rc(render: u64) -> GuestPtr<IAudioRenderClientVtbl> {
    vtbl(render)
}

const QUIT_ASKED: u32 = 1;
const QUIT_IN_CALLBACK: u32 = 2;

/// `AUTOCONVERTPCM | SRC_DEFAULT_QUALITY | EVENTCALLBACK` (D550 item 2).
const STREAM_FLAGS: u64 = 0x8000_0000 | 0x0800_0000 | 0x0004_0000;
/// The client's buffer: four quanta (D554 item 10, `perf-latency-samples`).
const BUFFER_QUANTA: u64 = 4;
const AUDCLNT_BUFFERFLAGS_SILENT: u64 = 2;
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

/// Engine `e`'s mastering voice object (0: none), counted in [`MASTERS`].
/// Only one thread at a time sets an engine's (its own thread, or the
/// releasing thread once that one ended).
fn set_master(e: u64, obj: u64) {
    let old = ld(w!(e, master));
    st(w!(e, master), obj);
    if old == 0 && obj != 0 {
        MASTERS.fetch_add(1, Ordering::AcqRel);
    } else if old != 0 && obj == 0 {
        MASTERS.fetch_sub(1, Ordering::AcqRel);
    }
}

/// The vtables, in `xaudio2.h`'s order (`xaudio2::slots`).
pub fn init() -> bool {
    let xa = base::vtable(&[
        f!(qi),
        f!(add_ref),
        f!(release_m),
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

pub fn id(e: u64) -> u64 {
    ld(w!(e, id))
}

/// Is the caller the engine's thread, inside a pass (so inside a callback)?
pub fn in_callback(e: u64) -> bool {
    ld32(w!(e, in_pass)) != 0 && ld(w!(e, tid)) == u64::from(k::GetCurrentThreadId())
}

fn on_thread(e: u64) -> bool {
    ld(w!(e, tid)) == u64::from(k::GetCurrentThreadId())
}

// ------------------------------------------------------------ creation

/// XAudio2Create and XAudio2CreateWithVersionInfo (D554 item 2).
pub fn create(out: u64, flags: u32, processor: u32) -> u32 {
    if out == 0 || xaudio2::voice::create_flags(flags).is_err() {
        return XAUDIO2_E_INVALID_CALL;
    }
    let Some(engine) = HeapBlock::new_zeroed(size_of::<Engine>() as u64) else {
        return E_OUTOFMEMORY;
    };
    let e = engine.addr();
    st(w!(e, vtbl_xaudio2), VT_XAUDIO2.load(Ordering::Acquire));
    st(w!(e, vtbl_unknown), VT_UNKNOWN.load(Ordering::Acquire));
    st(w!(e, vtbl_extension), VT_EXTENSION.load(Ordering::Acquire));
    st32(w!(e, refs), 1);
    st(w!(e, processor), u64::from(processor));
    st(w!(e, flags), u64::from(flags));
    st32(w!(e, running), 1);
    let (h, eid) = x(sel::ENGINE_CREATE, &[u64::from(flags), u64::from(processor), e]);
    if h != S_OK {
        return h;
    }
    st(w!(e, id), u64::from(eid));
    let cmd = k::CreateEventW(0, 0, 0, 0);
    let buf = k::CreateEventW(0, 0, 0, 0);
    st(w!(e, cmd_event), cmd);
    st(w!(e, buf_event), buf);
    let thread = if cmd != 0 && buf != 0 { k::CreateThread(0, 0, f!(engine_thread), e, 0, 0) } else { 0 };
    if thread == 0 {
        base::log(&[b"xaudio2: the engine thread could not start; XAudio2Create failed"]);
        xh(sel::ENGINE_RELEASE, &[u64::from(eid)]);
        close(cmd);
        close(buf);
        return E_FAIL;
    }
    k::SetThreadPriority(thread, THREAD_PRIORITY_HIGHEST);
    st(w!(e, thread), thread);
    loop {
        let r = ld32(w!(e, ready));
        if r != 0 {
            break;
        }
        let mut v = 0u32;
        k::RtlWaitOnAddress(w!(e, ready).addr(), ptr::addr_of(&mut v), 4, 0);
    }
    if ld32(w!(e, ready)) != 1 {
        // The thread released the engine and ended.
        k::WaitForSingleObject(thread, QUIT_WAIT_MS);
        close(thread);
        close(cmd);
        close(buf);
        return E_FAIL;
    }
    // The program's until its last `Release` (or the engine thread's, for a
    // release from inside a callback): [`free`] takes it back.
    write_ptr(out, engine.into_raw());
    S_OK
}

fn close(h: u64) {
    if h != 0 {
        k::CloseHandle(h);
    }
}

fn ready(e: u64, v: u32) {
    st32(w!(e, ready), v);
    k::RtlWakeAddressAll(w!(e, ready).addr());
}

/// The engine's processing thread (see the module docs).
extern "system" fn engine_thread(e: nt_types::Ptr) -> u32 {
    let e = nt_types::wide(e);
    st(w!(e, tid), u64::from(k::GetCurrentThreadId()));
    let enumerator = match com::init() {
        Ok(en) => en,
        Err(_) => {
            base::log(&[b"xaudio2: COM or mmdevapi is not available to the engine thread; XAudio2Create failed"]);
            xh(sel::ENGINE_RELEASE, &[id(e)]);
            ready(e, 2);
            return 0;
        }
    };
    st(w!(e, enumerator), enumerator);
    let thunk = f!(crate::thunk::thunk);
    let mut module = 0u64;
    // GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | UNCHANGED_REFCOUNT: the
    // context's registration pins the DLL itself (D232).
    k::GetModuleHandleExW(0x4 | 0x2, thunk, ptr::addr_of(&mut module));
    if xh(sel::THREAD_REGISTER, &[id(e), thunk, module]) != S_OK {
        base::log(&[b"xaudio2: the engine thread's callback context was refused; XAudio2Create failed"]);
        xh(sel::ENGINE_RELEASE, &[id(e)]);
        com::uninit(enumerator);
        ready(e, 2);
        return 0;
    }
    ready(e, 1);
    loop {
        let handles = [ld(w!(e, cmd_event)), ld(w!(e, buf_event))].map(nt_types::narrow);
        // A lost client's event is not waited on (it may never or always
        // be set).
        let n = if ld(w!(e, client)) != 0 && ld32(w!(e, lost)) == 0 { 2 } else { 1 };
        k::WaitForMultipleObjects(n, handles.as_ptr() as u64, 0, u32::MAX);
        let seq = ld32(w!(e, cmd_seq));
        if seq != ld32(w!(e, cmd_done)) {
            let r = call2(ld(w!(e, cmd_fn)), e, ld(w!(e, cmd_arg)));
            st(w!(e, cmd_result), r);
            st32(w!(e, cmd_done), seq);
            k::RtlWakeAddressAll(w!(e, cmd_done).addr());
        }
        if ld32(w!(e, quit)) == 0 && ld32(w!(e, started)) != 0 && ld32(w!(e, lost)) == 0 {
            fill(e);
        }
        after_pass(e);
        if ld32(w!(e, quit)) != 0 {
            break;
        }
    }
    // The engine ends: the client (its stream drains, D531), the mastering
    // voice's object, then FAudio, outside any pass (D550 item 9).
    release_client(e);
    voice::free(ld(w!(e, master)));
    set_master(e, 0);
    xh(sel::ENGINE_RELEASE, &[id(e)]);
    com::uninit(enumerator);
    if ld32(w!(e, quit)) == QUIT_IN_CALLBACK {
        // Released from inside a callback: nobody waits for the thread.
        close(ld(w!(e, thread)));
        close(ld(w!(e, cmd_event)));
        close(ld(w!(e, buf_event)));
        free(e);
    }
    0
}

/// Run `f(e, arg)` on the engine's thread and give its result (inline on
/// that thread itself).
fn run(e: u64, f: u64, arg: u64) -> u64 {
    if on_thread(e) {
        return call2(f, e, arg);
    }
    k::RtlAcquireSRWLockExclusive(w!(e, cmd_lock).addr());
    st(w!(e, cmd_fn), f);
    st(w!(e, cmd_arg), arg);
    let seq = ld32(w!(e, cmd_seq)).wrapping_add(1);
    st32(w!(e, cmd_seq), seq);
    k::SetEvent(ld(w!(e, cmd_event)));
    // A thread a callback ended (ExitThread inside a callback) runs no
    // command: wait in slices and give up when it is gone.
    let slice: i64 = -500_000;
    let mut r = u64::from(E_FAIL);
    loop {
        let mut d = ld32(w!(e, cmd_done));
        if d == seq {
            r = ld(w!(e, cmd_result));
            break;
        }
        if thread_ended(e) {
            break;
        }
        k::RtlWaitOnAddress(w!(e, cmd_done).addr(), ptr::addr_of(&mut d), 4, core::ptr::from_ref(&slice) as u64);
    }
    k::RtlReleaseSRWLockExclusive(w!(e, cmd_lock).addr());
    r
}

/// Has the engine thread ended?
fn thread_ended(e: u64) -> bool {
    let t = ld(w!(e, thread));
    t != 0 && k::WaitForSingleObject(t, 0) == 0
}

/// Passes for as many whole quanta as the client's buffer has room for.
fn fill(e: u64) {
    let (client, render) = (ld(w!(e, client)), ld(w!(e, render)));
    let (capacity, quantum) = (ld(w!(e, capacity)), ld(w!(e, quantum)));
    if client == 0 || render == 0 || quantum == 0 {
        return;
    }
    let mut padding = 0u32;
    let h = call2(
        nt_types::wide(field!(ac(client), IAudioClientVtbl.get_current_padding).read()),
        client,
        ptr::addr_of(&mut padding),
    ) as u32;
    if h != S_OK {
        lost_if_invalidated(e, h);
        return;
    }
    if padding == 0 && ld32(w!(e, primed)) != 0 {
        fetch_add_u32(w!(e, glitches).addr(), 1);
    }
    st32(w!(e, primed), 1);
    // One quantum per buffer and per PASS: a callback that stops or
    // releases the engine ends the passes at once (r1
    // `lifetime-cb-passes-after-release 0`).
    for _ in 0..capacity.saturating_sub(u64::from(padding)) / quantum {
        if ld32(w!(e, quit)) != 0 || ld32(w!(e, running)) == 0 || ld32(w!(e, master_pending)) != 0 {
            return;
        }
        let mut data = 0u64;
        let h = call3(
            nt_types::wide(field!(rc(render), IAudioRenderClientVtbl.get_buffer).read()),
            render,
            quantum,
            ptr::addr_of(&mut data),
        ) as u32;
        if h != S_OK || data == 0 {
            lost_if_invalidated(e, h);
            return;
        }
        st32(w!(e, in_pass), 1);
        let h = xh(sel::PASS, &[id(e), data, 1]);
        st32(w!(e, in_pass), 0);
        let flags = if failed(h) { AUDCLNT_BUFFERFLAGS_SILENT } else { 0 };
        call3(nt_types::wide(field!(rc(render), IAudioRenderClientVtbl.release_buffer).read()), render, quantum, flags);
    }
}

/// The client answered `h`: on `AUDCLNT_E_DEVICE_INVALIDATED`, the
/// mastering voice's endpoint is gone (D561): OnCriticalError once on each
/// registered engine callback, made as from inside a pass (so a Release or
/// DestroyVoice there is deferred, D550 item 7), then no more passes.
fn lost_if_invalidated(e: u64, h: u32) {
    if h != wasapi::hr::AUDCLNT_E_DEVICE_INVALIDATED || ld32(w!(e, lost)) != 0 {
        return;
    }
    st32(w!(e, lost), 1);
    st32(w!(e, in_pass), 1);
    engine_callbacks(e, xaudio2::slots::callback::CRITICAL_ERROR, u64::from(XAUDIO2_E_DEVICE_INVALIDATED));
    st32(w!(e, in_pass), 0);
}

/// After a pass or a command: what a callback deferred, and the client
/// started exactly while the engine runs (D554 item 6).
fn after_pass(e: u64) {
    if ld32(w!(e, master_pending)) != 0 {
        st32(w!(e, master_pending), 0);
        cmd_master_destroy(nt_types::narrow(e), 0);
    }
    let client = ld(w!(e, client));
    let want = client != 0 && ld32(w!(e, running)) != 0 && ld32(w!(e, quit)) == 0 && ld32(w!(e, lost)) == 0;
    let started = ld32(w!(e, started)) != 0;
    if want && !started {
        st32(w!(e, started), 1);
        fill(e);
        call1(nt_types::wide(field!(ac(client), IAudioClientVtbl.start).read()), client);
    } else if !want && started {
        st32(w!(e, started), 0);
        st32(w!(e, primed), 0);
        if client != 0 {
            call1(nt_types::wide(field!(ac(client), IAudioClientVtbl.stop).read()), client);
        }
    }
}

fn release_client(e: u64) {
    let client = ld(w!(e, client));
    if client != 0 && ld32(w!(e, started)) != 0 {
        call1(nt_types::wide(field!(ac(client), IAudioClientVtbl.stop).read()), client);
    }
    st32(w!(e, started), 0);
    release(ld(w!(e, render)));
    release(client);
    st(w!(e, render), 0);
    st(w!(e, client), 0);
}

// ------------------------------------------------------------ the mastering voice

nt_types::abi_struct! {
    // Before: read back at `req`, `req + 8`, `+ 16`, `+ 24` and `+ 32`.
    #[layout(size = 40, no_padding)]
    /// CreateMasteringVoice's request, on the calling thread's stack while
    /// the engine thread runs [`cmd_master_create`] (the caller waits).
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct MasterRequest {
        pub device: u64 = 0,
        pub flags: u64 = 8,
        pub channels: u64 = 16,
        pub rate: u64 = 24,
        pub out: u64 = 32,
    }
}

/// On the engine thread: the client, the FAudio voice, the client's
/// format and buffer, the voice's object.
extern "system" fn cmd_master_create(e: nt_types::Ptr, req: nt_types::Ptr) -> u64 {
    let (e, req) = (nt_types::wide(e), nt_types::wide(req));
    let MasterRequest { device, flags, channels, rate, out } = GuestPtr::<MasterRequest>::new(req).read();
    if ld(w!(e, master)) != 0 {
        return u64::from(XAUDIO2_E_INVALID_CALL);
    }
    let enumerator = ld(w!(e, enumerator));
    let virtual_client = device == 0 && flags & u64::from(XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT) == 0;
    let client = if device != 0 {
        com::activate_fixed(enumerator, device)
    } else if virtual_client {
        com::activate_following()
    } else {
        com::activate_default(enumerator)
    };
    let client = match client {
        Ok(c) => c,
        Err(h) => return u64::from(h),
    };
    let mut raw = 0u64;
    let h = call2(
        nt_types::wide(field!(ac(client), IAudioClientVtbl.get_mix_format).read()),
        client,
        ptr::addr_of(&mut raw),
    ) as u32;
    // The format is this call's to free.
    let Some(mix) = CoTaskBlock::from_raw(raw).filter(|_| h == S_OK) else {
        release(client);
        return u64::from(E_FAIL);
    };
    let format = GuestPtr::<WaveFormatEx>::new(mix.addr());
    let (mix_channels, mix_rate) = (
        u64::from(field!(format, WaveFormatEx.channels).read()),
        u64::from(field!(format, WaveFormatEx.samples_per_sec).read()),
    );
    drop(mix);
    let channels = if channels == 0 { mix_channels } else { channels };
    let rate = if rate == 0 { mix_rate } else { rate };
    let details = if virtual_client { u64::from(VIRTUAL_CLIENT_DETAIL) } else { 0 };
    let mut created = MasterAnswer::default();
    let (h, vid) = x(sel::MASTER_CREATE, &[id(e), channels, rate, details, GuestPtr::of(&mut created).addr()]);
    if h != S_OK {
        release(client);
        return u64::from(h);
    }
    let quantum = u64::from(created.quantum);
    let fmt = float_format(channels as u16, rate as u32);
    let hns = (BUFFER_QUANTA * quantum * 10_000_000).div_ceil(rate.max(1));
    // The two REFERENCE_TIMEs are 64-bit values: two slots each on x86.
    #[cfg(not(target_pointer_width = "32"))]
    let args = [client, 0, STREAM_FLAGS, hns, 0, fmt.as_ptr() as u64, 0, 0, 0];
    #[cfg(target_pointer_width = "32")]
    let args = [client, 0, STREAM_FLAGS, hns, hns >> 32, 0, 0, fmt.as_ptr() as u64, 0];
    let mut h = call9(nt_types::wide(field!(ac(client), IAudioClientVtbl.initialize).read()), args) as u32;
    let mut capacity = 0u32;
    if h == S_OK {
        h = call2(
            nt_types::wide(field!(ac(client), IAudioClientVtbl.get_buffer_size).read()),
            client,
            ptr::addr_of(&mut capacity),
        ) as u32;
    }
    if h == S_OK {
        h = call2(
            nt_types::wide(field!(ac(client), IAudioClientVtbl.set_event_handle).read()),
            client,
            ld(w!(e, buf_event)),
        ) as u32;
    }
    let mut render = 0u64;
    if h == S_OK {
        h = call3(
            nt_types::wide(field!(ac(client), IAudioClientVtbl.get_service).read()),
            client,
            wasapi::guid::IID_IAUDIORENDERCLIENT.as_ptr() as u64,
            ptr::addr_of(&mut render),
        ) as u32;
    }
    let obj = if h == S_OK { voice::make_master(e, vid, channels as u32, rate as u32) } else { 0 };
    if h != S_OK || render == 0 || obj == 0 {
        release(render);
        release(client);
        xh(sel::VOICE_DESTROY, &[u64::from(vid)]);
        return u64::from(if h == S_OK { E_OUTOFMEMORY } else { h });
    }
    st(w!(e, client), client);
    st(w!(e, render), render);
    st(w!(e, capacity), u64::from(capacity));
    st(w!(e, quantum), quantum);
    set_master(e, obj);
    write_ptr(out, obj);
    after_pass(e);
    u64::from(S_OK)
}

/// `WAVEFORMATEXTENSIBLE`, 32-bit float, FAudio's mix format (D550 item 2).
fn float_format(channels: u16, rate: u32) -> [u8; xaudio2::format::EXTENSIBLE_SIZE] {
    let align = channels * 4;
    let f = WaveFormatExtensible {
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
    };
    let mut b = [0u8; xaudio2::format::EXTENSIBLE_SIZE];
    f.write_to(&mut b);
    b
}

/// On the engine thread, outside a pass: the mastering voice goes if no
/// voice sends to it (Windows' DestroyVoice otherwise does nothing, D554
/// item 10), with its client.
extern "system" fn cmd_master_destroy(e: nt_types::Ptr, _arg: nt_types::Ptr) -> u64 {
    let e = nt_types::wide(e);
    let m = ld(w!(e, master));
    if m == 0 {
        return 0;
    }
    if xh(sel::VOICE_DESTROY, &[voice::id(m)]) != S_OK {
        return 0;
    }
    release_client(e);
    set_master(e, 0);
    st32(w!(e, lost), 0);
    voice::free(m);
    0
}

/// The mastering voice's DestroyVoice (from `voice`).
pub fn destroy_master(e: u64) {
    if in_callback(e) {
        st32(w!(e, master_pending), 1);
    } else {
        run(e, f!(cmd_master_destroy), 0);
    }
}

extern "system" fn cmd_start(e: nt_types::Ptr, _arg: nt_types::Ptr) -> u64 {
    let e = nt_types::wide(e);
    if ld32(w!(e, lost)) != 0 {
        // D561: the lost endpoint's engine does not start (to check).
        return u64::from(XAUDIO2_E_DEVICE_INVALIDATED);
    }
    let h = xh(sel::ENGINE_START, &[id(e)]);
    if h == S_OK {
        st32(w!(e, running), 1);
        if ld32(w!(e, in_pass)) == 0 {
            after_pass(e);
        }
    }
    u64::from(h)
}

extern "system" fn cmd_stop(e: nt_types::Ptr, _arg: nt_types::Ptr) -> u64 {
    let e = nt_types::wide(e);
    xh(sel::ENGINE_STOP, &[id(e)]);
    st32(w!(e, running), 0);
    if ld32(w!(e, in_pass)) == 0 {
        after_pass(e);
    }
    0
}

// ------------------------------------------------------------ IUnknown

fn engine_qi(e: u64, iid: u64, out: u64) -> u32 {
    if out == 0 {
        return XAUDIO2_E_INVALID_CALL;
    }
    let want = base::read_guid(iid);
    let at = if want == guid::IID_IXAUDIO2 {
        w!(e, vtbl_xaudio2).addr()
    } else if want == guid::IID_IUNKNOWN {
        w!(e, vtbl_unknown).addr()
    } else if want == guid::IID_IXAUDIO2_EXTENSION {
        w!(e, vtbl_extension).addr()
    } else {
        write_ptr(out, 0);
        return E_NOINTERFACE;
    };
    fetch_add_u32(w!(e, refs).addr(), 1);
    write_ptr(out, at);
    S_OK
}

fn engine_add_ref(e: u64) -> u32 {
    fetch_add_u32(w!(e, refs).addr(), 1) + 1
}

fn engine_release(e: u64) -> u32 {
    let n = fetch_add_u32(w!(e, refs).addr(), u32::MAX).wrapping_sub(1);
    if n != 0 {
        return n;
    }
    if on_thread(e) {
        // From a callback (D550 item 7): the thread ends the engine after
        // its pass.
        st32(w!(e, quit), QUIT_IN_CALLBACK);
        return 0;
    }
    let thread = ld(w!(e, thread));
    if thread_ended(e) {
        // A callback ended the thread (ExitThread): nothing ended the
        // engine, so this thread does.
        release_client(e);
        voice::free(ld(w!(e, master)));
        set_master(e, 0);
        xh(sel::ENGINE_RELEASE, &[id(e)]);
    } else {
        run(e, f!(cmd_quit), 0);
    }
    if k::WaitForSingleObject(thread, QUIT_WAIT_MS) != 0 {
        base::log(&[b"xaudio2: the engine thread did not end within 10 s; its engine is left"]);
        return 0;
    }
    close(thread);
    close(ld(w!(e, cmd_event)));
    close(ld(w!(e, buf_event)));
    free(e);
    0
}

/// Free the ended engine `e`'s object, which [`create`] made.
fn free(e: u64) {
    drop(HeapBlock::from_raw(e));
}

extern "system" fn cmd_quit(e: nt_types::Ptr, _arg: nt_types::Ptr) -> u64 {
    let e = nt_types::wide(e);
    st32(w!(e, quit), QUIT_ASKED);
    0
}

extern "system" fn qi(this: nt_types::Ptr, iid: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, iid, out) = (nt_types::wide(this), nt_types::wide(iid), nt_types::wide(out));
    engine_qi(this - VT_XA, iid, out)
}
extern "system" fn add_ref(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    engine_add_ref(this - VT_XA)
}
extern "system" fn release_m(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    engine_release(this - VT_XA)
}
extern "system" fn unk_qi(this: nt_types::Ptr, iid: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, iid, out) = (nt_types::wide(this), nt_types::wide(iid), nt_types::wide(out));
    engine_qi(this - VT_UNK, iid, out)
}
extern "system" fn unk_add_ref(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    engine_add_ref(this - VT_UNK)
}
extern "system" fn unk_release(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    engine_release(this - VT_UNK)
}
extern "system" fn ext_qi(this: nt_types::Ptr, iid: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, iid, out) = (nt_types::wide(this), nt_types::wide(iid), nt_types::wide(out));
    engine_qi(this - VT_EXT, iid, out)
}
extern "system" fn ext_add_ref(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    engine_add_ref(this - VT_EXT)
}
extern "system" fn ext_release(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    engine_release(this - VT_EXT)
}

/// `void GetProcessingQuantum(UINT32 *num, UINT32 *den)`: 1/100 s (r1
/// `ext-quantum 1 100`); with `XAUDIO2_1024_QUANTUM`, 1024/48000 (to
/// check, D554 item 2).
extern "system" fn get_processing_quantum(this: nt_types::Ptr, num: nt_types::Ptr, den: nt_types::Ptr) {
    let (this, num, den) = (nt_types::wide(this), nt_types::wide(num), nt_types::wide(den));
    let e = this - VT_EXT;
    let (n, d) = if ld(w!(e, flags)) & u64::from(XAUDIO2_1024_QUANTUM) != 0 { (1024, 48_000) } else { (1, 100) };
    write_u32(num, n);
    write_u32(den, d);
}

/// `void GetProcessor(XAUDIO2_PROCESSOR *)`: the creation's.
extern "system" fn get_processor(this: nt_types::Ptr, out: nt_types::Ptr) {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    write_u32(out, ld(w!(this - VT_EXT, processor)) as u32);
}

// ------------------------------------------------------------ IXAudio2

extern "system" fn register(this: nt_types::Ptr, cb: nt_types::Ptr) -> u32 {
    let (this, cb) = (nt_types::wide(this), nt_types::wide(cb));
    let e = this - VT_XA;
    if cb == 0 || in_callback(e) {
        return XAUDIO2_E_INVALID_CALL;
    }
    k::RtlAcquireSRWLockExclusive(w!(e, cb_lock).addr());
    let slots = (0..MAX_CALLBACKS).map(|i| cb_slot(e, i).addr());
    let mut h = S_OK;
    if !slots.clone().any(|s| load_u64(s) == cb) {
        match slots.clone().find(|&s| load_u64(s) == 0) {
            Some(s) => {
                store_u64(s, cb);
                fetch_add_u32(w!(e, cb_count).addr(), 1);
            }
            None => h = E_OUTOFMEMORY,
        }
    }
    k::RtlReleaseSRWLockExclusive(w!(e, cb_lock).addr());
    xh(sel::ENGINE_EVENTS, &[id(e), u64::from(ld32(w!(e, cb_count)) != 0)]);
    h
}

extern "system" fn unregister(this: nt_types::Ptr, cb: nt_types::Ptr) {
    let (this, cb) = (nt_types::wide(this), nt_types::wide(cb));
    let e = this - VT_XA;
    if cb == 0 {
        return;
    }
    // From a callback the walk holds the lock shared on this thread, and
    // other writers wait for it: the entry goes at once, without the lock.
    let inside = in_callback(e);
    if !inside {
        k::RtlAcquireSRWLockExclusive(w!(e, cb_lock).addr());
    }
    for i in 0..MAX_CALLBACKS {
        let s = cb_slot(e, i).addr();
        if load_u64(s) == cb {
            store_u64(s, 0);
            fetch_add_u32(w!(e, cb_count).addr(), u32::MAX);
        }
    }
    if !inside {
        k::RtlReleaseSRWLockExclusive(w!(e, cb_lock).addr());
    }
    xh(sel::ENGINE_EVENTS, &[id(e), u64::from(ld32(w!(e, cb_count)) != 0)]);
}

/// The engine callbacks' walk, on the engine thread inside its pass
/// (from [`crate::thunk`]): `slot` of IXAudio2EngineCallback.
pub fn engine_callbacks(e: u64, slot: usize, error: u64) {
    k::RtlAcquireSRWLockShared(w!(e, cb_lock).addr());
    for i in 0..MAX_CALLBACKS {
        let cb = ld(cb_slot(e, i));
        if cb == 0 {
            continue;
        }
        if slot == xaudio2::slots::callback::CRITICAL_ERROR {
            call2(method(cb, slot), cb, error);
        } else {
            call1(method(cb, slot), cb);
        }
    }
    k::RtlReleaseSRWLockShared(w!(e, cb_lock).addr());
}

/// `HRESULT CreateSourceVoice(IXAudio2SourceVoice **, const WAVEFORMATEX *,
/// UINT32 Flags, float MaxFrequencyRatio, IXAudio2VoiceCallback *, const
/// XAUDIO2_VOICE_SENDS *, const XAUDIO2_EFFECT_CHAIN *)`.
extern "system" fn create_source_voice(
    this: nt_types::Ptr,
    out: nt_types::Ptr,
    format: nt_types::Ptr,
    flags: u32,
    max_ratio: f32,
    callback: nt_types::Ptr,
    sends: nt_types::Ptr,
    chain: nt_types::Ptr,
) -> u32 {
    let (this, out, format, callback, sends, chain) = (
        nt_types::wide(this),
        nt_types::wide(out),
        nt_types::wide(format),
        nt_types::wide(callback),
        nt_types::wide(sends),
        nt_types::wide(chain),
    );
    voice::create_source(this - VT_XA, out, format, flags, max_ratio, callback, sends, chain)
}

/// `HRESULT CreateSubmixVoice(IXAudio2SubmixVoice **, UINT32
/// InputChannels, UINT32 InputSampleRate, UINT32 Flags, UINT32
/// ProcessingStage, const XAUDIO2_VOICE_SENDS *, const
/// XAUDIO2_EFFECT_CHAIN *)` (D558 item 1).
#[allow(clippy::too_many_arguments)]
extern "system" fn create_submix_voice(
    this: nt_types::Ptr,
    out: nt_types::Ptr,
    channels: u32,
    rate: u32,
    flags: u32,
    stage: u32,
    sends: nt_types::Ptr,
    chain: nt_types::Ptr,
) -> u32 {
    let (this, out, sends, chain) =
        (nt_types::wide(this), nt_types::wide(out), nt_types::wide(sends), nt_types::wide(chain));
    voice::create_submix(this - VT_XA, out, channels, rate, flags, stage, sends, chain)
}

/// `HRESULT CreateMasteringVoice(IXAudio2MasteringVoice **, UINT32
/// InputChannels, UINT32 InputSampleRate, UINT32 Flags, LPCWSTR
/// szDeviceId, const XAUDIO2_EFFECT_CHAIN *, AUDIO_STREAM_CATEGORY)`
/// (D554 item 5).
extern "system" fn create_mastering_voice(
    this: nt_types::Ptr,
    out: nt_types::Ptr,
    channels: u32,
    rate: u32,
    flags: u32,
    device: nt_types::Ptr,
    chain: nt_types::Ptr,
    category: u32,
) -> u32 {
    let (this, out, device, chain) =
        (nt_types::wide(this), nt_types::wide(out), nt_types::wide(device), nt_types::wide(chain));
    let e = this - VT_XA;
    if out == 0 || in_callback(e) {
        return XAUDIO2_E_INVALID_CALL;
    }
    // r2's order (D557): the flags, channels and rate, the caller's COM
    // state, then the category; a second mastering voice before the COM
    // state (r3 `com-master-second-nocom`, D561).
    let (channels, rate) = match xaudio2::voice::master_shape(channels, rate, flags) {
        Ok(v) => v,
        Err(h) => return h,
    };
    if ld(w!(e, master)) != 0 {
        return XAUDIO2_E_INVALID_CALL;
    }
    if !com::caller_in_apartment() {
        return CO_E_NOTINITIALIZED;
    }
    if let Err(h) = xaudio2::voice::category(category) {
        return h;
    }
    // D560 item 4: the chain's effects are checked first, set once the
    // voice exists.
    let fx = match voice::chain_ids(chain) {
        Ok(c) => c,
        Err(h) => return h,
    };
    if device != 0 {
        match wasapi::id::parse(|i| GuestPtr::<u16>::new(device).add(i).read()) {
            Some((wasapi::device::Flow::Render, _)) => {}
            _ => return E_INVALIDARG,
        }
    }
    let req =
        MasterRequest { device, flags: u64::from(flags), channels: u64::from(channels), rate: u64::from(rate), out };
    let h = run(e, f!(cmd_master_create), core::ptr::from_ref(&req) as u64) as u32;
    if h != S_OK || fx.count() == 0 {
        return h;
    }
    let m = ld(w!(e, master));
    let hc = xh(sel::CHAIN, &[voice::id(m), fx.at(), fx.count()]);
    if hc != S_OK {
        run(e, f!(cmd_master_destroy), 0);
        write_ptr(out, 0);
    }
    hc
}

extern "system" fn start_engine(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    run(this - VT_XA, f!(cmd_start), 0) as u32
}

extern "system" fn stop_engine(this: nt_types::Ptr) {
    let this = nt_types::wide(this);
    run(this - VT_XA, f!(cmd_stop), 0);
}

extern "system" fn commit_changes(this: nt_types::Ptr, set: u32) -> u32 {
    let this = nt_types::wide(this);
    xh(sel::COMMIT, &[id(this - VT_XA), u64::from(set)])
}

/// `void GetPerformanceData(XAUDIO2_PERFORMANCE_DATA *)` (D558 item 8):
/// the runtime's fields, then the latency (the endpoint buffer, in frames)
/// and the glitches this thread counted. NULL: nothing (r1 `perf-null`).
extern "system" fn get_performance_data(this: nt_types::Ptr, out: nt_types::Ptr) {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    let e = this - VT_XA;
    if out == 0 || xh(sel::PERF, &[id(e), out]) != S_OK {
        return;
    }
    let latency = if ld(w!(e, master)) != 0 { ld(w!(e, capacity)) as u32 } else { 0 };
    let perf = GuestPtr::<PerformanceData>::new(out);
    field!(perf, PerformanceData.current_latency_in_samples).write(latency);
    field!(perf, PerformanceData.glitches_since_engine_started).write(ld32(w!(e, glitches)));
}

/// `void SetDebugConfiguration(...)`: accepted and ignored, NULL included
/// (r1 `debug-config`; FAudio's Release build compiles its own out, D558
/// item 9).
extern "system" fn set_debug_configuration(_this: nt_types::Ptr, _config: nt_types::Ptr, _reserved: nt_types::Ptr) {}
