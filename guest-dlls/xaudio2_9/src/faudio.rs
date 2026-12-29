//! FAudio 26.11, linked into this DLL (D1601): its functions ([`imports`]),
//! what it asks of its platform ([`platform`]) and of Media Foundation for xWMA
//! ([`media`]), the callbacks it makes ([`callbacks`]), its
//! effects and the program's ([`program`]).
//!
//! FAudio runs no thread and opens no device here. The engine's thread runs
//! each pass ([`imports::FAudio_INTERNAL_UpdateEngine`]), and FAudio makes the
//! callbacks inside it. Its functions check less than XAudio2 does (its
//! assertions are compiled out), so [`crate::graph`] checks first.

pub mod callbacks;
pub mod imports;
mod media;
pub mod platform;
pub mod program;

use guest_common::field;
use nt_types::Ptr;
use nt_types::abi::Guid;
use xaudio2::effect::Kind;
use xaudio2::hr::{E_OUTOFMEMORY, S_OK};

pub use callbacks::{EngineCallbacks, VoiceCallbacks};

use crate::ptr::{GuestFn, GuestPtr};

/// An FAudio engine (`FAudio`), only reached by its address.
#[derive(Debug)]
pub struct Audio;

/// An FAudio voice (`FAudioVoice`), only reached by its address: a source, a
/// submix or the mastering voice.
#[derive(Debug)]
pub struct Voice;

/// A voice that [`imports::FAudio_CreateSourceVoice`] made.
pub type SourceVoice = Voice;

/// FAudio's `FAudioMallocFunc`, `FAudioFreeFunc` and `FAudioReallocFunc`.
pub type Malloc = extern "C" fn(Ptr) -> GuestPtr<u8>;
pub type Free = extern "C" fn(GuestPtr<u8>);
pub type Realloc = extern "C" fn(GuestPtr<u8>, Ptr) -> GuestPtr<u8>;

/// `check(FAudio's answer)`, for `?`.
pub use crate::base::check;

/// An FAudio effect (`FAPO` of `FAPO.h`): the addresses of its cdecl
/// functions, then what is its own.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Fapo {
    pub add_ref: Ptr,
    pub release: Ptr,
    pub get_registration_properties: Ptr,
    pub is_input_format_supported: Ptr,
    pub is_output_format_supported: Ptr,
    pub initialize: Ptr,
    pub reset: Ptr,
    pub lock_for_process: Ptr,
    pub unlock_for_process: Ptr,
    pub process: Ptr,
    pub calc_input_frames: Ptr,
    pub calc_output_frames: Ptr,
    pub set_parameters: Ptr,
    pub get_parameters: Ptr,
}

pub type Count = extern "C" fn(GuestPtr<Fapo>) -> i32;
type Parameters = extern "C" fn(GuestPtr<Fapo>, GuestPtr<u8>, u32);

/// A new effect of `kind`, with one reference; `init` is the parameters it
/// starts with (CreateFX's classes), of the effect's own size.
pub fn create_effect(kind: Kind, init: Option<&[u8]>) -> Result<GuestPtr<Fapo>, u32> {
    let mut effect = GuestPtr::<Fapo>::null();
    let out = GuestPtr::of(&mut effect);
    let (malloc, free, realloc) = (platform::malloc, platform::free, platform::realloc);
    let answer = match kind {
        Kind::Reverb => imports::FAudioCreateReverb9WithCustomAllocatorEXT(out, 0, malloc, free, realloc),
        Kind::Reverb28 => imports::FAudioCreateReverbWithCustomAllocatorEXT(out, 0, malloc, free, realloc),
        Kind::VolumeMeter => imports::FAudioCreateVolumeMeterWithCustomAllocatorEXT(out, 0, malloc, free, realloc),
        Kind::Eq | Kind::MasteringLimiter | Kind::FxReverb | Kind::Echo => {
            let mut class = Guid::from_bytes(kind.clsid());
            let (init, bytes) =
                init.map_or((GuestPtr::null(), 0), |b| (GuestPtr::new(b.as_ptr() as u64), b.len() as u32));
            let class = GuestPtr::of(&mut class);
            imports::FAPOFX_CreateFXWithCustomAllocatorEXT(class, out, init, bytes, malloc, free, realloc)
        }
    };
    if answer == S_OK && !effect.is_null() { Ok(effect) } else { Err(E_OUTOFMEMORY) }
}

/// An effect's own functions.
pub trait Effect {
    /// Take one more reference.
    fn hold_effect(self);
    /// Give one reference back.
    fn release_effect(self);
    /// Its parameters as of its last pass, into `out`, which has the size of
    /// its block.
    fn read_parameters(self, out: &mut [u8]);
    /// Its parameters into the program's `out`.
    fn get_parameters(self, out: GuestPtr<u8>, bytes: u32);
    /// New parameters, a block of its size.
    fn write_parameters(self, block: &[u8]);
}

impl Effect for GuestPtr<Fapo> {
    fn hold_effect(self) {
        let f = field!(self, Fapo.add_ref).read();
        GuestFn::<Count>::new(nt_types::wide(f)).call((self,));
    }

    fn release_effect(self) {
        let f = field!(self, Fapo.release).read();
        GuestFn::<Count>::new(nt_types::wide(f)).call((self,));
    }

    fn read_parameters(self, out: &mut [u8]) {
        let bytes = out.len() as u32;
        self.get_parameters(GuestPtr::new(out.as_mut_ptr() as u64), bytes);
    }

    fn get_parameters(self, out: GuestPtr<u8>, bytes: u32) {
        let f = field!(self, Fapo.get_parameters).read();
        GuestFn::<Parameters>::new(nt_types::wide(f)).call((self, out, bytes));
    }

    fn write_parameters(self, block: &[u8]) {
        let f = field!(self, Fapo.set_parameters).read();
        let bytes = block.len() as u32;
        GuestFn::<Parameters>::new(nt_types::wide(f)).call((self, GuestPtr::new(block.as_ptr() as u64), bytes));
    }
}
