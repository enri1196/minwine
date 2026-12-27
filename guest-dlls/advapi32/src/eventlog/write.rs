//! `ReportEvent`: an event at the end of a log.

use rtl::eventlog::{self as format, Record};

use super::file::append;
use super::{Kind, RPC_S_INVALID_BOUND, tell};
use crate::descriptor;
use crate::error::{self, Win32, done};
use crate::handle::EventLogHandle;
use crate::imports as k;
use crate::ptr::{self, GuestPtr, GuestSlice, Sid};
use crate::store::{self, Bytes, Text};

/// `ERROR_CRC`, which Windows has for an event type that there is not (native
/// run 52144912557, D1421).
const CRC: Win32 = Win32(23);
/// `RPC_X_BAD_STUB_DATA`.
const NULL_DATA: Win32 = Win32(1783);

/// The word for an event type (`EVENTLOG_*_TYPE`, Learn), or `None`.
fn type_name(ty: u16) -> Option<&'static [u8]> {
    Some(match ty {
        0x0000 => b"success",
        0x0001 => b"error",
        0x0002 => b"warning",
        0x0004 => b"information",
        0x0008 => b"audit-success",
        0x0010 => b"audit-failure",
        _ => return None,
    })
}

/// A line of minwine's own log, cut when it is full.
struct Line {
    text: [u8; 200],
    len: usize,
}

impl Line {
    const EMPTY: Line = Line { text: [0; 200], len: 0 };

    fn get(&self) -> &[u8] {
        &self.text[..self.len]
    }

    fn add(&mut self, units: impl Iterator<Item = u16>) {
        for c in char::decode_utf16(units) {
            let c = c.unwrap_or(char::REPLACEMENT_CHARACTER);
            // Line breaks would split the line.
            let mut b = [0u8; 4];
            let s = if c.is_control() { ' ' } else { c }.encode_utf8(&mut b).as_bytes();
            let Some(to) = self.text.get_mut(self.len..self.len + s.len()) else { break };
            to.copy_from_slice(s);
            self.len += s.len();
        }
    }
}

/// The identifier's code (its low word), in decimal.
fn decimal(mut v: u32, digits: &mut [u8; 5]) -> &[u8] {
    let mut d = digits.len();
    loop {
        d -= 1;
        digits[d] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 || d == 0 {
            return &digits[d..];
        }
    }
}

fn log_line(source: &[u16], kind: &[u8], r: &Record) {
    let mut name = Line::EMPTY;
    name.add(source.iter().copied().take(48));
    let mut text = Line::EMPTY;
    // The strings' NULs are what separates them.
    text.add(format::Text(r.strings).units());
    let mut digits = [0; 5];
    let id = decimal(r.id & 0xFFFF, &mut digits);
    guest_common::log::log(&[b"event log: ", name.get(), b": ", kind, b" ", id, b": ", text.get()]);
}

/// `ReportEvent`'s arguments.
struct Event {
    ty: u16,
    category: u16,
    id: u32,
    sid: GuestPtr<Sid>,
    /// The program's array of `count` pointers to strings.
    strings: GuestPtr<GuestPtr<u8>>,
    count: u16,
    data: GuestPtr<u8>,
    size: u32,
}

/// `s` as its bytes.
fn stored(s: &[u16]) -> Result<Bytes, Win32> {
    let mut v = store::new_bytes();
    v.try_reserve_exact(2 * s.len()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    v.extend(s.iter().flat_map(|u| u.to_le_bytes()));
    Ok(v)
}

fn report(h: EventLogHandle, e: &Event, ansi: bool) -> Result<(), Win32> {
    /// Learn: a string's characters and the data's bytes.
    const MAX_STRING: usize = 31839;
    const MAX_DATA: u32 = 0xF000;
    /// The strings of one event together (inferred: Learn has no number).
    const MAX_STRINGS: usize = 1 << 17;
    let o = h.opened()?;
    let kind = type_name(e.ty).ok_or(CRC)?;
    if o.kind == Kind::Backup || o.log.is_security() {
        return Err(Win32::ACCESS_DENIED);
    }
    if e.count != 0 && e.strings.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    if e.size != 0 && e.data.is_null() {
        return Err(NULL_DATA);
    }
    if e.size > MAX_DATA {
        return Err(RPC_S_INVALID_BOUND);
    }
    let sid = if e.sid.is_null() { None } else { Some(descriptor::sid(e.sid).ok_or(error::INVALID_SID)?) };
    // What ends in a fault ends the call before anything is copied.
    let given = GuestSlice::new(e.strings, e.count.into());
    given.iter().for_each(|p| Text::of(p, ansi).touch(MAX_STRING));
    store::touch(GuestSlice::new(e.data, e.size as usize));
    let mut strings = store::new_bytes();
    for p in given.iter() {
        let s = Text::of(p, ansi).copy(MAX_STRING, RPC_S_INVALID_BOUND)?.ok_or(Win32::INVALID_PARAMETER)?;
        if strings.len() + 2 * s.len() + 2 > MAX_STRINGS {
            return Err(RPC_S_INVALID_BOUND);
        }
        strings.try_reserve(2 * s.len() + 2).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        strings.extend(s.iter().chain(&[0]).flat_map(|u| u.to_le_bytes()));
    }
    let data = store::bytes(GuestSlice::new(e.data, e.size as usize))?;
    let mut computer = [0u16; 64];
    let mut n = computer.len() as u32;
    if k::GetComputerNameW(ptr::start_of_mut(&mut computer), GuestPtr::of(&mut n)) == 0 {
        return Err(k::GetLastError());
    }
    // An event written with a log's own handle has the log for its source
    // (native run 52144912557, D1421).
    let source = stored(if o.kind == Kind::Source { o.name.get() } else { o.log.get() })?;
    let computer = stored(computer.get(..n as usize).unwrap_or(&[]))?;
    let mut now = 0u64;
    k::GetSystemTimeAsFileTime(GuestPtr::of(&mut now).cast());
    let r = Record {
        number: 0,
        times: [format::unix_seconds(now); 2],
        id: e.id,
        ty: e.ty,
        category: e.category,
        source: format::Text(&source),
        computer: format::Text(&computer),
        sid: sid.as_ref().map_or(&[], |s| &s.0[..s.1]),
        count: e.count,
        strings: &strings,
        data: &data,
    };
    log_line(o.name.get(), kind, &r);
    append(&o.log, &r)?;
    tell(&o.log);
    Ok(())
}

/// `BOOL ReportEventW(HANDLE hEventLog, WORD wType, WORD wCategory, DWORD
/// dwEventID, PSID lpUserSid, WORD wNumStrings, DWORD dwDataSize, LPCWSTR
/// *lpStrings, LPVOID lpRawData)` (Learn): an event at the end of the
/// source's log, and a line of minwine's own. An unknown type is `ERROR_CRC`,
/// strings that are NULL, or one of them, `ERROR_INVALID_PARAMETER`, and data
/// that is NULL `RPC_X_BAD_STUB_DATA` (native run 52144912557, D1421).
///
/// The `WORD`s arrive with undefined upper bits, so they are taken as `DWORD`s
/// and cut.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ReportEventW(
    h: EventLogHandle,
    ty: u32,
    category: u32,
    id: u32,
    sid: GuestPtr<Sid>,
    count: u32,
    size: u32,
    strings: GuestPtr<GuestPtr<u16>>,
    data: GuestPtr<u8>,
) -> u32 {
    let (ty, category, count) = (ty as u16, category as u16, count as u16);
    done(report(h, &Event { ty, category, id, sid, strings: strings.cast(), count, data, size }, false))
}

/// `BOOL ReportEventA(HANDLE hEventLog, WORD wType, WORD wCategory, DWORD
/// dwEventID, PSID lpUserSid, WORD wNumStrings, DWORD dwDataSize, LPCSTR
/// *lpStrings, LPVOID lpRawData)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ReportEventA(
    h: EventLogHandle,
    ty: u32,
    category: u32,
    id: u32,
    sid: GuestPtr<Sid>,
    count: u32,
    size: u32,
    strings: GuestPtr<GuestPtr<u8>>,
    data: GuestPtr<u8>,
) -> u32 {
    let (ty, category, count) = (ty as u16, category as u16, count as u16);
    done(report(h, &Event { ty, category, id, sid, strings, count, data, size }, true))
}
