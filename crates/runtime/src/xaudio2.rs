//! Window-bridge operation 115, XAUDIO2 (M9 Task 34, D550, D554):
//! `xaudio2_9.dll`'s private `xaudio2-service-bridge` to FAudio's core
//! (`sys::faudio`). Like 112 to 114 it gives the calling thread no message
//! queue.
//!
//! **Tables.** The process's engines and voices live in slot and
//! generation tables; the guest sees their ids only, never a native
//! pointer. Program pointers (callback objects, buffer contexts, the
//! facade's engine object) are opaque values the host never dereferences.
//!
//! **The pass and the callbacks** (D550 item 6). Each engine's thread,
//! made by the facade, registers one callback context (D232) for the
//! facade's thunk (`THREAD_REGISTER`) and runs `PASS` inside its own gate
//! call. FAudio's voice and engine callbacks fire inside the pass, reach
//! [`voice_sink`] and [`engine_sink`] through `sys`'s trampolines, and are
//! made as nested guest calls on the same thread: `thunk(kind, object, a,
//! b)`. A guest exit or thread exit inside a callback stops the remaining
//! callbacks (FAudio finishes its pass without them) and leaves the gate
//! call with that exit.
//!
//! **Locks** (D550 item 8). `engines` and `voices` are held only to read
//! or change the tables, never across a FAudio call that can call back, a
//! guest callback or a guest copy. An engine's `pass` (its mastering voice)
//! is taken only by the engine's own thread (the facade makes the mastering
//! voice, runs the passes and releases the engine there), so no thread
//! waits on it. `routes` and `deferred` are leaves.
//!
//! **Calls from a callback** (D550 item 7, D554 item 9): on the engine's
//! thread during its pass, DestroyVoice of a source voice takes the voice
//! out of the tables and its callbacks at once and destroys it after the
//! pass; CreateMasteringVoice, CreateSourceVoice, a mastering voice's
//! destruction and the engine's release answer `XAUDIO2_E_INVALID_CALL`
//! here (the facade defers the last two itself).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use nt_types::window::xaudio2 as sel;
use sys::entry::{GuestReturn, Win64CallFrame};
use sys::faudio::{BufferRegion, Engine, EngineEvent, MasteringVoice, Sends, SourceFormat, SourceVoice, VoiceEvent};
use sys::gate::GateResult;
use xaudio2::flags::{XAUDIO2_VOICE_NOPITCH, XAUDIO2_VOICE_NOSAMPLESPLAYED};
use xaudio2::hr::{E_FAIL, E_INVALIDARG, E_NOTIMPL, E_OUTOFMEMORY, S_OK, XAUDIO2_E_INVALID_CALL};
use xaudio2::layout::{self, Buffer};
use xaudio2::limits::XAUDIO2_MAX_VOLUME_LEVEL;
use xaudio2::slots::callback as cb;

use crate::callbacks::CallbackContext;
use crate::{Runtime, dispatch::lock, threads, vm::Host};

/// A selector's answer: the value (an HRESULT and its high half), or how
/// the gate call ends (a guest exit inside a callback).
type Answer = Result<u64, GateResult>;

fn answer(h: u32, value: u32) -> u64 {
    u64::from(h) | u64::from(value) << 32
}

fn fail(h: u32) -> Answer {
    Ok(answer(h, 0))
}

/// The most engines or voices a process has at once (a slot index fits 16
/// bits).
const MAX_SLOTS: usize = 4096;
/// The most quanta one PASS runs.
const MAX_QUANTA: u64 = 64;
/// The restriction a buffer that is not readable at submit writes (D551).
const UNREADABLE: &str = "xaudio2-unreadable-buffer";

/// A slot and generation table: ids are `index + 1` in the low 16 bits
/// and a non-zero generation in the high 16.
struct Table<T> {
    slots: Vec<(u16, Option<T>)>,
}

impl<T> Default for Table<T> {
    fn default() -> Self {
        Table { slots: Vec::new() }
    }
}

impl<T> Table<T> {
    fn split(id: u32) -> Option<(usize, u16)> {
        let index = (id & 0xFFFF) as usize;
        let generation = (id >> 16) as u16;
        (index != 0 && generation != 0).then(|| (index - 1, generation))
    }

    /// The id the next insert gets, without inserting.
    fn next_id(&self) -> Option<u32> {
        let index = match self.slots.iter().position(|s| s.1.is_none()) {
            Some(i) => i,
            None if self.slots.len() < MAX_SLOTS => self.slots.len(),
            None => return None,
        };
        let generation = self.slots.get(index).map_or(1, |s| s.0.wrapping_add(1).max(1));
        Some((index as u32 + 1) | u32::from(generation) << 16)
    }

    /// Insert at the id [`Self::next_id`] gave (the caller holds the lock
    /// in between).
    fn insert_at(&mut self, id: u32, v: T) {
        let (index, generation) = Self::split(id).expect("an id next_id made");
        if index == self.slots.len() {
            self.slots.push((generation, Some(v)));
        } else {
            self.slots[index] = (generation, Some(v));
        }
    }

    fn get(&self, id: u32) -> Option<&T> {
        let (index, generation) = Self::split(id)?;
        self.slots.get(index).filter(|s| s.0 == generation).and_then(|s| s.1.as_ref())
    }

    fn remove(&mut self, id: u32) -> Option<T> {
        let (index, generation) = Self::split(id)?;
        self.slots.get_mut(index).filter(|s| s.0 == generation).and_then(|s| s.1.take())
    }

    fn ids(&self) -> Vec<u32> {
        self.slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.1.is_some())
            .map(|(i, s)| (i as u32 + 1) | u32::from(s.0) << 16)
            .collect()
    }
}

/// The mastering voice and the pass's buffers.
struct Pass {
    voice: MasteringVoice,
    staging: Vec<f32>,
    bytes: Vec<u8>,
}

/// One engine, shared by the tables and a pass in progress.
struct EngineShared {
    engine: Engine,
    /// The facade's engine object: the thunk's argument for engine
    /// callbacks.
    object: u64,
    /// The facade has engine callbacks to call (ENGINE_EVENTS).
    events: AtomicBool,
    /// The engine thread's tid and callback context (THREAD_REGISTER).
    thread: Mutex<Option<(u32, Arc<CallbackContext>)>>,
    /// Taken only by the engine's own thread (see the module docs).
    pass: Mutex<Option<Pass>>,
    /// The thread running a pass, 0 when none.
    pass_tid: AtomicU32,
    /// The mastering voice's id, 0 when none.
    master: AtomicU32,
    /// Voice id to the program's IXAudio2VoiceCallback (only voices that
    /// have one, and only while they live).
    routes: Mutex<HashMap<u32, u64>>,
    /// Source voices destroyed from a callback, dropped after the pass.
    deferred: Mutex<Vec<Arc<SourceVoice>>>,
}

enum Kind {
    Master,
    Source(Arc<SourceVoice>),
}

struct VoiceEntry {
    engine: u32,
    kind: Kind,
    /// What GetVoiceDetails reports.
    flags: u32,
    channels: u32,
    rate: u32,
    block_align: u32,
}

/// The process's XAudio2 state, made at the first call.
#[derive(Default)]
pub(crate) struct XAudio2State {
    engines: Mutex<Table<Arc<EngineShared>>>,
    voices: Mutex<Table<VoiceEntry>>,
    noted: Mutex<HashSet<&'static str>>,
}

impl std::fmt::Debug for XAudio2State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("XAudio2State").finish_non_exhaustive()
    }
}

// ------------------------------------------------------------ the pass

/// The pass in progress on this thread.
struct PassCtx {
    engine: Arc<EngineShared>,
    callback: Arc<CallbackContext>,
    /// A callback ended the thread or the process: no callback after it.
    ended: Cell<Option<GuestReturn>>,
    failures: RefCell<Vec<String>>,
}

thread_local! {
    static PASS: RefCell<Option<Rc<PassCtx>>> = const { RefCell::new(None) };
}

fn current_pass() -> Option<Rc<PassCtx>> {
    PASS.with(|p| p.borrow().clone())
}

impl PassCtx {
    /// `thunk(kind, object, a, b)` as a nested guest call on this thread.
    fn call(&self, kind: u64, object: u64, a: u64, b: u64) {
        if self.ended.get().is_some() {
            return;
        }
        let frame = match Win64CallFrame::new(&[kind, object, a, b]) {
            Ok(f) => f,
            Err(e) => return self.failures.borrow_mut().push(format!("xaudio2: callback frame: {e:?}")),
        };
        match self.callback.invoke(&frame) {
            Ok(GuestReturn::Returned(_)) => {}
            Ok(end) => self.ended.set(Some(end)),
            Err(e) => self.failures.borrow_mut().push(format!("xaudio2: callback {kind:#x} not delivered: {e}")),
        }
    }
}

/// FAudio's voice events, on the pass's thread (D550 item 6). Outside a
/// pass FAudio makes none (D550's context); one would be dropped.
fn voice_sink(user: u64, event: VoiceEvent) {
    let Some(ctx) = current_pass() else { return };
    let Some(object) = lock(&ctx.engine.routes).get(&(user as u32)).copied() else { return };
    let (kind, a, b) = match event {
        VoiceEvent::PassStart { bytes_required } => (cb::VOICE_PASS_START, u64::from(bytes_required), 0),
        VoiceEvent::PassEnd => (cb::VOICE_PASS_END, 0, 0),
        VoiceEvent::StreamEnd => (cb::STREAM_END, 0, 0),
        VoiceEvent::BufferStart { context } => (cb::BUFFER_START, context, 0),
        VoiceEvent::BufferEnd { context } => (cb::BUFFER_END, context, 0),
        VoiceEvent::LoopEnd { context } => (cb::LOOP_END, context, 0),
        VoiceEvent::Error { context, error } => (cb::VOICE_ERROR, context, u64::from(error)),
    };
    ctx.call(kind as u64, object, a, b);
}

/// FAudio's engine events: the facade's own list of the program's engine
/// callbacks, walked by its thunk (D550 item 6).
fn engine_sink(_user: u64, event: EngineEvent) {
    let Some(ctx) = current_pass() else { return };
    if !ctx.engine.events.load(Ordering::Acquire) {
        return;
    }
    let (kind, a) = match event {
        EngineEvent::PassStart => (cb::PASS_START, 0),
        EngineEvent::PassEnd => (cb::PASS_END, 0),
        EngineEvent::CriticalError { error } => (cb::CRITICAL_ERROR, u64::from(error)),
    };
    ctx.call(sel::ENGINE_KIND + kind as u64, ctx.engine.object, a, 0);
}

// ------------------------------------------------------------ the selectors

/// What a selector needs from the runtime.
struct Env<'a> {
    mem: &'a dyn guest_mem::GuestMemory,
    tid: u32,
    log: &'a dyn Fn(&str),
    register: &'a dyn Fn(u64, u64) -> Result<CallbackContext, nt_types::NtStatus>,
}

fn id(v: u64) -> u32 {
    u32::try_from(v).unwrap_or(0)
}

fn f32_arg(v: u64) -> f32 {
    f32::from_bits(v as u32)
}

impl XAudio2State {
    fn engine(&self, v: u64) -> Option<Arc<EngineShared>> {
        lock(&self.engines).get(id(v)).cloned()
    }

    fn note(&self, row: &'static str, line: &str, env: &Env) {
        if lock(&self.noted).insert(row) {
            (env.log)(line);
        }
    }

    fn call(&self, a: &[u64; 12], env: &Env) -> Answer {
        match a[0] {
            sel::ENGINE_CREATE => self.engine_create(a),
            sel::ENGINE_RELEASE => self.engine_release(a, env),
            sel::ENGINE_START => self.with_engine(a[1], |e| fail(e.engine.start().map_or_else(|e| e.0, |()| S_OK))),
            sel::ENGINE_STOP => self.with_engine(a[1], |e| {
                e.engine.stop();
                fail(S_OK)
            }),
            sel::THREAD_REGISTER => self.thread_register(a, env),
            sel::PASS => self.pass(a, env),
            sel::MASTER_CREATE => self.master_create(a, env),
            sel::SOURCE_CREATE => self.source_create(a, env),
            sel::VOICE_DESTROY => self.voice_destroy(a, env),
            sel::VOICE_DETAILS => self.voice_details(a, env),
            sel::SOURCE_START => self.with_source(a[1], |s, _| {
                xaudio2::voice::start_flags(a[2] as u32)
                    .and_then(|()| xaudio2::voice::operation_set(a[3] as u32))
                    .and_then(|()| s.start(a[2] as u32, a[3] as u32).map_err(|e| e.0))
            }),
            sel::SOURCE_STOP => self.with_source(a[1], |s, _| {
                xaudio2::voice::stop_flags(a[2] as u32)
                    .and_then(|()| xaudio2::voice::operation_set(a[3] as u32))
                    .and_then(|()| s.stop(a[2] as u32, a[3] as u32).map_err(|e| e.0))
            }),
            sel::SUBMIT => self.submit(a, env),
            sel::FLUSH => self.with_source(a[1], |s, _| s.flush().map_err(|e| e.0)),
            sel::STATE => self.state(a, env),
            sel::VOLUME => self.volume(a, env),
            sel::FREQ_RATIO => self.with_source(a[1], |s, v| {
                if v.flags & XAUDIO2_VOICE_NOPITCH != 0 {
                    return Err(XAUDIO2_E_INVALID_CALL);
                }
                xaudio2::voice::operation_set(a[3] as u32)?;
                s.set_frequency_ratio(f32_arg(a[2]), a[3] as u32).map_err(|e| e.0)
            }),
            sel::FREQ_RATIO_GET => {
                let s = lock(&self.voices).get(id(a[1])).and_then(|v| match &v.kind {
                    Kind::Source(s) => Some(s.clone()),
                    Kind::Master => None,
                });
                match s {
                    Some(s) => Ok(answer(S_OK, s.frequency_ratio().to_bits())),
                    None => fail(XAUDIO2_E_INVALID_CALL),
                }
            }
            sel::EXIT_LOOP => self.with_source(a[1], |s, _| {
                xaudio2::voice::operation_set(a[2] as u32)?;
                s.exit_loop(a[2] as u32).map_err(|e| e.0)
            }),
            sel::DISCONTINUITY => self.with_source(a[1], |s, _| s.discontinuity().map_err(|e| e.0)),
            sel::COMMIT => self.with_engine(a[1], |e| {
                if xaudio2::voice::operation_set(a[2] as u32).is_err() {
                    return fail(XAUDIO2_E_INVALID_CALL);
                }
                fail(e.engine.commit(a[2] as u32).map_or_else(|e| e.0, |()| S_OK))
            }),
            sel::ENGINE_EVENTS => self.with_engine(a[1], |e| {
                e.events.store(a[2] != 0, Ordering::Release);
                fail(S_OK)
            }),
            _ => fail(E_NOTIMPL),
        }
    }

    fn with_engine(&self, v: u64, f: impl FnOnce(&EngineShared) -> Answer) -> Answer {
        match self.engine(v) {
            Some(e) => f(&e),
            None => fail(XAUDIO2_E_INVALID_CALL),
        }
    }

    /// `f` on source voice `v` (its own clone, no lock held).
    fn with_source(&self, v: u64, f: impl FnOnce(&SourceVoice, &VoiceEntryInfo) -> Result<(), u32>) -> Answer {
        let found = lock(&self.voices).get(id(v)).and_then(|e| match &e.kind {
            Kind::Source(s) => Some((s.clone(), VoiceEntryInfo { flags: e.flags, block_align: e.block_align })),
            Kind::Master => None,
        });
        let Some((s, info)) = found else { return fail(XAUDIO2_E_INVALID_CALL) };
        fail(f(&s, &info).err().unwrap_or(S_OK))
    }

    /// `[flags, processor, engine object]`.
    fn engine_create(&self, a: &[u64; 12]) -> Answer {
        let flags = a[1] as u32;
        if let Err(h) = xaudio2::voice::create_flags(flags) {
            return fail(h);
        }
        let mut engines = lock(&self.engines);
        let Some(eid) = engines.next_id() else { return fail(E_OUTOFMEMORY) };
        let engine = match Engine::new(flags, a[2] as u32) {
            Ok(e) => e,
            Err(e) => return fail(e.0),
        };
        if let Err(e) = engine.set_events(Some((engine_sink, u64::from(eid)))) {
            return fail(e.0);
        }
        engines.insert_at(
            eid,
            Arc::new(EngineShared {
                engine,
                object: a[3],
                events: AtomicBool::new(false),
                thread: Mutex::new(None),
                pass: Mutex::new(None),
                pass_tid: AtomicU32::new(0),
                master: AtomicU32::new(0),
                routes: Mutex::new(HashMap::new()),
                deferred: Mutex::new(Vec::new()),
            }),
        );
        Ok(answer(S_OK, eid))
    }

    /// `[engine]`: every voice, then the engine. Not from inside its pass.
    fn engine_release(&self, a: &[u64; 12], env: &Env) -> Answer {
        let Some(e) = self.engine(a[1]) else { return fail(XAUDIO2_E_INVALID_CALL) };
        if e.pass_tid.load(Ordering::Acquire) != 0 {
            (env.log)("xaudio2: an engine was released during its pass; it is left as it is");
            return fail(XAUDIO2_E_INVALID_CALL);
        }
        lock(&self.engines).remove(id(a[1]));
        self.drop_engine(id(a[1]), &e);
        fail(S_OK)
    }

    /// The engine's voices (sources first, then the mastering voice), its
    /// callback context and its FAudio reference.
    fn drop_engine(&self, eid: u32, e: &EngineShared) {
        let sources: Vec<VoiceEntry> = {
            let mut voices = lock(&self.voices);
            let ids: Vec<u32> =
                voices.ids().into_iter().filter(|v| voices.get(*v).is_some_and(|x| x.engine == eid)).collect();
            ids.into_iter().filter_map(|v| voices.remove(v)).collect()
        };
        lock(&e.routes).clear();
        drop(sources);
        lock(&e.deferred).clear();
        lock(&e.pass).take();
        lock(&e.thread).take();
        let _ = e.engine.set_events(None);
    }

    /// `[engine, thunk, module]`.
    fn thread_register(&self, a: &[u64; 12], env: &Env) -> Answer {
        let Some(e) = self.engine(a[1]) else { return fail(XAUDIO2_E_INVALID_CALL) };
        let context = match (env.register)(a[3], a[2]) {
            Ok(c) => c,
            Err(s) => {
                (env.log)(&format!("xaudio2: the engine thread's callback context: {s:?}"));
                return fail(E_FAIL);
            }
        };
        *lock(&e.thread) = Some((env.tid, Arc::new(context)));
        fail(S_OK)
    }

    /// Is `env`'s thread inside engine `e`'s pass (a callback)?
    fn in_pass(e: &EngineShared, env: &Env) -> bool {
        e.pass_tid.load(Ordering::Acquire) == env.tid
    }

    /// `[engine, channels, rate, details flags, out*]`: `out` gets the
    /// voice id and the quantum in frames (two u32).
    fn master_create(&self, a: &[u64; 12], env: &Env) -> Answer {
        let Some(e) = self.engine(a[1]) else { return fail(XAUDIO2_E_INVALID_CALL) };
        if Self::in_pass(&e, env) || e.master.load(Ordering::Acquire) != 0 {
            return fail(XAUDIO2_E_INVALID_CALL);
        }
        let (channels, rate, flags) = (a[2] as u32, a[3] as u32, a[4] as u32);
        let voice = match e.engine.create_mastering_voice(channels, rate, 0) {
            Ok(v) => v,
            Err(err) => return fail(err.0),
        };
        let quantum = voice.format().quantum;
        let len = voice.pass_len();
        let mut voices = lock(&self.voices);
        let Some(vid) = voices.next_id() else { return fail(E_OUTOFMEMORY) };
        let mut out = [0u8; 8];
        out[..4].copy_from_slice(&vid.to_le_bytes());
        out[4..].copy_from_slice(&quantum.to_le_bytes());
        if env.mem.write(a[5], &out).is_err() {
            return fail(E_INVALIDARG);
        }
        voices.insert_at(
            vid,
            VoiceEntry { engine: id(a[1]), kind: Kind::Master, flags, channels, rate, block_align: 4 * channels },
        );
        drop(voices);
        *lock(&e.pass) = Some(Pass { voice, staging: vec![0.0; len], bytes: vec![0; 4 * len] });
        e.master.store(vid, Ordering::Release);
        Ok(answer(S_OK, vid))
    }

    /// `[engine, format*, format bytes, flags, max ratio, callback object,
    /// sends]`.
    fn source_create(&self, a: &[u64; 12], env: &Env) -> Answer {
        let Some(e) = self.engine(a[1]) else { return fail(XAUDIO2_E_INVALID_CALL) };
        if Self::in_pass(&e, env) {
            // D550 item 7: refused until a test shows FAudio's list walk
            // takes a voice added during the pass.
            return fail(XAUDIO2_E_INVALID_CALL);
        }
        let n = usize::try_from(a[3]).unwrap_or(0).min(xaudio2::format::EXTENSIBLE_SIZE);
        let mut raw = [0u8; xaudio2::format::EXTENSIBLE_SIZE];
        if env.mem.read(a[2], &mut raw[..n]).is_err() {
            return fail(XAUDIO2_E_INVALID_CALL);
        }
        let format = match xaudio2::format::source(&raw[..n]) {
            Ok(f) => f,
            Err(r) => {
                if let Some(row) = r.restriction {
                    self.note(
                        row,
                        &format!("restriction {row} absent: CreateSourceVoice: xWMA has no decoder here (D549, D554)"),
                        env,
                    );
                }
                return fail(XAUDIO2_E_INVALID_CALL);
            }
        };
        let master = e.master.load(Ordering::Acquire);
        let Some(master_rate) = lock(&self.voices).get(master).map(|m| m.rate) else {
            return fail(XAUDIO2_E_INVALID_CALL);
        };
        let flags = match xaudio2::voice::source_flags(a[4] as u32, format.rate, master_rate) {
            Ok(f) => f,
            Err(h) => return fail(h),
        };
        let ratio = match xaudio2::voice::max_ratio(f32_arg(a[5])) {
            Ok(r) => r,
            Err(h) => return fail(h),
        };
        let sends = match a[7] {
            sel::SENDS_DEFAULT => Sends::Default,
            sel::SENDS_NONE => Sends::None,
            _ => return fail(XAUDIO2_E_INVALID_CALL),
        };
        let Some(fmt) = SourceFormat::from_bytes(format.bytes()) else { return fail(XAUDIO2_E_INVALID_CALL) };
        let mut voices = lock(&self.voices);
        let Some(vid) = voices.next_id() else { return fail(E_OUTOFMEMORY) };
        let callback = a[6];
        let sink = (callback != 0).then_some((voice_sink as sys::faudio::VoiceSink, u64::from(vid)));
        // No callback can come before the voice is started, so the table
        // lock held across creation delays nothing.
        let voice = match e.engine.create_source_voice_with(&fmt, a[4] as u32, f32_arg(a[5]), sink, sends) {
            Ok(v) => v,
            Err(err) => return fail(err.0),
        };
        if ratio < 1.0 && flags & XAUDIO2_VOICE_NOPITCH == 0 {
            let _ = voice.set_frequency_ratio(ratio, 0);
        }
        voices.insert_at(
            vid,
            VoiceEntry {
                engine: id(a[1]),
                kind: Kind::Source(Arc::new(voice)),
                flags,
                channels: format.channels,
                rate: format.rate,
                block_align: format.block_align,
            },
        );
        drop(voices);
        if callback != 0 {
            lock(&e.routes).insert(vid, callback);
        }
        Ok(answer(S_OK, vid))
    }

    /// `[voice]`.
    fn voice_destroy(&self, a: &[u64; 12], env: &Env) -> Answer {
        let vid = id(a[1]);
        let Some((eid, master)) = lock(&self.voices).get(vid).map(|v| (v.engine, matches!(v.kind, Kind::Master)))
        else {
            return fail(XAUDIO2_E_INVALID_CALL);
        };
        let Some(e) = self.engine(u64::from(eid)) else { return fail(XAUDIO2_E_INVALID_CALL) };
        if master {
            // Windows: with voices still sending to it, DestroyVoice
            // returns and the voice stays (D554 item 10, `lifetime`).
            let sources = {
                let voices = lock(&self.voices);
                voices.ids().into_iter().any(|v| voices.get(v).is_some_and(|x| x.engine == eid && v != vid))
            };
            if sources || Self::in_pass(&e, env) {
                return fail(XAUDIO2_E_INVALID_CALL);
            }
            lock(&self.voices).remove(vid);
            e.master.store(0, Ordering::Release);
            lock(&e.pass).take();
            return fail(S_OK);
        }
        let entry = lock(&self.voices).remove(vid);
        lock(&e.routes).remove(&vid);
        if let Some(VoiceEntry { kind: Kind::Source(s), .. }) = entry {
            if Self::in_pass(&e, env) {
                // D550 item 7: after the pass, with no callback before.
                lock(&e.deferred).push(s);
            } else {
                drop(s);
            }
        }
        fail(S_OK)
    }

    /// `[voice, out*]`.
    fn voice_details(&self, a: &[u64; 12], env: &Env) -> Answer {
        let Some(b) =
            lock(&self.voices).get(id(a[1])).map(|v| layout::details_bytes(v.flags, v.flags, v.channels, v.rate))
        else {
            return fail(XAUDIO2_E_INVALID_CALL);
        };
        fail(if env.mem.write(a[2], &b).is_ok() { S_OK } else { E_INVALIDARG })
    }

    /// `[voice, buffer*, wma*]` (D551, D554 item 8).
    fn submit(&self, a: &[u64; 12], env: &Env) -> Answer {
        let mut raw = [0u8; layout::buffer::SIZE];
        if env.mem.read(a[2], &mut raw).is_err() {
            return fail(XAUDIO2_E_INVALID_CALL);
        }
        let b = Buffer::read(&raw);
        let wma = a[3] != 0;
        self.with_source(a[1], |s, info| {
            xaudio2::buffer::check(&b, info.block_align, s.state(XAUDIO2_VOICE_NOSAMPLESPLAYED).buffers_queued, wma)?;
            if !readable(env.mem, b.audio_data, b.audio_bytes) {
                self.note(
                    UNREADABLE,
                    &format!(
                        "restriction {UNREADABLE} absent: SubmitSourceBuffer: the audio data is not readable \
                         guest memory (E_INVALIDARG, D551)"
                    ),
                    env,
                );
                return Err(E_INVALIDARG);
            }
            let region = BufferRegion {
                play_begin: b.play_begin,
                play_length: b.play_length,
                loop_begin: b.loop_begin,
                loop_length: b.loop_length,
                loop_count: b.loop_count,
                context: b.context,
            };
            s.submit_guest(b.audio_data, b.audio_bytes, b.flags, region).map_err(|e| e.0)
        })
    }

    /// `[voice, out*, flags]`.
    fn state(&self, a: &[u64; 12], env: &Env) -> Answer {
        let s = lock(&self.voices).get(id(a[1])).and_then(|v| match &v.kind {
            Kind::Source(s) => Some(s.clone()),
            Kind::Master => None,
        });
        let Some(s) = s else { return fail(XAUDIO2_E_INVALID_CALL) };
        let flags = a[3] as u32;
        let st = s.state(flags & XAUDIO2_VOICE_NOSAMPLESPLAYED);
        let b = layout::state_bytes(st.current_context, st.buffers_queued, st.samples_played);
        let n = if flags & XAUDIO2_VOICE_NOSAMPLESPLAYED != 0 { layout::state::SAMPLES_PLAYED } else { b.len() };
        fail(if env.mem.write(a[2], &b[..n]).is_ok() { S_OK } else { E_INVALIDARG })
    }

    /// `[voice, volume, operation set]` (D554 item 10: ±2^24).
    fn volume(&self, a: &[u64; 12], env: &Env) -> Answer {
        let v = f32_arg(a[2]);
        if v.is_nan() || v.abs() > XAUDIO2_MAX_VOLUME_LEVEL {
            return fail(XAUDIO2_E_INVALID_CALL);
        }
        if lock(&self.voices).get(id(a[1])).is_some_and(|x| matches!(x.kind, Kind::Master)) {
            self.note(
                "xaudio2-voice-slots",
                "restriction xaudio2-voice-slots absent: SetVolume on a mastering voice (a later slice of M9 Task 34)",
                env,
            );
            return fail(E_NOTIMPL);
        }
        self.with_source(a[1], |s, _| {
            xaudio2::voice::operation_set(a[3] as u32)?;
            s.set_volume(v, a[3] as u32).map_err(|e| e.0)
        })
    }

    /// `[engine, out*, quanta]`, on the engine's thread (D550 item 6).
    fn pass(&self, a: &[u64; 12], env: &Env) -> Answer {
        let Some(e) = self.engine(a[1]) else { return fail(XAUDIO2_E_INVALID_CALL) };
        let callback = match &*lock(&e.thread) {
            Some((tid, c)) if *tid == env.tid => c.clone(),
            _ => return fail(XAUDIO2_E_INVALID_CALL),
        };
        if a[3] > MAX_QUANTA || e.pass_tid.load(Ordering::Acquire) != 0 {
            return fail(XAUDIO2_E_INVALID_CALL);
        }
        let mut guard = lock(&e.pass);
        let Some(p) = guard.as_mut() else { return fail(XAUDIO2_E_INVALID_CALL) };
        let ctx = Rc::new(PassCtx {
            engine: e.clone(),
            callback,
            ended: Cell::new(None),
            failures: RefCell::new(Vec::new()),
        });
        e.pass_tid.store(env.tid, Ordering::Release);
        PASS.with(|c| *c.borrow_mut() = Some(ctx.clone()));
        let mut h = S_OK;
        let step = p.bytes.len() as u64;
        for q in 0..a[3] {
            if p.voice.pass(&mut p.staging).is_err() {
                h = E_FAIL;
                break;
            }
            for (d, s) in p.bytes.chunks_exact_mut(4).zip(&p.staging) {
                d.copy_from_slice(&s.to_le_bytes());
            }
            if env.mem.write(a[2] + q * step, &p.bytes).is_err() {
                h = E_INVALIDARG;
                break;
            }
            if ctx.ended.get().is_some() {
                break;
            }
        }
        PASS.with(|c| *c.borrow_mut() = None);
        e.pass_tid.store(0, Ordering::Release);
        drop(guard);
        // Voices destroyed from a callback go now, outside FAudio's pass.
        let deferred = std::mem::take(&mut *lock(&e.deferred));
        drop(deferred);
        for f in ctx.failures.borrow().iter() {
            (env.log)(f);
        }
        match ctx.ended.get() {
            Some(GuestReturn::Exited(code)) => Err(GateResult::Exit(code)),
            Some(GuestReturn::ThreadExited(code)) => Err(GateResult::ExitThread(code)),
            _ => fail(h),
        }
    }

    /// At the process's end (D550 item 9): every engine whose pass is not
    /// in progress is released; one a terminated thread left in its pass
    /// is left as it is.
    pub(crate) fn release_all(&self) {
        let engines: Vec<(u32, Arc<EngineShared>)> = {
            let mut t = lock(&self.engines);
            let ids = t.ids();
            ids.into_iter().filter_map(|i| t.remove(i).map(|e| (i, e))).collect()
        };
        for (eid, e) in engines {
            if e.pass_tid.load(Ordering::Acquire) == 0 {
                self.drop_engine(eid, &e);
            } else {
                std::mem::forget(e);
            }
        }
    }
}

/// What a source voice call needs of its entry.
struct VoiceEntryInfo {
    flags: u32,
    block_align: u32,
}

/// Is every page of `[addr, addr + len)` readable guest memory? One
/// guarded read per page (D92, D551 item 1).
fn readable(mem: &dyn guest_mem::GuestMemory, addr: u64, len: u32) -> bool {
    let Some(end) = addr.checked_add(u64::from(len)) else { return false };
    let mut at = addr;
    let mut b = [0u8; 1];
    while at < end {
        if mem.read(at, &mut b).is_err() {
            return false;
        }
        at = (at & !0xFFF) + 0x1000;
    }
    mem.read(end - 1, &mut b).is_ok()
}

impl<H: Host> Runtime<H> {
    /// Operation 115; `None` for another operation.
    pub(crate) fn xaudio2_call(&self, operation: u32, a: [u64; 12]) -> Option<Answer> {
        (operation == nt_types::window::XAUDIO2).then(|| self.xaudio2_op(&a))
    }

    fn xaudio2_op(&self, a: &[u64; 12]) -> Answer {
        let state = self.xaudio2.get_or_init(Arc::default).clone();
        let tid = threads::current().map_or(0, |c| c.ctx.tid);
        let log = |m: &str| self.log(m);
        let register = |module: u64, entry: u64| self.register_callback(module, entry);
        let env = Env { mem: &*self.mem, tid, log: &log, register: &register };
        state.call(a, &env)
    }

    /// At the process's end, before the platform stops (D550 item 9).
    pub(crate) fn stop_xaudio2(&self) {
        if let Some(x) = self.xaudio2.get() {
            x.release_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_carry_a_generation() {
        let mut t: Table<u32> = Table::default();
        let a = t.next_id().unwrap();
        t.insert_at(a, 1);
        let b = t.next_id().unwrap();
        t.insert_at(b, 2);
        assert_ne!(a, b);
        assert_eq!(t.get(a), Some(&1));
        assert_eq!(t.remove(a), Some(1));
        assert_eq!(t.get(a), None, "stale");
        let c = t.next_id().unwrap();
        t.insert_at(c, 3);
        assert_eq!(c & 0xFFFF, a & 0xFFFF, "the slot is reused");
        assert_ne!(c, a, "with a new generation");
        assert_eq!(t.get(a), None);
        assert_eq!(t.get(c), Some(&3));
        assert_eq!(t.get(0), None);
        assert_eq!(t.ids(), vec![c, b]);
    }

    #[test]
    fn readability_is_probed_per_page() {
        let mem = guest_mem::VecMemory::new();
        mem.map(0x1_0000, 0x2000);
        assert!(readable(&mem, 0x1_0000, 0x2000));
        assert!(readable(&mem, 0x1_0FFF, 2));
        assert!(!readable(&mem, 0x1_1000, 0x1001), "past the end");
        assert!(!readable(&mem, 0x2_0000, 1));
        assert!(!readable(&mem, u64::MAX, 2));
    }

    #[test]
    fn answers_pack_an_hresult_and_a_value() {
        assert_eq!(answer(XAUDIO2_E_INVALID_CALL, 7), 0x7_8896_0001);
    }
}
