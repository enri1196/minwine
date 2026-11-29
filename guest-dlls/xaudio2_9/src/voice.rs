//! IXAudio2SourceVoice and IXAudio2MasteringVoice: full vtables in
//! `xaudio2.h`'s order (`xaudio2::slots`). Voices are not COM objects. A
//! voice object is a heap block: its vtable, its engine, its operation 115
//! id, its kind, channels, rate, the last volume set (GetVolume answers it,
//! D554 item 10) and its creation flags.
//!
//! Slots of a later slice of Task 34 answer `E_NOTIMPL` with one
//! `restriction xaudio2-<row> absent` line each, or write nothing (void
//! getters), except where r1 showed Windows' refusal for this slice's
//! voices, which they give.

use core::sync::atomic::{AtomicU64, Ordering};

use nt_types::window::xaudio2 as sel;
use xaudio2::flags::{XAUDIO2_VOICE_NOPITCH, XAUDIO2_VOICE_USEFILTER};
use xaudio2::hr::*;
use xaudio2::layout;

use crate::base::{self, x, xh};
use crate::engine;
use crate::f;
use crate::ptr::{self, load_u64, read_u32, read_u64, store_u64, write_u32, write_u64};

const VT: u64 = 0;
const ENGINE: u64 = 8;
const ID: u64 = 16;
const KIND: u64 = 24;
const CHANNELS: u64 = 32;
const RATE: u64 = 40;
const VOLUME: u64 = 48;
const FLAGS: u64 = 56;
const SIZE: u64 = 64;

const SOURCE: u64 = 1;
const MASTER: u64 = 2;

static VT_SOURCE: AtomicU64 = AtomicU64::new(0);
static VT_MASTER: AtomicU64 = AtomicU64::new(0);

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
    let (s, m) = (base::vtable(&source), base::vtable(&master));
    VT_SOURCE.store(s, Ordering::Release);
    VT_MASTER.store(m, Ordering::Release);
    s != 0 && m != 0
}

pub fn id(v: u64) -> u64 {
    load_u64(v + ID)
}

fn make(e: u64, vt: u64, kind: u64, vid: u32, channels: u32, rate: u32, flags: u32) -> u64 {
    let v = base::alloc(SIZE);
    if v != 0 {
        store_u64(v + VT, vt);
        store_u64(v + ENGINE, e);
        store_u64(v + ID, u64::from(vid));
        store_u64(v + KIND, kind);
        store_u64(v + CHANNELS, u64::from(channels));
        store_u64(v + RATE, u64::from(rate));
        store_u64(v + VOLUME, u64::from(1.0f32.to_bits()));
        store_u64(v + FLAGS, u64::from(flags));
    }
    v
}

/// The mastering voice's object (on the engine thread).
pub fn make_master(e: u64, vid: u32, channels: u32, rate: u32) -> u64 {
    make(e, VT_MASTER.load(Ordering::Acquire), MASTER, vid, channels, rate, 0)
}

/// Which of this DLL's voices `p` is (0: none of ours).
fn kind_of(p: u64) -> u64 {
    if p == 0 {
        return 0;
    }
    let vt = read_u64(p);
    if vt == VT_SOURCE.load(Ordering::Acquire) {
        SOURCE
    } else if vt == VT_MASTER.load(Ordering::Acquire) {
        MASTER
    } else {
        0
    }
}

/// The sends of a new source voice (D554 item 7): NULL is the default;
/// an empty list none; one send to this engine's mastering voice the
/// default. A send to a submix voice is a later slice's.
fn sends_mode(e: u64, sends: u64) -> Result<u64, u32> {
    if sends == 0 {
        return Ok(sel::SENDS_DEFAULT);
    }
    let count = read_u32(sends);
    let list = read_u64(sends + 4);
    if count == 0 {
        return Ok(sel::SENDS_NONE);
    }
    if list == 0 {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    let mut seen = [0u64; 8];
    for i in 0..u64::from(count) {
        let d = list + i * layout::send::SIZE as u64;
        let target = read_u64(d + layout::send::OUTPUT_VOICE as u64);
        xaudio2::voice::send_flags(read_u32(d))?;
        if kind_of(target) == 0 || kind_of(target) == SOURCE || read_u64(target + ENGINE) != e {
            // Not a voice, a source voice, or another engine's voice
            // (Windows faults on the last, D554 item 7).
            return Err(XAUDIO2_E_INVALID_CALL);
        }
        if seen.contains(&target) {
            return Err(XAUDIO2_E_INVALID_CALL);
        }
        if (i as usize) < seen.len() {
            seen[i as usize] = target;
        }
    }
    if count == 1 && read_u64(list + layout::send::OUTPUT_VOICE as u64) == load_u64(e + engine::MASTER) {
        Ok(sel::SENDS_DEFAULT)
    } else {
        base::absent(3, b"submix", b"a send list other than the mastering voice");
        Err(E_NOTIMPL)
    }
}

/// IXAudio2::CreateSourceVoice (D554 item 7).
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
    if chain != 0 && read_u32(chain) != 0 {
        base::absent(1, b"effects", b"an effect chain on a source voice");
        return E_NOTIMPL;
    }
    let mode = match sends_mode(e, sends) {
        Ok(m) => m,
        Err(h) => return h,
    };
    let mut head = [0u8; xaudio2::format::WAVEFORMATEX_SIZE];
    head.copy_from_slice(ptr::bytes(format, xaudio2::format::WAVEFORMATEX_SIZE));
    let n = xaudio2::format::size_to_read(&head);
    let mut fmt = [0u8; xaudio2::format::EXTENSIBLE_SIZE];
    fmt[..n].copy_from_slice(ptr::bytes(format, n));
    let (h, vid) = x(
        sel::SOURCE_CREATE,
        &[
            engine::id(e),
            fmt.as_ptr() as u64,
            n as u64,
            u64::from(flags),
            u64::from(max_ratio.to_bits()),
            callback,
            mode,
        ],
    );
    if h != S_OK {
        return h;
    }
    let mut d = [0u8; layout::details::SIZE];
    xh(sel::VOICE_DETAILS, &[u64::from(vid), d.as_mut_ptr() as u64]);
    let word = |o: usize| u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]]);
    let v = make(
        e,
        VT_SOURCE.load(Ordering::Acquire),
        SOURCE,
        vid,
        word(layout::details::INPUT_CHANNELS),
        word(layout::details::INPUT_SAMPLE_RATE),
        word(layout::details::CREATION_FLAGS),
    );
    if v == 0 {
        xh(sel::VOICE_DESTROY, &[u64::from(vid)]);
        return E_OUTOFMEMORY;
    }
    write_u64(out, v);
    S_OK
}

fn flags(v: u64) -> u32 {
    load_u64(v + FLAGS) as u32
}

// ------------------------------------------------------------ IXAudio2Voice

extern "system" fn get_voice_details(this: u64, out: u64) {
    if out != 0 {
        xh(sel::VOICE_DETAILS, &[id(this), out]);
    }
}

extern "system" fn set_output_voices(this: u64, _sends: u64) -> u32 {
    if load_u64(this + KIND) == MASTER {
        return XAUDIO2_E_INVALID_CALL;
    }
    base::absent(4, b"voice-slots", b"IXAudio2Voice::SetOutputVoices");
    E_NOTIMPL
}

extern "system" fn set_effect_chain(_this: u64, chain: u64) -> u32 {
    if chain == 0 || read_u32(chain) == 0 {
        return S_OK;
    }
    base::absent(1, b"effects", b"IXAudio2Voice::SetEffectChain");
    E_NOTIMPL
}

extern "system" fn enable_effect(_this: u64, _index: u32, _set: u32) -> u32 {
    base::absent(5, b"effects", b"IXAudio2Voice::EnableEffect");
    E_NOTIMPL
}

extern "system" fn disable_effect(_this: u64, _index: u32, _set: u32) -> u32 {
    base::absent(6, b"effects", b"IXAudio2Voice::DisableEffect");
    E_NOTIMPL
}

extern "system" fn get_effect_state(_this: u64, _index: u32, _enabled: u64) {
    base::absent(7, b"effects", b"IXAudio2Voice::GetEffectState (nothing written)");
}

extern "system" fn set_effect_parameters(_this: u64, _index: u32, _p: u64, _size: u32, _set: u32) -> u32 {
    base::absent(8, b"effects", b"IXAudio2Voice::SetEffectParameters");
    E_NOTIMPL
}

extern "system" fn get_effect_parameters(_this: u64, _index: u32, _p: u64, _size: u32) -> u32 {
    base::absent(9, b"effects", b"IXAudio2Voice::GetEffectParameters");
    E_NOTIMPL
}

/// Without `XAUDIO2_VOICE_USEFILTER`: `XAUDIO2_E_INVALID_CALL` (r1
/// `par-filter-nouse`).
extern "system" fn set_filter_parameters(this: u64, _p: u64, _set: u32) -> u32 {
    if flags(this) & XAUDIO2_VOICE_USEFILTER == 0 {
        return XAUDIO2_E_INVALID_CALL;
    }
    base::absent(10, b"voice-slots", b"IXAudio2Voice::SetFilterParameters");
    E_NOTIMPL
}

/// Without `XAUDIO2_VOICE_USEFILTER` nothing is written (r1
/// `par-filter-get-nouse-values`).
extern "system" fn get_filter_parameters(this: u64, _out: u64) {
    if flags(this) & XAUDIO2_VOICE_USEFILTER != 0 {
        base::absent(11, b"voice-slots", b"IXAudio2Voice::GetFilterParameters (nothing written)");
    }
}

/// No send of this slice has `XAUDIO2_SEND_USEFILTER`: refused (r1
/// `par-outfilter-nouse`).
extern "system" fn set_output_filter_parameters(_this: u64, _dest: u64, _p: u64, _set: u32) -> u32 {
    XAUDIO2_E_INVALID_CALL
}

extern "system" fn get_output_filter_parameters(_this: u64, _dest: u64, _out: u64) {}

extern "system" fn set_volume(this: u64, volume: f32, set: u32) -> u32 {
    let h = xh(sel::VOLUME, &[id(this), u64::from(volume.to_bits()), u64::from(set)]);
    if h == S_OK {
        store_u64(this + VOLUME, u64::from(volume.to_bits()));
    }
    h
}

/// The volume most recently set, committed or not (D554 item 10).
extern "system" fn get_volume(this: u64, out: u64) {
    write_u32(out, load_u64(this + VOLUME) as u32);
}

extern "system" fn set_channel_volumes(this: u64, channels: u32, volumes: u64, _set: u32) -> u32 {
    if u64::from(channels) != load_u64(this + CHANNELS) || volumes == 0 {
        return XAUDIO2_E_INVALID_CALL;
    }
    base::absent(12, b"voice-slots", b"IXAudio2Voice::SetChannelVolumes");
    E_NOTIMPL
}

/// The channel volumes a voice starts with: 1.0 each (nothing else can
/// change them in this slice).
extern "system" fn get_channel_volumes(this: u64, channels: u32, out: u64) {
    if u64::from(channels) == load_u64(this + CHANNELS) && out != 0 {
        for i in 0..u64::from(channels) {
            write_u32(out + 4 * i, 1.0f32.to_bits());
        }
    }
}

extern "system" fn set_output_matrix(_this: u64, _dest: u64, _src: u32, _dst: u32, _m: u64, _set: u32) -> u32 {
    base::absent(13, b"voice-slots", b"IXAudio2Voice::SetOutputMatrix");
    E_NOTIMPL
}

extern "system" fn get_output_matrix(_this: u64, _dest: u64, _src: u32, _dst: u32, _out: u64) {
    base::absent(14, b"voice-slots", b"IXAudio2Voice::GetOutputMatrix (nothing written)");
}

extern "system" fn destroy_voice(this: u64) {
    let e = load_u64(this + ENGINE);
    if load_u64(this + KIND) == MASTER {
        engine::destroy_master(e);
        return;
    }
    // From a callback the runtime defers FAudio's destruction to the end
    // of the pass and calls the voice's callback no more (D550 item 7);
    // nothing refers to this object after it.
    if xh(sel::VOICE_DESTROY, &[id(this)]) == S_OK {
        base::free(this);
    }
}

// ------------------------------------------------------------ IXAudio2SourceVoice

extern "system" fn start(this: u64, flags: u32, set: u32) -> u32 {
    xh(sel::SOURCE_START, &[id(this), u64::from(flags), u64::from(set)])
}

extern "system" fn stop(this: u64, flags: u32, set: u32) -> u32 {
    xh(sel::SOURCE_STOP, &[id(this), u64::from(flags), u64::from(set)])
}

extern "system" fn submit_source_buffer(this: u64, buffer: u64, wma: u64) -> u32 {
    if buffer == 0 {
        return XAUDIO2_E_INVALID_CALL;
    }
    xh(sel::SUBMIT, &[id(this), buffer, wma])
}

extern "system" fn flush_source_buffers(this: u64) -> u32 {
    xh(sel::FLUSH, &[id(this)])
}

extern "system" fn discontinuity(this: u64) -> u32 {
    xh(sel::DISCONTINUITY, &[id(this)])
}

extern "system" fn exit_loop(this: u64, set: u32) -> u32 {
    xh(sel::EXIT_LOOP, &[id(this), u64::from(set)])
}

extern "system" fn get_state(this: u64, out: u64, flags: u32) {
    xh(sel::STATE, &[id(this), out, u64::from(flags)]);
}

extern "system" fn set_frequency_ratio(this: u64, ratio: f32, set: u32) -> u32 {
    xh(sel::FREQ_RATIO, &[id(this), u64::from(ratio.to_bits()), u64::from(set)])
}

/// With `XAUDIO2_VOICE_NOPITCH` nothing is written (r1
/// `src-flag-nopitch-ratio -1.000000`).
extern "system" fn get_frequency_ratio(this: u64, out: u64) {
    if flags(this) & XAUDIO2_VOICE_NOPITCH != 0 {
        return;
    }
    let (h, bits) = x(sel::FREQ_RATIO_GET, &[id(this)]);
    if h == S_OK {
        write_u32(out, bits);
    }
}

extern "system" fn set_source_sample_rate(_this: u64, _rate: u32) -> u32 {
    base::absent(15, b"voice-slots", b"IXAudio2SourceVoice::SetSourceSampleRate");
    E_NOTIMPL
}

// ------------------------------------------------------------ IXAudio2MasteringVoice

/// `HRESULT GetChannelMask(DWORD *)`: written through the program's
/// pointer, so NULL faults as on Windows (r1 `master-mask-null`).
extern "system" fn get_channel_mask(this: u64, out: u64) -> u32 {
    write_u32(out, xaudio2::voice::master_mask(load_u64(this + CHANNELS) as u32));
    S_OK
}
