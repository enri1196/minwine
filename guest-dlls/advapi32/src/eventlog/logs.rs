//! Which logs there are, and which one a source writes to.

use crate::error::Win32;
use crate::handle::HKey;
use crate::store::{Key, Part};

/// A short string held in place.
#[derive(Clone, Copy)]
pub struct Name<const N: usize> {
    pub units: [u16; N],
    pub len: usize,
}

impl<const N: usize> Name<N> {
    pub const EMPTY: Name<N> = Name { units: [0; N], len: 0 };

    /// `None` when it does not fit with a NUL.
    pub fn new(s: &[u16]) -> Option<Name<N>> {
        let mut n = Name { len: s.len(), ..Name::EMPTY };
        n.units.get_mut(..N - 1)?.get_mut(..s.len())?.copy_from_slice(s);
        Some(n)
    }

    pub fn ascii(s: &str) -> Name<N> {
        let mut n = Name { len: s.len().min(N - 1), ..Name::EMPTY };
        n.units[..N - 1].iter_mut().zip(s.bytes()).for_each(|(w, b)| *w = b.into());
        n
    }

    pub fn get(&self) -> &[u16] {
        &self.units[..self.len]
    }
}

/// A log's name; a longer one is not found.
pub type LogName = Name<64>;

impl LogName {
    pub fn is(&self, other: &LogName) -> bool {
        rtl::scm::same(self.get(), other.get())
    }

    pub fn application() -> LogName {
        LogName::ascii(APPLICATION)
    }

    /// Only the system writes to the Security log.
    pub fn is_security(&self) -> bool {
        self.is(&LogName::ascii(SECURITY))
    }
}

/// Learn's `Eventlog` key.
const LOGS: &str = "SYSTEM\\CurrentControlSet\\Services\\EventLog";
const STATE: &str = "SOFTWARE\\minwine\\EventLog\\";
const APPLICATION: &str = "Application";
const SECURITY: &str = "Security";
/// The logs every installation has.
const STANDARD: [&str; 3] = [APPLICATION, "System", SECURITY];
const HKLM: HKey = HKey::LOCAL_MACHINE;

/// The key at `path`, if there is one.
fn key(path: &[Part]) -> Result<Option<Key>, Win32> {
    match Key::open(HKLM, path, false) {
        Err(Win32::NOT_ENOUGH_MEMORY) => Err(Win32::NOT_ENOUGH_MEMORY),
        r => Ok(r.ok()),
    }
}

/// A name that is one registry key's and no path.
fn is_plain(s: &[u16]) -> bool {
    !s.is_empty() && !s.contains(&u16::from(b'\\'))
}

/// The log of that name: a standard one or a custom log of the registry.
pub fn log_named(name: &[u16]) -> Result<Option<LogName>, Win32> {
    let standard = STANDARD.iter().map(|s| LogName::ascii(s)).find(|s| rtl::scm::same(s.get(), name));
    if standard.is_some() || !is_plain(name) {
        return Ok(standard);
    }
    let known = key(&[Part::Text(LOGS), Part::Text("\\"), Part::Units(name)])?;
    Ok(known.and_then(|_| LogName::new(name)))
}

/// The log a source writes to: the one that has it as a subkey, the log of
/// that very name, or the Application log (Learn).
pub fn log_of_source(source: &[u16]) -> Result<LogName, Win32> {
    if let Some(log) = log_named(source)? {
        return Ok(log);
    }
    let slash = || Part::Text("\\");
    if let Some(root) = key(&[Part::Text(LOGS)])?.filter(|_| is_plain(source)) {
        for i in 0.. {
            let log = match root.child(i) {
                Err(Win32::NOT_ENOUGH_MEMORY) => return Err(Win32::NOT_ENOUGH_MEMORY),
                Err(_) => break,
                Ok(log) => log,
            };
            if key(&[Part::Text(LOGS), slash(), Part::Units(&log), slash(), Part::Units(source)])?.is_some() {
                return Ok(log_named(&log)?.unwrap_or_else(LogName::application));
            }
        }
    }
    Ok(LogName::application())
}

/// How often a log was cleared or started again: a handle from before cannot
/// read it.
pub fn cleared(log: &LogName) -> Result<u32, Win32> {
    match key(&[Part::Text(STATE), Part::Units(log.get())])? {
        Some(k) => Ok(k.dword("Cleared")?.unwrap_or(0)),
        None => Ok(0),
    }
}

/// End the reading of a log, which the caller has locked, by the handles
/// there are.
pub fn count_cleared(log: &LogName) -> Result<(), Win32> {
    let n = cleared(log)?.wrapping_add(1);
    Key::create(HKLM, &[Part::Text(STATE), Part::Units(log.get())])?.0.set_dword("Cleared", n)
}
