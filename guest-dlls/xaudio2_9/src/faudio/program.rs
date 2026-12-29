//! A program's own effects (D1603): an FAudio effect for each, whose functions
//! call the program's `IXAPO`.
//!
//! FAudio's effect has cdecl functions in an order of its own, and the
//! program's object a vtable of stdcall ones, so what FAudio has is a block with
//! a table first and what leads to the program's object after it.
//!
//! **Who calls what.** FAudio calls the program for its parameters and to
//! process, on the engine's thread inside a pass. The rest is this DLL's, with
//! none of its or FAudio's locks held where that can be: the registration when
//! the effect is looked at ([`adopt`]), `LockForProcess` before FAudio has the
//! chain ([`lock`]), and `UnlockForProcess` and the program's references when
//! the last reference to the block goes. FAudio's own calls of these answer
//! without the program: it would lock the effect with the wrong rate and with 0
//! frames when a voice is made, and make the voice even when the effect refuses.
//!
//! **Buffers.** FAudio is told that every effect can work in place. One that
//! cannot gets a buffer of the block's to write to, which is copied back.

use guest_common::com::{Com, IUnknown, IXAPO, IXAPOParameters};
use guest_common::field;
use nt_types::abi::{XapoLockBuffer, XapoProcessBuffer, XapoRegistrationProperties};
use nt_types::{narrow, wide};
use xaudio2::effect::{Registered, XAPO_FLAG_INPLACE_SUPPORTED};
use xaudio2::hr::{E_NOTIMPL, E_OUTOFMEMORY, S_OK, XAUDIO2_E_INVALID_CALL};
use xaudio2::mix;

use super::{Fapo, check, platform};
use crate::com::CoTaskBlock;
use crate::f;
use crate::imports::HeapBlock;
use crate::ptr::{GuestPtr, copy, fill};

/// `XAPO_BUFFER_SILENT`: the buffer counts as silence, whatever is in it.
const SILENT: u32 = 0;
/// `XAPO_BUFFER_VALID`.
const VALID: u32 = 1;

/// The bytes before the parameters that FAudio keeps for an effect: how many
/// they are, and room that keeps them aligned. FAudio's block only grows, and
/// it would give the program the size of the largest one.
pub const PARAMETERS_AT: usize = 16;

/// An FAudio effect that is the program's. The engine's thread reads it in a
/// pass; what is not counted or locked is set before FAudio has it.
#[repr(C)]
#[derive(Debug)]
struct Adapter {
    table: Fapo,
    refs: u32,
    /// The program's effect is locked for processing.
    locked: u32,
    /// Can the program's effect work in place?
    in_place: u32,
    /// Its channels, and the most frames of a pass.
    input: u32,
    output: u32,
    frames: u32,
    effect: GuestPtr<IXAPO>,
    /// NULL for an effect that takes no parameters.
    parameters: GuestPtr<IXAPOParameters>,
    /// The output of an effect that cannot work in place, NULL for others.
    room: GuestPtr<f32>,
}

/// The sound that an effect is given: the channels in and out, the rate, and the
/// most frames of a pass.
#[derive(Clone, Copy, Debug)]
pub struct Sound {
    pub input: u32,
    pub output: u32,
    pub rate: u32,
    pub frames: u32,
    /// Its input's channel mask. Only an effect that works in place has it for
    /// its output too; else that is 0 (native run 52524971790, D1604).
    pub mask: u32,
}

impl Sound {
    /// The channel mask of the output of an effect that can work `in_place`.
    pub fn output_mask(&self, in_place: bool) -> u32 {
        if in_place && self.input == self.output { self.mask } else { 0 }
    }
}

/// The program's `effect` as FAudio takes one, with one reference, and
/// what it says of itself. An object that is no `IXAPO` is refused with what
/// it answered.
pub fn adopt(effect: GuestPtr<IUnknown>) -> Result<(GuestPtr<Fapo>, Registered), u32> {
    let effect: Com<IXAPO> = effect.query()?;
    let parameters = effect.query::<IXAPOParameters>().ok();
    let registered = registration(effect.ptr())?;
    let block = HeapBlock::new_zeroed(size_of::<Adapter>() as u64).ok_or(E_OUTOFMEMORY)?;
    let a = GuestPtr::<Adapter>::new(block.into_raw());
    field!(a, Adapter.table).write(Fapo {
        add_ref: narrow(f!(add_ref)),
        release: narrow(f!(release)),
        get_registration_properties: narrow(f!(get_registration_properties)),
        is_input_format_supported: narrow(f!(format_supported)),
        is_output_format_supported: narrow(f!(format_supported)),
        initialize: narrow(f!(initialize)),
        reset: narrow(f!(nothing)),
        lock_for_process: narrow(f!(lock_for_process)),
        unlock_for_process: narrow(f!(nothing)),
        process: narrow(f!(process)),
        calc_input_frames: narrow(f!(calc_frames)),
        calc_output_frames: narrow(f!(calc_frames)),
        set_parameters: narrow(f!(set_parameters)),
        get_parameters: narrow(f!(get_parameters)),
    });
    field!(a, Adapter.refs).store(1);
    field!(a, Adapter.in_place).write(u32::from(registered.in_place()));
    field!(a, Adapter.effect).write(effect.into_raw());
    field!(a, Adapter.parameters).write(parameters.map_or(GuestPtr::null(), Com::into_raw));
    Ok((a.cast(), registered))
}

/// What the program's `effect` says of itself, in a block that is ours to free.
/// Its failure is not passed on (native run 52524971790, D1604).
fn registration(effect: GuestPtr<IXAPO>) -> Result<Registered, u32> {
    let mut out = GuestPtr::<XapoRegistrationProperties>::null();
    check(effect.get_registration_properties(GuestPtr::of(&mut out))).map_err(|_| XAUDIO2_E_INVALID_CALL)?;
    let block = CoTaskBlock::from_raw(out.addr()).ok_or(XAUDIO2_E_INVALID_CALL)?;
    let registered = Registered::of(&out.read());
    drop(block);
    Ok(registered)
}

/// Lock the program's effect `fapo`, which [`adopt`] made and FAudio does not
/// have yet, for `sound`. Windows asks it a second time what it is, and unlocks
/// one that refuses too (native run 52524971790, D1604).
pub fn lock(fapo: GuestPtr<Fapo>, sound: Sound) -> Result<(), u32> {
    let a = fapo.cast::<Adapter>();
    field!(a, Adapter.input).write(sound.input);
    field!(a, Adapter.output).write(sound.output);
    field!(a, Adapter.frames).write(sound.frames);
    if field!(a, Adapter.in_place).read() == 0 {
        let bytes = u64::from(sound.frames) * u64::from(sound.output) * size_of::<f32>() as u64;
        let room = HeapBlock::new_zeroed(bytes).ok_or(E_OUTOFMEMORY)?;
        field!(a, Adapter.room).write(GuestPtr::new(room.into_raw()));
    }
    let effect = field!(a, Adapter.effect).read();
    registration(effect)?;
    let mut formats = [sound.input, sound.output].map(|channels| mix::float_format(channels as u16, sound.rate));
    formats[0].channel_mask = sound.mask;
    formats[1].channel_mask = sound.output_mask(field!(a, Adapter.in_place).read() != 0);
    let [input, output] = &mut formats;
    let mut buffers = [input, output]
        .map(|format| XapoLockBuffer { format: GuestPtr::of(format).arg(), max_frame_count: sound.frames });
    let [input, output] = &mut buffers;
    field!(a, Adapter.locked).write(1);
    check(effect.lock_for_process(1, GuestPtr::of(input), 1, GuestPtr::of(output)))
}

/// Does the program's effect `fapo` take parameters?
pub fn takes_parameters(fapo: GuestPtr<Fapo>) -> bool {
    !field!(fapo.cast::<Adapter>(), Adapter.parameters).read().is_null()
}

extern "C" fn add_ref(this: GuestPtr<Adapter>) -> i32 {
    field!(this, Adapter.refs).fetch_add(1) as i32 + 1
}

extern "C" fn release(this: GuestPtr<Adapter>) -> i32 {
    let left = field!(this, Adapter.refs).fetch_sub(1).wrapping_sub(1);
    if left == 0 {
        let effect = field!(this, Adapter.effect).read();
        let parameters = field!(this, Adapter.parameters).read();
        if field!(this, Adapter.locked).read() != 0 {
            effect.unlock_for_process();
        }
        drop(HeapBlock::from_raw(field!(this, Adapter.room).read().addr()));
        drop(HeapBlock::from_raw(this.addr()));
        drop(Com::from_raw(parameters));
        drop(Com::from_raw(effect));
    }
    left as i32
}

/// FAudio looks at the flags alone, and frees the block with [`platform::free`].
extern "C" fn get_registration_properties(
    _this: GuestPtr<Adapter>,
    out: GuestPtr<GuestPtr<XapoRegistrationProperties>>,
) -> u32 {
    let block = platform::calloc(1, narrow(size_of::<XapoRegistrationProperties>() as u64));
    if block.is_null() {
        return E_OUTOFMEMORY;
    }
    let properties = block.cast::<XapoRegistrationProperties>();
    field!(properties, XapoRegistrationProperties.flags).write(XAPO_FLAG_INPLACE_SUPPORTED);
    out.write(properties);
    S_OK
}

/// Never called by FAudio, as [`initialize`] and [`calc_frames`].
extern "C" fn format_supported(
    _this: GuestPtr<Adapter>,
    _other: GuestPtr<u8>,
    _requested: GuestPtr<u8>,
    _supported: GuestPtr<u8>,
) -> u32 {
    S_OK
}

extern "C" fn initialize(_this: GuestPtr<Adapter>, _data: GuestPtr<u8>, _bytes: u32) -> u32 {
    E_NOTIMPL
}

extern "C" fn calc_frames(_this: GuestPtr<Adapter>, frames: u32) -> u32 {
    frames
}

/// Reset, which FAudio never calls, and UnlockForProcess, which [`release`]
/// does.
extern "C" fn nothing(_this: GuestPtr<Adapter>) {}

/// [`lock`] has locked it.
extern "C" fn lock_for_process(
    _this: GuestPtr<Adapter>,
    _inputs: u32,
    _input: GuestPtr<XapoLockBuffer>,
    _outputs: u32,
    _output: GuestPtr<XapoLockBuffer>,
) -> u32 {
    S_OK
}

/// A pass of the voice. The program gets one buffer in and one out.
extern "C" fn process(
    this: GuestPtr<Adapter>,
    _inputs: u32,
    input: GuestPtr<XapoProcessBuffer>,
    _outputs: u32,
    output: GuestPtr<XapoProcessBuffer>,
    enabled: i32,
) {
    let (mut from, to) = (input.read(), output.read());
    let frames = from.valid_frame_count.min(field!(this, Adapter.frames).read());
    let samples = frames as usize * field!(this, Adapter.input).read() as usize;
    let source = GuestPtr::<f32>::new(wide(from.buffer));
    // FAudio looks at the first samples only, as many as there are frames.
    if from.buffer_flags == SILENT && (0..samples).any(|i| source.add(i).read() != 0.0) {
        from.buffer_flags = VALID;
    }
    from.valid_frame_count = frames;
    let room = field!(this, Adapter.room).read();
    let apart = !room.is_null() && from.buffer == to.buffer;
    let target = if apart { room.arg() } else { to.buffer };
    // What an effect that writes elsewhere does not say is sound is silence
    // (native run 52524971790, D1604).
    let flags = if target == from.buffer { from.buffer_flags } else { SILENT };
    let mut made = XapoProcessBuffer { buffer: target, buffer_flags: flags, valid_frame_count: frames };
    let effect = field!(this, Adapter.effect).read();
    effect.process(1, GuestPtr::of(&mut from), 1, GuestPtr::of(&mut made), enabled as u32);

    // The mixer takes a whole pass: what the effect left out is silence.
    let bytes = |frames: u32| u64::from(frames) * u64::from(field!(this, Adapter.output).read()) * 4;
    let valid = if made.buffer_flags == SILENT { 0 } else { bytes(made.valid_frame_count.min(frames)) };
    if apart {
        copy(wide(to.buffer), wide(target), valid);
    }
    fill(wide(to.buffer) + valid, bytes(frames) - valid, 0);
    output.write(XapoProcessBuffer { buffer: to.buffer, buffer_flags: made.buffer_flags, valid_frame_count: frames });
}

/// The parameters that FAudio kept: [`PARAMETERS_AT`] bytes that say how many
/// they are, then the program's. A block that says otherwise was meant for
/// another effect: an operation set can wait until the voice has a new chain.
extern "C" fn set_parameters(this: GuestPtr<Adapter>, kept: GuestPtr<u8>, bytes: u32) {
    let parameters = field!(this, Adapter.parameters).read();
    let Some(room) = bytes.checked_sub(PARAMETERS_AT as u32) else { return };
    let given = kept.cast::<u32>().read();
    if !parameters.is_null() && given <= room {
        parameters.set_parameters(kept.add(PARAMETERS_AT), given);
    }
}

extern "C" fn get_parameters(this: GuestPtr<Adapter>, out: GuestPtr<u8>, bytes: u32) {
    let parameters = field!(this, Adapter.parameters).read();
    if !parameters.is_null() {
        parameters.get_parameters(out, bytes);
    }
}
