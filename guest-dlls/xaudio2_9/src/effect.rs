//! The DLL's effect objects (D560 items 1 to 3): CreateAudioReverb,
//! CreateAudioReverbV2_8, CreateAudioVolumeMeter and CreateFX make a COM
//! object with IUnknown and IXAPO at one pointer and IXAPOParameters at
//! another (native run r1), backed by an FAudio effect the runtime holds
//! under an operation 115 effect id.
//!
//! **The object** is a heap block ([`Effect`]): the IXAPO vtable, the
//! IXAPOParameters vtable, the program's reference count, the effect id and
//! its kind.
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

use guest_common::field;
use nt_types::abi::{Plain, WaveFormatEx, WaveFormatExtensible};
use nt_types::window::xaudio2 as sel;
use xaudio2::effect::{self, FormatAnswer, Kind};
use xaudio2::format::{EXTENSIBLE_CB, WAVE_FORMAT_EXTENSIBLE, WAVEFORMATEX_SIZE};
use xaudio2::guid;
use xaudio2::hr::*;

use crate::base::{self, read_guid, x, xh};
use crate::com::CoTaskBlock;
use crate::f;
use crate::imports::HeapBlock;
use crate::ptr::{GuestPtr, fetch_add_u32, load_u64, read_bytes_into, read_ptr, store_u32, store_u64, write_ptr};

nt_types::abi_struct! {
    // Before: `VT_XAPO` 0, `VT_PARAMS` 8, `REFS` 16, `ID` 24, `KIND` 32 and
    // `SIZE` 40.
    #[layout(size = 40, no_padding)]
    /// An effect: a zeroed 40-byte process-heap block whose address the
    /// program holds as its IUnknown and IXAPO pointer, and 8 bytes on as
    /// its IXAPOParameters pointer (native run r1; the pointer difference
    /// stays, D688 rule 2). The program and the engine thread reach it, so
    /// it is reached only through `GuestPtr` projections (D688 rule 1),
    /// its words loaded and stored atomically through their fields'
    /// addresses as before. The hole after `refs` is never written (zero).
    #[repr(C)]
    pub struct Effect {
        /// The IUnknown and IXAPO vtable.
        pub vtbl_xapo: u64 = 0,
        /// The IXAPOParameters vtable.
        pub vtbl_params: u64 = 8,
        /// The program's references.
        pub refs: u32 = 16,
        pub _reserved: u32 = 20,
        /// The operation 115 effect id.
        pub id: u64 = 24,
        /// `Kind::code`.
        pub kind: u64 = 32,
    }
}

/// The IXAPOParameters pointer's offset in [`Effect`].
const PARAMS: u64 = core::mem::offset_of!(Effect, vtbl_params) as u64;

/// Effect `o`'s fields.
fn at(o: u64) -> GuestPtr<Effect> {
    GuestPtr::new(o)
}

/// The effect id's atomic load.
fn id_at(o: u64) -> u64 {
    load_u64(field!(at(o), Effect.id).addr())
}

/// The reference count's address, for its atomic updates.
fn refs(o: u64) -> u64 {
    field!(at(o), Effect.refs).addr()
}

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
    // The program's pointer, read before anything validates it.
    let vt = read_ptr(p);
    if vt == VT_X.load(Ordering::Acquire) {
        Some(id_at(p))
    } else if vt == VT_P.load(Ordering::Acquire) {
        Some(id_at(p - PARAMS))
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
    let Some(object) = HeapBlock::new_zeroed(size_of::<Effect>() as u64) else {
        xh(sel::EFFECT_RELEASE, &[u64::from(eid)]);
        return E_OUTOFMEMORY;
    };
    let o = at(object.addr());
    store_u64(field!(o, Effect.vtbl_xapo).addr(), VT_X.load(Ordering::Acquire));
    store_u64(field!(o, Effect.vtbl_params).addr(), VT_P.load(Ordering::Acquire));
    store_u32(field!(o, Effect.refs).addr(), 1);
    store_u64(field!(o, Effect.id).addr(), u64::from(eid));
    store_u64(field!(o, Effect.kind).addr(), kind.code());
    // The program's until its last `Release`.
    write_ptr(out, object.into_raw());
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
    let c = read_guid(clsid);
    let Some(kind) = effect::fx_kind(&c) else { return E_OUTOFMEMORY };
    // Touch `out` first: a NULL out faults before anything is made.
    read_ptr(out);
    create(kind, out, init, init_bytes)
}

fn kind_of(o: u64) -> Kind {
    Kind::from_code(load_u64(field!(at(o), Effect.kind).addr())).unwrap_or(Kind::VolumeMeter)
}

/// Two references per chain that holds the effect (r1 `xapo-refs-*`).
fn chain_refs(o: u64) -> u32 {
    let (h, uses) = x(sel::EFFECT_USES, &[id_at(o)]);
    if h == S_OK { 2 * uses } else { 0 }
}

fn qi(o: u64, iid: u64, out: u64) -> u32 {
    if out == 0 {
        return E_POINTER;
    }
    let want = read_guid(iid);
    let interface = if want == guid::IID_IUNKNOWN || want == guid::IID_IXAPO {
        field!(at(o), Effect.vtbl_xapo)
    } else if want == guid::IID_IXAPO_PARAMETERS {
        field!(at(o), Effect.vtbl_params)
    } else {
        write_ptr(out, 0);
        return E_NOINTERFACE;
    };
    fetch_add_u32(refs(o), 1);
    write_ptr(out, interface.addr());
    S_OK
}

fn add_ref(o: u64) -> u32 {
    fetch_add_u32(refs(o), 1) + 1 + chain_refs(o)
}

fn release(o: u64) -> u32 {
    let n = fetch_add_u32(refs(o), u32::MAX).wrapping_sub(1);
    if n != 0 {
        return n + chain_refs(o);
    }
    // The program's last reference: the runtime keeps the effect while a
    // chain holds it; nothing refers to this block any more.
    let (h, uses) = x(sel::EFFECT_RELEASE, &[id_at(o)]);
    drop(HeapBlock::from_raw(o));
    if h == S_OK { 2 * uses } else { 0 }
}

// ------------------------------------------------------------ IUnknown / IXAPO

extern "system" fn x_qi(this: nt_types::Ptr, iid: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, iid, out) = (nt_types::wide(this), nt_types::wide(iid), nt_types::wide(out));
    qi(this, iid, out)
}
extern "system" fn x_add_ref(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    add_ref(this)
}
extern "system" fn x_release(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    release(this)
}

/// r1's properties in a CoTaskMemAlloc block the caller frees.
extern "system" fn get_registration_properties(this: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out == 0 {
        return E_POINTER;
    }
    let b = effect::registration_bytes(kind_of(this));
    let Some(m) = CoTaskBlock::from_bytes(&b) else {
        return E_OUTOFMEMORY;
    };
    write_ptr(out, m.into_raw());
    S_OK
}

/// D560 item 3: the reverbs `E_NOTIMPL`; the others S_OK for float, else
/// `XAPO_E_FORMAT_UNSUPPORTED` with the nearest float format.
fn format_supported(o: u64, requested: u64, supported: u64) -> u32 {
    if requested == 0 {
        return E_POINTER;
    }
    // The WAVEFORMATEX, and the extensible part when it says it has one
    // (copies in).
    let mut req = [0u8; size_of::<WaveFormatExtensible>()];
    read_bytes_into(GuestPtr::new(requested), &mut req[..WAVEFORMATEX_SIZE]);
    let head = WaveFormatEx::read_from(&req).unwrap_or_default();
    let n = if head.format_tag == WAVE_FORMAT_EXTENSIBLE && head.cb_size >= EXTENSIBLE_CB {
        read_bytes_into(GuestPtr::new(requested), &mut req);
        req.len()
    } else {
        WAVEFORMATEX_SIZE
    };
    match effect::format_answer(kind_of(o), &req[..n]) {
        FormatAnswer::NotImplemented => E_NOTIMPL,
        FormatAnswer::Supported => S_OK,
        FormatAnswer::Unsupported(f) => {
            if supported != 0 {
                write_ptr(supported, CoTaskBlock::from_bytes(&f).map_or(0, CoTaskBlock::into_raw));
            }
            effect::XAPO_E_FORMAT_UNSUPPORTED
        }
    }
}

extern "system" fn is_input_format_supported(
    this: nt_types::Ptr,
    _output: nt_types::Ptr,
    requested: nt_types::Ptr,
    supported: nt_types::Ptr,
) -> u32 {
    let (this, requested, supported) = (nt_types::wide(this), nt_types::wide(requested), nt_types::wide(supported));
    format_supported(this, requested, supported)
}

extern "system" fn is_output_format_supported(
    this: nt_types::Ptr,
    _input: nt_types::Ptr,
    requested: nt_types::Ptr,
    supported: nt_types::Ptr,
) -> u32 {
    let (this, requested, supported) = (nt_types::wide(this), nt_types::wide(requested), nt_types::wide(supported));
    format_supported(this, requested, supported)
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

extern "system" fn initialize(_this: nt_types::Ptr, _data: nt_types::Ptr, _size: u32) -> u32 {
    direct(b"Initialize");
    E_NOTIMPL
}

extern "system" fn reset(_this: nt_types::Ptr) {
    direct(b"Reset");
}

extern "system" fn lock_for_process(
    _this: nt_types::Ptr,
    _ni: u32,
    _i: nt_types::Ptr,
    _no: u32,
    _o: nt_types::Ptr,
) -> u32 {
    direct(b"LockForProcess");
    E_NOTIMPL
}

extern "system" fn unlock_for_process(_this: nt_types::Ptr) {
    direct(b"UnlockForProcess");
}

extern "system" fn process(
    _this: nt_types::Ptr,
    _ni: u32,
    _i: nt_types::Ptr,
    _no: u32,
    _o: nt_types::Ptr,
    _enabled: u32,
) {
    direct(b"Process");
}

/// r1 `calc-input-480 480`.
extern "system" fn calc_input_frames(_this: nt_types::Ptr, frames: u32) -> u32 {
    frames
}

/// r1 `calc-output-480 480`.
extern "system" fn calc_output_frames(_this: nt_types::Ptr, frames: u32) -> u32 {
    frames
}

// ------------------------------------------------------------ IXAPOParameters

extern "system" fn p_qi(this: nt_types::Ptr, iid: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, iid, out) = (nt_types::wide(this), nt_types::wide(iid), nt_types::wide(out));
    qi(this - PARAMS, iid, out)
}
extern "system" fn p_add_ref(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    add_ref(this - PARAMS)
}
extern "system" fn p_release(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    release(this - PARAMS)
}

/// As SetEffectParameters (D560 item 5); a refused call does nothing.
extern "system" fn set_parameters(this: nt_types::Ptr, params: nt_types::Ptr, size: u32) {
    let (this, params) = (nt_types::wide(this), nt_types::wide(params));
    xh(sel::EFFECT_PARAMS_SET, &[id_at(this - PARAMS), params, u64::from(size)]);
}

/// As GetEffectParameters (D560 item 5).
extern "system" fn get_parameters(this: nt_types::Ptr, params: nt_types::Ptr, size: u32) {
    let (this, params) = (nt_types::wide(this), nt_types::wide(params));
    let o = this - PARAMS;
    levels(
        params,
        size,
        || kind_of(o) == Kind::VolumeMeter,
        |params, size| xh(sel::EFFECT_PARAMS_GET, &[id_at(o), params, size]),
    );
}

/// `get` with the parameters' address and size. A 32-bit program's volume
/// meter levels (XAUDIO2FX_VOLUMEMETER_LEVELS) are 12 bytes with two 4-byte
/// pointers, which the runtime is given in its own form (D1185); `meter`
/// says whether the effect is one. The levels themselves go straight to the
/// program's arrays.
#[cfg(target_pointer_width = "32")]
pub fn levels(at: u64, size: u32, meter: impl FnOnce() -> bool, get: impl FnOnce(u64, u64) -> u32) -> u32 {
    const X86: usize = size_of::<nt_types::abi::VolumeMeterLevels>();
    if at == 0 || (size as usize) < X86 || !meter() {
        return get(at, u64::from(size));
    }
    let mut x86 = [0u8; X86];
    read_bytes_into(GuestPtr::new(at), &mut x86);
    let mut words = [[0u8; 4]; X86 / 4];
    words.copy_from_slice(x86.as_chunks::<4>().0);
    let [peak, rms, channels] = words;
    let mut wide = [0u8; 20];
    wide[..4].copy_from_slice(&peak);
    wide[8..12].copy_from_slice(&rms);
    wide[16..].copy_from_slice(&channels);
    get(wide.as_ptr() as u64, wide.len() as u64)
}

#[cfg(not(target_pointer_width = "32"))]
pub fn levels(at: u64, size: u32, _meter: impl FnOnce() -> bool, get: impl FnOnce(u64, u64) -> u32) -> u32 {
    get(at, u64::from(size))
}
