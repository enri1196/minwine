//! FAudio's effects (FAPOs) and F3DAudio (M9 Task 34, D560): owned effect
//! references, effect chains for voices, and X3DAudio's computation on
//! host copies.
//!
//! An [`Fapo`] owns one reference to an FAudio effect; a chain given to a
//! voice is AddRef'd by FAudio itself (`FAudio_INTERNAL_AllocEffectChain`)
//! and released when the chain or the voice goes. The callers check what
//! FAudio would assert on or index out of bounds (an effect index, a
//! parameter size, a chain's channel counts, X3DAudio's counts) before any
//! call here: FAudio's Release build compiles its asserts out.

use std::ffi::c_void;
use std::ptr::NonNull;

use super::{Error, check, ffi};

/// One reference to an FAudio effect.
#[derive(Debug)]
pub struct Fapo(NonNull<ffi::FAPO>, FapoKind);

/// Which FAudio effect an [`Fapo`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FapoKind {
    /// `FAudioCreateReverb9`.
    Reverb9,
    /// `FAudioCreateReverb`.
    Reverb,
    VolumeMeter,
    Fx(FxClass),
}

impl FapoKind {
    /// The size of FAudio's parameter block for the effect.
    pub fn param_size(self) -> usize {
        match self {
            FapoKind::Reverb9 => size_of::<ffi::FAudioFXReverbParameters9>(),
            FapoKind::Reverb => size_of::<ffi::FAudioFXReverbParameters>(),
            FapoKind::VolumeMeter => size_of::<ffi::FAudioFXVolumeMeterLevels>(),
            FapoKind::Fx(FxClass::Eq) => size_of::<ffi::FAPOFXEQParameters>(),
            FapoKind::Fx(FxClass::MasteringLimiter) => size_of::<ffi::FAPOFXMasteringLimiterParameters>(),
            FapoKind::Fx(FxClass::Reverb) => size_of::<ffi::FAPOFXReverbParameters>(),
            FapoKind::Fx(FxClass::Echo) => size_of::<ffi::FAPOFXEchoParameters>(),
        }
    }
}

/// The most channels a volume meter is locked for (XAudio2's limit).
const METER_MAX_CHANNELS: usize = 64;

// SAFETY: FAudio's effects are made to be called from the engine pass and
// from the program's threads at once (FAPOBase's parameter blocks are
// triple-buffered for that); the reference count is atomic in FAPOBase.
unsafe impl Send for Fapo {}
// SAFETY: as above.
unsafe impl Sync for Fapo {}

/// CreateFX's four classes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FxClass {
    Eq,
    MasteringLimiter,
    Reverb,
    Echo,
}

impl Fapo {
    fn made(code: u32, raw: *mut ffi::FAPO, kind: FapoKind) -> Result<Fapo, Error> {
        check(code)?;
        NonNull::new(raw).map(|p| Fapo(p, kind)).ok_or(Error(ffi::FAUDIO_E_FAIL))
    }

    pub fn kind(&self) -> FapoKind {
        self.1
    }

    /// `FAudioCreateReverb9` (XAudio2 2.9's reverb).
    pub fn reverb9() -> Result<Fapo, Error> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: a valid out pointer; flags 0.
        let code = unsafe { ffi::FAudioCreateReverb9(&raw mut raw, 0) };
        Fapo::made(code, raw, FapoKind::Reverb9)
    }

    /// `FAudioCreateReverb` (2.8's parameters).
    pub fn reverb() -> Result<Fapo, Error> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: as in reverb9.
        let code = unsafe { ffi::FAudioCreateReverb(&raw mut raw, 0) };
        Fapo::made(code, raw, FapoKind::Reverb)
    }

    /// `FAudioCreateVolumeMeter`.
    pub fn volume_meter() -> Result<Fapo, Error> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: as in reverb9.
        let code = unsafe { ffi::FAudioCreateVolumeMeter(&raw mut raw, 0) };
        Fapo::made(code, raw, FapoKind::VolumeMeter)
    }

    /// `FAPOFX_CreateFX` with `init` as the initial parameters, which must
    /// be exactly the class's parameter size (FAudio copies the given size
    /// into a block of that size).
    pub fn fx(class: FxClass, init: Option<&[u8]>) -> Result<Fapo, Error> {
        let (clsid, size) = match class {
            // FAudio's constant GUIDs (`&raw const` of a static is safe).
            FxClass::Eq => (&raw const ffi::FAPOFX_CLSID_FXEQ, size_of::<ffi::FAPOFXEQParameters>()),
            FxClass::MasteringLimiter => {
                (&raw const ffi::FAPOFX_CLSID_FXMasteringLimiter, size_of::<ffi::FAPOFXMasteringLimiterParameters>())
            }
            FxClass::Reverb => (&raw const ffi::FAPOFX_CLSID_FXReverb, size_of::<ffi::FAPOFXReverbParameters>()),
            FxClass::Echo => (&raw const ffi::FAPOFX_CLSID_FXEcho, size_of::<ffi::FAPOFXEchoParameters>()),
        };
        let init = init.filter(|b| b.len() == size);
        let (data, bytes) = init.map_or((std::ptr::null(), 0), |b| (b.as_ptr().cast::<c_void>(), b.len() as u32));
        let mut raw = std::ptr::null_mut();
        // SAFETY: one of FAudio's CLSIDs, a valid out pointer, and NULL or
        // exactly the class's parameter block.
        let code = unsafe { ffi::FAPOFX_CreateFX(clsid, &raw mut raw, data, bytes) };
        Fapo::made(code, raw, FapoKind::Fx(class))
    }

    pub(super) fn raw(&self) -> *mut ffi::FAPO {
        self.0.as_ptr()
    }

    fn table(&self) -> ffi::FAPO {
        // SAFETY: a live effect: its function table is its first member.
        unsafe { *self.0.as_ptr() }
    }

    /// `GetParameters`: the parameters as of the last Process, the
    /// effect's parameter size (not the volume meter's: [`Self::meter_levels`]).
    pub fn parameters(&self) -> Vec<u8> {
        let mut out = vec![0u8; self.1.param_size()];
        if self.1 == FapoKind::VolumeMeter {
            return out;
        }
        if let Some(f) = self.table().GetParameters {
            // SAFETY: a live effect; `out` is writable for its length, the
            // effect's parameter size.
            unsafe { f(self.raw().cast(), out.as_mut_ptr().cast(), out.len() as u32) };
        }
        out
    }

    /// `SetParameters` of exactly the effect's parameter size (refused
    /// otherwise, and on the volume meter, whose block holds FAudio's own
    /// level arrays).
    pub fn set_parameters(&self, params: &[u8]) -> Result<(), Error> {
        if params.len() != self.1.param_size() || self.1 == FapoKind::VolumeMeter {
            return Err(Error(ffi::FAUDIO_E_INVALID_ARG));
        }
        if let Some(f) = self.table().SetParameters {
            // SAFETY: a live effect; `params` is its parameter size.
            unsafe { f(self.raw().cast(), params.as_ptr().cast(), params.len() as u32) };
        }
        Ok(())
    }

    /// The volume meter's levels as of its last Process: the first
    /// `channels` (the count it is locked for) of each; `None` for another
    /// effect.
    pub fn meter_levels(&self, channels: u32) -> Option<(Vec<f32>, Vec<f32>)> {
        if self.1 != FapoKind::VolumeMeter || channels as usize > METER_MAX_CHANNELS {
            return None;
        }
        // FAudio copies the count the meter is locked for, at most 64.
        let (mut peak, mut rms) = (vec![0f32; METER_MAX_CHANNELS], vec![0f32; METER_MAX_CHANNELS]);
        let mut levels = ffi::FAudioFXVolumeMeterLevels {
            pPeakLevels: peak.as_mut_ptr(),
            pRMSLevels: rms.as_mut_ptr(),
            ChannelCount: channels,
        };
        if let Some(f) = self.table().GetParameters {
            // SAFETY: a live volume meter; the arrays hold 64 floats, the
            // most FAudio copies (a meter is locked for at most 64).
            unsafe {
                f(self.raw().cast(), (&raw mut levels).cast(), size_of::<ffi::FAudioFXVolumeMeterLevels>() as u32)
            };
        }
        peak.truncate(channels as usize);
        rms.truncate(channels as usize);
        Some((peak, rms))
    }
}

impl Clone for Fapo {
    fn clone(&self) -> Fapo {
        if let Some(f) = self.table().AddRef {
            // SAFETY: a live effect.
            unsafe { f(self.raw().cast()) };
        }
        Fapo(self.0, self.1)
    }
}

impl Drop for Fapo {
    fn drop(&mut self) {
        if let Some(f) = self.table().Release {
            // SAFETY: this owns one reference.
            unsafe { f(self.raw().cast()) };
        }
    }
}

/// One effect of a chain.
#[derive(Clone, Debug)]
pub struct ChainEntry {
    pub effect: Fapo,
    pub enabled: bool,
    pub output_channels: u32,
}

/// The FAudio chain of a list of entries, alive while FAudio reads it.
pub(super) struct ChainList {
    descriptors: Vec<ffi::FAudioEffectDescriptor>,
    chain: ffi::FAudioEffectChain,
}

impl ChainList {
    pub(super) fn new(entries: &[ChainEntry]) -> ChainList {
        let mut descriptors: Vec<ffi::FAudioEffectDescriptor> = entries
            .iter()
            .map(|e| ffi::FAudioEffectDescriptor {
                pEffect: e.effect.raw(),
                InitialState: i32::from(e.enabled),
                OutputChannels: e.output_channels,
            })
            .collect();
        let chain = ffi::FAudioEffectChain {
            EffectCount: descriptors.len() as u32,
            pEffectDescriptors: descriptors.as_mut_ptr(),
        };
        ChainList { descriptors, chain }
    }

    /// NULL for no effect (FAudio reads a count of 0 as one effect's
    /// worth when the voice exists).
    pub(super) fn ptr(&self) -> *const ffi::FAudioEffectChain {
        debug_assert_eq!(self.chain.EffectCount as usize, self.descriptors.len());
        if self.descriptors.is_empty() { std::ptr::null() } else { &raw const self.chain }
    }
}

/// X3DAudioCalculate's structures on the host: everything F3DAudio reads
/// or writes, the pointers inside pointing into this value's own vectors.
#[derive(Debug, Default)]
pub struct X3dInput {
    pub handle: [u8; ffi::F3DAUDIO_HANDLE_BYTESIZE],
    pub listener: Vec<u8>,
    pub listener_cone: Option<ffi::F3DAUDIO_CONE>,
    pub emitter: Vec<u8>,
    pub emitter_cone: Option<ffi::F3DAUDIO_CONE>,
    pub azimuths: Option<Vec<f32>>,
    /// The five curves (volume, LFE, LPF direct, LPF reverb, reverb).
    pub curves: [Option<Vec<ffi::F3DAUDIO_DISTANCE_CURVE_POINT>>; 5],
    pub flags: u32,
    pub src_channels: u32,
    pub dst_channels: u32,
    /// The matrix and delay times as the program had them (F3DAudio
    /// writes only what the flags ask for).
    pub matrix: Vec<f32>,
    pub delays: Option<Vec<f32>>,
    /// LPFDirectCoefficient to ListenerVelocityComponent as the program had
    /// them.
    pub values: [f32; 8],
}

/// What X3DAudioCalculate computed.
#[derive(Clone, Debug, PartialEq)]
pub struct X3dOutput {
    pub matrix: Vec<f32>,
    pub delays: Option<Vec<f32>>,
    /// LPFDirectCoefficient to ListenerVelocityComponent.
    pub values: [f32; 8],
}

/// `F3DAudioInitialize8` into a handle.
pub fn x3d_initialize(mask: u32, speed: f32) -> [u8; ffi::F3DAUDIO_HANDLE_BYTESIZE] {
    let mut h = [0u8; ffi::F3DAUDIO_HANDLE_BYTESIZE];
    // SAFETY: a 20-byte handle; F3DAudio writes exactly it.
    unsafe { ffi::F3DAudioInitialize8(mask, speed, h.as_mut_ptr()) };
    h
}

/// `F3DAudioCalculate` on `input`. The caller has checked the bounds
/// F3DAudio relies on (D560 item 6): the handle's configuration and count,
/// the emitter's channel count and azimuths, the curves' point counts, the
/// DSP settings' counts against the handle and the emitter, and the
/// matrix's and delays' lengths (`src * dst`, `dst`).
pub fn x3d_calculate(input: &mut X3dInput) -> Option<X3dOutput> {
    if input.listener.len() != size_of::<ffi::F3DAUDIO_LISTENER>()
        || input.emitter.len() != size_of::<ffi::F3DAUDIO_EMITTER>()
        || input.matrix.len() != (input.src_channels * input.dst_channels) as usize
        || input.delays.as_ref().is_some_and(|d| d.len() != input.dst_channels as usize)
    {
        return None;
    }
    // SAFETY: the byte vectors have the structures' sizes and every bit
    // pattern is valid for them (floats, integers, raw pointers, all
    // replaced below).
    let mut listener: ffi::F3DAUDIO_LISTENER = unsafe { std::ptr::read_unaligned(input.listener.as_ptr().cast()) };
    // SAFETY: as above.
    let mut emitter: ffi::F3DAUDIO_EMITTER = unsafe { std::ptr::read_unaligned(input.emitter.as_ptr().cast()) };
    listener.pCone = input.listener_cone.as_mut().map_or(std::ptr::null_mut(), |c| c as *mut _);
    emitter.pCone = input.emitter_cone.as_mut().map_or(std::ptr::null_mut(), |c| c as *mut _);
    emitter.pChannelAzimuths = input.azimuths.as_mut().map_or(std::ptr::null_mut(), |a| a.as_mut_ptr());
    let mut curves: Vec<Option<ffi::F3DAUDIO_DISTANCE_CURVE>> = input
        .curves
        .iter_mut()
        .map(|c| {
            c.as_mut().map(|p| ffi::F3DAUDIO_DISTANCE_CURVE { pPoints: p.as_mut_ptr(), PointCount: p.len() as u32 })
        })
        .collect();
    let mut curve = |i: usize| curves[i].as_mut().map_or(std::ptr::null_mut(), |c| c as *mut _);
    emitter.pVolumeCurve = curve(0);
    emitter.pLFECurve = curve(1);
    emitter.pLPFDirectCurve = curve(2);
    emitter.pLPFReverbCurve = curve(3);
    emitter.pReverbCurve = curve(4);
    let mut matrix = input.matrix.clone();
    let mut delays = input.delays.clone();
    let mut dsp = ffi::F3DAUDIO_DSP_SETTINGS {
        pMatrixCoefficients: matrix.as_mut_ptr(),
        pDelayTimes: delays.as_mut().map_or(std::ptr::null_mut(), |d| d.as_mut_ptr()),
        SrcChannelCount: input.src_channels,
        DstChannelCount: input.dst_channels,
        LPFDirectCoefficient: input.values[0],
        LPFReverbCoefficient: input.values[1],
        ReverbLevel: input.values[2],
        DopplerFactor: input.values[3],
        EmitterToListenerAngle: input.values[4],
        EmitterToListenerDistance: input.values[5],
        EmitterVelocityComponent: input.values[6],
        ListenerVelocityComponent: input.values[7],
    };
    // SAFETY: every pointer is NULL or into this function's or `input`'s
    // live buffers of the sizes F3DAudio uses for the checked counts.
    unsafe {
        ffi::F3DAudioCalculate(
            input.handle.as_ptr(),
            &raw const listener,
            &raw const emitter,
            input.flags,
            &raw mut dsp,
        )
    };
    let values = [
        dsp.LPFDirectCoefficient,
        dsp.LPFReverbCoefficient,
        dsp.ReverbLevel,
        dsp.DopplerFactor,
        dsp.EmitterToListenerAngle,
        dsp.EmitterToListenerDistance,
        dsp.EmitterVelocityComponent,
        dsp.ListenerVelocityComponent,
    ];
    Some(X3dOutput { matrix, delays, values })
}
