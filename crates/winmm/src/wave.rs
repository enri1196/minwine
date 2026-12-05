//! waveOut with devices (D513, D514): the open's checks and the format
//! matrix, callback targets and their deliveries, the `WAVEHDR` state
//! machine, the stream's queue with its loops and played positions,
//! `MMTIME` answers, the volume words over a session's volumes, the
//! capabilities records and `waveOutMessage`'s messages. Every rule is
//! native run r4's answer unless D513 or D514 marks it "to check".
//!
//! The guest DLL reads and writes the program's structures through the
//! [`Headers`] and [`Sink`] traits and makes the COM calls; this module
//! decides.

use core::mem::{offset_of, size_of};

use nt_types::abi::{Guid, Plain, WaveFormatEx, WaveFormatExtensible, WaveOutCapsA, WaveOutCapsW};

use crate::code::{
    MMSYSERR_BADDEVICEID, MMSYSERR_ERROR, MMSYSERR_INVALFLAG, MMSYSERR_INVALPARAM, MMSYSERR_NOERROR,
    MMSYSERR_NOTSUPPORTED, WAVERR_BADFORMAT, WAVERR_STILLPLAYING, WAVERR_UNPREPARED,
};
/// `CALLBACK_TYPEMASK` and `CALLBACK_WINDOW`, `mme`'s (the midiOut opens
/// test them too); `WHDR_PREPARED` is `mme`'s `HDR_PREPARED`.
pub use crate::mme::{CALLBACK_TYPEMASK, CALLBACK_WINDOW, HDR_PREPARED as WHDR_PREPARED};
use crate::mme::{MAPPER, WAVE_FORMAT_QUERY};
/// `MMTIME`'s size and `TIME_MS`, `time`'s (`timeGetSystemTime` fills an
/// `MMTIME` too).
pub use crate::time::{MMTIME_SIZE, TIME_MS};

// ------------------------------------------------------------ constants

pub const WHDR_DONE: u32 = 0x1;
pub const WHDR_BEGINLOOP: u32 = 0x4;
pub const WHDR_ENDLOOP: u32 = 0x8;
pub const WHDR_INQUEUE: u32 = 0x10;

/// `WOM_OPEN`, `WOM_CLOSE`, `WOM_DONE`, and the `MM_WOM_*` window messages
/// of the same values.
pub const WOM_OPEN: u32 = 0x3BB;
pub const WOM_CLOSE: u32 = 0x3BC;
pub const WOM_DONE: u32 = 0x3BD;

pub const CALLBACK_NULL: u32 = 0;
pub const CALLBACK_THREAD: u32 = 0x2_0000;
pub const CALLBACK_FUNCTION: u32 = 0x3_0000;
pub const CALLBACK_EVENT: u32 = 0x5_0000;

pub const WAVE_ALLOWSYNC: u32 = 0x2;
pub const WAVE_MAPPED: u32 = 0x4;
pub const WAVE_FORMAT_DIRECT: u32 = 0x8;
pub const WAVE_MAPPED_DEFAULT_COMMUNICATION_DEVICE: u32 = 0x10;

pub const WAVE_FORMAT_PCM: u16 = 1;
pub const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
pub const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;
pub const WAVE_FORMAT_ADPCM: u16 = 0x2;
pub const WAVE_FORMAT_IMA_ADPCM: u16 = 0x11;
pub const WAVE_FORMAT_GSM610: u16 = 0x31;
pub const WAVE_FORMAT_MPEGLAYER3: u16 = 0x55;

/// `KSDATAFORMAT_SUBTYPE_PCM` and `_IEEE_FLOAT`: their first 4 bytes are the
/// tag, the other 12 are common.
const SUBTYPE_TAIL: [u8; 12] = [0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71];

/// `KSDATAFORMAT_SUBTYPE_IEEE_FLOAT` (`float`) or `_PCM`.
fn subtype(float: bool) -> Guid {
    let t = SUBTYPE_TAIL;
    Guid::from_bytes([
        if float { 3 } else { 1 },
        0,
        0,
        0,
        t[0],
        t[1],
        t[2],
        t[3],
        t[4],
        t[5],
        t[6],
        t[7],
        t[8],
        t[9],
        t[10],
        t[11],
    ])
}

// ------------------------------------------------------------ callbacks

/// Where a stream's messages go (D513 item 5, D514 item 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Callback {
    /// `CALLBACK_NULL`, the unknown types 4, 6 and 7 (r4
    /// `wave-open-flag-0x60000 0`), and a NULL window.
    Null,
    Window(u64),
    Thread(u32),
    Function(u64),
    Event(u64),
}

impl Callback {
    /// The target `fdwOpen` and `dwCallback` name. Nothing is refused here:
    /// the window test is the caller's ([`needs_window_test`]).
    pub fn parse(flags: u32, cb: u64) -> Callback {
        match flags & CALLBACK_TYPEMASK {
            CALLBACK_WINDOW if cb != 0 => Callback::Window(cb),
            CALLBACK_THREAD => Callback::Thread(cb as u32),
            CALLBACK_FUNCTION => Callback::Function(cb),
            CALLBACK_EVENT => Callback::Event(cb),
            _ => Callback::Null,
        }
    }

    /// How `msg` (with `hdr` for `WOM_DONE`, else 0) reaches the target.
    pub fn delivery(&self, msg: u32, hwo: u64, instance: u64, hdr: u64) -> Delivery {
        match *self {
            Callback::Null => Delivery::Nothing,
            Callback::Function(0) => Delivery::Nothing,
            Callback::Function(proc) => Delivery::Call { proc, args: [hwo, u64::from(msg), instance, hdr, 0] },
            Callback::Window(hwnd) => Delivery::Post { hwnd, msg, wparam: hwo, lparam: hdr },
            Callback::Thread(tid) => Delivery::PostThread { tid, msg, wparam: hwo, lparam: hdr },
            Callback::Event(h) => Delivery::Set(h),
        }
    }
}

/// A `CALLBACK_WINDOW` with a non-NULL value: user32's `IsWindow` decides,
/// and a value that is not a window is `MMSYSERR_INVALPARAM` with `*phwo`
/// untouched (r4 `cb-bad-window-bogus 11 untouched`).
pub fn needs_window_test(flags: u32, cb: u64) -> bool {
    flags & CALLBACK_TYPEMASK == CALLBACK_WINDOW && cb != 0
}

/// One message's delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    Nothing,
    /// `waveOutProc(hwo, msg, dwInstance, dwParam1, dwParam2)`.
    Call {
        proc: u64,
        args: [u64; 5],
    },
    /// `PostMessageW`.
    Post {
        hwnd: u64,
        msg: u32,
        wparam: u64,
        lparam: u64,
    },
    /// `PostThreadMessageW`.
    PostThread {
        tid: u32,
        msg: u32,
        wparam: u64,
        lparam: u64,
    },
    /// `SetEvent`.
    Set(u64),
}

// ------------------------------------------------------------ open

/// What a stream plays to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// A following client on the default (D500 item 2, D513 item 5).
    Following,
    /// A fixed client on device `i`.
    Device(u32),
}

/// The device an open names, among `count` (D513 item 5):
/// `MMSYSERR_BADDEVICEID`, then the communications flag with a numbered
/// device `MMSYSERR_INVALFLAG` (r4 `fmt-dev0-query-comm-pcm16-2-44100 10`).
pub fn open_target(id: u32, flags: u32, count: u32) -> Result<Target, u32> {
    if id == MAPPER {
        return if count > 0 { Ok(Target::Following) } else { Err(MMSYSERR_BADDEVICEID) };
    }
    if id >= count {
        return Err(MMSYSERR_BADDEVICEID);
    }
    if flags & WAVE_MAPPED_DEFAULT_COMMUNICATION_DEVICE != 0 {
        return Err(MMSYSERR_INVALFLAG);
    }
    Ok(if flags & WAVE_MAPPED != 0 { Target::Following } else { Target::Device(id) })
}

/// Is the open only a query?
pub fn query(flags: u32) -> bool {
    flags & WAVE_FORMAT_QUERY != 0
}

// ------------------------------------------------------------ formats

/// A format minwine opens: what the client is initialised with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub float: bool,
    pub channels: u16,
    pub rate: u32,
    pub bits: u16,
    pub valid: u16,
    /// `dwChannelMask` of an extensible format.
    pub mask: Option<u32>,
}

impl Format {
    pub fn block_align(&self) -> u32 {
        u32::from(self.channels) * u32::from(self.bits / 8)
    }

    /// The format as the client gets it: a `WAVEFORMATEX` (18 bytes) or a
    /// `WAVEFORMATEXTENSIBLE` (40); the length used.
    pub fn bytes(&self) -> ([u8; 40], usize) {
        let mut b = [0u8; 40];
        let tag = match (self.mask, self.float) {
            (Some(_), _) => WAVE_FORMAT_EXTENSIBLE,
            (None, true) => WAVE_FORMAT_IEEE_FLOAT,
            (None, false) => WAVE_FORMAT_PCM,
        };
        let format = WaveFormatEx {
            format_tag: tag,
            channels: self.channels,
            samples_per_sec: self.rate,
            avg_bytes_per_sec: self.rate.saturating_mul(self.block_align()),
            block_align: self.block_align() as u16,
            bits_per_sample: self.bits,
            cb_size: 0,
        };
        let Some(mask) = self.mask else {
            format.write_to(&mut b);
            return (b, size_of::<WaveFormatEx>());
        };
        let x = WaveFormatExtensible {
            format: WaveFormatEx { cb_size: EXTENSIBLE_CB, ..format },
            valid_bits_per_sample: self.valid,
            channel_mask: mask,
            sub_format: subtype(self.float),
        };
        x.write_to(&mut b);
        (b, size_of::<WaveFormatExtensible>())
    }
}

/// Why a format is refused, besides Windows' own refusals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Windows refuses it too: the code is Windows'.
    Windows(u32),
    /// A compressed tag Windows' mapper opens through ACM (D501 item 3):
    /// `WAVERR_BADFORMAT`, logged.
    Acm,
    /// Windows accepts it, operation 114 cannot carry it (D468, D501 item
    /// 2): `WAVERR_BADFORMAT`, logged.
    Beyond,
}

impl Refusal {
    pub fn code(self) -> u32 {
        match self {
            Refusal::Windows(c) => c,
            Refusal::Acm | Refusal::Beyond => WAVERR_BADFORMAT,
        }
    }
}

/// How many bytes of the format to read, from its first 18 (or 16): 16 for
/// `WAVE_FORMAT_PCM` (a PCMWAVEFORMAT has no `cbSize`), 40 for an
/// extensible format whose `cbSize` is at least 22, else 18.
pub fn format_len(tag: u16, cb: u16) -> usize {
    match tag {
        WAVE_FORMAT_PCM => offset_of!(WaveFormatEx, cb_size),
        WAVE_FORMAT_EXTENSIBLE if cb >= EXTENSIBLE_CB => size_of::<WaveFormatExtensible>(),
        _ => size_of::<WaveFormatEx>(),
    }
}

/// `cbSize` of a `WAVEFORMATEXTENSIBLE`: the bytes after its `WAVEFORMATEX`.
const EXTENSIBLE_CB: u16 = (size_of::<WaveFormatExtensible>() - size_of::<WaveFormatEx>()) as u16;

/// The format matrix (D513 item 4) for the bytes `b` ([`format_len`] of
/// them). `device` is a numbered device opened without `WAVE_MAPPED`;
/// `open` a real open (not `WAVE_FORMAT_QUERY`); `direct` has
/// `WAVE_FORMAT_DIRECT` (no ACM conversion).
pub fn check_format(b: &[u8], device: bool, open: bool, direct: bool) -> Result<Format, Refusal> {
    let bad = Err(Refusal::Windows(WAVERR_BADFORMAT));
    // A PCMWAVEFORMAT is a WAVEFORMATEX without `cbSize`: its 16 bytes,
    // `cbSize` read as 0.
    if b.len() < offset_of!(WaveFormatEx, cb_size) {
        return bad;
    }
    let mut head = [0u8; size_of::<WaveFormatEx>()];
    let n = b.len().min(head.len());
    head[..n].copy_from_slice(&b[..n]);
    let f = WaveFormatEx::read_from(&head).unwrap_or_default();
    let (tag, channels, rate, align, bits) =
        (f.format_tag, f.channels, f.samples_per_sec, f.block_align, f.bits_per_sample);
    let (float, valid, mask) = match tag {
        WAVE_FORMAT_PCM | WAVE_FORMAT_IEEE_FLOAT => {
            if channels > 2 && device && open {
                // r4 `fmt-open-dev0-pcm16-9-48000 11` (the query answers 32).
                return Err(Refusal::Windows(MMSYSERR_INVALPARAM));
            }
            if !(1..=2).contains(&channels) {
                return bad;
            }
            (tag == WAVE_FORMAT_IEEE_FLOAT, bits, None)
        }
        WAVE_FORMAT_EXTENSIBLE => {
            let x = match WaveFormatExtensible::read_from(b) {
                Some(x) if f.cb_size >= EXTENSIBLE_CB => x,
                _ => return Err(Refusal::Windows(if device { MMSYSERR_INVALPARAM } else { WAVERR_BADFORMAT })),
            };
            let sub = x.sub_format;
            if !matches!(sub.data1, 1 | 3) || sub.to_bytes()[4..] != SUBTYPE_TAIL {
                return bad;
            }
            if channels == 0 {
                return bad;
            }
            (sub.data1 == 3, x.valid_bits_per_sample, Some(x.channel_mask))
        }
        // The tags Windows' mapper opened through ACM (r4
        // `fmt-mapper-query-adpcm 0`, `-imaadpcm`, `-gsm610`, `-mp3`).
        WAVE_FORMAT_ADPCM | WAVE_FORMAT_IMA_ADPCM | WAVE_FORMAT_GSM610 | WAVE_FORMAT_MPEGLAYER3
            if !device && !direct =>
        {
            return Err(Refusal::Acm);
        }
        _ => return bad,
    };
    if rate == 0
        || bits == 0
        || !bits.is_multiple_of(8)
        || u32::from(align) != u32::from(channels) * u32::from(bits / 8)
    {
        return bad;
    }
    let f = Format { float, channels, rate, bits, valid, mask };
    if engine_carries(&f) { Ok(f) } else { Err(Refusal::Beyond) }
}

/// Does operation 114 carry `f` (D468)?
fn engine_carries(f: &Format) -> bool {
    let sample = matches!(
        (f.float, f.bits, f.valid),
        (true, 32, 32) | (false, 8, 8) | (false, 16, 16) | (false, 24, 24) | (false, 32, 24) | (false, 32, 32)
    );
    sample && (1..=8).contains(&f.channels) && (1000..=384_000).contains(&f.rate)
}

// ------------------------------------------------------------ headers

/// `waveOutPrepareHeader` on a valid stream, from `dwFlags`: the new flags
/// (unchanged when already prepared), or `MMSYSERR_INVALPARAM` for a
/// header marked queued (D514 item 1).
pub fn prepare(flags: u32) -> Result<u32, u32> {
    if flags & WHDR_PREPARED != 0 {
        Ok(flags)
    } else if flags & WHDR_INQUEUE != 0 {
        Err(MMSYSERR_INVALPARAM)
    } else {
        Ok(flags | WHDR_PREPARED)
    }
}

/// `waveOutUnprepareHeader`'s checks before the handle: `Some` answers now
/// (a header that is not prepared), `None` goes on to the handle.
pub fn unprepare_first(flags: u32) -> Option<u32> {
    if flags & WHDR_PREPARED != 0 {
        None
    } else if flags & WHDR_INQUEUE != 0 {
        Some(MMSYSERR_INVALPARAM)
    } else {
        Some(MMSYSERR_NOERROR)
    }
}

/// `waveOutUnprepareHeader` on a valid stream: the new flags.
pub fn unprepare(flags: u32) -> Result<u32, u32> {
    if flags & WHDR_INQUEUE != 0 { Err(WAVERR_STILLPLAYING) } else { Ok(flags & !WHDR_PREPARED) }
}

/// `waveOutWrite` on a valid stream: the new flags.
pub fn write(flags: u32) -> Result<u32, u32> {
    if flags & WHDR_PREPARED == 0 {
        Err(WAVERR_UNPREPARED)
    } else if flags & WHDR_INQUEUE != 0 {
        Err(WAVERR_STILLPLAYING)
    } else {
        Ok((flags & !WHDR_DONE) | WHDR_INQUEUE)
    }
}

/// A returned header's flags.
pub fn done(flags: u32) -> u32 {
    (flags & !WHDR_INQUEUE) | WHDR_DONE
}

// ------------------------------------------------------------ the queue

/// The program's headers, as the queue reads and writes them.
pub trait Headers {
    fn flags(&self, h: u64) -> u32;
    fn set_flags(&mut self, h: u64, f: u32);
    fn length(&self, h: u64) -> u32;
    fn loops(&self, h: u64) -> u32;
    /// The queue link (`reserved`).
    fn link(&self, h: u64) -> u64;
    fn set_link(&mut self, h: u64, next: u64);
}

/// Where fed bytes go: `n` bytes of header `h` from byte `from`, to byte
/// `at` of the client's buffer.
pub trait Sink {
    fn copy(&mut self, at: u32, h: u64, from: u32, n: u32);
}

/// Headers written but not yet played whose end positions a stream keeps.
pub const MARKS: usize = 64;

/// A stream's queue, feed position, loop and played position (D514).
#[derive(Clone, Copy, Debug)]
pub struct Queue {
    head: u64,
    tail: u64,
    /// The header being fed (0: none), and its bytes already fed.
    cur: u64,
    offset: u32,
    entered: bool,
    looping: bool,
    loop_start: u64,
    loops_left: u32,
    /// The mark index the loop's first header takes.
    loop_mark: u64,
    /// The frame after each fed header, from the head's on (absolute
    /// indices `first..end`).
    marks: [u64; MARKS],
    first: u64,
    end: u64,
    /// Frames written to the client and played, since the open or reset.
    written: u64,
    played: u64,
}

impl Default for Queue {
    fn default() -> Self {
        Self::new()
    }
}

impl Queue {
    pub const fn new() -> Queue {
        Queue {
            head: 0,
            tail: 0,
            cur: 0,
            offset: 0,
            entered: false,
            looping: false,
            loop_start: 0,
            loops_left: 0,
            loop_mark: 0,
            marks: [0; MARKS],
            first: 0,
            end: 0,
            written: 0,
            played: 0,
        }
    }

    /// Is any header queued?
    pub fn queued(&self) -> bool {
        self.head != 0
    }

    /// Is anything left to feed?
    pub fn has_data(&self) -> bool {
        self.cur != 0 && self.end - self.first < MARKS as u64
    }

    /// Append header `h` (its flags already say queued).
    pub fn push(&mut self, m: &mut impl Headers, h: u64) {
        m.set_link(h, 0);
        if self.tail == 0 {
            self.head = h;
        } else {
            m.set_link(self.tail, h);
        }
        self.tail = h;
        if self.cur == 0 {
            self.cur = h;
            self.offset = 0;
            self.entered = false;
        }
    }

    fn enter(&mut self, m: &impl Headers, h: u64) {
        self.entered = true;
        if !self.looping && m.flags(h) & WHDR_BEGINLOOP != 0 {
            self.looping = true;
            self.loop_start = h;
            self.loops_left = m.loops(h).max(1);
            self.loop_mark = self.end;
        }
    }

    fn finish(&mut self, m: &impl Headers, h: u64, frame: u64) {
        self.marks[(self.end % MARKS as u64) as usize] = frame;
        self.end += 1;
        if self.looping && m.flags(h) & WHDR_ENDLOOP != 0 {
            if self.loops_left > 1 {
                self.loops_left -= 1;
                self.end = self.loop_mark;
                self.cur = self.loop_start;
                self.offset = 0;
                self.entered = true;
                return;
            }
            self.looping = false;
        }
        self.cur = m.link(h);
        self.offset = 0;
        self.entered = false;
    }

    /// Feed up to `room` frames of `block` bytes; the frames fed. A partial
    /// frame left when the queue runs out is dropped (r4
    /// `hdr-pos-delta-unaligned-length 8820`).
    pub fn fill(&mut self, m: &mut impl Headers, s: &mut impl Sink, room: u32, block: u32) -> u32 {
        let block = u64::from(block.max(1));
        let want = u64::from(room) * block;
        let mut n = 0u64;
        while n < want && self.has_data() {
            let h = self.cur;
            if !self.entered {
                self.enter(m, h);
            }
            let len = m.length(h);
            let left = len.saturating_sub(self.offset);
            let k = u64::from(left).min(want - n) as u32;
            if k > 0 {
                s.copy(n as u32, h, self.offset, k);
                n += u64::from(k);
                self.offset += k;
            }
            if self.offset >= len {
                self.finish(m, h, (self.written * block + n) / block);
            }
        }
        let frames = n / block;
        self.written += frames;
        frames as u32
    }

    /// The played position from the client's padding: written less
    /// padding, never backwards.
    pub fn update(&mut self, padding: u32) -> u64 {
        let p = self.written.saturating_sub(u64::from(padding));
        if p > self.played {
            self.played = p;
        }
        self.played
    }

    /// The played frames since the open or the last reset.
    pub fn played(&self) -> u64 {
        self.played
    }

    /// The next header whose last frame has played, unlinked and marked
    /// done; never one of an open loop.
    pub fn pop_done(&mut self, m: &mut impl Headers) -> Option<u64> {
        let h = self.head;
        if h == 0 || self.first == self.end || (self.looping && h == self.loop_start) {
            return None;
        }
        if self.marks[(self.first % MARKS as u64) as usize] > self.played {
            return None;
        }
        self.first += 1;
        Some(self.unlink(m, h))
    }

    fn unlink(&mut self, m: &mut impl Headers, h: u64) -> u64 {
        self.head = give_back(m, h);
        if self.head == 0 {
            self.tail = 0;
        }
        if self.cur == h {
            self.cur = 0;
        }
        h
    }

    /// `waveOutReset` and a lost device: the whole queue, detached, as the
    /// first header of its chain (0: none); the position goes back to 0
    /// and the feed state is cleared. The headers stay marked queued until
    /// [`give_back`] returns each, in order.
    pub fn detach(&mut self) -> u64 {
        let h = self.head;
        *self = Queue::new();
        h
    }

    /// `waveOutBreakLoop`: the pass being fed is the last.
    pub fn break_loop(&mut self) {
        if self.looping {
            self.loops_left = 1;
        }
    }
}

/// Return header `h` of a detached chain: its link cleared, `WHDR_DONE`
/// set and `WHDR_INQUEUE` cleared; the next header of the chain (0: none).
pub fn give_back(m: &mut impl Headers, h: u64) -> u64 {
    let next = m.link(h);
    m.set_link(h, 0);
    let f = m.flags(h);
    m.set_flags(h, done(f));
    next
}

// ------------------------------------------------------------ position

pub const TIME_SAMPLES: u32 = 0x2;
pub const TIME_BYTES: u32 = 0x4;

/// `waveOutGetPosition`'s checks after the handle: NULL
/// `MMSYSERR_INVALPARAM`, a short structure `MMSYSERR_ERROR` (D514 item 5).
pub fn position_check(null: bool, size: u32) -> Option<u32> {
    if null {
        Some(MMSYSERR_INVALPARAM)
    } else if size < MMTIME_SIZE {
        Some(MMSYSERR_ERROR)
    } else {
        None
    }
}

/// The `(wType, value)` for `asked`: samples, else bytes; a DWORD that
/// wraps.
pub fn position(asked: u32, frames: u64, block: u32) -> (u32, u32) {
    if asked == TIME_SAMPLES {
        (TIME_SAMPLES, frames as u32)
    } else {
        (TIME_BYTES, frames.wrapping_mul(u64::from(block)) as u32)
    }
}

// ------------------------------------------------------------ volume

/// A session's volumes for a volume word (D513 item 7): the master volume,
/// and the levels of channels 0 and 1 (`channels` 1: the low word only).
pub fn session_levels(word: u32, channels: u32) -> (f32, f32, f32) {
    let l = word & 0xFFFF;
    let r = if channels == 1 { l } else { word >> 16 };
    let m = l.max(r);
    if m == 0 {
        return (0.0, 1.0, 1.0);
    }
    (m as f32 / 65535.0, l as f32 / m as f32, r as f32 / m as f32)
}

fn level_word(level: f32) -> u32 {
    let v = (f64::from(level) * 65535.0 + 0.01).max(0.0);
    (v as u32).min(0xFFFF)
}

/// The volume word of a session: `floor(master × channel × 0xFFFF)` per
/// word (r4 `vol-after-session-channel wave=0,0x3fff1fff`); a mono
/// session's level in both words (to check).
pub fn volume_word(master: f32, ch0: f32, ch1: Option<f32>) -> u32 {
    let l = level_word(master * ch0);
    let r = ch1.map_or(l, |c| level_word(master * c));
    l | (r << 16)
}

/// Full volume, both words.
pub const FULL_VOLUME: u32 = 0xFFFF_FFFF;

// ------------------------------------------------------------ pitch, rate

/// The playback rate at 1.0 (fixed point 16.16).
pub const RATE_ONE: u32 = 0x1_0000;

// ------------------------------------------------------------ capabilities

pub const WAVEOUTCAPSW_SIZE: usize = size_of::<WaveOutCapsW>();
pub const WAVEOUTCAPSA_SIZE: usize = size_of::<WaveOutCapsA>();
/// `szPname`: 32 characters with the NUL.
pub const PNAME: usize = 32;
/// "Microsoft Sound Mapper".
pub const MAPPER_NAME: &str = "Microsoft Sound Mapper";

/// A `WAVEOUTCAPSW` (`wide`) or `WAVEOUTCAPSA` record and its size (D513
/// item 3): the mapper's, or a device's with `name` (its first 31
/// characters).
pub fn caps(name: &[u16], mapper: bool, wide: bool) -> ([u8; WAVEOUTCAPSW_SIZE], usize) {
    let mapper_name: [u16; 22] = {
        let mut n = [0u16; 22];
        for (d, s) in n.iter_mut().zip(MAPPER_NAME.bytes()) {
            *d = u16::from(s);
        }
        n
    };
    let name = if mapper { &mapper_name[..] } else { name };
    let name = &name[..name.len().min(PNAME - 1)];
    let (pid, driver_version, support) = if mapper { (2, 0x500, 0xE) } else { (100, 0xA00, 0x2E) };
    let (formats, channels) = (0xF_FFFF, 2);
    let mut b = [0u8; WAVEOUTCAPSW_SIZE];
    if wide {
        let mut wname = [0u16; PNAME];
        wname[..name.len()].copy_from_slice(name);
        let c = WaveOutCapsW { mid: 1, pid, driver_version, name: wname, formats, channels, reserved1: 0, support };
        c.write_to(&mut b);
        (b, WAVEOUTCAPSW_SIZE)
    } else {
        let mut aname = [0u8; PNAME];
        for (d, &c) in aname.iter_mut().zip(name) {
            *d = if c < 0x80 { c as u8 } else { b'?' };
        }
        let c = WaveOutCapsA { mid: 1, pid, driver_version, name: aname, formats, channels, reserved1: 0, support };
        c.write_to(&mut b);
        (b, WAVEOUTCAPSA_SIZE)
    }
}

// ------------------------------------------------------------ waveOutMessage

pub const DRV_QUERYMAPPABLE: u32 = 0x805;
pub const DRV_QUERYDEVICEINTERFACE: u32 = 0x80C;
pub const DRV_QUERYDEVICEINTERFACESIZE: u32 = 0x80D;
pub const DRV_QUERYFUNCTIONINSTANCEID: u32 = 0x811;
pub const DRV_QUERYFUNCTIONINSTANCEIDSIZE: u32 = 0x812;
pub const DRVM_MAPPER_PREFERRED_GET: u32 = 0x2015;
pub const DRVM_MAPPER_CONSOLEVOICECOM_GET: u32 = 0x2017;

/// A message to a device or the mapper (D513 item 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    /// Write the size in bytes of a string (with its NUL) to `*dw1`.
    Size(Text),
    /// Copy a string to `dw1`, `dw2` bytes.
    Copy(Text),
    /// Write the default's index to `*dw1` and 0 to `*dw2`.
    Preferred,
    /// Answer this code.
    Answer(u32),
}

/// Which string a size or copy message names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Text {
    /// The endpoint ID (empty for the mapper).
    FunctionInstance,
    /// The device-interface path (empty for the mapper).
    DeviceInterface,
}

/// `waveOutMessage(id, msg, ..)` to a device or the mapper.
pub fn message(msg: u32, mapper: bool) -> Message {
    match msg {
        DRV_QUERYFUNCTIONINSTANCEIDSIZE => Message::Size(Text::FunctionInstance),
        DRV_QUERYFUNCTIONINSTANCEID => Message::Copy(Text::FunctionInstance),
        DRV_QUERYDEVICEINTERFACESIZE => Message::Size(Text::DeviceInterface),
        DRV_QUERYDEVICEINTERFACE => Message::Copy(Text::DeviceInterface),
        DRV_QUERYMAPPABLE => Message::Answer(MMSYSERR_NOERROR),
        DRVM_MAPPER_PREFERRED_GET | DRVM_MAPPER_CONSOLEVOICECOM_GET if mapper => Message::Preferred,
        DRVM_MAPPER_PREFERRED_GET | DRVM_MAPPER_CONSOLEVOICECOM_GET => Message::Answer(MMSYSERR_INVALPARAM),
        _ => Message::Answer(MMSYSERR_NOTSUPPORTED),
    }
}

/// A size or copy message's answer for a string of `units` UTF-16 units
/// (without its NUL): `Ok(bytes)` to write, or the error for a NULL
/// pointer or a buffer of `given` bytes that is too small (to check).
/// `DEVINTERFACE_AUDIO_RENDER` as GUID text.
const RENDER_CLASS: &str = "{e6327cad-dcec-4949-ae8a-991e976a79d2}";
/// `\\?\SWD#MMDEVAPI#`.
const SWD_PREFIX: &str = "\\\\?\\SWD#MMDEVAPI#";
/// The longest device-interface path [`interface_path`] makes.
pub const PATH_UNITS: usize = 128;

/// The SWD device-interface path of the render endpoint `id` (D493): what
/// minwine answers to `DRV_QUERYDEVICEINTERFACE` (D513 item 6); its length
/// without the NUL.
pub fn interface_path(id: &[u16], out: &mut [u16; PATH_UNITS]) -> usize {
    let mut n = 0;
    let units = SWD_PREFIX.bytes().map(u16::from).chain(id.iter().copied()).chain(core::iter::once(u16::from(b'#')));
    for c in units.chain(RENDER_CLASS.bytes().map(u16::from)) {
        if n + 1 < PATH_UNITS {
            out[n] = c;
            n += 1;
        }
    }
    out[n] = 0;
    n
}

pub fn string_answer(copy: bool, out_null: bool, units: usize, given: u64) -> Result<u32, u32> {
    let bytes = ((units + 1) * 2) as u32;
    if out_null || (copy && given < u64::from(bytes)) { Err(MMSYSERR_INVALPARAM) } else { Ok(bytes) }
}
