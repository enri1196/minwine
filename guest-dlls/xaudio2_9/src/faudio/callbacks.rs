//! FAudio's callbacks (D550 item 6): the tables FAudio calls through, on the
//! engine's thread inside a pass, and from each function to the program's
//! callback objects.
//!
//! FAudio's tables have cdecl functions in an order of their own, and the
//! program's objects a vtable of stdcall ones, so a table is not the
//! program's object but a block with what leads to it after the table.

use guest_common::com::IXAudio2VoiceCallback;
use guest_common::field;
use nt_types::{Ptr, narrow};

use crate::engine::{self, Engine};
use crate::f;
use crate::imports::HeapBlock;
use crate::ptr::GuestPtr;

/// `FAudioVoiceCallback`, then the program's IXAudio2VoiceCallback, NULL once
/// its voice is destroyed: FAudio may still have the voice until the end of
/// the pass.
#[repr(C)]
#[derive(Debug)]
pub struct VoiceCallbacks {
    buffer_end: Ptr,
    buffer_start: Ptr,
    loop_end: Ptr,
    stream_end: Ptr,
    voice_error: Ptr,
    pass_end: Ptr,
    pass_start: Ptr,
    program: GuestPtr<IXAudio2VoiceCallback>,
}

/// `FAudioEngineCallback`, then the engine whose callbacks are called.
#[repr(C)]
#[derive(Debug)]
pub struct EngineCallbacks {
    critical_error: Ptr,
    pass_end: Ptr,
    pass_start: Ptr,
    engine: GuestPtr<Engine>,
}

/// The callbacks of a voice, to `program`; `None` without memory.
pub fn of_voice(program: GuestPtr<IXAudio2VoiceCallback>) -> Option<HeapBlock> {
    let block = HeapBlock::new_zeroed(size_of::<VoiceCallbacks>() as u64)?;
    let c = GuestPtr::<VoiceCallbacks>::new(block.addr());
    field!(c, VoiceCallbacks.buffer_end).write(narrow(f!(buffer_end)));
    field!(c, VoiceCallbacks.buffer_start).write(narrow(f!(buffer_start)));
    field!(c, VoiceCallbacks.loop_end).write(narrow(f!(loop_end)));
    field!(c, VoiceCallbacks.stream_end).write(narrow(f!(stream_end)));
    field!(c, VoiceCallbacks.voice_error).write(narrow(f!(voice_error)));
    field!(c, VoiceCallbacks.pass_end).write(narrow(f!(voice_pass_end)));
    field!(c, VoiceCallbacks.pass_start).write(narrow(f!(voice_pass_start)));
    field!(c, VoiceCallbacks.program).store(program);
    Some(block)
}

/// Call the program's callbacks no more.
pub fn silence(block: &HeapBlock) {
    field!(GuestPtr::<VoiceCallbacks>::new(block.addr()), VoiceCallbacks.program).store(GuestPtr::null());
}

/// The callbacks of `engine`; `None` without memory.
pub fn of_engine(engine: GuestPtr<Engine>) -> Option<HeapBlock> {
    let block = HeapBlock::new_zeroed(size_of::<EngineCallbacks>() as u64)?;
    let c = GuestPtr::<EngineCallbacks>::new(block.addr());
    field!(c, EngineCallbacks.critical_error).write(narrow(f!(critical_error)));
    field!(c, EngineCallbacks.pass_end).write(narrow(f!(engine_pass_end)));
    field!(c, EngineCallbacks.pass_start).write(narrow(f!(engine_pass_start)));
    field!(c, EngineCallbacks.engine).write(engine);
    Some(block)
}

/// Call the program's callback object of `c`, if it still has one.
fn program(c: GuestPtr<VoiceCallbacks>, call: impl FnOnce(GuestPtr<IXAudio2VoiceCallback>)) {
    let object = field!(c, VoiceCallbacks.program).load();
    if !object.is_null() {
        call(object);
    }
}

extern "C" fn buffer_end(this: GuestPtr<VoiceCallbacks>, context: GuestPtr<u8>) {
    program(this, |callback| callback.on_buffer_end(context));
}

extern "C" fn buffer_start(this: GuestPtr<VoiceCallbacks>, context: GuestPtr<u8>) {
    program(this, |callback| callback.on_buffer_start(context));
}

extern "C" fn loop_end(this: GuestPtr<VoiceCallbacks>, context: GuestPtr<u8>) {
    program(this, |callback| callback.on_loop_end(context));
}

extern "C" fn stream_end(this: GuestPtr<VoiceCallbacks>) {
    program(this, |callback| callback.on_stream_end());
}

extern "C" fn voice_error(this: GuestPtr<VoiceCallbacks>, context: GuestPtr<u8>, error: u32) {
    program(this, |callback| callback.on_voice_error(context, error));
}

extern "C" fn voice_pass_end(this: GuestPtr<VoiceCallbacks>) {
    program(this, |callback| callback.on_voice_processing_pass_end());
}

extern "C" fn voice_pass_start(this: GuestPtr<VoiceCallbacks>, bytes: u32) {
    program(this, |callback| callback.on_voice_processing_pass_start(bytes));
}

fn engine_of(c: GuestPtr<EngineCallbacks>) -> GuestPtr<Engine> {
    field!(c, EngineCallbacks.engine).read()
}

extern "C" fn critical_error(this: GuestPtr<EngineCallbacks>, error: u32) {
    engine::each_callback(engine_of(this), |callback| callback.on_critical_error(error));
}

extern "C" fn engine_pass_end(this: GuestPtr<EngineCallbacks>) {
    engine::each_callback(engine_of(this), |callback| callback.on_processing_pass_end());
}

extern "C" fn engine_pass_start(this: GuestPtr<EngineCallbacks>) {
    engine::each_callback(engine_of(this), |callback| callback.on_processing_pass_start());
}
