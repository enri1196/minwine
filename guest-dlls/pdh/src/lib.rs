//! Our pdh.dll (M11, D1639): performance counters.
//!
//! A query has counters, each named by a path; `PdhCollectQueryData` reads them
//! all and `PdhGetFormattedCounterValue` gives one's value, a rate between the
//! last two readings or the last count. Only counters whose values minwine
//! really has exist: the processors' times, this process's times and counts,
//! and the numbers of processes and threads. Every other path is refused with the
//! status Learn has for it, so a program sees that there is no value.
//!
//! No native run observed pdh.dll: the statuses are Learn's, and what Learn
//! leaves open is marked inferred in D1639.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod imports;
mod path;
mod sample;

use guest_common::ptr::{self, GuestPtr, GuestSlice};
use guest_slots::{Gone, Slots};

use crate::imports::HeapImports;
use crate::path::{Part, Text, What};
use crate::sample::{Sample, Snapshot};

guest_common::dll_entry!();

guest_common::explicit_allocators_only!();

/// A `PDH_STATUS` (`pdhmsg.h`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct PdhStatus(u32);

impl PdhStatus {
    /// `ERROR_SUCCESS`, and `PDH_CSTATUS_VALID_DATA` of a value.
    const SUCCESS: PdhStatus = PdhStatus(0);
    const NO_MACHINE: PdhStatus = PdhStatus(0x8000_07D0);
    const NO_INSTANCE: PdhStatus = PdhStatus(0x8000_07D1);
    const NO_DATA: PdhStatus = PdhStatus(0x8000_07D5);
    const CALC_NEGATIVE_DENOMINATOR: PdhStatus = PdhStatus(0x8000_07D6);
    const NO_OBJECT: PdhStatus = PdhStatus(0xC000_0BB8);
    const NO_COUNTER: PdhStatus = PdhStatus(0xC000_0BB9);
    const CSTATUS_INVALID_DATA: PdhStatus = PdhStatus(0xC000_0BBA);
    const MEMORY_ALLOCATION_FAILURE: PdhStatus = PdhStatus(0xC000_0BBB);
    const INVALID_HANDLE: PdhStatus = PdhStatus(0xC000_0BBC);
    const INVALID_ARGUMENT: PdhStatus = PdhStatus(0xC000_0BBD);
    const NO_COUNTERNAME: PdhStatus = PdhStatus(0xC000_0BBF);
    const BAD_COUNTERNAME: PdhStatus = PdhStatus(0xC000_0BC0);
    const INVALID_DATA: PdhStatus = PdhStatus(0xC000_0BC6);
    const NOT_IMPLEMENTED: PdhStatus = PdhStatus(0xC000_0BD3);
}

impl From<Gone> for PdhStatus {
    fn from(_: Gone) -> PdhStatus {
        PdhStatus::INVALID_HANDLE
    }
}

type R<T> = Result<T, PdhStatus>;

fn status(r: R<()>) -> PdhStatus {
    r.map_or_else(|e| e, |()| PdhStatus::SUCCESS)
}

guest_common::handle_types! {
    /// A `PDH_HQUERY`.
    HQuery;
    /// A `PDH_HCOUNTER`.
    HCounter;
    /// `dwUserData`: the program's own value, which only `PdhGetCounterInfo`
    /// would give back.
    UserData;
}

/// A query: its counters say which one is theirs.
#[derive(Debug)]
struct Query {
    /// How often it was collected.
    collected: u32,
}

#[derive(Debug)]
struct Counter {
    query: HQuery,
    what: What,
    /// The reading before the last, and the last one.
    before: Option<Sample>,
    last: Option<Sample>,
    /// It has been read, with a value or without.
    read: bool,
}

/// The most queries and the most counters at a time (minwine's choice).
const MOST: usize = 4096;

static QUERIES: Slots<Query, HQuery, HeapImports> = Slots::new(MOST);
static COUNTERS: Slots<Counter, HCounter, HeapImports> = Slots::new(MOST);

/// The handle of every counter there is, and of some that are closed.
fn counters() -> impl Iterator<Item = HCounter> {
    (0..MOST).map_while(|place| COUNTERS.in_place(place))
}

fn open(source: bool, out: GuestPtr<HQuery>) -> R<()> {
    if out.is_null() {
        return Err(PdhStatus::INVALID_ARGUMENT);
    }
    if source {
        // A log file, which minwine does not read.
        return Err(PdhStatus::NOT_IMPLEMENTED);
    }
    out.cast::<nt_types::Ptr>().write(0);
    let query = QUERIES.insert(Query { collected: 0 }).map_err(|_| PdhStatus::MEMORY_ALLOCATION_FAILURE)?;
    out.cast().write(query.raw());
    Ok(())
}

/// `PDH_STATUS PdhOpenQueryW(LPCWSTR szDataSource, DWORD_PTR dwUserData,
/// PDH_HQUERY *phQuery)`: a query of current values. A data source is a log
/// file: `PDH_NOT_IMPLEMENTED`.
#[unsafe(no_mangle)]
pub extern "system" fn PdhOpenQueryW(source: GuestPtr<u16>, _user: UserData, out: GuestPtr<HQuery>) -> PdhStatus {
    status(open(!source.is_null(), out))
}

/// `PDH_STATUS PdhOpenQueryA(LPCSTR szDataSource, DWORD_PTR dwUserData,
/// PDH_HQUERY *phQuery)`: as [`PdhOpenQueryW`].
#[unsafe(no_mangle)]
pub extern "system" fn PdhOpenQueryA(source: GuestPtr<u8>, _user: UserData, out: GuestPtr<HQuery>) -> PdhStatus {
    status(open(!source.is_null(), out))
}

/// `PDH_MAX_COUNTER_PATH`: with its NUL.
const MAX_PATH: usize = 2048;

/// A counter path of `len` units, which `fill` copies.
fn text(len: usize, fill: impl FnOnce(GuestSlice<u16>) -> usize) -> R<Text> {
    if len >= MAX_PATH {
        return Err(PdhStatus::BAD_COUNTERNAME);
    }
    let mut text = alloc::vec::Vec::new_in(imports::ProcessHeap::new());
    text.try_reserve_exact(len).map_err(|_| PdhStatus::MEMORY_ALLOCATION_FAILURE)?;
    text.resize(len, 0);
    let n = fill(GuestSlice::new(ptr::start_of_mut(&mut text), len));
    text.truncate(n);
    Ok(text)
}

fn wide_text(path: GuestPtr<u16>) -> R<Text> {
    let path = ptr::wide_str(path);
    text(path.len(), |to| {
        ptr::copy(to.ptr().addr(), path.ptr().addr(), path.byte_len() as u64);
        path.len()
    })
}

fn ansi_text(path: GuestPtr<u8>) -> R<Text> {
    let len = ptr::strlen(path.addr());
    text(len, |to| {
        let mut bytes = 0;
        let room = to.byte_len() as u32;
        let done = imports::RtlMultiByteToUnicodeN(to.ptr(), room, GuestPtr::of(&mut bytes), path, len as u32);
        if done.is_success() { bytes as usize / 2 } else { 0 }
    })
}

fn add(query: HQuery, path: Option<R<Text>>, out: GuestPtr<HCounter>) -> R<()> {
    let path = path.filter(|_| !out.is_null()).ok_or(PdhStatus::INVALID_ARGUMENT)??;
    QUERIES.with(query, |_| ())?;
    let what = path::parse(&path)?;
    out.cast::<nt_types::Ptr>().write(0);
    let counter = Counter { query, what, before: None, last: None, read: false };
    let counter = COUNTERS.insert(counter).map_err(|_| PdhStatus::MEMORY_ALLOCATION_FAILURE)?;
    if QUERIES.with(query, |_| ()).is_err() {
        // Another thread has closed the query meanwhile.
        drop(COUNTERS.close(counter));
        return Err(PdhStatus::INVALID_HANDLE);
    }
    out.cast().write(counter.raw());
    Ok(())
}

/// `PDH_STATUS PdhAddCounterW(PDH_HQUERY hQuery, LPCWSTR szFullCounterPath,
/// DWORD_PTR dwUserData, PDH_HCOUNTER *phCounter)`: minwine's counters have
/// English names in every language.
#[unsafe(no_mangle)]
pub extern "system" fn PdhAddCounterW(
    query: HQuery,
    path: GuestPtr<u16>,
    _user: UserData,
    out: GuestPtr<HCounter>,
) -> PdhStatus {
    status(add(query, (!path.is_null()).then(|| wide_text(path)), out))
}

/// `PDH_STATUS PdhAddCounterA(PDH_HQUERY hQuery, LPCSTR szFullCounterPath,
/// DWORD_PTR dwUserData, PDH_HCOUNTER *phCounter)`: as [`PdhAddCounterW`].
#[unsafe(no_mangle)]
pub extern "system" fn PdhAddCounterA(
    query: HQuery,
    path: GuestPtr<u8>,
    _user: UserData,
    out: GuestPtr<HCounter>,
) -> PdhStatus {
    status(add(query, (!path.is_null()).then(|| ansi_text(path)), out))
}

/// `PDH_STATUS PdhAddEnglishCounterW(PDH_HQUERY hQuery, LPCWSTR
/// szFullCounterPath, DWORD_PTR dwUserData, PDH_HCOUNTER *phCounter)`.
#[unsafe(no_mangle)]
pub extern "system" fn PdhAddEnglishCounterW(
    query: HQuery,
    path: GuestPtr<u16>,
    user: UserData,
    out: GuestPtr<HCounter>,
) -> PdhStatus {
    PdhAddCounterW(query, path, user, out)
}

/// `PDH_STATUS PdhAddEnglishCounterA(PDH_HQUERY hQuery, LPCSTR
/// szFullCounterPath, DWORD_PTR dwUserData, PDH_HCOUNTER *phCounter)`.
#[unsafe(no_mangle)]
pub extern "system" fn PdhAddEnglishCounterA(
    query: HQuery,
    path: GuestPtr<u8>,
    user: UserData,
    out: GuestPtr<HCounter>,
) -> PdhStatus {
    PdhAddCounterA(query, path, user, out)
}

/// `PDH_STATUS PdhRemoveCounter(PDH_HCOUNTER hCounter)`.
#[unsafe(no_mangle)]
pub extern "system" fn PdhRemoveCounter(counter: HCounter) -> PdhStatus {
    status(COUNTERS.close(counter).map(drop).map_err(PdhStatus::from))
}

/// `PDH_STATUS PdhCloseQuery(PDH_HQUERY hQuery)`: its counters are closed too
/// (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn PdhCloseQuery(query: HQuery) -> PdhStatus {
    let closed = QUERIES.close(query).map(drop).map_err(PdhStatus::from);
    if closed.is_ok() {
        for counter in counters() {
            if COUNTERS.with(counter, |c| c.query == query) == Ok(true) {
                drop(COUNTERS.close(counter));
            }
        }
    }
    status(closed)
}

fn collect(query: HQuery) -> R<()> {
    QUERIES.with(query, |_| ())?;
    let now = Snapshot::take()?;
    let mut valid = false;
    for counter in counters() {
        // An error: the counter is closed.
        let _ = COUNTERS.with(counter, |c| {
            if c.query == query {
                c.before = c.last;
                c.last = now.of(&c.what);
                c.read = true;
                valid |= c.last.is_some();
            }
        });
    }
    QUERIES.with(query, |q| q.collected = q.collected.saturating_add(1))?;
    if valid { Ok(()) } else { Err(PdhStatus::NO_DATA) }
}

/// `PDH_STATUS PdhCollectQueryData(PDH_HQUERY hQuery)`: `PDH_NO_DATA` when the
/// query has no counter, or none with a value (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn PdhCollectQueryData(query: HQuery) -> PdhStatus {
    status(collect(query))
}

/// The bits of `dwFormat` (`pdh.h`).
mod format {
    pub const LONG: u32 = 0x100;
    pub const DOUBLE: u32 = 0x200;
    pub const LARGE: u32 = 0x400;
    pub const NO_SCALE: u32 = 0x1000;
    pub const TIMES_1000: u32 = 0x2000;
    pub const NO_CAP_100: u32 = 0x8000;
}

/// The counter types (`winperf.h`): `PERF_COUNTER_RAWCOUNT`,
/// `PERF_100NSEC_TIMER` and `PERF_100NSEC_TIMER_INV`.
const RAW_COUNT: u32 = 0x0001_0000;
const TIMER: u32 = 0x2051_0500;
const TIMER_INVERSE: u32 = 0x2151_0500;

/// `PDH_FMT_COUNTERVALUE`: the union is one 64-bit word, of which `longValue`
/// is the first half.
#[repr(C, align(8))]
pub struct CounterValue {
    status: u32,
    _pad: u32,
    value: u64,
}

/// A counter's type, and its value or why it has none.
fn value_of(c: &Counter, flags: u32) -> (u32, R<f64>) {
    let kind = match c.what {
        What::Processor(_, Part::Busy) => TIMER_INVERSE,
        What::Processor(..) | What::ProcessTime(..) => TIMER,
        _ => RAW_COUNT,
    };
    let value = || {
        let last = c.last.ok_or(if c.read { PdhStatus::NO_INSTANCE } else { PdhStatus::CSTATUS_INVALID_DATA })?;
        if kind == RAW_COUNT {
            return Ok(last.value as f64);
        }
        // A rate is between two readings (Learn).
        let before = c.before.ok_or(PdhStatus::CSTATUS_INVALID_DATA)?;
        let passed = last.at - before.at;
        if passed <= 0 {
            return Err(PdhStatus::CALC_NEGATIVE_DENOMINATOR);
        }
        // The host counts in ticks, so a short time can look longer than it was.
        let percent = (last.value - before.value).max(0) as f64 * 100.0 / passed as f64;
        let is_one = matches!(c.what, What::Processor(..));
        Ok(if is_one || flags & format::NO_CAP_100 == 0 { percent.min(100.0) } else { percent })
    };
    (kind, value())
}

fn formatted(counter: HCounter, flags: u32, kind: GuestPtr<u32>, out: GuestPtr<CounterValue>) -> R<()> {
    let wanted = flags & (format::LONG | format::DOUBLE | format::LARGE);
    let known = wanted | format::NO_SCALE | format::TIMES_1000 | format::NO_CAP_100;
    if out.is_null() || wanted.count_ones() != 1 || flags & !known != 0 {
        return Err(PdhStatus::INVALID_ARGUMENT);
    }
    let (of_kind, value) = COUNTERS.with(counter, |c| value_of(c, flags))?;
    if !kind.is_null() {
        kind.write(of_kind);
    }
    let scale = if flags & format::TIMES_1000 != 0 { 1000.0 } else { 1.0 };
    let (status, bits) = match value {
        Ok(v) => {
            let v = v * scale;
            let bits = match wanted {
                format::LONG => u64::from(v as i32 as u32),
                format::LARGE => v as i64 as u64,
                _ => v.to_bits(),
            };
            (PdhStatus::SUCCESS, bits)
        }
        Err(e) => (e, 0),
    };
    guest_common::field!(out, CounterValue.status).write(status.0);
    guest_common::field!(out, CounterValue.value).write(bits);
    match status {
        PdhStatus::SUCCESS => Ok(()),
        PdhStatus::CALC_NEGATIVE_DENOMINATOR => Err(status),
        _ => Err(PdhStatus::INVALID_DATA),
    }
}

/// `PDH_STATUS PdhGetFormattedCounterValue(PDH_HCOUNTER hCounter, DWORD
/// dwFormat, LPDWORD lpdwType, PPDH_FMT_COUNTERVALUE pValue)`: a counter
/// without a value is `PDH_INVALID_DATA`, and `CStatus` says why (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn PdhGetFormattedCounterValue(
    counter: HCounter,
    flags: u32,
    kind: GuestPtr<u32>,
    out: GuestPtr<CounterValue>,
) -> PdhStatus {
    status(formatted(counter, flags, kind, out))
}
