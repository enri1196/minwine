//! `IMFMediaTimeRange` and `IMFMediaError`.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::com::{Com, IMFMediaError, IMFMediaTimeRange};
use guest_common::object::{OK, create};
use guest_common::{class, implement};
use mfcore::hr;

use crate::GuestPtr;
use crate::imports::{ProcessHeap, RwLock};

/// Ranges of seconds, in order and apart.
struct Ranges(RwLock<Vec<(f64, f64), ProcessHeap>>);

class! { Ranges in ProcessHeap { IMFMediaTimeRange } }

impl Ranges {
    fn bound(&self, index: u32, out: GuestPtr<f64>, of: fn(&(f64, f64)) -> f64) -> Result<(), u32> {
        if out.is_null() {
            return Err(hr::E_POINTER);
        }
        let bound = self.0.read().get(index as usize).map(of).ok_or(hr::E_INVALIDARG)?;
        out.write(bound);
        Ok(())
    }

    /// Ranges that touch become one.
    fn add(&self, start: f64, end: f64) -> Result<(), u32> {
        if start > end || start.is_nan() || end.is_nan() {
            return Err(hr::E_INVALIDARG);
        }
        let mut all = self.0.write();
        all.try_reserve(1).map_err(|_| hr::E_OUTOFMEMORY)?;
        let from = all.iter().take_while(|r| r.1 < start).count();
        let touched = all[from..].iter().take_while(|r| r.0 <= end).count();
        let (mut low, mut high) = (start, end);
        for r in &all[from..from + touched] {
            (low, high) = (low.min(r.0), high.max(r.1));
        }
        for _ in 0..touched {
            all.remove(from);
        }
        all.insert(from, (low, high));
        Ok(())
    }
}

implement! {
    IMFMediaTimeRange for Ranges {
        fn get_length(s: Uncounted) -> u32 {
            s.0.read().len() as u32
        }
        fn get_start(s: Uncounted, index: u32, start: GuestPtr<f64>) {
            s.bound(index, start, |r| r.0)?;
            OK
        }
        fn get_end(s: Uncounted, index: u32, end: GuestPtr<f64>) {
            s.bound(index, end, |r| r.1)?;
            OK
        }
        fn contains_time(s: Uncounted, time: f64) -> u32 {
            u32::from(s.0.read().iter().any(|r| (r.0..=r.1).contains(&time)))
        }
        fn add_range(s: Uncounted, start: f64, end: f64) {
            s.add(start, end)?;
            OK
        }
        fn clear(s: Uncounted) {
            s.0.write().clear();
            OK
        }
    }
}

/// Ranges that start with `first`.
pub fn ranges(first: Option<(f64, f64)>) -> Result<Com<IMFMediaTimeRange>, u32> {
    let all = create(Ranges(RwLock::new(Vec::new_in(ProcessHeap::new()))))?;
    if let Some((start, end)) = first {
        all.add(start, end)?;
    }
    Ok(all.into_com())
}

struct MediaError {
    code: AtomicU32,
    extended: AtomicU32,
}

class! { MediaError in ProcessHeap { IMFMediaError } }

implement! {
    IMFMediaError for MediaError {
        fn get_error_code(s: Uncounted) -> u32 {
            s.code.load(Ordering::Relaxed)
        }
        fn get_extended_error_code(s: Uncounted) -> u32 {
            s.extended.load(Ordering::Relaxed)
        }
        fn set_error_code(s: Uncounted, code: i32) {
            // MF_MEDIA_ENGINE_ERR has the values 0 to 5.
            if !(0..=5).contains(&code) {
                return Err(hr::E_INVALIDARG);
            }
            s.code.store(code as u32, Ordering::Relaxed);
            OK
        }
        fn set_extended_error_code(s: Uncounted, error: u32) {
            s.extended.store(error, Ordering::Relaxed);
            OK
        }
    }
}

/// An error of the code and the `HRESULT`.
pub fn error(code: u32, extended: u32) -> Result<Com<IMFMediaError>, u32> {
    Ok(create(MediaError { code: AtomicU32::new(code), extended: AtomicU32::new(extended) })?.into_com())
}
