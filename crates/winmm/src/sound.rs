//! PlaySound and sndPlaySound (D518): the flags and where a sound comes
//! from, the eight alias IDs, the registry key of an alias, the
//! application's alias name, the RIFF/WAVE parser and the one-sound slot.
//! Every rule is native runs r1 to r4's (`m9_winmm_probe`'s `ps-*` lines)
//! unless D518 marks it "to check"; run r5 settled or changed those D520
//! names.
//!
//! The guest DLL looks the sound up (registry, files, resources), plays it
//! through its own waveOut functions and waits; this module decides.

use crate::wave::{self, Format, Refusal};
use nt_types::abi::{Plain, WaveFormatEx};

// ------------------------------------------------------------ flags

pub const SND_SYNC: u32 = 0x0;
pub const SND_ASYNC: u32 = 0x1;
pub const SND_NODEFAULT: u32 = 0x2;
pub const SND_MEMORY: u32 = 0x4;
pub const SND_LOOP: u32 = 0x8;
pub const SND_NOSTOP: u32 = 0x10;
pub const SND_PURGE: u32 = 0x40;
pub const SND_APPLICATION: u32 = 0x80;
pub const SND_NOWAIT: u32 = 0x2000;
pub const SND_ALIAS: u32 = 0x1_0000;
pub const SND_FILENAME: u32 = 0x2_0000;
pub const SND_RESOURCE: u32 = 0x4_0004;
pub const SND_SENTRY: u32 = 0x8_0000;
pub const SND_RING: u32 = 0x10_0000;
pub const SND_ALIAS_ID: u32 = 0x11_0000;
pub const SND_SYSTEM: u32 = 0x20_0000;

/// `ERROR_FILE_NOT_FOUND`: an alias, a file or a search not found (r1 to
/// r4 `ps-alias-missing-nodefault 0 2`), unless [`Slot::not_found`] says 3.
pub const ERROR_FILE_NOT_FOUND: u32 = 2;
/// `ERROR_PATH_NOT_FOUND`: the same, after a sound from memory (D520).
pub const ERROR_PATH_NOT_FOUND: u32 = 3;
/// `ERROR_RESOURCE_NAME_NOT_FOUND`: an `SND_ALIAS_ID` value that is no ID
/// (r1 to r4 `ps-snd-bad-flag 0 1814`).
pub const ERROR_RESOURCE_NAME_NOT_FOUND: u32 = 1814;

/// The longest name, with its terminator ("The maximum length, including
/// the null terminator, is 256 characters").
pub const MAX_NAME: usize = 256;

/// Where the sound comes from (D518 item 2), from `pszSound` being NULL
/// and `fdwSound`, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// NULL: stop what plays, whatever the flags.
    Stop,
    /// `SND_ALIAS_ID`: `pszSound` is one of the eight IDs.
    AliasId,
    /// `SND_RESOURCE`: a `WAVE` resource of `hmod`.
    Resource,
    /// `SND_MEMORY`: a RIFF image.
    Memory,
    /// `SND_ALIAS` without `SND_FILENAME`.
    Alias,
    /// `SND_FILENAME`.
    File,
    /// No source flag, or `SND_ALIAS` with `SND_FILENAME` (D520: native run
    /// r5 `ps-alias-and-file-existing 1 0`): the alias, then the name as a
    /// file.
    Search,
}

pub fn source(null: bool, flags: u32) -> Source {
    if null {
        Source::Stop
    } else if flags & SND_ALIAS_ID == SND_ALIAS_ID {
        Source::AliasId
    } else if flags & SND_RESOURCE == SND_RESOURCE {
        Source::Resource
    } else if flags & SND_MEMORY != 0 {
        Source::Memory
    } else if flags & SND_ALIAS != 0 && flags & SND_FILENAME != 0 {
        Source::Search
    } else if flags & SND_ALIAS != 0 {
        Source::Alias
    } else if flags & SND_FILENAME != 0 {
        Source::File
    } else {
        Source::Search
    }
}

/// Does the A form pass `pszSound` through as it is (an image, an alias
/// ID, an integer resource ID), rather than convert a string?
pub fn passes_through(flags: u32, name: u64) -> bool {
    match source(name == 0, flags) {
        Source::Stop | Source::AliasId | Source::Memory => true,
        Source::Resource => name >> 16 == 0,
        _ => false,
    }
}

/// How a found sound plays (D518 item 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    /// On a thread of winmm's: `SND_ASYNC`.
    pub asynchronous: bool,
    /// Until stopped: `SND_LOOP` with `SND_ASYNC` (without it the sound
    /// plays once, to check).
    pub looped: bool,
    /// Yield to a playing sound: `SND_NOSTOP`.
    pub nostop: bool,
    /// No default sound: `SND_NODEFAULT`.
    pub nodefault: bool,
    /// The application's aliases: `SND_APPLICATION`.
    pub application: bool,
    /// Asked for the system-sounds session (played in the process's own,
    /// logged): `SND_SYSTEM`.
    pub system: bool,
}

/// `SND_PURGE`, `SND_NOWAIT`, `SND_SENTRY`, `SND_RING` and unknown bits are
/// ignored (D518 item 4).
pub fn plan(flags: u32) -> Plan {
    let asynchronous = flags & SND_ASYNC != 0;
    Plan {
        asynchronous,
        looped: asynchronous && flags & SND_LOOP != 0,
        nostop: flags & SND_NOSTOP != 0,
        nodefault: flags & SND_NODEFAULT != 0,
        application: flags & SND_APPLICATION != 0,
        system: flags & SND_SYSTEM != 0,
    }
}

// ------------------------------------------------------------ aliases

/// `sndAlias(ch0, ch1)`.
pub const fn snd_alias(c0: u8, c1: u8) -> u64 {
    c0 as u64 | (c1 as u64) << 8
}

const IDS: [(u64, &str); 8] = [
    (snd_alias(b'S', b'*'), "SystemAsterisk"),
    (snd_alias(b'S', b'?'), "SystemQuestion"),
    (snd_alias(b'S', b'H'), "SystemHand"),
    (snd_alias(b'S', b'E'), "SystemExit"),
    (snd_alias(b'S', b'S'), "SystemStart"),
    (snd_alias(b'S', b'W'), "SystemWelcome"),
    (snd_alias(b'S', b'!'), "SystemExclamation"),
    (snd_alias(b'S', b'D'), "SystemDefault"),
];

/// The alias an `SND_ALIAS_ID` value names; `None` for any other value.
pub fn alias_of_id(id: u64) -> Option<&'static str> {
    IDS.iter().find(|&&(v, _)| v == id).map(|&(_, n)| n)
}

/// The alias of the default sound (`Apps\.Default\.Default\.Current`).
pub const DEFAULT_ALIAS: &str = ".Default";
/// The scheme application of the system aliases.
pub const DEFAULT_APP: &str = ".Default";

/// Write `HKCU`'s subkey of an alias,
/// `AppEvents\Schemes\Apps\<app>\<alias>\.Current`, NUL-terminated, into
/// `out`; its length without the NUL, or `None` when it does not fit or a
/// part is empty or holds a backslash.
pub fn alias_key(app: &[u16], alias: &[u16], out: &mut [u16]) -> Option<usize> {
    let bs = u16::from(b'\\');
    let bad = |part: &[u16]| part.is_empty() || part.contains(&bs) || part.contains(&0);
    if bad(app) || bad(alias) {
        return None;
    }
    let mut n = 0;
    let mut put = |units: &mut dyn Iterator<Item = u16>| -> Option<()> {
        for u in units {
            *out.get_mut(n)? = u;
            n += 1;
        }
        Some(())
    };
    put(&mut "AppEvents\\Schemes\\Apps\\".encode_utf16())?;
    put(&mut app.iter().copied())?;
    put(&mut core::iter::once(bs))?;
    put(&mut alias.iter().copied())?;
    put(&mut "\\.Current".encode_utf16())?;
    put(&mut core::iter::once(0))?;
    Some(n - 1)
}

/// The application's alias name: the executable's file name without its
/// directory and its last extension (D518 item 2, to check).
pub fn app_name(path: &[u16]) -> &[u16] {
    let start = path.iter().rposition(|&c| c == u16::from(b'\\') || c == u16::from(b'/')).map_or(0, |i| i + 1);
    let file = &path[start..];
    match file.iter().rposition(|&c| c == u16::from(b'.')) {
        Some(0) | None => file,
        Some(dot) => &file[..dot],
    }
}

// ------------------------------------------------------------ RIFF/WAVE

/// A WAVE image's format and data (D518 item 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wave {
    pub format: Format,
    /// The data chunk's offset and length in the image.
    pub data: u32,
    pub len: u32,
}

/// Why an image is refused: every one answers FALSE with the last error
/// untouched (r1 to r4 `ps-mem-junk 0 0`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad {
    /// Not `RIFF` ... `WAVE`.
    NotWave,
    /// No `fmt ` chunk, or one shorter than 16 bytes.
    NoFormat,
    /// No `data` chunk.
    NoData,
    /// A `fmt ` or `data` chunk runs past the end.
    Truncated,
    /// A format waveOut refuses (`Acm` and `Beyond` are logged).
    Format(Refusal),
}

/// The bytes of a RIFF/WAVE image as the parser reads them: a slice (a
/// file's bytes in the DLL's own buffer, the tests' images), or a
/// `SND_MEMORY` or resource image the guest DLL reads in place, where a
/// copy of the whole image would double megabytes. The parser reads only
/// the RIFF header, the chunk headers and the `fmt ` body, each once, in
/// the walk's order.
pub trait Image {
    /// The bytes available.
    fn size(&self) -> u64;
    /// Copy the bytes from `at` into `out`; the parser keeps
    /// `at + out.len()` within [`size`](Self::size).
    fn read(&self, at: u64, out: &mut [u8]);
}

impl Image for [u8] {
    fn size(&self) -> u64 {
        self.len() as u64
    }

    fn read(&self, at: u64, out: &mut [u8]) {
        let at = at as usize;
        out.copy_from_slice(&self[at..at + out.len()]);
    }
}

fn id(b: &[u8], o: usize) -> [u8; 4] {
    [b[o], b[o + 1], b[o + 2], b[o + 3]]
}

fn le32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(id(b, o))
}

/// The length of the RIFF image starting with `head` (its first 12 bytes
/// or fewer): the RIFF size plus 8, or `None` when it is not `RIFF`/`WAVE`.
/// A `SND_MEMORY` image's chunks are walked this far; its `data` chunk may
/// run past it (D523).
pub fn image_len(head: &[u8]) -> Option<u64> {
    if head.len() < 12 || id(head, 0) != *b"RIFF" || id(head, 8) != *b"WAVE" {
        return None;
    }
    Some(u64::from(le32(head, 4)) + 8)
}

/// Parse a RIFF/WAVE file of `b.len()` available bytes: a `fmt ` or `data`
/// chunk that runs past the end is refused (D520: native run r5
/// `ps-file-cut 0 0`).
pub fn parse(b: &[u8]) -> Result<Wave, Bad> {
    walk(b, false)
}

/// Parse a RIFF/WAVE image in memory (`SND_MEMORY`, a resource): a `data`
/// chunk that runs past the image's end keeps its own size, which the
/// caller reads past the image (D523: native run r6's data chunk 40,000
/// bytes past its RIFF size faulted in the call, `family-exception-playsound
/// 0xc0000005`; r5 `ps-mem-data-past-riff 1 0`, one byte past).
pub fn parse_memory(b: &[u8]) -> Result<Wave, Bad> {
    parse_memory_in(b)
}

/// [`parse_memory`] over an [`Image`] read in place.
pub fn parse_memory_in<I: Image + ?Sized>(b: &I) -> Result<Wave, Bad> {
    walk(b, true)
}

/// The walk: the first `fmt `, then the first `data` after it (D520: native
/// run r5 `ps-mem-list-order 0 0`, a `data` before the `fmt ` is not
/// found); every other chunk skipped.
fn walk<I: Image + ?Sized>(b: &I, data_past_end: bool) -> Result<Wave, Bad> {
    let mut head = [0u8; 12];
    if b.size() < head.len() as u64 {
        return Err(Bad::NotWave);
    }
    b.read(0, &mut head);
    let Some(riff) = image_len(&head) else { return Err(Bad::NotWave) };
    let limit = riff.min(b.size());
    let mut off = 12u64;
    let mut fmt: Option<(u64, u64)> = None;
    let mut data: Option<(u64, u64)> = None;
    while off + 8 <= limit && (fmt.is_none() || data.is_none()) {
        let mut h = [0u8; 8];
        b.read(off, &mut h);
        let tag = id(&h, 0);
        let size = u64::from(le32(&h, 4));
        let body = off + 8;
        let end = body + size;
        let is_fmt = tag == *b"fmt " && fmt.is_none();
        let is_data = tag == *b"data" && fmt.is_some() && data.is_none();
        if end > limit {
            if is_data && data_past_end {
                data = Some((body, size));
            } else if is_fmt || is_data {
                return Err(Bad::Truncated);
            }
            break;
        }
        if is_fmt {
            fmt = Some((body, size));
        } else if is_data {
            data = Some((body, size));
        }
        off = end + (size & 1);
    }
    let Some((fo, fs)) = fmt else { return Err(Bad::NoFormat) };
    if fs < 16 {
        return Err(Bad::NoFormat);
    }
    let Some((data, len)) = data else { return Err(Bad::NoData) };
    // The format as waveOut reads it: 16 bytes for PCM, 18 for another tag
    // (cbSize 0 when the chunk has 16), 40 for an extensible one.
    let mut f = [0u8; 40];
    let have = fs.min(40) as usize;
    b.read(fo, &mut f[..have]);
    let head = WaveFormatEx::read_from(&f).expect("40 bytes");
    let (tag, cb) = (head.format_tag, head.cb_size);
    let n = wave::format_len(tag, cb);
    if n > have && tag == wave::WAVE_FORMAT_EXTENSIBLE {
        return Err(Bad::Format(Refusal::Windows(crate::code::WAVERR_BADFORMAT)));
    }
    let format = wave::check_format(&f[..n], false, true, false).map_err(Bad::Format)?;
    Ok(Wave { format, data: data as u32, len: len as u32 })
}

// ------------------------------------------------------------ the slot

/// The process's one playing sound (D518 item 5, amended by D520 and D523).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Slot {
    generation: u32,
    playing: bool,
    stopping: bool,
    /// The playing sound plays on its caller's thread (`SND_SYNC`).
    synchronous: bool,
    /// The last sound started came from memory, and no stop came since.
    after_memory: bool,
    /// Stops so far ([`Slot::stop`]): an asynchronous sound waiting for a
    /// synchronous one is cancelled by a stop after it was queued.
    stops: u32,
}

/// What a sound that wants the slot does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admit {
    /// `SND_NOSTOP` while a sound plays: FALSE.
    Busy,
    /// A sound plays and was asked to stop: wait until it ended, then ask
    /// again.
    Wait,
    /// The slot is the caller's: this generation.
    Claimed(u32),
}

impl Slot {
    pub const fn new() -> Slot {
        Slot { generation: 0, playing: false, stopping: false, synchronous: false, after_memory: false, stops: 0 }
    }

    pub fn playing(&self) -> bool {
        self.playing
    }

    /// Has the sound of `generation` been asked to stop?
    pub fn stop_asked(&self, generation: u32) -> bool {
        self.playing && self.generation == generation && self.stopping
    }

    /// Has the playing sound been asked to stop (its stop event is set)?
    pub fn asked(&self) -> bool {
        self.playing && self.stopping
    }

    /// Does a synchronous sound play (on another thread than the caller's)?
    pub fn synchronous_playing(&self) -> bool {
        self.playing && self.synchronous
    }

    /// The stops so far: an asynchronous sound queued behind a synchronous
    /// one plays only if this has not changed since it was queued (D523).
    pub fn stops(&self) -> u32 {
        self.stops
    }

    /// Ask for the slot for a sound that plays on its caller's thread
    /// (`synchronous`) or not, from memory (`memory`) or not. A playing
    /// asynchronous sound is asked to stop; a synchronous one, which plays on
    /// another thread, is waited for and plays to its end (D523: native run
    /// r6 `ps-sync-then-async-thread 1 2059.6`).
    pub fn admit(&mut self, nostop: bool, synchronous: bool, memory: bool) -> Admit {
        if self.playing {
            if nostop {
                return Admit::Busy;
            }
            if !self.synchronous {
                self.stopping = true;
            }
            return Admit::Wait;
        }
        self.generation = self.generation.wrapping_add(1);
        self.playing = true;
        self.stopping = false;
        self.synchronous = synchronous;
        self.after_memory = memory;
        Admit::Claimed(self.generation)
    }

    /// `PlaySound(NULL)`, and a refused memory image (D523): ask an
    /// asynchronous sound to stop; whether a sound plays (then wait). A
    /// synchronous sound on another thread is not asked: it plays to its end
    /// and the stop waits for it (D520: native run r5 `ps-sync-stopped
    /// stopped 1 2063.3`; D523: r6's `m9_playsound` `stop-other-thread
    /// returned at once got 0`). The last sound no longer counts as one from
    /// memory.
    pub fn stop(&mut self) -> bool {
        self.after_memory = false;
        self.stops = self.stops.wrapping_add(1);
        if self.playing {
            if !self.synchronous {
                self.stopping = true;
            }
            return true;
        }
        false
    }

    /// The last error of a name not found (D520, D523): for a synchronous
    /// call `ERROR_PATH_NOT_FOUND` when the last sound started came from
    /// memory and no stop came since (r6 `ps-r6-missing-after-mem 0 3`),
    /// else `ERROR_FILE_NOT_FOUND`; for an asynchronous one always
    /// `ERROR_FILE_NOT_FOUND` (r6 `ps-r6-missing-async-after-mem 1 2`).
    pub fn not_found(&self, asynchronous: bool) -> u32 {
        if self.after_memory && !asynchronous { ERROR_PATH_NOT_FOUND } else { ERROR_FILE_NOT_FOUND }
    }

    /// The sound of `generation` ended; a stale generation changes nothing.
    pub fn finish(&mut self, generation: u32) {
        if self.playing && self.generation == generation {
            self.playing = false;
            self.stopping = false;
        }
    }
}
