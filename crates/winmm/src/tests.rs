//! `time` and `period`.

use crate::code::*;
use crate::period::{MAX_VALUES, Periods, Refused, Request, resolution};
use crate::time::*;

const MS: u64 = TICKS_PER_MS;
/// 2^32 ms in interrupt time: where `timeGetTime` wraps (about 49.7 days).
const WRAP: u64 = (1u64 << 32) * MS;

#[test]
fn the_codes_are_the_headers_values() {
    assert_eq!((MMSYSERR_NOERROR, MMSYSERR_ERROR, MMSYSERR_INVALPARAM), (0, 1, 11));
    assert_eq!((TIMERR_NOERROR, TIMERR_NOCANDO, TIMERR_STRUCT), (0, 97, 129));
}

#[test]
fn time_get_time_counts_milliseconds_and_wraps_as_a_dword() {
    assert_eq!(milliseconds(0), 0);
    assert_eq!(milliseconds(9_999), 0, "truncated, never rounded up");
    assert_eq!(milliseconds(10_000), 1);
    assert_eq!(milliseconds(123_456_789), 12_345);
    assert_eq!(milliseconds(WRAP - MS), u32::MAX);
    assert_eq!(milliseconds(WRAP), 0, "2^32 ms wraps to 0");
    assert_eq!(milliseconds(WRAP + 5 * MS), 5);
    assert_eq!(milliseconds(u64::MAX), (u64::MAX / MS) as u32);
}

#[test]
fn differences_of_dword_times_survive_the_wrap() {
    assert_eq!(elapsed(100, 150), 50);
    let before = milliseconds(WRAP - 20 * MS);
    let after = milliseconds(WRAP + 30 * MS);
    assert!(after < before, "the raw values went backwards");
    assert_eq!(elapsed(before, after), 50);
    assert_eq!(elapsed(u32::MAX, 0), 1);
    assert_eq!(elapsed(7, 7), 0);
}

#[test]
fn the_range_is_one_ms_to_a_million() {
    assert_eq!((PERIOD_MIN, PERIOD_MAX), (1, 1_000_000));
    assert!(!in_range(0));
    assert!(in_range(1));
    assert!(in_range(1_000_000));
    assert!(!in_range(1_000_001));
    assert!(!in_range(u32::MAX));
}

#[test]
fn dev_caps_refuses_null_and_short_sizes() {
    assert_eq!(dev_caps(false, 8), Ok((1, 1_000_000)));
    assert_eq!(dev_caps(false, 16), Ok((1, 1_000_000)), "a larger size is accepted");
    assert_eq!(dev_caps(false, u32::MAX), Ok((1, 1_000_000)));
    assert_eq!(dev_caps(true, 8), Err(TIMERR_NOCANDO), "documented: NULL");
    for size in [0, 1, 4, 7] {
        assert_eq!(dev_caps(false, size), Err(TIMERR_NOCANDO), "size {size}");
    }
    assert_eq!(DEV_CAPS_OK, MMSYSERR_NOERROR);
}

#[test]
fn system_time_checks_the_size_then_the_pointer() {
    assert_eq!(system_time(false, 12), Ok(()));
    assert_eq!(system_time(false, 64), Ok(()));
    assert_eq!(system_time(false, 11), Err(TIMERR_STRUCT));
    assert_eq!(system_time(false, 0), Err(TIMERR_STRUCT));
    assert_eq!(system_time(true, 4), Err(TIMERR_STRUCT), "the size first");
    assert_eq!(system_time(true, 12), Err(TIMERR_NOCANDO));
    assert_eq!((MMTIME_SIZE, TIME_MS, SYSTEM_TIME_OK), (12, 1, TIMERR_NOERROR));
}

#[test]
fn the_version_is_3_10() {
    assert_eq!(MMSYSTEM_VERSION, 0x030A);
}

#[test]
fn the_resolution_is_the_period_in_100_ns_saturated() {
    assert_eq!(resolution(1), 10_000);
    assert_eq!(resolution(16), 160_000);
    assert_eq!(resolution(429_496), 4_294_960_000);
    assert_eq!(resolution(429_497), u32::MAX, "saturated, not wrapped");
    assert_eq!(resolution(1_000_000), u32::MAX);
}

#[test]
fn begin_and_end_count_per_value_and_hold_the_smallest() {
    let mut p = Periods::new();
    assert_eq!(p.smallest(), None);
    assert_eq!(p.begin(5), Ok(Request::Set(50_000)));
    assert_eq!(p.begin(5), Ok(Request::Keep));
    assert_eq!(p.begin(2), Ok(Request::Set(20_000)), "a smaller value replaces the request");
    assert_eq!(p.begin(10), Ok(Request::Keep));
    assert_eq!((p.count(5), p.count(2), p.count(10), p.count(3)), (2, 1, 1, 0));
    assert_eq!(p.smallest(), Some(2));
    assert_eq!(p.end(5), Ok(Request::Keep));
    assert_eq!(p.end(2), Ok(Request::Set(50_000)), "back to the next smallest");
    assert_eq!(p.end(5), Ok(Request::Set(100_000)));
    assert_eq!(p.end(5), Err(Refused::NotBegun), "no count of 5 left");
    assert_eq!(p.end(10), Ok(Request::Release), "the last count releases");
    assert_eq!(p.smallest(), None);
    assert_eq!(p.end(10), Err(Refused::NotBegun));
}

#[test]
fn begin_and_end_refuse_values_out_of_range() {
    let mut p = Periods::new();
    for v in [0, 1_000_001, u32::MAX] {
        assert_eq!(p.begin(v), Err(Refused::OutOfRange), "begin {v}");
        assert_eq!(p.end(v), Err(Refused::OutOfRange), "end {v}");
    }
    assert_eq!(p.end(1), Err(Refused::NotBegun), "never begun");
    assert_eq!(p.begin(1_000_000), Ok(Request::Set(u32::MAX)));
    assert_eq!(p.begin(1), Ok(Request::Set(10_000)));
    assert_eq!(p.end(1_000_000), Ok(Request::Keep));
    assert_eq!(p.end(1), Ok(Request::Release));
    for r in [Refused::OutOfRange, Refused::NotBegun, Refused::TooMany] {
        assert_eq!(r.code(), TIMERR_NOCANDO);
    }
}

#[test]
fn distinct_values_are_bounded_and_a_freed_entry_is_reused() {
    let mut p = Periods::new();
    for v in 1..=MAX_VALUES as u32 {
        assert!(p.begin(v + 100).is_ok());
    }
    assert_eq!(p.begin(1), Err(Refused::TooMany), "a 65th distinct value");
    assert_eq!(p.smallest(), Some(101), "the refusal changed nothing");
    assert_eq!(p.begin(101), Ok(Request::Keep), "a held value still counts");
    assert_eq!(p.end(150), Ok(Request::Keep));
    assert_eq!(p.begin(1), Ok(Request::Set(10_000)), "the freed entry");
    assert_eq!(p.begin(2), Err(Refused::TooMany));
}
