//! `CWMADecMediaObject`'s `IMFTransform`: one input stream of packets, one
//! output stream of samples, both of number 0.
//!
//! What was decoded waits at the host until the program has taken it: until
//! then there is no room for more input. A stream's last samples come when it
//! ends, and after that, or at a new start, the next one begins with a decoder
//! that knows nothing of it.

use guest_common::com::{
    Com, IMFAttributes, IMFMediaBuffer, IMFMediaType, IMFSample, IMFTransform, IUnknown, MftInputStreamInfo,
    MftOutputDataBuffer, MftOutputStreamInfo, received,
};
use guest_common::object::{OK, check, create};
use guest_common::{class, field, implement};
use mfcore::{hr, wma};

use crate::GuestPtr;
use crate::host::Host;
use crate::imports::{ProcessHeap, RwLock};
use crate::types::{INPUTS, Input, Sample, audio};

const SET_TYPE_TEST_ONLY: u32 = 1;
const INPUT_ACCEPTS_DATA: u32 = 1;
const OUTPUT_READY: u32 = 1;
/// `MFT_OUTPUT_DATA_BUFFER_INCOMPLETE`: there is more.
const INCOMPLETE: u32 = 0x100_0000;

const COMMAND_FLUSH: u32 = 0;
const COMMAND_DRAIN: u32 = 1;
const NOTIFY_END_OF_STREAM: u32 = 0x1000_0002;
const NOTIFY_START_OF_STREAM: u32 = 0x1000_0003;

/// The frames of an output sample that the decoder asks for.
const OUTPUT_FRAMES: u32 = 4096;
/// A second in the units of a sample's time.
const SECOND: i64 = 10_000_000;

/// How far the host's decoder is in a stream.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stream {
    /// It knows nothing of one.
    New,
    /// It had packets.
    Running,
    /// It gave its last samples.
    Ended,
    /// It cannot be used: the log has the reason.
    Failed,
}

struct State {
    input: Option<Input>,
    output: Option<Sample>,
    /// Opened when the first packet comes.
    host: Option<Host>,
    stream: Stream,
    /// There may be samples that the program has not taken.
    ready: bool,
    /// The time of the next sample: the first packet's, or 0 if the program
    /// gave it none (Windows gives a time then too, D1604).
    time: Option<i64>,
}

impl State {
    /// Forget the stream, and what was decoded of it.
    fn restart(&mut self) {
        (self.ready, self.time) = (false, None);
        if matches!(self.stream, Stream::Running | Stream::Ended) {
            let done = self.host.as_ref().is_some_and(Host::restart);
            self.stream = if done { Stream::New } else { Stream::Failed };
        }
    }

    /// Give out what the decoder still holds of the stream.
    fn finish(&mut self) {
        if let (Stream::Running, Some(host), Some(sample)) = (self.stream, &self.host, self.output) {
            self.ready |= host.send(GuestPtr::null(), 0, sample).is_ok();
            self.stream = Stream::Ended;
        }
    }

    /// The type of one of the streams changes: another decoder.
    fn close(&mut self) {
        (self.host, self.stream, self.ready, self.time) = (None, Stream::New, false, None);
    }

    /// Decode the `len` bytes of packets at `data`.
    fn feed(&mut self, data: GuestPtr<u8>, len: u32, time: Option<i64>) -> Result<(), u32> {
        let (Some(input), Some(sample)) = (&self.input, self.output) else {
            return Err(hr::MF_E_TRANSFORM_TYPE_NOT_SET);
        };
        if self.ready {
            return Err(hr::MF_E_NOTACCEPTING);
        }
        if self.host.is_none() && self.stream == Stream::New {
            self.host = Host::open(input);
        }
        if self.stream == Stream::Ended {
            self.restart();
        }
        let Some(host) = self.host.as_ref().filter(|_| self.stream != Stream::Failed) else {
            self.stream = Stream::Failed;
            return Err(hr::E_FAIL);
        };
        // No bytes would be the stream's end.
        if len != 0 {
            host.send(data, len, sample).map_err(|_| hr::E_FAIL)?;
            (self.stream, self.ready) = (Stream::Running, true);
        }
        self.time = self.time.or(time).or(Some(0));
        Ok(())
    }

    /// The next samples into the `room` bytes at `to`: how many bytes, their
    /// time and how long they last.
    fn take(&mut self, to: GuestPtr<u8>, room: u32) -> Result<(u32, Option<i64>, i64), u32> {
        let (Some(input), Some(sample)) = (&self.input, self.output) else {
            return Err(hr::MF_E_TRANSFORM_TYPE_NOT_SET);
        };
        let frame = input.frame(sample);
        if room < frame {
            return Err(hr::MF_E_BUFFERTOOSMALL);
        }
        let Some(host) = self.host.as_ref().filter(|_| self.ready) else {
            return Err(hr::MF_E_TRANSFORM_NEED_MORE_INPUT);
        };
        let bytes = host.receive(to, room).map_err(|_| hr::E_FAIL)?;
        if bytes == 0 {
            self.ready = false;
            return Err(hr::MF_E_TRANSFORM_NEED_MORE_INPUT);
        }
        let lasts = i64::from(bytes / frame) * SECOND / i64::from(input.format.rate);
        let time = self.time;
        self.time = time.map(|t| t.wrapping_add(lasts));
        Ok((bytes, time, lasts))
    }
}

struct Decoder(RwLock<State>);

class! { Decoder in ProcessHeap { IMFTransform } }

/// A new decoder.
pub fn new() -> Result<Com<IMFTransform>, u32> {
    let state = State { input: None, output: None, host: None, stream: Stream::New, ready: false, time: None };
    Ok(create(Decoder(RwLock::new(state)))?.into_com())
}

impl Decoder {
    fn types(&self) -> (Option<Input>, Option<Sample>) {
        let state = self.0.read();
        (state.input, state.output)
    }
}

/// There is one stream each way.
fn stream(n: u32) -> Result<(), u32> {
    if n == 0 { Ok(()) } else { Err(hr::MF_E_INVALIDSTREAMNUMBER) }
}

/// The memory of a media buffer, unlocked when it drops.
struct Locked<'a> {
    buffer: &'a Com<IMFMediaBuffer>,
    data: GuestPtr<u8>,
    max: u32,
    len: u32,
}

impl Locked<'_> {
    fn of(buffer: &Com<IMFMediaBuffer>) -> Result<Locked<'_>, u32> {
        let (mut data, mut max, mut len) = (GuestPtr::null(), 0, 0);
        check(buffer.ptr().lock(GuestPtr::of(&mut data), GuestPtr::of(&mut max), GuestPtr::of(&mut len)))?;
        Ok(Locked { buffer, data, max, len })
    }
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        self.buffer.ptr().unlock();
    }
}

implement! {
    IMFTransform for Decoder {
        fn get_stream_limits(
            _s: Uncounted, in_min: GuestPtr<u32>, in_max: GuestPtr<u32>, out_min: GuestPtr<u32>, out_max: GuestPtr<u32>,
        ) {
            if in_min.is_null() || in_max.is_null() || out_min.is_null() || out_max.is_null() {
                return Err(hr::E_POINTER);
            }
            for limit in [in_min, in_max, out_min, out_max] {
                limit.write(1);
            }
            OK
        }
        fn get_stream_count(_s: Uncounted, inputs: GuestPtr<u32>, outputs: GuestPtr<u32>) {
            if inputs.is_null() || outputs.is_null() {
                return Err(hr::E_POINTER);
            }
            inputs.write(1);
            outputs.write(1);
            OK
        }
        /// The streams have the numbers 0 up, which this answer says.
        fn get_stream_ids(
            _s: Uncounted, _in_room: u32, _inputs: GuestPtr<u32>, _out_room: u32, _outputs: GuestPtr<u32>,
        ) {
            Err(hr::E_NOTIMPL)
        }
        fn get_input_stream_info(s: Uncounted, id: u32, info: GuestPtr<MftInputStreamInfo>) {
            stream(id)?;
            if info.is_null() {
                return Err(hr::E_POINTER);
            }
            let input = s.types().0.ok_or(hr::MF_E_TRANSFORM_TYPE_NOT_SET)?;
            field!(info, MftInputStreamInfo.max_latency).write(0);
            field!(info, MftInputStreamInfo.flags).write(0);
            field!(info, MftInputStreamInfo.size).write(input.format.block_align);
            field!(info, MftInputStreamInfo.max_lookahead).write(0);
            field!(info, MftInputStreamInfo.alignment).write(1);
            OK
        }
        fn get_output_stream_info(s: Uncounted, id: u32, info: GuestPtr<MftOutputStreamInfo>) {
            stream(id)?;
            if info.is_null() {
                return Err(hr::E_POINTER);
            }
            let (Some(input), Some(sample)) = s.types() else {
                return Err(hr::MF_E_TRANSFORM_TYPE_NOT_SET);
            };
            field!(info, MftOutputStreamInfo.flags).write(0);
            field!(info, MftOutputStreamInfo.size).write(OUTPUT_FRAMES * input.frame(sample));
            field!(info, MftOutputStreamInfo.alignment).write(1);
            OK
        }
        fn get_attributes(_s: Uncounted, _out: GuestPtr<GuestPtr<IMFAttributes>>) {
            Err(hr::E_NOTIMPL)
        }
        fn get_input_stream_attributes(_s: Uncounted, _id: u32, _out: GuestPtr<GuestPtr<IMFAttributes>>) {
            Err(hr::E_NOTIMPL)
        }
        fn get_output_stream_attributes(_s: Uncounted, _id: u32, _out: GuestPtr<GuestPtr<IMFAttributes>>) {
            Err(hr::E_NOTIMPL)
        }
        fn delete_input_stream(_s: Uncounted, _id: u32) {
            Err(hr::E_NOTIMPL)
        }
        fn add_input_streams(_s: Uncounted, _count: u32, _ids: GuestPtr<u32>) {
            Err(hr::E_NOTIMPL)
        }
        fn get_input_available_type(_s, id: u32, index: u32, out: GuestPtr<GuestPtr<IMFMediaType>>) {
            stream(id)?;
            if out.is_null() {
                return Err(hr::E_POINTER);
            }
            let (subtype, _) = INPUTS.get(index as usize).ok_or(hr::MF_E_NO_MORE_TYPES)?;
            audio(subtype)?.give(out);
            OK
        }
        fn get_output_available_type(s, id: u32, index: u32, out: GuestPtr<GuestPtr<IMFMediaType>>) {
            stream(id)?;
            if out.is_null() {
                return Err(hr::E_POINTER);
            }
            let input = s.types().0.ok_or(hr::MF_E_TRANSFORM_TYPE_NOT_SET)?;
            let sample = Sample::ALL.get(index as usize).ok_or(hr::MF_E_NO_MORE_TYPES)?;
            input.output_type(*sample)?.give(out);
            OK
        }
        fn set_input_type(s, id: u32, media_type: GuestPtr<IMFMediaType>, flags: u32) {
            stream(id)?;
            let input = if media_type.is_null() { None } else { Some(Input::read(media_type)?) };
            if flags & SET_TYPE_TEST_ONLY == 0 {
                let mut state = s.0.write();
                state.close();
                // The output's type said the input's rate and channels.
                (state.input, state.output) = (input, None);
            }
            OK
        }
        fn set_output_type(s, id: u32, media_type: GuestPtr<IMFMediaType>, flags: u32) {
            stream(id)?;
            let sample = if media_type.is_null() {
                None
            } else {
                Some(s.types().0.ok_or(hr::MF_E_TRANSFORM_TYPE_NOT_SET)?.output(media_type)?)
            };
            if flags & SET_TYPE_TEST_ONLY == 0 {
                let mut state = s.0.write();
                state.close();
                state.output = sample;
            }
            OK
        }
        fn get_input_current_type(s, id: u32, out: GuestPtr<GuestPtr<IMFMediaType>>) {
            stream(id)?;
            if out.is_null() {
                return Err(hr::E_POINTER);
            }
            s.types().0.ok_or(hr::MF_E_TRANSFORM_TYPE_NOT_SET)?.media_type()?.give(out);
            OK
        }
        fn get_output_current_type(s, id: u32, out: GuestPtr<GuestPtr<IMFMediaType>>) {
            stream(id)?;
            if out.is_null() {
                return Err(hr::E_POINTER);
            }
            let (Some(input), Some(sample)) = s.types() else {
                return Err(hr::MF_E_TRANSFORM_TYPE_NOT_SET);
            };
            input.output_type(sample)?.give(out);
            OK
        }
        fn get_input_status(s: Uncounted, id: u32, flags: GuestPtr<u32>) {
            stream(id)?;
            if flags.is_null() {
                return Err(hr::E_POINTER);
            }
            let ready = {
                let state = s.0.read();
                state.ready
            };
            flags.write(if ready { 0 } else { INPUT_ACCEPTS_DATA });
            OK
        }
        fn get_output_status(s: Uncounted, flags: GuestPtr<u32>) {
            if flags.is_null() {
                return Err(hr::E_POINTER);
            }
            let ready = {
                let state = s.0.read();
                state.ready
            };
            flags.write(if ready { OUTPUT_READY } else { 0 });
            OK
        }
        fn set_output_bounds(_s: Uncounted, _lower: i64, _upper: i64) {
            Err(hr::E_NOTIMPL)
        }
        fn process_event(_s: Uncounted, _id: u32, _event: GuestPtr<IUnknown>) {
            Err(hr::E_NOTIMPL)
        }
        /// The stream's end gives its last samples without a drain, too:
        /// FAudio sends no other message for them.
        fn process_message(s: Uncounted, message: u32, _param: usize) {
            let mut state = s.0.write();
            match message {
                COMMAND_FLUSH | NOTIFY_START_OF_STREAM => state.restart(),
                COMMAND_DRAIN | NOTIFY_END_OF_STREAM => state.finish(),
                _ => {}
            }
            OK
        }
        fn process_input(s, id: u32, sample: GuestPtr<IMFSample>, flags: u32) {
            stream(id)?;
            if sample.is_null() {
                return Err(hr::E_POINTER);
            }
            if flags != 0 {
                return Err(hr::E_INVALIDARG);
            }
            let buffer = received(|out| sample.convert_to_contiguous_buffer(out))?;
            let mut time = 0;
            let time = (sample.get_sample_time(GuestPtr::of(&mut time)) == hr::S_OK).then_some(time);
            let packets = Locked::of(&buffer)?;
            let mut state = s.0.write();
            state.feed(packets.data, packets.len, time)?;
            OK
        }
        fn process_output(
            s, flags: u32, count: u32, buffers: GuestPtr<MftOutputDataBuffer>, status: GuestPtr<u32>,
        ) {
            if flags != 0 || count != 1 {
                return Err(hr::E_INVALIDARG);
            }
            if buffers.is_null() || status.is_null() {
                return Err(hr::E_POINTER);
            }
            status.write(0);
            field!(buffers, MftOutputDataBuffer.status).write(0);
            let sample = field!(buffers, MftOutputDataBuffer.sample).read();
            if sample.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            let buffer = received(|out| sample.convert_to_contiguous_buffer(out))?;
            let ((bytes, time, lasts), room) = {
                let to = Locked::of(&buffer)?;
                let mut state = s.0.write();
                (state.take(to.data, to.max)?, to.max)
            };
            // A full buffer: there may be more (native run 52524971790).
            field!(buffers, MftOutputDataBuffer.status).write(if bytes == room { INCOMPLETE } else { 0 });
            check(buffer.ptr().set_current_length(bytes))?;
            if let Some(time) = time {
                sample.set_sample_time(time);
            }
            sample.set_sample_duration(lasts);
            OK
        }
    }
}

const _: () = assert!(wma::MAX_EXTRA >= 18, "WMA Pro's own data");
