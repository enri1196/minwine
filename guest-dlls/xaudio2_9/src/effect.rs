//! The DLL's effect objects (D560 items 1 to 3): CreateAudioReverb,
//! CreateAudioReverbV2_8, CreateAudioVolumeMeter and CreateFX make a COM
//! object with IUnknown and IXAPO at one pointer and IXAPOParameters at
//! another (native run r1), backed by an FAudio effect the runtime holds
//! under an operation 115 effect id.
//!
//! **The object** is a heap block: the IXAPO vtable, the IXAPOParameters
//! vtable, the program's reference count, the effect id and its kind.
//! AddRef and Release answer the program's references plus two per chain
//! that holds the effect (r1's custom XAPO counts); the program's last
//! Release frees the block and tells the runtime, which keeps the effect
//! while a chain holds it.
//!
//! **The calls**: GetRegistrationProperties, IsInputFormatSupported,
//! IsOutputFormatSupported, CalcInputFrames and CalcOutputFrames answer
//! r1's values (`xaudio2::effect`); IXAPOParameters reaches the effect
//! through the runtime; Initialize, Reset, LockForProcess,
//! UnlockForProcess and Process answer as D549 item 5 says.

use core::sync::atomic::{AtomicU64, Ordering};

use nt_types::window::xaudio2 as sel;
use xaudio2::effect::{self, FormatAnswer, Kind};
use xaudio2::format::{WAVE_FORMAT_EXTENSIBLE, WAVEFORMATEX_SIZE};
use xaudio2::guid::{self, Guid};
use xaudio2::hr::*;

use crate::base::{self, x, xh};
use crate::com::CoTaskBlock;
use crate::f;
use crate::imports::HeapBlock;
use crate::ptr::{self, fetch_add_u32, load_u64, store_u32, store_u64, write_u64};

const VT_XAPO: u64 = 0;
const VT_PARAMS: u64 = 8;
const REFS: u64 = 16;
const ID: u64 = 24;
const KIND: u64 = 32;
const SIZE: u64 = 40;

static VT_X: AtomicU64 = AtomicU64::new(0);
static VT_P: AtomicU64 = AtomicU64::new(0);

/// The restriction line bits of [`base::restriction`].
const BIT_DIRECT: u32 = 40;

pub fn init() -> bool {
    let x = base::vtable(&[
        f!(x_qi),
        f!(x_add_ref),
        f!(x_release),
        f!(get_registration_properties),
        f!(is_input_format_supported),
        f!(is_output_format_supported),
        f!(initialize),
        f!(reset),
        f!(lock_for_process),
        f!(unlock_for_process),
        f!(process),
        f!(calc_input_frames),
        f!(calc_output_frames),
    ]);
    let p = base::vtable(&[f!(p_qi), f!(p_add_ref), f!(p_release), f!(set_parameters), f!(get_parameters)]);
    VT_X.store(x, Ordering::Release);
    VT_P.store(p, Ordering::Release);
    x != 0 && p != 0
}

/// The effect id of `p` when it is one of this DLL's effect objects (its
/// IUnknown/IXAPO pointer or its IXAPOParameters pointer).
pub fn id_of(p: u64) -> Option<u64> {
    if p == 0 {
        return None;
    }
    let vt = ptr::read_u64(p);
    if vt == VT_X.load(Ordering::Acquire) {
        Some(load_u64(p + ID))
    } else if vt == VT_P.load(Ordering::Acquire) {
        Some(load_u64(p - VT_PARAMS + ID))
    } else {
        None
    }
}

/// Make an effect of `kind` (CreateFX's initial parameters at `init`) into
/// `out`.
fn create(kind: Kind, out: u64, init: u64, init_bytes: u32) -> u32 {
    let (h, eid) = x(sel::EFFECT_CREATE, &[kind.code(), init, u64::from(init_bytes)]);
    if h != S_OK {
        return h;
    }
    let Some(object) = HeapBlock::new_zeroed(SIZE) else {
        xh(sel::EFFECT_RELEASE, &[u64::from(eid)]);
        return E_OUTOFMEMORY;
    };
    let o = object.addr();
    store_u64(o + VT_XAPO, VT_X.load(Ordering::Acquire));
    store_u64(o + VT_PARAMS, VT_P.load(Ordering::Acquire));
    store_u32(o + REFS, 1);
    store_u64(o + ID, u64::from(eid));
    store_u64(o + KIND, kind.code());
    // The program's until its last `Release`.
    write_u64(out, object.into_raw());
    S_OK
}

/// `HRESULT CreateAudioReverb(IUnknown **)` and its siblings: a NULL out
/// is `E_POINTER` (r1 `fx-reverb-null-out`).
pub fn create_plain(kind: Kind, out: u64) -> u32 {
    if out == 0 {
        return E_POINTER;
    }
    create(kind, out, 0, 0)
}

/// `HRESULT CreateFX(REFCLSID, IUnknown **, const void *, UINT32)`: a
/// class other than the four 2.8 ones is `E_OUTOFMEMORY` with `out`
/// untouched (r1); `out` is written through, so NULL faults as on Windows.
pub fn create_fx(clsid: u64, out: u64, init: u64, init_bytes: u32) -> u32 {
    let mut c: Guid = [0; 16];
    c.copy_from_slice(ptr::bytes(clsid, 16));
    let Some(kind) = effect::fx_kind(&c) else { return E_OUTOFMEMORY };
    // Touch `out` first: a NULL out faults before anything is made.
    ptr::read_u64(out);
    create(kind, out, init, init_bytes)
}

fn kind_of(o: u64) -> Kind {
    Kind::from_code(load_u64(o + KIND)).unwrap_or(Kind::VolumeMeter)
}

/// Two references per chain that holds the effect (r1 `xapo-refs-*`).
fn chain_refs(o: u64) -> u32 {
    let (h, uses) = x(sel::EFFECT_USES, &[load_u64(o + ID)]);
    if h == S_OK { 2 * uses } else { 0 }
}

fn qi(o: u64, iid: u64, out: u64) -> u32 {
    if out == 0 {
        return E_POINTER;
    }
    let mut want: Guid = [0; 16];
    want.copy_from_slice(ptr::bytes(iid, 16));
    let at = if want == guid::IID_IUNKNOWN || want == guid::IID_IXAPO {
        o + VT_XAPO
    } else if want == guid::IID_IXAPO_PARAMETERS {
        o + VT_PARAMS
    } else {
        write_u64(out, 0);
        return E_NOINTERFACE;
    };
    fetch_add_u32(o + REFS, 1);
    write_u64(out, at);
    S_OK
}

fn add_ref(o: u64) -> u32 {
    fetch_add_u32(o + REFS, 1) + 1 + chain_refs(o)
}

fn release(o: u64) -> u32 {
    let n = fetch_add_u32(o + REFS, u32::MAX).wrapping_sub(1);
    if n != 0 {
        return n + chain_refs(o);
    }
    // The program's last reference: the runtime keeps the effect while a
    // chain holds it; nothing refers to this block any more.
    let (h, uses) = x(sel::EFFECT_RELEASE, &[load_u64(o + ID)]);
    drop(HeapBlock::from_raw(o));
    if h == S_OK { 2 * uses } else { 0 }
}

// ------------------------------------------------------------ IUnknown / IXAPO

extern "system" fn x_qi(this: u64, iid: u64, out: u64) -> u32 {
    qi(this - VT_XAPO, iid, out)
}
extern "system" fn x_add_ref(this: u64) -> u32 {
    add_ref(this - VT_XAPO)
}
extern "system" fn x_release(this: u64) -> u32 {
    release(this - VT_XAPO)
}

/// r1's properties in a CoTaskMemAlloc block the caller frees.
extern "system" fn get_registration_properties(this: u64, out: u64) -> u32 {
    if out == 0 {
        return E_POINTER;
    }
    let b = effect::registration_bytes(kind_of(this - VT_XAPO));
    let Some(m) = CoTaskBlock::from_bytes(&b) else {
        return E_OUTOFMEMORY;
    };
    write_u64(out, m.into_raw());
    S_OK
}

/// D560 item 3: the reverbs `E_NOTIMPL`; the others S_OK for float, else
/// `XAPO_E_FORMAT_UNSUPPORTED` with the nearest float format.
fn format_supported(o: u64, requested: u64, supported: u64) -> u32 {
    if requested == 0 {
        return E_POINTER;
    }
    let mut req = [0u8; 40];
    req[..WAVEFORMATEX_SIZE].copy_from_slice(ptr::bytes(requested, WAVEFORMATEX_SIZE));
    let n = if u16::from_le_bytes([req[0], req[1]]) == WAVE_FORMAT_EXTENSIBLE
        && u16::from_le_bytes([req[16], req[17]]) >= 22
    {
        req[..40].copy_from_slice(ptr::bytes(requested, 40));
        40
    } else {
        WAVEFORMATEX_SIZE
    };
    match effect::format_answer(kind_of(o), &req[..n]) {
        FormatAnswer::NotImplemented => E_NOTIMPL,
        FormatAnswer::Supported => S_OK,
        FormatAnswer::Unsupported(f) => {
            if supported != 0 {
                write_u64(supported, CoTaskBlock::from_bytes(&f).map_or(0, CoTaskBlock::into_raw));
            }
            effect::XAPO_E_FORMAT_UNSUPPORTED
        }
    }
}

extern "system" fn is_input_format_supported(this: u64, _output: u64, requested: u64, supported: u64) -> u32 {
    format_supported(this - VT_XAPO, requested, supported)
}

extern "system" fn is_output_format_supported(this: u64, _input: u64, requested: u64, supported: u64) -> u32 {
    format_supported(this - VT_XAPO, requested, supported)
}

fn direct(what: &[u8]) {
    base::restriction(
        BIT_DIRECT,
        &[
            b"restriction xaudio2-xapo-direct absent: IXAPO::",
            what,
            b" called by the program on this DLL's effect (E_NOTIMPL, D549 item 5)",
        ],
    );
}

extern "system" fn initialize(_this: u64, _data: u64, _size: u32) -> u32 {
    direct(b"Initialize");
    E_NOTIMPL
}

extern "system" fn reset(_this: u64) {
    direct(b"Reset");
}

extern "system" fn lock_for_process(_this: u64, _ni: u32, _i: u64, _no: u32, _o: u64) -> u32 {
    direct(b"LockForProcess");
    E_NOTIMPL
}

extern "system" fn unlock_for_process(_this: u64) {
    direct(b"UnlockForProcess");
}

extern "system" fn process(_this: u64, _ni: u32, _i: u64, _no: u32, _o: u64, _enabled: u32) {
    direct(b"Process");
}

/// r1 `calc-input-480 480`.
extern "system" fn calc_input_frames(_this: u64, frames: u32) -> u32 {
    frames
}

/// r1 `calc-output-480 480`.
extern "system" fn calc_output_frames(_this: u64, frames: u32) -> u32 {
    frames
}

// ------------------------------------------------------------ IXAPOParameters

extern "system" fn p_qi(this: u64, iid: u64, out: u64) -> u32 {
    qi(this - VT_PARAMS, iid, out)
}
extern "system" fn p_add_ref(this: u64) -> u32 {
    add_ref(this - VT_PARAMS)
}
extern "system" fn p_release(this: u64) -> u32 {
    release(this - VT_PARAMS)
}

/// As SetEffectParameters (D560 item 5); a refused call does nothing.
extern "system" fn set_parameters(this: u64, params: u64, size: u32) {
    xh(sel::EFFECT_PARAMS_SET, &[load_u64(this - VT_PARAMS + ID), params, u64::from(size)]);
}

/// As GetEffectParameters (D560 item 5).
extern "system" fn get_parameters(this: u64, params: u64, size: u32) {
    xh(sel::EFFECT_PARAMS_GET, &[load_u64(this - VT_PARAMS + ID), params, u64::from(size)]);
}
