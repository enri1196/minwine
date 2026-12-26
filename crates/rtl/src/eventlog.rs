//! The `.evt` event log format (M11, D1308), by Learn's "Event Log File
//! Format", `ELF_LOGFILE_HEADER`, `ELF_EOF_RECORD` and `EVENTLOGRECORD`: a
//! header, the records from the oldest to the newest, and an end record.
//!
//! A file's numbers are not trusted: [`Log::open`] checks every record's
//! length before anything uses it, and [`Record::parse`] every offset in it.

use crate::cp1252;

/// `ELF_LOG_SIGNATURE`, `LfLe`.
const SIGNATURE: u32 = 0x654C_664C;
pub const HEADER: usize = 0x30;
pub const END: usize = 0x28;
/// The members of `EVENTLOGRECORD`.
const FIXED: usize = 56;
/// The smallest record: the members, two empty names, and the length again.
const SMALLEST: usize = FIXED + 4 + 4;
/// `ELF_LOGFILE_HEADER_DIRTY`: the file was not closed.
const DIRTY: u32 = 1;
/// `ELF_LOGFILE_HEADER_WRAP`.
const WRAPPED: u32 = 2;
/// The length of a log file, `MaxSize`'s default (Learn's `Eventlog` key).
pub const MAX_LOG: usize = 1 << 20;

/// `EVENTLOG_*_READ`.
pub const SEQUENTIAL: u32 = 1;
pub const SEEK: u32 = 2;
pub const FORWARDS: u32 = 4;
pub const BACKWARDS: u32 = 8;

/// What a log file is refused with, `ERROR_EVENTLOG_FILE_CORRUPT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Corrupt;

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..)?.first_chunk().map(|&w| u32::from_le_bytes(w))
}

/// Word `i` of a structure: every member before a record's name is one, or a
/// pair of 16-bit ones.
fn word(b: &[u8], i: usize) -> Option<u32> {
    b.as_chunks().0.get(i).map(|&w| u32::from_le_bytes(w))
}

/// The header of a log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    /// Where the oldest record is, and the end record.
    pub start: u32,
    pub end: u32,
    /// The number of the next record.
    pub next: u32,
    /// The number of the oldest, 0 in an empty log.
    pub oldest: u32,
    pub flags: u32,
}

impl Header {
    pub const EMPTY: Header = Header { start: HEADER as u32, end: HEADER as u32, next: 1, oldest: 0, flags: 0 };

    pub fn parse(b: &[u8]) -> Result<Header, Corrupt> {
        let w = |i: usize| word(b, i).ok_or(Corrupt);
        let size = HEADER as u32;
        if (w(0)?, w(1)?, w(2)?, w(3)?, w(11)?) != (size, SIGNATURE, 1, 1, size) {
            return Err(Corrupt);
        }
        let h = Header { start: w(4)?, end: w(5)?, next: w(6)?, oldest: w(7)?, flags: w(9)? };
        let ordered = h.start <= h.end || h.flags & WRAPPED != 0;
        let aligned = h.start.is_multiple_of(4) && h.end.is_multiple_of(4);
        if h.start < size || h.end < size || !ordered || !aligned || h.next == 0 { Err(Corrupt) } else { Ok(h) }
    }

    pub fn bytes(&self) -> [u8; HEADER] {
        let size = HEADER as u32;
        let words =
            [size, SIGNATURE, 1, 1, self.start, self.end, self.next, self.oldest, MAX_LOG as u32, self.flags, 0, size];
        let mut b = [0; HEADER];
        b.as_chunks_mut().0.iter_mut().zip(words).for_each(|(b, w)| *b = w.to_le_bytes());
        b
    }

    /// Learn: a backup with this flag is corrupt.
    pub fn is_dirty(&self) -> bool {
        self.flags & DIRTY != 0
    }

    pub fn wraps(&self) -> bool {
        self.start > self.end
    }

    pub fn count(&self) -> u32 {
        if self.oldest == 0 { 0 } else { self.next.saturating_sub(self.oldest) }
    }

    /// `ELF_EOF_RECORD`.
    pub fn end_record(&self) -> [u8; END] {
        let size = END as u32;
        let marks = [0x1111_1111, 0x2222_2222, 0x3333_3333, 0x4444_4444];
        let words = [size].into_iter().chain(marks).chain([self.start, self.end, self.next, self.oldest, size]);
        let mut b = [0; END];
        b.as_chunks_mut().0.iter_mut().zip(words).for_each(|(b, w)| *b = w.to_le_bytes());
        b
    }

    /// The header with one more record of `len` bytes; `None` when the file
    /// would be longer than [`MAX_LOG`] or no number is left.
    pub fn with(&self, len: usize) -> Option<Header> {
        // The end is a file's number, and an `usize` may have 32 bits.
        let end = (self.end as usize).checked_add(len)?;
        if end.checked_add(END)? > MAX_LOG {
            return None;
        }
        let oldest = if self.oldest == 0 { self.next } else { self.oldest };
        Some(Header { end: end as u32, next: self.next.checked_add(1)?, oldest, ..*self })
    }
}

/// The records of a file whose header is `h`: one part, or two when the
/// log wraps (Learn: what is left at the end of the file, when it is less
/// than a record's members, is filled and holds no record).
pub fn parts<'a>(file: &'a [u8], h: &Header) -> Result<[&'a [u8]; 2], Corrupt> {
    let (start, end) = (h.start as usize, h.end as usize);
    if start <= end {
        return Ok([file.get(start..end).ok_or(Corrupt)?, &[]]);
    }
    let (mut first, second) = (file.get(start..).ok_or(Corrupt)?, file.get(HEADER..end).ok_or(Corrupt)?);
    let mut at = 0;
    while let Some(len) = u32_at(first, at) {
        if first.len() - at < FIXED {
            first = &first[..at];
            break;
        }
        at = at.checked_add(len as usize).filter(|_| len as usize >= SMALLEST).ok_or(Corrupt)?;
    }
    Ok([first, second])
}

/// The records of a log, in order.
#[derive(Clone, Copy, Debug)]
pub struct Log<'a> {
    bytes: &'a [u8],
    pub oldest: u32,
    pub count: u32,
}

impl<'a> Log<'a> {
    /// `bytes`: the [`parts`] as one.
    pub fn open(bytes: &'a [u8], h: &Header) -> Result<Log<'a>, Corrupt> {
        let log = Log { bytes, oldest: h.oldest, count: h.count() };
        let mut n = 0u32;
        let mut at = 0;
        while at != bytes.len() {
            let r = record_at(bytes, at).ok_or(Corrupt)?;
            if r.len() < SMALLEST || word(r, 2) != h.oldest.checked_add(n) {
                return Err(Corrupt);
            }
            at += r.len();
            n += 1;
        }
        if n == log.count { Ok(log) } else { Err(Corrupt) }
    }

    /// Can every record be read? A log that has one that cannot is damaged,
    /// although the others may still be read.
    pub fn is_sound(&self) -> bool {
        self.iter().all(|r| Record::parse(r).is_some())
    }

    /// The record of that number.
    pub fn record(&self, number: u32) -> Option<&'a [u8]> {
        let i = number.checked_sub(self.oldest).filter(|&i| i < self.count)?;
        self.iter().nth(i as usize)
    }

    pub fn iter(&self) -> impl Iterator<Item = &'a [u8]> + Clone {
        let bytes = self.bytes;
        let mut at = 0;
        core::iter::from_fn(move || {
            let r = record_at(bytes, at)?;
            at += r.len();
            Some(r)
        })
    }

    /// The oldest records that go to make room for `len` more bytes: how
    /// many, and their bytes. `None` when all of them would not do.
    pub fn drop_for(&self, len: usize) -> Option<(u32, usize)> {
        let room = MAX_LOG.checked_sub(HEADER + END + len)?;
        // A quarter of the log at once, so that not every event does it.
        let room = room.min(MAX_LOG / 4 * 3).max(room.min(len));
        let (mut n, mut bytes) = (0, 0);
        let mut records = self.iter();
        while self.bytes.len() - bytes > room {
            bytes += records.next()?.len();
            n += 1;
        }
        Some((n, bytes))
    }
}

fn record_at(bytes: &[u8], at: usize) -> Option<&[u8]> {
    let len = u32_at(bytes, at)? as usize;
    let r = bytes.get(at..at.checked_add(len)?)?;
    let last = u32::from_le_bytes(*r.last_chunk()?);
    (len.is_multiple_of(4) && last as usize == len && word(r, 1)? == SIGNATURE).then_some(r)
}

/// A string as it is stored: UTF-16, without its NUL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Text<'a>(pub &'a [u8]);

impl<'a> Text<'a> {
    pub fn units(self) -> impl Iterator<Item = u16> + Clone + 'a {
        self.0.as_chunks().0.iter().map(|&u| u16::from_le_bytes(u))
    }

    /// The string at the start of `b` and what follows its NUL.
    fn split(b: &'a [u8]) -> Option<(Text<'a>, &'a [u8])> {
        let n = b.as_chunks::<2>().0.iter().position(|u| *u == [0, 0])?;
        Some((Text(&b[..2 * n]), &b[2 * n + 2..]))
    }
}

/// What a record says, to write one or read back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record<'a> {
    pub number: u32,
    /// Seconds since 1970, when it was reported and written.
    pub times: [u32; 2],
    pub id: u32,
    pub ty: u16,
    pub category: u16,
    pub source: Text<'a>,
    pub computer: Text<'a>,
    pub sid: &'a [u8],
    pub count: u16,
    /// The strings, each with its NUL.
    pub strings: &'a [u8],
    pub data: &'a [u8],
}

/// The sizes of a record's parts, in one of the two character sets.
struct Shape {
    /// Where the computer's name ends.
    names: usize,
    sid: usize,
    strings: usize,
    data: usize,
    len: usize,
}

impl<'a> Record<'a> {
    fn shape(&self, ansi: bool) -> Shape {
        let chars = |b: &[u8]| if ansi { b.len() / 2 } else { b.len() };
        let nul = if ansi { 1 } else { 2 };
        let names = FIXED + chars(self.source.0) + chars(self.computer.0) + 2 * nul;
        let sid = names.next_multiple_of(4);
        let strings = sid + self.sid.len();
        let data = strings + chars(self.strings);
        Shape { names, sid, strings, data, len: (data + self.data.len()).next_multiple_of(4) + 4 }
    }

    /// The bytes [`Record::put`] writes.
    pub fn len(&self, ansi: bool) -> usize {
        self.shape(ansi).len
    }

    /// Write an `EVENTLOGRECORD`, its strings in UTF-16 or code page 1252.
    pub fn put(&self, ansi: bool, out: &mut dyn FnMut(&[u8])) {
        let s = self.shape(ansi);
        let (len, half) = (s.len as u32, |a: u16, b: u16| u32::from(a) | u32::from(b) << 16);
        let words = [
            len,
            SIGNATURE,
            self.number,
            self.times[0],
            self.times[1],
            self.id,
            half(self.ty, self.count),
            half(self.category, 0),
            0,
            s.strings as u32,
            self.sid.len() as u32,
            s.sid as u32,
            self.data.len() as u32,
            s.data as u32,
        ];
        words.iter().for_each(|w| out(&w.to_le_bytes()));
        let text = |t: &[u8], out: &mut dyn FnMut(&[u8])| {
            if ansi {
                Text(t).units().for_each(|u| out(&[cp1252::from_unicode(u).unwrap_or(cp1252::DEFAULT_CHAR)]));
            } else {
                out(t);
            }
        };
        for t in [self.source.0, self.computer.0] {
            text(t, out);
            text(&[0, 0], out);
        }
        out(&[0; 4][..s.sid - s.names]);
        out(self.sid);
        text(self.strings, out);
        out(self.data);
        out(&[0; 4][..s.len - 4 - s.data - self.data.len()]);
        out(&len.to_le_bytes());
    }

    /// A record of a log, whose length is that of `b`; `None` when an
    /// offset or a string goes outside it.
    pub fn parse(b: &'a [u8]) -> Option<Record<'a>> {
        let w = |i: usize| word(b, i);
        let inside = b.get(..b.len().checked_sub(4)?)?;
        let part = |at: u32, len: u32| inside.get(at as usize..(at as usize).checked_add(len as usize)?);
        let (ty, count) = (w(6)? as u16, (w(6)? >> 16) as u16);
        let (source, rest) = Text::split(inside.get(FIXED..)?)?;
        let (computer, _) = Text::split(rest)?;
        let all = inside.get(w(9)? as usize..)?;
        let mut rest = all;
        for _ in 0..count {
            rest = Text::split(rest)?.1;
        }
        Some(Record {
            number: w(2)?,
            times: [w(3)?, w(4)?],
            id: w(5)?,
            ty,
            category: w(7)? as u16,
            source,
            computer,
            sid: if w(10)? == 0 { &[] } else { part(w(11)?, w(10)?)? },
            count,
            strings: &all[..all.len() - rest.len()],
            data: if w(12)? == 0 { &[] } else { part(w(13)?, w(12)?)? },
        })
    }
}

/// How `ReadEventLog` reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Read {
    pub seek: bool,
    pub backwards: bool,
}

impl Read {
    /// `dwReadFlags`: one of the first two, and at most one direction
    /// (Learn: forwards is the default).
    pub fn new(flags: u32) -> Option<Read> {
        let how = flags & (SEQUENTIAL | SEEK);
        let direction = flags & (FORWARDS | BACKWARDS);
        let one = how.is_power_of_two() && direction != FORWARDS | BACKWARDS;
        let known = flags & !(SEQUENTIAL | SEEK | FORWARDS | BACKWARDS) == 0;
        (one && known).then_some(Read { seek: how == SEEK, backwards: direction == BACKWARDS })
    }

    /// The number of the first record to read, in the way that a read from
    /// `at` goes on: `at` is the number of the record after the place where
    /// the last read ended, `None` before the first. Records dropped since
    /// are passed over (inferred).
    pub fn first(&self, oldest: u32, count: u32, at: Option<u32>) -> u32 {
        let end = oldest.saturating_add(count);
        match (at, self.backwards) {
            (Some(at), false) => at.max(oldest),
            (Some(at), true) => at.min(end).saturating_sub(1),
            (None, false) => oldest,
            (None, true) => end.saturating_sub(1),
        }
    }

    /// The place after that record was read.
    pub fn after(&self, number: u32) -> u32 {
        if self.backwards { number } else { number.saturating_add(1) }
    }
}

/// Seconds since 1970 of a `FILETIME`; 0 before, the last one after 2106.
pub fn unix_seconds(filetime: u64) -> u32 {
    const EPOCH: u64 = 11_644_473_600;
    u32::try_from((filetime / 10_000_000).saturating_sub(EPOCH)).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    fn w(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    fn bytes(r: &Record, ansi: bool) -> Vec<u8> {
        let mut v = Vec::new();
        r.put(ansi, &mut |b| v.extend_from_slice(b));
        assert_eq!(v.len(), r.len(ansi));
        v
    }

    const PLAIN: Record = Record {
        number: 1,
        times: [10, 11],
        id: 0xC000_0007,
        ty: 1,
        category: 2,
        source: Text(&[]),
        computer: Text(&[]),
        sid: &[],
        count: 0,
        strings: &[],
        data: &[],
    };

    /// A file of `n` records.
    fn file(n: u32) -> (Header, Vec<u8>) {
        let mut h = Header::EMPTY;
        let mut f = h.bytes().to_vec();
        for _ in 0..n {
            let r = bytes(&Record { number: h.next, ..PLAIN }, false);
            f.extend_from_slice(&r);
            h = h.with(r.len()).unwrap();
        }
        f.extend_from_slice(&h.end_record());
        f[..HEADER].copy_from_slice(&h.bytes());
        (h, f)
    }

    #[test]
    fn a_record_has_learns_layout() {
        let (source, computer, strings) = (w("Src"), w("PC"), w("one\0t\u{e9}\0"));
        let r = Record {
            source: Text(&source),
            computer: Text(&computer),
            sid: &[1, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0],
            count: 2,
            strings: &strings,
            data: b"xyz",
            ..PLAIN
        };
        let b = bytes(&r, false);
        let word = |i: usize| word(&b, i).unwrap();
        assert_eq!((word(0) as usize, word(1), word(2), word(5)), (b.len(), 0x654C_664C, 1, 0xC000_0007));
        // 56 members, 8 and 6 bytes of names, 2 of padding.
        assert_eq!((word(11), word(10), word(9), word(13), word(12)), (72, 12, 84, 84 + 14, 3));
        assert_eq!(b.len(), (84 + 14 + 3usize).next_multiple_of(4) + 4);
        assert_eq!(word(b.len() / 4 - 1) as usize, b.len());
        assert_eq!(Record::parse(&b), Some(r));
        // In code page 1252 everything after the members is shorter.
        let a = bytes(&r, true);
        assert_eq!(&a[56..63], b"Src\0PC\0");
        assert_eq!(u32_at(&a, 36), Some(76));
        assert_eq!(&a[76..83], b"one\0t\xe9\0");
        assert_eq!(&a[83..86], b"xyz");
    }

    #[test]
    fn a_record_with_a_bad_offset_is_refused() {
        let strings = w("a\0");
        let r = Record { count: 1, strings: &strings, sid: &[1; 8], data: b"d", ..PLAIN };
        let good = bytes(&r, false);
        assert!(Record::parse(&good).is_some());
        for (i, v) in [(9, 1000), (9, u32::MAX), (10, 1000), (10, u32::MAX), (11, u32::MAX), (12, 99), (13, 1 << 31)] {
            let mut b = good.clone();
            b[4 * i..4 * i + 4].copy_from_slice(&u32::to_le_bytes(v));
            assert_eq!(Record::parse(&b), None, "{i} {v:#x}");
        }
        // More strings than there are.
        let mut b = good.clone();
        b[26] = 0xFF;
        assert_eq!(Record::parse(&b), None);
        for n in 0..good.len().min(60) {
            assert_eq!(Record::parse(&good[..n]), None);
        }
    }

    #[test]
    fn a_file_is_its_header_records_and_end() {
        let (h, f) = file(3);
        assert_eq!(Header::parse(&f), Ok(h));
        assert_eq!((h.next, h.oldest, h.count()), (4, 1, 3));
        let [a, b] = parts(&f, &h).unwrap();
        assert!(b.is_empty());
        let log = Log::open(a, &h).unwrap();
        assert_eq!(log.iter().count(), 3);
        assert_eq!(Record::parse(log.record(2).unwrap()).unwrap().number, 2);
        assert!(log.record(0).is_none() && log.record(4).is_none());
        // Learn: an empty log's oldest is 0, and its end record says where
        // it is itself.
        let (h, f) = file(0);
        assert_eq!((h.count(), f.len()), (0, HEADER + END));
        assert_eq!(u32_at(&f, HEADER + 20), Some(HEADER as u32));
        assert_eq!(Log::open(&[], &h).unwrap().count, 0);
    }

    #[test]
    fn a_damaged_file_is_corrupt() {
        let (h, f) = file(2);
        for (at, v) in [(0, 0x31), (4, 0), (8, 2), (16, 8), (16, 0x32), (20, 0), (24, 0), (44, 0)] {
            let mut bad = f.clone();
            bad[at..at + 4].copy_from_slice(&u32::to_le_bytes(v));
            assert_eq!(Header::parse(&bad), Err(Corrupt), "{at}");
        }
        assert_eq!(Header::parse(&f[..47]), Err(Corrupt));
        assert_eq!(parts(&f[..HEADER + 10], &h), Err(Corrupt));
        let records = &f[HEADER..h.end as usize];
        for (at, v) in [(0, 0), (0, 3), (0, 1 << 30), (4, 0), (8, 9), (records.len() / 2 - 4, 1)] {
            let mut bad = records.to_vec();
            bad[at..at + 4].copy_from_slice(&u32::to_le_bytes(v));
            assert!(Log::open(&bad, &h).is_err(), "{at}");
        }
        assert!(Log::open(&records[..records.len() / 2], &h).is_err(), "a record is missing");
        // One record of a length that is right, and a bad offset in it.
        assert!(Log::open(records, &h).unwrap().is_sound());
        let mut bad = records.to_vec();
        bad[36..40].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(!Log::open(&bad, &h).unwrap().is_sound());
        // The end is a number of the file.
        for end in [MAX_LOG as u32, u32::MAX - 60, u32::MAX] {
            assert_eq!(Header { end, ..h }.with(64), None);
        }
        assert_eq!(h.with(usize::MAX), None);
    }

    #[test]
    fn a_wrapped_file_reads_in_order() {
        // Records 7 and 8 at the end, 8 split, 9 after the header.
        let r: Vec<_> = (7..10).map(|number| bytes(&Record { number, ..PLAIN }, false)).collect();
        let len = r[0].len();
        for cut in [len - 4, 60] {
            let mut f = [&r[1][cut..], &r[2]].concat();
            let end = HEADER + f.len();
            f.extend_from_slice(&[0; 80]);
            let start = HEADER + f.len();
            f.extend_from_slice(&r[0]);
            f.extend_from_slice(&r[1][..cut]);
            let h = Header { start: start as u32, end: end as u32, next: 10, oldest: 7, flags: 2 };
            let f = [&h.bytes()[..], &f].concat();
            assert_eq!(Header::parse(&f), Ok(h));
            let whole = parts(&f, &h).unwrap().concat();
            assert_eq!(Log::open(&whole, &h).unwrap().iter().count(), 3, "{cut}");
        }
        // Too little room at the end for a record's members: filled.
        let mut f = r[1].clone();
        f.extend_from_slice(&[0; 80]);
        let start = HEADER + f.len();
        f.extend_from_slice(&r[0]);
        f.extend_from_slice(&[0x27, 0, 0, 0].repeat(5));
        let h = Header { start: start as u32, end: (HEADER + len) as u32, next: 9, oldest: 7, flags: 2 };
        let f = [&h.bytes()[..], &f].concat();
        let whole = parts(&f, &h).unwrap().concat();
        assert_eq!(Log::open(&whole, &h).unwrap().iter().count(), 2);
    }

    #[test]
    fn a_full_log_drops_its_oldest() {
        let data = [7u8; 60000];
        let mut h = Header::EMPTY;
        let mut b = Vec::new();
        loop {
            let r = bytes(&Record { number: h.next, data: &data, ..PLAIN }, false);
            let Some(more) = h.with(r.len()) else { break };
            b.extend_from_slice(&r);
            h = more;
        }
        assert_eq!(h.count(), 17);
        let log = Log::open(&b, &h).unwrap();
        let (n, gone) = log.drop_for(60068).unwrap();
        assert!(n > 0 && b.len() - gone + 60068 + HEADER + END <= MAX_LOG);
        assert!(b.len() - gone <= MAX_LOG / 4 * 3);
        assert_eq!(log.record(n + 1).unwrap().as_ptr(), b[gone..].as_ptr());
        assert_eq!(log.drop_for(MAX_LOG), None);
    }

    #[test]
    fn where_a_read_starts() {
        assert_eq!(Read::new(1 | 4), Some(Read { seek: false, backwards: false }));
        assert_eq!(Read::new(1), Read::new(5));
        assert_eq!(Read::new(2 | 8), Some(Read { seek: true, backwards: true }));
        for bad in [0, 3, 4, 1 | 12, 2 | 12, 0x11] {
            assert_eq!(Read::new(bad), None, "{bad}");
        }
        let (f, b) = (Read::new(5).unwrap(), Read::new(9).unwrap());
        assert_eq!((f.first(3, 4, None), b.first(3, 4, None)), (3, 6));
        assert_eq!((f.first(3, 4, Some(1)), b.first(3, 4, Some(5))), (3, 4));
        assert_eq!((f.after(5), b.after(5)), (6, 5));
        // Forwards to 5, then backwards: 5 again (inferred).
        assert_eq!(b.first(3, 4, Some(f.after(5))), 5);
        assert_eq!((b.first(0, 0, None), f.first(0, 0, None)), (0, 0));
        assert_eq!(unix_seconds(0), 0);
        assert_eq!(unix_seconds(116_444_736_010_000_000), 1);
        assert_eq!(unix_seconds(u64::MAX), u32::MAX);
    }
}
