//! The service names of a DDEML instance (DdeNameService) and what its
//! `afCmd` flags keep from its callback.

use alloc::vec::Vec;

use crate::{Alloc, push, xtyp};

pub const CLIENT_ONLY: u32 = 0x10;
pub const FILTER_INITS: u32 = 0x20;
pub const FAIL_SELF: u32 = 0x1000;
const FAIL_CONNECTIONS: u32 = 0x2000;
const FAIL_ADVISES: u32 = 0x4000;
const FAIL_EXECUTES: u32 = 0x8000;
const FAIL_POKES: u32 = 0x1_0000;
const FAIL_REQUESTS: u32 = 0x2_0000;
const FAIL_ALL: u32 = 0x3_F000;
const SKIP_CONFIRMS: u32 = 0x4_0000;
const SKIP_REGISTER: u32 = 0x8_0000;
const SKIP_UNREGISTER: u32 = 0x10_0000;
const SKIP_DISCONNECTS: u32 = 0x20_0000;

/// The instance's flags let a transaction of `kind` reach its callback
/// (Learn, DdeInitialize). A server transaction that does not is refused, a
/// notification dropped.
pub const fn wanted(flags: u32, kind: u32) -> bool {
    // "Prevents the application from becoming a server": APPCMD_CLIENTONLY.
    let flags = if flags & CLIENT_ONLY != 0 { flags | FAIL_ALL } else { flags };
    let bar = match kind & 0xF0 {
        0x60 | 0xE0 => FAIL_CONNECTIONS,
        0x30 | 0x40 => FAIL_ADVISES,
        0x50 => FAIL_EXECUTES,
        0x90 => FAIL_POKES,
        0xB0 => FAIL_REQUESTS,
        0x70 => SKIP_CONFIRMS,
        0xA0 => SKIP_REGISTER,
        0xD0 => SKIP_UNREGISTER,
        0xC0 => SKIP_DISCONNECTS,
        _ => 0,
    };
    flags & bar == 0
}

/// A registered name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Name {
    /// The base name's atom.
    pub base: u16,
    /// The atom of the name that is this instance's alone.
    pub own: u16,
}

pub struct Names<A: Alloc> {
    list: Vec<Name, A>,
    /// DNS_FILTERON, the default.
    pub filter: bool,
}

impl<A: Alloc> core::fmt::Debug for Names<A> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Names").field("list", &&self.list[..]).field("filter", &self.filter).finish()
    }
}

impl<A: Alloc> Names<A> {
    pub fn new(a: A) -> Names<A> {
        Names { list: Vec::new_in(a), filter: true }
    }

    pub fn has(&self, base: u16) -> bool {
        self.list.iter().any(|n| n.base == base)
    }

    /// Register a name; false without memory.
    #[must_use]
    pub fn register(&mut self, n: Name) -> bool {
        self.has(n.base) || push(&mut self.list, n)
    }

    /// Unregister `base`, or every name for 0: one that went, until there is
    /// none.
    pub fn unregister(&mut self, base: u16) -> Option<Name> {
        let at = self.list.iter().position(|n| base == 0 || n.base == base)?;
        Some(self.list.remove(at))
    }

    /// The transaction a WM_DDE_INITIATE for `service` and `topic` (0 for
    /// any) is and the service it names, or `None` when the filter keeps it
    /// from the callback: with it on, only registered names and this
    /// instance's own are asked for, and none at all without a registered
    /// name. The callback sees an own name as the base name it stands for
    /// (inferred).
    pub fn initiate(&self, service: u16, topic: u16) -> Option<(u32, u16)> {
        let known = self.list.iter().find(|n| service != 0 && (n.base == service || n.own == service));
        if self.filter && (self.list.is_empty() || (service != 0 && known.is_none())) {
            return None;
        }
        let kind = if service != 0 && topic != 0 { xtyp::CONNECT } else { xtyp::WILDCONNECT };
        Some((kind, known.map_or(service, |n| n.base)))
    }
}
