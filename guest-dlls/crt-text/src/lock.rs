//! The runtimes' critical sections, held by guards.

use guest_common::ptr::{GuestPtr, keeping};
use guest_common::sync::CriticalSectionStorage;
use nt_types::abi::RtlCriticalSection;

use crate::imports::{RtlEnterCriticalSection, RtlLeaveCriticalSection, RtlTryEnterCriticalSection};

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

/// What `f` answers, with `section` held. `f` may read and write the program's memory
/// and call its functions: when an exception goes through it to a handler of the
/// program's, the section is free again, as by C's `__finally`.
pub fn holding<R>(section: &'static CriticalSectionStorage, f: impl FnOnce() -> R) -> R {
    keeping(hold(section), |_| f()).1
}

/// [`hold_at`] a section that no other thread holds; `None` when one does.
pub fn try_hold_at(section: GuestPtr<RtlCriticalSection>) -> Option<Held> {
    (RtlTryEnterCriticalSection(section) != 0).then(|| Held(section))
}

impl Drop for Held {
    fn drop(&mut self) {
        RtlLeaveCriticalSection(self.0);
    }
}
