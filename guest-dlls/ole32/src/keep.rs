//! What `IPersistStorage` asks of an object (Learn): which storage is its
//! own, whether it is newer than that, and which of the interface's modes it
//! is in (P14, D1319, D1484).

use com::hr;
use guest_common::com::IStorage;
use guest_common::object::Shared;

use crate::base::Kept;

/// A storage of the program's.
pub type Storage = Shared<Kept<IStorage>>;

/// The modes of Learn's `IPersistStorage`. `copy`: the last `Save` was to a
/// storage that is not the object's own.
#[derive(Clone, Copy, Debug, Default)]
enum Mode {
    /// Before `InitNew` and `Load` too.
    #[default]
    Normal,
    NoScribble {
        copy: bool,
    },
    HandsOff {
        copy: bool,
    },
}

/// An object's storage.
#[derive(Debug, Default)]
pub struct OwnStorage {
    storage: Option<Storage>,
    dirty: bool,
    /// Changed after the last `Save`.
    since: bool,
    /// There was a `Save` since then, if only of a copy.
    copied: bool,
    mode: Mode,
}

impl OwnStorage {
    /// `InitNew` (`dirty`) or `Load`. The storage that it had is for the caller
    /// to release outside its lock.
    pub fn begin(&mut self, storage: Storage, dirty: bool) -> Option<Storage> {
        let old = core::mem::replace(self, OwnStorage { storage: Some(storage), dirty, ..OwnStorage::default() });
        old.storage
    }

    pub fn storage(&self) -> Option<Storage> {
        self.storage.clone()
    }

    pub fn has_storage(&self) -> bool {
        self.storage.is_some()
    }

    pub fn touch(&mut self) {
        (self.dirty, self.since, self.copied) = (true, true, false);
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Whether it changed since the last `Save`, to whatever storage: that is
    /// what the default handler calls dirty, and not the cache in it (native
    /// run r2).
    pub fn is_new(&self) -> bool {
        self.dirty && !self.copied
    }

    /// The storage the object may write to of its own accord: none after
    /// `Save` and `HandsOffStorage`, until `SaveCompleted`.
    pub fn writable(&self) -> Option<Storage> {
        if matches!(self.mode, Mode::Normal) { self.storage() } else { None }
    }

    /// The object wrote to its own storage all it has.
    pub fn stored(&mut self) {
        (self.dirty, self.since) = (false, false);
    }

    /// Whether `HandsOffStorage` took the storage away and `SaveCompleted`
    /// gave none back.
    pub fn is_away(&self) -> bool {
        matches!(self.mode, Mode::HandsOff { .. })
    }

    /// `Save` succeeded. A copy leaves the object as new as it was. One that
    /// is made while the object has no storage does not end that, and does
    /// not make the next one the newest (native run r1 of D1403).
    pub fn saved(&mut self, same: bool) {
        if self.is_away() {
            (self.dirty, self.since, self.mode) = (true, true, Mode::HandsOff { copy: true });
            self.copied = false;
            return;
        }
        if same {
            self.dirty = false;
        }
        (self.since, self.copied, self.mode) = (false, true, Mode::NoScribble { copy: !same });
    }

    /// `HandsOffStorage`: the storage to release.
    pub fn hands_off(&mut self) -> Option<Storage> {
        let copy = matches!(self.mode, Mode::NoScribble { copy: true } | Mode::HandsOff { copy: true });
        self.mode = Mode::HandsOff { copy };
        self.storage.take()
    }

    /// `SaveCompleted`, with Learn's errors. Without a new storage the
    /// object keeps its own, and what was saved elsewhere was a copy. With
    /// one, that has what was last saved; after `HandsOffStorage` without a
    /// `Save` it is a copy of the old one, and nothing changes.
    ///
    /// Whether the object's own storage is now the one the last `Save`
    /// wrote as a copy, and the storage that is no longer the object's, for
    /// the caller to release outside its lock.
    pub fn completed(&mut self, new: Option<&Storage>) -> Result<(bool, Option<Storage>), u32> {
        let (copy, away) = match self.mode {
            Mode::Normal => return Err(hr::E_UNEXPECTED),
            Mode::HandsOff { .. } if new.is_none() => return Err(hr::E_INVALIDARG),
            Mode::NoScribble { copy } => (copy, false),
            Mode::HandsOff { copy } => (copy, true),
        };
        self.mode = Mode::Normal;
        let moved = copy && new.is_some();
        // After `HandsOffStorage` it stays as new as it was (native run r2).
        if moved && !away {
            self.dirty = self.since;
        }
        Ok((moved, new.and_then(|n| self.storage.replace(n.clone()))))
    }
}
