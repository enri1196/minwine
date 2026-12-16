//! The audio client's logic (D483, D485, D486): Initialize's checks, the
//! periods and the buffer size, the client's states, the render buffer's
//! checkout, GetService's answers, the clock and the stream volume. The
//! DLL makes the operation 114 calls these decisions ask for, then tells
//! the state what happened.

use core::mem::{offset_of, size_of};

use nt_types::abi::AudioClientProperties;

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

/// `_AUDCLNT_BUFFERFLAGS`.
pub const BUFFERFLAGS_DATA_DISCONTINUITY: u32 = 0x1;
pub const BUFFERFLAGS_SILENT: u32 = 0x2;
pub const BUFFERFLAGS_TIMESTAMP_ERROR: u32 = 0x4;

/// 100-ns units per second (`REFERENCE_TIME`).
pub const HNS_PER_SEC: u64 = 10_000_000;

/// The engine period when SDL reports no device format: 480 frames at the
/// mix rate, the SDL device buffer minwine asks for (10 ms, Windows'
/// shared-mode engine period, D939; D483 item 5).
pub const FALLBACK_BUFFER_FRAMES: u32 = 480;

/// The largest buffer, two seconds at the stream's rate (D474 item 1).
pub const MAX_BUFFER_SECONDS: u64 = 2;

fn div_ceil(a: u128, b: u128) -> u128 {
    if b == 0 { a } else { a.div_ceil(b) }
}

fn clamp_u32(v: u128) -> u32 {
    u32::try_from(v).unwrap_or(u32::MAX)
}

/// The frames of a duration at `rate`, rounded down; 0 for a duration of
/// 0 or below. The Initialize page says the size is rounded up to whole
/// frames, but native run r4 gave 96000 frames at 48000 Hz for 20000001
/// (`init-mix-20000001 0x0 frames=96000`, D517): Windows does not round a
/// part of a frame up.
pub fn frames_for(hns: i64, rate: u32) -> u32 {
    if hns <= 0 {
        return 0;
    }
    clamp_u32(hns as u128 * u128::from(rate) / u128::from(HNS_PER_SEC))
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

/// The stream flags Windows knows: the accepted ones and the two minwine
/// leaves out (D477 item 1).
pub const KNOWN_FLAGS: u32 = ACCEPTED_FLAGS | STREAMFLAGS_LOOPBACK | STREAMFLAGS_RATEADJUST;

/// Initialize's checks before the format (D483 item 4, steps 1 to 5,
/// amended by D517). `format_given` is a non-NULL `pFormat`; `hns` the
/// buffer duration. Exclusive mode is `AUDCLNT_E_UNSUPPORTED_FORMAT`, the
/// answer IsFormatSupported gives every exclusive format here (native run
/// r4's `m9_wasapi` got it for the mix format); a bit no flag names is
/// `AUDCLNT_E_INVALID_STREAM_FLAG` (r4 `init-mix-badflag`); LOOPBACK and
/// RATEADJUST, left out, are `E_INVALIDARG` with `log_flag` set (the DLL
/// logs the restriction once; Windows accepts LOOPBACK on a render
/// endpoint, r4 `init-mix-loopback 0x0`); `SRC_DEFAULT_QUALITY` without
/// `AUTOCONVERTPCM` is `E_INVALIDARG` (r4 `init-src-only-*`, for every
/// format); a negative duration `E_INVALIDARG` (r4 `init-mix-negative`).
pub fn initialize_checks(
    initialized: bool,
    format_given: bool,
    mode: u32,
    flags: u32,
    hns: i64,
) -> Result<(), Refusal> {
    if initialized {
        return Err(Refusal::plain(hr::AUDCLNT_E_ALREADY_INITIALIZED));
    }
    if !format_given {
        return Err(Refusal::plain(hr::E_POINTER));
    }
    match mode {
        format::SHAREMODE_SHARED => {}
        format::SHAREMODE_EXCLUSIVE => return Err(Refusal::plain(hr::AUDCLNT_E_UNSUPPORTED_FORMAT)),
        _ => return Err(Refusal::plain(hr::E_INVALIDARG)),
    }
    if flags & !KNOWN_FLAGS != 0 {
        return Err(Refusal::plain(hr::AUDCLNT_E_INVALID_STREAM_FLAG));
    }
    if flags & !ACCEPTED_FLAGS != 0 {
        return Err(Refusal { hr: hr::E_INVALIDARG, log_flag: true });
    }
    if flags & STREAMFLAGS_SRC_DEFAULT_QUALITY != 0 && flags & STREAMFLAGS_AUTOCONVERTPCM == 0 {
        return Err(Refusal::plain(hr::E_INVALIDARG));
    }
    if hns < 0 {
        return Err(Refusal::plain(hr::E_INVALIDARG));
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
pub const PROPERTIES_SIZE_V1: u32 = offset_of!(AudioClientProperties, options) as u32;
pub const PROPERTIES_SIZE: u32 = size_of::<AudioClientProperties>() as u32;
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

/// What `GetService` gives (D486 item 1, D488 item 1, D489 item 9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    Render,
    Capture,
    Clock,
    StreamVolume,
    /// The client's session's ISimpleAudioVolume.
    SimpleVolume,
    /// The client's session's IChannelAudioVolume.
    ChannelVolume,
    /// The client's session's IAudioSessionControl (and 2).
    SessionControl,
}

/// `GetService(riid)` on a client of `flow`, once initialised and live.
pub fn service(iid: &Guid, flow: Flow) -> Result<Service, u32> {
    match *iid {
        guid::IID_IAUDIORENDERCLIENT if flow == Flow::Render => Ok(Service::Render),
        guid::IID_IAUDIOCAPTURECLIENT if flow == Flow::Capture => Ok(Service::Capture),
        guid::IID_IAUDIORENDERCLIENT | guid::IID_IAUDIOCAPTURECLIENT => Err(hr::AUDCLNT_E_WRONG_ENDPOINT_TYPE),
        guid::IID_IAUDIOCLOCK => Ok(Service::Clock),
        guid::IID_IAUDIOSTREAMVOLUME => Ok(Service::StreamVolume),
        guid::IID_ISIMPLEAUDIOVOLUME => Ok(Service::SimpleVolume),
        guid::IID_ICHANNELAUDIOVOLUME => Ok(Service::ChannelVolume),
        guid::IID_IAUDIOSESSIONCONTROL => Ok(Service::SessionControl),
        // A client not initialized with RATEADJUST (minwine has none, D477
        // item 1): native run r4 `render-getservice-clockadj 0x80070057
        // null` (D517).
        guid::IID_IAUDIOCLOCKADJUSTMENT => Err(hr::E_INVALIDARG),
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

/// A client's state, kept in the guest object as a [`ClientState`] and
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
    /// Capture (D488): the frames of the packet in the client's buffer,
    /// checked out or kept by `ReleaseBuffer(0)` (0: none), and its flags,
    /// device position and query time.
    pub held: u32,
    pub held_flags: u32,
    pub held_position: u64,
    pub held_qpc: u64,
    /// Capture: the last `GetBuffer` answered `AUDCLNT_S_BUFFER_EMPTY`, so
    /// one `ReleaseBuffer(0)` is allowed (D488 item 5).
    pub empty_get: bool,
    /// Capture: a packet was handed out since `Initialize` (D519: the first
    /// one carries `DATA_DISCONTINUITY`).
    pub delivered: bool,
    /// An `Initialize` was refused `AUDCLNT_E_ALREADY_INITIALIZED` (D526:
    /// native run r8 `replay-again-only`, `replay-again-null`): from then on
    /// GetStreamLatency and two services answer as Windows' do.
    pub again: bool,
}

nt_types::abi_struct! {
    #[layout(size = 88, no_padding, plain)]
    /// A [`Client`] as mmdevapi keeps it in its client object, at the
    /// offsets `Client::encode` and `Client::decode` used before: a layout
    /// private to wasapi and mmdevapi, which no other code reads. The
    /// object is the program's to reach, so mmdevapi copies it in and out
    /// under the client's lock (D688 rule 1).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct ClientState {
        /// 0 uninitialised, 1 stopped, 2 running.
        pub phase: u8 = 0,
        /// Bit 0 `event_mode`, 1 `event_set`, 2 `invalidated`, 3 `dirty`,
        /// 4 `started`.
        pub flags: u8 = 1,
        pub channels: u16 = 2,
        pub checkout: u32 = 4,
        pub last_position: u64 = 8,
        pub last_epoch: u64 = 16,
        /// Read only once initialised (all 1.0 before).
        pub volumes: [f32; MAX_CHANNELS] = 24,
        pub held: u32 = 56,
        pub held_flags: u32 = 60,
        pub held_position: u64 = 64,
        pub held_qpc: u64 = 72,
        /// Bit 0 `empty_get`, 1 `delivered`, 2 `again`.
        pub capture: u8 = 80,
        pub _pad: [u8; 7] = 81,
    }
}

/// The bytes a [`Client`] takes in the guest object.
pub const STATE_SIZE: usize = size_of::<ClientState>();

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
            held: 0,
            held_flags: 0,
            held_position: 0,
            held_qpc: 0,
            empty_get: false,
            delivered: false,
            again: false,
        }
    }
}

/// A valid volume level: 0.0 to 1.0 (NaN is not).
pub fn good_level(level: f32) -> bool {
    (0.0..=1.0).contains(&level)
}

/// The client a state holds; all zero (the default) is a fresh,
/// uninitialised client.
impl From<ClientState> for Client {
    fn from(s: ClientState) -> Client {
        let phase = match s.phase {
            1 => Phase::Stopped,
            2 => Phase::Running,
            _ => Phase::Uninitialized,
        };
        let (bits, capture) = (s.flags, s.capture);
        Client {
            phase,
            event_mode: bits & 1 != 0,
            event_set: bits & 2 != 0,
            invalidated: bits & 4 != 0,
            dirty: bits & 8 != 0,
            started: bits & 16 != 0,
            channels: s.channels,
            checkout: s.checkout,
            last_position: s.last_position,
            last_epoch: s.last_epoch,
            volumes: if phase == Phase::Uninitialized { [1.0; MAX_CHANNELS] } else { s.volumes },
            held: s.held,
            held_flags: s.held_flags,
            held_position: s.held_position,
            held_qpc: s.held_qpc,
            empty_get: capture & 1 != 0,
            delivered: capture & 2 != 0,
            again: capture & 4 != 0,
        }
    }
}

impl From<&Client> for ClientState {
    fn from(c: &Client) -> ClientState {
        ClientState {
            phase: match c.phase {
                Phase::Uninitialized => 0,
                Phase::Stopped => 1,
                Phase::Running => 2,
            },
            flags: u8::from(c.event_mode)
                | u8::from(c.event_set) << 1
                | u8::from(c.invalidated) << 2
                | u8::from(c.dirty) << 3
                | u8::from(c.started) << 4,
            channels: c.channels,
            checkout: c.checkout,
            last_position: c.last_position,
            last_epoch: c.last_epoch,
            volumes: c.volumes,
            held: c.held,
            held_flags: c.held_flags,
            held_position: c.held_position,
            held_qpc: c.held_qpc,
            capture: u8::from(c.empty_get) | u8::from(c.delivered) << 1 | u8::from(c.again) << 2,
            _pad: [0; 7],
        }
    }
}

impl Client {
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

    /// `IAudioClient::Initialize`'s checks before the format
    /// ([`initialize_checks`]) on this client. A call refused
    /// `AUDCLNT_E_ALREADY_INITIALIZED`, whatever its arguments, leaves the
    /// client with [`Client::again`] set (D526: native run r8
    /// `replay-again-only-again 0x88890002`, `replay-again-null-again-null
    /// 0x88890002`, each followed by the state).
    pub fn check_initialize(&mut self, format_given: bool, mode: u32, flags: u32, hns: i64) -> Result<(), Refusal> {
        let r = initialize_checks(self.initialized(), format_given, mode, flags, hns);
        if matches!(r, Err(Refusal { hr: hr::AUDCLNT_E_ALREADY_INITIALIZED, .. })) {
            self.again = true;
        }
        r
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

    /// `GetStreamLatency`, after the pointer check: [`Client::query`], then
    /// `AUDCLNT_E_DEVICE_INVALIDATED` after a second Initialize, although
    /// the stream lives (D526: native run r8 `replay-exact-latency
    /// 0x88890004` with `-buffersize 0x0`, `-reset 0x0`, `-render 0x0`).
    pub fn latency(&self) -> Result<(), u32> {
        self.query()?;
        if self.again { Err(hr::AUDCLNT_E_DEVICE_INVALIDATED) } else { Ok(()) }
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
        self.held = 0;
        self.empty_get = false;
    }

    /// `SetEventHandle(handle)` (D485 item 4, amended by D517): `Ok` means
    /// EVENT. A second call, once an event is set, is `E_UNEXPECTED`
    /// (native run r4 `render-seteventhandle-again 0x8000ffff`, the same
    /// handle again).
    pub fn set_event(&self, handle: u64) -> Result<(), u32> {
        self.need_init()?;
        if !self.event_mode {
            return Err(hr::AUDCLNT_E_EVENTHANDLE_NOT_EXPECTED);
        }
        if handle == 0 {
            return Err(hr::E_INVALIDARG);
        }
        if self.event_set {
            return Err(hr::E_UNEXPECTED);
        }
        Ok(())
    }

    /// `GetService(riid)` (D486 item 1), after the pointer check. After a
    /// second Initialize, ISimpleAudioVolume and IAudioClockAdjustment are
    /// `AUDCLNT_E_NOT_INITIALIZED`; every other IID answers as before (D526:
    /// native run r8 `replay-exact-simplevol`, `-clockadj 0x88890001`, with
    /// `-capture 0x88890003`, `-random 0x80004002`, `-render 0x0`).
    pub fn service(&self, iid: &Guid, flow: Flow) -> Result<Service, u32> {
        self.need_live()?;
        if self.again && matches!(*iid, guid::IID_ISIMPLEAUDIOVOLUME | guid::IID_IAUDIOCLOCKADJUSTMENT) {
            return Err(hr::AUDCLNT_E_NOT_INITIALIZED);
        }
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

    /// The next capture packet's frames (D488 items 2 and 3): a kept packet,
    /// else the smaller of the frames `ready` and one engine `period`.
    pub fn next_packet(&self, ready: u32, period: u32) -> u32 {
        if self.held != 0 { self.held } else { ready.min(period.max(1)) }
    }

    /// `IAudioCaptureClient::GetBuffer`'s checks after the pointers (D488
    /// item 4, steps 2 to 4).
    pub fn capture_get(&self) -> Result<CaptureGet, u32> {
        if self.checkout != 0 {
            return Err(hr::AUDCLNT_E_OUT_OF_ORDER);
        }
        if self.invalidated {
            return Err(hr::AUDCLNT_E_DEVICE_INVALIDATED);
        }
        Ok(if self.held != 0 { CaptureGet::Kept } else { CaptureGet::Read })
    }

    /// A kept packet is checked out again.
    pub fn capture_kept(&mut self) -> CapturePacket {
        self.checkout = self.held;
        self.empty_get = false;
        CapturePacket { frames: self.held, flags: self.held_flags, position: self.held_position, qpc: self.held_qpc }
    }

    /// A READ gave `p.frames` (0: `AUDCLNT_S_BUFFER_EMPTY`, D488 item 4
    /// step 5); otherwise the packet is checked out (step 6). The first
    /// packet since `Initialize` carries `DATA_DISCONTINUITY` (D519: native
    /// run r5 `capture-discontinuity-first 1`); the caller reads the flags
    /// back from [`Client::held_flags`].
    pub fn capture_read(&mut self, p: CapturePacket) -> u32 {
        if p.frames == 0 {
            self.empty_get = true;
            return hr::AUDCLNT_S_BUFFER_EMPTY;
        }
        let first = if self.delivered { 0 } else { BUFFERFLAGS_DATA_DISCONTINUITY };
        self.delivered = true;
        self.held = p.frames;
        self.checkout = p.frames;
        self.held_flags = p.flags | first;
        self.held_position = p.position;
        self.held_qpc = p.qpc;
        self.empty_get = false;
        self.dirty = true;
        hr::S_OK
    }

    /// `IAudioCaptureClient::ReleaseBuffer(frames)` (D488 item 5, amended
    /// by D517): 0 with nothing checked out is `S_OK` at any time (native
    /// run r4 `capture-release-without-get 0x0` after a whole packet was
    /// released, and `m9_wasapi_capture`'s second `ReleaseBuffer(0)`);
    /// another count is `AUDCLNT_E_OUT_OF_ORDER`.
    pub fn capture_release(&mut self, frames: u32) -> Result<(), u32> {
        if self.checkout == 0 {
            if frames == 0 {
                self.empty_get = false;
                return Ok(());
            }
            return Err(hr::AUDCLNT_E_OUT_OF_ORDER);
        }
        if frames == self.checkout {
            self.held = 0;
        } else if frames != 0 {
            return Err(hr::AUDCLNT_E_INVALID_SIZE);
        }
        self.checkout = 0;
        self.empty_get = false;
        if self.invalidated { Err(hr::AUDCLNT_E_DEVICE_INVALIDATED) } else { Ok(()) }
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

/// What `IAudioCaptureClient::GetBuffer` does once its checks passed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureGet {
    /// Hand out the packet kept by `ReleaseBuffer(0)` again.
    Kept,
    /// STATUS, then READ the next packet.
    Read,
}

/// A capture packet as `GetBuffer` hands it out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapturePacket {
    pub frames: u32,
    pub flags: u32,
    pub position: u64,
    pub qpc: u64,
}

/// A capture packet's device position and flags (D488 item 4): `first` is
/// STATUS's `captured` less its padding before the READ; READ gave `frames`
/// and `discontinuity`; `after` is the second STATUS's `(captured,
/// padding)`, read only after a discontinuity. A position the second STATUS
/// disagrees with is replaced and flagged `TIMESTAMP_ERROR`.
pub fn capture_position(first: u64, frames: u32, discontinuity: bool, after: Option<(u64, u32)>) -> (u64, u32) {
    if !discontinuity {
        return (first, 0);
    }
    let mut flags = BUFFERFLAGS_DATA_DISCONTINUITY;
    let mut position = first;
    if let Some((captured, padding)) = after {
        let second = captured.saturating_sub(u64::from(padding)).saturating_sub(u64::from(frames));
        if second != first {
            position = second;
            flags |= BUFFERFLAGS_TIMESTAMP_ERROR;
        }
    }
    (position, flags)
}

/// Scale `frames` of `w` in `buf` by one factor per channel (D488 item 9),
/// in the format's own representation, rounded to nearest. Factors of 1.0
/// leave a channel untouched; `factors` shorter than the channels leaves
/// the others.
pub fn scale(buf: &mut [u8], w: &Wave, factors: &[f32]) {
    let ch = usize::from(w.channels);
    let bytes = usize::from(w.bits / 8);
    if ch == 0 || bytes == 0 || factors.iter().take(ch).all(|&f| f == 1.0) {
        return;
    }
    let frame = ch * bytes;
    for f in buf.chunks_exact_mut(frame) {
        for (c, s) in f.chunks_exact_mut(bytes).enumerate() {
            let k = factors.get(c).copied().unwrap_or(1.0);
            if k != 1.0 {
                scale_sample(s, w.encoding == format::Encoding::Float, f64::from(k));
            }
        }
    }
}

/// Round half away from zero (`no_std` has no `f64::round`); the values
/// here fit in an `i64`.
fn round(v: f64) -> f64 {
    if v < 0.0 { -(((-v) + 0.5) as i64 as f64) } else { (v + 0.5) as i64 as f64 }
}

fn scale_sample(s: &mut [u8], float: bool, k: f64) {
    match (s.len(), float) {
        (4, true) => {
            let v = f32::from_le_bytes([s[0], s[1], s[2], s[3]]);
            s.copy_from_slice(&((f64::from(v) * k) as f32).to_le_bytes());
        }
        (1, false) => s[0] = (round((f64::from(s[0]) - 128.0) * k) + 128.0) as u8,
        (2, false) => {
            let v = i16::from_le_bytes([s[0], s[1]]);
            s.copy_from_slice(&(round(f64::from(v) * k) as i16).to_le_bytes());
        }
        (3, false) => {
            let v = i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8;
            let r = (round(f64::from(v) * k) as i32).to_le_bytes();
            s.copy_from_slice(&r[..3]);
        }
        (4, false) => {
            let v = i32::from_le_bytes([s[0], s[1], s[2], s[3]]);
            s.copy_from_slice(&(round(f64::from(v) * k) as i32).to_le_bytes());
        }
        _ => {}
    }
}

/// The clock's frequency and position in bytes (D486 item 3).
pub fn clock_frequency(w: &Wave) -> u64 {
    u64::from(w.avg_bytes())
}

pub fn clock_bytes(frames: u64, w: &Wave) -> u64 {
    frames.saturating_mul(u64::from(w.block_align()))
}
