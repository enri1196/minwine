//! `IMFMediaEngine` and `IMFMediaEngineEx`: the program's calls.
//!
//! What a method answers that Learn does not say is inferred, from HTML5's
//! media element, which the engine is modelled on (D1660).

use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::com::{
    Com, Guid, IMFByteStream, IMFMediaEngine, IMFMediaEngineEx, IMFMediaEngineNotify, IMFMediaError, IMFMediaTimeRange,
    IUnknown,
};
use guest_common::object::{Answer, FALSE, OK, Shared, create};
use guest_common::ptr::{self, GuestSlice};
use guest_common::{class, implement};
use mfcore::engine::{self as rules, event, network, ready};
use mfcore::{hr, ids, vt};
use nt_types::Ptr;
use nt_types::abi::PropVariant;

use crate::GuestPtr;
use crate::base::{self, Note, absent, function, no_interface, now};
use crate::imports::{ProcessHeap, RwLock};
use crate::picture::{self, Pixels, Way};
use crate::playback::{self, Core, Request, Source, State, Units};
use crate::values;

/// What an engine is made with.
pub struct Settings {
    pub flags: u32,
    pub category: u32,
    pub role: u32,
}

struct Engine {
    core: Shared<Core>,
    /// The program's `IMFDXGIDeviceManager`. Pictures are decoded in memory,
    /// and go through the device of the texture that they are copied into.
    manager: RwLock<Option<Com<IUnknown>>>,
    /// The memory a picture is drawn in, between two pictures.
    spare: RwLock<Option<Pixels>>,
    flags: u32,
    category: AtomicU32,
    real_time: AtomicU32,
}

class! { Engine in ProcessHeap { IMFMediaEngineEx }
    fn part(&self, iid: &Guid) -> Result<Com<IUnknown>, u32> {
        Err(no_interface("the engine", iid))
    }
    fn end(&self) {
        // Nobody waits here: this can be the program's own callback.
        self.core.quit();
        self.let_go();
    }
}

/// An engine that tells `callback`.
pub fn new(
    callback: Com<IMFMediaEngineNotify>,
    manager: Option<Com<IUnknown>>,
    settings: Settings,
) -> Result<Com<IMFMediaEngine>, u32> {
    let has = |flag| settings.flags & flag != 0;
    let core =
        playback::start(callback, has(rules::create::AUDIO_ONLY), has(rules::create::FORCE_MUTE), settings.role)?;
    let engine = create(Engine {
        core,
        manager: RwLock::new(manager),
        spare: RwLock::new(None),
        flags: settings.flags,
        category: AtomicU32::new(settings.category),
        real_time: AtomicU32::new(u32::from(has(rules::create::REAL_TIME_MODE))),
    })?;
    Ok(engine.into_com::<IMFMediaEngineEx>().into_base())
}

/// The longest address that is read.
const MAX_ADDRESS: usize = 0x8000;

/// The program's string, with its NUL left out.
pub fn units(text: GuestPtr<u16>) -> Result<Units, u32> {
    let mut copy = Vec::new_in(ProcessHeap::new());
    if !text.is_null() {
        let text = GuestSlice::new(text, ptr::wcslen(text.addr()).min(MAX_ADDRESS)); // raw-address: the string's length
        copy.try_reserve(text.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
        copy.extend(text.iter());
    }
    Ok(copy)
}

/// Write `v`, if there is a place for it.
fn put<T: ptr::Pod>(out: GuestPtr<T>, v: T) -> Answer {
    if out.is_null() {
        return Err(hr::E_POINTER);
    }
    out.write(v);
    OK
}

/// The 16 bytes of a `PROPVARIANT` that are there in both widths.
fn put_value(out: GuestPtr<PropVariant>, kind: u16, v: u64) -> Answer {
    put(out.cast(), [u64::from(kind), v])
}

impl Engine {
    fn let_go(&self) {
        let (manager, source) = (self.manager.write().take(), self.core.state.write().request.take());
        drop((manager, source));
    }

    /// Change the state and wake the player. Nothing goes on after `Shutdown`.
    fn change<R>(&self, f: impl FnOnce(&mut State, u64) -> Result<R, u32>) -> Result<R, u32> {
        let r = self.core.change(|s| if s.quit { Err(hr::MF_E_SHUTDOWN) } else { f(s, now()) });
        self.core.work.set();
        r
    }

    fn look<R>(&self, f: impl FnOnce(&State) -> R) -> R {
        f(&self.core.state.read())
    }

    /// As [`look`](Self::look), for a method that can fail.
    fn ask<R>(&self, f: impl FnOnce(&State) -> R) -> Result<R, u32> {
        self.look(|s| if s.quit { Err(hr::MF_E_SHUTDOWN) } else { Ok(f(s)) })
    }

    fn load(&self, source: Source, address: Units) -> Answer {
        let old = self.change(|s, now| {
            let address = core::mem::replace(&mut s.address, address);
            Ok((s.load(Request::New(source), now), address))
        })?;
        drop(old);
        OK
    }

    fn seek(&self, time: f64) -> Answer {
        if time.is_nan() {
            return Err(hr::E_INVALIDARG);
        }
        let old = self.change(|s, now| {
            let end = s.medium.duration.unwrap_or(i64::MAX);
            let at = rules::from_seconds(time).clamp(0, end);
            if s.ready != ready::NOTHING {
                return Ok(Some(s.start_seek(at, now)));
            }
            // Before there is a medium, it is where that one will start.
            if s.network == network::LOADING {
                s.seek = Some(at);
            }
            Ok(None)
        })?;
        drop(old);
        OK
    }

    fn play(&self) -> Answer {
        let old = self.change(|s, now| {
            let old = s.ended.then(|| s.start_seek(0, now));
            if s.paused {
                s.paused = false;
                s.say(event::PLAY);
                if s.ready == ready::ENOUGH_DATA {
                    s.say(event::PLAYING);
                }
            }
            s.run_clock(now);
            Ok(old)
        })?;
        drop(old);
        OK
    }

    /// Ranges of the medium's time: one from its start, as long as the medium.
    fn whole(&self, out: GuestPtr<GuestPtr<IMFMediaTimeRange>>) -> Answer {
        if out.is_null() {
            return Err(hr::E_POINTER);
        }
        out.write(GuestPtr::null());
        let medium = self.ask(|s| (s.ready != ready::NOTHING).then_some(s.medium.duration).flatten())?;
        values::ranges(medium.map(|d| (0.0, rules::seconds(d))))?.give(out);
        OK
    }

    fn tick(&self, out: GuestPtr<i64>) -> Answer {
        if out.is_null() {
            return Err(hr::E_POINTER);
        }
        let mut old = Default::default();
        let time = self.change(|s, now| {
            s.ticked = true;
            Ok(s.advance(now, &mut old).then(|| s.shown.as_ref().map(|p| p.time)).flatten())
        })?;
        drop(old);
        match time {
            Some(time) => put(out, time),
            None => FALSE,
        }
    }

    fn transfer(
        &self,
        to: GuestPtr<IUnknown>,
        source: GuestPtr<[f32; 4]>,
        target: GuestPtr<[i32; 4]>,
        border: GuestPtr<[u8; 4]>,
    ) -> Answer {
        if to.is_null() {
            return Err(hr::E_POINTER);
        }
        let mut old = Default::default();
        let shown = self.change(|s, now| {
            // A program that never asks for the time gets what is due now.
            if !s.ticked {
                s.advance(now, &mut old);
            }
            Ok(s.shown.clone().map(|p| (p, s.medium.pixel)))
        })?;
        drop(old);
        let Some((picture, pixel)) = shown else {
            if base::first(Note::NoPicture) {
                base::say(format_args!("TransferVideoFrame before there is a picture: MF_E_INVALIDREQUEST (D1660)"));
            }
            return Err(hr::MF_E_INVALIDREQUEST);
        };
        let all = if source.is_null() { [0.0, 0.0, 1.0, 1.0] } else { source.read() };
        let way = Way {
            source: rules::source_of(all, picture.width, picture.height).ok_or(hr::E_INVALIDARG)?,
            target: (!target.is_null()).then(|| target.read()),
            border: if border.is_null() { [0, 0, 0, 0xFF] } else { border.read() },
        };
        // The device's code runs without the lock; two threads at once draw in
        // memory of their own.
        let mut spare = self.spare.write().take().unwrap_or_else(|| Vec::new_in(ProcessHeap::new()));
        let answer = picture::transfer(&picture, pixel, to, &way, &mut spare);
        let other = self.spare.write().replace(spare);
        drop(other);
        answer
    }

    /// The address as a `BSTR`, which the program frees.
    fn address(&self, out: GuestPtr<GuestPtr<u16>>) -> Answer {
        type SysAllocStringLen = extern "system" fn(text: GuestPtr<u16>, units: u32) -> GuestPtr<u16>;
        if out.is_null() {
            return Err(hr::E_POINTER);
        }
        out.write(GuestPtr::null());
        let mut copy = Vec::new_in(ProcessHeap::new());
        self.ask(|s| {
            copy.try_reserve(s.address.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
            copy.extend_from_slice(&s.address);
            Ok::<(), u32>(())
        })??;
        let make = function::<SysAllocStringLen>("oleaut32.dll", c"SysAllocStringLen").ok_or(hr::E_FAIL)?;
        let text = make.call((ptr::start_of(&copy), copy.len() as u32));
        if text.is_null() {
            return Err(hr::E_OUTOFMEMORY);
        }
        put(out, text)
    }
}

implement! {
    IMFMediaEngineEx for Engine {
        IMFMediaEngine {
            fn get_error(s: Uncounted, out: GuestPtr<GuestPtr<IMFMediaError>>) {
                if out.is_null() {
                    return Err(hr::E_POINTER);
                }
                out.write(GuestPtr::null());
                // NULL: no error.
                let (code, why) = s.ask(|s| s.error)?;
                if code != rules::error::NONE {
                    values::error(code, why)?.give(out);
                }
                OK
            }
            fn set_error_code(s: Uncounted, code: i32) {
                if !(0..=5).contains(&code) {
                    return Err(hr::E_INVALIDARG);
                }
                s.change(|s, _| {
                    s.error = (code as u32, 0);
                    OK
                })
            }
            fn set_source_elements(_s: Uncounted, _elements: GuestPtr<IUnknown>) {
                absent(0, "IMFMediaEngine::SetSourceElements")
            }
            fn set_source(s, url: GuestPtr<u16>) {
                s.load(Source::Address(units(url)?), units(url)?)
            }
            fn get_current_source(s, url: GuestPtr<GuestPtr<u16>>) {
                s.address(url)
            }
            fn get_network_state(s: Uncounted) -> u32 {
                s.look(|s| s.network)
            }
            fn get_preload(s: Uncounted) -> i32 {
                s.look(|s| s.preload)
            }
            fn set_preload(s: Uncounted, preload: i32) {
                s.change(|s, _| {
                    s.preload = preload;
                    OK
                })
            }
            fn get_buffered(s: Uncounted, out: GuestPtr<GuestPtr<IMFMediaTimeRange>>) {
                s.whole(out)
            }
            fn load_source(s) {
                let old = s.change(|s, now| {
                    Ok((s.network != network::EMPTY || s.request.is_some()).then(|| s.load(Request::Again, now)))
                })?;
                drop(old);
                OK
            }
            fn can_play_type(s: Uncounted, kind: GuestPtr<u16>, answer: GuestPtr<i32>) {
                s.ask(|_| ())?;
                put(answer, rules::can_play(&units(kind)?))
            }
            fn get_ready_state(s: Uncounted) -> u32 {
                s.look(|s| s.ready)
            }
            fn is_seeking(s: Uncounted) -> u32 {
                s.look(|s| u32::from(s.seeking))
            }
            fn get_current_time(s: Uncounted) -> f64 {
                s.look(|s| rules::seconds(s.time(now())))
            }
            fn set_current_time(s, time: f64) {
                s.seek(time)
            }
            fn get_start_time(_s: Uncounted) -> f64 {
                0.0
            }
            fn get_duration(s: Uncounted) -> f64 {
                // NaN: not known yet. A source without an end has an infinite one.
                s.look(|s| match s.medium.duration {
                    _ if s.ready == ready::NOTHING => f64::NAN,
                    Some(d) => rules::seconds(d),
                    None => f64::INFINITY,
                })
            }
            fn is_paused(s: Uncounted) -> u32 {
                s.look(|s| u32::from(s.paused))
            }
            fn get_default_playback_rate(s: Uncounted) -> f64 {
                s.look(|s| s.default_rate)
            }
            fn set_default_playback_rate(s: Uncounted, rate: f64) {
                s.change(|s, _| {
                    if !plays_at(rate) {
                        return Err(hr::MF_E_UNSUPPORTED_RATE);
                    }
                    s.default_rate = rate;
                    s.say(event::RATE_CHANGE);
                    OK
                })
            }
            fn get_playback_rate(s: Uncounted) -> f64 {
                s.look(|s| s.clock.rate())
            }
            fn set_playback_rate(s: Uncounted, rate: f64) {
                s.change(|s, now| {
                    if !plays_at(rate) {
                        return Err(hr::MF_E_UNSUPPORTED_RATE);
                    }
                    s.clock.set_rate(rate, now);
                    s.say(event::RATE_CHANGE);
                    OK
                })
            }
            fn get_played(_s: Uncounted, _out: GuestPtr<GuestPtr<IMFMediaTimeRange>>) {
                absent(1, "IMFMediaEngine::GetPlayed")
            }
            fn get_seekable(s: Uncounted, out: GuestPtr<GuestPtr<IMFMediaTimeRange>>) {
                s.whole(out)
            }
            fn is_ended(s: Uncounted) -> u32 {
                s.look(|s| u32::from(s.ended))
            }
            fn get_auto_play(s: Uncounted) -> u32 {
                s.look(|s| u32::from(s.autoplay))
            }
            fn set_auto_play(s: Uncounted, on: u32) {
                s.change(|s, _| {
                    s.autoplay = on != 0;
                    OK
                })
            }
            fn get_loop(s: Uncounted) -> u32 {
                s.look(|s| u32::from(s.looping))
            }
            fn set_loop(s: Uncounted, on: u32) {
                s.change(|s, _| {
                    s.looping = on != 0;
                    OK
                })
            }
            fn play(s) {
                s.play()
            }
            fn pause(s: Uncounted) {
                s.change(|s, now| {
                    if !s.paused {
                        s.paused = true;
                        s.run_clock(now);
                        s.say(event::TIME_UPDATE);
                        s.say(event::PAUSE);
                    }
                    OK
                })
            }
            fn get_muted(s: Uncounted) -> u32 {
                s.look(|s| u32::from(s.muted))
            }
            fn set_muted(s: Uncounted, on: u32) {
                let forced = s.flags & rules::create::FORCE_MUTE != 0;
                s.change(|s, _| {
                    s.muted = on != 0 || forced;
                    s.say(event::VOLUME_CHANGE);
                    OK
                })
            }
            fn get_volume(s: Uncounted) -> f64 {
                s.look(|s| s.volume)
            }
            fn set_volume(s: Uncounted, volume: f64) {
                s.change(|s, _| {
                    if !(0.0..=1.0).contains(&volume) {
                        return Err(hr::E_INVALIDARG);
                    }
                    s.volume = volume;
                    s.say(event::VOLUME_CHANGE);
                    OK
                })
            }
            fn has_video(s: Uncounted) -> u32 {
                s.look(|s| u32::from(s.medium.has_video))
            }
            fn has_audio(s: Uncounted) -> u32 {
                s.look(|s| u32::from(s.medium.has_audio))
            }
            fn get_native_video_size(s: Uncounted, width: GuestPtr<u32>, height: GuestPtr<u32>) {
                let m = s.ask(|s| s.medium)?;
                if !m.has_video {
                    return Err(hr::MF_E_INVALIDREQUEST);
                }
                write_both(width, height, (m.width, m.height))
            }
            fn get_video_aspect_ratio(s: Uncounted, x: GuestPtr<u32>, y: GuestPtr<u32>) {
                let m = s.ask(|s| s.medium)?;
                if !m.has_video {
                    return Err(hr::MF_E_INVALIDREQUEST);
                }
                write_both(x, y, rules::aspect_ratio(m.width * m.pixel.0, m.height * m.pixel.1))
            }
            fn shutdown(s) {
                if !s.core.quit() {
                    return Err(hr::MF_E_SHUTDOWN);
                }
                s.core.join();
                s.let_go();
                OK
            }
            fn transfer_video_frame(
                s, to: GuestPtr<IUnknown>, source: GuestPtr<[f32; 4]>, target: GuestPtr<[i32; 4]>,
                border: GuestPtr<[u8; 4]>,
            ) {
                s.transfer(to, source, target, border)
            }
            fn on_video_stream_tick(s: Uncounted, time: GuestPtr<i64>) {
                s.tick(time)
            }
        }
        IMFMediaEngineEx {
            fn set_source_from_byte_stream(s, stream: GuestPtr<IMFByteStream>, url: GuestPtr<u16>) {
                let stream = Com::of(stream).ok_or(hr::E_POINTER)?;
                s.load(Source::Stream(stream), units(url)?)
            }
            fn get_statistics(s: Uncounted, id: i32, value: GuestPtr<PropVariant>) {
                const FRAMES_RENDERED: i32 = 0;
                const FRAMES_DROPPED: i32 = 1;
                let (rendered, dropped) = s.ask(|s| (s.rendered, s.dropped))?;
                match id {
                    FRAMES_RENDERED => put_value(value, vt::UINT32, rendered.into()),
                    FRAMES_DROPPED => put_value(value, vt::UINT32, dropped.into()),
                    _ => absent(2, "IMFMediaEngineEx::GetStatistics of bytes or buffers"),
                }
            }
            fn update_video_stream(
                _s: Uncounted, _source: GuestPtr<[f32; 4]>, _target: GuestPtr<[i32; 4]>, _border: GuestPtr<[u8; 4]>,
            ) {
                absent(3, "IMFMediaEngineEx::UpdateVideoStream")
            }
            fn get_balance(s: Uncounted) -> f64 {
                s.look(|s| s.balance)
            }
            fn set_balance(s: Uncounted, balance: f64) {
                s.change(|s, _| {
                    if !(-1.0..=1.0).contains(&balance) {
                        return Err(hr::E_INVALIDARG);
                    }
                    s.balance = balance;
                    s.say(event::BALANCE_CHANGE);
                    OK
                })
            }
            fn is_playback_rate_supported(_s: Uncounted, rate: f64) -> u32 {
                u32::from(plays_at(rate))
            }
            fn frame_step(_s: Uncounted, _forward: u32) {
                absent(4, "IMFMediaEngineEx::FrameStep")
            }
            fn get_resource_characteristics(s: Uncounted, flags: GuestPtr<u32>) {
                // MFMEDIASOURCE_CAN_SEEK and _CAN_PAUSE.
                const SEEK_AND_PAUSE: u32 = 0x2 | 0x4;
                s.ask(|_| ())?;
                put(flags, SEEK_AND_PAUSE)
            }
            fn get_presentation_attribute(s: Uncounted, key: GuestPtr<Guid>, value: GuestPtr<PropVariant>) {
                if key.is_null() {
                    return Err(hr::E_POINTER);
                }
                let duration = s.ask(|s| s.medium.duration)?;
                if key.read() == ids::MF_PD_DURATION {
                    return put_value(value, vt::UINT64, duration.ok_or(hr::MF_E_ATTRIBUTENOTFOUND)? as u64);
                }
                absent(5, "IMFMediaEngineEx::GetPresentationAttribute but for the duration")
            }
            fn get_number_of_streams(s: Uncounted, count: GuestPtr<u32>) {
                let m = s.ask(|s| s.medium)?;
                put(count, u32::from(m.has_video) + u32::from(m.has_audio))
            }
            fn get_stream_attribute(_s: Uncounted, _stream: u32, _key: GuestPtr<Guid>, _value: GuestPtr<PropVariant>) {
                absent(6, "IMFMediaEngineEx::GetStreamAttribute")
            }
            fn get_stream_selection(_s: Uncounted, _stream: u32, _on: GuestPtr<u32>) {
                absent(7, "IMFMediaEngineEx::GetStreamSelection")
            }
            fn set_stream_selection(_s: Uncounted, _stream: u32, _on: u32) {
                absent(8, "IMFMediaEngineEx::SetStreamSelection")
            }
            fn apply_stream_selections(_s: Uncounted) {
                absent(9, "IMFMediaEngineEx::ApplyStreamSelections")
            }
            fn is_protected(s: Uncounted, on: GuestPtr<u32>) {
                s.ask(|_| ())?;
                put(on, 0)
            }
            fn insert_video_effect(_s: Uncounted, _effect: GuestPtr<IUnknown>, _optional: u32) {
                absent(10, "IMFMediaEngineEx::InsertVideoEffect")
            }
            fn insert_audio_effect(_s: Uncounted, _effect: GuestPtr<IUnknown>, _optional: u32) {
                absent(11, "IMFMediaEngineEx::InsertAudioEffect")
            }
            fn remove_all_effects(s: Uncounted) {
                // There are none.
                s.ask(|_| ())?;
                OK
            }
            fn set_timeline_marker_timer(s: Uncounted, time: f64) {
                s.change(|s, _| {
                    s.marker = Some(time);
                    OK
                })
            }
            fn get_timeline_marker_timer(s: Uncounted, time: GuestPtr<f64>) {
                // NaN: none.
                put(time, s.ask(|s| s.marker)?.unwrap_or(f64::NAN))
            }
            fn cancel_timeline_marker_timer(s: Uncounted) {
                s.change(|s, _| {
                    s.marker = None;
                    OK
                })
            }
            fn is_stereo_3d(_s: Uncounted) -> u32 {
                0
            }
            fn get_stereo_3d_frame_packing_mode(s: Uncounted, mode: GuestPtr<i32>) {
                // MF_MEDIA_ENGINE_S3D_PACKING_MODE_NONE.
                s.ask(|_| ())?;
                put(mode, 0)
            }
            fn set_stereo_3d_frame_packing_mode(_s: Uncounted, _mode: i32) {
                absent(12, "IMFMediaEngineEx::SetStereo3DFramePackingMode")
            }
            fn get_stereo_3d_render_mode(_s: Uncounted, _mode: GuestPtr<i32>) {
                absent(13, "IMFMediaEngineEx::GetStereo3DRenderMode")
            }
            fn set_stereo_3d_render_mode(_s: Uncounted, _mode: i32) {
                absent(14, "IMFMediaEngineEx::SetStereo3DRenderMode")
            }
            fn enable_windowless_swapchain_mode(_s: Uncounted, _on: u32) {
                absent(15, "IMFMediaEngineEx::EnableWindowlessSwapchainMode")
            }
            fn get_video_swapchain_handle(_s: Uncounted, _handle: GuestPtr<Ptr>) {
                absent(16, "IMFMediaEngineEx::GetVideoSwapchainHandle")
            }
            fn enable_horizontal_mirror_mode(s: Uncounted, on: u32) {
                if on != 0 {
                    return absent(17, "IMFMediaEngineEx::EnableHorizontalMirrorMode");
                }
                s.ask(|_| ())?;
                OK
            }
            fn get_audio_stream_category(s: Uncounted, category: GuestPtr<u32>) {
                s.ask(|_| ())?;
                put(category, s.category.load(Ordering::Relaxed))
            }
            fn set_audio_stream_category(s: Uncounted, category: u32) {
                s.ask(|_| ())?;
                s.category.store(category, Ordering::Relaxed);
                OK
            }
            fn get_audio_endpoint_role(s: Uncounted, role: GuestPtr<u32>) {
                s.ask(|_| ())?;
                put(role, s.core.role.load(Ordering::Relaxed))
            }
            fn set_audio_endpoint_role(s: Uncounted, role: u32) {
                // The next source's.
                s.ask(|_| ())?;
                s.core.role.store(role, Ordering::Relaxed);
                OK
            }
            fn get_real_time_mode(s: Uncounted, on: GuestPtr<u32>) {
                s.ask(|_| ())?;
                put(on, s.real_time.load(Ordering::Relaxed))
            }
            fn set_real_time_mode(s: Uncounted, on: u32) {
                // Pictures come as early as they can without it too.
                s.ask(|_| ())?;
                s.real_time.store(u32::from(on != 0), Ordering::Relaxed);
                OK
            }
            fn set_current_time_ex(s, time: f64, _mode: i32) {
                // The approximate mode may be as exact as the normal one.
                s.seek(time)
            }
            fn enable_time_update_timer(s: Uncounted, on: u32) {
                s.change(|s, _| {
                    s.time_updates = on != 0;
                    OK
                })
            }
        }
    }
}

/// The rates the clock takes: forward, up to eight times as fast.
fn plays_at(rate: f64) -> bool {
    rate > 0.0 && rate <= 8.0
}

/// Two numbers, each of which the program may leave out.
fn write_both(a: GuestPtr<u32>, b: GuestPtr<u32>, v: (u32, u32)) -> Answer {
    for (p, v) in [(a, v.0), (b, v.1)] {
        if !p.is_null() {
            p.write(v);
        }
    }
    OK
}
