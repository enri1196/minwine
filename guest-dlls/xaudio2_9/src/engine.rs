//! IXAudio2 (with its IUnknown and IXAudio2Extension pointers, D554 item
//! 3), the engine's processing thread (D550 items 2 and 6) and the engine
//! callbacks' list.
//!
//! **The object** is a heap block of [`SIZE`] bytes; its words are read and
//! written atomically at the offsets below (several threads use it).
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
use xaudio2::guid::{self, Guid};
use xaudio2::hr::*;

use guest_common::field;
use nt_types::abi::{PerformanceData, Plain, WaveFormatEx, WaveFormatExtensible};
use nt_types::window::xaudio2::{self as sel, MasterAnswer};

use crate::base::{self, method, release, x, xh};
use crate::com::CoTaskBlock;
use crate::imports::{self as k, HeapBlock};
use crate::ptr::{
    self, GuestPtr, call1, call2, call3, call9, fetch_add_u32, load_u32, load_u64, read_u16, read_u32, read_u64,
    store_u32, store_u64, write_u32, write_u64,
};
use crate::{com, f, voice};

pub const SIZE: u64 = 528;
const VT_XA: u64 = 0;
const VT_UNK: u64 = 8;
const VT_EXT: u64 = 16;
const REFS: u64 = 24;
pub const ID: u64 = 32;
const PROCESSOR: u64 = 40;
const FLAGS: u64 = 48;
const TID: u64 = 56;
const THREAD: u64 = 64;
const CMD_EVENT: u64 = 72;
const CMD_FN: u64 = 80;
const CMD_ARG: u64 = 88;
const CMD_RESULT: u64 = 96;
const CMD_SEQ: u64 = 104;
const CMD_DONE: u64 = 112;
const CMD_LOCK: u64 = 120;
const READY: u64 = 128;
const CLIENT: u64 = 136;
const RENDER: u64 = 144;
const BUF_EVENT: u64 = 152;
const CAPACITY: u64 = 160;
const QUANTUM: u64 = 168;
pub const MASTER: u64 = 176;
const RUNNING: u64 = 184;
const STARTED: u64 = 192;
const IN_PASS: u64 = 200;
const QUIT: u64 = 208;
const MASTER_PENDING: u64 = 216;
const CB_LOCK: u64 = 224;
const CB_COUNT: u64 = 232;
const ENUMERATOR: u64 = 240;
/// The passes that found the endpoint buffer empty while running, and
/// whether the buffer was filled since the client started (D558 item 8).
const GLITCHES: u64 = 248;
const PRIMED: u64 = 252;
const CBS: u64 = 256;
/// The most engine callbacks registered at once.
const MAX_CALLBACKS: u64 = 32;
/// The mastering voice's endpoint went (D561): OnCriticalError was made
/// and no pass runs until the voice is destroyed.
const LOST: u64 = 512;

const QUIT_ASKED: u32 = 1;
const QUIT_IN_CALLBACK: u32 = 2;

const AC_INITIALIZE: usize = 3;
const AC_GET_BUFFER_SIZE: usize = 4;
const AC_GET_CURRENT_PADDING: usize = 6;
const AC_GET_MIX_FORMAT: usize = 8;
const AC_START: usize = 10;
const AC_STOP: usize = 11;
const AC_SET_EVENT_HANDLE: usize = 13;
const AC_GET_SERVICE: usize = 14;
const RC_GET_BUFFER: usize = 3;
const RC_RELEASE_BUFFER: usize = 4;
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
    let old = load_u64(e + MASTER);
    store_u64(e + MASTER, obj);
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
    load_u64(e + ID)
}

/// Is the caller the engine's thread, inside a pass (so inside a callback)?
pub fn in_callback(e: u64) -> bool {
    load_u32(e + IN_PASS) != 0 && load_u64(e + TID) == u64::from(k::GetCurrentThreadId())
}

fn on_thread(e: u64) -> bool {
    load_u64(e + TID) == u64::from(k::GetCurrentThreadId())
}

// ------------------------------------------------------------ creation

/// XAudio2Create and XAudio2CreateWithVersionInfo (D554 item 2).
pub fn create(out: u64, flags: u32, processor: u32) -> u32 {
    if out == 0 || xaudio2::voice::create_flags(flags).is_err() {
        return XAUDIO2_E_INVALID_CALL;
    }
    let Some(engine) = HeapBlock::new_zeroed(SIZE) else {
        return E_OUTOFMEMORY;
    };
    let e = engine.addr();
    store_u64(e + VT_XA, VT_XAUDIO2.load(Ordering::Acquire));
    store_u64(e + VT_UNK, VT_UNKNOWN.load(Ordering::Acquire));
    store_u64(e + VT_EXT, VT_EXTENSION.load(Ordering::Acquire));
    store_u32(e + REFS, 1);
    store_u64(e + PROCESSOR, u64::from(processor));
    store_u64(e + FLAGS, u64::from(flags));
    store_u32(e + RUNNING, 1);
    let (h, eid) = x(sel::ENGINE_CREATE, &[u64::from(flags), u64::from(processor), e]);
    if h != S_OK {
        return h;
    }
    store_u64(e + ID, u64::from(eid));
    let cmd = k::CreateEventW(0, 0, 0, 0);
    let buf = k::CreateEventW(0, 0, 0, 0);
    store_u64(e + CMD_EVENT, cmd);
    store_u64(e + BUF_EVENT, buf);
    let thread = if cmd != 0 && buf != 0 { k::CreateThread(0, 0, f!(engine_thread), e, 0, 0) } else { 0 };
    if thread == 0 {
        base::log(&[b"xaudio2: the engine thread could not start; XAudio2Create failed"]);
        xh(sel::ENGINE_RELEASE, &[u64::from(eid)]);
        close(cmd);
        close(buf);
        return E_FAIL;
    }
    k::SetThreadPriority(thread, THREAD_PRIORITY_HIGHEST);
    store_u64(e + THREAD, thread);
    loop {
        let r = load_u32(e + READY);
        if r != 0 {
            break;
        }
        let mut v = 0u32;
        k::RtlWaitOnAddress(e + READY, ptr::addr_of(&mut v), 4, 0);
    }
    if load_u32(e + READY) != 1 {
        // The thread released the engine and ended.
        k::WaitForSingleObject(thread, QUIT_WAIT_MS);
        close(thread);
        close(cmd);
        close(buf);
        return E_FAIL;
    }
    // The program's until its last `Release` (or the engine thread's, for a
    // release from inside a callback): [`free`] takes it back.
    write_u64(out, engine.into_raw());
    S_OK
}

fn close(h: u64) {
    if h != 0 {
        k::CloseHandle(h);
    }
}

fn ready(e: u64, v: u32) {
    store_u32(e + READY, v);
    k::RtlWakeAddressAll(e + READY);
}

/// The engine's processing thread (see the module docs).
extern "system" fn engine_thread(e: u64) -> u32 {
    store_u64(e + TID, u64::from(k::GetCurrentThreadId()));
    let enumerator = match com::init() {
        Ok(en) => en,
        Err(_) => {
            base::log(&[b"xaudio2: COM or mmdevapi is not available to the engine thread; XAudio2Create failed"]);
            xh(sel::ENGINE_RELEASE, &[id(e)]);
            ready(e, 2);
            return 0;
        }
    };
    store_u64(e + ENUMERATOR, enumerator);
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
        let handles = [load_u64(e + CMD_EVENT), load_u64(e + BUF_EVENT)];
        // A lost client's event is not waited on (it may never or always
        // be set).
        let n = if load_u64(e + CLIENT) != 0 && load_u32(e + LOST) == 0 { 2 } else { 1 };
        k::WaitForMultipleObjects(n, handles.as_ptr() as u64, 0, u32::MAX);
        let seq = load_u32(e + CMD_SEQ);
        if seq != load_u32(e + CMD_DONE) {
            let r = call2(load_u64(e + CMD_FN), e, load_u64(e + CMD_ARG));
            store_u64(e + CMD_RESULT, r);
            store_u32(e + CMD_DONE, seq);
            k::RtlWakeAddressAll(e + CMD_DONE);
        }
        if load_u32(e + QUIT) == 0 && load_u32(e + STARTED) != 0 && load_u32(e + LOST) == 0 {
            fill(e);
        }
        after_pass(e);
        if load_u32(e + QUIT) != 0 {
            break;
        }
    }
    // The engine ends: the client (its stream drains, D531), the mastering
    // voice's object, then FAudio, outside any pass (D550 item 9).
    release_client(e);
    voice::free(load_u64(e + MASTER));
    set_master(e, 0);
    xh(sel::ENGINE_RELEASE, &[id(e)]);
    com::uninit(enumerator);
    if load_u32(e + QUIT) == QUIT_IN_CALLBACK {
        // Released from inside a callback: nobody waits for the thread.
        close(load_u64(e + THREAD));
        close(load_u64(e + CMD_EVENT));
        close(load_u64(e + BUF_EVENT));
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
    k::RtlAcquireSRWLockExclusive(e + CMD_LOCK);
    store_u64(e + CMD_FN, f);
    store_u64(e + CMD_ARG, arg);
    let seq = load_u32(e + CMD_SEQ).wrapping_add(1);
    store_u32(e + CMD_SEQ, seq);
    k::SetEvent(load_u64(e + CMD_EVENT));
    // A thread a callback ended (ExitThread inside a callback) runs no
    // command: wait in slices and give up when it is gone.
    let slice: i64 = -500_000;
    let mut r = u64::from(E_FAIL);
    loop {
        let mut d = load_u32(e + CMD_DONE);
        if d == seq {
            r = load_u64(e + CMD_RESULT);
            break;
        }
        if thread_ended(e) {
            break;
        }
        k::RtlWaitOnAddress(e + CMD_DONE, ptr::addr_of(&mut d), 4, core::ptr::from_ref(&slice) as u64);
    }
    k::RtlReleaseSRWLockExclusive(e + CMD_LOCK);
    r
}

/// Has the engine thread ended?
fn thread_ended(e: u64) -> bool {
    let t = load_u64(e + THREAD);
    t != 0 && k::WaitForSingleObject(t, 0) == 0
}

/// Passes for as many whole quanta as the client's buffer has room for.
fn fill(e: u64) {
    let (client, render) = (load_u64(e + CLIENT), load_u64(e + RENDER));
    let (capacity, quantum) = (load_u64(e + CAPACITY), load_u64(e + QUANTUM));
    if client == 0 || render == 0 || quantum == 0 {
        return;
    }
    let mut padding = 0u32;
    let h = call2(method(client, AC_GET_CURRENT_PADDING), client, ptr::addr_of(&mut padding)) as u32;
    if h != S_OK {
        lost_if_invalidated(e, h);
        return;
    }
    if padding == 0 && load_u32(e + PRIMED) != 0 {
        fetch_add_u32(e + GLITCHES, 1);
    }
    store_u32(e + PRIMED, 1);
    // One quantum per buffer and per PASS: a callback that stops or
    // releases the engine ends the passes at once (r1
    // `lifetime-cb-passes-after-release 0`).
    for _ in 0..capacity.saturating_sub(u64::from(padding)) / quantum {
        if load_u32(e + QUIT) != 0 || load_u32(e + RUNNING) == 0 || load_u32(e + MASTER_PENDING) != 0 {
            return;
        }
        let mut data = 0u64;
        let h = call3(method(render, RC_GET_BUFFER), render, quantum, ptr::addr_of(&mut data)) as u32;
        if h != S_OK || data == 0 {
            lost_if_invalidated(e, h);
            return;
        }
        store_u32(e + IN_PASS, 1);
        let h = xh(sel::PASS, &[id(e), data, 1]);
        store_u32(e + IN_PASS, 0);
        let flags = if failed(h) { AUDCLNT_BUFFERFLAGS_SILENT } else { 0 };
        call3(method(render, RC_RELEASE_BUFFER), render, quantum, flags);
    }
}

/// The client answered `h`: on `AUDCLNT_E_DEVICE_INVALIDATED`, the
/// mastering voice's endpoint is gone (D561): OnCriticalError once on each
/// registered engine callback, made as from inside a pass (so a Release or
/// DestroyVoice there is deferred, D550 item 7), then no more passes.
fn lost_if_invalidated(e: u64, h: u32) {
    if h != wasapi::hr::AUDCLNT_E_DEVICE_INVALIDATED || load_u32(e + LOST) != 0 {
        return;
    }
    store_u32(e + LOST, 1);
    store_u32(e + IN_PASS, 1);
    engine_callbacks(e, xaudio2::slots::callback::CRITICAL_ERROR, u64::from(XAUDIO2_E_DEVICE_INVALIDATED));
    store_u32(e + IN_PASS, 0);
}

/// After a pass or a command: what a callback deferred, and the client
/// started exactly while the engine runs (D554 item 6).
fn after_pass(e: u64) {
    if load_u32(e + MASTER_PENDING) != 0 {
        store_u32(e + MASTER_PENDING, 0);
        cmd_master_destroy(e, 0);
    }
    let client = load_u64(e + CLIENT);
    let want = client != 0 && load_u32(e + RUNNING) != 0 && load_u32(e + QUIT) == 0 && load_u32(e + LOST) == 0;
    let started = load_u32(e + STARTED) != 0;
    if want && !started {
        store_u32(e + STARTED, 1);
        fill(e);
        call1(method(client, AC_START), client);
    } else if !want && started {
        store_u32(e + STARTED, 0);
        store_u32(e + PRIMED, 0);
        if client != 0 {
            call1(method(client, AC_STOP), client);
        }
    }
}

fn release_client(e: u64) {
    let client = load_u64(e + CLIENT);
    if client != 0 && load_u32(e + STARTED) != 0 {
        call1(method(client, AC_STOP), client);
    }
    store_u32(e + STARTED, 0);
    release(load_u64(e + RENDER));
    release(client);
    store_u64(e + RENDER, 0);
    store_u64(e + CLIENT, 0);
}

// ------------------------------------------------------------ the mastering voice

/// CreateMasteringVoice's request, on the caller's stack.
#[repr(C)]
struct MasterRequest {
    device: u64,
    flags: u64,
    channels: u64,
    rate: u64,
    out: u64,
}

/// On the engine thread: the client, the FAudio voice, the client's
/// format and buffer, the voice's object.
extern "system" fn cmd_master_create(e: u64, req: u64) -> u64 {
    let (device, flags, channels, rate, out) =
        (read_u64(req), read_u64(req + 8), read_u64(req + 16), read_u64(req + 24), read_u64(req + 32));
    if load_u64(e + MASTER) != 0 {
        return u64::from(XAUDIO2_E_INVALID_CALL);
    }
    let enumerator = load_u64(e + ENUMERATOR);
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
    let h = call2(method(client, AC_GET_MIX_FORMAT), client, ptr::addr_of(&mut raw)) as u32;
    // The format is this call's to free.
    let Some(mix) = CoTaskBlock::from_raw(raw).filter(|_| h == S_OK) else {
        release(client);
        return u64::from(E_FAIL);
    };
    let (mix_channels, mix_rate) = (u64::from(read_u16(mix.addr() + 2)), u64::from(read_u32(mix.addr() + 4)));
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
    let mut h =
        call9(method(client, AC_INITIALIZE), [client, 0, STREAM_FLAGS, hns, 0, fmt.as_ptr() as u64, 0, 0, 0]) as u32;
    let mut capacity = 0u32;
    if h == S_OK {
        h = call2(method(client, AC_GET_BUFFER_SIZE), client, ptr::addr_of(&mut capacity)) as u32;
    }
    if h == S_OK {
        h = call2(method(client, AC_SET_EVENT_HANDLE), client, load_u64(e + BUF_EVENT)) as u32;
    }
    let mut render = 0u64;
    if h == S_OK {
        h = call3(
            method(client, AC_GET_SERVICE),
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
    store_u64(e + CLIENT, client);
    store_u64(e + RENDER, render);
    store_u64(e + CAPACITY, u64::from(capacity));
    store_u64(e + QUANTUM, quantum);
    set_master(e, obj);
    write_u64(out, obj);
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
extern "system" fn cmd_master_destroy(e: u64, _arg: u64) -> u64 {
    let m = load_u64(e + MASTER);
    if m == 0 {
        return 0;
    }
    if xh(sel::VOICE_DESTROY, &[voice::id(m)]) != S_OK {
        return 0;
    }
    release_client(e);
    set_master(e, 0);
    store_u32(e + LOST, 0);
    voice::free(m);
    0
}

/// The mastering voice's DestroyVoice (from `voice`).
pub fn destroy_master(e: u64) {
    if in_callback(e) {
        store_u32(e + MASTER_PENDING, 1);
    } else {
        run(e, f!(cmd_master_destroy), 0);
    }
}

extern "system" fn cmd_start(e: u64, _arg: u64) -> u64 {
    if load_u32(e + LOST) != 0 {
        // D561: the lost endpoint's engine does not start (to check).
        return u64::from(XAUDIO2_E_DEVICE_INVALIDATED);
    }
    let h = xh(sel::ENGINE_START, &[id(e)]);
    if h == S_OK {
        store_u32(e + RUNNING, 1);
        if load_u32(e + IN_PASS) == 0 {
            after_pass(e);
        }
    }
    u64::from(h)
}

extern "system" fn cmd_stop(e: u64, _arg: u64) -> u64 {
    xh(sel::ENGINE_STOP, &[id(e)]);
    store_u32(e + RUNNING, 0);
    if load_u32(e + IN_PASS) == 0 {
        after_pass(e);
    }
    0
}

// ------------------------------------------------------------ IUnknown

fn engine_qi(e: u64, iid: u64, out: u64) -> u32 {
    if out == 0 {
        return XAUDIO2_E_INVALID_CALL;
    }
    let mut want: Guid = [0; 16];
    want.copy_from_slice(ptr::bytes(iid, 16));
    let at = if want == guid::IID_IXAUDIO2 {
        e + VT_XA
    } else if want == guid::IID_IUNKNOWN {
        e + VT_UNK
    } else if want == guid::IID_IXAUDIO2_EXTENSION {
        e + VT_EXT
    } else {
        write_u64(out, 0);
        return E_NOINTERFACE;
    };
    fetch_add_u32(e + REFS, 1);
    write_u64(out, at);
    S_OK
}

fn engine_add_ref(e: u64) -> u32 {
    fetch_add_u32(e + REFS, 1) + 1
}

fn engine_release(e: u64) -> u32 {
    let n = fetch_add_u32(e + REFS, u32::MAX).wrapping_sub(1);
    if n != 0 {
        return n;
    }
    if on_thread(e) {
        // From a callback (D550 item 7): the thread ends the engine after
        // its pass.
        store_u32(e + QUIT, QUIT_IN_CALLBACK);
        return 0;
    }
    let thread = load_u64(e + THREAD);
    if thread_ended(e) {
        // A callback ended the thread (ExitThread): nothing ended the
        // engine, so this thread does.
        release_client(e);
        voice::free(load_u64(e + MASTER));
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
    close(load_u64(e + CMD_EVENT));
    close(load_u64(e + BUF_EVENT));
    free(e);
    0
}

/// Free the ended engine `e`'s object, which [`create`] made.
fn free(e: u64) {
    drop(HeapBlock::from_raw(e));
}

extern "system" fn cmd_quit(e: u64, _arg: u64) -> u64 {
    store_u32(e + QUIT, QUIT_ASKED);
    0
}

extern "system" fn qi(this: u64, iid: u64, out: u64) -> u32 {
    engine_qi(this - VT_XA, iid, out)
}
extern "system" fn add_ref(this: u64) -> u32 {
    engine_add_ref(this - VT_XA)
}
extern "system" fn release_m(this: u64) -> u32 {
    engine_release(this - VT_XA)
}
extern "system" fn unk_qi(this: u64, iid: u64, out: u64) -> u32 {
    engine_qi(this - VT_UNK, iid, out)
}
extern "system" fn unk_add_ref(this: u64) -> u32 {
    engine_add_ref(this - VT_UNK)
}
extern "system" fn unk_release(this: u64) -> u32 {
    engine_release(this - VT_UNK)
}
extern "system" fn ext_qi(this: u64, iid: u64, out: u64) -> u32 {
    engine_qi(this - VT_EXT, iid, out)
}
extern "system" fn ext_add_ref(this: u64) -> u32 {
    engine_add_ref(this - VT_EXT)
}
extern "system" fn ext_release(this: u64) -> u32 {
    engine_release(this - VT_EXT)
}

/// `void GetProcessingQuantum(UINT32 *num, UINT32 *den)`: 1/100 s (r1
/// `ext-quantum 1 100`); with `XAUDIO2_1024_QUANTUM`, 1024/48000 (to
/// check, D554 item 2).
extern "system" fn get_processing_quantum(this: u64, num: u64, den: u64) {
    let e = this - VT_EXT;
    let (n, d) = if load_u64(e + FLAGS) & u64::from(XAUDIO2_1024_QUANTUM) != 0 { (1024, 48_000) } else { (1, 100) };
    write_u32(num, n);
    write_u32(den, d);
}

/// `void GetProcessor(XAUDIO2_PROCESSOR *)`: the creation's.
extern "system" fn get_processor(this: u64, out: u64) {
    write_u32(out, load_u64(this - VT_EXT + PROCESSOR) as u32);
}

// ------------------------------------------------------------ IXAudio2

extern "system" fn register(this: u64, cb: u64) -> u32 {
    let e = this - VT_XA;
    if cb == 0 || in_callback(e) {
        return XAUDIO2_E_INVALID_CALL;
    }
    k::RtlAcquireSRWLockExclusive(e + CB_LOCK);
    let slots = (0..MAX_CALLBACKS).map(|i| e + CBS + 8 * i);
    let mut h = S_OK;
    if !slots.clone().any(|s| load_u64(s) == cb) {
        match slots.clone().find(|&s| load_u64(s) == 0) {
            Some(s) => {
                store_u64(s, cb);
                fetch_add_u32(e + CB_COUNT, 1);
            }
            None => h = E_OUTOFMEMORY,
        }
    }
    k::RtlReleaseSRWLockExclusive(e + CB_LOCK);
    xh(sel::ENGINE_EVENTS, &[id(e), u64::from(load_u32(e + CB_COUNT) != 0)]);
    h
}

extern "system" fn unregister(this: u64, cb: u64) {
    let e = this - VT_XA;
    if cb == 0 {
        return;
    }
    // From a callback the walk holds the lock shared on this thread, and
    // other writers wait for it: the entry goes at once, without the lock.
    let inside = in_callback(e);
    if !inside {
        k::RtlAcquireSRWLockExclusive(e + CB_LOCK);
    }
    for i in 0..MAX_CALLBACKS {
        let s = e + CBS + 8 * i;
        if load_u64(s) == cb {
            store_u64(s, 0);
            fetch_add_u32(e + CB_COUNT, u32::MAX);
        }
    }
    if !inside {
        k::RtlReleaseSRWLockExclusive(e + CB_LOCK);
    }
    xh(sel::ENGINE_EVENTS, &[id(e), u64::from(load_u32(e + CB_COUNT) != 0)]);
}

/// The engine callbacks' walk, on the engine thread inside its pass
/// (from [`crate::thunk`]): `slot` of IXAudio2EngineCallback.
pub fn engine_callbacks(e: u64, slot: usize, error: u64) {
    k::RtlAcquireSRWLockShared(e + CB_LOCK);
    for i in 0..MAX_CALLBACKS {
        let cb = load_u64(e + CBS + 8 * i);
        if cb == 0 {
            continue;
        }
        if slot == xaudio2::slots::callback::CRITICAL_ERROR {
            call2(method(cb, slot), cb, error);
        } else {
            call1(method(cb, slot), cb);
        }
    }
    k::RtlReleaseSRWLockShared(e + CB_LOCK);
}

/// `HRESULT CreateSourceVoice(IXAudio2SourceVoice **, const WAVEFORMATEX *,
/// UINT32 Flags, float MaxFrequencyRatio, IXAudio2VoiceCallback *, const
/// XAUDIO2_VOICE_SENDS *, const XAUDIO2_EFFECT_CHAIN *)`.
extern "system" fn create_source_voice(
    this: u64,
    out: u64,
    format: u64,
    flags: u32,
    max_ratio: f32,
    callback: u64,
    sends: u64,
    chain: u64,
) -> u32 {
    voice::create_source(this - VT_XA, out, format, flags, max_ratio, callback, sends, chain)
}

/// `HRESULT CreateSubmixVoice(IXAudio2SubmixVoice **, UINT32
/// InputChannels, UINT32 InputSampleRate, UINT32 Flags, UINT32
/// ProcessingStage, const XAUDIO2_VOICE_SENDS *, const
/// XAUDIO2_EFFECT_CHAIN *)` (D558 item 1).
#[allow(clippy::too_many_arguments)]
extern "system" fn create_submix_voice(
    this: u64,
    out: u64,
    channels: u32,
    rate: u32,
    flags: u32,
    stage: u32,
    sends: u64,
    chain: u64,
) -> u32 {
    voice::create_submix(this - VT_XA, out, channels, rate, flags, stage, sends, chain)
}

/// `HRESULT CreateMasteringVoice(IXAudio2MasteringVoice **, UINT32
/// InputChannels, UINT32 InputSampleRate, UINT32 Flags, LPCWSTR
/// szDeviceId, const XAUDIO2_EFFECT_CHAIN *, AUDIO_STREAM_CATEGORY)`
/// (D554 item 5).
extern "system" fn create_mastering_voice(
    this: u64,
    out: u64,
    channels: u32,
    rate: u32,
    flags: u32,
    device: u64,
    chain: u64,
    category: u32,
) -> u32 {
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
    if load_u64(e + MASTER) != 0 {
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
        match wasapi::id::parse(|i| ptr::read_u16(device + 2 * i as u64)) {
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
    let m = load_u64(e + MASTER);
    let hc = xh(sel::CHAIN, &[voice::id(m), fx.at(), fx.count()]);
    if hc != S_OK {
        run(e, f!(cmd_master_destroy), 0);
        write_u64(out, 0);
    }
    hc
}

extern "system" fn start_engine(this: u64) -> u32 {
    run(this - VT_XA, f!(cmd_start), 0) as u32
}

extern "system" fn stop_engine(this: u64) {
    run(this - VT_XA, f!(cmd_stop), 0);
}

extern "system" fn commit_changes(this: u64, set: u32) -> u32 {
    xh(sel::COMMIT, &[id(this - VT_XA), u64::from(set)])
}

/// `void GetPerformanceData(XAUDIO2_PERFORMANCE_DATA *)` (D558 item 8):
/// the runtime's fields, then the latency (the endpoint buffer, in frames)
/// and the glitches this thread counted. NULL: nothing (r1 `perf-null`).
extern "system" fn get_performance_data(this: u64, out: u64) {
    let e = this - VT_XA;
    if out == 0 || xh(sel::PERF, &[id(e), out]) != S_OK {
        return;
    }
    let latency = if load_u64(e + MASTER) != 0 { load_u64(e + CAPACITY) as u32 } else { 0 };
    let perf = GuestPtr::<PerformanceData>::new(out);
    field!(perf, PerformanceData.current_latency_in_samples).write(latency);
    field!(perf, PerformanceData.glitches_since_engine_started).write(load_u32(e + GLITCHES));
}

/// `void SetDebugConfiguration(...)`: accepted and ignored, NULL included
/// (r1 `debug-config`; FAudio's Release build compiles its own out, D558
/// item 9).
extern "system" fn set_debug_configuration(_this: u64, _config: u64, _reserved: u64) {}
