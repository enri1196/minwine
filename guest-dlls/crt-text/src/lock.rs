//! The runtimes' critical sections, held by guards.

use guest_common::ptr::GuestPtr;
use guest_common::sync::CriticalSectionStorage;

use crate::imports::{RtlEnterCriticalSection, RtlLeaveCriticalSection};

/// A section that is held until this goes.
#[must_use]
pub struct Held(&'static CriticalSectionStorage);

/// Wait for `section` and hold it. A thread may hold a section twice.
pub fn hold(section: &'static CriticalSectionStorage) -> Held {
    RtlEnterCriticalSection(GuestPtr::new(section.addr()));
    Held(section)
}

impl Drop for Held {
    fn drop(&mut self) {
        RtlLeaveCriticalSection(GuestPtr::new(self.0.addr()));
    }
}
