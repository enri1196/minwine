//! minwine's own log line from a guest DLL (D66): one `MinwineLog` gate
//! call per line, and the once-per-process lines a DLL keeps a bit set of.
//! One copy of what seven DLLs each wrote for themselves (D673).

use core::sync::atomic::{AtomicU64, Ordering};

use nt_types::{RawCall, Sysno};

use crate::ptr;

/// The longest line: the rest of `parts` is cut.
const MAX_LINE: usize = 256;

/// One `MinwineLog` line (D66): `parts` one after another, cut at
/// [`MAX_LINE`] bytes.
pub fn log(parts: &[&[u8]]) {
    let mut buf = [0u8; MAX_LINE];
    let mut n = 0;
    for (slot, &b) in buf.iter_mut().zip(parts.iter().flat_map(|p| p.iter())) {
        *slot = b;
        n += 1;
    }
    let _ = ptr::gate_call(&RawCall::new(Sysno::MinwineLog, &[buf.as_ptr() as u64, n as u64]));
}

/// The lines a DLL writes once per process, each under a flag bit of its
/// own choosing.
pub struct Once(AtomicU64);

impl Once {
    pub const fn new() -> Once {
        Once(AtomicU64::new(0))
    }

    /// Is this the first time `flag` (one or more bits) is asked for? It
    /// is set from now on.
    pub fn first(&self, flag: u64) -> bool {
        self.0.fetch_or(flag, Ordering::Relaxed) & flag == 0
    }

    /// [`log`] `parts` the first time `flag` is asked for.
    pub fn log(&self, flag: u64, parts: &[&[u8]]) {
        if self.first(flag) {
            log(parts);
        }
    }
}

impl Default for Once {
    fn default() -> Once {
        Once::new()
    }
}
