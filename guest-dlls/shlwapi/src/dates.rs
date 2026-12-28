//! `SHFormatDateTime` (M11, D1324, D1467): a time in the user's words. The rules are
//! `shell::dates`'; runs C41 to C45 of the typing work show them.

use nt_types::abi::{FileTime, SystemTime};
use shell::dates::{self, Day};

use crate::handle::Win32;
use crate::imports as k;
use crate::ptr::{GuestPtr, start_of_mut};
use crate::text::{NoMemory, Text, Unit, put};
use crate::widths;

const LOCALE_USER_DEFAULT: u32 = 0x400;

/// The text as it grows, part by part: one that has no room is left out, and the last
/// error says so.
struct Parts<'a> {
    units: &'a mut [u16],
    len: usize,
}

impl Parts<'_> {
    /// The part that a function of the locale writes: it gets the room, and answers what it
    /// wrote with the NUL, or 0. Whether there is one.
    fn by(&mut self, write: impl FnOnce(GuestPtr<u16>, i32) -> i32) -> bool {
        let rest = &mut self.units[self.len..];
        let room = rest.len() as i32;
        let written = write(start_of_mut(rest), room);
        self.len += (written.max(1) - 1) as usize;
        written > 0
    }

    fn push(&mut self, part: impl Iterator<Item = u16> + Clone) {
        let n = part.clone().count();
        let rest = &mut self.units[self.len..];
        if n < rest.len() {
            rest.iter_mut().zip(part).for_each(|(to, c)| *to = c);
            self.len += n;
        } else {
            k::SetLastError(Win32::INSUFFICIENT_BUFFER);
        }
    }

    fn text(&self) -> &[u16] {
        &self.units[..self.len]
    }
}

/// A time of the program's as the user's clock has it.
struct Moment {
    /// 100 ns since 1601.
    local: u64,
    /// All zeros for a time that no calendar has.
    fields: SystemTime,
    is_valid: bool,
}

impl Moment {
    /// The last year that the locale's functions take (Learn, `SYSTEMTIME`).
    const LAST_YEAR: u16 = 30827;

    fn of(time: FileTime) -> Moment {
        let (mut utc, mut local, mut fields) = (time, FileTime::default(), SystemTime::default());
        let is_valid = k::FileTimeToLocalFileTime(GuestPtr::of(&mut utc), GuestPtr::of(&mut local)) != 0
            && k::FileTimeToSystemTime(GuestPtr::of(&mut local), GuestPtr::of(&mut fields)) != 0
            && fields.year <= Self::LAST_YEAR;
        if !is_valid {
            fields = SystemTime::default();
        }
        Moment { local: local.ticks(), fields, is_valid }
    }

    fn now() -> Moment {
        let mut utc = FileTime::default();
        k::GetSystemTimeAsFileTime(GuestPtr::of(&mut utc));
        Moment::of(utc)
    }

    /// Its date by the user's picture, with `word` for the weekday's name. Whether there is
    /// one.
    fn date(&self, long: bool, word: Option<&str>, flags: u32, parts: &mut Parts) -> Result<bool, NoMemory> {
        const LONG_DATE_PICTURE: u32 = 0x20;
        const SHORT_DATE_PICTURE: u32 = 0x1F;
        /// The longest picture (`LOCALE_SLONGDATE`, Learn), with its NUL.
        const PICTURE: usize = 80;
        let mut own = [0u16; PICTURE];
        let which = if long { LONG_DATE_PICTURE } else { SHORT_DATE_PICTURE };
        let n = k::GetLocaleInfoW(LOCALE_USER_DEFAULT, which, start_of_mut(&mut own), PICTURE as i32);
        let own = &own[..(n.max(1) - 1) as usize];
        let (mut picture, mut memory) = (Text::new(), Ok(()));
        dates::rewrite(own, word, dates::date_mark(flags), |c| {
            if memory.is_ok() {
                memory = picture.push([c]);
            }
        });
        memory?;
        let mut fields = self.fields;
        let time = GuestPtr::of(&mut fields);
        Ok(self.is_valid
            && parts.by(|to, room| k::GetDateFormatW(LOCALE_USER_DEFAULT, 0, time, picture.ptr(), to, room)))
    }

    /// Its time of the day.
    fn time(&self, seconds: bool, parts: &mut Parts) {
        const TIME_NOSECONDS: u32 = 2;
        let flags = if seconds { 0 } else { TIME_NOSECONDS };
        let mut fields = self.fields;
        let time = GuestPtr::of(&mut fields);
        parts.by(|to, room| k::GetTimeFormatW(LOCALE_USER_DEFAULT, flags, time, GuestPtr::null(), to, room));
    }
}

/// The text of `time`.
fn date_time(time: FileTime, flags: u32, parts: &mut Parts) -> Result<(), NoMemory> {
    if time.ticks() == 0 {
        return Ok(());
    }
    let has = |bits: u32| flags & bits != 0;
    let (time, now) = (Moment::of(time), has(dates::RELATIVE).then(Moment::now));
    let day = now.as_ref().filter(|_| time.is_valid).map(|now| dates::day(time.local, now.local));
    let long = has(dates::LONG_DATE);
    if has(dates::SHORT_DATE | dates::LONG_DATE) {
        let done = match day {
            // Of a short date the word is all, and a day before yesterday has none.
            Some(Day::Near(word)) if has(dates::SHORT_DATE) => {
                parts.push(word.encode_utf16());
                true
            }
            Some(Day::Past) if has(dates::SHORT_DATE) => true,
            Some(Day::Near(word)) if long => time.date(long, Some(word), flags, parts)?,
            _ => time.date(long, None, flags, parts)?,
        };
        if has(dates::SHORT_TIME | dates::LONG_TIME) {
            parts.push(if long && done { ", " } else { " " }.encode_utf16());
        }
    }
    if !has(dates::SHORT_TIME | dates::LONG_TIME) {
        return Ok(());
    }
    if time.is_valid {
        parts.push(dates::time_marks(flags).iter().copied());
    }
    if let Some((n, unit)) = now.filter(|_| time.is_valid).and_then(|now| dates::ago(time.local, now.local)) {
        parts.push(decimal(n).into_iter().skip_while(|&c| c == 0).chain(unit.encode_utf16()));
        return Ok(());
    }
    time.time(has(dates::LONG_TIME), parts);
    Ok(())
}

/// A number of minutes or hours of a day, with a NUL before one digit.
fn decimal(n: u64) -> [u16; 2] {
    let digit = |d: u64| u16::from(b'0') + (d % 10) as u16;
    [if n > 9 { digit(n / 10) } else { 0 }, digit(n)]
}

/// The units of the longest text there is, and more: a picture of 80 with a weekday, a
/// month and marks in it, and a time.
const LONGEST: usize = 512;

widths! {
    /// `int SHFormatDateTime(const FILETIME *pft, DWORD *pdwFlags, LPTSTR pszBuf, UINT
    /// cchBuf)`: the characters written, with the terminator in the A form alone. The W
    /// form leaves out the parts that have no room, and the A form cuts the text (run
    /// C41).
    fn SHFormatDateTimeA/SHFormatDateTimeW(
        time: GuestPtr<FileTime>, flags: GuestPtr<u32>, buf: GuestPtr<T>, cch: u32,
    ) -> i32 {
        let time = time.read();
        let flags = if flags.is_null() { dates::SHORT_DATE | dates::SHORT_TIME } else { flags.read() };
        let room = cch as usize;
        if room == 0 || (!T::WIDE && buf.is_null()) {
            return 0;
        }
        let mut units = [0; LONGEST];
        let most = if T::WIDE { room.min(LONGEST) } else { LONGEST };
        let mut parts = Parts { units: &mut units[..most], len: 0 };
        if date_time(time, flags, &mut parts).is_err() {
            return 0;
        }
        match put(parts.text(), buf, room) {
            Ok(done) if T::WIDE || done.all == 0 => done.len as i32,
            Ok(done) => {
                if !done.is_whole() {
                    k::SetLastError(Win32::INSUFFICIENT_BUFFER);
                }
                done.len as i32 + 1
            }
            Err(NoMemory) => 0,
        }
    }
}
