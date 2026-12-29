//! The DLL's effect objects (D560 items 1 to 3): CreateAudioReverb,
//! CreateAudioReverbV2_8, CreateAudioVolumeMeter and CreateFX make a COM
//! object with IUnknown and IXAPO at one pointer and IXAPOParameters at
//! another (native run r1), backed by an FAudio effect that [`graph`]
//! has under an id.
//!
//! **The object** is a heap block ([`Effect`]): the IXAPO vtable, the
//! IXAPOParameters vtable, the program's reference count, the effect id and
//! its kind.
//! AddRef and Release answer the program's references plus two per chain
//! that holds the effect (r1's custom XAPO counts); the program's last
//! Release frees the block and tells the graph, which keeps the effect
//! while a chain holds it.
//!
//! **The calls**: GetRegistrationProperties, IsInputFormatSupported,
//! IsOutputFormatSupported, CalcInputFrames and CalcOutputFrames answer
//! r1's values (`xaudio2::effect`); IXAPOParameters reaches the effect
//! through the graph; Initialize, Reset, LockForProcess,
//! UnlockForProcess and Process answer as D549 item 5 says.

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::com::{Guid, IUnknown, IXAPOParameters};
use guest_common::field;
use nt_types::abi::{Plain, WaveFormatEx, WaveFormatExtensible, XapoRegistrationProperties};
use xaudio2::effect::{self, FormatAnswer, Kind};
use xaudio2::format::{EXTENSIBLE_CB, WAVE_FORMAT_EXTENSIBLE, WAVEFORMATEX_SIZE};
use xaudio2::guid;
use xaudio2::hr::*;

use crate::base;
use crate::com::CoTaskBlock;
use crate::f;
use crate::graph;
use crate::imports::HeapBlock;
use crate::ptr::{GuestPtr, read_bytes_into};

/// An effect: a zeroed 40-byte process-heap block whose address the
/// program holds as its IUnknown and IXAPO pointer, and 8 bytes on as
/// its IXAPOParameters pointer (native run r1; the pointer difference
/// stays, D688 rule 2). The program and the engine thread reach it, so
/// it is reached only through `GuestPtr` projections (D688 rule 1). `refs`
/// changes atomically; the rest is set before the program has it.
#[repr(C)]
pub struct Effect {
    /// The IUnknown and IXAPO vtable.
    pub vtbl_xapo: u64,
    /// The IXAPOParameters vtable.
    pub vtbl_params: u64,
    /// The program's references.
    pub refs: u32,
    /// Its id in [`graph`].
    pub id: u32,
    /// `Kind::code`.
    pub kind: u64,
    /// Keeps the block's size (D1337).
    pub _pad: u64,
}

/// The program can see the block's size and the distance between its two
/// interface pointers (D688 rules 2 and 3).
const _: () = assert!(size_of::<Effect>() == 40);
const _: () = assert!(core::mem::offset_of!(Effect, vtbl_params) == 8);

/// The effect whose IXAPOParameters pointer is `this`.
fn of_params(this: GuestPtr<IXAPOParameters>) -> GuestPtr<Effect> {
    GuestPtr::new(this.addr() - core::mem::offset_of!(Effect, vtbl_params) as u64)
}

/// Effect `o`'s id in [`graph`].
fn id(o: GuestPtr<Effect>) -> u32 {
    field!(o, Effect.id).read()
}

static VT_X: AtomicU64 = AtomicU64::new(0);
static VT_P: AtomicU64 = AtomicU64::new(0);

/// The restriction line bits of [`base::restriction`].
const BIT_DIRECT: u32 = 40;

pub fn init() -> bool {
    let x = base::vtable(&[
        f!(qi),
        f!(add_ref),
        f!(release),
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
pub fn id_of(p: GuestPtr<IUnknown>) -> Option<u32> {
    if p.is_null() {
        return None;
    }
    // The program's pointer, read before anything validates it.
    let vt = nt_types::wide(p.cast::<nt_types::Ptr>().read());
    if vt == VT_X.load(Ordering::Acquire) {
        Some(id(p.cast()))
    } else if vt == VT_P.load(Ordering::Acquire) {
        Some(id(of_params(p.cast())))
    } else {
        None
    }
}

/// Make an effect of `kind` (CreateFX's initial parameters at `init`) into
/// `out`.
fn create(kind: Kind, out: GuestPtr<GuestPtr<IUnknown>>, init: GuestPtr<u8>, init_bytes: u32) -> u32 {
    let eid = match graph::create_effect(kind, init, init_bytes) {
        Ok(id) => id,
        Err(h) => return h,
    };
    let Some(object) = HeapBlock::new_zeroed(size_of::<Effect>() as u64) else {
        graph::release_effect(eid);
        return E_OUTOFMEMORY;
    };
    // The program's until its last `Release`.
    let o = GuestPtr::<Effect>::new(object.into_raw());
    field!(o, Effect.vtbl_xapo).write(VT_X.load(Ordering::Acquire));
    field!(o, Effect.vtbl_params).write(VT_P.load(Ordering::Acquire));
    field!(o, Effect.refs).store(1);
    field!(o, Effect.id).write(eid);
    field!(o, Effect.kind).write(kind.code());
    out.write(o.cast());
    S_OK
}

/// `HRESULT CreateAudioReverb(IUnknown **)` and its siblings: a NULL out
/// is `E_POINTER` (r1 `fx-reverb-null-out`).
pub fn create_plain(kind: Kind, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    if out.is_null() {
        return E_POINTER;
    }
    create(kind, out, GuestPtr::null(), 0)
}

/// `HRESULT CreateFX(REFCLSID, IUnknown **, const void *, UINT32)`: a
/// class other than the four 2.8 ones is `E_OUTOFMEMORY` with `out`
/// untouched (r1); `out` is written through, so NULL faults as on Windows.
pub fn create_fx(clsid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>, init: GuestPtr<u8>, init_bytes: u32) -> u32 {
    let Some(kind) = effect::fx_kind(&clsid.read()) else { return E_OUTOFMEMORY };
    // Touch `out` first: a NULL out faults before anything is made (D1408).
    out.probe_write();
    create(kind, out, init, init_bytes)
}

fn kind_of(o: GuestPtr<Effect>) -> Kind {
    Kind::from_code(field!(o, Effect.kind).read()).unwrap_or(Kind::VolumeMeter)
}

/// Two references per chain that holds the effect (r1 `xapo-refs-*`).
fn chain_refs(o: GuestPtr<Effect>) -> u32 {
    2 * graph::chain_uses(id(o))
}

// ------------------------------------------------------------ IUnknown / IXAPO

extern "system" fn qi(this: GuestPtr<Effect>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    if out.is_null() {
        return E_POINTER;
    }
    let want = iid.read();
    let interface = if want == guid::IID_IUNKNOWN || want == guid::IID_IXAPO {
        this.cast()
    } else if want == guid::IID_IXAPO_PARAMETERS {
        field!(this, Effect.vtbl_params).cast()
    } else {
        out.write(GuestPtr::null());
        return E_NOINTERFACE;
    };
    field!(this, Effect.refs).fetch_add(1);
    out.write(interface);
    S_OK
}

extern "system" fn add_ref(this: GuestPtr<Effect>) -> u32 {
    field!(this, Effect.refs).fetch_add(1) + 1 + chain_refs(this)
}

extern "system" fn release(this: GuestPtr<Effect>) -> u32 {
    let n = field!(this, Effect.refs).fetch_sub(1).wrapping_sub(1);
    if n != 0 {
        return n + chain_refs(this);
    }
    // The program's last reference: the graph keeps the effect while a
    // chain holds it; nothing refers to this block any more.
    let uses = graph::release_effect(id(this));
    drop(HeapBlock::from_raw(this.addr()));
    2 * uses
}

/// r1's properties in a CoTaskMemAlloc block the caller frees.
extern "system" fn get_registration_properties(
    this: GuestPtr<Effect>,
    out: GuestPtr<GuestPtr<XapoRegistrationProperties>>,
) -> u32 {
    if out.is_null() {
        return E_POINTER;
    }
    let b = effect::registration_bytes(kind_of(this));
    let Some(m) = CoTaskBlock::from_bytes(&b) else {
        return E_OUTOFMEMORY;
    };
    out.write(GuestPtr::new(m.into_raw()));
    S_OK
}

/// D560 item 3: the reverbs `E_NOTIMPL`; the others S_OK for float, else
/// `XAPO_E_FORMAT_UNSUPPORTED` with the nearest float format.
fn format_supported(
    o: GuestPtr<Effect>,
    requested: GuestPtr<WaveFormatEx>,
    supported: GuestPtr<GuestPtr<WaveFormatEx>>,
) -> u32 {
    if requested.is_null() {
        return E_POINTER;
    }
    // The WAVEFORMATEX, and the extensible part when it says it has one
    // (copies in).
    let mut req = [0u8; size_of::<WaveFormatExtensible>()];
    read_bytes_into(requested.cast(), &mut req[..WAVEFORMATEX_SIZE]);
    let head = WaveFormatEx::read_from(&req).unwrap_or_default();
    let n = if head.format_tag == WAVE_FORMAT_EXTENSIBLE && head.cb_size >= EXTENSIBLE_CB {
        read_bytes_into(requested.cast(), &mut req);
        req.len()
    } else {
        WAVEFORMATEX_SIZE
    };
    match effect::format_answer(kind_of(o), &req[..n]) {
        FormatAnswer::NotImplemented => E_NOTIMPL,
        FormatAnswer::Supported => S_OK,
        FormatAnswer::Unsupported(f) => {
            if !supported.is_null() {
                supported.write(GuestPtr::new(CoTaskBlock::from_bytes(&f).map_or(0, CoTaskBlock::into_raw)));
            }
            effect::XAPO_E_FORMAT_UNSUPPORTED
        }
    }
}

extern "system" fn is_input_format_supported(
    this: GuestPtr<Effect>,
    _output: GuestPtr<WaveFormatEx>,
    requested: GuestPtr<WaveFormatEx>,
    supported: GuestPtr<GuestPtr<WaveFormatEx>>,
) -> u32 {
    format_supported(this, requested, supported)
}

extern "system" fn is_output_format_supported(
    this: GuestPtr<Effect>,
    _input: GuestPtr<WaveFormatEx>,
    requested: GuestPtr<WaveFormatEx>,
    supported: GuestPtr<GuestPtr<WaveFormatEx>>,
) -> u32 {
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

extern "system" fn initialize(_this: GuestPtr<Effect>, _data: GuestPtr<u8>, _size: u32) -> u32 {
    direct(b"Initialize");
    E_NOTIMPL
}

extern "system" fn reset(_this: GuestPtr<Effect>) {
    direct(b"Reset");
}

extern "system" fn lock_for_process(
    _this: GuestPtr<Effect>,
    _ni: u32,
    _i: GuestPtr<u8>,
    _no: u32,
    _o: GuestPtr<u8>,
) -> u32 {
    direct(b"LockForProcess");
    E_NOTIMPL
}

extern "system" fn unlock_for_process(_this: GuestPtr<Effect>) {
    direct(b"UnlockForProcess");
}

extern "system" fn process(
    _this: GuestPtr<Effect>,
    _ni: u32,
    _i: GuestPtr<u8>,
    _no: u32,
    _o: GuestPtr<u8>,
    _enabled: u32,
) {
    direct(b"Process");
}

/// r1 `calc-input-480 480`.
extern "system" fn calc_input_frames(_this: GuestPtr<Effect>, frames: u32) -> u32 {
    frames
}

/// r1 `calc-output-480 480`.
extern "system" fn calc_output_frames(_this: GuestPtr<Effect>, frames: u32) -> u32 {
    frames
}

// ------------------------------------------------------------ IXAPOParameters

extern "system" fn p_qi(
    this: GuestPtr<IXAPOParameters>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    qi(of_params(this), iid, out)
}
extern "system" fn p_add_ref(this: GuestPtr<IXAPOParameters>) -> u32 {
    add_ref(of_params(this))
}
extern "system" fn p_release(this: GuestPtr<IXAPOParameters>) -> u32 {
    release(of_params(this))
}

/// As SetEffectParameters (D560 item 5); a refused call does nothing.
extern "system" fn set_parameters(this: GuestPtr<IXAPOParameters>, params: GuestPtr<u8>, size: u32) {
    let _ = graph::parameters_set(id(of_params(this)), params, size);
}

/// As GetEffectParameters (D560 item 5).
extern "system" fn get_parameters(this: GuestPtr<IXAPOParameters>, params: GuestPtr<u8>, size: u32) {
    let _ = graph::parameters_get(id(of_params(this)), params, size);
}
