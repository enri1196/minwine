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

use guest_common::field;
use nt_types::abi::{EffectChain, EffectDescriptor, SendDescriptor, VoiceDetails, VoiceSends};
use nt_types::wide;
use nt_types::window::xaudio2::{self as sel, ChainEntry, SendEntry};
use xaudio2::effect::Kind;
use xaudio2::flags::XAUDIO2_VOICE_NOPITCH;
use xaudio2::hr::*;

use alloc::vec::Vec;

use crate::base::{self, x, xh};
use crate::f;
use crate::imports::{HeapBlock, ProcessHeap};
use crate::ptr::{GuestPtr, load_u64, read_bytes_into, read_ptr, store_u64, write_ptr, write_u32};
use crate::{effect, engine};

nt_types::abi_struct! {
    // Before: `VT` 0, `ENGINE` 8, `ID` 16, `KIND` 24, `CHANNELS` 32, `RATE`
    // 40, `VOLUME` 48, `FLAGS` 56 and `SIZE` 64.
    #[layout(size = 64, no_padding)]
    /// A voice: a zeroed 64-byte process-heap block whose address the
    /// program holds as its IXAudio2SourceVoice, IXAudio2SubmixVoice or
    /// IXAudio2MasteringVoice pointer (voices have no IUnknown and no
    /// reference count). The program, the engine thread and other program
    /// threads reach it, so it is reached only through `GuestPtr`
    /// projections (D688 rule 1), and every word but the vtable is loaded
    /// and stored atomically through its field's address, as before.
    #[repr(C)]
    pub struct Voice {
        /// The IXAudio2*Voice vtable, which tells the kind apart.
        pub vtbl: u64 = 0,
        /// The engine object.
        pub engine: u64 = 8,
        /// The operation 115 voice id.
        pub id: u64 = 16,
        /// `SOURCE`, `MASTER` or `SUBMIX`.
        pub kind: u64 = 24,
        pub channels: u64 = 32,
        pub rate: u64 = 40,
        /// The volume most recently set, an f32's bits (D554 item 10).
        pub volume: u64 = 48,
        /// The creation flags.
        pub flags: u64 = 56,
    }
}

/// Voice `v`'s fields.
fn at(v: u64) -> GuestPtr<Voice> {
    GuestPtr::new(v)
}

/// The atomic load of a word of a voice.
fn load(p: GuestPtr<u64>) -> u64 {
    load_u64(p.addr())
}

/// The atomic store of a word of a voice.
fn store(p: GuestPtr<u64>, v: u64) {
    store_u64(p.addr(), v);
}

const SOURCE: u64 = 1;
const MASTER: u64 = 2;
const SUBMIX: u64 = 3;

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

pub fn id(v: u64) -> u64 {
    load(field!(at(v), Voice.id))
}

/// A voice object, the program's (or, for the mastering voice, the
/// engine's) from here until [`free`]; 0 without memory.
fn make(e: u64, vt: u64, kind: u64, vid: u32, channels: u32, rate: u32, flags: u32) -> u64 {
    HeapBlock::new_zeroed(size_of::<Voice>() as u64).map_or(0, |object| {
        let v = at(object.addr());
        store(field!(v, Voice.vtbl), vt);
        store(field!(v, Voice.engine), e);
        store(field!(v, Voice.id), u64::from(vid));
        store(field!(v, Voice.kind), kind);
        store(field!(v, Voice.channels), u64::from(channels));
        store(field!(v, Voice.rate), u64::from(rate));
        store(field!(v, Voice.volume), u64::from(1.0f32.to_bits()));
        store(field!(v, Voice.flags), u64::from(flags));
        object.into_raw()
    })
}

/// Free the destroyed voice `v`'s object, which [`make`] made (0:
/// nothing).
pub fn free(v: u64) {
    drop(HeapBlock::from_raw(v));
}

/// The mastering voice's object (on the engine thread).
pub fn make_master(e: u64, vid: u32, channels: u32, rate: u32) -> u64 {
    make(e, VT_MASTER.load(Ordering::Acquire), MASTER, vid, channels, rate, 0)
}

/// Which of this DLL's voices `p` is (0: none of ours). `p` is the
/// program's pointer, read before anything validates it (a bad one faults
/// in the program, as on Windows).
fn kind_of(p: u64) -> u64 {
    if p == 0 {
        return 0;
    }
    let vt = read_ptr(field!(at(p), Voice.vtbl).addr());
    if vt == VT_SOURCE.load(Ordering::Acquire) {
        SOURCE
    } else if vt == VT_MASTER.load(Ordering::Acquire) {
        MASTER
    } else if vt == VT_SUBMIX.load(Ordering::Acquire) {
        SUBMIX
    } else {
        0
    }
}

/// The operation 115 id of the program's voice pointer `p`, a voice of
/// engine `e`: 0 for NULL, `XAUDIO2_E_INVALID_CALL` for anything else.
fn voice_id(e: u64, p: u64) -> Result<u64, u32> {
    if p == 0 {
        return Ok(0);
    }
    if kind_of(p) == 0 || load(field!(at(p), Voice.engine)) != e {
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
fn send_ids(e: u64, sends: u64) -> Result<SendIds, u32> {
    if sends == 0 {
        return Ok(SendIds::empty(sel::SENDS_DEFAULT));
    }
    let sends = GuestPtr::<VoiceSends>::new(sends);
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
        let target = wide(field!(d, SendDescriptor.output_voice).read());
        if target == 0 {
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
pub fn chain_ids(chain: u64) -> Result<ChainIds, u32> {
    let chain = GuestPtr::<EffectChain>::new(chain);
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
        let p = wide(field!(d, EffectDescriptor.effect).read());
        if p == 0 {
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
fn finish(e: u64, out: u64, vt: u64, kind: u64, vid: u32) -> u32 {
    let mut d = VoiceDetails::default();
    xh(sel::VOICE_DETAILS, &[u64::from(vid), GuestPtr::of(&mut d).addr()]);
    let v = make(e, vt, kind, vid, d.input_channels, d.input_sample_rate, d.creation_flags);
    if v == 0 {
        xh(sel::VOICE_DESTROY, &[u64::from(vid)]);
        return E_OUTOFMEMORY;
    }
    write_ptr(out, v);
    S_OK
}

/// IXAudio2::CreateSourceVoice (D554 item 7, D556, D558 item 2).
#[allow(clippy::too_many_arguments)]
pub fn create_source(
    e: u64,
    out: u64,
    format: u64,
    flags: u32,
    max_ratio: f32,
    callback: u64,
    sends: u64,
    chain: u64,
) -> u32 {
    if out == 0 || format == 0 {
        return XAUDIO2_E_INVALID_CALL;
    }
    let fx = match chain_ids(chain) {
        Ok(c) => c,
        Err(h) => return h,
    };
    let ids = match send_ids(e, sends) {
        Ok(s) => s,
        Err(h) => return h,
    };
    // The WAVEFORMATEX, then as much of the format as it says (copies in).
    let mut head = [0u8; xaudio2::format::WAVEFORMATEX_SIZE];
    read_bytes_into(GuestPtr::new(format), &mut head);
    let n = xaudio2::format::size_to_read(&head);
    let mut fmt = [0u8; xaudio2::format::MAX_SIZE];
    read_bytes_into(GuestPtr::new(format), &mut fmt[..n]);
    let (h, vid) = x(
        sel::SOURCE_CREATE,
        &[
            engine::id(e),
            fmt.as_ptr() as u64,
            n as u64,
            u64::from(flags),
            u64::from(max_ratio.to_bits()),
            callback,
            ids.at(),
            ids.count,
            fx.at(),
            fx.count(),
        ],
    );
    if h != S_OK {
        return h;
    }
    finish(e, out, VT_SOURCE.load(Ordering::Acquire), SOURCE, vid)
}

/// IXAudio2::CreateSubmixVoice (D558 item 1).
#[allow(clippy::too_many_arguments)]
pub fn create_submix(
    e: u64,
    out: u64,
    channels: u32,
    rate: u32,
    flags: u32,
    stage: u32,
    sends: u64,
    chain: u64,
) -> u32 {
    if out == 0 || engine::in_callback(e) {
        return XAUDIO2_E_INVALID_CALL;
    }
    let fx = match chain_ids(chain) {
        Ok(c) => c,
        Err(h) => return h,
    };
    let ids = match send_ids(e, sends) {
        Ok(s) => s,
        Err(h) => return h,
    };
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
    if h != S_OK {
        return h;
    }
    finish(e, out, VT_SUBMIX.load(Ordering::Acquire), SUBMIX, vid)
}

fn flags(v: u64) -> u32 {
    load(field!(at(v), Voice.flags)) as u32
}

fn engine_of(v: u64) -> u64 {
    load(field!(at(v), Voice.engine))
}

// ------------------------------------------------------------ IXAudio2Voice

extern "system" fn get_voice_details(this: nt_types::Ptr, out: nt_types::Ptr) {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out != 0 {
        xh(sel::VOICE_DETAILS, &[id(this), out]);
    }
}

/// D558 item 2: the mastering voice's is refused (r1 `par-master-outputs`).
extern "system" fn set_output_voices(this: nt_types::Ptr, sends: nt_types::Ptr) -> u32 {
    let (this, sends) = (nt_types::wide(this), nt_types::wide(sends));
    if load(field!(at(this), Voice.kind)) == MASTER {
        return XAUDIO2_E_INVALID_CALL;
    }
    match send_ids(engine_of(this), sends) {
        Ok(ids) => xh(sel::OUTPUT_VOICES, &[id(this), ids.at(), ids.count]),
        Err(h) => h,
    }
}

/// D560 item 4.
extern "system" fn set_effect_chain(this: nt_types::Ptr, chain: nt_types::Ptr) -> u32 {
    let (this, chain) = (nt_types::wide(this), nt_types::wide(chain));
    match chain_ids(chain) {
        Ok(fx) => xh(sel::CHAIN, &[id(this), fx.at(), fx.count()]),
        Err(h) => h,
    }
}

/// D560 item 5 (r1 `enable-1`).
extern "system" fn enable_effect(this: nt_types::Ptr, index: u32, set: u32) -> u32 {
    let this = nt_types::wide(this);
    xh(sel::EFFECT_ENABLE, &[id(this), u64::from(index), 1, u64::from(set)])
}

extern "system" fn disable_effect(this: nt_types::Ptr, index: u32, set: u32) -> u32 {
    let this = nt_types::wide(this);
    xh(sel::EFFECT_ENABLE, &[id(this), u64::from(index), 0, u64::from(set)])
}

/// Nothing written for an index past the chain.
extern "system" fn get_effect_state(this: nt_types::Ptr, index: u32, enabled: nt_types::Ptr) {
    let (this, enabled) = (nt_types::wide(this), nt_types::wide(enabled));
    let (h, on) = x(sel::EFFECT_STATE, &[id(this), u64::from(index)]);
    if h == S_OK {
        write_u32(enabled, on);
    }
}

extern "system" fn set_effect_parameters(
    this: nt_types::Ptr,
    index: u32,
    p: nt_types::Ptr,
    size: u32,
    set: u32,
) -> u32 {
    let (this, p) = (nt_types::wide(this), nt_types::wide(p));
    if p == 0 {
        return XAUDIO2_E_INVALID_CALL;
    }
    xh(sel::EFFECT_SET, &[id(this), u64::from(index), p, u64::from(size), u64::from(set)])
}

extern "system" fn get_effect_parameters(this: nt_types::Ptr, index: u32, p: nt_types::Ptr, size: u32) -> u32 {
    let (this, p) = (nt_types::wide(this), nt_types::wide(p));
    if p == 0 {
        return XAUDIO2_E_INVALID_CALL;
    }
    effect::levels(
        p,
        size,
        || x(sel::EFFECT_KIND, &[id(this), u64::from(index)]) == (S_OK, Kind::VolumeMeter.code() as u32),
        |p, size| xh(sel::EFFECT_GET, &[id(this), u64::from(index), p, size]),
    )
}

/// D558 item 6 (r1 `par-filter-*`).
extern "system" fn set_filter_parameters(this: nt_types::Ptr, p: nt_types::Ptr, set: u32) -> u32 {
    let (this, p) = (nt_types::wide(this), nt_types::wide(p));
    if p == 0 {
        return XAUDIO2_E_INVALID_CALL;
    }
    xh(sel::FILTER, &[id(this), p, u64::from(set)])
}

/// The parameters in effect; without `XAUDIO2_VOICE_USEFILTER` nothing is
/// written (r1 `par-filter-get-nouse-values`).
extern "system" fn get_filter_parameters(this: nt_types::Ptr, out: nt_types::Ptr) {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out != 0 {
        xh(sel::FILTER_GET, &[id(this), out]);
    }
}

/// D558 item 6 (r1 `par-outfilter-nouse`).
extern "system" fn set_output_filter_parameters(
    this: nt_types::Ptr,
    dest: nt_types::Ptr,
    p: nt_types::Ptr,
    set: u32,
) -> u32 {
    let (this, dest, p) = (nt_types::wide(this), nt_types::wide(dest), nt_types::wide(p));
    if p == 0 {
        return XAUDIO2_E_INVALID_CALL;
    }
    match voice_id(engine_of(this), dest) {
        Ok(d) => xh(sel::OUTPUT_FILTER, &[id(this), d, p, u64::from(set)]),
        Err(h) => h,
    }
}

extern "system" fn get_output_filter_parameters(this: nt_types::Ptr, dest: nt_types::Ptr, out: nt_types::Ptr) {
    let (this, dest, out) = (nt_types::wide(this), nt_types::wide(dest), nt_types::wide(out));
    if out != 0
        && let Ok(d) = voice_id(engine_of(this), dest)
    {
        xh(sel::OUTPUT_FILTER_GET, &[id(this), d, out]);
    }
}

/// Every voice kind, the mastering voice's included (D558 item 4).
extern "system" fn set_volume(this: nt_types::Ptr, volume: f32, set: u32) -> u32 {
    let this = nt_types::wide(this);
    let h = xh(sel::VOLUME, &[id(this), u64::from(volume.to_bits()), u64::from(set)]);
    if h == S_OK {
        store(field!(at(this), Voice.volume), u64::from(volume.to_bits()));
    }
    h
}

/// The volume most recently set, committed or not (D554 item 10).
extern "system" fn get_volume(this: nt_types::Ptr, out: nt_types::Ptr) {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    write_u32(out, load(field!(at(this), Voice.volume)) as u32);
}

/// D558 item 4 (r1 `par-chvol-*`).
extern "system" fn set_channel_volumes(this: nt_types::Ptr, channels: u32, volumes: nt_types::Ptr, set: u32) -> u32 {
    let (this, volumes) = (nt_types::wide(this), nt_types::wide(volumes));
    if volumes == 0 {
        return XAUDIO2_E_INVALID_CALL;
    }
    xh(sel::CHANNEL_VOLUMES, &[id(this), u64::from(channels), volumes, u64::from(set)])
}

/// The levels most recently set (D558 item 4); a wrong count writes
/// nothing.
extern "system" fn get_channel_volumes(this: nt_types::Ptr, channels: u32, out: nt_types::Ptr) {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out != 0 {
        xh(sel::CHANNEL_VOLUMES_GET, &[id(this), u64::from(channels), out]);
    }
}

/// D558 item 4 (r1 `par-matrix-*`).
extern "system" fn set_output_matrix(
    this: nt_types::Ptr,
    dest: nt_types::Ptr,
    src: u32,
    dst: u32,
    m: nt_types::Ptr,
    set: u32,
) -> u32 {
    let (this, dest, m) = (nt_types::wide(this), nt_types::wide(dest), nt_types::wide(m));
    if m == 0 || load(field!(at(this), Voice.kind)) == MASTER {
        return XAUDIO2_E_INVALID_CALL;
    }
    match voice_id(engine_of(this), dest) {
        Ok(d) => xh(sel::OUTPUT_MATRIX, &[id(this), d, u64::from(src), u64::from(dst), m, u64::from(set)]),
        Err(h) => h,
    }
}

/// The levels most recently set, else the matrix in effect (D558 item 4);
/// nothing written for wrong counts or a destination that is not a send.
extern "system" fn get_output_matrix(this: nt_types::Ptr, dest: nt_types::Ptr, src: u32, dst: u32, out: nt_types::Ptr) {
    let (this, dest, out) = (nt_types::wide(this), nt_types::wide(dest), nt_types::wide(out));
    if out != 0
        && load(field!(at(this), Voice.kind)) != MASTER
        && let Ok(d) = voice_id(engine_of(this), dest)
    {
        xh(sel::OUTPUT_MATRIX_GET, &[id(this), d, u64::from(src), u64::from(dst), out]);
    }
}

extern "system" fn destroy_voice(this: nt_types::Ptr) {
    let this = nt_types::wide(this);
    let e = engine_of(this);
    if load(field!(at(this), Voice.kind)) == MASTER {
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

extern "system" fn start(this: nt_types::Ptr, flags: u32, set: u32) -> u32 {
    let this = nt_types::wide(this);
    xh(sel::SOURCE_START, &[id(this), u64::from(flags), u64::from(set)])
}

extern "system" fn stop(this: nt_types::Ptr, flags: u32, set: u32) -> u32 {
    let this = nt_types::wide(this);
    xh(sel::SOURCE_STOP, &[id(this), u64::from(flags), u64::from(set)])
}

extern "system" fn submit_source_buffer(this: nt_types::Ptr, buffer: nt_types::Ptr, wma: nt_types::Ptr) -> u32 {
    let (this, buffer, wma) = (nt_types::wide(this), nt_types::wide(buffer), nt_types::wide(wma));
    if buffer == 0 {
        return XAUDIO2_E_INVALID_CALL;
    }
    xh(sel::SUBMIT, &[id(this), buffer, wma])
}

extern "system" fn flush_source_buffers(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    xh(sel::FLUSH, &[id(this)])
}

extern "system" fn discontinuity(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    xh(sel::DISCONTINUITY, &[id(this)])
}

extern "system" fn exit_loop(this: nt_types::Ptr, set: u32) -> u32 {
    let this = nt_types::wide(this);
    xh(sel::EXIT_LOOP, &[id(this), u64::from(set)])
}

extern "system" fn get_state(this: nt_types::Ptr, out: nt_types::Ptr, flags: u32) {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    xh(sel::STATE, &[id(this), out, u64::from(flags)]);
}

extern "system" fn set_frequency_ratio(this: nt_types::Ptr, ratio: f32, set: u32) -> u32 {
    let this = nt_types::wide(this);
    xh(sel::FREQ_RATIO, &[id(this), u64::from(ratio.to_bits()), u64::from(set)])
}

/// The ratio in effect after the last pass (D558 item 5); with
/// `XAUDIO2_VOICE_NOPITCH` nothing is written (r1
/// `src-flag-nopitch-ratio -1.000000`).
extern "system" fn get_frequency_ratio(this: nt_types::Ptr, out: nt_types::Ptr) {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if flags(this) & XAUDIO2_VOICE_NOPITCH != 0 {
        return;
    }
    let (h, bits) = x(sel::FREQ_RATIO_GET, &[id(this)]);
    if h == S_OK {
        write_u32(out, bits);
    }
}

/// D558 item 5 (r1 `par-srcrate-*`).
extern "system" fn set_source_sample_rate(this: nt_types::Ptr, rate: u32) -> u32 {
    let this = nt_types::wide(this);
    let h = xh(sel::SOURCE_RATE, &[id(this), u64::from(rate)]);
    if h == S_OK {
        store(field!(at(this), Voice.rate), u64::from(rate));
    }
    h
}

// ------------------------------------------------------------ IXAudio2MasteringVoice

/// `HRESULT GetChannelMask(DWORD *)`: written through the program's
/// pointer, so NULL faults as on Windows (r1 `master-mask-null`).
extern "system" fn get_channel_mask(this: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    write_u32(out, xaudio2::voice::master_mask(load(field!(at(this), Voice.channels)) as u32));
    S_OK
}
