//! The sessions between `SymInitialize` and `SymCleanup`, and the modules
//! that each was told of. One lock covers both: a session that ends takes
//! its modules with it.

use guest_common::handle::{HModule, Handle};
use guest_common::sync::SpinLock;

/// The process's sessions.
pub static SESSIONS: SpinLock<Sessions> = SpinLock::new(Sessions { live: [None; 16], loaded: [None; 256] });

/// What `SymInitialize` or `SymLoadModule64` loaded (D1202).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Loaded {
    /// `SymInitialize` with `fInvadeProcess`.
    Every,
    Module(HModule),
}

/// A session is known by the handle that the program chose for it.
pub struct Sessions {
    live: [Option<Handle>; 16],
    loaded: [Option<(Handle, Loaded)>; 256],
}

impl Sessions {
    pub fn is_live(&self, session: Handle) -> bool {
        self.live.contains(&Some(session))
    }

    /// Begin a session, or go on with a live one; false if there is no room.
    pub fn begin(&mut self, session: Handle) -> bool {
        if self.is_live(session) {
            return true;
        }
        let free = self.live.iter_mut().find(|s| s.is_none());
        free.map(|s| *s = Some(session)).is_some()
    }

    /// End a session; false if it is not live.
    pub fn end(&mut self, session: Handle) -> bool {
        let Some(s) = self.live.iter_mut().find(|s| **s == Some(session)) else { return false };
        *s = None;
        for l in self.loaded.iter_mut().filter(|l| l.is_some_and(|(of, _)| of == session)) {
            *l = None;
        }
        true
    }

    /// Remember that the session loaded `what`; false when it had. Past the
    /// table's end a load is not remembered, and a second one succeeds again.
    pub fn note_loaded(&mut self, session: Handle, what: Loaded) -> bool {
        let mut known = self.loaded.iter().flatten().filter(|(of, _)| *of == session);
        if known.any(|(_, l)| *l == what || *l == Loaded::Every) {
            return false;
        }
        if let Some(free) = self.loaded.iter_mut().find(|l| l.is_none()) {
            *free = Some((session, what));
        }
        true
    }
}
