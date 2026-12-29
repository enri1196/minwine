//! The voice graph: each engine and voice as FAudio has it, with what XAudio2
//! answers and FAudio does not keep (D558, D560, D561, D563).
//!
//! **The tables.** The process's engines, voices and effects are in tables
//! ([`State`]) under one lock, reached by an id that their objects keep. An id
//! of something destroyed finds nothing, so a call on it is refused.
//!
//! **The lock** is held to read or change the tables, and never across a call
//! that can call back, wait for a pass, or reach the program's memory. The one
//! place that calls FAudio under it is [`State::in_effect`]: it only reads
//! what FAudio has, and the lock keeps another thread from destroying a voice
//! there and then.
//!
//! **Calls from a callback** (D550 item 7, D554 item 9), on the engine's own
//! thread inside its pass: a destroyed voice goes at once from the tables and
//! its callbacks are called no more, and FAudio's voice goes after the pass
//! (FAudio waits for the pass before it lets a voice go). A new voice,
//! SetOutputVoices and the mastering voice's destruction are refused; the
//! engine puts the last off itself ([`crate::engine`]).
//!
//! **Sends.** DestroyVoice of a voice that others send to is refused (r1
//! `life-destroy-send-target`), so a target outlives its senders.

mod effects;
mod packets;
mod x3d;

use alloc::vec::Vec;

use guest_common::com::IXAudio2VoiceCallback;
use nt_types::abi::{
    FilterParameters, MemoryBasicInformation, PerformanceData, SendDescriptor, VoiceDetails, VoiceSends, VoiceState,
    Xaudio2Buffer, Xaudio2BufferWma,
};
use xaudio2::buffer::{self, Shape};
use xaudio2::flags::{
    XAUDIO2_SEND_USEFILTER, XAUDIO2_VOICE_NOPITCH, XAUDIO2_VOICE_NOSAMPLESPLAYED, XAUDIO2_VOICE_NOSRC,
    XAUDIO2_VOICE_USEFILTER,
};
use xaudio2::hr::*;
use xaudio2::table::Table;
use xaudio2::voice::{Filter, Kind, Node, Sender};
use xaudio2::{format, mix, voice as rules};

use effects::{Chain, ChainSlot, EffectEntry};
pub use effects::{
    ChainEntry, Given, adopt, chain_uses, create_effect, effect_enable, effect_get, effect_set, effect_state,
    parameters_get, parameters_set, release_effect, set_chain,
};
pub use x3d::{calculate, initialize};

use crate::base;
use crate::engine::{self, Engine};
use crate::faudio::{Audio, Voice, callbacks, check, imports as fa, platform};
use crate::imports::{self as k, HeapBlock, ProcessHeap, RwLock};
use crate::ptr::{GuestPtr, GuestSlice, copy, fill};

/// The bits of [`base::restriction`]'s lines.
const BIT_UNREADABLE: u32 = 43;
const BIT_MASTER_CHAIN: u32 = 44;
const BIT_CHAIN_ROOM: u32 = 41;

pub type List<T> = Vec<T, ProcessHeap>;
/// The sends of a voice: each target's id and its flags.
pub type Sends = List<(u32, u32)>;

/// An empty list with room for `n`.
pub fn list<T>(n: usize) -> Result<List<T>, u32> {
    let mut l = Vec::new_in(ProcessHeap::new());
    l.try_reserve_exact(n).map_err(|_| E_OUTOFMEMORY)?;
    Ok(l)
}

/// `items` in a list, which is made for as many as they are.
fn collect<T>(items: impl ExactSizeIterator<Item = T>) -> Result<List<T>, u32> {
    let mut l = list(items.len())?;
    l.extend(items);
    Ok(l)
}

/// The address of a list that FAudio reads, NULL for an empty one.
fn at<T>(items: &[T]) -> GuestPtr<T> {
    if items.is_empty() { GuestPtr::null() } else { GuestPtr::new(items.as_ptr() as u64) }
}

/// One entry of a list of filters or matrices by target: `value` for `target`,
/// instead of what it had. `Err` without memory, and then nothing changed.
fn set_for<T>(entries: &mut List<(u32, T)>, target: u32, value: T) -> Result<(), u32> {
    match entries.iter_mut().find(|e| e.0 == target) {
        Some(e) => e.1 = value,
        None => {
            entries.try_reserve(1).map_err(|_| E_OUTOFMEMORY)?;
            entries.push((target, value));
        }
    }
    Ok(())
}

/// GetPerformanceData's times since it was last asked (D558 item 8), in
/// nanoseconds.
#[derive(Debug)]
struct PerfClock {
    /// The performance counter then.
    since: i64,
    busy: u64,
    min: u64,
    max: u64,
}

/// The performance counter.
fn now() -> i64 {
    let mut t = 0i64;
    k::RtlQueryPerformanceCounter(GuestPtr::of(&mut t));
    t
}

/// The nanoseconds from `start` to `end`, two values of [`now`].
fn nanoseconds(start: i64, end: i64) -> u64 {
    let mut frequency = 0i64;
    k::RtlQueryPerformanceFrequency(GuestPtr::of(&mut frequency));
    let ticks = u64::try_from(end - start).unwrap_or(0);
    let frequency = u64::try_from(frequency).unwrap_or(1).max(1);
    (ticks / frequency).saturating_mul(1_000_000_000).saturating_add(ticks % frequency * 1_000_000_000 / frequency)
}

impl PerfClock {
    fn new() -> PerfClock {
        PerfClock { since: now(), busy: 0, min: 0, max: 0 }
    }

    /// A pass took `ns`.
    fn pass(&mut self, ns: u64) {
        let ns = ns.max(1);
        self.busy = self.busy.saturating_add(ns);
        self.min = if self.min == 0 { ns } else { self.min.min(ns) };
        self.max = self.max.max(ns);
    }
}

#[derive(Debug)]
struct EngineEntry {
    audio: GuestPtr<Audio>,
    object: GuestPtr<Engine>,
    /// What FAudio calls ([`callbacks::of_engine`]).
    callbacks: HeapBlock,
    /// The mastering voice, 0 when there is none, its quantum in frames and
    /// the bytes of a pass.
    master: u32,
    quantum: u32,
    pass_bytes: u64,
    /// Voices destroyed inside the pass, for FAudio to destroy after it.
    deferred: List<Gone>,
    perf: PerfClock,
}

/// A voice that is out of the tables and that FAudio still has.
#[derive(Debug)]
struct Gone {
    raw: GuestPtr<Voice>,
    callbacks: Option<HeapBlock>,
}

impl Gone {
    /// Have FAudio destroy it; itself again when FAudio does not, because a
    /// voice that is still to go sends to it.
    fn destroy(self) -> Option<Gone> {
        (fa::FAudioVoice_DestroyVoiceSafeEXT(self.raw) != S_OK).then_some(self)
    }

    /// Leave it with FAudio for good, its callbacks silent.
    fn leave(self) {
        if let Some(block) = self.callbacks {
            callbacks::silence(&block);
            block.into_raw();
        }
    }
}

#[derive(Debug)]
struct VoiceEntry {
    engine: u32,
    raw: GuestPtr<Voice>,
    /// What FAudio calls, for a source voice whose program gave a callback
    /// ([`callbacks::of_voice`]).
    callbacks: Option<HeapBlock>,
    kind: Kind,
    /// What GetVoiceDetails answers.
    flags: u32,
    channels: u32,
    rate: u32,
    /// What a source voice's format says of its buffers.
    shape: Shape,
    /// A source voice's MaxFrequencyRatio, as given.
    max_ratio: f32,
    /// A source voice's ratio in effect at the end of the last pass (D558
    /// item 5).
    ratio: f32,
    /// Started: a source voice plays.
    started: bool,
    sends: Sends,
    /// The levels most recently set (D558 item 4), the matrices by target.
    channel_volumes: Option<List<f32>>,
    matrices: List<(u32, List<f32>)>,
    /// The filters most recently set, with their one-pole types (D558 item 6).
    filter: Option<Filter>,
    output_filters: List<(u32, Filter)>,
    /// The filters in effect, which the program gets, as of the last pass that
    /// processed the voice (D561).
    filter_effect: Filter,
    output_filters_effect: List<(u32, Filter)>,
    /// The effect chain (D560 item 4), each effect's state in effect (D561,
    /// D563), and the channels that come out of it, which SetChannelVolumes
    /// and SetOutputMatrix count.
    chain: List<ChainSlot>,
    effects_on: List<bool>,
    out_channels: u32,
}

impl VoiceEntry {
    fn new(engine: u32, raw: GuestPtr<Voice>, kind: Kind, flags: u32, channels: u32, rate: u32) -> VoiceEntry {
        VoiceEntry {
            engine,
            raw,
            callbacks: None,
            kind,
            flags,
            channels,
            rate,
            shape: Shape { block_align: 4 * channels, samples_per_block: 1, decoded_frame: None },
            max_ratio: 1.0,
            ratio: 1.0,
            started: false,
            sends: Vec::new_in(ProcessHeap::new()),
            channel_volumes: None,
            matrices: Vec::new_in(ProcessHeap::new()),
            filter: None,
            output_filters: Vec::new_in(ProcessHeap::new()),
            filter_effect: rules::IN_EFFECT_DEFAULT,
            output_filters_effect: Vec::new_in(ProcessHeap::new()),
            chain: Vec::new_in(ProcessHeap::new()),
            effects_on: Vec::new_in(ProcessHeap::new()),
            out_channels: channels,
        }
    }

    fn is_source(&self) -> bool {
        matches!(self.kind, Kind::Source)
    }

    fn is_master(&self) -> bool {
        matches!(self.kind, Kind::Master)
    }

    /// Did a pass process this voice (a submix always; a source voice once
    /// started)? Its filters in effect change only then (D561: Windows'
    /// filter reads of a never-started voice never change; its effect
    /// states do, D563).
    fn processed(&self) -> bool {
        !self.is_source() || self.started
    }

    /// The voice's effect chain `chain`.
    fn take_chain(&mut self, chain: Chain) {
        self.out_channels = chain.output;
        self.effects_on = chain.enabled;
        self.chain = chain.slots;
    }
}

/// The process's engines, voices and effects.
struct State {
    engines: Table<EngineEntry, ProcessHeap>,
    voices: Table<VoiceEntry, ProcessHeap>,
    effects: Table<EffectEntry, ProcessHeap>,
}

static STATE: RwLock<State> = RwLock::new(State {
    engines: Table::new_in(ProcessHeap::new()),
    voices: Table::new_in(ProcessHeap::new()),
    effects: Table::new_in(ProcessHeap::new()),
});

/// What `f` finds of voice `id`; `XAUDIO2_E_INVALID_CALL` when it is gone.
fn of_voice<R>(id: u32, f: impl FnOnce(&VoiceEntry) -> R) -> Result<R, u32> {
    STATE.read().voices.get(id).map(f).ok_or(XAUDIO2_E_INVALID_CALL)
}

/// [`of_voice`] for a source voice.
fn of_source<R>(id: u32, f: impl FnOnce(&VoiceEntry) -> R) -> Result<R, u32> {
    STATE.read().voices.get(id).filter(|v| v.is_source()).map(f).ok_or(XAUDIO2_E_INVALID_CALL)
}

/// What `f` finds of engine `id`.
fn of_engine<R>(id: u32, f: impl FnOnce(&EngineEntry) -> R) -> Result<R, u32> {
    STATE.read().engines.get(id).map(f).ok_or(XAUDIO2_E_INVALID_CALL)
}

/// Change voice `id` with `f`, if it is still there.
fn change<R>(id: u32, f: impl FnOnce(&mut VoiceEntry) -> R) -> Option<R> {
    STATE.write().voices.get_mut(id).map(f)
}

// ------------------------------------------------------------ the engine

/// XAudio2Create's part: FAudio's engine for `object`, and its id.
pub fn create_engine(object: GuestPtr<Engine>, flags: u32, processor: u32) -> Result<u32, u32> {
    let callbacks = callbacks::of_engine(object).ok_or(E_OUTOFMEMORY)?;
    let mut audio = GuestPtr::<Audio>::null();
    check(fa::FAudioCreateWithCustomAllocatorEXT(
        GuestPtr::of(&mut audio),
        flags,
        processor,
        platform::malloc,
        platform::free,
        platform::realloc,
    ))?;
    let registered = check(fa::FAudio_RegisterForCallbacks(audio, GuestPtr::new(callbacks.addr())));
    let entry = EngineEntry {
        audio,
        object,
        callbacks,
        master: 0,
        quantum: 0,
        pass_bytes: 0,
        deferred: Vec::new_in(ProcessHeap::new()),
        perf: PerfClock::new(),
    };
    let made = registered.and_then(|()| STATE.write().engines.insert(entry).map_err(|_| E_OUTOFMEMORY));
    made.inspect_err(|_| {
        fa::FAudio_Release(audio);
    })
}

/// The engine ends, outside any pass: its voices, its effects' places in them
/// and FAudio's engine. With `in_pass`, its thread ended inside a callback
/// and FAudio is in the middle of a pass: what FAudio has is left as it is.
pub fn release_engine(id: u32, in_pass: bool) {
    let Some(entry) = STATE.write().engines.remove(id) else { return };
    if !in_pass {
        // Its voices with it: the source voices, the submix voices in the
        // order of their stages, the mastering voice.
        fa::FAudio_Release(entry.audio);
    }
    loop {
        // One at a time: an effect is let go without the lock.
        let voice = {
            let mut state = STATE.write();
            let first = state.voices.iter().find(|(_, v)| v.engine == id).map(|(v, _)| v);
            first.and_then(|v| state.voices.remove(v).map(|e| (v, e)))
        };
        let Some((voice, e)) = voice else { break };
        effects::unlink(voice, &e.chain);
        if in_pass {
            Gone { raw: e.raw, callbacks: e.callbacks }.leave();
        }
    }
    if in_pass {
        entry.callbacks.into_raw();
        for gone in entry.deferred {
            gone.leave();
        }
    }
}

pub fn start_engine(id: u32) -> u32 {
    of_engine(id, |e| e.audio).map_or_else(|h| h, fa::FAudio_StartEngine)
}

pub fn commit(id: u32, set: u32) -> Result<(), u32> {
    let audio = of_engine(id, |e| e.audio)?;
    rules::operation_set(set)?;
    check(fa::FAudio_CommitOperationSet(audio, set))
}

/// One pass of the engine, on its thread: a quantum of the mix into `out`,
/// which FAudio adds to.
pub fn pass(id: u32, out: GuestPtr<f32>) -> Result<(), u32> {
    let (audio, bytes) = of_engine(id, |e| (e.audio, e.pass_bytes))?;
    if bytes == 0 {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    let start = now();
    fill(out.addr(), bytes, 0);
    fa::FAudio_INTERNAL_UpdateEngine(audio, out);
    let ns = nanoseconds(start, now());
    // Voices destroyed from a callback go now, outside FAudio's pass.
    let deferred = {
        let mut state = STATE.write();
        let Some(e) = state.engines.get_mut(id) else { return Ok(()) };
        e.perf.pass(ns);
        core::mem::replace(&mut e.deferred, Vec::new_in(ProcessHeap::new()))
    };
    for gone in deferred {
        if let Some(gone) = gone.destroy() {
            defer(id, gone);
        }
    }
    STATE.write().in_effect(id);
    Ok(())
}

/// Put `gone` off to the end of the pass.
fn defer(engine: u32, gone: Gone) {
    let mut state = STATE.write();
    if let Some(e) = state.engines.get_mut(engine)
        && e.deferred.try_reserve(1).is_ok()
    {
        e.deferred.push(gone);
    } else {
        // FAudio destroys the voice with the engine.
        gone.leave();
    }
}

impl State {
    /// After a pass of `engine`: each source voice's ratio in effect, which
    /// GetFrequencyRatio answers until the next pass (D558 item 5), each
    /// voice's effect states in effect (D561, D563) and, for each voice the
    /// pass processed, its filters in effect (D561).
    fn in_effect(&mut self, engine: u32) {
        let voices = &mut self.voices;
        for id in 0..voices.slots() {
            let Some(id) = voices.id_at(id) else { continue };
            let Some(v) = voices.get_mut(id).filter(|v| v.engine == engine) else { continue };
            let raw = v.raw;
            if v.is_source() && v.flags & XAUDIO2_VOICE_NOPITCH == 0 {
                fa::FAudioSourceVoice_GetFrequencyRatio(raw, GuestPtr::of(&mut v.ratio));
            }
            // Effect states change at the pass for every voice, a
            // never-started source too (r5 `followup-src-unstarted-disabled-
            // 60ms 0`, D563); its filters and parameters do not.
            for (index, on) in v.effects_on.iter_mut().enumerate() {
                let mut enabled = 0u32;
                fa::FAudioVoice_GetEffectState(raw, index as u32, GuestPtr::of(&mut enabled));
                *on = enabled != 0;
            }
            if !v.processed() {
                continue;
            }
            if let Some(set) = v.filter {
                let mut applied = FilterParameters::from(rules::DEFAULT_FILTER);
                fa::FAudioVoice_GetFilterParameters(raw, GuestPtr::of(&mut applied));
                v.filter_effect = Filter::reported(applied.into(), Some(set));
            }
            for i in 0..v.output_filters.len() {
                let Some(&(target, set)) = voices.get(id).and_then(|v| v.output_filters.get(i)) else { break };
                let Some(to) = voices.get(target).map(|t| t.raw) else { continue };
                let mut applied = FilterParameters::from(rules::DEFAULT_FILTER);
                fa::FAudioVoice_GetOutputFilterParameters(raw, to, GuestPtr::of(&mut applied));
                if let Some(v) = voices.get_mut(id) {
                    // Without memory the filter answered stays the old one.
                    let _ = set_for(&mut v.output_filters_effect, target, Filter::reported(applied.into(), Some(set)));
                }
            }
        }
    }
}

// ------------------------------------------------------------ voices

/// The mastering voice of `engine`, with the endpoint's `channels` and `rate`,
/// whose details say `flags`: its id, and the frames of a pass.
pub fn create_master(engine: u32, channels: u32, rate: u32, flags: u32) -> Result<(u32, u32), u32> {
    let (audio, object, master) = of_engine(engine, |e| (e.audio, e.object, e.master))?;
    if engine::in_callback(object) || master != 0 || channels == 0 || rate == 0 {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    let mut raw = GuestPtr::<Voice>::null();
    let out = GuestPtr::of(&mut raw);
    check(fa::FAudio_CreateMasteringVoice(audio, out, channels, rate, 0, 0, GuestPtr::null()))?;
    let quantum = mix::quantum(rate, engine::flags(object));
    let entry = VoiceEntry::new(engine, raw, Kind::Master, flags, channels, rate);
    let id = add(entry)?;
    if let Some(e) = STATE.write().engines.get_mut(engine) {
        e.master = id;
        e.quantum = quantum;
        e.pass_bytes = u64::from(quantum) * u64::from(channels) * size_of::<f32>() as u64;
    }
    Ok((id, quantum))
}

/// The new voice `entry` in the tables; without room, it goes.
fn add(entry: VoiceEntry) -> Result<u32, u32> {
    let added = STATE.write().voices.insert(entry);
    added.map_err(|entry| {
        Gone { raw: entry.raw, callbacks: entry.callbacks }.destroy();
        E_OUTOFMEMORY
    })
}

/// A list of sends as FAudio takes it.
fn voice_sends(sends: &[SendDescriptor]) -> VoiceSends {
    VoiceSends { send_count: sends.len() as u32, sends: at(sends).arg() }
}

/// The sends `given` (each a voice's id and its flags; `None`, a NULL list, is
/// the mastering voice) for `sender`, checked (D558 item 2): as the voice
/// keeps them, and as FAudio takes them.
fn resolve(engine: u32, sender: Sender, given: Option<Sends>) -> Result<(Sends, List<SendDescriptor>), u32> {
    let state = STATE.read();
    let sends = match given {
        Some(sends) => sends,
        None => {
            let master = state.engines.get(engine).map_or(0, |e| e.master);
            if master == 0 {
                return Err(XAUDIO2_E_INVALID_CALL);
            }
            collect([(master, 0)].into_iter())?
        }
    };
    let mut nodes = list(sends.len())?;
    let mut targets = list(sends.len())?;
    for &(id, flags) in &sends {
        let v = state.voices.get(id).filter(|v| v.engine == engine).ok_or(XAUDIO2_E_INVALID_CALL)?;
        nodes.push((flags, Node { id, kind: v.kind, rate: v.rate }));
        targets.push(SendDescriptor { flags, output_voice: v.raw.arg() });
    }
    rules::sends(sender, &nodes)?;
    Ok((sends, targets))
}

/// A pass as a voice's effects see it (D1603): the voice has resampled to the
/// rate of its targets, or to the mastering voice's without any.
#[derive(Clone, Copy, Debug)]
struct Pass {
    rate: u32,
    frames: u32,
}

impl Pass {
    /// For a voice of `engine` that sends to `sends`, or its mastering voice,
    /// which sends to none.
    fn of(engine: u32, sends: &Sends) -> Result<Pass, u32> {
        let state = STATE.read();
        let e = state.engines.get(engine).ok_or(XAUDIO2_E_INVALID_CALL)?;
        let rate_of = |id: u32| state.voices.get(id).map(|v| v.rate).ok_or(XAUDIO2_E_INVALID_CALL);
        let master = rate_of(e.master)?;
        let rate = sends.first().map_or(Ok(master), |&(target, _)| rate_of(target))?;
        Ok(Pass { rate, frames: mix::frames(e.quantum, rate, master) })
    }

    fn of_voice(id: u32) -> Result<Pass, u32> {
        let (engine, sends) = of_voice(id, |v| (v.engine, collect(v.sends.iter().copied())))?;
        Pass::of(engine, &sends?)
    }
}

/// What CreateSourceVoice is given, but for its format.
#[derive(Clone, Copy, Debug)]
pub struct SourceRequest<'a> {
    pub flags: u32,
    pub max_ratio: f32,
    pub callback: GuestPtr<IXAudio2VoiceCallback>,
    pub chain: &'a [ChainEntry],
}

/// CreateSourceVoice's part, `format` being the program's `WAVEFORMATEX` and
/// what follows it: the voice's id and its details.
pub fn create_source(
    engine: u32,
    format: &[u8],
    request: SourceRequest<'_>,
    sends: Option<Sends>,
) -> Result<(u32, VoiceDetails), u32> {
    let (audio, object, master) = of_engine(engine, |e| (e.audio, e.object, e.master))?;
    if engine::in_callback(object) {
        // D550 item 7: refused until a test shows FAudio's list walk
        // takes a voice added during the pass.
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    let format = format::source(format).map_err(|format::Refused| XAUDIO2_E_INVALID_CALL)?;
    let master_rate = of_voice(master, |m| m.rate)?;
    let flags = rules::source_flags(request.flags, format.rate, master_rate)?;
    let ratio = rules::max_ratio(request.max_ratio)?;
    let sender =
        Sender { node: Node { id: 0, kind: Kind::Source, rate: format.rate }, nosrc: flags & XAUDIO2_VOICE_NOSRC != 0 };
    let (sends, targets) = resolve(engine, sender, sends)?;
    let chain = Chain::new(request.chain, format.channels, format.rate, Pass::of(engine, &sends)?)?.lock()?;
    let callbacks = if request.callback.is_null() {
        None
    } else {
        Some(callbacks::of_voice(request.callback).ok_or(E_OUTOFMEMORY)?)
    };
    let mut raw = GuestPtr::<Voice>::null();
    let mut to = voice_sends(&targets);
    let mut descriptor = chain.descriptor();
    check(fa::FAudio_CreateSourceVoice(
        audio,
        GuestPtr::of(&mut raw),
        at(format.bytes()).cast(),
        request.flags,
        request.max_ratio,
        callbacks.as_ref().map_or(GuestPtr::null(), |c| GuestPtr::new(c.addr())),
        GuestPtr::of(&mut to),
        effects::optional(&mut descriptor),
    ))?;
    if ratio < 1.0 && flags & XAUDIO2_VOICE_NOPITCH == 0 {
        fa::FAudioSourceVoice_SetFrequencyRatio(raw, ratio, 0);
    }
    let mut entry = VoiceEntry::new(engine, raw, Kind::Source, flags, format.channels, format.rate);
    entry.callbacks = callbacks;
    entry.shape = Shape::of(&format);
    entry.max_ratio = request.max_ratio;
    entry.ratio = ratio;
    entry.sends = sends;
    finish(entry, chain)
}

/// What CreateSubmixVoice is given.
#[derive(Clone, Copy, Debug)]
pub struct SubmixRequest<'a> {
    pub channels: u32,
    pub rate: u32,
    pub flags: u32,
    pub stage: u32,
    pub chain: &'a [ChainEntry],
}

/// CreateSubmixVoice's part (D558 item 1): the voice's id and its details.
pub fn create_submix(
    engine: u32,
    request: SubmixRequest<'_>,
    sends: Option<Sends>,
) -> Result<(u32, VoiceDetails), u32> {
    let (audio, object, master) = of_engine(engine, |e| (e.audio, e.object, e.master))?;
    if engine::in_callback(object) || master == 0 {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    let (flags, stage) = (request.flags, request.stage);
    let (channels, rate) = rules::submix_args(request.channels, request.rate, flags)?;
    let kind = Kind::Submix { stage };
    let (sends, targets) = resolve(engine, Sender { node: Node { id: 0, kind, rate }, nosrc: false }, sends)?;
    let chain = Chain::new(request.chain, channels, rate, Pass::of(engine, &sends)?)?.lock()?;
    let mut raw = GuestPtr::<Voice>::null();
    let mut to = voice_sends(&targets);
    let mut descriptor = chain.descriptor();
    check(fa::FAudio_CreateSubmixVoice(
        audio,
        GuestPtr::of(&mut raw),
        channels,
        rate,
        flags,
        stage,
        GuestPtr::of(&mut to),
        effects::optional(&mut descriptor),
    ))?;
    let mut entry = VoiceEntry::new(engine, raw, kind, flags, channels, rate);
    entry.sends = sends;
    finish(entry, chain)
}

/// The new voice `entry` with its effect chain, in the tables: its id and its
/// details.
fn finish(mut entry: VoiceEntry, chain: Chain) -> Result<(u32, VoiceDetails), u32> {
    let details = details(&entry);
    entry.take_chain(chain);
    let id = add(entry)?;
    effects::link(id);
    default_matrices(id);
    Ok((id, details))
}

/// Windows' default matrix where it is not FAudio's (D561): set on each new
/// send of voice `id` before any pass.
fn default_matrices(id: u32) {
    for i in 0.. {
        let send = {
            let state = STATE.read();
            let Some(v) = state.voices.get(id) else { return };
            let Some(&(target, _)) = v.sends.get(i) else { return };
            state.voices.get(target).and_then(|t| {
                let levels = rules::default_matrix(v.out_channels, t.channels)?;
                Some((v.raw, t.raw, v.out_channels, t.channels, levels))
            })
        };
        if let Some((raw, to, source, destination, levels)) = send {
            fa::FAudioVoice_SetOutputMatrix(raw, to, source, destination, at(levels), 0);
        }
    }
}

/// SetOutputVoices (D558 item 2).
pub fn set_outputs(id: u32, sends: Option<Sends>) -> Result<(), u32> {
    let (raw, engine, kind, sender) = of_voice(id, |v| {
        let nosrc = v.is_source() && v.flags & XAUDIO2_VOICE_NOSRC != 0;
        (v.raw, v.engine, v.kind, Sender { node: Node { id, kind: v.kind, rate: v.rate }, nosrc })
    })?;
    if matches!(kind, Kind::Master) || engine::in_callback(of_engine(engine, |e| e.object)?) {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    let (sends, targets) = resolve(engine, sender, sends)?;
    let mut to = voice_sends(&targets);
    check(fa::FAudioVoice_SetOutputVoices(raw, GuestPtr::of(&mut to)))?;
    change(id, |v| {
        // Documented: the new sends start with default matrices.
        v.sends = sends;
        v.matrices.clear();
        v.output_filters.clear();
        v.output_filters_effect.clear();
    });
    default_matrices(id);
    Ok(())
}

/// DestroyVoice (D558 item 3); `Err` when the voice stays.
pub fn destroy(id: u32) -> Result<(), u32> {
    let (engine, master) = of_voice(id, |v| (v.engine, v.is_master()))?;
    let object = of_engine(engine, |e| e.object)?;
    let in_pass = engine::in_callback(object);
    let entry = {
        let mut state = STATE.write();
        // Windows: DestroyVoice of a send target, and of the mastering voice
        // with voices left, returns and the voice stays (r1
        // `life-destroy-send-target`; D554 item 10, `lifetime`).
        let stays = state.voices.iter().any(|(other, v)| {
            other != id && v.engine == engine && (master || v.sends.iter().any(|&(target, _)| target == id))
        });
        if stays || (master && in_pass) {
            return Err(XAUDIO2_E_INVALID_CALL);
        }
        let entry = state.voices.remove(id).ok_or(XAUDIO2_E_INVALID_CALL)?;
        if let Some(e) = state.engines.get_mut(engine).filter(|_| master) {
            e.master = 0;
            e.quantum = 0;
            e.pass_bytes = 0;
        }
        entry
    };
    effects::unlink(id, &entry.chain);
    let gone = Gone { raw: entry.raw, callbacks: entry.callbacks };
    if in_pass {
        // D550 item 7: after the pass, with no callback before.
        if let Some(block) = &gone.callbacks {
            callbacks::silence(block);
        }
        defer(engine, gone);
    } else if engine::ended_in_pass(object) {
        // FAudio waits for ever for a pass that a callback's ExitThread ended.
        gone.leave();
    } else if let Some(gone) = gone.destroy() {
        // A voice that is still to go sends to it.
        defer(engine, gone);
    }
    Ok(())
}

fn details(v: &VoiceEntry) -> VoiceDetails {
    VoiceDetails {
        creation_flags: v.flags,
        active_flags: v.flags,
        input_channels: v.channels,
        input_sample_rate: v.rate,
    }
}

pub fn voice_details(id: u32) -> Result<VoiceDetails, u32> {
    of_voice(id, details)
}

// ------------------------------------------------------------ source voices

pub fn start(id: u32, flags: u32, set: u32) -> Result<(), u32> {
    let raw = of_source(id, |v| v.raw)?;
    rules::start_flags(flags)?;
    rules::operation_set(set)?;
    check(fa::FAudioSourceVoice_Start(raw, flags, set))?;
    change(id, |v| v.started = true);
    Ok(())
}

pub fn stop(id: u32, flags: u32, set: u32) -> Result<(), u32> {
    let raw = of_source(id, |v| v.raw)?;
    rules::stop_flags(flags)?;
    rules::operation_set(set)?;
    check(fa::FAudioSourceVoice_Stop(raw, flags, set))?;
    change(id, |v| v.started = false);
    Ok(())
}

/// FAudio's state of a source voice, with `XAUDIO2_VOICE_NOSAMPLESPLAYED`
/// among `flags` or not.
fn faudio_state(raw: GuestPtr<Voice>, flags: u32) -> VoiceState {
    let mut state = VoiceState::default();
    fa::FAudioSourceVoice_GetState(raw, GuestPtr::of(&mut state), flags & XAUDIO2_VOICE_NOSAMPLESPLAYED);
    state
}

/// SubmitSourceBuffer (D551, D554 item 8, D556); `wma` comes with an xWMA
/// voice's buffer alone (D1602).
pub fn submit(id: u32, buffer: Xaudio2Buffer, wma: GuestPtr<Xaudio2BufferWma>) -> Result<(), u32> {
    let (raw, shape) = of_source(id, |v| (v.raw, v.shape))?;
    let queued = faudio_state(raw, XAUDIO2_VOICE_NOSAMPLESPLAYED).buffers_queued;
    let whole = buffer.audio_bytes.checked_div(shape.block_align).unwrap_or(0);
    let packets = packets::read(wma, whole)?;
    let mut buffer = buffer::fit(buffer, &shape, packets);
    buffer::check(&buffer, &shape, queued, packets)?;
    if !readable(nt_types::wide(buffer.audio_data), u64::from(buffer.audio_bytes)) {
        base::restriction(
            BIT_UNREADABLE,
            &[b"restriction xaudio2-unreadable-buffer absent: SubmitSourceBuffer: the audio data is not readable \
                guest memory (E_INVALIDARG, D551)"],
        );
        return Err(E_INVALIDARG);
    }
    let mut decoded = packets.map(|p| packets::for_faudio(p.decoded)).transpose()?;
    let wma = effects::optional(&mut decoded);
    check(fa::FAudioSourceVoice_SubmitSourceBuffer(raw, GuestPtr::of(&mut buffer), wma))
}

/// Can every page of the `bytes` at `start` be read (D551 item 1)?
fn readable(start: u64, bytes: u64) -> bool {
    const COMMIT: u32 = 0x1000;
    /// READONLY, READWRITE, WRITECOPY and their EXECUTE forms; with GUARD
    /// (0x100), a read faults.
    const READ: u32 = 0x02 | 0x04 | 0x08 | 0x20 | 0x40 | 0x80;
    const GUARD: u32 = 0x100;
    const CURRENT_PROCESS: u64 = u64::MAX;
    let Some(end) = start.checked_add(bytes) else { return false };
    let mut at = start;
    while at < end {
        let mut region = MemoryBasicInformation::default();
        let size = size_of::<MemoryBasicInformation>() as u64;
        let info = GuestPtr::of(&mut region).addr();
        if k::NtQueryVirtualMemory(CURRENT_PROCESS, at, 0, info, size, 0) != 0
            || region.state != COMMIT
            || region.protect & READ == 0
            || region.protect & GUARD != 0
        {
            return false;
        }
        let next = nt_types::wide(region.base_address).saturating_add(nt_types::wide(region.region_size));
        if next <= at {
            return false;
        }
        at = next;
    }
    true
}

pub fn flush(id: u32) -> Result<(), u32> {
    check(fa::FAudioSourceVoice_FlushSourceBuffers(of_source(id, |v| v.raw)?))
}

pub fn discontinuity(id: u32) -> Result<(), u32> {
    check(fa::FAudioSourceVoice_Discontinuity(of_source(id, |v| v.raw)?))
}

pub fn exit_loop(id: u32, set: u32) -> Result<(), u32> {
    let raw = of_source(id, |v| v.raw)?;
    rules::operation_set(set)?;
    check(fa::FAudioSourceVoice_ExitLoop(raw, set))
}

/// GetState into the program's `out`: with `XAUDIO2_VOICE_NOSAMPLESPLAYED` only
/// the bytes before SamplesPlayed (D554 item 8).
pub fn state(id: u32, out: GuestPtr<VoiceState>, flags: u32) {
    let Ok(raw) = of_source(id, |v| v.raw) else { return };
    let mut state = faudio_state(raw, flags);
    if flags & XAUDIO2_VOICE_NOSAMPLESPLAYED == 0 {
        out.write(state);
    } else {
        let bytes = core::mem::offset_of!(VoiceState, samples_played) as u64;
        copy(out.addr(), GuestPtr::of(&mut state).addr(), bytes);
    }
}

pub fn set_frequency_ratio(id: u32, ratio: f32, set: u32) -> Result<(), u32> {
    let (raw, flags, max) = of_source(id, |v| (v.raw, v.flags, v.max_ratio))?;
    if flags & XAUDIO2_VOICE_NOPITCH != 0 {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    rules::operation_set(set)?;
    // NaN: S_OK and nothing changes (r3 `matrix-ratio-nan`, D561).
    match rules::frequency_ratio(ratio, max) {
        Some(ratio) => check(fa::FAudioSourceVoice_SetFrequencyRatio(raw, ratio, set)),
        None => Ok(()),
    }
}

/// The ratio in effect after the last pass (D558 item 5).
pub fn frequency_ratio(id: u32) -> Result<f32, u32> {
    of_source(id, |v| v.ratio)
}

/// SetSourceSampleRate (D558 item 5).
pub fn set_source_rate(id: u32, rate: u32) -> Result<(), u32> {
    let (raw, others) = {
        let state = STATE.read();
        let v = state.voices.get(id).filter(|v| v.is_source()).ok_or(XAUDIO2_E_INVALID_CALL)?;
        let mut targets = v.sends.iter().filter_map(|&(target, _)| state.voices.get(target));
        (v.raw, v.flags & XAUDIO2_VOICE_NOSRC != 0 && targets.any(|t| t.rate != rate))
    };
    rules::source_rate(rate)?;
    if others || faudio_state(raw, XAUDIO2_VOICE_NOSAMPLESPLAYED).buffers_queued != 0 {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    check(fa::FAudioSourceVoice_SetSourceSampleRate(raw, rate))?;
    change(id, |v| v.rate = rate);
    Ok(())
}

// ------------------------------------------------------------ levels

/// SetVolume, on any voice (D558 item 4).
pub fn set_volume(id: u32, volume: f32, set: u32) -> Result<(), u32> {
    let raw = of_voice(id, |v| v.raw)?;
    rules::level(volume)?;
    rules::operation_set(set)?;
    check(fa::FAudioVoice_SetVolume(raw, volume, set))
}

/// The program's `levels`, as they are and as FAudio mixes with them: any
/// level is taken and answered as it was set (D561).
fn take_levels(levels: GuestPtr<f32>, n: usize) -> Result<(List<f32>, List<f32>), u32> {
    let set = collect((0..n).map(|i| levels.add(i).read()))?;
    let mixed = collect(set.iter().map(|&l| rules::mix_level(l)))?;
    Ok((set, mixed))
}

/// SetChannelVolumes (D558 item 4).
pub fn set_channel_volumes(id: u32, channels: u32, levels: GuestPtr<f32>, set: u32) -> Result<(), u32> {
    let (raw, count, master) = of_voice(id, |v| (v.raw, v.out_channels, v.is_master()))?;
    if master || channels != count {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    let (levels, mixed) = take_levels(levels, channels as usize)?;
    rules::operation_set(set)?;
    check(fa::FAudioVoice_SetChannelVolumes(raw, channels, at(&mixed), set))?;
    change(id, |v| v.channel_volumes = Some(levels));
    Ok(())
}

/// The program's array `out` gets the levels most recently set.
pub fn channel_volumes(id: u32, channels: u32, out: GuestPtr<f32>) -> Result<(), u32> {
    let (raw, count, master, set) = of_voice(id, |v| {
        let set = v.channel_volumes.as_deref().map(|l| collect(l.iter().copied()));
        (v.raw, v.out_channels, v.is_master(), set)
    })?;
    if channels != count {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    match set.transpose()? {
        Some(levels) => GuestSlice::new(out, levels.len()).copy_from(&levels),
        // The mastering voice's: nothing written (r3
        // `matrix-master-chvol-values`, D561).
        None if master => return Err(XAUDIO2_E_INVALID_CALL),
        None => fa::FAudioVoice_GetChannelVolumes(raw, channels, out),
    }
    Ok(())
}

/// A send of a voice.
#[derive(Clone, Copy)]
struct Send {
    /// The voice, and the channels it sends.
    raw: GuestPtr<Voice>,
    source: u32,
    /// The target.
    target: u32,
    to: GuestPtr<Voice>,
    destination: u32,
    /// `XAUDIO2_SEND_USEFILTER` or 0.
    flags: u32,
}

/// Voice `id`'s send to `target` (0, a NULL destination: its only send).
fn send_of(id: u32, target: u32) -> Result<Send, u32> {
    let state = STATE.read();
    let v = state.voices.get(id).ok_or(XAUDIO2_E_INVALID_CALL)?;
    let send = match (target, v.sends.as_slice()) {
        (0, [only]) => Some(only),
        (0, _) => None,
        (_, sends) => sends.iter().find(|s| s.0 == target),
    };
    let &(target, flags) = send.ok_or(XAUDIO2_E_INVALID_CALL)?;
    let t = state.voices.get(target).ok_or(XAUDIO2_E_INVALID_CALL)?;
    Ok(Send { raw: v.raw, source: v.out_channels, target, to: t.raw, destination: t.channels, flags })
}

/// [`send_of`] for a matrix of `source` by `destination` levels.
fn matrix_send(id: u32, target: u32, source: u32, destination: u32) -> Result<Send, u32> {
    let send = send_of(id, target)?;
    if (source, destination) == (send.source, send.destination) { Ok(send) } else { Err(XAUDIO2_E_INVALID_CALL) }
}

/// SetOutputMatrix (D558 item 4).
pub fn set_matrix(
    id: u32,
    target: u32,
    source: u32,
    destination: u32,
    levels: GuestPtr<f32>,
    set: u32,
) -> Result<(), u32> {
    let send = matrix_send(id, target, source, destination)?;
    let (levels, mixed) = take_levels(levels, source as usize * destination as usize)?;
    rules::operation_set(set)?;
    check(fa::FAudioVoice_SetOutputMatrix(send.raw, send.to, source, destination, at(&mixed), set))?;
    change(id, |v| set_for(&mut v.matrices, send.target, levels)).unwrap_or(Ok(()))
}

/// The program's array `out` gets the levels most recently set, else the
/// matrix in effect.
pub fn matrix(id: u32, target: u32, source: u32, destination: u32, out: GuestPtr<f32>) -> Result<(), u32> {
    let send = matrix_send(id, target, source, destination)?;
    let set = of_voice(id, |v| v.matrices.iter().find(|m| m.0 == send.target).map(|m| collect(m.1.iter().copied())))?;
    match set.transpose()? {
        Some(levels) => GuestSlice::new(out, levels.len()).copy_from(&levels),
        None => fa::FAudioVoice_GetOutputMatrix(send.raw, send.to, source, destination, out),
    }
    Ok(())
}

// ------------------------------------------------------------ filters

/// The program's filter `p`, checked, and as FAudio takes it.
fn take_filter(p: GuestPtr<FilterParameters>) -> Result<(Filter, FilterParameters), u32> {
    let filter = Filter::from(p.read()).check()?;
    Ok((filter, filter.for_faudio().into()))
}

/// SetFilterParameters (D558 item 6).
pub fn set_filter(id: u32, p: GuestPtr<FilterParameters>, set: u32) -> Result<(), u32> {
    let raw = filter_voice(id, |v| v.raw)?;
    let (filter, mut faudio) = take_filter(p)?;
    rules::operation_set(set)?;
    check(fa::FAudioVoice_SetFilterParameters(raw, GuestPtr::of(&mut faudio), set))?;
    change(id, |v| v.filter = Some(filter));
    Ok(())
}

/// The parameters in effect (as of the passes that processed the voice, D561);
/// `Err` without `XAUDIO2_VOICE_USEFILTER` (r1 `par-filter-get-nouse`).
pub fn filter(id: u32) -> Result<FilterParameters, u32> {
    filter_voice(id, |v| v.filter_effect.into())
}

/// [`of_voice`] for a voice made with `XAUDIO2_VOICE_USEFILTER`.
fn filter_voice<R>(id: u32, f: impl FnOnce(&VoiceEntry) -> R) -> Result<R, u32> {
    let has = |v: &VoiceEntry| !v.is_master() && v.flags & XAUDIO2_VOICE_USEFILTER != 0;
    of_voice(id, |v| has(v).then(|| f(v)))?.ok_or(XAUDIO2_E_INVALID_CALL)
}

/// [`send_of`] for a send with `XAUDIO2_SEND_USEFILTER`.
fn filter_send(id: u32, target: u32) -> Result<Send, u32> {
    send_of(id, target)
        .and_then(|s| if s.flags & XAUDIO2_SEND_USEFILTER != 0 { Ok(s) } else { Err(XAUDIO2_E_INVALID_CALL) })
}

/// SetOutputFilterParameters (D558 item 6).
pub fn set_output_filter(id: u32, target: u32, p: GuestPtr<FilterParameters>, set: u32) -> Result<(), u32> {
    let send = filter_send(id, target)?;
    let (filter, mut faudio) = take_filter(p)?;
    rules::operation_set(set)?;
    check(fa::FAudioVoice_SetOutputFilterParameters(send.raw, send.to, GuestPtr::of(&mut faudio), set))?;
    change(id, |v| set_for(&mut v.output_filters, send.target, filter)).unwrap_or(Ok(()))
}

/// The parameters in effect (D561); `Err` for a send without
/// `XAUDIO2_SEND_USEFILTER`.
pub fn output_filter(id: u32, target: u32) -> Result<FilterParameters, u32> {
    let send = filter_send(id, target)?;
    of_voice(id, |v| {
        let f = v.output_filters_effect.iter().find(|m| m.0 == send.target).map(|m| m.1);
        f.unwrap_or(rules::IN_EFFECT_DEFAULT).into()
    })
}

// ------------------------------------------------------------ performance

/// GetPerformanceData (D558 item 8), but for the latency and the glitches,
/// which the engine's object has. No XMA voice exists.
pub fn performance(id: u32) -> Result<PerformanceData, u32> {
    let audio = of_engine(id, |e| e.audio)?;
    let mut counts = PerformanceData::default();
    fa::FAudio_GetPerformanceData(audio, GuestPtr::of(&mut counts));
    let mut state = STATE.write();
    let engine = state.engines.get_mut(id).ok_or(XAUDIO2_E_INVALID_CALL)?;
    let quantum = u64::from(engine.quantum);
    let clock = core::mem::replace(&mut engine.perf, PerfClock::new());
    let total = nanoseconds(clock.since, engine.perf.since);
    let (mut resamplers, mut matrix_mixes, mut memory) = (0u32, 0u32, 0u64);
    for (_, v) in state.voices.iter().filter(|(_, v)| v.engine == id) {
        let buffer = u64::from(v.channels) * quantum * 4;
        // r3 `perf2-*` (D561): each started source voice resamples, whatever
        // its rate and ratio (a NOSRC one does not: minwine's reading); a
        // submix only into another rate.
        let resamples = match v.kind {
            Kind::Master => {
                memory += 3 * buffer;
                continue;
            }
            Kind::Source => {
                memory += buffer;
                if !v.started {
                    continue;
                }
                v.flags & XAUDIO2_VOICE_NOSRC == 0
            }
            Kind::Submix { .. } => {
                memory += buffer;
                let target = v.sends.first().and_then(|&(target, _)| state.voices.get(target));
                target.is_some_and(|t| t.rate != v.rate)
            }
        };
        if resamples && !v.sends.is_empty() {
            resamplers += 1;
        }
        matrix_mixes += v.sends.len() as u32;
    }
    Ok(PerformanceData {
        audio_cycles_since_last_query: clock.busy,
        total_cycles_since_last_query: total,
        minimum_cycles_per_quantum: u32::try_from(clock.min).unwrap_or(u32::MAX),
        maximum_cycles_per_quantum: u32::try_from(clock.max).unwrap_or(u32::MAX),
        memory_usage_in_bytes: u32::try_from(memory).unwrap_or(u32::MAX),
        active_source_voice_count: counts.active_source_voice_count,
        total_source_voice_count: counts.total_source_voice_count,
        active_submix_voice_count: counts.active_submix_voice_count,
        active_resampler_count: resamplers,
        active_matrix_mix_count: matrix_mixes,
        ..PerformanceData::default()
    })
}
