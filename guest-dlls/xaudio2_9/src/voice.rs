//! IXAudio2SourceVoice, IXAudio2SubmixVoice and IXAudio2MasteringVoice:
//! full vtables in `xaudio2.h`'s order (`xaudio2::slots`). Voices are not
//! COM objects. A voice object is a heap block: its vtable, its engine, its
//! operation 115 id, its kind, channels, rate, the last volume set
//! (GetVolume answers it, D554 item 10, D558 item 4) and its creation
//! flags ([`Voice`]).
//!
//! The facade turns the program's voice pointers (send lists, the
//! destinations of SetOutputMatrix and the output filters) into operation
//! 115 ids: a pointer that is not one of this DLL's voices of the same
//! engine is `XAUDIO2_E_INVALID_CALL` (Windows faults on another engine's,
//! D554 item 7). The rules themselves (D558) are the runtime's, through
//! `crates/xaudio2`.
//!
//! Effect chains (D560 item 4) reach the runtime as effect ids: only this
//! DLL's effect objects ([`crate::effect`]); a program's own XAPO is
//! refused with `E_NOTIMPL` and one `restriction xaudio2-custom-xapo
//! absent` line (D549 item 5). EnableEffect, DisableEffect,
//! GetEffectState and Set/GetEffectParameters are the runtime's (D560 item
//! 5).

use core::sync::atomic::{AtomicU64, Ordering};

use alloc::vec::Vec;

use guest_common::com::{IUnknown, IXAudio2VoiceCallback};
use guest_common::field;
use nt_types::abi::{
    EffectChain, EffectDescriptor, FilterParameters, SendDescriptor, VoiceDetails, VoiceSends, VoiceState,
    WaveFormatEx, Xaudio2Buffer, Xaudio2BufferWma,
};
use nt_types::wide;
use nt_types::window::xaudio2::{self as sel, ChainEntry, SendEntry};
use xaudio2::effect::Kind;
use xaudio2::flags::XAUDIO2_VOICE_NOPITCH;
use xaudio2::hr::*;

use crate::base::{self, answer, check, x, xh};
use crate::engine::{self, Engine};
use crate::imports::{HeapBlock, ProcessHeap};
use crate::ptr::{GuestPtr, read_bytes_into};
use crate::{effect, f};

/// A voice: a zeroed 64-byte process-heap block whose address the
/// program holds as its IXAudio2SourceVoice, IXAudio2SubmixVoice or
/// IXAudio2MasteringVoice pointer (voices have no IUnknown and no
/// reference count). The program, the engine thread and other program
/// threads reach it, so it is reached only through `GuestPtr`
/// projections (D688 rule 1). `rate` and `volume` change, by one atomic
/// store; the rest is set before the program has it.
///
/// A pointer that the program gives as another voice (a send's target) may
/// be anything: [`voice_id`] finds out.
#[repr(C)]
pub struct Voice {
    /// The IXAudio2*Voice vtable, which tells the kind apart.
    pub vtbl: u64,
    pub engine: GuestPtr<Engine>,
    /// The operation 115 voice id.
    pub id: u32,
    /// `SOURCE`, `MASTER` or `SUBMIX`.
    pub kind: u32,
    pub channels: u32,
    pub rate: u32,
    /// The volume most recently set (D554 item 10).
    pub volume: f32,
    /// The creation flags.
    pub flags: u32,
    /// Keeps the block's size (D1337).
    pub _pad: [u32; PAD],
}

const PAD: usize = if size_of::<nt_types::Ptr>() == 4 { 7 } else { 6 };

/// The program can see the block's size (D688 rule 3).
const _: () = assert!(size_of::<Voice>() == 64);

const SOURCE: u32 = 1;
const MASTER: u32 = 2;
const SUBMIX: u32 = 3;

static VT_SOURCE: AtomicU64 = AtomicU64::new(0);
static VT_MASTER: AtomicU64 = AtomicU64::new(0);
static VT_SUBMIX: AtomicU64 = AtomicU64::new(0);

/// IXAudio2Voice's 19 slots.
fn common() -> [u64; 19] {
    [
        f!(get_voice_details),
        f!(set_output_voices),
        f!(set_effect_chain),
        f!(enable_effect),
        f!(disable_effect),
        f!(get_effect_state),
        f!(set_effect_parameters),
        f!(get_effect_parameters),
        f!(set_filter_parameters),
        f!(get_filter_parameters),
        f!(set_output_filter_parameters),
        f!(get_output_filter_parameters),
        f!(set_volume),
        f!(get_volume),
        f!(set_channel_volumes),
        f!(get_channel_volumes),
        f!(set_output_matrix),
        f!(get_output_matrix),
        f!(destroy_voice),
    ]
}

pub fn init() -> bool {
    let mut source = [0u64; 29];
    source[..19].copy_from_slice(&common());
    source[19..].copy_from_slice(&[
        f!(start),
        f!(stop),
        f!(submit_source_buffer),
        f!(flush_source_buffers),
        f!(discontinuity),
        f!(exit_loop),
        f!(get_state),
        f!(set_frequency_ratio),
        f!(get_frequency_ratio),
        f!(set_source_sample_rate),
    ]);
    let mut master = [0u64; 20];
    master[..19].copy_from_slice(&common());
    master[19] = f!(get_channel_mask);
    // IXAudio2SubmixVoice adds nothing to IXAudio2Voice.
    let (s, m, x) = (base::vtable(&source), base::vtable(&master), base::vtable(&common()));
    VT_SOURCE.store(s, Ordering::Release);
    VT_MASTER.store(m, Ordering::Release);
    VT_SUBMIX.store(x, Ordering::Release);
    s != 0 && m != 0 && x != 0
}

/// Voice `v`'s id, as operation 115 takes it.
pub fn id(v: GuestPtr<Voice>) -> u64 {
    u64::from(field!(v, Voice.id).read())
}

/// A voice object, the program's (or, for the mastering voice, the
/// engine's) from here until [`free`]; `None` without memory.
fn make(e: GuestPtr<Engine>, vt: u64, kind: u32, vid: u32, details: VoiceDetails) -> Option<GuestPtr<Voice>> {
    let object = HeapBlock::new_zeroed(size_of::<Voice>() as u64)?;
    let v = GuestPtr::<Voice>::new(object.into_raw());
    field!(v, Voice.vtbl).write(vt);
    field!(v, Voice.engine).write(e);
    field!(v, Voice.id).write(vid);
    field!(v, Voice.kind).write(kind);
    field!(v, Voice.channels).write(details.input_channels);
    field!(v, Voice.rate).store(details.input_sample_rate);
    field!(v, Voice.volume).store(1.0);
    field!(v, Voice.flags).write(details.creation_flags);
    Some(v)
}

/// Free the destroyed voice `v`'s object, which [`make`] made (NULL:
/// nothing).
pub fn free(v: GuestPtr<Voice>) {
    drop(HeapBlock::from_raw(v.addr()));
}

/// The mastering voice's object (on the engine thread).
pub fn make_master(e: GuestPtr<Engine>, vid: u32, channels: u32, rate: u32) -> Option<GuestPtr<Voice>> {
    let details = VoiceDetails { input_channels: channels, input_sample_rate: rate, ..VoiceDetails::default() };
    make(e, VT_MASTER.load(Ordering::Acquire), MASTER, vid, details)
}

/// Is `p` one of this DLL's voices? `p` is the program's pointer, not NULL,
/// read before anything validates it (a bad one faults in the program, as on
/// Windows).
fn is_voice(p: GuestPtr<Voice>) -> bool {
    let vt = wide(p.cast::<nt_types::Ptr>().read());
    [&VT_SOURCE, &VT_MASTER, &VT_SUBMIX].iter().any(|ours| vt == ours.load(Ordering::Acquire))
}

/// The operation 115 id of the program's voice pointer `p`, a voice of
/// engine `e`: 0 for NULL, `XAUDIO2_E_INVALID_CALL` for anything else.
fn voice_id(e: GuestPtr<Engine>, p: GuestPtr<Voice>) -> Result<u64, u32> {
    if p.is_null() {
        return Ok(0);
    }
    if !is_voice(p) || engine_of(p) != e {
        // Not a voice, or another engine's voice (Windows faults on the
        // last, D554 item 7).
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    Ok(id(p))
}

/// A send list as operation 115 takes it: [`SendEntry`]s (D715), or the
/// count `SENDS_DEFAULT` for a NULL list (D558 item 2).
struct SendIds {
    ids: Vec<SendEntry, ProcessHeap>,
    count: u64,
}

impl SendIds {
    fn empty(count: u64) -> SendIds {
        SendIds { ids: Vec::new_in(ProcessHeap::new()), count }
    }

    /// The list's address for operation 115 (0: none).
    fn at(&self) -> u64 {
        if self.ids.is_empty() { 0 } else { self.ids.as_ptr() as u64 }
    }
}

/// The program's `XAUDIO2_VOICE_SENDS *` of a voice of engine `e`.
fn send_ids(e: GuestPtr<Engine>, sends: GuestPtr<VoiceSends>) -> Result<SendIds, u32> {
    if sends.is_null() {
        return Ok(SendIds::empty(sel::SENDS_DEFAULT));
    }
    let count = u64::from(field!(sends, VoiceSends.send_count).read());
    let list = GuestPtr::<SendDescriptor>::new(wide(field!(sends, VoiceSends.sends).read()));
    if count == 0 {
        return Ok(SendIds::empty(0));
    }
    if list.is_null() {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    let mut out = SendIds::empty(count);
    out.ids.try_reserve_exact(count as usize).map_err(|_| E_OUTOFMEMORY)?;
    for i in 0..count as usize {
        // `pOutputVoice` first, then the flags, as before.
        let d = list.add(i);
        let target = GuestPtr::<Voice>::new(wide(field!(d, SendDescriptor.output_voice).read()));
        if target.is_null() {
            return Err(XAUDIO2_E_INVALID_CALL);
        }
        out.ids
            .push(SendEntry { voice: voice_id(e, target)?, flags: u64::from(field!(d, SendDescriptor.flags).read()) });
    }
    Ok(out)
}

/// An effect chain as operation 115 takes it: [`ChainEntry`]s (D715); a
/// NULL chain or a count of 0 is none.
pub struct ChainIds {
    ids: Vec<ChainEntry, ProcessHeap>,
}

impl ChainIds {
    fn empty() -> ChainIds {
        ChainIds { ids: Vec::new_in(ProcessHeap::new()) }
    }

    /// The chain's address for operation 115 (0: none).
    pub fn at(&self) -> u64 {
        if self.ids.is_empty() { 0 } else { self.ids.as_ptr() as u64 }
    }

    pub fn count(&self) -> u64 {
        self.ids.len() as u64
    }
}

/// The most effects one chain may have (the runtime's bound).
const MAX_CHAIN: u64 = 64;
/// [`base::restriction`]'s bit for the custom XAPO line.
const BIT_CUSTOM_XAPO: u32 = 41;

/// The program's `XAUDIO2_EFFECT_CHAIN *` (D560 item 4).
pub fn chain_ids(chain: GuestPtr<EffectChain>) -> Result<ChainIds, u32> {
    let count = if chain.is_null() { 0 } else { u64::from(field!(chain, EffectChain.effect_count).read()) };
    if count == 0 {
        return Ok(ChainIds::empty());
    }
    let list = GuestPtr::<EffectDescriptor>::new(wide(field!(chain, EffectChain.effect_descriptors).read()));
    if list.is_null() || count > MAX_CHAIN {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    let mut out = ChainIds::empty();
    out.ids.try_reserve_exact(count as usize).map_err(|_| E_OUTOFMEMORY)?;
    for i in 0..count as usize {
        let d = list.add(i);
        let p = GuestPtr::<IUnknown>::new(wide(field!(d, EffectDescriptor.effect).read()));
        if p.is_null() {
            return Err(XAUDIO2_E_INVALID_CALL);
        }
        let Some(eid) = effect::id_of(p) else {
            base::restriction(
                BIT_CUSTOM_XAPO,
                &[b"restriction xaudio2-custom-xapo absent: a program's own XAPO in an effect chain (E_NOTIMPL, \
                    D549 item 5, D560 item 4; owner M11)"],
            );
            return Err(E_NOTIMPL);
        };
        out.ids.push(ChainEntry {
            effect: eid,
            initial_state: u64::from(field!(d, EffectDescriptor.initial_state).read()),
            output_channels: u64::from(field!(d, EffectDescriptor.output_channels).read()),
        });
    }
    Ok(out)
}

/// The voice object of the new voice `vid`, from its details; `out` gets
/// it.
fn finish(e: GuestPtr<Engine>, out: GuestPtr<GuestPtr<Voice>>, vt: &AtomicU64, kind: u32, vid: u32) -> Result<(), u32> {
    let mut details = VoiceDetails::default();
    xh(sel::VOICE_DETAILS, &[u64::from(vid), GuestPtr::of(&mut details).addr()]);
    let Some(v) = make(e, vt.load(Ordering::Acquire), kind, vid, details) else {
        xh(sel::VOICE_DESTROY, &[u64::from(vid)]);
        return Err(E_OUTOFMEMORY);
    };
    out.write(v);
    Ok(())
}

/// IXAudio2::CreateSourceVoice (D554 item 7, D556, D558 item 2).
#[allow(clippy::too_many_arguments)]
pub fn create_source(
    e: GuestPtr<Engine>,
    out: GuestPtr<GuestPtr<Voice>>,
    format: GuestPtr<WaveFormatEx>,
    flags: u32,
    max_ratio: f32,
    callback: GuestPtr<IXAudio2VoiceCallback>,
    sends: GuestPtr<VoiceSends>,
    chain: GuestPtr<EffectChain>,
) -> Result<(), u32> {
    if out.is_null() || format.is_null() {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    let fx = chain_ids(chain)?;
    let ids = send_ids(e, sends)?;
    // The WAVEFORMATEX, then as much of the format as it says (copies in).
    let mut head = [0u8; xaudio2::format::WAVEFORMATEX_SIZE];
    read_bytes_into(format.cast(), &mut head);
    let n = xaudio2::format::size_to_read(&head);
    let mut fmt = [0u8; xaudio2::format::MAX_SIZE];
    read_bytes_into(format.cast(), &mut fmt[..n]);
    let (h, vid) = x(
        sel::SOURCE_CREATE,
        &[
            engine::id(e),
            fmt.as_ptr() as u64,
            n as u64,
            u64::from(flags),
            u64::from(max_ratio.to_bits()),
            callback.addr(),
            ids.at(),
            ids.count,
            fx.at(),
            fx.count(),
        ],
    );
    check(h)?;
    finish(e, out, &VT_SOURCE, SOURCE, vid)
}

/// IXAudio2::CreateSubmixVoice (D558 item 1).
#[allow(clippy::too_many_arguments)]
pub fn create_submix(
    e: GuestPtr<Engine>,
    out: GuestPtr<GuestPtr<Voice>>,
    channels: u32,
    rate: u32,
    flags: u32,
    stage: u32,
    sends: GuestPtr<VoiceSends>,
    chain: GuestPtr<EffectChain>,
) -> Result<(), u32> {
    if out.is_null() || engine::in_callback(e) {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    let fx = chain_ids(chain)?;
    let ids = send_ids(e, sends)?;
    let (h, vid) = x(
        sel::SUBMIX_CREATE,
        &[
            engine::id(e),
            u64::from(channels),
            u64::from(rate),
            u64::from(flags),
            u64::from(stage),
            ids.at(),
            ids.count,
            fx.at(),
            fx.count(),
        ],
    );
    check(h)?;
    finish(e, out, &VT_SUBMIX, SUBMIX, vid)
}

fn flags(v: GuestPtr<Voice>) -> u32 {
    field!(v, Voice.flags).read()
}

fn engine_of(v: GuestPtr<Voice>) -> GuestPtr<Engine> {
    field!(v, Voice.engine).read()
}

fn is_master(v: GuestPtr<Voice>) -> bool {
    field!(v, Voice.kind).read() == MASTER
}

// ------------------------------------------------------------ IXAudio2Voice

extern "system" fn get_voice_details(this: GuestPtr<Voice>, out: GuestPtr<VoiceDetails>) {
    if !out.is_null() {
        xh(sel::VOICE_DETAILS, &[id(this), out.addr()]);
    }
}

/// D558 item 2: the mastering voice's is refused (r1 `par-master-outputs`).
extern "system" fn set_output_voices(this: GuestPtr<Voice>, sends: GuestPtr<VoiceSends>) -> u32 {
    if is_master(this) {
        return XAUDIO2_E_INVALID_CALL;
    }
    answer(|| {
        let ids = send_ids(engine_of(this), sends)?;
        check(xh(sel::OUTPUT_VOICES, &[id(this), ids.at(), ids.count]))
    })
}

/// D560 item 4.
extern "system" fn set_effect_chain(this: GuestPtr<Voice>, chain: GuestPtr<EffectChain>) -> u32 {
    answer(|| {
        let fx = chain_ids(chain)?;
        check(xh(sel::CHAIN, &[id(this), fx.at(), fx.count()]))
    })
}

/// D560 item 5 (r1 `enable-1`).
extern "system" fn enable_effect(this: GuestPtr<Voice>, index: u32, set: u32) -> u32 {
    xh(sel::EFFECT_ENABLE, &[id(this), u64::from(index), 1, u64::from(set)])
}

extern "system" fn disable_effect(this: GuestPtr<Voice>, index: u32, set: u32) -> u32 {
    xh(sel::EFFECT_ENABLE, &[id(this), u64::from(index), 0, u64::from(set)])
}

/// Nothing written for an index past the chain.
extern "system" fn get_effect_state(this: GuestPtr<Voice>, index: u32, enabled: GuestPtr<u32>) {
    let (h, on) = x(sel::EFFECT_STATE, &[id(this), u64::from(index)]);
    if h == S_OK {
        enabled.write(on);
    }
}

extern "system" fn set_effect_parameters(
    this: GuestPtr<Voice>,
    index: u32,
    p: GuestPtr<u8>,
    size: u32,
    set: u32,
) -> u32 {
    if p.is_null() {
        return XAUDIO2_E_INVALID_CALL;
    }
    xh(sel::EFFECT_SET, &[id(this), u64::from(index), p.addr(), u64::from(size), u64::from(set)])
}

extern "system" fn get_effect_parameters(this: GuestPtr<Voice>, index: u32, p: GuestPtr<u8>, size: u32) -> u32 {
    if p.is_null() {
        return XAUDIO2_E_INVALID_CALL;
    }
    effect::levels(
        p,
        size,
        || x(sel::EFFECT_KIND, &[id(this), u64::from(index)]) == (S_OK, Kind::VolumeMeter.code() as u32),
        |p, size| xh(sel::EFFECT_GET, &[id(this), u64::from(index), p.addr(), size]),
    )
}

/// D558 item 6 (r1 `par-filter-*`).
extern "system" fn set_filter_parameters(this: GuestPtr<Voice>, p: GuestPtr<FilterParameters>, set: u32) -> u32 {
    if p.is_null() {
        return XAUDIO2_E_INVALID_CALL;
    }
    xh(sel::FILTER, &[id(this), p.addr(), u64::from(set)])
}

/// The parameters in effect; without `XAUDIO2_VOICE_USEFILTER` nothing is
/// written (r1 `par-filter-get-nouse-values`).
extern "system" fn get_filter_parameters(this: GuestPtr<Voice>, out: GuestPtr<FilterParameters>) {
    if !out.is_null() {
        xh(sel::FILTER_GET, &[id(this), out.addr()]);
    }
}

/// D558 item 6 (r1 `par-outfilter-nouse`).
extern "system" fn set_output_filter_parameters(
    this: GuestPtr<Voice>,
    dest: GuestPtr<Voice>,
    p: GuestPtr<FilterParameters>,
    set: u32,
) -> u32 {
    if p.is_null() {
        return XAUDIO2_E_INVALID_CALL;
    }
    answer(|| {
        let d = voice_id(engine_of(this), dest)?;
        check(xh(sel::OUTPUT_FILTER, &[id(this), d, p.addr(), u64::from(set)]))
    })
}

extern "system" fn get_output_filter_parameters(
    this: GuestPtr<Voice>,
    dest: GuestPtr<Voice>,
    out: GuestPtr<FilterParameters>,
) {
    if !out.is_null()
        && let Ok(d) = voice_id(engine_of(this), dest)
    {
        xh(sel::OUTPUT_FILTER_GET, &[id(this), d, out.addr()]);
    }
}

/// Every voice kind, the mastering voice's included (D558 item 4).
extern "system" fn set_volume(this: GuestPtr<Voice>, volume: f32, set: u32) -> u32 {
    let h = xh(sel::VOLUME, &[id(this), u64::from(volume.to_bits()), u64::from(set)]);
    if h == S_OK {
        field!(this, Voice.volume).store(volume);
    }
    h
}

/// The volume most recently set, committed or not (D554 item 10).
extern "system" fn get_volume(this: GuestPtr<Voice>, out: GuestPtr<f32>) {
    out.write(field!(this, Voice.volume).load());
}

/// D558 item 4 (r1 `par-chvol-*`).
extern "system" fn set_channel_volumes(this: GuestPtr<Voice>, channels: u32, volumes: GuestPtr<f32>, set: u32) -> u32 {
    if volumes.is_null() {
        return XAUDIO2_E_INVALID_CALL;
    }
    xh(sel::CHANNEL_VOLUMES, &[id(this), u64::from(channels), volumes.addr(), u64::from(set)])
}

/// The levels most recently set (D558 item 4); a wrong count writes
/// nothing.
extern "system" fn get_channel_volumes(this: GuestPtr<Voice>, channels: u32, out: GuestPtr<f32>) {
    if !out.is_null() {
        xh(sel::CHANNEL_VOLUMES_GET, &[id(this), u64::from(channels), out.addr()]);
    }
}

/// D558 item 4 (r1 `par-matrix-*`).
extern "system" fn set_output_matrix(
    this: GuestPtr<Voice>,
    dest: GuestPtr<Voice>,
    src: u32,
    dst: u32,
    m: GuestPtr<f32>,
    set: u32,
) -> u32 {
    if m.is_null() || is_master(this) {
        return XAUDIO2_E_INVALID_CALL;
    }
    answer(|| {
        let d = voice_id(engine_of(this), dest)?;
        check(xh(sel::OUTPUT_MATRIX, &[id(this), d, u64::from(src), u64::from(dst), m.addr(), u64::from(set)]))
    })
}

/// The levels most recently set, else the matrix in effect (D558 item 4);
/// nothing written for wrong counts or a destination that is not a send.
extern "system" fn get_output_matrix(
    this: GuestPtr<Voice>,
    dest: GuestPtr<Voice>,
    src: u32,
    dst: u32,
    out: GuestPtr<f32>,
) {
    if !out.is_null()
        && !is_master(this)
        && let Ok(d) = voice_id(engine_of(this), dest)
    {
        xh(sel::OUTPUT_MATRIX_GET, &[id(this), d, u64::from(src), u64::from(dst), out.addr()]);
    }
}

extern "system" fn destroy_voice(this: GuestPtr<Voice>) {
    let e = engine_of(this);
    if is_master(this) {
        engine::destroy_master(e);
        return;
    }
    // From a callback the runtime defers FAudio's destruction to the end
    // of the pass and calls the voice's callback no more (D550 item 7); a
    // voice that is a send target stays (D558 item 3), and so does its
    // object. Nothing refers to a destroyed voice's object after it.
    if xh(sel::VOICE_DESTROY, &[id(this)]) == S_OK {
        free(this);
    }
}

// ------------------------------------------------------------ IXAudio2SourceVoice

extern "system" fn start(this: GuestPtr<Voice>, flags: u32, set: u32) -> u32 {
    xh(sel::SOURCE_START, &[id(this), u64::from(flags), u64::from(set)])
}

extern "system" fn stop(this: GuestPtr<Voice>, flags: u32, set: u32) -> u32 {
    xh(sel::SOURCE_STOP, &[id(this), u64::from(flags), u64::from(set)])
}

extern "system" fn submit_source_buffer(
    this: GuestPtr<Voice>,
    buffer: GuestPtr<Xaudio2Buffer>,
    wma: GuestPtr<Xaudio2BufferWma>,
) -> u32 {
    if buffer.is_null() {
        return XAUDIO2_E_INVALID_CALL;
    }
    xh(sel::SUBMIT, &[id(this), buffer.addr(), wma.addr()])
}

extern "system" fn flush_source_buffers(this: GuestPtr<Voice>) -> u32 {
    xh(sel::FLUSH, &[id(this)])
}

extern "system" fn discontinuity(this: GuestPtr<Voice>) -> u32 {
    xh(sel::DISCONTINUITY, &[id(this)])
}

extern "system" fn exit_loop(this: GuestPtr<Voice>, set: u32) -> u32 {
    xh(sel::EXIT_LOOP, &[id(this), u64::from(set)])
}

extern "system" fn get_state(this: GuestPtr<Voice>, out: GuestPtr<VoiceState>, flags: u32) {
    xh(sel::STATE, &[id(this), out.addr(), u64::from(flags)]);
}

extern "system" fn set_frequency_ratio(this: GuestPtr<Voice>, ratio: f32, set: u32) -> u32 {
    xh(sel::FREQ_RATIO, &[id(this), u64::from(ratio.to_bits()), u64::from(set)])
}

/// The ratio in effect after the last pass (D558 item 5); with
/// `XAUDIO2_VOICE_NOPITCH` nothing is written (r1
/// `src-flag-nopitch-ratio -1.000000`).
extern "system" fn get_frequency_ratio(this: GuestPtr<Voice>, out: GuestPtr<f32>) {
    if flags(this) & XAUDIO2_VOICE_NOPITCH != 0 {
        return;
    }
    let (h, bits) = x(sel::FREQ_RATIO_GET, &[id(this)]);
    if h == S_OK {
        out.write(f32::from_bits(bits));
    }
}

/// D558 item 5 (r1 `par-srcrate-*`).
extern "system" fn set_source_sample_rate(this: GuestPtr<Voice>, rate: u32) -> u32 {
    let h = xh(sel::SOURCE_RATE, &[id(this), u64::from(rate)]);
    if h == S_OK {
        field!(this, Voice.rate).store(rate);
    }
    h
}

// ------------------------------------------------------------ IXAudio2MasteringVoice

/// `HRESULT GetChannelMask(DWORD *)`: written through the program's
/// pointer, so NULL faults as on Windows (r1 `master-mask-null`).
extern "system" fn get_channel_mask(this: GuestPtr<Voice>, out: GuestPtr<u32>) -> u32 {
    out.write(xaudio2::voice::master_mask(field!(this, Voice.channels).read()));
    S_OK
}
