//! Our xaudio2_9.dll (M9 Task 34, D549 to D558): XAudio2 2.9 over FAudio's
//! core, through window-bridge operation 115 (`docs/abi.md`, "M9
//! XAudio2").
//!
//! - [`engine`]: IXAudio2 with its IUnknown and IXAudio2Extension
//!   pointers, the engine's processing thread (a WASAPI client of our
//!   mmdevapi.dll, D550 item 2) and the engine callbacks' list;
//! - [`voice`]: IXAudio2SourceVoice, IXAudio2SubmixVoice and
//!   IXAudio2MasteringVoice;
//! - [`thunk`]: the callback thunk the engine thread's callback context
//!   runs inside each pass (D550 item 6);
//! - [`com`]: the engine thread's COM client of mmdevapi, and the caller's
//!   apartment for CreateMasteringVoice (D557);
//! - [`base`]: the heap, vtables, operation 115 and the log.
//!
//! The logic that can be tested on the host is in `crates/xaudio2`.

#![no_std]
#![allow(non_snake_case)]

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

pub mod base;
pub mod com;
pub mod engine;
mod imports;
pub mod ptr;
pub mod thunk;
pub mod voice;

use xaudio2::hr::E_NOTIMPL;

const DLL_PROCESS_ATTACH: u32 = 1;

/// The vtables, built once at process attach; FALSE without memory.
extern "system" fn dll_main(_instance: u64, reason: u32, _reserved: u64) -> u32 {
    if reason != DLL_PROCESS_ATTACH {
        return 1;
    }
    u32::from(engine::init() && voice::init())
}

guest_common::dll_entry!(dll_main);

/// Export `name` at its `exports.def` ordinal, Windows' (native run r1
/// `export-xaudio2_9`, D554 item 1), as mmdevapi's (D507).
macro_rules! export {
    ($($name:ident),* $(,)?) => {
        $(
            #[cfg(windows)]
            core::arch::global_asm!(
                ".text",
                concat!(".globl ", stringify!($name)),
                concat!(".def ", stringify!($name), "; .scl 2; .type 32; .endef"),
                concat!(stringify!($name), ":"),
                "jmp {f}",
                f = sym $name,
            );
        )*
        #[cfg(not(windows))]
        pub fn _exported() {
            $(let _ = $name as *const ();)*
        }
    };
}

export! {
    XAudio2Create, XAudio2CreateWithVersionInfo, CreateAudioReverb, CreateAudioReverbV2_8,
    CreateAudioVolumeMeter, CreateFX, X3DAudioInitialize, X3DAudioCalculate,
}

/// `HRESULT XAudio2Create(IXAudio2 **, UINT32 Flags, XAUDIO2_PROCESSOR)`.
pub extern "system" fn XAudio2Create(out: u64, flags: u32, processor: u32) -> u32 {
    engine::create(out, flags, processor)
}

/// `HRESULT XAudio2CreateWithVersionInfo(IXAudio2 **, UINT32 Flags,
/// XAUDIO2_PROCESSOR, DWORD ntddiVersion)`: the version changes nothing
/// (r1 `createv-*`, D554 item 2).
pub extern "system" fn XAudio2CreateWithVersionInfo(out: u64, flags: u32, processor: u32, _version: u32) -> u32 {
    engine::create(out, flags, processor)
}

/// `HRESULT CreateAudioReverb(IUnknown **)`: a later slice.
pub extern "system" fn CreateAudioReverb(_out: u64) -> u32 {
    base::absent(16, b"effects", b"CreateAudioReverb");
    E_NOTIMPL
}

/// `HRESULT CreateAudioReverbV2_8(IUnknown **)`: a later slice.
pub extern "system" fn CreateAudioReverbV2_8(_out: u64) -> u32 {
    base::absent(17, b"effects", b"CreateAudioReverbV2_8");
    E_NOTIMPL
}

/// `HRESULT CreateAudioVolumeMeter(IUnknown **)`: a later slice.
pub extern "system" fn CreateAudioVolumeMeter(_out: u64) -> u32 {
    base::absent(18, b"effects", b"CreateAudioVolumeMeter");
    E_NOTIMPL
}

/// `HRESULT CreateFX(REFCLSID, IUnknown **, const void *, UINT32)`: a later
/// slice.
pub extern "system" fn CreateFX(_clsid: u64, _out: u64, _init: u64, _size: u32) -> u32 {
    base::absent(19, b"effects", b"CreateFX");
    E_NOTIMPL
}

/// `HRESULT X3DAudioInitialize(UINT32, FLOAT32, X3DAUDIO_HANDLE)`: a later
/// slice.
pub extern "system" fn X3DAudioInitialize(_mask: u32, _speed: f32, _instance: u64) -> u32 {
    base::absent(20, b"x3daudio", b"X3DAudioInitialize");
    E_NOTIMPL
}

/// `void X3DAudioCalculate(...)`: a later slice; nothing is written.
pub extern "system" fn X3DAudioCalculate(_instance: u64, _listener: u64, _emitter: u64, _flags: u32, _dsp: u64) {
    base::absent(21, b"x3daudio", b"X3DAudioCalculate (nothing written)");
}
