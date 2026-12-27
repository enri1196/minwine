//! The runtimes' critical sections, held by guards.

use guest_common::ptr::GuestPtr;
use guest_common::sync::CriticalSectionStorage;
use nt_types::abi::RtlCriticalSection;

use crate::imports::{RtlEnterCriticalSection, RtlLeaveCriticalSection};

/// A section that is held until this goes.
#[must_use]
pub struct Held(GuestPtr<RtlCriticalSection>);

/// Wait for `section` and hold it. A thread may hold a section twice.
pub fn hold(section: &'static CriticalSectionStorage) -> Held {
    hold_at(section.ptr())
}

/// [`hold`] a section beside what it guards, in a block that outlives the guard.
pub fn hold_at(section: GuestPtr<RtlCriticalSection>) -> Held {
    RtlEnterCriticalSection(section);
    Held(section)
}

impl Drop for Held {
    fn drop(&mut self) {
        RtlLeaveCriticalSection(self.0);
    }
}
