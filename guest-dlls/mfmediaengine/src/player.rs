//! The engine's own thread: it opens a source, has it decoded a little ahead
//! of the clock, feeds the sound device and says when something happens.
//!
//! The clock is the system's, not the sound device's: pictures come at their
//! times and a medium ends at its end whether there is a device or not, and the
//! sound is kept to the clock ([`rules::align`]).

use core::sync::atomic::Ordering;

use guest_common::com::{Com, IMFByteStream, IMFMediaBuffer, IMFMediaType, IMFSample, IMFSourceReader, received};
use guest_common::object::{Shared, check};
use mfcore::engine::{self as rules, Align, SECOND, event, network, ready};
use mfcore::{hr, ids};

use crate::GuestPtr;
use crate::base::{Note, note, now, say};
use crate::imports as k;
use crate::playback::{Core, Medium, Picture, Request, Source, State};
use crate::queue::Queue;
use crate::sound::Sound;
use crate::source;

/// Pictures decoded ahead of the one that is shown.
pub const PICTURES: usize = 4;
/// Sound decoded ahead.
const SOUND_AHEAD: i64 = SECOND / 2;
/// Sound that is there before a clock that waited goes on.
const SOUND_TO_GO_ON: i64 = SECOND / 5;
/// How often the program hears of the time.
const UPDATE: u64 = SECOND as u64 / 4;
/// How long after a device was lost, or not there, another one is looked for.
const LOOK_AGAIN: u64 = 2 * SECOND as u64;
/// How often a running engine looks at its clock and its sound device (ms).
const TURN_MS: u32 = 10;

const FIRST_VIDEO: u32 = 0xFFFF_FFFC;
const FIRST_AUDIO: u32 = 0xFFFF_FFFD;
const WHOLE_SOURCE: u32 = 0xFFFF_FFFF;
const READ_ERROR: u32 = 1;
const READ_END: u32 = 2;
/// `D3DFMT_A8R8G8B8`, which is `MFVideoFormat_ARGB32`'s first field.
const ARGB32: u32 = 21;

/// A `PROPVARIANT` with a 64-bit number, as the source reader reads and writes
/// one in both widths.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Number {
    vt: u16,
    reserved: [u16; 3],
    value: u64,
    more: u64,
}

/// What a read gave.
enum Read {
    Sample {
        time: i64,
        length: i64,
        data: Com<IMFMediaBuffer>,
    },
    /// Nothing this time.
    Gap,
    End,
}

/// A stream of the source, and how far it was read.
struct Track {
    id: u32,
    done: bool,
    /// The end of what was read, on the clock's line.
    until: i64,
}

/// Decoded sound.
struct Chunk {
    at: i64,
    data: Com<IMFMediaBuffer>,
    /// Its frames that were not played yet: from, to.
    from: u32,
    to: u32,
}

/// An open source.
struct Film {
    reader: Com<IMFSourceReader>,
    medium: Medium,
    video: Option<Track>,
    audio: Option<Track>,
    channels: u16,
    rate: u32,
    /// The length of a picture that does not say its own.
    frame: i64,
    /// Where the pass that is read starts on the clock's line.
    offset: i64,
    /// What ends before this time in the medium is not shown.
    from: i64,
    /// The last picture that was left out for it.
    passed: Option<Picture>,
    chunks: Queue<Chunk>,
}

/// The type of the format `sub` for a stream of `major`.
fn plain(major: &mfcore::Guid, sub: u32) -> Result<Com<IMFMediaType>, u32> {
    let t = received(k::MFCreateMediaType)?;
    t.ptr().base().put_guid(&ids::MF_MT_MAJOR_TYPE, major);
    t.ptr().base().put_guid(&ids::MF_MT_SUBTYPE, &ids::subtype(sub));
    Ok(t)
}

fn halves(v: u64) -> (u32, u32) {
    ((v >> 32) as u32, v as u32)
}

impl Film {
    fn open(stream: &Com<IMFByteStream>, audio_only: bool) -> Result<Film, u32> {
        check(stream.ptr().set_current_position(0))?;
        let reader = received(|out| k::MFCreateSourceReaderFromByteStream(stream.ptr(), GuestPtr::null(), out))?;
        let r = reader.ptr();
        let decoded = |id: u32, major: &mfcore::Guid, sub: u32| -> Result<Option<Com<IMFMediaType>>, u32> {
            if received(|out| r.get_native_media_type(id, 0, out)).is_err() {
                return Ok(None);
            }
            check(r.set_current_media_type(id, GuestPtr::null(), plain(major, sub)?.ptr()))?;
            received(|out| r.get_current_media_type(id, out)).map(Some)
        };
        let video = if audio_only {
            r.set_stream_selection(FIRST_VIDEO, 0);
            None
        } else {
            decoded(FIRST_VIDEO, &ids::MFMEDIATYPE_VIDEO, ARGB32)?
        };
        // Float samples.
        let audio = decoded(FIRST_AUDIO, &ids::MFMEDIATYPE_AUDIO, 3)?;
        if video.is_none() && audio.is_none() {
            return Err(hr::MF_E_UNSUPPORTED_BYTESTREAM_TYPE);
        }
        let mut medium =
            Medium { has_video: video.is_some(), has_audio: audio.is_some(), pixel: (1, 1), ..Medium::default() };
        let mut frame = SECOND / 30;
        if let Some(t) = &video {
            let t = t.ptr().base();
            (medium.width, medium.height) = halves(t.uint64(&ids::MF_MT_FRAME_SIZE).unwrap_or(0));
            if medium.width == 0 || medium.height == 0 {
                return Err(hr::MF_E_INVALIDMEDIATYPE);
            }
            if let Some(pixel) = t.uint64(&ids::MF_MT_PIXEL_ASPECT_RATIO).map(halves).filter(|p| p.0 > 0 && p.1 > 0) {
                medium.pixel = pixel;
            }
            if let Some((n, d)) = t.uint64(&ids::MF_MT_FRAME_RATE).map(halves).filter(|f| f.0 > 0 && f.1 > 0) {
                frame = SECOND * i64::from(d) / i64::from(n);
            }
        }
        let (mut channels, mut rate) = (0, 0);
        if let Some(t) = &audio {
            let t = t.ptr().base();
            channels = t.uint32(&ids::MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(0) as u16;
            rate = t.uint32(&ids::MF_MT_AUDIO_SAMPLES_PER_SECOND).unwrap_or(0);
            if channels == 0 || rate == 0 {
                return Err(hr::MF_E_INVALIDMEDIATYPE);
            }
        }
        let (mut key, mut length) = (ids::MF_PD_DURATION, Number::default());
        let known =
            r.get_presentation_attribute(WHOLE_SOURCE, GuestPtr::of(&mut key), GuestPtr::of(&mut length).cast());
        medium.duration = (known == hr::S_OK && length.value > 0).then_some(length.value as i64);
        let track = |id| Track { id, done: false, until: 0 };
        Ok(Film {
            reader,
            medium,
            video: video.map(|_| track(FIRST_VIDEO)),
            audio: audio.map(|_| track(FIRST_AUDIO)),
            channels,
            rate,
            frame,
            offset: 0,
            from: i64::MIN,
            passed: None,
            chunks: Queue::new(),
        })
    }

    /// Read on from `at` in the medium, which is at `offset` + `at` on the
    /// clock's line.
    fn go_to(&mut self, at: i64, offset: i64) -> Result<(), u32> {
        const VT_I8: u16 = 20;
        let mut place = Number { vt: VT_I8, value: at as u64, ..Number::default() };
        // GUID_NULL: a time.
        let mut format = [0u8; 16];
        check(self.reader.ptr().set_current_position(GuestPtr::of(&mut format), GuestPtr::of(&mut place).cast()))?;
        self.offset = offset;
        self.from = if at > 0 { at } else { i64::MIN };
        self.passed = None;
        for track in self.video.iter_mut().chain(&mut self.audio) {
            track.done = false;
            track.until = offset + at;
        }
        Ok(())
    }

    fn read(&self, stream: u32) -> Result<Read, u32> {
        let (mut flags, mut time) = (0u32, 0i64);
        let mut sample = GuestPtr::<IMFSample>::null();
        let answer = self.reader.ptr().read_sample(
            stream,
            0,
            GuestPtr::null(),
            GuestPtr::of(&mut flags),
            GuestPtr::of(&mut time),
            GuestPtr::of(&mut sample),
        );
        let sample = Com::from_raw(sample);
        check(answer)?;
        if flags & READ_ERROR != 0 {
            return Err(hr::MF_E_INVALIDMEDIATYPE);
        }
        let Some(sample) = sample else {
            return Ok(if flags & READ_END != 0 { Read::End } else { Read::Gap });
        };
        let mut length = 0i64;
        if sample.ptr().get_sample_duration(GuestPtr::of(&mut length)) != hr::S_OK {
            length = 0;
        }
        let data = received(|out| sample.ptr().convert_to_contiguous_buffer(out))?;
        Ok(Read::Sample { time, length, data })
    }

    /// The next picture, unless the video is over. One that ends before the place
    /// that was sought is nothing yet.
    fn picture(&mut self) -> Result<Option<Picture>, u32> {
        let Some(track) = self.video.as_ref().filter(|t| !t.done) else { return Ok(None) };
        let read = self.read(track.id)?;
        let Some(track) = &mut self.video else { return Ok(None) };
        match read {
            Read::Gap => Ok(None),
            Read::End => {
                track.done = true;
                // The last picture is there beyond its end.
                Ok(self.passed.take())
            }
            Read::Sample { time, length, data } => {
                let end = time + if length > 0 { length } else { self.frame };
                track.until = track.until.max(self.offset + end);
                let picture = Picture {
                    at: self.offset + time,
                    time,
                    pixels: data,
                    width: self.medium.width,
                    height: self.medium.height,
                };
                if end <= self.from {
                    self.passed = Some(picture);
                    return Ok(None);
                }
                self.passed = None;
                Ok(Some(picture))
            }
        }
    }

    /// Read sound until there is enough of it for the clock at `at`.
    fn listen(&mut self, at: i64) -> Result<(), u32> {
        while let Some(track) = self.audio.as_ref().filter(|t| !t.done && t.until < at + SOUND_AHEAD) {
            let read = self.read(track.id)?;
            let Some(track) = &mut self.audio else { break };
            match read {
                Read::Gap => break,
                Read::End => track.done = true,
                Read::Sample { time, data, .. } => {
                    let mut bytes = 0;
                    check(data.ptr().get_current_length(GuestPtr::of(&mut bytes)))?;
                    let frames = bytes / (4 * u32::from(self.channels));
                    let end = time + i64::from(frames) * SECOND / i64::from(self.rate);
                    track.until = track.until.max(self.offset + end);
                    if end > self.from && frames > 0 {
                        let chunk = Chunk { at: self.offset + time, data, from: 0, to: frames };
                        self.chunks.push(chunk).map_err(|_| hr::E_OUTOFMEMORY)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Everything of this pass was read.
    fn is_read(&self) -> bool {
        self.video.iter().chain(&self.audio).all(|t| t.done)
    }

    /// The end of what was read, on the clock's line.
    fn until(&self) -> i64 {
        self.video.iter().chain(&self.audio).map(|t| t.until).max().unwrap_or(self.offset)
    }

    /// Is there nothing for the clock at `at`, though there is more in the
    /// source?
    fn starves(&self, at: i64) -> bool {
        self.video.iter().chain(&self.audio).any(|t| !t.done && t.until <= at)
    }

    /// Is there enough for a clock that waits at `at` to go on?
    fn supplies(&self, at: i64, pictures: usize) -> bool {
        self.video.as_ref().is_none_or(|t| t.done || pictures >= 2)
            && self.audio.as_ref().is_none_or(|t| t.done || t.until >= at + SOUND_TO_GO_ON)
    }
}

struct Player<'a> {
    core: &'a Shared<Core>,
    source: Option<Com<IMFByteStream>>,
    film: Option<Film>,
    sound: Option<Sound>,
    /// When to look for a sound device again.
    look: u64,
    epoch: u32,
    updated: u64,
}

/// The player's whole life.
pub fn run(core: &Shared<Core>) {
    let mut player = Player { core, source: None, film: None, sound: None, look: 0, epoch: 0, updated: 0 };
    loop {
        let (quit, request, seek) = {
            let mut s = core.state.write();
            player.epoch = s.epoch;
            (s.quit, s.request.take(), s.seek.take())
        };
        if quit {
            // What the engine still has of the program's.
            drop(request);
            return;
        }
        if let Some(request) = request {
            player.open(request, seek);
        } else if let Some(at) = seek {
            player.seek(at);
        }
        let wait = player.turn();
        core.work.wait(wait);
    }
}

impl Player<'_> {
    /// Change the state, unless the program went elsewhere since the player
    /// last looked.
    fn publish<R>(&self, f: impl FnOnce(&mut State) -> R) -> Option<R> {
        self.core.change(|s| (s.epoch == self.epoch && !s.quit).then(|| f(s)))
    }

    /// The source cannot be played, or played on.
    fn fail(&mut self, code: u32, why: u32) {
        self.film = None;
        self.sound = None;
        let what = if code == rules::error::DECODE { "decoded to its end" } else { "opened" };
        say(format_args!(
            "a source could not be {what}: {why:#010x}; the program gets MF_MEDIA_ENGINE_EVENT_ERROR (D1660)"
        ));
        self.publish(|s| s.fail(code, why, now()));
    }

    fn open(&mut self, request: Request, at: Option<i64>) {
        let at = at.unwrap_or(0);
        self.film = None;
        self.sound = None;
        let opened = match request {
            Request::Again => Ok(()),
            Request::New(Source::Stream(stream)) => {
                self.source = Some(stream);
                Ok(())
            }
            Request::New(Source::Address(address)) => {
                self.source = None;
                source::open(&address).map(|stream| self.source = Some(stream))
            }
        };
        let film = opened.and_then(|()| {
            let source = self.source.as_ref().ok_or(hr::MF_E_INVALIDREQUEST)?;
            Film::open(source, self.core.audio_only)
        });
        let first = film.and_then(|film| {
            self.film = Some(film);
            self.begin(at)
        });
        if let Err(why) = first {
            return self.fail(rules::error::SRC_NOT_SUPPORTED, why);
        }
        self.find_sound(now());
        let Some(medium) = self.film.as_ref().map(|f| f.medium) else { return };
        let old = self.publish(|s| {
            let now = now();
            s.medium = medium;
            s.clock.set(at, now);
            s.network = network::IDLE;
            s.ready = ready::ENOUGH_DATA;
            s.say(event::DURATION_CHANGE);
            s.say(event::LOADED_METADATA);
            s.say(event::LOADED_DATA);
            if medium.has_video {
                s.say(event::FIRST_FRAME_READY);
            }
            s.say(event::CAN_PLAY);
            if s.autoplay && s.paused {
                s.paused = false;
                s.say(event::PLAY);
            }
            if !s.paused {
                s.say(event::PLAYING);
            }
            s.say(event::CAN_PLAY_THROUGH);
            s.run_clock(now);
            // A place that was sought while the source was opened.
            s.seek.take().map(|at| s.start_seek(at, now))
        });
        drop(old);
        self.updated = now();
    }

    /// Decode the first picture and the first sound from `at` on.
    fn begin(&mut self, at: i64) -> Result<(), u32> {
        let Some(film) = &mut self.film else { return Ok(()) };
        film.chunks.clear();
        // A new reader is at its start.
        if at > 0 || film.until() > 0 {
            film.go_to(at, 0)?;
        }
        while film.video.as_ref().is_some_and(|t| !t.done) && self.core.state.read().epoch == self.epoch {
            if let Some(picture) = film.picture()? {
                show(self.core, self.epoch, picture);
                break;
            }
        }
        film.listen(at)
    }

    fn seek(&mut self, at: i64) {
        if let Some(sound) = &mut self.sound
            && sound.empty().is_err()
        {
            self.lose_sound(now());
        }
        if let Err(why) = self.begin(at) {
            return self.fail(rules::error::DECODE, why);
        }
        self.publish(|s| {
            s.seeking = false;
            s.say(event::TIME_UPDATE);
            s.say(event::SEEKED);
            s.run_clock(now());
        });
    }

    /// Read ahead, and do what the clock says. How long there is nothing more to
    /// do, in milliseconds.
    fn turn(&mut self) -> u32 {
        let Some(film) = &mut self.film else { return u32::MAX };
        let (at, pictures, looping) = {
            let s = self.core.state.read();
            if s.epoch != self.epoch || s.quit {
                return 0;
            }
            (s.clock.position(now()), s.pictures.as_slice().len(), s.looping && !s.ended)
        };
        let mut more = false;
        let mut read = || {
            if pictures < PICTURES {
                if let Some(picture) = film.picture()? {
                    show(self.core, self.epoch, picture);
                }
                more = pictures + 1 < PICTURES && film.video.as_ref().is_some_and(|t| !t.done);
            }
            film.listen(at)?;
            let end = film.until();
            // The next pass of a loop is decoded while this one still plays.
            if looping && film.is_read() && end > film.offset {
                let next = self.core.change(|s| {
                    let next = s.epoch == self.epoch && s.next.is_none();
                    if next {
                        s.next = Some(end);
                    }
                    next
                });
                if next {
                    film.go_to(0, end)?;
                    more = true;
                }
            }
            Ok(())
        };
        if let Err(why) = read() {
            self.fail(rules::error::DECODE, why);
            return u32::MAX;
        }
        // These go when the lock is free.
        let mut gone = [const { None }; PICTURES];
        let (epoch, updated) = (self.epoch, &mut self.updated);
        let Some(turn) = self.core.change(|s| (s.epoch == epoch).then(|| Turn::take(s, film, &mut gone, updated)))
        else {
            return 0;
        };
        drop(gone);
        if self.feed(&turn).is_err() {
            self.lose_sound(now());
        }
        match turn {
            _ if more => 0,
            Turn { running: false, stalled: false, .. } => u32::MAX,
            _ => TURN_MS,
        }
    }

    fn find_sound(&mut self, now: u64) {
        let Some(film) = self.film.as_ref().filter(|f| f.audio.is_some()) else { return };
        match Sound::open(film.channels, film.rate, self.core.role.load(Ordering::Relaxed)) {
            Ok(sound) => self.sound = Some(sound),
            Err(_) => self.lose_sound(now),
        }
    }

    fn lose_sound(&mut self, now: u64) {
        note(
            Note::NoDevice,
            &[b"mfmediaengine: no sound device, or it is gone; a source plays on in time without it (D1660)"],
        );
        self.sound = None;
        self.look = now + LOOK_AGAIN;
    }

    /// Give the sound device what fits.
    fn feed(&mut self, turn: &Turn) -> Result<(), u32> {
        if self.sound.is_none() && turn.running {
            let now = now();
            if now >= self.look {
                self.find_sound(now);
            }
        }
        let Some(film) = &mut self.film else { return Ok(()) };
        let rate = film.rate;
        let length = |frames: u32| i64::from(frames) * SECOND / i64::from(rate.max(1));
        while film.chunks.as_slice().first().is_some_and(|c| c.at + length(c.to) <= turn.at) {
            film.chunks.pop_first();
        }
        let Some(sound) = &mut self.sound else { return Ok(()) };
        if turn.ended {
            return sound.empty();
        }
        if !turn.running {
            return sound.run(false);
        }
        if turn.rate != 1.0 {
            note(Note::Rate, &[b"mfmediaengine: limit a playback rate other than 1 has no sound (D1660)"]);
            return sound.empty();
        }
        let (waiting, mut space) = sound.level()?;
        let mut cursor = turn.at + length(waiting);
        while let Some(chunk) = film.chunks.first_mut().filter(|_| space > 0) {
            let frames = match rules::align(chunk.at + length(chunk.from), cursor, rate) {
                Align::Skip(n) => {
                    chunk.from = u64::from(chunk.to).min(u64::from(chunk.from) + n) as u32;
                    0
                }
                Align::Silence(n) => {
                    let n = n.min(u64::from(space)) as u32;
                    sound.silence(n)?;
                    n
                }
                Align::Now => {
                    let n = space.min(chunk.to - chunk.from);
                    sound.write(&chunk.data, chunk.from, n, turn.gains)?;
                    chunk.from += n;
                    n
                }
            };
            space -= frames;
            cursor += length(frames);
            if chunk.from == chunk.to {
                film.chunks.pop_first();
            }
        }
        sound.run(true)
    }
}

/// Queue a decoded picture, unless the program went elsewhere meanwhile.
fn show(core: &Shared<Core>, epoch: u32, picture: Picture) {
    // Kept out of the lock's life if it is not queued.
    let refused = core.change(|s| if s.epoch == epoch { s.pictures.push(picture).err() } else { Some(picture) });
    drop(refused);
}

/// What the clock said, for the sound.
struct Turn {
    at: i64,
    running: bool,
    stalled: bool,
    /// The sound that waits in the device is not for what comes now.
    ended: bool,
    rate: f64,
    gains: [f32; 3],
}

impl Turn {
    /// The end of a pass or of the medium, a lack of data, the marker and the
    /// time's events. `gone` gets the pictures that nobody will see.
    fn take(s: &mut State, film: &Film, gone: &mut [Option<Picture>; PICTURES], updated: &mut u64) -> Turn {
        let now = now();
        let at = s.clock.position(now);
        let mut gone = gone.iter_mut();
        if s.clock.is_running() {
            let end = match s.next {
                Some(next) if at >= next && s.looping => {
                    (s.base, s.next) = (next, None);
                    s.say(event::SEEKING);
                    s.say(event::SEEKED);
                    None
                }
                Some(next) => (at >= next).then_some(next),
                None => (film.is_read() && at >= film.until()).then(|| film.until()),
            };
            if let Some(end) = end {
                s.ended = true;
                s.next = None;
                s.run_clock(now);
                s.clock.set(end, now);
                while s.pictures.as_slice().last().is_some_and(|p| p.at >= end) {
                    let picture = s.pictures.pop_last();
                    if let Some(place) = gone.next() {
                        *place = picture;
                    }
                }
                s.say(event::TIME_UPDATE);
                s.say(event::ENDED);
            } else if film.starves(at) {
                s.stalled = true;
                s.run_clock(now);
                s.say(event::WAITING);
            }
        } else if s.stalled && film.supplies(at, s.pictures.as_slice().len()) {
            s.stalled = false;
            s.run_clock(now);
            if !s.paused {
                s.say(event::PLAYING);
            }
        }
        // Pictures that the program did not ask for in time.
        while s.pictures.as_slice().get(1).is_some_and(|p| p.at <= at) {
            let picture = s.pictures.pop_first();
            s.dropped += 1;
            if let Some(place) = gone.next() {
                *place = picture;
            }
        }
        let running = s.clock.is_running();
        if running && now >= *updated + UPDATE {
            *updated = now;
            if s.time_updates {
                s.say(event::TIME_UPDATE);
            }
        }
        if running && s.marker.is_some_and(|m| rules::seconds(s.time(now)) >= m) {
            s.marker = None;
            s.say(event::TIMELINE_MARKER);
        }
        let volume = if s.muted { 0.0 } else { s.volume as f32 };
        let [left, right] = rules::balance_gains(s.balance);
        Turn {
            at,
            running,
            stalled: s.stalled,
            ended: s.ended,
            rate: s.clock.rate(),
            gains: [volume * left, volume * right, volume],
        }
    }
}
