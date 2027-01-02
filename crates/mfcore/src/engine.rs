//! The Media Engine's pure logic (mfmediaengine.dll, D1660): its constants
//! (`mfmediaengine.h`), the clock, which part of a picture goes where, and the
//! texts a program names a source with. Times are in 100-ns units.

use crate::{Guid, guid};

pub const CLSID_MFMEDIAENGINECLASSFACTORY: Guid =
    guid(0xb44392da, 0x499b, 0x446b, [0xa4, 0xcb, 0x00, 0x5f, 0xea, 0xd0, 0xe6, 0xd5]);

/// The attributes of `IMFMediaEngineClassFactory::CreateInstance`.
pub mod key {
    use super::{Guid, guid};
    pub const CALLBACK: Guid = guid(0xc60381b8, 0x83a4, 0x41f8, [0xa3, 0xd0, 0xde, 0x05, 0x07, 0x68, 0x49, 0xa9]);
    pub const DXGI_MANAGER: Guid = guid(0x065702da, 0x1094, 0x486d, [0x86, 0x17, 0xee, 0x7c, 0xc4, 0xee, 0x46, 0x48]);
    pub const PLAYBACK_HWND: Guid = guid(0xd988879b, 0x67c9, 0x4d92, [0xba, 0xa7, 0x6e, 0xad, 0xd4, 0x46, 0x03, 0x9d]);
    pub const PLAYBACK_VISUAL: Guid =
        guid(0x6debd26f, 0x6ab9, 0x4d7e, [0xb0, 0xee, 0xc6, 0x1a, 0x73, 0xff, 0xad, 0x15]);
    pub const AUDIO_CATEGORY: Guid = guid(0xc8d4c51d, 0x350e, 0x41f2, [0xba, 0x46, 0xfa, 0xeb, 0xbb, 0x08, 0x57, 0xf6]);
    pub const AUDIO_ENDPOINT_ROLE: Guid =
        guid(0xd2cb93d1, 0x116a, 0x44f2, [0x93, 0x85, 0xf7, 0xd0, 0xfd, 0xa2, 0xfb, 0x46]);
}

/// `MF_MEDIA_ENGINE_CREATEFLAGS`.
pub mod create {
    pub const AUDIO_ONLY: u32 = 0x1;
    pub const WAIT_FOR_STABLE_STATE: u32 = 0x2;
    pub const FORCE_MUTE: u32 = 0x4;
    pub const REAL_TIME_MODE: u32 = 0x8;
    pub const ALL: u32 = 0x1F;
}

/// `MF_MEDIA_ENGINE_EVENT`.
pub mod event {
    pub const LOAD_START: u32 = 1;
    pub const ABORT: u32 = 4;
    pub const ERROR: u32 = 5;
    pub const EMPTIED: u32 = 6;
    pub const PLAY: u32 = 8;
    pub const PAUSE: u32 = 9;
    pub const LOADED_METADATA: u32 = 10;
    pub const LOADED_DATA: u32 = 11;
    pub const WAITING: u32 = 12;
    pub const PLAYING: u32 = 13;
    pub const CAN_PLAY: u32 = 14;
    pub const CAN_PLAY_THROUGH: u32 = 15;
    pub const SEEKING: u32 = 16;
    pub const SEEKED: u32 = 17;
    pub const TIME_UPDATE: u32 = 18;
    pub const ENDED: u32 = 19;
    pub const RATE_CHANGE: u32 = 20;
    pub const DURATION_CHANGE: u32 = 21;
    pub const VOLUME_CHANGE: u32 = 22;
    pub const TIMELINE_MARKER: u32 = 1002;
    pub const BALANCE_CHANGE: u32 = 1003;
    pub const FIRST_FRAME_READY: u32 = 1009;
}

/// `MF_MEDIA_ENGINE_ERR`.
pub mod error {
    pub const NONE: u32 = 0;
    pub const DECODE: u32 = 3;
    pub const SRC_NOT_SUPPORTED: u32 = 4;
}

/// `MF_MEDIA_ENGINE_NETWORK`.
pub mod network {
    pub const EMPTY: u32 = 0;
    pub const IDLE: u32 = 1;
    pub const LOADING: u32 = 2;
    pub const NO_SOURCE: u32 = 3;
}

/// `MF_MEDIA_ENGINE_READY`.
pub mod ready {
    pub const NOTHING: u32 = 0;
    pub const METADATA: u32 = 1;
    pub const CURRENT_DATA: u32 = 2;
    pub const ENOUGH_DATA: u32 = 4;
}

/// A second.
pub const SECOND: i64 = 10_000_000;

/// A time the program gives in seconds; what is no time is 0.
pub fn from_seconds(s: f64) -> i64 {
    (s * SECOND as f64) as i64
}

pub fn seconds(t: i64) -> f64 {
    t as f64 / SECOND as f64
}

/// Where playback is: a time of the medium that goes on with the system's
/// clock while it runs.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    at: i64,
    since: u64,
    rate: f64,
    running: bool,
}

impl Default for Clock {
    fn default() -> Clock {
        Clock { at: 0, since: 0, rate: 1.0, running: false }
    }
}

impl Clock {
    /// The position when the system's clock says `now`.
    pub fn position(&self, now: u64) -> i64 {
        if !self.running {
            return self.at;
        }
        let passed = now.saturating_sub(self.since) as i64;
        self.at + if self.rate == 1.0 { passed } else { (passed as f64 * self.rate) as i64 }
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    /// Go to `at`, running or not as before.
    pub fn set(&mut self, at: i64, now: u64) {
        (self.at, self.since) = (at, now);
    }

    /// Run, or stand still.
    pub fn run(&mut self, running: bool, now: u64) {
        if running != self.running {
            self.set(self.position(now), now);
            self.running = running;
        }
    }

    pub fn set_rate(&mut self, rate: f64, now: u64) {
        self.set(self.position(now), now);
        self.rate = rate;
    }
}

/// What the next queued sound needs before it is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// It is in time.
    Now,
    /// Its first frames are late: leave so many out.
    Skip(u64),
    /// It is early: so many frames of silence before it.
    Silence(u64),
}

/// How far the sound may be from the clock before it is put right: a jump is
/// heard, a lip's movement that late is not seen.
pub const SYNC_TOLERANCE: i64 = SECOND / 25;

/// How sound of the time `at` fits at `cursor`, the time of the first frame
/// that the device has not got.
pub fn align(at: i64, cursor: i64, rate: u32) -> Align {
    let frames = |t: i64| t as u64 * u64::from(rate) / SECOND as u64;
    match at - cursor {
        d if d < -SYNC_TOLERANCE => Align::Skip(frames(-d)),
        d if d > SYNC_TOLERANCE => Align::Silence(frames(d)),
        _ => Align::Now,
    }
}

/// The gains of the first two channels for a balance of -1 (left) to 1.
pub fn balance_gains(balance: f64) -> [f32; 2] {
    let b = balance.clamp(-1.0, 1.0);
    [(1.0 - b.max(0.0)) as f32, (1.0 + b.min(0.0)) as f32]
}

/// A rectangle of pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Area {
    /// The `RECT` `r`, unless it is empty or reaches beyond a surface of `w`
    /// by `h` pixels.
    pub fn of_rect(r: [i32; 4], w: u32, h: u32) -> Option<Area> {
        let [left, top, right, bottom] = r.map(|v| u32::try_from(v).ok());
        let (left, top, right, bottom) = (left?, top?, right?, bottom?);
        (left < right && top < bottom && right <= w && bottom <= h).then(|| Area {
            x: left,
            y: top,
            w: right - left,
            h: bottom - top,
        })
    }
}

/// The pixels of a picture of `w` by `h` that an `MFVideoNormalizedRect` names:
/// left, top, width and height, which may lie between pixels. `None` for an
/// empty one or one beyond the picture.
pub fn source_of(r: [f32; 4], w: u32, h: u32) -> Option<[f64; 4]> {
    let [l, t, r, b] = r.map(f64::from);
    let inside = l >= 0.0 && t >= 0.0 && r <= 1.0 && b <= 1.0 && l < r && t < b;
    let (w, h) = (f64::from(w), f64::from(h));
    inside.then_some([l * w, t * h, (r - l) * w, (b - t) * h])
}

/// Where a picture `w` wide and `h` high goes in `target`: as large as it fits
/// there in its own proportions, in the middle. What is off by less than a pixel
/// fills it.
pub fn fit(w: f64, h: f64, target: Area) -> Area {
    let (tw, th) = (f64::from(target.w), f64::from(target.h));
    let scale = (tw / w).min(th / h);
    let size = |own: f64, room: u32| {
        let n = (own * scale + 0.5) as u32;
        if room.abs_diff(n) <= 1 { room } else { n.clamp(1, room) }
    };
    let (w, h) = (size(w, target.w), size(h, target.h));
    Area { x: target.x + (target.w - w) / 2, y: target.y + (target.h - h) / 2, w, h }
}

/// A place between two pixels: the first one, and how far the next one counts,
/// of 256.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Between {
    pub at: u32,
    pub part: u16,
}

/// Where pixel `i` of `n` is in the `len` pixels from `start`, in a row (or a
/// column) of `all`.
pub fn between(i: u32, n: u32, start: f64, len: f64, all: u32) -> Between {
    let p = start + (f64::from(i) + 0.5) * len / f64::from(n) - 0.5;
    let p = (p.max(0.0) * 256.0) as u64;
    let last = u64::from(all.saturating_sub(1));
    if p / 256 >= last {
        return Between { at: last as u32, part: 0 };
    }
    Between { at: (p / 256) as u32, part: (p % 256) as u16 }
}

/// `part` of 256 of `b` and the rest of `a`, for each byte.
#[inline]
fn mix(a: u32, b: u32, part: u32) -> u32 {
    const EVEN: u32 = 0x00FF_00FF;
    let low = ((a & EVEN) * (256 - part) + (b & EVEN) * part) >> 8 & EVEN;
    let high = ((a >> 8 & EVEN) * (256 - part) + (b >> 8 & EVEN) * part) & !EVEN;
    low | high
}

/// A row of pixels between the rows `top` and `bottom`, `part` of 256 of the
/// second, at the places `xs`.
pub fn scale_row(top: &[u32], bottom: &[u32], part: u16, xs: &[Between], out: &mut [u32]) {
    for (to, x) in out.iter_mut().zip(xs) {
        let (i, p) = (x.at as usize, u32::from(x.part));
        let next = (i + 1).min(top.len() - 1);
        let (a, b) = (mix(top[i], top[next], p), mix(bottom[i], bottom[next], p));
        *to = mix(a, b, u32::from(part));
    }
}

/// Blue and red change places.
pub fn swap_red_and_blue(row: &mut [u32]) {
    for p in row {
        *p = *p & 0xFF00_FF00 | p.rotate_left(16) & 0x00FF_00FF;
    }
}

/// How a `DXGI_FORMAT` of four bytes a pixel has red and blue: `true` for blue
/// first, as the decoded pictures have it. `None` for any other format.
pub fn blue_first(format: u32) -> Option<bool> {
    match format {
        // B8G8R8A8 and B8G8R8X8: UNORM, TYPELESS, UNORM_SRGB.
        87 | 88 | 90..=93 => Some(true),
        // R8G8B8A8: TYPELESS, UNORM, UNORM_SRGB.
        27..=29 => Some(false),
        _ => None,
    }
}

/// `w` by `h` in the smallest numbers.
pub fn aspect_ratio(w: u32, h: u32) -> (u32, u32) {
    let (mut a, mut b) = (w, h);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    (w.checked_div(a).unwrap_or(0), h.checked_div(a).unwrap_or(0))
}

/// `MF_MEDIA_ENGINE_CANPLAY` for a MIME type: 0 no, 1 maybe, 2 probably, which
/// is for one that names codecs the host has (D1004).
pub fn can_play(kind: &[u16]) -> i32 {
    const TYPES: [&[u8]; 9] = [
        b"video/mp4",
        b"audio/mp4",
        b"video/x-m4v",
        b"audio/x-m4a",
        b"video/quicktime",
        b"video/x-ms-wmv",
        b"audio/x-ms-wma",
        b"video/x-ms-asf",
        b"video/x-ms-wm",
    ];
    const CODECS: [&[u8]; 6] = [b"avc1", b"avc3", b"mp4a", b"wmv2", b"wma2", b"wmap"];
    let text = |s: &[u16], t: &[u8]| {
        s.len() == t.len() && s.iter().zip(t).all(|(&a, &b)| u8::try_from(a).is_ok_and(|a| a.eq_ignore_ascii_case(&b)))
    };
    let space = |&c: &u16| c == 0x20 || c == 0x09;
    let trim = |s: &[u16]| -> (usize, usize) {
        let from = s.iter().take_while(|&c| space(c)).count();
        (from, s.len() - s[from..].iter().rev().take_while(|&c| space(c)).count())
    };
    let trimmed = |s: &[u16]| {
        let (from, to) = trim(s);
        from..to
    };
    let mut parts = kind.split(|&c| c == u16::from(b';'));
    let first = parts.next().unwrap_or(&[]);
    if !TYPES.iter().any(|t| text(&first[trimmed(first)], t)) {
        return 0;
    }
    let Some(codecs) = parts.find_map(|p| {
        let p = &p[trimmed(p)];
        let eq = p.iter().position(|&c| c == u16::from(b'='))?;
        text(&p[..eq], b"codecs").then(|| &p[eq + 1..])
    }) else {
        return 1;
    };
    let known = codecs.split(|&c| c == u16::from(b',')).all(|c| {
        let c = match c.iter().position(|c| !space(c) && *c != u16::from(b'"')) {
            Some(from) => &c[from..],
            None => &[],
        };
        c.len() >= 4 && CODECS.iter().any(|k| text(&c[..4], k))
    });
    if known { 2 } else { 0 }
}

/// What the address of a source names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A file: so many units of its path.
    File(usize),
    /// Something on a network, or another scheme.
    Other,
    /// Nothing that could be either.
    Malformed,
}

/// The path of the file that `url` names, into `path` and with its NUL: a path
/// as it is, and a `file:` address without its escapes.
pub fn path_of(url: &[u16], path: &mut [u16]) -> Source {
    let is = |c: u16, b: u8| c == u16::from(b);
    let scheme = url.iter().position(|&c| is(c, b':')).unwrap_or(0);
    let named = |b: &[u8]| url.len() >= b.len() && url.iter().zip(b).all(|(&c, &b)| (c | 0x20) == u16::from(b));
    let mut n = 0;
    let mut put = |c: u16| {
        let room = n + 1 < path.len();
        if room {
            path[n] = c;
            n += 1;
        }
        room
    };
    if scheme > 1 && !named(b"file") {
        return Source::Other;
    }
    let fits = if scheme == 4 && named(b"file") {
        let rest = &url[5..];
        let slashes = rest.iter().take_while(|&&c| is(c, b'/') || is(c, b'\\')).count();
        let drive = rest.get(slashes + 1).is_some_and(|&c| is(c, b':') || is(c, b'|'));
        // `file://server/share` is a path on another machine.
        let server = slashes == 2 && !drive;
        let mut fits = !server || (put(u16::from(b'\\')) && put(u16::from(b'\\')));
        // `file:/folder` has the path's own first slash.
        let from = if drive || server { slashes } else { slashes.saturating_sub(1) };
        let mut rest = &rest[from..];
        let mut bytes = [0u8; 4];
        let mut kept = 0;
        while let [c, after @ ..] = rest {
            let digit = |i: usize| after.get(i).and_then(|&c| char::from_u32(u32::from(c))?.to_digit(16));
            if let (true, Some(high), Some(low)) = (is(*c, b'%'), digit(0), digit(1)) {
                rest = &after[2..];
                if kept == bytes.len() {
                    return Source::Malformed;
                }
                bytes[kept] = (high * 16 + low) as u8;
                kept += 1;
                if let Ok(s) = core::str::from_utf8(&bytes[..kept]) {
                    fits &= s.encode_utf16().all(&mut put);
                    kept = 0;
                }
                continue;
            }
            rest = after;
            fits &= put(if is(*c, b'/') { u16::from(b'\\') } else { *c });
        }
        fits && kept == 0
    } else {
        url.iter().all(|&c| put(c))
    };
    if !fits || n == 0 {
        return Source::Malformed;
    }
    path[n] = 0;
    Source::File(n)
}

#[cfg(test)]
mod tests;
