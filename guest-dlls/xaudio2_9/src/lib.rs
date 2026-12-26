//! Our xaudio2_9.dll (M9 Task 34, D549 to D560): XAudio2 2.9 over FAudio's
//! core, through window-bridge operation 115 (`docs/abi.md`, "M9
//! XAudio2").
//!
//! - [`engine`]: IXAudio2 with its IUnknown and IXAudio2Extension
//!   pointers, the engine's processing thread (a WASAPI client of our
//!   mmdevapi.dll, D550 item 2) and the engine callbacks' list;
//! - [`voice`]: IXAudio2SourceVoice, IXAudio2SubmixVoice and
//!   IXAudio2MasteringVoice;
//! - [`effect`]: the effect objects of CreateAudioReverb,
//!   CreateAudioReverbV2_8, CreateAudioVolumeMeter and CreateFX (D560);
//! - [`thunk`]: the callback thunk the engine thread's callback context
//!   runs inside each pass (D550 item 6);
//! - [`com`]: the engine thread's COM client of mmdevapi, and the caller's
//!   apartment for CreateMasteringVoice (D557);
//! - [`base`]: a method's answer, vtables, operation 115 and the log.
//!
//! The logic that can be tested on the host is in `crates/xaudio2`.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

guest_common::explicit_allocators_only!();

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

/// `f!(function)`: a function's guest address, for a vtable or a thread.
pub(crate) use guest_common::fn_addr as f;

pub mod base;
pub mod com;
pub mod effect;
pub mod engine;
mod imports;
pub mod ptr;
pub mod thunk;
pub mod voice;

use guest_common::com::{Guid, IUnknown};
use guest_common::field;
use guest_common::handle::Handle;
use nt_types::Ptr;
use nt_types::abi::{X3dAudioDspSettings, X3dAudioEmitter, X3dAudioHandle, X3dAudioListener};
use nt_types::window::xaudio2 as sel;
use xaudio2::effect::Kind;
use xaudio2::hr::S_OK;
use xaudio2::x3d::X3DAUDIO_CALCULATE_MATRIX;

use crate::engine::Engine;
use crate::ptr::GuestPtr;

const DLL_PROCESS_ATTACH: u32 = 1;

/// The vtables, built once at process attach; FALSE without memory.
extern "system" fn dll_main(_instance: Ptr, reason: u32, _reserved: Ptr) -> u32 {
    if reason != DLL_PROCESS_ATTACH {
        return 1;
    }
    u32::from(engine::init() && voice::init() && effect::init())
}

guest_common::dll_entry!(dll_main);

// Export `name` at its `exports.def` ordinal, Windows' (native run r1
// `export-xaudio2_9`, D554 item 1), as mmdevapi's (D507).
guest_common::own_entry! {
    XAudio2Create, XAudio2CreateWithVersionInfo, CreateAudioReverb, CreateAudioReverbV2_8,
    CreateAudioVolumeMeter, CreateFX, X3DAudioInitialize, X3DAudioCalculate,
}

/// `HRESULT XAudio2Create(IXAudio2 **, UINT32 Flags, XAUDIO2_PROCESSOR)`.
pub extern "system" fn XAudio2Create(out: GuestPtr<GuestPtr<Engine>>, flags: u32, processor: u32) -> u32 {
    engine::create(out, flags, processor)
}

/// `HRESULT XAudio2CreateWithVersionInfo(IXAudio2 **, UINT32 Flags,
/// XAUDIO2_PROCESSOR, DWORD ntddiVersion)`: the version changes nothing
/// (r1 `createv-*`, D554 item 2).
pub extern "system" fn XAudio2CreateWithVersionInfo(
    out: GuestPtr<GuestPtr<Engine>>,
    flags: u32,
    processor: u32,
    _version: u32,
) -> u32 {
    engine::create(out, flags, processor)
}

/// `HRESULT CreateAudioReverb(IUnknown **)`: XAudio2 2.9's reverb (D560
/// item 1).
pub extern "system" fn CreateAudioReverb(out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    effect::create_plain(Kind::Reverb, out)
}

/// `HRESULT CreateAudioReverbV2_8(IUnknown **)`: the reverb with XAudio2
/// 2.8's parameters (Windows exports it, r1).
pub extern "system" fn CreateAudioReverbV2_8(out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    effect::create_plain(Kind::Reverb28, out)
}

/// `HRESULT CreateAudioVolumeMeter(IUnknown **)`.
pub extern "system" fn CreateAudioVolumeMeter(out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    effect::create_plain(Kind::VolumeMeter, out)
}

/// `HRESULT CreateFX(REFCLSID, IUnknown **, const void *pInitData, UINT32
/// InitDataByteSize)`: cdecl on x86, as `xapofx.h` declares it (D1185).
pub extern "C" fn CreateFX(
    clsid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
    init: GuestPtr<u8>,
    size: u32,
) -> u32 {
    effect::create_fx(clsid, out, init, size)
}

/// `HRESULT X3DAudioInitialize(UINT32 SpeakerChannelMask, FLOAT32
/// SpeedOfSound, X3DAUDIO_HANDLE Instance)` (D560 item 6): F3DAudio's
/// handle, written here so a NULL handle faults as on Windows. cdecl on
/// x86 (D1185).
pub extern "C" fn X3DAudioInitialize(mask: u32, speed: f32, instance: GuestPtr<X3dAudioHandle>) -> u32 {
    let mut h = X3dAudioHandle::default();
    let r = base::xh(sel::X3D_INIT, &[u64::from(mask), u64::from(speed.to_bits()), GuestPtr::of(&mut h).addr()]);
    if r != S_OK {
        return r;
    }
    // The handle's 20 bytes, copied out whole (D717).
    instance.write(h);
    S_OK
}

/// `void X3DAudioCalculate(const X3DAUDIO_HANDLE, const X3DAUDIO_LISTENER
/// *, const X3DAUDIO_EMITTER *, UINT32 Flags, X3DAUDIO_DSP_SETTINGS *)`
/// (D560 item 6): the handle, and the matrix when asked for, are read here
/// first, so NULL faults as on Windows. cdecl on x86 (D1185).
pub extern "C" fn X3DAudioCalculate(
    instance: GuestPtr<X3dAudioHandle>,
    listener: GuestPtr<X3dAudioListener>,
    emitter: GuestPtr<X3dAudioEmitter>,
    flags: u32,
    dsp: GuestPtr<X3dAudioDspSettings>,
) {
    let mut h = instance.read();
    if flags & X3DAUDIO_CALCULATE_MATRIX != 0 {
        // Kept (a release build would drop an unused read): a NULL matrix
        // faults here, as on Windows (r1, r4 `x3d-calc-null-matrix`).
        let matrix = field!(dsp, X3dAudioDspSettings.matrix_coefficients).read();
        core::hint::black_box(GuestPtr::<u32>::new(nt_types::wide(matrix)).read());
    }
    base::xh(
        sel::X3D_CALC,
        &[GuestPtr::of(&mut h).addr(), listener.addr(), emitter.addr(), u64::from(flags), dsp.addr()],
    );
}
