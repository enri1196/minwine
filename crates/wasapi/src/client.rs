//! The audio client's logic (D483, D485, D486): Initialize's checks, the
//! periods and the buffer size, the client's states, the render buffer's
//! checkout, GetService's answers, the clock and the stream volume. The
//! DLL makes the operation 114 calls these decisions ask for, then tells
//! the state what happened.

use crate::device::Flow;
use crate::format::{self, Malformed, Wave};
use crate::guid::{self, Guid};
use crate::hr;
use crate::table::DeviceFormat;

/// `AUDCLNT_STREAMFLAGS_*` and `AUDCLNT_SESSIONFLAGS_*`
/// (`<audiosessiontypes.h>`).
pub const STREAMFLAGS_CROSSPROCESS: u32 = 0x0001_0000;
pub const STREAMFLAGS_LOOPBACK: u32 = 0x0002_0000;
pub const STREAMFLAGS_EVENTCALLBACK: u32 = 0x0004_0000;
pub const STREAMFLAGS_NOPERSIST: u32 = 0x0008_0000;
pub const STREAMFLAGS_RATEADJUST: u32 = 0x0010_0000;
pub const STREAMFLAGS_SRC_DEFAULT_QUALITY: u32 = 0x0800_0000;
pub const STREAMFLAGS_AUTOCONVERTPCM: u32 = 0x8000_0000;
pub const SESSIONFLAGS_EXPIREWHENUNOWNED: u32 = 0x1000_0000;
pub const SESSIONFLAGS_DISPLAY_HIDE: u32 = 0x2000_0000;
pub const SESSIONFLAGS_DISPLAY_HIDEWHENEXPIRED: u32 = 0x4000_0000;

/// The flags `Initialize` accepts (D483 item 4, step 5).
pub const ACCEPTED_FLAGS: u32 = STREAMFLAGS_CROSSPROCESS
    | STREAMFLAGS_EVENTCALLBACK
    | STREAMFLAGS_NOPERSIST
    | STREAMFLAGS_SRC_DEFAULT_QUALITY
    | STREAMFLAGS_AUTOCONVERTPCM
    | SESSIONFLAGS_EXPIREWHENUNOWNED
    | SESSIONFLAGS_DISPLAY_HIDE
    | SESSIONFLAGS_DISPLAY_HIDEWHENEXPIRED;

/// `AUDCLNT_BUFFERFLAGS_SILENT`.
pub const BUFFERFLAGS_SILENT: u32 = 0x2;

/// 100-ns units per second (`REFERENCE_TIME`).
pub const HNS_PER_SEC: u64 = 10_000_000;

/// The engine period when SDL reports no device format: 1024 frames (Task
/// 31 slice 0's SDL buffer) at the mix rate (D483 item 5).
pub const FALLBACK_BUFFER_FRAMES: u32 = 1024;

/// The largest buffer, two seconds at the stream's rate (D474 item 1).
pub const MAX_BUFFER_SECONDS: u64 = 2;

fn div_ceil(a: u128, b: u128) -> u128 {
    if b == 0 { a } else { a.div_ceil(b) }
}

fn clamp_u32(v: u128) -> u32 {
    u32::try_from(v).unwrap_or(u32::MAX)
}

/// The frames of a duration at `rate`, rounded up ("rounds up the
/// requested buffer size to the next integral number of frames"); 0 for a
/// duration of 0 or below.
pub fn frames_for(hns: i64, rate: u32) -> u32 {
    if hns <= 0 {
        return 0;
    }
    clamp_u32(div_ceil(hns as u128 * u128::from(rate), u128::from(HNS_PER_SEC)))
}

/// The duration of `frames` at `rate`, rounded up to 100 ns.
pub fn hns_for(frames: u64, rate: u32) -> i64 {
    i64::try_from(div_ceil(u128::from(frames) * u128::from(HNS_PER_SEC), u128::from(rate))).unwrap_or(i64::MAX)
}

/// `frames` at rate `from` as frames at rate `to`, rounded up.
pub fn convert_up(frames: u64, from: u32, to: u32) -> u64 {
    u64::try_from(div_ceil(u128::from(frames) * u128::from(to), u128::from(from))).unwrap_or(u64::MAX)
}

/// `frames` at rate `from` as frames at rate `to`, rounded down.
pub fn convert_down(frames: u64, from: u32, to: u32) -> u64 {
    if from == 0 {
        return frames;
    }
    u64::try_from(u128::from(frames) * u128::from(to) / u128::from(from)).unwrap_or(u64::MAX)
}

/// The engine: SDL's device buffer for the endpoint, the period every
/// client of it sees (D483 item 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Engine {
    pub buffer_frames: u32,
    pub rate: u32,
}

impl Engine {
    /// From the endpoint record's SDL device format, or the fallback.
    pub fn of(device: Option<DeviceFormat>) -> Engine {
        match device {
            Some(d) => Engine { buffer_frames: d.buffer_frames, rate: d.rate },
            None => Engine { buffer_frames: FALLBACK_BUFFER_FRAMES, rate: format::MIX_RATE },
        }
    }

    /// GetDevicePeriod's default (and minimum) period, rounded up to
    /// 100 ns; also GetStreamLatency.
    pub fn period_hns(&self) -> i64 {
        hns_for(u64::from(self.buffer_frames), self.rate)
    }

    /// The period in frames of `rate`, rounded up (IAudioClient3).
    pub fn period_frames(&self, rate: u32) -> u32 {
        u32::try_from(convert_up(u64::from(self.buffer_frames), self.rate, rate)).unwrap_or(u32::MAX)
    }

    /// The smallest buffer in frames of `rate`: the period plus the stream
    /// latency, two periods.
    pub fn min_buffer_frames(&self, rate: u32) -> u32 {
        self.period_frames(rate).saturating_mul(2)
    }

    /// The capacity OPEN is asked for: `hns` in frames of `rate`, at least
    /// the minimum.
    pub fn capacity(&self, hns: i64, rate: u32) -> u32 {
        frames_for(hns, rate).max(self.min_buffer_frames(rate))
    }

    /// GetBufferSizeLimits (D483 item 6): the minimum size and two seconds,
    /// as durations of a stream at `rate`.
    pub fn buffer_limits(&self, rate: u32) -> (i64, i64) {
        (hns_for(u64::from(self.min_buffer_frames(rate)), rate), (MAX_BUFFER_SECONDS * HNS_PER_SEC) as i64)
    }
}

/// Initialize's checks before the format (D483 item 4, steps 1 to 5).
/// `format_given` is a non-NULL `pFormat`. A refused LOOPBACK, RATEADJUST
/// or unknown bit is `E_INVALIDARG` with `log_flag` set: the DLL logs the
/// restriction once.
pub fn initialize_checks(initialized: bool, format_given: bool, mode: u32, flags: u32) -> Result<(), Refusal> {
    if initialized {
        return Err(Refusal::plain(hr::AUDCLNT_E_ALREADY_INITIALIZED));
    }
    if !format_given {
        return Err(Refusal::plain(hr::E_POINTER));
    }
    match mode {
        format::SHAREMODE_SHARED => {}
        format::SHAREMODE_EXCLUSIVE => return Err(Refusal::plain(hr::AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED)),
        _ => return Err(Refusal::plain(hr::E_INVALIDARG)),
    }
    if flags & !ACCEPTED_FLAGS != 0 {
        return Err(Refusal { hr: hr::E_INVALIDARG, log_flag: true });
    }
    Ok(())
}

/// A refusal, and whether it is a left-out flag to log once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub hr: u32,
    pub log_flag: bool,
}

impl Refusal {
    const fn plain(hr: u32) -> Refusal {
        Refusal { hr, log_flag: false }
    }
}

/// The format and capacity `Initialize` opens with (D483 item 5, D484
/// item 5).
pub fn initialize_open(
    w: Result<Wave, Malformed>,
    mix: &Wave,
    flags: u32,
    hns: i64,
    engine: &Engine,
) -> Result<(Wave, u32), u32> {
    let w = format::initialize_format(w, mix, flags & STREAMFLAGS_AUTOCONVERTPCM != 0)?;
    Ok((w, engine.capacity(hns, w.rate)))
}

/// `InitializeSharedAudioStream`'s own checks (D483 item 7): only
/// `EVENTCALLBACK`, and the one period the engine has.
pub fn shared_stream_checks(flags: u32, period: u32, engine_period: u32) -> Result<(), u32> {
    if flags & !STREAMFLAGS_EVENTCALLBACK != 0 {
        return Err(hr::E_INVALIDARG);
    }
    if period != engine_period {
        return Err(hr::AUDCLNT_E_INVALID_DEVICE_PERIOD);
    }
    Ok(())
}

/// `AudioClientProperties`' sizes: Windows 8's, and with `Options`.
pub const PROPERTIES_SIZE_V1: u32 = 12;
pub const PROPERTIES_SIZE: u32 = 16;
/// `AUDCLNT_STREAMOPTIONS_RAW | AUDCLNT_STREAMOPTIONS_MATCH_FORMAT`.
pub const ACCEPTED_OPTIONS: u32 = 0x1 | 0x2;

/// `SetClientProperties` (D483 item 6): the answer for a structure of
/// `size` bytes with `offload`, and `options` (0 for the 12-byte form).
pub fn client_properties(initialized: bool, size: u32, offload: u32, options: u32) -> Result<(), u32> {
    if initialized {
        return Err(hr::AUDCLNT_E_ALREADY_INITIALIZED);
    }
    if size != PROPERTIES_SIZE_V1 && size != PROPERTIES_SIZE {
        return Err(hr::E_INVALIDARG);
    }
    if offload != 0 {
        return Err(hr::AUDCLNT_E_ENDPOINT_OFFLOAD_NOT_CAPABLE);
    }
    if options & !ACCEPTED_OPTIONS != 0 {
        return Err(hr::E_INVALIDARG);
    }
    Ok(())
}

/// What `GetService` gives (D486 item 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    Render,
    Clock,
    StreamVolume,
    /// In D477's set, built by slice 5: `E_NOINTERFACE`, logged once.
    Later(&'static str),
}

/// `GetService(riid)` on a client of `flow`, once initialised and live.
pub fn service(iid: &Guid, flow: Flow) -> Result<Service, u32> {
    match *iid {
        guid::IID_IAUDIORENDERCLIENT if flow == Flow::Render => Ok(Service::Render),
        guid::IID_IAUDIOCAPTURECLIENT if flow == Flow::Capture => Ok(Service::Later("IAudioCaptureClient")),
        guid::IID_IAUDIORENDERCLIENT | guid::IID_IAUDIOCAPTURECLIENT => Err(hr::AUDCLNT_E_WRONG_ENDPOINT_TYPE),
        guid::IID_IAUDIOCLOCK => Ok(Service::Clock),
        guid::IID_IAUDIOSTREAMVOLUME => Ok(Service::StreamVolume),
        guid::IID_ISIMPLEAUDIOVOLUME => Ok(Service::Later("ISimpleAudioVolume")),
        guid::IID_ICHANNELAUDIOVOLUME => Ok(Service::Later("IChannelAudioVolume")),
        guid::IID_IAUDIOSESSIONCONTROL => Ok(Service::Later("IAudioSessionControl")),
        _ => Err(hr::E_NOINTERFACE),
    }
}

/// The most channels a stream has (operation 114, D468).
pub const MAX_CHANNELS: usize = 8;

/// A client's phase (D483 item 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Uninitialized,
    Stopped,
    Running,
}

/// What a `ReleaseBuffer` writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Release {
    /// 0 frames: nothing is written; any packet is released unused.
    Nothing,
    /// WRITE these frames, or silence.
    Write { frames: u32, silent: bool },
}

/// What a `Reset` does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResetAction {
    /// `S_FALSE`, no call: already reset.
    AlreadyReset,
    /// RESET, then [`Client::reset_done`].
    Reset,
}

/// A client's state, kept in the guest object as [`STATE_SIZE`] bytes and
/// changed under the client's lock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Client {
    pub phase: Phase,
    pub event_mode: bool,
    pub event_set: bool,
    pub invalidated: bool,
    /// Written or started since `Initialize` or the last `Reset`.
    pub dirty: bool,
    /// Started since `Initialize` or the last `Reset` (IAudioClock2).
    pub started: bool,
    /// The frames of the packet checked out (0: none).
    pub checkout: u32,
    pub channels: u16,
    /// The last position reported, and its epoch (monotonic clock).
    pub last_position: u64,
    pub last_epoch: u64,
    /// The stream volume's levels, one per channel (D486 item 4).
    pub volumes: [f32; MAX_CHANNELS],
}

/// The bytes a [`Client`] takes in the guest object.
pub const STATE_SIZE: usize = 56;

impl Default for Client {
    fn default() -> Self {
        Client {
            phase: Phase::Uninitialized,
            event_mode: false,
            event_set: false,
            invalidated: false,
            dirty: false,
            started: false,
            checkout: 0,
            channels: 0,
            last_position: 0,
            last_epoch: 0,
            volumes: [1.0; MAX_CHANNELS],
        }
    }
}

fn get_u32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn get_u64(b: &[u8], o: usize) -> u64 {
    u64::from(get_u32(b, o)) | u64::from(get_u32(b, o + 4)) << 32
}

/// A valid volume level: 0.0 to 1.0 (NaN is not).
pub fn good_level(level: f32) -> bool {
    (0.0..=1.0).contains(&level)
}

impl Client {
    /// The state in `b` (at least [`STATE_SIZE`] bytes); all zero bytes are
    /// a fresh, uninitialised client.
    pub fn decode(b: &[u8]) -> Client {
        let phase = match b[0] {
            1 => Phase::Stopped,
            2 => Phase::Running,
            _ => Phase::Uninitialized,
        };
        let bits = b[1];
        let mut volumes = [1.0f32; MAX_CHANNELS];
        if phase != Phase::Uninitialized {
            for (i, v) in volumes.iter_mut().enumerate() {
                *v = f32::from_bits(get_u32(b, 24 + 4 * i));
            }
        }
        Client {
            phase,
            event_mode: bits & 1 != 0,
            event_set: bits & 2 != 0,
            invalidated: bits & 4 != 0,
            dirty: bits & 8 != 0,
            started: bits & 16 != 0,
            channels: u16::from_le_bytes([b[2], b[3]]),
            checkout: get_u32(b, 4),
            last_position: get_u64(b, 8),
            last_epoch: get_u64(b, 16),
            volumes,
        }
    }

    pub fn encode(&self) -> [u8; STATE_SIZE] {
        let mut b = [0u8; STATE_SIZE];
        b[0] = match self.phase {
            Phase::Uninitialized => 0,
            Phase::Stopped => 1,
            Phase::Running => 2,
        };
        b[1] = u8::from(self.event_mode)
            | u8::from(self.event_set) << 1
            | u8::from(self.invalidated) << 2
            | u8::from(self.dirty) << 3
            | u8::from(self.started) << 4;
        b[2..4].copy_from_slice(&self.channels.to_le_bytes());
        b[4..8].copy_from_slice(&self.checkout.to_le_bytes());
        b[8..16].copy_from_slice(&self.last_position.to_le_bytes());
        b[16..24].copy_from_slice(&self.last_epoch.to_le_bytes());
        for (i, v) in self.volumes.iter().enumerate() {
            b[24 + 4 * i..28 + 4 * i].copy_from_slice(&v.to_bits().to_le_bytes());
        }
        b
    }

    pub fn initialized(&self) -> bool {
        self.phase != Phase::Uninitialized
    }

    fn need_init(&self) -> Result<(), u32> {
        if self.initialized() { Ok(()) } else { Err(hr::AUDCLNT_E_NOT_INITIALIZED) }
    }

    fn need_live(&self) -> Result<(), u32> {
        self.need_init()?;
        if self.invalidated { Err(hr::AUDCLNT_E_DEVICE_INVALIDATED) } else { Ok(()) }
    }

    /// `Initialize` succeeded: stopped, with `channels` at volume 1.0.
    pub fn initialized_with(&mut self, flags: u32, channels: u16) {
        *self = Client {
            phase: Phase::Stopped,
            event_mode: flags & STREAMFLAGS_EVENTCALLBACK != 0,
            channels,
            ..Client::default()
        };
    }

    /// The methods that only need `Initialize` and a live stream:
    /// GetBufferSize, GetStreamLatency, GetCurrentPadding, the clock.
    pub fn query(&self) -> Result<(), u32> {
        self.need_live()
    }

    /// `Start` (D483 item 3): `Ok` means START_STREAM, then [`Self::started`].
    pub fn start(&self) -> Result<(), u32> {
        self.need_live()?;
        if self.event_mode && !self.event_set {
            return Err(hr::AUDCLNT_E_EVENTHANDLE_NOT_SET);
        }
        if self.phase == Phase::Running {
            return Err(hr::AUDCLNT_E_NOT_STOPPED);
        }
        Ok(())
    }

    pub fn started(&mut self) {
        self.phase = Phase::Running;
        self.dirty = true;
        self.started = true;
    }

    /// `Stop`: `Ok(true)` means STOP_STREAM (S_OK), `Ok(false)` S_FALSE.
    pub fn stop(&self) -> Result<bool, u32> {
        self.need_init()?;
        Ok(self.phase == Phase::Running)
    }

    pub fn stopped(&mut self) {
        if self.initialized() {
            self.phase = Phase::Stopped;
        }
    }

    /// `Reset` (D483 item 3).
    pub fn reset(&self) -> Result<ResetAction, u32> {
        self.need_init()?;
        if self.phase == Phase::Running {
            return Err(hr::AUDCLNT_E_NOT_STOPPED);
        }
        if self.checkout != 0 {
            return Err(hr::AUDCLNT_E_BUFFER_OPERATION_PENDING);
        }
        if self.invalidated {
            return Err(hr::AUDCLNT_E_DEVICE_INVALIDATED);
        }
        Ok(if self.dirty { ResetAction::Reset } else { ResetAction::AlreadyReset })
    }

    pub fn reset_done(&mut self) {
        self.dirty = false;
        self.started = false;
        self.last_position = 0;
    }

    /// `SetEventHandle(handle)` (D485 item 4): `Ok` means EVENT.
    pub fn set_event(&self, handle: u64) -> Result<(), u32> {
        self.need_init()?;
        if !self.event_mode {
            return Err(hr::AUDCLNT_E_EVENTHANDLE_NOT_EXPECTED);
        }
        if handle == 0 {
            return Err(hr::E_INVALIDARG);
        }
        Ok(())
    }

    /// `GetService(riid)` (D486 item 1), after the pointer check.
    pub fn service(&self, iid: &Guid, flow: Flow) -> Result<Service, u32> {
        self.need_live()?;
        service(iid, flow)
    }

    /// `GetBuffer(frames)`'s checks before the free space (D485 item 2,
    /// steps 2 to 4): `Ok(false)` for 0 frames (S_OK, nothing written),
    /// `Ok(true)` when the free space is to be read.
    pub fn get_buffer(&self, frames: u32) -> Result<bool, u32> {
        if self.checkout != 0 {
            return Err(hr::AUDCLNT_E_OUT_OF_ORDER);
        }
        if self.invalidated {
            return Err(hr::AUDCLNT_E_DEVICE_INVALIDATED);
        }
        Ok(frames != 0)
    }

    /// The free space's check (step 5), and the checkout.
    pub fn check_out(&mut self, frames: u32, capacity: u32, padding: u32) -> Result<(), u32> {
        if frames > capacity.saturating_sub(padding) {
            return Err(hr::AUDCLNT_E_BUFFER_TOO_LARGE);
        }
        self.checkout = frames;
        Ok(())
    }

    /// `ReleaseBuffer(frames, flags)` (D485 item 3). A refusal at the
    /// flags, the order or the size keeps the packet checked out; `Ok`
    /// releases it.
    pub fn release_buffer(&mut self, frames: u32, flags: u32) -> Result<Release, u32> {
        if flags & !BUFFERFLAGS_SILENT != 0 {
            return Err(hr::E_INVALIDARG);
        }
        if frames == 0 {
            self.checkout = 0;
            return Ok(Release::Nothing);
        }
        if self.checkout == 0 {
            return Err(hr::AUDCLNT_E_OUT_OF_ORDER);
        }
        if frames > self.checkout {
            return Err(hr::AUDCLNT_E_INVALID_SIZE);
        }
        self.checkout = 0;
        if self.invalidated {
            return Err(hr::AUDCLNT_E_DEVICE_INVALIDATED);
        }
        self.dirty = true;
        Ok(Release::Write { frames, silent: flags & BUFFERFLAGS_SILENT != 0 })
    }

    /// The clock's position in frames (D486 item 3): `consumed` of `epoch`,
    /// never below the last one reported in that epoch.
    pub fn position(&mut self, epoch: u64, consumed: u64) -> u64 {
        if epoch != self.last_epoch {
            self.last_epoch = epoch;
            self.last_position = 0;
        }
        self.last_position = self.last_position.max(consumed);
        self.last_position
    }

    /// `SetChannelVolume(i, level)`.
    pub fn set_channel_volume(&mut self, i: u32, level: f32) -> Result<(), u32> {
        self.need_live()?;
        if i >= u32::from(self.channels) || !good_level(level) {
            return Err(hr::E_INVALIDARG);
        }
        self.volumes[i as usize] = level;
        Ok(())
    }

    /// `GetChannelVolume(i)`.
    pub fn channel_volume(&self, i: u32) -> Result<f32, u32> {
        self.need_live()?;
        if i >= u32::from(self.channels) {
            return Err(hr::E_INVALIDARG);
        }
        Ok(self.volumes[i as usize])
    }

    /// `SetAllVolumes(count, levels)`: all or nothing.
    pub fn set_all_volumes(&mut self, levels: &[f32]) -> Result<(), u32> {
        self.need_live()?;
        if levels.len() != usize::from(self.channels) || !levels.iter().all(|&l| good_level(l)) {
            return Err(hr::E_INVALIDARG);
        }
        self.volumes[..levels.len()].copy_from_slice(levels);
        Ok(())
    }

    /// `GetAllVolumes(count)`'s check: the levels to copy.
    pub fn all_volumes(&self, count: u32) -> Result<&[f32], u32> {
        self.need_live()?;
        if count != u32::from(self.channels) {
            return Err(hr::E_INVALIDARG);
        }
        Ok(&self.volumes[..usize::from(self.channels)])
    }

    /// GAIN's factors: the levels, or `None` when all are 1.0.
    pub fn factors(&self) -> Option<&[f32]> {
        let v = &self.volumes[..usize::from(self.channels).min(MAX_CHANNELS)];
        if v.iter().all(|&l| l == 1.0) { None } else { Some(v) }
    }
}

/// The clock's frequency and position in bytes (D486 item 3).
pub fn clock_frequency(w: &Wave) -> u64 {
    u64::from(w.avg_bytes())
}

pub fn clock_bytes(frames: u64, w: &Wave) -> u64 {
    frames.saturating_mul(u64::from(w.block_align()))
}
