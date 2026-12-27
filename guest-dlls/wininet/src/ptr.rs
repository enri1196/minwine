//! wininet.dll's `unsafe`: that its values and structures can be copied to
//! and from guest memory (D1352).

pub(crate) use guest_common::ptr::*;

use crate::handle::Context;

// SAFETY: a `#[repr(transparent)]` pointer-sized integer: no padding, and any
// bits are a value.
unsafe impl Pod for Context {}

/// `SYSTEMTIME`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SystemTime {
    pub year: u16,
    pub month: u16,
    pub day_of_week: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub milliseconds: u16,
}

// SAFETY: integers without padding: any bits are a value.
unsafe impl Pod for SystemTime {}

impl From<inet::wininet::SystemTime> for SystemTime {
    fn from(t: inet::wininet::SystemTime) -> SystemTime {
        SystemTime {
            year: t.year,
            month: t.month,
            day_of_week: t.day_of_week,
            day: t.day,
            hour: t.hour,
            minute: t.minute,
            second: t.second,
            milliseconds: t.milliseconds,
        }
    }
}

/// `INTERNET_VERSION_INFO`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct VersionInfo {
    pub major: u32,
    pub minor: u32,
}

// SAFETY: as above.
unsafe impl Pod for VersionInfo {}

const _: () = assert!(size_of::<SystemTime>() == 16);
const _: () = assert!(size_of::<VersionInfo>() == 8);
