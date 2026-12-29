//! The effects and the voices' effect chains (D560, D561, D563, D1603).
//!
//! An effect's entry owns one reference to FAudio's effect ([`Fapo`]); FAudio
//! takes its own while a chain holds it. The entry of an effect of this DLL
//! goes when the program's last reference has gone and no chain holds it. A
//! program's own effect has an entry from when a chain with it is given until
//! that chain goes, and [`Adopted`] lets it go if no voice takes the chain. An
//! effect of this DLL is in at most one chain (D560 item 4); a program's object
//! has an entry for each (D1604). FAudio is given each parameter block in its
//! effect's exact size.
//!
//! No reference is given back, and no effect of the program is called, under
//! [`super::STATE`]'s lock.

use alloc::vec::Vec;

use guest_common::com::IUnknown;
use nt_types::abi::{EffectChain, EffectDescriptor, Plain, ReverbParameters, VolumeMeterLevels};
use xaudio2::effect::{self, Kind, Registered};
use xaudio2::hr::{E_INVALIDARG, E_NOTIMPL, E_OUTOFMEMORY, XAUDIO2_E_INVALID_CALL};
use xaudio2::{mix, voice as rules};

use super::{BIT_CHAIN_ROOM, BIT_MASTER_CHAIN, List, Pass, STATE, at, change, list, of_voice};
use crate::base;
use crate::faudio::{self, Effect, Fapo, Voice, check, imports as fa, program};
use crate::imports::{HeapBlock, ProcessHeap};
use crate::ptr::{GuestPtr, GuestSlice, copy, read_bytes_into};

/// The most effects one chain has (XAudio2 sets no limit).
const MAX_CHAIN: usize = 64;
/// The most volume meter levels GetEffectParameters writes:
/// `XAUDIO2_MAX_AUDIO_CHANNELS` (D563).
const MAX_METER_LEVELS: usize = 64;
/// Room for each effect's parameter block.
const MAX_PARAMETERS: usize = 64;

/// An effect that a chain can have.
#[derive(Debug)]
pub struct EffectEntry {
    fapo: GuestPtr<Fapo>,
    whose: Whose,
    /// The voice whose chain holds it, 0 when none.
    voice: u32,
    /// The program's last reference has gone: the entry goes with the chain.
    /// Always so for a program's own effect.
    released: bool,
    /// 2.9's DisableLateField as set (FAudio's reverb has none).
    late_field: u32,
}

/// Whose effect it is.
#[derive(Clone, Copy, Debug)]
enum Whose {
    /// This DLL's, which FAudio made.
    Ours(Kind),
    /// The program's, one for each place in a chain that its object has, and
    /// what it says of itself.
    Programs(Registered),
}

impl Whose {
    /// The kind of an effect of this DLL's.
    fn kind(self) -> Option<Kind> {
        match self {
            Whose::Ours(kind) => Some(kind),
            Whose::Programs(..) => None,
        }
    }
}

/// One effect of a voice's chain.
#[derive(Clone, Copy, Debug)]
pub struct ChainSlot {
    effect: u32,
    /// `None` for a program's own effect.
    kind: Option<Kind>,
    /// Its input channels (the meter's level count).
    input: u32,
}

/// An effect that the program puts in a chain.
#[derive(Debug)]
pub enum Given {
    /// One of this DLL's, by its id.
    Ours(u32),
    Programs(Adopted),
}

impl Given {
    fn id(&self) -> u32 {
        match self {
            Given::Ours(id) => *id,
            Given::Programs(adopted) => adopted.0,
        }
    }
}

/// A program's own effect, by the id of the entry that [`adopt`] made. When it
/// drops and no voice has the effect, the entry goes.
#[derive(Debug)]
pub struct Adopted(u32);

impl Drop for Adopted {
    fn drop(&mut self) {
        let gone = {
            let mut state = STATE.write();
            let unused = state.effects.get(self.0).is_some_and(|e| e.voice == 0);
            if unused { state.effects.remove(self.0) } else { None }
        };
        if let Some(e) = gone {
            e.fapo.release_effect();
        }
    }
}

/// The program's object `effect`, which is none of this DLL's, for a chain.
pub fn adopt(effect: GuestPtr<IUnknown>) -> Result<Adopted, u32> {
    let (fapo, registered) = program::adopt(effect)?;
    let whose = Whose::Programs(registered);
    let entry = EffectEntry { fapo, whose, voice: 0, released: true, late_field: 0 };
    let added = STATE.write().effects.insert(entry);
    added.map(Adopted).map_err(|entry| {
        entry.fapo.release_effect();
        E_OUTOFMEMORY
    })
}

/// One effect of the program's chain, its InitialState and its output channels.
#[derive(Debug)]
pub struct ChainEntry {
    pub effect: Given,
    pub enabled: bool,
    pub output_channels: u32,
}

/// A chain as checked: the slots, their first states, what FAudio takes and
/// the channels that come out.
#[derive(Debug)]
pub struct Chain {
    pub slots: List<ChainSlot>,
    pub enabled: List<bool>,
    pub output: u32,
    descriptors: List<EffectDescriptor>,
    /// The program's own effects, for [`Chain::lock`].
    programs: List<(GuestPtr<Fapo>, program::Sound)>,
}

impl Chain {
    /// The program's chain `entries` for a voice of `channels` input channels
    /// at `rate` (D560 item 4), whose passes are `pass`. A voice may have it
    /// once it is locked ([`Chain::lock`]).
    pub fn new(entries: &[ChainEntry], channels: u32, rate: u32, pass: Pass) -> Result<Chain, u32> {
        if entries.len() > MAX_CHAIN {
            return Err(XAUDIO2_E_INVALID_CALL);
        }
        let n = entries.len();
        let mut chain =
            Chain { slots: list(n)?, enabled: list(n)?, output: channels, descriptors: list(n)?, programs: list(n)? };
        let mut mask = mix::channel_mask(channels as u16);
        {
            let state = STATE.read();
            for c in entries {
                let id = c.effect.id();
                let e = state.effects.get(id).ok_or(XAUDIO2_E_INVALID_CALL)?;
                let input = chain.output;
                chain.output = match e.whose {
                    Whose::Ours(kind) => {
                        // One chain at a time, a voice's own current one
                        // included (FAudio would lock the effect twice and
                        // unlock it after).
                        if e.released || e.voice != 0 || chain.slots.iter().any(|s| s.effect == id) {
                            return Err(XAUDIO2_E_INVALID_CALL);
                        }
                        if c.output_channels != input {
                            mask = 0;
                        }
                        effect::effect_channels(kind, input, c.output_channels, rate)?
                    }
                    Whose::Programs(registered) => {
                        let output = registered.channels(input, c.output_channels)?;
                        let sound = program::Sound { input, output, rate: pass.rate, frames: pass.frames, mask };
                        mask = sound.output_mask(registered.in_place());
                        chain.programs.push((e.fapo, sound));
                        output
                    }
                };
                chain.slots.push(ChainSlot { effect: id, kind: e.whose.kind(), input });
                chain.enabled.push(c.enabled);
                chain.descriptors.push(EffectDescriptor {
                    effect: e.fapo.arg(),
                    initial_state: u32::from(c.enabled),
                    output_channels: c.output_channels,
                });
            }
        }
        if !effect::chain_fits(channels, entries.iter().map(|c| c.output_channels)) {
            base::restriction(
                BIT_CHAIN_ROOM,
                &[b"restriction xaudio2-effects absent: an effect chain that changes its channel count twice, to more \
                    channels than its voice has (D1603)"],
            );
            return Err(E_NOTIMPL);
        }
        Ok(chain)
    }

    /// Lock the program's own effects for processing (D1603), the last step
    /// before FAudio has the chain.
    pub fn lock(self) -> Result<Chain, u32> {
        for &(fapo, sound) in &self.programs {
            program::lock(fapo, sound)?;
        }
        Ok(self)
    }

    /// What FAudio takes, `None` for no effects. It points into `self`.
    pub fn descriptor(&self) -> Option<EffectChain> {
        let effect_count = self.descriptors.len() as u32;
        (effect_count != 0).then(|| EffectChain { effect_count, effect_descriptors: at(&self.descriptors).arg() })
    }
}

/// CreateAudioReverb's, CreateAudioVolumeMeter's and CreateFX's part (D560
/// item 1; FXEcho's FXECHO_INITDATA, D561): the id of a new effect.
pub fn create_effect(kind: Kind, init: GuestPtr<u8>, bytes: u32) -> Result<u32, u32> {
    let size = kind.param_size();
    let mut given = [0u8; MAX_PARAMETERS];
    let given = if !init.is_null() && bytes as usize == size { given.get_mut(..size) } else { None };
    let given = given.map(|g| {
        read_bytes_into(init, g);
        &*g
    });
    let mut echo = [0u8; 4];
    let echo_given = kind == Kind::Echo && !init.is_null() && bytes as usize >= echo.len();
    if echo_given {
        read_bytes_into(init, &mut echo);
    }
    let fapo = if kind == Kind::Echo {
        faudio::create_effect(kind, Some(&effect::echo_initial(echo_given.then_some(&echo[..]))))?
    } else {
        faudio::create_effect(kind, given)?
    };
    let entry = EffectEntry { fapo, whose: Whose::Ours(kind), voice: 0, released: false, late_field: 0 };
    let added = STATE.write().effects.insert(entry);
    added.map_err(|entry| {
        entry.fapo.release_effect();
        E_OUTOFMEMORY
    })
}

/// The program's last reference: the chains that still hold the effect.
pub fn release_effect(id: u32) -> u32 {
    let gone = {
        let mut state = STATE.write();
        let Some(e) = state.effects.get_mut(id) else { return 0 };
        e.released = true;
        if e.voice != 0 {
            return 1;
        }
        state.effects.remove(id)
    };
    if let Some(e) = gone {
        e.fapo.release_effect();
    }
    0
}

/// The chains that hold the effect.
pub fn chain_uses(id: u32) -> u32 {
    STATE.read().effects.get(id).map_or(0, |e| u32::from(e.voice != 0))
}

/// The effects of voice `id`'s chain are in it.
pub fn link(id: u32) {
    let mut state = STATE.write();
    let super::State { voices, effects, .. } = &mut *state;
    for s in voices.get(id).into_iter().flat_map(|v| v.chain.iter()) {
        if let Some(e) = effects.get_mut(s.effect) {
            e.voice = id;
        }
    }
}

/// `chain` is no longer voice `id`'s: its effects are free, and the ones that
/// the program has released go.
pub fn unlink(id: u32, chain: &[ChainSlot]) {
    for s in chain {
        let gone = {
            let mut state = STATE.write();
            match state.effects.get_mut(s.effect) {
                Some(e) if e.voice == id => {
                    e.voice = 0;
                    if e.released { state.effects.remove(s.effect) } else { None }
                }
                _ => None,
            }
        };
        if let Some(e) = gone {
            e.fapo.release_effect();
        }
    }
}

/// SetEffectChain (D560 item 4).
pub fn set_chain(id: u32, entries: &[ChainEntry]) -> Result<(), u32> {
    let (raw, master, channels, rate, out) =
        of_voice(id, |v| (v.raw, v.is_master(), v.channels, v.rate, v.out_channels))?;
    let chain = Chain::new(entries, channels, rate, Pass::of_voice(id)?)?;
    if chain.output != out {
        if master {
            base::restriction(
                BIT_MASTER_CHAIN,
                &[b"restriction xaudio2-effects absent: a mastering voice's effect chain that changes its channel \
                    count (D560 item 4)"],
            );
        }
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    let chain = chain.lock()?;
    let mut effects = chain.descriptor();
    check(fa::FAudioVoice_SetEffectChain(raw, optional(&mut effects)))?;
    let old = change(id, |v| {
        let old = core::mem::replace(&mut v.chain, Vec::new_in(ProcessHeap::new()));
        v.take_chain(chain);
        old
    });
    if let Some(old) = old {
        unlink(id, &old);
        link(id);
    }
    Ok(())
}

/// The address of `v`'s value, NULL for `None`.
pub fn optional<T>(v: &mut Option<T>) -> GuestPtr<T> {
    v.as_mut().map_or(GuestPtr::null(), GuestPtr::of)
}

// ------------------------------------------------------------ parameters

/// What a call on the parameters of an effect of this DLL's needs of it.
#[derive(Clone, Copy)]
struct Found {
    fapo: GuestPtr<Fapo>,
    kind: Kind,
    /// The meter's channels: its input in the chain that holds it, 0 when none
    /// does.
    channels: u32,
    late_field: u32,
}

fn effect_of(id: u32) -> Result<Found, u32> {
    let state = STATE.read();
    let e = state.effects.get(id).ok_or(XAUDIO2_E_INVALID_CALL)?;
    let kind = e.whose.kind().ok_or(XAUDIO2_E_INVALID_CALL)?;
    let slot = state.voices.get(e.voice).and_then(|v| v.chain.iter().find(|s| s.effect == id));
    Ok(Found { fapo: e.fapo, kind, channels: slot.map_or(0, |s| s.input), late_field: e.late_field })
}

/// An effect's current parameters as the program sees them (2.9's reverb with
/// its DisableLateField), and how many bytes they are.
fn current(e: &Found) -> ([u8; MAX_PARAMETERS], usize) {
    let mut p = [0u8; MAX_PARAMETERS];
    if e.kind == Kind::VolumeMeter {
        return (p, 0);
    }
    let size = e.kind.faudio_param_size();
    e.fapo.read_parameters(&mut p[..size]);
    if e.kind == Kind::Reverb {
        p[size..size + 4].copy_from_slice(&e.late_field.to_le_bytes());
    }
    (p, e.kind.param_size())
}

/// The program's parameter block for effect `e` (D560 item 5, D561, D563), of
/// which FAudio's effect takes the first [`Kind::faudio_param_size`] bytes, and
/// 2.9's DisableLateField. A block shorter than the effect's is laid over the
/// current one (Windows takes 11 bytes of FXEcho's 12, r4's fixture
/// `echo-set-size-11`); of a longer one the effect's own size is used (r5
/// `followup-echo-set-13 0x0`; the effects other than FXEcho to check); none is
/// refused; the reverbs' fields are clamped into range. FXEcho's Delay is not
/// held to its MaxDelay: Windows takes it and faults later (r4, r5), FAudio's
/// echo has no delay line to overrun (D563).
fn parameters_in(e: &Found, given: GuestPtr<u8>, bytes: u32) -> Result<([u8; MAX_PARAMETERS], u32), u32> {
    if given.is_null() || bytes == 0 {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    let size = e.kind.param_size();
    let (mut b, _) = current(e);
    read_bytes_into(given, &mut b[..size.min(bytes as usize)]);
    effect::set_params(e.kind, &mut b[..size])?;
    let late = if e.kind == Kind::Reverb {
        ReverbParameters::read_from(&b[..size]).map_or(0, |p| p.disable_late_field)
    } else {
        0
    };
    Ok((b, late))
}

/// GetEffectParameters' and IXAPOParameters::GetParameters' answer for effect
/// `id` into the program's `out` of `bytes` (D560 item 5).
pub fn parameters_get(id: u32, out: GuestPtr<u8>, bytes: u32) -> Result<(), u32> {
    let e = effect_of(id)?;
    if bytes == 0 {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    if e.kind == Kind::VolumeMeter {
        // Fewer bytes than XAUDIO2FX_VOLUMEMETER_LEVELS: S_OK and nothing
        // written (Windows answers S_OK from 1 byte, r4's probe
        // `fx-meter-param-sizes`; what it writes then is not observed, D561).
        if (bytes as usize) < size_of::<VolumeMeterLevels>() {
            return Ok(());
        }
        if out.is_null() {
            return Err(E_INVALIDARG);
        }
        return meter_levels(&e, out.cast::<VolumeMeterLevels>().read());
    }
    if out.is_null() {
        return Err(E_INVALIDARG);
    }
    let (p, size) = current(&e);
    let p = &p[..size.min(bytes as usize)];
    GuestSlice::new(out, p.len()).copy_from(p);
    Ok(())
}

/// The volume meter's levels into the program's arrays. A ChannelCount other
/// than the meter's is answered S_OK as on Windows (r4 probe
/// `fx-meter-levels-wrong-ch 0x0`, D561), and that many levels are written,
/// those past the meter's channels 0 (r5 `followup-meter-2ch`, D563); at most
/// XAUDIO2_MAX_AUDIO_CHANNELS (minwine's bound, to check).
fn meter_levels(e: &Found, to: VolumeMeterLevels) -> Result<(), u32> {
    if e.channels == 0 || e.channels as usize > MAX_METER_LEVELS || to.channel_count == 0 {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    let (mut peak, mut rms) = ([0f32; MAX_METER_LEVELS], [0f32; MAX_METER_LEVELS]);
    let mut levels = [0u8; size_of::<VolumeMeterLevels>()];
    let ours = VolumeMeterLevels {
        peak_levels: GuestPtr::of(&mut peak).arg(),
        rms_levels: GuestPtr::of(&mut rms).arg(),
        channel_count: e.channels,
    };
    ours.write_to(&mut levels);
    e.fapo.read_parameters(&mut levels);
    let n = (to.channel_count as usize).min(MAX_METER_LEVELS);
    for (out, levels) in [(to.peak_levels, &peak), (to.rms_levels, &rms)] {
        let out = GuestPtr::<f32>::new(nt_types::wide(out));
        if !out.is_null() {
            GuestSlice::new(out, n).copy_from(&levels[..n]);
        }
    }
    Ok(())
}

/// IXAPOParameters::SetParameters.
pub fn parameters_set(id: u32, given: GuestPtr<u8>, bytes: u32) -> Result<(), u32> {
    let e = effect_of(id)?;
    let (b, late) = parameters_in(&e, given, bytes)?;
    e.fapo.write_parameters(&b[..e.kind.faudio_param_size()]);
    set_late_field(id, late);
    Ok(())
}

fn set_late_field(id: u32, late: u32) {
    if let Some(e) = STATE.write().effects.get_mut(id) {
        e.late_field = late;
    }
}

/// Voice `id`'s FAudio voice and effect `index` of its chain.
fn slot(id: u32, index: u32) -> Result<(GuestPtr<Voice>, ChainSlot), u32> {
    let found = of_voice(id, |v| v.chain.get(index as usize).map(|&s| (v.raw, s)))?;
    found.ok_or(XAUDIO2_E_INVALID_CALL)
}

/// EnableEffect and DisableEffect.
pub fn effect_enable(id: u32, index: u32, enable: bool, set: u32) -> Result<(), u32> {
    let (raw, _) = slot(id, index)?;
    rules::operation_set(set)?;
    check(if enable {
        fa::FAudioVoice_EnableEffect(raw, index, set)
    } else {
        fa::FAudioVoice_DisableEffect(raw, index, set)
    })
}

/// GetEffectState: the state in effect at the last pass that processed the
/// voice (r4's fixture `disabled 1` right after DisableEffect, D561).
pub fn effect_state(id: u32, index: u32) -> Result<bool, u32> {
    of_voice(id, |v| v.effects_on.get(index as usize).copied())?.ok_or(XAUDIO2_E_INVALID_CALL)
}

/// SetEffectParameters (D560 item 5).
pub fn effect_set(id: u32, index: u32, given: GuestPtr<u8>, bytes: u32, set: u32) -> Result<(), u32> {
    let (raw, s) = slot(id, index)?;
    rules::operation_set(set)?;
    let Some(kind) = s.kind else { return program_set(raw, index, s.effect, given, bytes, set) };
    let (mut b, late) = parameters_in(&effect_of(s.effect)?, given, bytes)?;
    let size = kind.faudio_param_size() as u32;
    check(fa::FAudioVoice_SetEffectParameters(raw, index, GuestPtr::of(&mut b).cast(), size, set))?;
    set_late_field(s.effect, late);
    Ok(())
}

/// GetEffectParameters (D560 item 5).
pub fn effect_get(id: u32, index: u32, out: GuestPtr<u8>, bytes: u32) -> Result<(), u32> {
    let (_, s) = slot(id, index)?;
    if s.kind.is_some() { parameters_get(s.effect, out, bytes) } else { program_get(s.effect, out, bytes) }
}

/// A reference to the program's own effect `id` while a call uses it: another
/// thread may end its chain.
struct Held(GuestPtr<Fapo>);

impl Held {
    fn new(id: u32) -> Result<Held, u32> {
        let state = STATE.read();
        let e = state.effects.get(id).ok_or(XAUDIO2_E_INVALID_CALL)?;
        // Counts on the block alone; it calls nothing of the program's.
        e.fapo.hold_effect();
        Ok(Held(e.fapo))
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.0.release_effect();
    }
}

/// SetEffectParameters of a program's own effect: a copy, which the effect gets
/// at the next pass of the voice, on the engine's thread (r1
/// `xapo-params-trace`). One that takes none is not told, and the answer is
/// `S_OK` (D1604).
fn program_set(
    raw: GuestPtr<Voice>,
    index: u32,
    effect: u32,
    given: GuestPtr<u8>,
    bytes: u32,
    set: u32,
) -> Result<(), u32> {
    let held = Held::new(effect)?;
    let whole = u32::try_from(program::PARAMETERS_AT).ok().and_then(|at| at.checked_add(bytes));
    let whole = whole.filter(|_| bytes != 0).ok_or(XAUDIO2_E_INVALID_CALL)?;
    if !program::takes_parameters(held.0) {
        return Ok(());
    }
    let block = HeapBlock::new_zeroed(u64::from(whole)).ok_or(E_OUTOFMEMORY)?;
    let kept = GuestPtr::<u8>::new(block.addr());
    kept.cast::<u32>().write(bytes);
    copy(kept.add(program::PARAMETERS_AT).addr(), given.addr(), u64::from(bytes));
    check(fa::FAudioVoice_SetEffectParameters(raw, index, kept, whole, set))
}

/// GetEffectParameters of a program's own effect, which answers on the
/// caller's thread (r1).
fn program_get(effect: u32, out: GuestPtr<u8>, bytes: u32) -> Result<(), u32> {
    let held = Held::new(effect)?;
    held.0.get_parameters(out, bytes);
    Ok(())
}
