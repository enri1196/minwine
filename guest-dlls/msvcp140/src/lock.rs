//! `std::_Lockit` (`yvals.h`): the library's nested locks (D169). Eight
//! recursive locks, one per kind, initialized at process attach.
//! `Kind::LOCALE.lock()` holds one until its guard goes; a `_Lockit` of the
//! program's holds one from its constructor to its destructor.

use guest_common::field;
use guest_common::sync::CriticalSectionStorage;
use nt_types::NtStatus;

use crate::imports;
use crate::layout::{Lockit, Obj};

const KINDS: usize = 8;

static LOCKS: [CriticalSectionStorage; KINDS] = [const { CriticalSectionStorage::new() }; KINDS];

/// Which of the locks: a `_Lockit`'s `kind`.
#[derive(Clone, Copy)]
pub struct Kind(usize);

impl Kind {
    /// `_LOCK_LOCALE`.
    pub const LOCALE: Kind = Kind(0);

    fn of(kind: i32) -> Kind {
        if kind as u32 as usize >= KINDS {
            // D169: a kind outside 0 to 7 is not implemented.
            guest_common::rt::fail_fast(NtStatus::NOT_IMPLEMENTED);
        }
        Kind(kind as usize)
    }

    /// Hold the lock until the guard goes. A C++ exception drops no guard:
    /// drop it before a call that throws.
    #[must_use]
    pub fn lock(self) -> KindGuard {
        self.enter();
        KindGuard(self)
    }

    fn enter(self) {
        imports::RtlEnterCriticalSection(LOCKS[self.0].addr());
    }

    fn leave(self) {
        imports::RtlLeaveCriticalSection(LOCKS[self.0].addr());
    }
}

/// A held lock.
pub struct KindGuard(Kind);

impl Drop for KindGuard {
    fn drop(&mut self) {
        self.0.leave();
    }
}

/// Initialize the locks (process attach).
pub fn attach() {
    for lock in &LOCKS {
        imports::RtlInitializeCriticalSection(lock.addr());
    }
}

impl Obj<Lockit> {
    /// Take lock `kind` for the object, which remembers it.
    pub fn construct(self, kind: Kind) {
        kind.enter();
        field!(*self, Lockit.locktype).write(kind.0 as i32);
    }

    /// Give back the lock that the object holds.
    pub fn destroy(self) {
        Kind::of(field!(*self, Lockit.locktype).read()).leave();
    }
}

/// `_Lockit::_Lockit(int kind)`: lock `kind` and remember it.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??0_Lockit@std@@QEAA@H@Z"))]
pub extern "C" fn lockit_ctor(this: Obj<Lockit>, kind: i32) -> Obj<Lockit> {
    this.construct(Kind::of(kind));
    this
}

/// `_Lockit::~_Lockit()`: unlock the remembered kind.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??1_Lockit@std@@QEAA@XZ"))]
pub extern "C" fn lockit_dtor(this: Obj<Lockit>) {
    this.destroy();
}
