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
//! thread during its pass, DestroyVoice of a source or submix voice takes
//! the voice out of the tables and its callbacks at once and destroys it
//! after the pass; CreateMasteringVoice, CreateSourceVoice,
//! CreateSubmixVoice, SetOutputVoices, a mastering voice's destruction and
//! the engine's release answer `XAUDIO2_E_INVALID_CALL` here (the facade
//! defers the last two itself).
//!
//! **The voice graph** (D558): each voice's entry keeps its sends (target
//! ids and flags), the levels and filters most recently set (GetVolume's
//! is the facade's), and a source voice's frequency ratio in effect after
//! the last pass. FAudio's voice objects hold their send targets
//! (`sys::faudio::Target`), so a target outlives every voice that sends to
//! it; DestroyVoice of a target answers `XAUDIO2_E_INVALID_CALL` and the
//! facade keeps its object, as Windows keeps the voice.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use guest_mem::{GuestMemoryExt, GuestPtr};
use nt_types::abi::{FilterParameters, PerformanceData, Plain, VoiceDetails, VoiceState, Xaudio2Buffer};
use nt_types::window::xaudio2 as sel;
use sys::entry::{GuestReturn, Win64CallFrame};
use sys::faudio::ffi::FAudioFilterParameters;
use sys::faudio::{
    BufferRegion, Engine, EngineEvent, MasterControl, MasteringVoice, SendTo, Sends, SourceFormat, SourceVoice,
    SubmixVoice, Target, Voice, VoiceEvent,
};
use sys::gate::GateResult;
use xaudio2::flags::{
    XAUDIO2_SEND_USEFILTER, XAUDIO2_VOICE_NOPITCH, XAUDIO2_VOICE_NOSAMPLESPLAYED, XAUDIO2_VOICE_NOSRC,
    XAUDIO2_VOICE_USEFILTER,
};
use xaudio2::hr::{E_FAIL, E_INVALIDARG, E_NOTIMPL, E_OUTOFMEMORY, S_OK, XAUDIO2_E_INVALID_CALL};
use xaudio2::slots::callback as cb;
use xaudio2::voice::{Filter, Kind as GraphKind, Node, Sender};

use crate::callbacks::CallbackContext;
use crate::{Runtime, dispatch::lock, threads, vm::Host};

mod fx;

use fx::{ChainSlot, EffectEntry};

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
/// The most sends one list has (a guard on the copy: XAudio2 sets none).
const MAX_SENDS: usize = 1024;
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

    fn get_mut(&mut self, id: u32) -> Option<&mut T> {
        let (index, generation) = Self::split(id)?;
        self.slots.get_mut(index).filter(|s| s.0 == generation).and_then(|s| s.1.as_mut())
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

/// GetPerformanceData's timing since the last query (D558 item 8), in
/// nanoseconds.
struct PerfClock {
    since: Instant,
    busy: u64,
    min: u64,
    max: u64,
}

impl PerfClock {
    fn new() -> PerfClock {
        PerfClock { since: Instant::now(), busy: 0, min: 0, max: 0 }
    }

    fn pass(&mut self, ns: u64) {
        self.busy = self.busy.saturating_add(ns);
        self.min = if self.min == 0 { ns.max(1) } else { self.min.min(ns.max(1)) };
        self.max = self.max.max(ns);
    }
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
    /// The mastering voice's quantum in frames, 0 when none.
    quantum: AtomicU32,
    /// Voice id to the program's IXAudio2VoiceCallback (only voices that
    /// have one, and only while they live).
    routes: Mutex<HashMap<u32, u64>>,
    /// Voices destroyed from a callback, dropped after the pass.
    deferred: Mutex<Vec<Obj>>,
    /// GetPerformanceData's timing (a leaf).
    perf: Mutex<PerfClock>,
}

/// A voice's FAudio object.
#[derive(Clone)]
enum Obj {
    Master(MasterControl),
    Source(Arc<SourceVoice>),
    Submix(Arc<SubmixVoice>),
}

impl Obj {
    fn voice(&self) -> &dyn Voice {
        match self {
            Obj::Master(m) => m,
            Obj::Source(s) => &**s,
            Obj::Submix(s) => &**s,
        }
    }

    /// The voice as a send target (not a source voice).
    fn target(&self) -> Option<Target> {
        match self {
            Obj::Master(m) => Some(Target::Master(m.clone())),
            Obj::Submix(s) => Some(Target::Submix(s.clone())),
            Obj::Source(_) => None,
        }
    }
}

struct VoiceEntry {
    engine: u32,
    obj: Obj,
    /// What GetVoiceDetails reports.
    flags: u32,
    channels: u32,
    rate: u32,
    /// Bytes and frames per block (a source voice's format).
    block_align: u32,
    samples_per_block: u32,
    /// A submix voice's processing stage.
    stage: u32,
    /// A source voice's MaxFrequencyRatio, as given.
    max_ratio: f32,
    /// A source voice's ratio in effect at the end of the last pass (D558
    /// item 5), as f32 bits.
    ratio: u32,
    /// Started, for GetPerformanceData's counts.
    started: bool,
    /// The sends: (target id, send flags).
    sends: Vec<(u32, u32)>,
    /// The levels most recently set (D558 item 4).
    channel_volumes: Option<Vec<f32>>,
    matrices: Vec<(u32, Vec<f32>)>,
    /// The filters most recently set (their one-pole types, D558 item 6).
    filter: Option<Filter>,
    output_filters: Vec<(u32, Filter)>,
    /// The filters in effect: what GetFilterParameters and
    /// GetOutputFilterParameters answer, taken after each pass that
    /// processed the voice (D561).
    filter_effect: Filter,
    output_filters_effect: Vec<(u32, Filter)>,
    /// Each chain effect's state in effect, taken after every pass (D561,
    /// D563).
    effects_on: Vec<bool>,
    /// The effect chain (D560 item 4) and the channels it outputs, which
    /// SetChannelVolumes and SetOutputMatrix count.
    chain: Vec<ChainSlot>,
    out_channels: u32,
}

impl VoiceEntry {
    fn new(engine: u32, obj: Obj, flags: u32, channels: u32, rate: u32) -> VoiceEntry {
        VoiceEntry {
            engine,
            obj,
            flags,
            channels,
            rate,
            block_align: 4 * channels,
            samples_per_block: 1,
            stage: 0,
            max_ratio: 1.0,
            ratio: 1.0f32.to_bits(),
            started: false,
            sends: Vec::new(),
            channel_volumes: None,
            matrices: Vec::new(),
            filter: None,
            output_filters: Vec::new(),
            filter_effect: xaudio2::voice::IN_EFFECT_DEFAULT,
            output_filters_effect: Vec::new(),
            effects_on: Vec::new(),
            chain: Vec::new(),
            out_channels: channels,
        }
    }

    /// Did a pass process this voice (a submix always; a source voice once
    /// started)? Its filters in effect change only then (D561: Windows'
    /// filter reads of a never-started voice never change; its effect
    /// states do, D563).
    fn processed(&self) -> bool {
        match self.obj {
            Obj::Source(_) => self.started,
            Obj::Submix(_) | Obj::Master(_) => true,
        }
    }

    fn graph_kind(&self) -> GraphKind {
        match self.obj {
            Obj::Master(_) => GraphKind::Master,
            Obj::Submix(_) => GraphKind::Submix { stage: self.stage },
            Obj::Source(_) => GraphKind::Source,
        }
    }
}

/// The process's XAudio2 state, made at the first call.
#[derive(Default)]
pub(crate) struct XAudio2State {
    engines: Mutex<Table<Arc<EngineShared>>>,
    voices: Mutex<Table<VoiceEntry>>,
    /// The DLL's effects (D560), a leaf after `voices`.
    effects: Mutex<Table<EffectEntry>>,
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

/// `n` f32 levels at `at` (a program's array).
fn read_levels(env: &Env, at: u64, n: usize) -> Result<Vec<f32>, u32> {
    let mut raw = vec![0u8; 4 * n];
    if at == 0 || env.mem.read(at, &mut raw).is_err() {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    Ok(raw.as_chunks::<4>().0.iter().map(|&c| f32::from_le_bytes(c)).collect())
}

fn level_bytes(levels: &[f32]) -> Vec<u8> {
    levels.iter().flat_map(|l| l.to_le_bytes()).collect()
}

fn ffi_filter(f: Filter) -> FAudioFilterParameters {
    FAudioFilterParameters { Type: f.kind as i32, Frequency: f.frequency, OneOverQ: f.one_over_q }
}

fn from_ffi(p: FAudioFilterParameters) -> Filter {
    Filter { kind: p.Type as u32, frequency: p.Frequency, one_over_q: p.OneOverQ }
}

/// The answer of a check: S_OK or its refusal.
fn done(r: Result<(), u32>) -> Answer {
    fail(r.err().unwrap_or(S_OK))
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
            // D558 item 7: FAudio stays active (its StopEngine would apply
            // every pending operation set); the facade's engine thread runs
            // no pass while stopped.
            sel::ENGINE_STOP => self.with_engine(a[1], |_| fail(S_OK)),
            sel::THREAD_REGISTER => self.thread_register(a, env),
            sel::PASS => self.pass(a, env),
            sel::MASTER_CREATE => self.master_create(a, env),
            sel::SOURCE_CREATE => self.source_create(a, env),
            sel::SUBMIX_CREATE => self.submix_create(a, env),
            sel::VOICE_DESTROY => self.voice_destroy(a, env),
            sel::VOICE_DETAILS => self.voice_details(a, env),
            sel::SOURCE_START => self.source_start_stop(a, true),
            sel::SOURCE_STOP => self.source_start_stop(a, false),
            sel::SUBMIT => self.submit(a, env),
            sel::FLUSH => self.with_source(a[1], |s, _| s.flush().map_err(|e| e.0)),
            sel::STATE => self.state(a, env),
            sel::VOLUME => self.volume(a),
            sel::FREQ_RATIO => self.with_source(a[1], |s, v| {
                if v.flags & XAUDIO2_VOICE_NOPITCH != 0 {
                    return Err(XAUDIO2_E_INVALID_CALL);
                }
                xaudio2::voice::operation_set(a[3] as u32)?;
                // NaN: S_OK and nothing changes (r3 `matrix-ratio-nan`, D561).
                match xaudio2::voice::frequency_ratio(f32_arg(a[2]), v.max_ratio) {
                    Some(r) => s.set_frequency_ratio(r, a[3] as u32).map_err(|e| e.0),
                    None => Ok(()),
                }
            }),
            sel::FREQ_RATIO_GET => match lock(&self.voices).get(id(a[1])) {
                Some(v) if matches!(v.obj, Obj::Source(_)) => Ok(answer(S_OK, v.ratio)),
                _ => fail(XAUDIO2_E_INVALID_CALL),
            },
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
            sel::OUTPUT_VOICES => self.output_voices(a, env),
            sel::CHANNEL_VOLUMES => self.channel_volumes(a, env),
            sel::CHANNEL_VOLUMES_GET => self.channel_volumes_get(a, env),
            sel::OUTPUT_MATRIX => self.output_matrix(a, env),
            sel::OUTPUT_MATRIX_GET => self.output_matrix_get(a, env),
            sel::FILTER => self.filter(a, env),
            sel::FILTER_GET => self.filter_get(a, env),
            sel::OUTPUT_FILTER => self.output_filter(a, env),
            sel::OUTPUT_FILTER_GET => self.output_filter_get(a, env),
            sel::SOURCE_RATE => self.source_rate(a),
            sel::PERF => self.perf(a, env),
            sel::EFFECT_CREATE => self.effect_create(a, env),
            sel::EFFECT_RELEASE => self.effect_release(a),
            sel::EFFECT_USES => self.effect_uses(a),
            sel::EFFECT_PARAMS_GET => self.effect_params_get(a, env),
            sel::EFFECT_PARAMS_SET => self.effect_params_set(a, env),
            sel::CHAIN => self.chain(a, env),
            sel::EFFECT_ENABLE => self.effect_enable(a),
            sel::EFFECT_STATE => self.effect_state(a),
            sel::EFFECT_SET => self.effect_set(a, env),
            sel::EFFECT_GET => self.effect_get(a, env),
            sel::X3D_INIT => self.x3d_init(a, env),
            sel::X3D_CALC => self.x3d_calc(a, env),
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
        let found = lock(&self.voices).get(id(v)).and_then(|e| match &e.obj {
            Obj::Source(s) => Some((
                s.clone(),
                VoiceEntryInfo {
                    flags: e.flags,
                    block_align: e.block_align,
                    samples_per_block: e.samples_per_block,
                    max_ratio: e.max_ratio,
                },
            )),
            _ => None,
        });
        let Some((s, info)) = found else { return fail(XAUDIO2_E_INVALID_CALL) };
        done(f(&s, &info))
    }

    /// Voice `v`'s object and engine id.
    fn obj(&self, v: u64) -> Option<(Obj, u32)> {
        lock(&self.voices).get(id(v)).map(|e| (e.obj.clone(), e.engine))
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
                quantum: AtomicU32::new(0),
                routes: Mutex::new(HashMap::new()),
                deferred: Mutex::new(Vec::new()),
                perf: Mutex::new(PerfClock::new()),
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

    /// The engine's voices (their objects keep each other's targets until
    /// the last goes), its callback context and its FAudio reference.
    fn drop_engine(&self, eid: u32, e: &EngineShared) {
        let voices: Vec<(u32, VoiceEntry)> = {
            let mut voices = lock(&self.voices);
            let ids: Vec<u32> =
                voices.ids().into_iter().filter(|v| voices.get(*v).is_some_and(|x| x.engine == eid)).collect();
            ids.into_iter().filter_map(|v| voices.remove(v).map(|x| (v, x))).collect()
        };
        lock(&e.routes).clear();
        for (v, entry) in &voices {
            self.unchain(*v, &entry.chain);
        }
        drop(voices);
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
        let t = e.pass_tid.load(Ordering::Acquire);
        t != 0 && t == env.tid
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
        let control = voice.control();
        let mut voices = lock(&self.voices);
        let Some(vid) = voices.next_id() else { return fail(E_OUTOFMEMORY) };
        let mut out = [0u8; 8];
        out[..4].copy_from_slice(&vid.to_le_bytes());
        out[4..].copy_from_slice(&quantum.to_le_bytes());
        if env.mem.write(a[5], &out).is_err() {
            return fail(E_INVALIDARG);
        }
        voices.insert_at(vid, VoiceEntry::new(id(a[1]), Obj::Master(control), flags, channels, rate));
        drop(voices);
        *lock(&e.pass) = Some(Pass { voice, staging: vec![0.0; len], bytes: vec![0; 4 * len] });
        e.quantum.store(quantum, Ordering::Release);
        e.master.store(vid, Ordering::Release);
        Ok(answer(S_OK, vid))
    }

    /// The send list at `[at, at + 16 * count)` (pairs of u64 voice id and
    /// send flags); `None` for [`sel::SENDS_DEFAULT`].
    fn read_sends(env: &Env, at: u64, count: u64) -> Result<Option<Vec<(u32, u32)>>, u32> {
        if count == sel::SENDS_DEFAULT {
            return Ok(None);
        }
        let n = usize::try_from(count).ok().filter(|&n| n <= MAX_SENDS).ok_or(XAUDIO2_E_INVALID_CALL)?;
        let mut raw = vec![0u8; 16 * n];
        if n != 0 && env.mem.read(at, &mut raw).is_err() {
            return Err(XAUDIO2_E_INVALID_CALL);
        }
        Ok(Some(
            raw.as_chunks::<16>()
                .0
                .iter()
                .map(|c| {
                    let w = |o: usize| u64::from_le_bytes(c[o..o + 8].try_into().unwrap_or([0; 8]));
                    (id(w(0)), w(8) as u32)
                })
                .collect(),
        ))
    }

    /// A send list of engine `eid` for `sender` checked (D558 item 2), as
    /// the entry keeps it and as FAudio is given it. `None` (a NULL list)
    /// is the mastering voice.
    fn resolve_sends(
        &self,
        eid: u32,
        sender: Sender,
        list: Option<Vec<(u32, u32)>>,
    ) -> Result<(Vec<(u32, u32)>, Sends), u32> {
        let voices = lock(&self.voices);
        let list = match list {
            Some(l) => l,
            None => {
                let master = self.engine(u64::from(eid)).map_or(0, |e| e.master.load(Ordering::Acquire));
                if master == 0 {
                    return Err(XAUDIO2_E_INVALID_CALL);
                }
                vec![(master, 0)]
            }
        };
        let mut nodes = Vec::with_capacity(list.len());
        let mut targets = Vec::with_capacity(list.len());
        for &(t, flags) in &list {
            let v = voices.get(t).filter(|v| v.engine == eid).ok_or(XAUDIO2_E_INVALID_CALL)?;
            nodes.push((flags, Node { id: t, kind: v.graph_kind(), rate: v.rate }));
            if let Some(target) = v.obj.target() {
                targets.push(SendTo { target, flags });
            }
        }
        xaudio2::voice::sends(sender, &nodes)?;
        Ok((list, Sends::List(targets)))
    }

    /// `[engine, format*, format bytes, flags, max ratio, callback object,
    /// sends*, send count]`.
    fn source_create(&self, a: &[u64; 12], env: &Env) -> Answer {
        let Some(e) = self.engine(a[1]) else { return fail(XAUDIO2_E_INVALID_CALL) };
        if Self::in_pass(&e, env) {
            // D550 item 7: refused until a test shows FAudio's list walk
            // takes a voice added during the pass.
            return fail(XAUDIO2_E_INVALID_CALL);
        }
        let n = usize::try_from(a[3]).unwrap_or(0).min(xaudio2::format::MAX_SIZE);
        let mut raw = [0u8; xaudio2::format::MAX_SIZE];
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
        let sender = Sender {
            node: Node { id: 0, kind: GraphKind::Source, rate: format.rate },
            nosrc: flags & XAUDIO2_VOICE_NOSRC != 0,
        };
        let (sends, list) =
            match Self::read_sends(env, a[7], a[8]).and_then(|l| self.resolve_sends(id(a[1]), sender, l)) {
                Ok(s) => s,
                Err(h) => return fail(h),
            };
        let Some(fmt) = SourceFormat::from_bytes(format.bytes()) else { return fail(XAUDIO2_E_INVALID_CALL) };
        let chain = match self.read_chain(env, a[9], a[10], format.channels, format.rate) {
            Ok(c) => c,
            Err(h) => return fail(h),
        };
        let mut voices = lock(&self.voices);
        let Some(vid) = voices.next_id() else { return fail(E_OUTOFMEMORY) };
        let callback = a[6];
        let sink = (callback != 0).then_some((voice_sink as sys::faudio::VoiceSink, u64::from(vid)));
        // No callback can come before the voice is started, so the table
        // lock held across creation delays nothing.
        let voice =
            match e.engine.create_source_voice_chained(&fmt, a[4] as u32, f32_arg(a[5]), sink, list, &chain.entries) {
                Ok(v) => v,
                Err(err) => return fail(err.0),
            };
        if ratio < 1.0 && flags & XAUDIO2_VOICE_NOPITCH == 0 {
            let _ = voice.set_frequency_ratio(ratio, 0);
        }
        let mut entry = VoiceEntry::new(id(a[1]), Obj::Source(Arc::new(voice)), flags, format.channels, format.rate);
        entry.block_align = format.block_align;
        entry.samples_per_block = format.samples_per_block;
        entry.max_ratio = f32_arg(a[5]);
        entry.ratio = ratio.to_bits();
        entry.sends = sends;
        entry.out_channels = chain.output;
        entry.chain = chain.slots.clone();
        entry.effects_on = chain.entries.iter().map(|c| c.enabled).collect();
        let (obj, out_channels, send_ids) = (entry.obj.clone(), entry.out_channels, entry.sends.clone());
        voices.insert_at(vid, entry);
        drop(voices);
        self.link_chain(vid, &[], &chain.slots);
        self.default_matrices(&obj, out_channels, &send_ids);
        if callback != 0 {
            lock(&e.routes).insert(vid, callback);
        }
        Ok(answer(S_OK, vid))
    }

    /// `[engine, channels, rate, flags, stage, sends*, send count]` (D558
    /// item 1).
    fn submix_create(&self, a: &[u64; 12], env: &Env) -> Answer {
        let Some(e) = self.engine(a[1]) else { return fail(XAUDIO2_E_INVALID_CALL) };
        if Self::in_pass(&e, env) || e.master.load(Ordering::Acquire) == 0 {
            return fail(XAUDIO2_E_INVALID_CALL);
        }
        let (flags, stage) = (a[4] as u32, a[5] as u32);
        let (channels, rate) = match xaudio2::voice::submix_args(a[2] as u32, a[3] as u32, flags) {
            Ok(v) => v,
            Err(h) => return fail(h),
        };
        let sender = Sender { node: Node { id: 0, kind: GraphKind::Submix { stage }, rate }, nosrc: false };
        let (sends, list) =
            match Self::read_sends(env, a[6], a[7]).and_then(|l| self.resolve_sends(id(a[1]), sender, l)) {
                Ok(s) => s,
                Err(h) => return fail(h),
            };
        let chain = match self.read_chain(env, a[8], a[9], channels, rate) {
            Ok(c) => c,
            Err(h) => return fail(h),
        };
        let mut voices = lock(&self.voices);
        let Some(vid) = voices.next_id() else { return fail(E_OUTOFMEMORY) };
        let voice = match e.engine.create_submix_voice_chained(channels, rate, flags, stage, list, &chain.entries) {
            Ok(v) => v,
            Err(err) => return fail(err.0),
        };
        let mut entry = VoiceEntry::new(id(a[1]), Obj::Submix(Arc::new(voice)), flags, channels, rate);
        entry.stage = stage;
        entry.sends = sends;
        entry.out_channels = chain.output;
        entry.chain = chain.slots.clone();
        entry.effects_on = chain.entries.iter().map(|c| c.enabled).collect();
        let (obj, out_channels, send_ids) = (entry.obj.clone(), entry.out_channels, entry.sends.clone());
        voices.insert_at(vid, entry);
        drop(voices);
        self.link_chain(vid, &[], &chain.slots);
        self.default_matrices(&obj, out_channels, &send_ids);
        Ok(answer(S_OK, vid))
    }

    /// `[voice, sends*, send count]`: SetOutputVoices (D558 item 2).
    fn output_voices(&self, a: &[u64; 12], env: &Env) -> Answer {
        let Some((obj, eid)) = self.obj(a[1]) else { return fail(XAUDIO2_E_INVALID_CALL) };
        let Some(e) = self.engine(u64::from(eid)) else { return fail(XAUDIO2_E_INVALID_CALL) };
        if matches!(obj, Obj::Master(_)) || Self::in_pass(&e, env) {
            return fail(XAUDIO2_E_INVALID_CALL);
        }
        let sender = {
            let voices = lock(&self.voices);
            let Some(v) = voices.get(id(a[1])) else { return fail(XAUDIO2_E_INVALID_CALL) };
            Sender {
                node: Node { id: id(a[1]), kind: v.graph_kind(), rate: v.rate },
                nosrc: v.flags & XAUDIO2_VOICE_NOSRC != 0 && matches!(v.obj, Obj::Source(_)),
            }
        };
        let (sends, list) = match Self::read_sends(env, a[2], a[3]).and_then(|l| self.resolve_sends(eid, sender, l)) {
            Ok(s) => s,
            Err(h) => return fail(h),
        };
        let r = match &obj {
            Obj::Source(s) => s.set_output_voices(list),
            Obj::Submix(s) => s.set_output_voices(list),
            Obj::Master(_) => return fail(XAUDIO2_E_INVALID_CALL),
        };
        if let Err(err) = r {
            return fail(err.0);
        }
        let out_channels = match lock(&self.voices).get_mut(id(a[1])) {
            Some(v) => {
                // Documented: the new sends start with default matrices.
                v.sends = sends.clone();
                v.matrices.clear();
                v.output_filters.clear();
                v.output_filters_effect.clear();
                v.out_channels
            }
            None => return fail(S_OK),
        };
        self.default_matrices(&obj, out_channels, &sends);
        fail(S_OK)
    }

    /// Windows' default matrix where it is not FAudio's (D561): set on each
    /// new send of `obj` (`out_channels` channels) before any pass.
    fn default_matrices(&self, obj: &Obj, out_channels: u32, sends: &[(u32, u32)]) {
        let targets: Vec<(Target, &'static [f32])> = {
            let voices = lock(&self.voices);
            sends
                .iter()
                .filter_map(|&(t, _)| {
                    let te = voices.get(t)?;
                    let m = xaudio2::voice::default_matrix(out_channels, te.channels)?;
                    Some((te.obj.target()?, m))
                })
                .collect()
        };
        for (target, m) in targets {
            let _ = obj.voice().set_output_matrix(&target, m, 0);
        }
    }

    /// `[voice]` (D558 item 3).
    fn voice_destroy(&self, a: &[u64; 12], env: &Env) -> Answer {
        let vid = id(a[1]);
        let (eid, master, target) = {
            let voices = lock(&self.voices);
            let Some(v) = voices.get(vid) else { return fail(XAUDIO2_E_INVALID_CALL) };
            let target = voices
                .ids()
                .into_iter()
                .any(|o| o != vid && voices.get(o).is_some_and(|x| x.sends.iter().any(|s| s.0 == vid)));
            (v.engine, matches!(v.obj, Obj::Master(_)), target)
        };
        let Some(e) = self.engine(u64::from(eid)) else { return fail(XAUDIO2_E_INVALID_CALL) };
        if target {
            // Windows: DestroyVoice of a send target returns and the voice
            // stays (r1 `life-destroy-send-target`).
            return fail(XAUDIO2_E_INVALID_CALL);
        }
        if master {
            // Windows: with voices left, DestroyVoice returns and the voice
            // stays (D554 item 10, `lifetime`).
            let others = {
                let voices = lock(&self.voices);
                voices.ids().into_iter().any(|v| voices.get(v).is_some_and(|x| x.engine == eid && v != vid))
            };
            if others || Self::in_pass(&e, env) {
                return fail(XAUDIO2_E_INVALID_CALL);
            }
            let entry = lock(&self.voices).remove(vid);
            if let Some(x) = &entry {
                self.unchain(vid, &x.chain);
            }
            e.master.store(0, Ordering::Release);
            e.quantum.store(0, Ordering::Release);
            lock(&e.pass).take();
            drop(entry);
            return fail(S_OK);
        }
        let entry = lock(&self.voices).remove(vid);
        lock(&e.routes).remove(&vid);
        if let Some(entry) = entry {
            self.unchain(vid, &entry.chain);
            if Self::in_pass(&e, env) {
                // D550 item 7: after the pass, with no callback before.
                lock(&e.deferred).push(entry.obj);
            } else {
                drop(entry);
            }
        }
        fail(S_OK)
    }

    /// `[voice, out*]`.
    fn voice_details(&self, a: &[u64; 12], env: &Env) -> Answer {
        let Some(d) = lock(&self.voices).get(id(a[1])).map(|v| VoiceDetails {
            creation_flags: v.flags,
            active_flags: v.flags,
            input_channels: v.channels,
            input_sample_rate: v.rate,
        }) else {
            return fail(XAUDIO2_E_INVALID_CALL);
        };
        fail(if env.mem.write_pod(GuestPtr::new(a[2]), &d).is_ok() { S_OK } else { E_INVALIDARG })
    }

    /// `[voice, flags, operation set]`.
    fn source_start_stop(&self, a: &[u64; 12], start: bool) -> Answer {
        let r = self.with_source(a[1], |s, _| {
            let (flags, set) = (a[2] as u32, a[3] as u32);
            if start { xaudio2::voice::start_flags(flags) } else { xaudio2::voice::stop_flags(flags) }?;
            xaudio2::voice::operation_set(set)?;
            if start { s.start(flags, set) } else { s.stop(flags, set) }.map_err(|e| e.0)
        });
        if r == fail(S_OK)
            && let Some(v) = lock(&self.voices).get_mut(id(a[1]))
        {
            v.started = start;
        }
        r
    }

    /// `[voice, buffer*, wma*]` (D551, D554 item 8, D556).
    fn submit(&self, a: &[u64; 12], env: &Env) -> Answer {
        let Ok(b) = env.mem.read_pod(GuestPtr::<Xaudio2Buffer>::new(a[2])) else {
            return fail(XAUDIO2_E_INVALID_CALL);
        };
        let wma = a[3] != 0;
        self.with_source(a[1], |s, info| {
            let queued = s.state(XAUDIO2_VOICE_NOSAMPLESPLAYED).buffers_queued;
            xaudio2::buffer::check(&b, info.block_align, info.samples_per_block, queued, wma)?;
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
        let s = lock(&self.voices).get(id(a[1])).and_then(|v| match &v.obj {
            Obj::Source(s) => Some(s.clone()),
            _ => None,
        });
        let Some(s) = s else { return fail(XAUDIO2_E_INVALID_CALL) };
        let flags = a[3] as u32;
        let st = s.state(flags & XAUDIO2_VOICE_NOSAMPLESPLAYED);
        let state = VoiceState {
            current_buffer_context: st.current_context,
            buffers_queued: st.buffers_queued,
            samples_played: st.samples_played,
        };
        let mut b = [0u8; size_of::<VoiceState>()];
        state.write_to(&mut b);
        // With NOSAMPLESPLAYED only the bytes before SamplesPlayed (D554
        // item 8).
        let n = if flags & XAUDIO2_VOICE_NOSAMPLESPLAYED != 0 {
            std::mem::offset_of!(VoiceState, samples_played)
        } else {
            b.len()
        };
        fail(if env.mem.write(a[2], &b[..n]).is_ok() { S_OK } else { E_INVALIDARG })
    }

    /// `[voice, volume, operation set]` on any voice (D558 item 4).
    fn volume(&self, a: &[u64; 12]) -> Answer {
        let Some((obj, _)) = self.obj(a[1]) else { return fail(XAUDIO2_E_INVALID_CALL) };
        done(
            xaudio2::voice::level(f32_arg(a[2]))
                .and_then(|()| xaudio2::voice::operation_set(a[3] as u32))
                .and_then(|()| obj.voice().set_volume(f32_arg(a[2]), a[3] as u32).map_err(|e| e.0)),
        )
    }

    /// `[voice, count, levels*, operation set]` (D558 item 4).
    fn channel_volumes(&self, a: &[u64; 12], env: &Env) -> Answer {
        let Some((obj, channels)) = lock(&self.voices).get(id(a[1])).map(|v| (v.obj.clone(), v.out_channels)) else {
            return fail(XAUDIO2_E_INVALID_CALL);
        };
        let r = (|| {
            if matches!(obj, Obj::Master(_)) || a[2] != u64::from(channels) {
                return Err(XAUDIO2_E_INVALID_CALL);
            }
            let levels = read_levels(env, a[3], channels as usize)?;
            xaudio2::voice::operation_set(a[4] as u32)?;
            // Any level is taken and reported as set (D561).
            let mix: Vec<f32> = levels.iter().map(|&l| xaudio2::voice::mix_level(l)).collect();
            obj.voice().set_channel_volumes(&mix, a[4] as u32).map_err(|e| e.0)?;
            Ok(levels)
        })();
        match r {
            Ok(levels) => {
                if let Some(v) = lock(&self.voices).get_mut(id(a[1])) {
                    v.channel_volumes = Some(levels);
                }
                fail(S_OK)
            }
            Err(h) => fail(h),
        }
    }

    /// `[voice, count, out*]`: the levels most recently set.
    fn channel_volumes_get(&self, a: &[u64; 12], env: &Env) -> Answer {
        let Some((obj, channels, set)) =
            lock(&self.voices).get(id(a[1])).map(|v| (v.obj.clone(), v.out_channels, v.channel_volumes.clone()))
        else {
            return fail(XAUDIO2_E_INVALID_CALL);
        };
        if a[2] != u64::from(channels) {
            return fail(XAUDIO2_E_INVALID_CALL);
        }
        let levels = match (set, &obj) {
            (Some(l), _) => l,
            // The mastering voice's: nothing written (r3
            // `matrix-master-chvol-values`, D561).
            (None, Obj::Master(_)) => return fail(XAUDIO2_E_INVALID_CALL),
            (None, o) => o.voice().channel_volumes(),
        };
        fail(if env.mem.write(a[3], &level_bytes(&levels)).is_ok() { S_OK } else { E_INVALIDARG })
    }

    /// Voice `v`'s send to `dest` (0: its only send): the target's id,
    /// object and channels, and the send's flags.
    fn send_of(&self, v: u64, dest: u64) -> Result<(VoiceSend, Obj, u32), u32> {
        let voices = lock(&self.voices);
        let e = voices.get(id(v)).ok_or(XAUDIO2_E_INVALID_CALL)?;
        let (t, flags) = match (dest, e.sends.as_slice()) {
            (0, [only]) => *only,
            (0, _) => return Err(XAUDIO2_E_INVALID_CALL),
            (d, sends) => *sends.iter().find(|s| u64::from(s.0) == d).ok_or(XAUDIO2_E_INVALID_CALL)?,
        };
        let te = voices.get(t).ok_or(XAUDIO2_E_INVALID_CALL)?;
        let target = te.obj.target().ok_or(XAUDIO2_E_INVALID_CALL)?;
        Ok((VoiceSend { id: t, flags, target, channels: te.channels }, e.obj.clone(), e.out_channels))
    }

    /// `[voice, destination, source channels, destination channels,
    /// levels*, operation set]` (D558 item 4).
    fn output_matrix(&self, a: &[u64; 12], env: &Env) -> Answer {
        let r = (|| {
            let (send, obj, channels) = self.send_of(a[1], a[2])?;
            if a[3] != u64::from(channels) || a[4] != u64::from(send.channels) {
                return Err(XAUDIO2_E_INVALID_CALL);
            }
            let levels = read_levels(env, a[5], (channels * send.channels) as usize)?;
            xaudio2::voice::operation_set(a[6] as u32)?;
            let mix: Vec<f32> = levels.iter().map(|&l| xaudio2::voice::mix_level(l)).collect();
            obj.voice().set_output_matrix(&send.target, &mix, a[6] as u32).map_err(|e| e.0)?;
            Ok((send.id, levels))
        })();
        match r {
            Ok((dest, levels)) => {
                if let Some(v) = lock(&self.voices).get_mut(id(a[1])) {
                    v.matrices.retain(|m| m.0 != dest);
                    v.matrices.push((dest, levels));
                }
                fail(S_OK)
            }
            Err(h) => fail(h),
        }
    }

    /// `[voice, destination, source channels, destination channels, out*]`:
    /// the levels most recently set, else the matrix in effect.
    fn output_matrix_get(&self, a: &[u64; 12], env: &Env) -> Answer {
        let r = (|| {
            let (send, obj, channels) = self.send_of(a[1], a[2])?;
            if a[3] != u64::from(channels) || a[4] != u64::from(send.channels) {
                return Err(XAUDIO2_E_INVALID_CALL);
            }
            let set = lock(&self.voices)
                .get(id(a[1]))
                .and_then(|v| v.matrices.iter().find(|m| m.0 == send.id).map(|m| m.1.clone()));
            let levels = match set {
                Some(l) => l,
                None => obj.voice().output_matrix(&send.target).map_err(|e| e.0)?,
            };
            env.mem.write(a[5], &level_bytes(&levels)).map_err(|_| E_INVALIDARG)
        })();
        done(r)
    }

    /// The program's XAUDIO2_FILTER_PARAMETERS at `at`, checked.
    fn read_filter(env: &Env, at: u64) -> Result<Filter, u32> {
        let p = env.mem.read_pod(GuestPtr::<FilterParameters>::new(at)).map_err(|_| XAUDIO2_E_INVALID_CALL)?;
        Filter::from(p).check()
    }

    /// `[voice, parameters*, operation set]` (D558 item 6).
    fn filter(&self, a: &[u64; 12], env: &Env) -> Answer {
        let Some((obj, flags)) = lock(&self.voices).get(id(a[1])).map(|v| (v.obj.clone(), v.flags)) else {
            return fail(XAUDIO2_E_INVALID_CALL);
        };
        let r = (|| {
            if matches!(obj, Obj::Master(_)) || flags & XAUDIO2_VOICE_USEFILTER == 0 {
                return Err(XAUDIO2_E_INVALID_CALL);
            }
            let f = Self::read_filter(env, a[2])?;
            xaudio2::voice::operation_set(a[3] as u32)?;
            obj.voice().set_filter(ffi_filter(f.for_faudio()), a[3] as u32).map_err(|e| e.0)?;
            Ok(f)
        })();
        match r {
            Ok(f) => {
                if let Some(v) = lock(&self.voices).get_mut(id(a[1])) {
                    v.filter = Some(f);
                }
                fail(S_OK)
            }
            Err(h) => fail(h),
        }
    }

    /// `[voice, out*]`: the parameters in effect (taken after the passes
    /// that processed the voice, D561); nothing written without
    /// `XAUDIO2_VOICE_USEFILTER` (r1 `par-filter-get-nouse`).
    fn filter_get(&self, a: &[u64; 12], env: &Env) -> Answer {
        let Some((obj, flags, f)) = lock(&self.voices).get(id(a[1])).map(|v| (v.obj.clone(), v.flags, v.filter_effect))
        else {
            return fail(XAUDIO2_E_INVALID_CALL);
        };
        if matches!(obj, Obj::Master(_)) || flags & XAUDIO2_VOICE_USEFILTER == 0 {
            return fail(XAUDIO2_E_INVALID_CALL);
        }
        fail(if env.mem.write_pod(GuestPtr::new(a[2]), &FilterParameters::from(f)).is_ok() {
            S_OK
        } else {
            E_INVALIDARG
        })
    }

    /// `[voice, destination, parameters*, operation set]` (D558 item 6).
    fn output_filter(&self, a: &[u64; 12], env: &Env) -> Answer {
        let r = (|| {
            let (send, obj, _) = self.send_of(a[1], a[2])?;
            if send.flags & XAUDIO2_SEND_USEFILTER == 0 {
                return Err(XAUDIO2_E_INVALID_CALL);
            }
            let f = Self::read_filter(env, a[3])?;
            xaudio2::voice::operation_set(a[4] as u32)?;
            obj.voice().set_output_filter(&send.target, ffi_filter(f.for_faudio()), a[4] as u32).map_err(|e| e.0)?;
            Ok((send.id, f))
        })();
        match r {
            Ok((dest, f)) => {
                if let Some(v) = lock(&self.voices).get_mut(id(a[1])) {
                    v.output_filters.retain(|m| m.0 != dest);
                    v.output_filters.push((dest, f));
                }
                fail(S_OK)
            }
            Err(h) => fail(h),
        }
    }

    /// `[voice, destination, out*]`: the parameters in effect (D561),
    /// nothing written for a send without `XAUDIO2_SEND_USEFILTER`.
    fn output_filter_get(&self, a: &[u64; 12], env: &Env) -> Answer {
        let r = (|| {
            let (send, _, _) = self.send_of(a[1], a[2])?;
            if send.flags & XAUDIO2_SEND_USEFILTER == 0 {
                return Err(XAUDIO2_E_INVALID_CALL);
            }
            let f = lock(&self.voices)
                .get(id(a[1]))
                .and_then(|v| v.output_filters_effect.iter().find(|m| m.0 == send.id).map(|m| m.1))
                .unwrap_or(xaudio2::voice::IN_EFFECT_DEFAULT);
            env.mem.write_pod(GuestPtr::new(a[3]), &FilterParameters::from(f)).map_err(|_| E_INVALIDARG)
        })();
        done(r)
    }

    /// `[voice, rate]`: SetSourceSampleRate (D558 item 5).
    fn source_rate(&self, a: &[u64; 12]) -> Answer {
        let rate = a[2] as u32;
        let found = {
            let voices = lock(&self.voices);
            voices.get(id(a[1])).and_then(|v| match &v.obj {
                Obj::Source(s) => {
                    let send_rates: Vec<u32> = v.sends.iter().filter_map(|t| voices.get(t.0).map(|x| x.rate)).collect();
                    Some((s.clone(), v.flags, send_rates))
                }
                _ => None,
            })
        };
        let Some((s, flags, send_rates)) = found else { return fail(XAUDIO2_E_INVALID_CALL) };
        let r = (|| {
            xaudio2::voice::source_rate(rate)?;
            if s.state(XAUDIO2_VOICE_NOSAMPLESPLAYED).buffers_queued != 0
                || (flags & XAUDIO2_VOICE_NOSRC != 0 && send_rates.iter().any(|&r| r != rate))
            {
                return Err(XAUDIO2_E_INVALID_CALL);
            }
            s.set_source_sample_rate(rate).map_err(|e| e.0)
        })();
        if r.is_ok()
            && let Some(v) = lock(&self.voices).get_mut(id(a[1]))
        {
            v.rate = rate;
        }
        done(r)
    }

    /// `[engine, out*]`: GetPerformanceData as the runtime knows it (D558
    /// item 8).
    fn perf(&self, a: &[u64; 12], env: &Env) -> Answer {
        let Some(e) = self.engine(a[1]) else { return fail(XAUDIO2_E_INVALID_CALL) };
        let eid = id(a[1]);
        let fa = e.engine.performance();
        let quantum = e.quantum.load(Ordering::Acquire);
        let (mut resamplers, mut matrix_mixes, mut memory) = (0u32, 0u32, 0u64);
        {
            let voices = lock(&self.voices);
            for v in voices.ids().into_iter().filter_map(|i| voices.get(i)).filter(|v| v.engine == eid) {
                memory += u64::from(v.channels) * u64::from(quantum) * 4;
                let active = match v.obj {
                    Obj::Source(_) => v.started,
                    Obj::Submix(_) => true,
                    Obj::Master(_) => {
                        memory += u64::from(v.channels) * u64::from(quantum) * 8;
                        false
                    }
                };
                if !active {
                    continue;
                }
                // r3 `perf2-*` (D561): each started source voice resamples,
                // whatever its rate and ratio (a NOSRC one does not: minwine's
                // reading); a submix only into another rate.
                let out_rate = v.sends.first().and_then(|s| voices.get(s.0)).map_or(v.rate, |t| t.rate);
                let resamples = match v.obj {
                    Obj::Source(_) => v.flags & XAUDIO2_VOICE_NOSRC == 0,
                    _ => out_rate != v.rate,
                };
                if !v.sends.is_empty() && resamples {
                    resamplers += 1;
                }
                matrix_mixes += v.sends.len() as u32;
            }
        }
        let clock = std::mem::replace(&mut *lock(&e.perf), PerfClock::new());
        // The latency and the glitches are the DLL's (it writes them after
        // this); no XMA voice exists.
        let p = PerformanceData {
            audio_cycles_since_last_query: clock.busy,
            total_cycles_since_last_query: u64::try_from(clock.since.elapsed().as_nanos()).unwrap_or(u64::MAX),
            minimum_cycles_per_quantum: u32::try_from(clock.min).unwrap_or(u32::MAX),
            maximum_cycles_per_quantum: u32::try_from(clock.max).unwrap_or(u32::MAX),
            memory_usage_in_bytes: u32::try_from(memory).unwrap_or(u32::MAX),
            current_latency_in_samples: 0,
            glitches_since_engine_started: 0,
            active_source_voice_count: { fa.ActiveSourceVoiceCount },
            total_source_voice_count: { fa.TotalSourceVoiceCount },
            active_submix_voice_count: { fa.ActiveSubmixVoiceCount },
            active_resampler_count: resamplers,
            active_matrix_mix_count: matrix_mixes,
            active_xma_source_voices: 0,
            active_xma_streams: 0,
        };
        fail(if env.mem.write_pod(GuestPtr::new(a[2]), &p).is_ok() { S_OK } else { E_INVALIDARG })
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
            let t0 = Instant::now();
            if p.voice.pass(&mut p.staging).is_err() {
                h = E_FAIL;
                break;
            }
            let ns = u64::try_from(t0.elapsed().as_nanos()).unwrap_or(u64::MAX);
            lock(&e.perf).pass(ns);
            for (d, s) in p.bytes.as_chunks_mut::<4>().0.iter_mut().zip(&p.staging) {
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
        self.in_effect(id(a[1]));
        for f in ctx.failures.borrow().iter() {
            (env.log)(f);
        }
        match ctx.ended.get() {
            Some(GuestReturn::Exited(code)) => Err(GateResult::Exit(code)),
            Some(GuestReturn::ThreadExited(code)) => Err(GateResult::ExitThread(code)),
            _ => fail(h),
        }
    }

    /// After a pass: each source voice's ratio in effect, which
    /// GetFrequencyRatio answers until the next pass (D558 item 5), each
    /// voice's effect states in effect (D561, D563) and, for each voice the
    /// pass processed, its filters in effect (D561).
    fn in_effect(&self, eid: u32) {
        let mut voices = lock(&self.voices);
        for i in voices.ids() {
            let Some(v) = voices.get(i).filter(|v| v.engine == eid) else { continue };
            let processed = v.processed();
            let obj = v.obj.clone();
            let outputs: Vec<(u32, Filter, Option<Target>)> = if processed {
                v.output_filters.iter().map(|&(d, f)| (d, f, voices.get(d).and_then(|t| t.obj.target()))).collect()
            } else {
                Vec::new()
            };
            let Some(v) = voices.get_mut(i) else { continue };
            if v.flags & XAUDIO2_VOICE_NOPITCH == 0
                && let Obj::Source(s) = &obj
            {
                v.ratio = s.frequency_ratio().to_bits();
            }
            // Effect states change at the pass for every voice, a
            // never-started source too (r5 `followup-src-unstarted-disabled-
            // 60ms 0`, D563); its filters and parameters do not.
            for (k, on) in v.effects_on.iter_mut().enumerate() {
                if let Some(s) = obj.voice().effect_state(k as u32) {
                    *on = s;
                }
            }
            if !processed {
                continue;
            }
            if let Some(set) = v.filter {
                v.filter_effect = Filter::reported(from_ffi(obj.voice().filter()), Some(set));
            }
            for (d, set, target) in outputs {
                let Some(t) = target else { continue };
                let Ok(applied) = obj.voice().output_filter(&t) else { continue };
                let f = Filter::reported(from_ffi(applied), Some(set));
                v.output_filters_effect.retain(|m| m.0 != d);
                v.output_filters_effect.push((d, f));
            }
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

/// A voice's send, resolved.
struct VoiceSend {
    id: u32,
    flags: u32,
    target: Target,
    channels: u32,
}

/// What a source voice call needs of its entry.
struct VoiceEntryInfo {
    flags: u32,
    block_align: u32,
    samples_per_block: u32,
    max_ratio: f32,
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
