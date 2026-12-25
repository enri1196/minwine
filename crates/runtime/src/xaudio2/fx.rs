//! Operation 115's effects and X3DAudio (D560): the effect table, effect
//! chains, the effect calls on voices and on the effects themselves, and
//! X3DAudio's computation on host copies of the program's structures.
//!
//! An effect's entry owns one FAudio reference ([`Fapo`]); FAudio adds its
//! own while a chain holds the effect. The entry goes when the program's
//! last reference has gone and no chain holds it. One effect is in at most
//! one chain (D560 item 4). Every parameter block FAudio is given has the
//! effect's exact size; the volume meter's levels and X3DAudio's outputs
//! reach the program through the guarded copy only.

use guest_mem::{GuestMemoryExt, GuestPtr};
use nt_types::abi::{
    Plain, ReverbParameters, VolumeMeterLevels, X3dAudioCone, X3dAudioDistanceCurve, X3dAudioDistanceCurvePoint,
    X3dAudioDspSettings, X3dAudioEmitter, X3dAudioHandle, X3dAudioListener,
};
use nt_types::window::xaudio2::ChainEntry as ChainRecord;
use sys::faudio::ffi;
use sys::faudio::{ChainEntry, Fapo, FxClass, X3dInput};
use xaudio2::effect::{self, Kind};
use xaudio2::hr::{E_INVALIDARG, E_OUTOFMEMORY, S_OK, XAUDIO2_E_INVALID_CALL};
use xaudio2::x3d;

use super::{Answer, Env, Obj, XAudio2State, answer, done, fail, id};
use crate::dispatch::lock;

/// The most effects one chain has (a guard on the copy: XAudio2 sets none).
pub(super) const MAX_CHAIN: usize = 64;
/// `S_FALSE`: X3DAudioCalculate wrote nothing (D560 item 6).
const S_FALSE: u32 = 1;
/// The most volume meter levels GetEffectParameters writes:
/// `XAUDIO2_MAX_AUDIO_CHANNELS` (D563).
const MAX_METER_LEVELS: u32 = 64;

/// One of the DLL's effects.
pub(super) struct EffectEntry {
    fapo: Fapo,
    kind: Kind,
    /// The voice whose chain holds it, 0 when none.
    voice: u32,
    /// The program's last reference has gone.
    released: bool,
    /// 2.9's DisableLateField as set (FAudio's reverb has none).
    late_field: u32,
}

/// One effect of a voice's chain.
#[derive(Clone, Copy, Debug)]
pub(super) struct ChainSlot {
    pub(super) effect: u32,
    pub(super) kind: Kind,
    /// Its input channels (the meter's level count).
    pub(super) input: u32,
}

/// A chain as checked: the slots, the entries for FAudio and the output
/// channels.
pub(super) struct Chain {
    pub(super) slots: Vec<ChainSlot>,
    pub(super) entries: Vec<ChainEntry>,
    pub(super) output: u32,
}

fn floats(b: &[u8]) -> Vec<f32> {
    b.as_chunks::<4>().0.iter().map(|&c| f32::from_le_bytes(c)).collect()
}

fn float_bytes(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// The program's bytes at `at`, `n` of them (`None` when unreadable).
fn read(env: &Env, at: u64, n: usize) -> Option<Vec<u8>> {
    let mut b = vec![0u8; n];
    (at != 0 && env.mem.read(at, &mut b).is_ok()).then_some(b)
}

impl XAudio2State {
    /// `[kind, init*, init bytes]` (D560 item 1; FXEcho's FXECHO_INITDATA,
    /// D561).
    pub(super) fn effect_create(&self, a: &[u64; 12], env: &Env) -> Answer {
        let Some(kind) = Kind::from_code(a[1]) else { return fail(XAUDIO2_E_INVALID_CALL) };
        let init = (usize::try_from(a[3]).ok() == Some(kind.param_size()))
            .then(|| read(env, a[2], kind.param_size()))
            .flatten();
        let echo_init = (kind == Kind::Echo && a[3] >= 4).then(|| read(env, a[2], 4)).flatten();
        let echo = effect::echo_initial(echo_init.as_deref());
        let made = match kind {
            Kind::Reverb => Fapo::reverb9(),
            Kind::Reverb28 => Fapo::reverb(),
            Kind::VolumeMeter => Fapo::volume_meter(),
            Kind::Eq => Fapo::fx(FxClass::Eq, init.as_deref()),
            Kind::MasteringLimiter => Fapo::fx(FxClass::MasteringLimiter, init.as_deref()),
            Kind::FxReverb => Fapo::fx(FxClass::Reverb, init.as_deref()),
            Kind::Echo => Fapo::fx(FxClass::Echo, Some(&echo)),
        };
        let Ok(fapo) = made else { return fail(E_OUTOFMEMORY) };
        let mut effects = lock(&self.effects);
        let Some(eid) = effects.next_id() else { return fail(E_OUTOFMEMORY) };
        effects.insert_at(eid, EffectEntry { fapo, kind, voice: 0, released: false, late_field: 0 });
        Ok(answer(S_OK, eid))
    }

    /// `[effect]`: the program's last reference; high half the chains that
    /// still hold it.
    pub(super) fn effect_release(&self, a: &[u64; 12]) -> Answer {
        let mut effects = lock(&self.effects);
        let Some(e) = effects.get_mut(id(a[1])) else { return fail(XAUDIO2_E_INVALID_CALL) };
        e.released = true;
        let uses = u32::from(e.voice != 0);
        if uses == 0 {
            effects.remove(id(a[1]));
        }
        Ok(answer(S_OK, uses))
    }

    /// `[effect]`: high half the chains that hold it.
    pub(super) fn effect_uses(&self, a: &[u64; 12]) -> Answer {
        match lock(&self.effects).get(id(a[1])) {
            Some(e) => Ok(answer(S_OK, u32::from(e.voice != 0))),
            None => fail(XAUDIO2_E_INVALID_CALL),
        }
    }

    /// The effect's FAudio reference, kind, the meter's channels (its
    /// input in the chain that holds it, 0 when none) and 2.9's
    /// DisableLateField.
    fn effect_of(&self, eid: u32) -> Option<(Fapo, Kind, u32, u32)> {
        let (fapo, kind, voice, late) = {
            let effects = lock(&self.effects);
            let e = effects.get(eid)?;
            (e.fapo.clone(), e.kind, e.voice, e.late_field)
        };
        let channels = lock(&self.voices)
            .get(voice)
            .and_then(|v| v.chain.iter().find(|s| s.effect == eid).map(|s| s.input))
            .unwrap_or(0);
        Some((fapo, kind, channels, late))
    }

    /// GetEffectParameters' and IXAPOParameters::GetParameters' answer for
    /// effect `eid` into the program's `out` of `bytes` (D560 item 5).
    fn parameters_out(&self, eid: u32, out: u64, bytes: u64, env: &Env) -> Result<(), u32> {
        let (fapo, kind, channels, late) = self.effect_of(eid).ok_or(XAUDIO2_E_INVALID_CALL)?;
        let bytes = usize::try_from(bytes).map_err(|_| XAUDIO2_E_INVALID_CALL)?;
        if bytes == 0 {
            return Err(XAUDIO2_E_INVALID_CALL);
        }
        if kind == Kind::VolumeMeter {
            // Fewer bytes than XAUDIO2FX_VOLUMEMETER_LEVELS: S_OK and
            // nothing written (Windows answers S_OK from 1 byte, r4's probe
            // `fx-meter-param-sizes`; what it writes then is not observed,
            // D561).
            if bytes < size_of::<VolumeMeterLevels>() {
                return Ok(());
            }
            let l = (out != 0)
                .then(|| env.mem.read_pod(GuestPtr::<VolumeMeterLevels>::new(out)).ok())
                .flatten()
                .ok_or(E_INVALIDARG)?;
            // A ChannelCount other than the meter's is answered S_OK as on
            // Windows (r4 probe `fx-meter-levels-wrong-ch 0x0`, D561), and
            // that many levels are written, those past the meter's channels
            // 0 (r5 `followup-meter-2ch`, D563); at most
            // XAUDIO2_MAX_AUDIO_CHANNELS (minwine's bound, to check).
            if channels == 0 || l.channel_count == 0 {
                return Err(XAUDIO2_E_INVALID_CALL);
            }
            let (peak, rms) = fapo.meter_levels(channels).ok_or(XAUDIO2_E_INVALID_CALL)?;
            let n = l.channel_count.min(MAX_METER_LEVELS) as usize;
            for (at, mut v) in [(l.peak_levels, peak), (l.rms_levels, rms)] {
                v.resize(n, 0.0);
                if at != 0 && env.mem.write(at, &float_bytes(&v)).is_err() {
                    return Err(E_INVALIDARG);
                }
            }
            return Ok(());
        }
        let p = Self::current_parameters(&fapo, kind, late);
        let n = bytes.min(p.len());
        env.mem.write(out, &p[..n]).map_err(|_| E_INVALIDARG)
    }

    /// The program's parameter block for `kind` (D560 item 5, D561, D563),
    /// as FAudio's effect takes it, and 2.9's DisableLateField. A block
    /// shorter than the effect's is laid over `current` (Windows takes 11
    /// bytes of FXEcho's 12, r4's fixture `echo-set-size-11`); of a longer
    /// one the effect's own size is used (r5 `followup-echo-set-13 0x0`;
    /// the effects other than FXEcho to check); none is refused; the
    /// reverbs' fields are clamped into range. FXEcho's Delay is not held
    /// to its MaxDelay: Windows takes it and faults later (r4, r5), FAudio's
    /// echo has no delay line to overrun (D563).
    fn parameters_in(kind: Kind, at: u64, bytes: u64, current: &[u8], env: &Env) -> Result<(Vec<u8>, u32), u32> {
        let size = kind.param_size();
        let n = usize::try_from(bytes).ok().filter(|&n| n != 0).ok_or(XAUDIO2_E_INVALID_CALL)?.min(size);
        let given = read(env, at, n).ok_or(XAUDIO2_E_INVALID_CALL)?;
        let mut b = vec![0u8; size];
        let keep = current.len().min(size);
        b[..keep].copy_from_slice(&current[..keep]);
        b[..n].copy_from_slice(&given);
        effect::set_params(kind, &mut b)?;
        let late =
            if kind == Kind::Reverb { ReverbParameters::read_from(&b).map_or(0, |p| p.disable_late_field) } else { 0 };
        b.truncate(kind.faudio_param_size());
        Ok((b, late))
    }

    /// Effect `eid`'s current parameters as the program sees them (2.9's
    /// reverb with its DisableLateField).
    fn current_parameters(fapo: &Fapo, kind: Kind, late: u32) -> Vec<u8> {
        if kind == Kind::VolumeMeter {
            return Vec::new();
        }
        let mut p = fapo.parameters();
        if kind == Kind::Reverb {
            p.extend_from_slice(&late.to_le_bytes());
        }
        p
    }

    /// `[effect, out*, bytes]`.
    pub(super) fn effect_params_get(&self, a: &[u64; 12], env: &Env) -> Answer {
        done(self.parameters_out(id(a[1]), a[2], a[3], env))
    }

    /// `[effect, params*, bytes]`.
    pub(super) fn effect_params_set(&self, a: &[u64; 12], env: &Env) -> Answer {
        let Some((fapo, kind, _, late)) = self.effect_of(id(a[1])) else { return fail(XAUDIO2_E_INVALID_CALL) };
        let current = Self::current_parameters(&fapo, kind, late);
        let r = Self::parameters_in(kind, a[2], a[3], &current, env).and_then(|(b, late)| {
            fapo.set_parameters(&b).map_err(|_| XAUDIO2_E_INVALID_CALL)?;
            if let Some(e) = lock(&self.effects).get_mut(id(a[1])) {
                e.late_field = late;
            }
            Ok(())
        });
        done(r)
    }

    /// The chain at `at`, `count` [`ChainRecord`]s (D715) read in one
    /// guarded copy, for a voice of `channels` input channels at `rate`
    /// (D560 item 4).
    pub(super) fn read_chain(&self, env: &Env, at: u64, count: u64, channels: u32, rate: u32) -> Result<Chain, u32> {
        let n = usize::try_from(count).ok().filter(|&n| n <= MAX_CHAIN).ok_or(XAUDIO2_E_INVALID_CALL)?;
        if n == 0 {
            return Ok(Chain { slots: Vec::new(), entries: Vec::new(), output: channels });
        }
        let raw = read(env, at, size_of::<ChainRecord>() * n).ok_or(XAUDIO2_E_INVALID_CALL)?;
        let effects = lock(&self.effects);
        let mut slots = Vec::with_capacity(n);
        let mut entries = Vec::with_capacity(n);
        let mut input = channels;
        for c in raw.as_chunks::<{ size_of::<ChainRecord>() }>().0 {
            let Some(entry) = ChainRecord::read_from(c) else { return Err(XAUDIO2_E_INVALID_CALL) };
            let (eid, on, out) = (id(entry.effect), entry.initial_state, entry.output_channels);
            let e = effects.get(eid).filter(|e| !e.released).ok_or(XAUDIO2_E_INVALID_CALL)?;
            // One chain at a time, a voice's own current one included
            // (FAudio would lock the effect twice and unlock it after).
            if e.voice != 0 || slots.iter().any(|s: &ChainSlot| s.effect == eid) {
                return Err(XAUDIO2_E_INVALID_CALL);
            }
            let out = u32::try_from(out).map_err(|_| XAUDIO2_E_INVALID_CALL)?;
            let next = effect::effect_channels(e.kind, input, out, rate)?;
            slots.push(ChainSlot { effect: eid, kind: e.kind, input });
            entries.push(ChainEntry { effect: e.fapo.clone(), enabled: on as u32 != 0, output_channels: out });
            input = next;
        }
        Ok(Chain { slots, entries, output: input })
    }

    /// Link `chain`'s effects to voice `vid` and unlink its `old` ones,
    /// dropping those the program has released.
    pub(super) fn link_chain(&self, vid: u32, old: &[ChainSlot], new: &[ChainSlot]) {
        let mut effects = lock(&self.effects);
        for s in old {
            let gone = match effects.get_mut(s.effect) {
                Some(e) if e.voice == vid => {
                    e.voice = 0;
                    e.released
                }
                _ => false,
            };
            if gone {
                effects.remove(s.effect);
            }
        }
        for s in new {
            if let Some(e) = effects.get_mut(s.effect) {
                e.voice = vid;
            }
        }
    }

    /// `[voice, chain*, count]`: SetEffectChain (D560 item 4).
    pub(super) fn chain(&self, a: &[u64; 12], env: &Env) -> Answer {
        let vid = id(a[1]);
        let Some((obj, channels, rate, out_channels, old)) =
            lock(&self.voices).get(vid).map(|v| (v.obj.clone(), v.channels, v.rate, v.out_channels, v.chain.clone()))
        else {
            return fail(XAUDIO2_E_INVALID_CALL);
        };
        // An effect of the voice's current chain is refused too (D560 item
        // 4).
        let chain = match self.read_chain(env, a[2], a[3], channels, rate) {
            Ok(c) => c,
            Err(h) => return fail(h),
        };
        if chain.output != out_channels {
            if matches!(obj, Obj::Master(_)) {
                self.note(
                    "xaudio2-effects",
                    "restriction xaudio2-effects absent: a mastering voice's effect chain that changes its channel \
                     count (D560 item 4)",
                    env,
                );
            }
            return fail(XAUDIO2_E_INVALID_CALL);
        }
        if let Err(e) = obj.voice().set_effect_chain(&chain.entries) {
            return fail(e.0);
        }
        self.link_chain(vid, &old, &chain.slots);
        if let Some(v) = lock(&self.voices).get_mut(vid) {
            v.effects_on = chain.entries.iter().map(|c| c.enabled).collect();
            v.chain = chain.slots;
        }
        fail(S_OK)
    }

    /// Voice `vid` is gone: its chain's effects are free.
    pub(super) fn unchain(&self, vid: u32, chain: &[ChainSlot]) {
        self.link_chain(vid, chain, &[]);
    }

    /// Voice `v`'s object and chain slot `index`.
    fn slot(&self, v: u64, index: u64) -> Option<(Obj, ChainSlot)> {
        let voices = lock(&self.voices);
        let e = voices.get(id(v))?;
        let s = *e.chain.get(usize::try_from(index).ok()?)?;
        Some((e.obj.clone(), s))
    }

    /// `[voice, index, enable, operation set]`.
    pub(super) fn effect_enable(&self, a: &[u64; 12]) -> Answer {
        let Some((obj, _)) = self.slot(a[1], a[2]) else { return fail(XAUDIO2_E_INVALID_CALL) };
        done(
            xaudio2::voice::operation_set(a[4] as u32)
                .and_then(|()| obj.voice().enable_effect(a[2] as u32, a[3] != 0, a[4] as u32).map_err(|e| e.0)),
        )
    }

    /// `[voice, index]`: high half the BOOL, the state in effect at the
    /// last pass that processed the voice (r4's fixture `disabled 1` right
    /// after DisableEffect, D561).
    pub(super) fn effect_state(&self, a: &[u64; 12]) -> Answer {
        let on = lock(&self.voices)
            .get(id(a[1]))
            .and_then(|v| usize::try_from(a[2]).ok().and_then(|i| v.effects_on.get(i).copied()));
        match on {
            Some(on) => Ok(answer(S_OK, u32::from(on))),
            None => fail(XAUDIO2_E_INVALID_CALL),
        }
    }

    /// `[voice, index, params*, bytes, operation set]`.
    pub(super) fn effect_set(&self, a: &[u64; 12], env: &Env) -> Answer {
        let Some((obj, s)) = self.slot(a[1], a[2]) else { return fail(XAUDIO2_E_INVALID_CALL) };
        let current =
            self.effect_of(s.effect).map(|(f, k, _, l)| Self::current_parameters(&f, k, l)).unwrap_or_default();
        let r = xaudio2::voice::operation_set(a[5] as u32)
            .and_then(|()| Self::parameters_in(s.kind, a[3], a[4], &current, env))
            .and_then(|(b, late)| {
                obj.voice().set_effect_parameters(a[2] as u32, &b, a[5] as u32).map_err(|e| e.0)?;
                if let Some(e) = lock(&self.effects).get_mut(s.effect) {
                    e.late_field = late;
                }
                Ok(())
            });
        done(r)
    }

    /// `[voice, index, out*, bytes]`.
    pub(super) fn effect_get(&self, a: &[u64; 12], env: &Env) -> Answer {
        let Some((_, s)) = self.slot(a[1], a[2]) else { return fail(XAUDIO2_E_INVALID_CALL) };
        done(self.parameters_out(s.effect, a[3], a[4], env))
    }

    /// `[voice, index]`: high half the effect's kind (D1185).
    pub(super) fn effect_kind(&self, a: &[u64; 12]) -> Answer {
        let Some((_, s)) = self.slot(a[1], a[2]) else { return fail(XAUDIO2_E_INVALID_CALL) };
        Ok(answer(S_OK, s.kind.code() as u32))
    }

    /// `[mask, speed bits, out*]` (D560 item 6).
    pub(super) fn x3d_init(&self, a: &[u64; 12], env: &Env) -> Answer {
        let mask = a[1] as u32;
        // F3DAudio's 20 bytes (D717), with r1's channel count.
        let raw = sys::faudio::x3d_initialize(mask, f32::from_bits(a[2] as u32));
        let mut h = X3dAudioHandle::read_from(&raw).expect("the handle's bytes");
        h.channel_count = x3d::channel_count(mask);
        fail(if env.mem.write_pod(GuestPtr::new(a[3]), &h).is_ok() { S_OK } else { E_INVALIDARG })
    }

    /// `[handle*, listener*, emitter*, flags, dsp*]` (D560 item 6): S_OK
    /// with the outputs written, S_FALSE with nothing written.
    pub(super) fn x3d_calc(&self, a: &[u64; 12], env: &Env) -> Answer {
        match Self::x3d_input(a, env) {
            Some((mut input, matrix_at, delays_at)) => {
                let Some(out) = sys::faudio::x3d_calculate(&mut input) else { return fail(S_FALSE) };
                let flags = input.flags;
                let mut ok = true;
                if flags & x3d::X3DAUDIO_CALCULATE_MATRIX != 0 {
                    ok &= env.mem.write(matrix_at, &float_bytes(&out.matrix)).is_ok();
                }
                if let Some(d) = &out.delays
                    && delays_at != 0
                {
                    ok &= env.mem.write(delays_at, &float_bytes(d)).is_ok();
                }
                // The eight outputs, from LPFDirectCoefficient on.
                let outputs = guest_mem::field!(
                    GuestPtr::<X3dAudioDspSettings>::new(a[5]),
                    X3dAudioDspSettings.lpf_direct_coefficient
                );
                ok &= env.mem.write(outputs.addr(), &float_bytes(&out.values)).is_ok();
                fail(if ok { S_OK } else { E_INVALIDARG })
            }
            None => fail(S_FALSE),
        }
    }

    /// The host copies X3DAudioCalculate needs, with the bounds of D560
    /// item 6, and the program's matrix and delay arrays.
    fn x3d_input(a: &[u64; 12], env: &Env) -> Option<(X3dInput, u64, u64)> {
        let handle = read(env, a[1], X3dAudioHandle::SIZE)?;
        let h = X3dAudioHandle::read_from(&handle)?;
        let count = h.channel_count;
        if !x3d::handle_ok(h.speaker_mask, count) {
            return None;
        }
        let listener = read(env, a[2], size_of::<X3dAudioListener>())?;
        let emitter = read(env, a[3], size_of::<X3dAudioEmitter>())?;
        let dsp = read(env, a[5], size_of::<X3dAudioDspSettings>())?;
        let (l, em, d) = (
            X3dAudioListener::read_from(&listener)?,
            X3dAudioEmitter::read_from(&emitter)?,
            X3dAudioDspSettings::read_from(&dsp)?,
        );
        let flags = a[4] as u32;
        let cone = |at: u64| -> Option<Option<ffi::F3DAUDIO_CONE>> {
            if at == 0 {
                return Some(None);
            }
            let c = X3dAudioCone::read_from(&read(env, at, size_of::<X3dAudioCone>())?)?;
            Some(Some(ffi::F3DAUDIO_CONE {
                InnerAngle: c.inner_angle,
                OuterAngle: c.outer_angle,
                InnerVolume: c.inner_volume,
                OuterVolume: c.outer_volume,
                InnerLPF: c.inner_lpf,
                OuterLPF: c.outer_lpf,
                InnerReverb: c.inner_reverb,
                OuterReverb: c.outer_reverb,
            }))
        };
        let listener_cone = cone(l.cone)?;
        let emitter_cone = cone(em.cone)?;
        let channels = em.channel_count;
        if !(1..=x3d::MAX_CHANNELS).contains(&channels) {
            return None;
        }
        let az_at = em.channel_azimuths;
        let azimuths = if az_at == 0 {
            if channels > 1 {
                return None;
            }
            None
        } else {
            Some(floats(&read(env, az_at, 4 * channels as usize)?))
        };
        let mut curves: [Option<Vec<ffi::F3DAUDIO_DISTANCE_CURVE_POINT>>; 5] = Default::default();
        for (slot, at) in curves.iter_mut().zip(em.curves()) {
            if at == 0 {
                continue;
            }
            let c = X3dAudioDistanceCurve::read_from(&read(env, at, size_of::<X3dAudioDistanceCurve>())?)?;
            let n = c.point_count;
            if !(2..=x3d::MAX_CURVE_POINTS).contains(&n) {
                return None;
            }
            let p = read(env, c.points, size_of::<X3dAudioDistanceCurvePoint>() * n as usize)?;
            *slot = Some(
                p.as_chunks::<{ size_of::<X3dAudioDistanceCurvePoint>() }>()
                    .0
                    .iter()
                    .filter_map(|q| X3dAudioDistanceCurvePoint::read_from(q))
                    .map(|q| ffi::F3DAUDIO_DISTANCE_CURVE_POINT { Distance: q.distance, DSPSetting: q.dsp_setting })
                    .collect(),
            );
        }
        let (src, dst) = (d.src_channel_count, d.dst_channel_count);
        if dst != count || src != channels {
            return None;
        }
        let matrix_at = d.matrix_coefficients;
        let n = (src * dst) as usize;
        let matrix = if flags & x3d::X3DAUDIO_CALCULATE_MATRIX != 0 {
            floats(&read(env, matrix_at, 4 * n)?)
        } else {
            vec![0.0; n]
        };
        let delays_at = d.delay_times;
        let delays = (flags & x3d::X3DAUDIO_CALCULATE_DELAY != 0).then(|| {
            if delays_at == 0 { None } else { read(env, delays_at, 4 * dst as usize).map(|b| floats(&b)) }
                .unwrap_or_else(|| vec![0.0; dst as usize])
        });
        let values = d.outputs();
        Some((
            X3dInput {
                // The 20 bytes as they came (D717).
                handle: handle.try_into().ok()?,
                listener,
                listener_cone,
                emitter,
                emitter_cone,
                azimuths,
                curves,
                flags,
                src_channels: src,
                dst_channels: dst,
                matrix,
                delays,
                values,
            },
            matrix_at,
            delays_at,
        ))
    }
}
