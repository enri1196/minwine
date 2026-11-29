//! FAudio 26.11's core, linked static as `libFAudio-core.a` (M9 Task 34,
//! D221, D550): the bindings ([`ffi`]), minwine's own platform layer
//! ([`platform`]) and safe owned wrappers.
//!
//! FAudio opens no device and runs no thread here (D550). Whoever owns a
//! [`MasteringVoice`] runs the engine: each [`MasteringVoice::pass`] is one
//! `FAudio_INTERNAL_UpdateEngine` of one quantum into a caller's buffer, and
//! FAudio's voice and engine callbacks are made inside it, on the calling
//! thread, through this module's C trampolines to a [`VoiceSink`] or
//! [`EngineSink`] with the owner's opaque value.
//!
//! Lifetimes: voices keep their engine alive (FAudio_Release runs when the
//! [`Engine`] and every voice made from it are dropped). A voice keeps
//! every [`Target`] it sends to alive (D558 item 2), so FAudio never mixes
//! into a destroyed voice. A voice must not be dropped from inside one of
//! its engine's callbacks: FAudio's `destroy_voice` waits for the pass that
//! is calling back (D550 item 7 defers such calls to the end of the pass).
//!
//! The calls every voice has (volumes, matrices, filters, details) are the
//! sealed [`Voice`] trait's. They check what FAudio would assert on or read
//! out of bounds (a filter type above 3, a matrix of the wrong size, a
//! destination that is not a send); the XAudio2 rules themselves are the
//! caller's (`crates/xaudio2`, D558).

pub mod ffi;
pub mod fx;
pub mod platform;

use std::collections::VecDeque;
use std::ffi::c_void;
use std::fmt;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex, PoisonError};

pub use fx::{ChainEntry, Fapo, FapoKind, FxClass, X3dInput, X3dOutput, x3d_calculate, x3d_initialize};
pub use platform::MixFormat;

/// A failed FAudio call: its HRESULT-style code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Error(pub u32);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FAudio error {:#010x}", self.0)
    }
}

impl std::error::Error for Error {}

fn check(code: u32) -> Result<(), Error> {
    if code == ffi::FAUDIO_OK { Ok(()) } else { Err(Error(code)) }
}

/// What a voice's callbacks report (FAudioVoiceCallback). Buffer contexts
/// are the submitter's opaque values, never dereferenced here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceEvent {
    PassStart { bytes_required: u32 },
    PassEnd,
    StreamEnd,
    BufferStart { context: u64 },
    BufferEnd { context: u64 },
    LoopEnd { context: u64 },
    Error { context: u64, error: u32 },
}

/// What an engine's callbacks report (FAudioEngineCallback).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineEvent {
    PassStart,
    PassEnd,
    CriticalError { error: u32 },
}

/// Receives a voice's events, with the opaque value given at creation. It
/// runs inside the engine pass, on the pass's thread.
pub type VoiceSink = fn(user: u64, event: VoiceEvent);

/// Receives an engine's events, as [`VoiceSink`].
pub type EngineSink = fn(user: u64, event: EngineEvent);

/// The engine pointer, shared by the engine and its voices.
struct Raw(NonNull<ffi::FAudio>);

// SAFETY: FAudio's API may be called from any thread: every entry point
// takes the engine's own (recursive) mutexes around the state it touches,
// as XAudio2's does. The pointer itself is only passed to FAudio.
unsafe impl Send for Raw {}
// SAFETY: as above.
unsafe impl Sync for Raw {}

/// FAudio's engine callback table first, so FAudio's callback pointer is
/// this slot's address.
#[repr(C)]
struct EngineSlot {
    table: ffi::FAudioEngineCallback,
    sink: EngineSink,
    user: u64,
}

struct EngineInner {
    raw: Raw,
    events: Mutex<Option<Box<EngineSlot>>>,
}

impl Drop for EngineInner {
    fn drop(&mut self) {
        let slot = self.events.get_mut().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(mut slot) = slot {
            // SAFETY: the engine is live (this is its last owner) and the
            // slot was registered on it.
            unsafe { ffi::FAudio_UnregisterForCallbacks(self.raw.0.as_ptr(), &raw mut slot.table) };
        }
        // SAFETY: this is the last owner of the reference FAudioCreate gave;
        // every voice made from the engine held an owner, so none is left.
        unsafe { ffi::FAudio_Release(self.raw.0.as_ptr()) };
    }
}

impl fmt::Debug for EngineInner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Engine").field("raw", &self.raw.0).finish_non_exhaustive()
    }
}

/// An FAudio engine (IXAudio2's native side). Clones share it.
#[derive(Clone, Debug)]
pub struct Engine(Arc<EngineInner>);

unsafe extern "C" fn engine_pass_start(cb: *mut ffi::FAudioEngineCallback) {
    // SAFETY: FAudio passes back the table registered from an EngineSlot,
    // which lives until it is unregistered; the table is its first field.
    let slot = unsafe { &*cb.cast::<EngineSlot>() };
    (slot.sink)(slot.user, EngineEvent::PassStart);
}

unsafe extern "C" fn engine_pass_end(cb: *mut ffi::FAudioEngineCallback) {
    // SAFETY: as in engine_pass_start.
    let slot = unsafe { &*cb.cast::<EngineSlot>() };
    (slot.sink)(slot.user, EngineEvent::PassEnd);
}

unsafe extern "C" fn engine_critical_error(cb: *mut ffi::FAudioEngineCallback, error: u32) {
    // SAFETY: as in engine_pass_start.
    let slot = unsafe { &*cb.cast::<EngineSlot>() };
    (slot.sink)(slot.user, EngineEvent::CriticalError { error });
}

impl Engine {
    /// `FAudioCreate(flags, processor)`.
    pub fn new(flags: u32, processor: u32) -> Result<Engine, Error> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: `raw` is a valid out pointer; FAudioCreate has no other input.
        check(unsafe { ffi::FAudioCreate(&raw mut raw, flags, processor) })?;
        let raw = NonNull::new(raw).ok_or(Error(ffi::FAUDIO_E_FAIL))?;
        Ok(Engine(Arc::new(EngineInner { raw: Raw(raw), events: Mutex::new(None) })))
    }

    fn ptr(&self) -> *mut ffi::FAudio {
        self.0.raw.0.as_ptr()
    }

    /// Send this engine's callbacks to `sink` with `user`, replacing an
    /// earlier sink, or stop them (`None`). FAudio walks its callback list
    /// under its `callbackLock`, which this takes too, so a pass in
    /// progress on another thread finishes its walk first. Not to be called
    /// from an engine callback (XAudio2 refuses RegisterForCallbacks there,
    /// D550 item 7).
    pub fn set_events(&self, events: Option<(EngineSink, u64)>) -> Result<(), Error> {
        let mut current = self.0.events.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(mut old) = current.take() {
            // SAFETY: the slot was registered on this live engine.
            unsafe { ffi::FAudio_UnregisterForCallbacks(self.ptr(), &raw mut old.table) };
        }
        if let Some((sink, user)) = events {
            let mut slot = Box::new(EngineSlot {
                table: ffi::FAudioEngineCallback {
                    OnCriticalError: Some(engine_critical_error),
                    OnProcessingPassEnd: Some(engine_pass_end),
                    OnProcessingPassStart: Some(engine_pass_start),
                },
                sink,
                user,
            });
            // SAFETY: the slot is boxed (its address is stable) and stays in
            // this engine until it is unregistered above or in Drop.
            check(unsafe { ffi::FAudio_RegisterForCallbacks(self.ptr(), &raw mut slot.table) })?;
            *current = Some(slot);
        }
        Ok(())
    }

    /// `FAudio_StartEngine`.
    pub fn start(&self) -> Result<(), Error> {
        // SAFETY: a live engine.
        check(unsafe { ffi::FAudio_StartEngine(self.ptr()) })
    }

    /// `FAudio_StopEngine`: later passes write nothing.
    pub fn stop(&self) {
        // SAFETY: a live engine.
        unsafe { ffi::FAudio_StopEngine(self.ptr()) }
    }

    /// `FAudio_CommitOperationSet`.
    pub fn commit(&self, operation_set: u32) -> Result<(), Error> {
        // SAFETY: a live engine.
        check(unsafe { ffi::FAudio_CommitOperationSet(self.ptr(), operation_set) })
    }

    /// `FAudio_GetPerformanceData`.
    pub fn performance(&self) -> ffi::FAudioPerformanceData {
        let mut data = ffi::FAudioPerformanceData::default();
        // SAFETY: a live engine and a valid out structure.
        unsafe { ffi::FAudio_GetPerformanceData(self.ptr(), &raw mut data) };
        data
    }

    /// The mastering voice (`FAudio_CreateMasteringVoice` with device index
    /// 0, no effect chain). Channels and rate are explicit (D550 item 2:
    /// the platform layer is never asked for a device's format), so 0 is
    /// `FAUDIO_E_INVALID_ARG` here.
    pub fn create_mastering_voice(&self, channels: u32, rate: u32, flags: u32) -> Result<MasteringVoice, Error> {
        if channels == 0 || rate == 0 {
            return Err(Error(ffi::FAUDIO_E_INVALID_ARG));
        }
        let mut voice = std::ptr::null_mut();
        // SAFETY: a live engine and a valid out pointer; no effect chain.
        check(unsafe {
            ffi::FAudio_CreateMasteringVoice(self.ptr(), &raw mut voice, channels, rate, flags, 0, std::ptr::null())
        })?;
        let raw = NonNull::new(voice).ok_or(Error(ffi::FAUDIO_E_FAIL))?;
        let inner = Arc::new(MasterInner { engine: self.clone(), raw, chain: Mutex::new(Vec::new()) });
        let format = platform::mix_format(self.ptr()).ok_or(Error(ffi::FAUDIO_E_FAIL))?;
        Ok(MasteringVoice { inner, format })
    }

    /// A source voice of `format` sending to the mastering voice
    /// (`FAudio_CreateSourceVoice`, no send list, no effect chain). The
    /// voice's callbacks always go to this module's trampolines, which
    /// release submitted buffers; `events` also receives them.
    ///
    /// The format must be one FAudio decodes (PCM, float, MS-ADPCM): FAudio
    /// asserts rather than fails on others, so the caller checks first
    /// (D549 item 4).
    pub fn create_source_voice(
        &self,
        format: &SourceFormat,
        flags: u32,
        max_frequency_ratio: f32,
        events: Option<(VoiceSink, u64)>,
    ) -> Result<SourceVoice, Error> {
        self.create_source_voice_with(format, flags, max_frequency_ratio, events, Sends::Default)
    }

    /// [`Self::create_source_voice_with`] without an effect chain.
    pub fn create_source_voice_with(
        &self,
        format: &SourceFormat,
        flags: u32,
        max_frequency_ratio: f32,
        events: Option<(VoiceSink, u64)>,
        sends: Sends,
    ) -> Result<SourceVoice, Error> {
        self.create_source_voice_chained(format, flags, max_frequency_ratio, events, sends, &[])
    }

    /// [`Self::create_source_voice`] with an explicit send list (the
    /// mastering voice, `FAudio`'s default, a NULL list, or a list) and an
    /// effect chain (empty: none) whose channel rules the caller checked
    /// (FAudio ignores its own SetEffectChain failure at creation, D560
    /// item 4).
    pub fn create_source_voice_chained(
        &self,
        format: &SourceFormat,
        flags: u32,
        max_frequency_ratio: f32,
        events: Option<(VoiceSink, u64)>,
        sends: Sends,
        chain: &[ChainEntry],
    ) -> Result<SourceVoice, Error> {
        let mut slot = Box::new(VoiceSlot { table: VOICE_TABLE, sink: events, held: Mutex::new(VecDeque::new()) });
        let mut voice = std::ptr::null_mut();
        let list = SendList::new(self, &sends)?;
        let effects = fx::ChainList::new(chain);
        // SAFETY: a live engine; `format` holds a whole WAVEFORMATEX with its
        // cbSize extension (checked by SourceFormat), which FAudio copies;
        // the callback slot is boxed and outlives the voice (SourceVoice's
        // Drop destroys the voice before the slot); the send list is NULL or
        // a list of live voices of this engine that lives across the call
        // (FAudio copies it), whose targets the voice then keeps; the chain
        // is NULL or live effects FAudio AddRefs.
        check(unsafe {
            ffi::FAudio_CreateSourceVoice(
                self.ptr(),
                &raw mut voice,
                format.0.as_ptr().cast(),
                flags,
                max_frequency_ratio,
                &raw mut slot.table,
                list.ptr(),
                effects.ptr(),
            )
        })?;
        let raw = NonNull::new(voice).ok_or(Error(ffi::FAUDIO_E_FAIL))?;
        Ok(SourceVoice {
            engine: self.clone(),
            raw,
            slot,
            submit: Mutex::new(()),
            sends: Mutex::new(sends.targets()),
            chain: Mutex::new(chain.iter().map(|e| e.effect.clone()).collect()),
        })
    }

    /// A submix voice (`FAudio_CreateSubmixVoice`, no effect chain): 1 to
    /// 64 channels, 1000 to 200000 Hz (FAudio sizes its buffers from them).
    pub fn create_submix_voice(
        &self,
        channels: u32,
        rate: u32,
        flags: u32,
        stage: u32,
        sends: Sends,
    ) -> Result<SubmixVoice, Error> {
        self.create_submix_voice_chained(channels, rate, flags, stage, sends, &[])
    }

    /// [`Self::create_submix_voice`] with an effect chain (empty: none)
    /// whose channel rules the caller checked.
    pub fn create_submix_voice_chained(
        &self,
        channels: u32,
        rate: u32,
        flags: u32,
        stage: u32,
        sends: Sends,
        chain: &[ChainEntry],
    ) -> Result<SubmixVoice, Error> {
        if !(1..=ffi::FAUDIO_MAX_AUDIO_CHANNELS).contains(&channels)
            || !(ffi::FAUDIO_MIN_SAMPLE_RATE..=ffi::FAUDIO_MAX_SAMPLE_RATE).contains(&rate)
        {
            return Err(Error(ffi::FAUDIO_E_INVALID_ARG));
        }
        let mut voice = std::ptr::null_mut();
        let list = SendList::new(self, &sends)?;
        let effects = fx::ChainList::new(chain);
        // SAFETY: a live engine and a valid out pointer; the send list and
        // the chain as in create_source_voice_chained.
        check(unsafe {
            ffi::FAudio_CreateSubmixVoice(
                self.ptr(),
                &raw mut voice,
                channels,
                rate,
                flags,
                stage,
                list.ptr(),
                effects.ptr(),
            )
        })?;
        let raw = NonNull::new(voice).ok_or(Error(ffi::FAUDIO_E_FAIL))?;
        Ok(SubmixVoice {
            engine: self.clone(),
            raw,
            sends: Mutex::new(sends.targets()),
            chain: Mutex::new(chain.iter().map(|e| e.effect.clone()).collect()),
        })
    }
}

/// The FAudio send list of a [`Sends`], alive while FAudio reads it.
struct SendList {
    descriptors: Vec<ffi::FAudioSendDescriptor>,
    list: ffi::FAudioVoiceSends,
    default: bool,
}

impl SendList {
    /// Every target must be a voice of `engine`.
    fn new(engine: &Engine, sends: &Sends) -> Result<SendList, Error> {
        let (default, items): (bool, &[SendTo]) = match sends {
            Sends::Default => (true, &[]),
            Sends::None => (false, &[]),
            Sends::List(l) => (false, l),
        };
        if items.iter().any(|s| s.target.engine().ptr() != engine.ptr()) {
            return Err(Error(ffi::FAUDIO_E_INVALID_ARG));
        }
        let mut descriptors: Vec<ffi::FAudioSendDescriptor> = items
            .iter()
            .map(|s| ffi::FAudioSendDescriptor { Flags: s.flags, pOutputVoice: s.target.raw().as_ptr() })
            .collect();
        let count = u32::try_from(descriptors.len()).map_err(|_| Error(ffi::FAUDIO_E_INVALID_ARG))?;
        let list = ffi::FAudioVoiceSends { SendCount: count, pSends: descriptors.as_mut_ptr() };
        Ok(SendList { descriptors, list, default })
    }

    fn ptr(&self) -> *const ffi::FAudioVoiceSends {
        debug_assert_eq!(self.list.SendCount as usize, self.descriptors.len());
        if self.default { std::ptr::null() } else { &raw const self.list }
    }
}

/// A send target: the mastering voice or a submix voice. A voice that
/// sends to a target holds one, which keeps the target's FAudio voice.
#[derive(Clone, Debug)]
pub enum Target {
    Master(MasterControl),
    Submix(Arc<SubmixVoice>),
}

impl Target {
    fn raw(&self) -> NonNull<ffi::FAudioVoice> {
        match self {
            Target::Master(m) => m.0.raw,
            Target::Submix(s) => s.raw,
        }
    }

    fn engine(&self) -> &Engine {
        match self {
            Target::Master(m) => &m.0.engine,
            Target::Submix(s) => &s.engine,
        }
    }

    /// Is this `other`'s voice?
    pub fn same(&self, other: &Target) -> bool {
        self.raw() == other.raw()
    }
}

/// One send: its target and `FAUDIO_SEND_*` flags.
#[derive(Clone, Debug)]
pub struct SendTo {
    pub target: Target,
    pub flags: u32,
}

/// What a voice's input level, filter and matrix calls use (sealed: only
/// this module's voices).
mod sealed {
    pub trait Raw {
        fn raw_voice(&self) -> std::ptr::NonNull<super::ffi::FAudioVoice>;
        /// The voice's sends, `None` for the mastering voice.
        fn send_targets(&self) -> Option<Vec<super::Target>>;
        /// The voice's effect chain, as FAudio has it.
        fn chain(&self) -> &std::sync::Mutex<Vec<super::Fapo>>;
    }
}

/// `FAudioFilterParameters` with a type FAudio's filter has (0 to 3).
fn faudio_filter(p: ffi::FAudioFilterParameters) -> Result<ffi::FAudioFilterParameters, Error> {
    if (0..=3).contains(&{ p.Type }) { Ok(p) } else { Err(Error(ffi::FAUDIO_E_INVALID_ARG)) }
}

/// The calls of every voice kind (FAudioVoice_*).
pub trait Voice: sealed::Raw {
    /// `FAudioVoice_GetVoiceDetails`.
    fn details(&self) -> ffi::FAudioVoiceDetails {
        let mut d = ffi::FAudioVoiceDetails { CreationFlags: 0, ActiveFlags: 0, InputChannels: 0, InputSampleRate: 0 };
        // SAFETY: a live voice (the sealed implementors keep it while
        // borrowed) and a valid out structure.
        unsafe { ffi::FAudioVoice_GetVoiceDetails(self.raw_voice().as_ptr(), &raw mut d) };
        d
    }

    /// `FAudioVoice_SetVolume`.
    fn set_volume(&self, volume: f32, operation_set: u32) -> Result<(), Error> {
        // SAFETY: a live voice.
        check(unsafe { ffi::FAudioVoice_SetVolume(self.raw_voice().as_ptr(), volume, operation_set) })
    }

    /// `FAudioVoice_GetVolume`: the volume in effect.
    fn volume(&self) -> f32 {
        let mut v = 0.0f32;
        // SAFETY: a live voice and a valid out pointer.
        unsafe { ffi::FAudioVoice_GetVolume(self.raw_voice().as_ptr(), &raw mut v) };
        v
    }

    /// `FAudioVoice_SetChannelVolumes` with one level per input channel.
    fn set_channel_volumes(&self, volumes: &[f32], operation_set: u32) -> Result<(), Error> {
        if volumes.len() != self.details().InputChannels as usize || self.send_targets().is_none() {
            return Err(Error(ffi::FAUDIO_E_INVALID_CALL));
        }
        // SAFETY: a live source or submix voice; `volumes` holds the voice's
        // channel count of levels, which FAudio copies.
        check(unsafe {
            ffi::FAudioVoice_SetChannelVolumes(
                self.raw_voice().as_ptr(),
                volumes.len() as u32,
                volumes.as_ptr(),
                operation_set,
            )
        })
    }

    /// `FAudioVoice_GetChannelVolumes`: one level per input channel, in
    /// effect.
    fn channel_volumes(&self) -> Vec<f32> {
        let n = self.details().InputChannels;
        let mut v = vec![0.0f32; n as usize];
        // SAFETY: a live voice and room for its channel count of levels.
        unsafe { ffi::FAudioVoice_GetChannelVolumes(self.raw_voice().as_ptr(), n, v.as_mut_ptr()) };
        v
    }

    /// The index of `dest` among this voice's sends.
    #[doc(hidden)]
    fn send_index(&self, dest: &Target) -> Result<(), Error> {
        match self.send_targets() {
            Some(t) if t.iter().any(|x| x.same(dest)) => Ok(()),
            _ => Err(Error(ffi::FAUDIO_E_INVALID_CALL)),
        }
    }

    /// `FAudioVoice_SetOutputMatrix` to `dest`, one of this voice's sends:
    /// `levels` holds input channels × the destination's channels.
    fn set_output_matrix(&self, dest: &Target, levels: &[f32], operation_set: u32) -> Result<(), Error> {
        self.send_index(dest)?;
        let (src, dst) = (self.details().InputChannels, dest_channels(dest));
        if levels.len() != (src * dst) as usize {
            return Err(Error(ffi::FAUDIO_E_INVALID_CALL));
        }
        // SAFETY: a live voice and a live send target of it (held by the
        // voice); the matrix's size is the channel counts', which FAudio
        // copies (or checks again when a deferred set is applied).
        check(unsafe {
            ffi::FAudioVoice_SetOutputMatrix(
                self.raw_voice().as_ptr(),
                dest.raw().as_ptr(),
                src,
                dst,
                levels.as_ptr(),
                operation_set,
            )
        })
    }

    /// `FAudioVoice_GetOutputMatrix` to `dest`, one of this voice's sends:
    /// the matrix in effect.
    fn output_matrix(&self, dest: &Target) -> Result<Vec<f32>, Error> {
        self.send_index(dest)?;
        let (src, dst) = (self.details().InputChannels, dest_channels(dest));
        let mut m = vec![0.0f32; (src * dst) as usize];
        // SAFETY: as in set_output_matrix; FAudio asserts the counts, which
        // are the voices' own.
        unsafe {
            ffi::FAudioVoice_GetOutputMatrix(self.raw_voice().as_ptr(), dest.raw().as_ptr(), src, dst, m.as_mut_ptr())
        };
        Ok(m)
    }

    /// `FAudioVoice_SetFilterParameters` (types 0 to 3 only: FAudio's).
    fn set_filter(&self, p: ffi::FAudioFilterParameters, operation_set: u32) -> Result<(), Error> {
        let p = faudio_filter(p)?;
        // SAFETY: a live voice; FAudio copies the parameters.
        check(unsafe { ffi::FAudioVoice_SetFilterParameters(self.raw_voice().as_ptr(), &raw const p, operation_set) })
    }

    /// `FAudioVoice_GetFilterParameters`: the parameters in effect.
    fn filter(&self) -> ffi::FAudioFilterParameters {
        let mut p = ffi::FAudioFilterParameters { Type: 0, Frequency: 1.0, OneOverQ: 1.0 };
        // SAFETY: a live voice and a valid out structure.
        unsafe { ffi::FAudioVoice_GetFilterParameters(self.raw_voice().as_ptr(), &raw mut p) };
        p
    }

    /// `FAudioVoice_SetOutputFilterParameters` on the send to `dest`.
    fn set_output_filter(
        &self,
        dest: &Target,
        p: ffi::FAudioFilterParameters,
        operation_set: u32,
    ) -> Result<(), Error> {
        self.send_index(dest)?;
        let p = faudio_filter(p)?;
        // SAFETY: a live voice and a live send target of it; FAudio copies
        // the parameters.
        check(unsafe {
            ffi::FAudioVoice_SetOutputFilterParameters(
                self.raw_voice().as_ptr(),
                dest.raw().as_ptr(),
                &raw const p,
                operation_set,
            )
        })
    }

    /// `FAudioVoice_GetOutputFilterParameters` of the send to `dest`.
    fn output_filter(&self, dest: &Target) -> Result<ffi::FAudioFilterParameters, Error> {
        self.send_index(dest)?;
        let mut p = ffi::FAudioFilterParameters { Type: 0, Frequency: 1.0, OneOverQ: 1.0 };
        // SAFETY: as in set_output_filter, with a valid out structure.
        unsafe {
            ffi::FAudioVoice_GetOutputFilterParameters(self.raw_voice().as_ptr(), dest.raw().as_ptr(), &raw mut p)
        };
        Ok(p)
    }

    /// `FAudioVoice_SetEffectChain` (empty: none). The caller has checked
    /// the chain's channel rules and that the output channel count stays
    /// (FAudio's own checks are asserts).
    fn set_effect_chain(&self, chain: &[ChainEntry]) -> Result<(), Error> {
        let list = fx::ChainList::new(chain);
        let mut held = self.chain().lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: a live voice; the chain is NULL or live effects FAudio
        // AddRefs (and locks for the voice's format).
        check(unsafe { ffi::FAudioVoice_SetEffectChain(self.raw_voice().as_ptr(), list.ptr()) })?;
        let old = std::mem::replace(&mut *held, chain.iter().map(|e| e.effect.clone()).collect());
        drop(held);
        drop(old);
        Ok(())
    }

    /// The chain's effects.
    fn effects(&self) -> Vec<Fapo> {
        self.chain().lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// `FAudioVoice_EnableEffect` or `FAudioVoice_DisableEffect`; an index
    /// past the chain is `FAUDIO_E_INVALID_CALL`.
    fn enable_effect(&self, index: u32, enabled: bool, operation_set: u32) -> Result<(), Error> {
        let held = self.chain().lock().unwrap_or_else(PoisonError::into_inner);
        if index as usize >= held.len() {
            return Err(Error(ffi::FAUDIO_E_INVALID_CALL));
        }
        let raw = self.raw_voice().as_ptr();
        check(if enabled {
            // SAFETY: a live voice and an index inside its chain.
            unsafe { ffi::FAudioVoice_EnableEffect(raw, index, operation_set) }
        } else {
            // SAFETY: as above.
            unsafe { ffi::FAudioVoice_DisableEffect(raw, index, operation_set) }
        })
    }

    /// `FAudioVoice_GetEffectState`; `None` past the chain.
    fn effect_state(&self, index: u32) -> Option<bool> {
        let held = self.chain().lock().unwrap_or_else(PoisonError::into_inner);
        if index as usize >= held.len() {
            return None;
        }
        let mut on = 0i32;
        // SAFETY: a live voice, an index inside its chain, an out pointer.
        unsafe { ffi::FAudioVoice_GetEffectState(self.raw_voice().as_ptr(), index, &raw mut on) };
        Some(on != 0)
    }

    /// `FAudioVoice_SetEffectParameters` of exactly the effect's parameter
    /// size (FAudio later copies the given size into the effect's block).
    fn set_effect_parameters(&self, index: u32, params: &[u8], operation_set: u32) -> Result<(), Error> {
        let held = self.chain().lock().unwrap_or_else(PoisonError::into_inner);
        match held.get(index as usize) {
            Some(f) if f.kind().param_size() == params.len() && f.kind() != FapoKind::VolumeMeter => {}
            _ => return Err(Error(ffi::FAUDIO_E_INVALID_CALL)),
        }
        // SAFETY: a live voice, an index inside its chain and a block of the
        // effect's parameter size, which FAudio copies.
        check(unsafe {
            ffi::FAudioVoice_SetEffectParameters(
                self.raw_voice().as_ptr(),
                index,
                params.as_ptr().cast(),
                params.len() as u32,
                operation_set,
            )
        })
    }
}

fn dest_channels(t: &Target) -> u32 {
    match t {
        Target::Master(m) => m.details().InputChannels,
        Target::Submix(s) => s.details().InputChannels,
    }
}

/// `FAudioVoice_SetOutputVoices` on `raw`, whose held targets are `held`;
/// the old targets are released after FAudio no longer sends to them.
fn set_output_voices(
    engine: &Engine,
    raw: NonNull<ffi::FAudioVoice>,
    held: &Mutex<Vec<Target>>,
    sends: Sends,
) -> Result<(), Error> {
    let list = SendList::new(engine, &sends)?;
    let mut h = held.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: a live source or submix voice; the list's targets are live
    // voices of its engine, which FAudio copies and the voice then holds.
    check(unsafe { ffi::FAudioVoice_SetOutputVoices(raw.as_ptr(), list.ptr()) })?;
    let old = std::mem::replace(&mut *h, sends.targets());
    drop(h);
    drop(old);
    Ok(())
}

/// A voice's sends.
#[derive(Clone, Debug)]
pub enum Sends {
    /// FAudio's default: the mastering voice (a NULL send list).
    Default,
    /// An empty send list: the voice is processed but sends nowhere.
    None,
    /// These targets, which the voice keeps alive.
    List(Vec<SendTo>),
}

impl Sends {
    fn targets(&self) -> Vec<Target> {
        match self {
            Sends::List(l) => l.iter().map(|s| s.target.clone()).collect(),
            _ => Vec::new(),
        }
    }
}

/// The mastering voice's FAudio voice, shared by its pass owner
/// ([`MasteringVoice`]), its [`MasterControl`]s and the voices that send to
/// it; destroyed when the last goes.
#[derive(Debug)]
pub struct MasterInner {
    engine: Engine,
    raw: NonNull<ffi::FAudioVoice>,
    chain: Mutex<Vec<Fapo>>,
}

// SAFETY: as for `Raw`: FAudio's voice calls take the engine's locks.
unsafe impl Send for MasterInner {}
// SAFETY: as above.
unsafe impl Sync for MasterInner {}

impl Drop for MasterInner {
    fn drop(&mut self) {
        // SAFETY: a live voice of a live engine; no voice sends to it (each
        // would hold this). The safe variant refuses while another voice
        // still sends to it (FAudio's default sends hold nothing);
        // FAudio_Release then destroys it with the engine.
        let code = unsafe { ffi::FAudioVoice_DestroyVoiceSafeEXT(self.raw.as_ptr()) };
        if code != ffi::FAUDIO_OK {
            eprintln!("minwine: faudio: the mastering voice still has inputs ({code:#x}); FAudio_Release destroys it");
        }
    }
}

/// The mastering voice's calls (volume, details) from any thread, and a
/// send [`Target`]. Clones share the voice.
#[derive(Clone, Debug)]
pub struct MasterControl(Arc<MasterInner>);

impl sealed::Raw for MasterControl {
    fn raw_voice(&self) -> NonNull<ffi::FAudioVoice> {
        self.0.raw
    }
    fn send_targets(&self) -> Option<Vec<Target>> {
        None
    }
    fn chain(&self) -> &Mutex<Vec<Fapo>> {
        &self.0.chain
    }
}

impl Voice for MasterControl {}

/// The mastering voice, and the engine pass its owner runs.
#[derive(Debug)]
pub struct MasteringVoice {
    inner: Arc<MasterInner>,
    format: MixFormat,
}

impl MasteringVoice {
    /// The mix format FAudio got from the platform layer.
    pub fn format(&self) -> MixFormat {
        self.format
    }

    /// The voice's calls and send target, for other threads.
    pub fn control(&self) -> MasterControl {
        MasterControl(self.inner.clone())
    }

    /// Samples (frames × channels) in one pass's output.
    pub fn pass_len(&self) -> usize {
        self.format.quantum as usize * self.format.channels as usize
    }

    /// One engine pass (`FAudio_INTERNAL_UpdateEngine`) into `out`, which
    /// must hold exactly [`Self::pass_len`] interleaved float samples. `out`
    /// is zeroed first, so an engine that is stopped gives silence. The
    /// engine's and voices' callbacks run inside this call, on this thread.
    pub fn pass(&mut self, out: &mut [f32]) -> Result<(), Error> {
        if out.len() != self.pass_len() {
            return Err(Error(ffi::FAUDIO_E_INVALID_ARG));
        }
        out.fill(0.0);
        // SAFETY: the engine is live and has this mastering voice (which
        // `GenerateOutput` dereferences); `out` holds `updateSize` frames of
        // the mix format's channels, all FAudio writes.
        unsafe { ffi::FAudio_INTERNAL_UpdateEngine(self.inner.engine.ptr(), out.as_mut_ptr()) };
        Ok(())
    }

    /// `FAudioMasteringVoice_GetChannelMask`.
    pub fn channel_mask(&self) -> Result<u32, Error> {
        let mut mask = 0;
        // SAFETY: a live mastering voice and a valid out pointer.
        check(unsafe { ffi::FAudioMasteringVoice_GetChannelMask(self.inner.raw.as_ptr(), &raw mut mask) })?;
        Ok(mask)
    }
}

/// A submix voice.
pub struct SubmixVoice {
    engine: Engine,
    raw: NonNull<ffi::FAudioVoice>,
    /// The targets it sends to (kept alive while it does).
    sends: Mutex<Vec<Target>>,
    /// Its effect chain.
    chain: Mutex<Vec<Fapo>>,
}

impl fmt::Debug for SubmixVoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SubmixVoice").field("raw", &self.raw).finish_non_exhaustive()
    }
}

// SAFETY: as for `Raw`: FAudio's voice calls take the engine's locks; the
// send list is behind a mutex.
unsafe impl Send for SubmixVoice {}
// SAFETY: as above.
unsafe impl Sync for SubmixVoice {}

impl sealed::Raw for SubmixVoice {
    fn raw_voice(&self) -> NonNull<ffi::FAudioVoice> {
        self.raw
    }
    fn send_targets(&self) -> Option<Vec<Target>> {
        Some(self.sends.lock().unwrap_or_else(PoisonError::into_inner).clone())
    }
    fn chain(&self) -> &Mutex<Vec<Fapo>> {
        &self.chain
    }
}

impl Voice for SubmixVoice {}

impl SubmixVoice {
    /// `FAudioVoice_SetOutputVoices`.
    pub fn set_output_voices(&self, sends: Sends) -> Result<(), Error> {
        set_output_voices(&self.engine, self.raw, &self.sends, sends)
    }
}

impl Drop for SubmixVoice {
    fn drop(&mut self) {
        // SAFETY: a live submix voice; no voice sends to it (each would hold
        // an Arc of it). Its own targets are released after it.
        unsafe { ffi::FAudioVoice_DestroyVoice(self.raw.as_ptr()) };
    }
}

/// A source format: a WAVEFORMATEX and its `cbSize` extension bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceFormat(Vec<u8>);

impl SourceFormat {
    /// The format of `bytes` (WAVEFORMATEX, then `cbSize` bytes), or `None`
    /// when they are shorter than that. Extra bytes are dropped.
    pub fn from_bytes(bytes: &[u8]) -> Option<SourceFormat> {
        let cb = u16::from_le_bytes([*bytes.get(16)?, *bytes.get(17)?]);
        let len = 18 + usize::from(cb);
        bytes.get(..len).map(|b| SourceFormat(b.to_vec()))
    }

    /// Integer PCM (`WAVE_FORMAT_PCM`, `cbSize` 0).
    pub fn pcm(channels: u16, rate: u32, bits: u16) -> SourceFormat {
        let block = channels * (bits / 8);
        let mut b = Vec::with_capacity(18);
        b.extend_from_slice(&ffi::FAUDIO_FORMAT_PCM.to_le_bytes());
        b.extend_from_slice(&channels.to_le_bytes());
        b.extend_from_slice(&rate.to_le_bytes());
        b.extend_from_slice(&(rate * u32::from(block)).to_le_bytes());
        b.extend_from_slice(&block.to_le_bytes());
        b.extend_from_slice(&bits.to_le_bytes());
        b.extend_from_slice(&0u16.to_le_bytes());
        SourceFormat(b)
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// The part of an XAUDIO2_BUFFER besides its data and flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BufferRegion {
    pub play_begin: u32,
    pub play_length: u32,
    pub loop_begin: u32,
    pub loop_length: u32,
    pub loop_count: u32,
    /// The submitter's opaque `pContext`, reported back in buffer events.
    pub context: u64,
}

/// `FAudioSourceVoice_GetState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceState {
    pub current_context: u64,
    pub buffers_queued: u32,
    pub samples_played: u64,
}

/// FAudio's voice callback table first, so FAudio's callback pointer is
/// this slot's address.
#[repr(C)]
struct VoiceSlot {
    table: ffi::FAudioVoiceCallback,
    sink: Option<(VoiceSink, u64)>,
    /// Submitted buffers, oldest first: FAudio reads them in place until
    /// their OnBufferEnd (D551), which releases the oldest. FAudio ends
    /// buffers in submission order, flushed ones included.
    /// Guest buffers ([`SourceVoice::submit_guest`]) hold `None`: the
    /// program owns their data.
    held: Mutex<VecDeque<Option<Arc<[u8]>>>>,
}

impl VoiceSlot {
    fn send(&self, event: VoiceEvent) {
        if let Some((sink, user)) = self.sink {
            sink(user, event);
        }
    }
}

const VOICE_TABLE: ffi::FAudioVoiceCallback = ffi::FAudioVoiceCallback {
    OnBufferEnd: Some(voice_buffer_end),
    OnBufferStart: Some(voice_buffer_start),
    OnLoopEnd: Some(voice_loop_end),
    OnStreamEnd: Some(voice_stream_end),
    OnVoiceError: Some(voice_error),
    OnVoiceProcessingPassEnd: Some(voice_pass_end),
    OnVoiceProcessingPassStart: Some(voice_pass_start),
};

/// The slot behind FAudio's callback pointer.
///
/// # Safety
///
/// `cb` is the table of a live `VoiceSlot` (FAudio passes back the pointer
/// the voice was created with, and the slot outlives the voice).
unsafe fn voice_slot<'a>(cb: *mut ffi::FAudioVoiceCallback) -> &'a VoiceSlot {
    // SAFETY: the caller's contract; the table is the slot's first field.
    unsafe { &*cb.cast::<VoiceSlot>() }
}

unsafe extern "C" fn voice_buffer_end(cb: *mut ffi::FAudioVoiceCallback, context: *mut c_void) {
    // SAFETY: FAudio calls back with the voice's own table.
    let slot = unsafe { voice_slot(cb) };
    let done = slot.held.lock().unwrap_or_else(PoisonError::into_inner).pop_front();
    slot.send(VoiceEvent::BufferEnd { context: context as u64 });
    drop(done);
}

unsafe extern "C" fn voice_buffer_start(cb: *mut ffi::FAudioVoiceCallback, context: *mut c_void) {
    // SAFETY: as in voice_buffer_end.
    unsafe { voice_slot(cb) }.send(VoiceEvent::BufferStart { context: context as u64 });
}

unsafe extern "C" fn voice_loop_end(cb: *mut ffi::FAudioVoiceCallback, context: *mut c_void) {
    // SAFETY: as in voice_buffer_end.
    unsafe { voice_slot(cb) }.send(VoiceEvent::LoopEnd { context: context as u64 });
}

unsafe extern "C" fn voice_stream_end(cb: *mut ffi::FAudioVoiceCallback) {
    // SAFETY: as in voice_buffer_end.
    unsafe { voice_slot(cb) }.send(VoiceEvent::StreamEnd);
}

unsafe extern "C" fn voice_error(cb: *mut ffi::FAudioVoiceCallback, context: *mut c_void, error: u32) {
    // SAFETY: as in voice_buffer_end.
    unsafe { voice_slot(cb) }.send(VoiceEvent::Error { context: context as u64, error });
}

unsafe extern "C" fn voice_pass_end(cb: *mut ffi::FAudioVoiceCallback) {
    // SAFETY: as in voice_buffer_end.
    unsafe { voice_slot(cb) }.send(VoiceEvent::PassEnd);
}

unsafe extern "C" fn voice_pass_start(cb: *mut ffi::FAudioVoiceCallback, bytes_required: u32) {
    // SAFETY: as in voice_buffer_end.
    unsafe { voice_slot(cb) }.send(VoiceEvent::PassStart { bytes_required });
}

/// A source voice.
pub struct SourceVoice {
    engine: Engine,
    raw: NonNull<ffi::FAudioVoice>,
    slot: Box<VoiceSlot>,
    /// Orders submissions, so `slot.held` matches FAudio's queue.
    submit: Mutex<()>,
    /// The targets it sends to (kept alive while it does).
    sends: Mutex<Vec<Target>>,
    /// Its effect chain.
    chain: Mutex<Vec<Fapo>>,
}

impl sealed::Raw for SourceVoice {
    fn raw_voice(&self) -> NonNull<ffi::FAudioVoice> {
        self.raw
    }
    fn send_targets(&self) -> Option<Vec<Target>> {
        Some(self.sends.lock().unwrap_or_else(PoisonError::into_inner).clone())
    }
    fn chain(&self) -> &Mutex<Vec<Fapo>> {
        &self.chain
    }
}

impl Voice for SourceVoice {}

impl fmt::Debug for SourceVoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SourceVoice").field("engine", &self.engine).field("raw", &self.raw).finish_non_exhaustive()
    }
}

// SAFETY: as for `Raw`: FAudio's voice calls take the engine's locks; the
// slot's own state is behind a mutex.
unsafe impl Send for SourceVoice {}
// SAFETY: as above.
unsafe impl Sync for SourceVoice {}

impl SourceVoice {
    /// `FAudioSourceVoice_Start`.
    pub fn start(&self, flags: u32, operation_set: u32) -> Result<(), Error> {
        // SAFETY: a live source voice.
        check(unsafe { ffi::FAudioSourceVoice_Start(self.raw.as_ptr(), flags, operation_set) })
    }

    /// `FAudioSourceVoice_Stop`.
    pub fn stop(&self, flags: u32, operation_set: u32) -> Result<(), Error> {
        // SAFETY: a live source voice.
        check(unsafe { ffi::FAudioSourceVoice_Stop(self.raw.as_ptr(), flags, operation_set) })
    }

    /// `FAudioSourceVoice_SubmitSourceBuffer` of `data` (no WMA packet
    /// table). The voice keeps `data` until FAudio's OnBufferEnd for it, or
    /// until the voice is dropped.
    pub fn submit(&self, data: Arc<[u8]>, flags: u32, region: BufferRegion) -> Result<(), Error> {
        let bytes = u32::try_from(data.len()).map_err(|_| Error(ffi::FAUDIO_E_INVALID_ARG))?;
        let buffer = ffi::FAudioBuffer {
            Flags: flags,
            AudioBytes: bytes,
            pAudioData: data.as_ptr(),
            PlayBegin: region.play_begin,
            PlayLength: region.play_length,
            LoopBegin: region.loop_begin,
            LoopLength: region.loop_length,
            LoopCount: region.loop_count,
            pContext: region.context as *mut c_void,
        };
        let _order = self.submit.lock().unwrap_or_else(PoisonError::into_inner);
        self.slot.held.lock().unwrap_or_else(PoisonError::into_inner).push_back(Some(data));
        // SAFETY: a live source voice; FAudio copies the buffer description
        // and reads `pAudioData` in place, which `held` keeps alive until
        // its OnBufferEnd or the voice's destruction.
        let code = unsafe {
            ffi::FAudioSourceVoice_SubmitSourceBuffer(self.raw.as_ptr(), &raw const buffer, std::ptr::null())
        };
        if code != ffi::FAUDIO_OK {
            self.slot.held.lock().unwrap_or_else(PoisonError::into_inner).pop_back();
        }
        check(code)
    }

    /// `FAudioSourceVoice_SubmitSourceBuffer` of the program's own data,
    /// read in place (D551): `[address, address + bytes)` in the claimed
    /// guest range, which holds no Rust object. The caller has checked the
    /// range readable at submit with the guarded probe of D92; the program
    /// owns the data until the buffer's OnBufferEnd, as on Windows. A range
    /// outside the guest range, or empty, is `FAUDIO_E_INVALID_ARG`.
    pub fn submit_guest(&self, address: u64, bytes: u32, flags: u32, region: BufferRegion) -> Result<(), Error> {
        let (start, end) = crate::mm::guest_range().ok_or(Error(ffi::FAUDIO_E_INVALID_ARG))?;
        let last = address.checked_add(u64::from(bytes)).ok_or(Error(ffi::FAUDIO_E_INVALID_ARG))?;
        if bytes == 0 || address < start || last > end {
            return Err(Error(ffi::FAUDIO_E_INVALID_ARG));
        }
        let buffer = ffi::FAudioBuffer {
            Flags: flags,
            AudioBytes: bytes,
            pAudioData: address as *const u8,
            PlayBegin: region.play_begin,
            PlayLength: region.play_length,
            LoopBegin: region.loop_begin,
            LoopLength: region.loop_length,
            LoopCount: region.loop_count,
            pContext: region.context as *mut c_void,
        };
        let _order = self.submit.lock().unwrap_or_else(PoisonError::into_inner);
        self.slot.held.lock().unwrap_or_else(PoisonError::into_inner).push_back(None);
        // SAFETY: a live source voice; FAudio copies the description and
        // reads `pAudioData` in place, inside the engine pass, from guest
        // memory (checked above to lie in the claimed guest interval, where
        // no Rust object lives). The program keeps it valid until
        // OnBufferEnd (D551); a fault there is a guest fault in host code.
        let code = unsafe {
            ffi::FAudioSourceVoice_SubmitSourceBuffer(self.raw.as_ptr(), &raw const buffer, std::ptr::null())
        };
        if code != ffi::FAUDIO_OK {
            self.slot.held.lock().unwrap_or_else(PoisonError::into_inner).pop_back();
        }
        check(code)
    }

    /// `FAudioSourceVoice_Discontinuity`.
    pub fn discontinuity(&self) -> Result<(), Error> {
        // SAFETY: a live source voice.
        check(unsafe { ffi::FAudioSourceVoice_Discontinuity(self.raw.as_ptr()) })
    }

    /// `FAudioSourceVoice_GetFrequencyRatio`.
    pub fn frequency_ratio(&self) -> f32 {
        let mut r = 0.0f32;
        // SAFETY: a live source voice and a valid out pointer.
        unsafe { ffi::FAudioSourceVoice_GetFrequencyRatio(self.raw.as_ptr(), &raw mut r) };
        r
    }

    /// `FAudioSourceVoice_FlushSourceBuffers`: the flushed buffers end in
    /// the next pass (their OnBufferEnd is deferred there by FAudio).
    pub fn flush(&self) -> Result<(), Error> {
        // SAFETY: a live source voice.
        check(unsafe { ffi::FAudioSourceVoice_FlushSourceBuffers(self.raw.as_ptr()) })
    }

    /// `FAudioSourceVoice_ExitLoop`.
    pub fn exit_loop(&self, operation_set: u32) -> Result<(), Error> {
        // SAFETY: a live source voice.
        check(unsafe { ffi::FAudioSourceVoice_ExitLoop(self.raw.as_ptr(), operation_set) })
    }

    /// `FAudioVoice_SetOutputVoices`.
    pub fn set_output_voices(&self, sends: Sends) -> Result<(), Error> {
        set_output_voices(&self.engine, self.raw, &self.sends, sends)
    }

    /// `FAudioSourceVoice_SetSourceSampleRate` (1000 to 200000 Hz: FAudio
    /// asserts the range).
    pub fn set_source_sample_rate(&self, rate: u32) -> Result<(), Error> {
        if !(ffi::FAUDIO_MIN_SAMPLE_RATE..=ffi::FAUDIO_MAX_SAMPLE_RATE).contains(&rate) {
            return Err(Error(ffi::FAUDIO_E_INVALID_ARG));
        }
        // SAFETY: a live source voice.
        check(unsafe { ffi::FAudioSourceVoice_SetSourceSampleRate(self.raw.as_ptr(), rate) })
    }

    /// `FAudioSourceVoice_SetFrequencyRatio`.
    pub fn set_frequency_ratio(&self, ratio: f32, operation_set: u32) -> Result<(), Error> {
        // SAFETY: a live source voice.
        check(unsafe { ffi::FAudioSourceVoice_SetFrequencyRatio(self.raw.as_ptr(), ratio, operation_set) })
    }

    /// `FAudioSourceVoice_GetState` (`flags`: 0 or
    /// `FAUDIO_VOICE_NOSAMPLESPLAYED`).
    pub fn state(&self, flags: u32) -> VoiceState {
        let mut s =
            ffi::FAudioVoiceState { pCurrentBufferContext: std::ptr::null_mut(), BuffersQueued: 0, SamplesPlayed: 0 };
        // SAFETY: a live source voice and a valid out structure.
        unsafe { ffi::FAudioSourceVoice_GetState(self.raw.as_ptr(), &raw mut s, flags) };
        VoiceState {
            current_context: s.pCurrentBufferContext as u64,
            buffers_queued: s.BuffersQueued,
            samples_played: s.SamplesPlayed,
        }
    }

    /// Buffers this voice still keeps for FAudio.
    pub fn held_buffers(&self) -> usize {
        self.slot.held.lock().unwrap_or_else(PoisonError::into_inner).len()
    }
}

impl Drop for SourceVoice {
    fn drop(&mut self) {
        // SAFETY: a live source voice; no voice sends to a source voice, so
        // FAudio destroys it (waiting for a pass that is mixing it). After
        // this FAudio no longer reads the slot or the held buffers.
        unsafe { ffi::FAudioVoice_DestroyVoice(self.raw.as_ptr()) };
    }
}
