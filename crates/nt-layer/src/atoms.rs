//! Atom tables (M11, D862): the process's global atom table, which window
//! property names share (D378), and its local one (`AddAtom`). Names follow
//! `rtl::atom`; the errors are Win32 codes.
//!
//! From Learn: adding a string that is already an atom returns that atom
//! and counts one more reference; the case of the first string added is
//! kept; deleting a string atom drops one reference and removes the name at
//! zero; deleting an integer atom does nothing. Inferred (not observed):
//! the error codes of a too-long name (`ERROR_INVALID_PARAMETER`), an empty
//! one (`ERROR_INVALID_NAME`, as SetProp's empty name is, D366), a name
//! that is no atom (`ERROR_FILE_NOT_FOUND`, the error GetProp shows for one,
//! D366) and an atom that is not in the table (`ERROR_INVALID_HANDLE`); a
//! freed atom number is given out again; a pinned atom (a window
//! property's name, D378) is never removed.

use rtl::atom::{self, Name};

/// `ERROR_FILE_NOT_FOUND`, `ERROR_INVALID_HANDLE`, `ERROR_NOT_ENOUGH_MEMORY`,
/// `ERROR_INVALID_PARAMETER`, `ERROR_INVALID_NAME`.
pub const FILE_NOT_FOUND: u32 = 2;
pub const INVALID_HANDLE: u32 = 6;
pub const NOT_ENOUGH_MEMORY: u32 = 8;
pub const INVALID_PARAMETER: u32 = 87;
pub const INVALID_NAME: u32 = 123;

type Result<T> = std::result::Result<T, u32>;

/// A name argument: an atom (`MAKEINTATOM`) or a string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arg<'a> {
    Atom(u16),
    Text(&'a [u16]),
}

#[derive(Clone, Debug)]
struct Entry {
    name: Vec<u16>,
    refs: u32,
    pinned: bool,
}

/// One atom table: string atom `0xC000 + i` is slot `i`.
#[derive(Clone, Debug, Default)]
pub struct Atoms {
    slots: Vec<Option<Entry>>,
}

/// The most string atoms a table holds (0xC000 to 0xFFFF).
const CAPACITY: usize = 0x4000;

impl Atoms {
    /// The string atom named `t` (case aside), if there is one.
    fn find_string(&self, t: &[u16]) -> Option<u16> {
        self.slots
            .iter()
            .position(|s| s.as_ref().is_some_and(|e| atom::same(&e.name, t)))
            .map(|i| atom::FIRST_STRING + i as u16)
    }

    fn entry_mut(&mut self, a: u16) -> Option<&mut Entry> {
        let i = a.checked_sub(atom::FIRST_STRING)? as usize;
        self.slots.get_mut(i)?.as_mut()
    }

    /// `AddAtom`: the atom of `arg`, a string one with one more reference.
    pub fn add(&mut self, arg: Arg) -> Result<u16> {
        let t = match arg {
            Arg::Atom(a) => return if atom::is_integer(a) { Ok(a) } else { Err(INVALID_PARAMETER) },
            Arg::Text(t) => t,
        };
        let t = match atom::classify(t) {
            Name::Integer(a) => return Ok(a),
            Name::BadInteger => return Err(INVALID_PARAMETER),
            Name::String(t) => t,
        };
        if t.is_empty() {
            return Err(INVALID_NAME);
        }
        if t.len() > atom::MAX_NAME {
            return Err(INVALID_PARAMETER);
        }
        if let Some(a) = self.find_string(t) {
            let e = self.entry_mut(a).expect("found");
            e.refs = e.refs.saturating_add(1);
            return Ok(a);
        }
        let i = match self.slots.iter().position(Option::is_none) {
            Some(i) => i,
            None if self.slots.len() < CAPACITY => {
                self.slots.push(None);
                self.slots.len() - 1
            }
            None => return Err(NOT_ENOUGH_MEMORY),
        };
        self.slots[i] = Some(Entry { name: t.to_vec(), refs: 1, pinned: false });
        Ok(atom::FIRST_STRING + i as u16)
    }

    /// [`Atoms::add`], and the atom is never removed after (a window
    /// property's name, D378).
    pub fn add_pinned(&mut self, arg: Arg) -> Result<u16> {
        let a = self.add(arg)?;
        if let Some(e) = self.entry_mut(a) {
            e.pinned = true;
        }
        Ok(a)
    }

    /// `FindAtom`: the atom of `arg`, without a reference.
    pub fn find(&self, arg: Arg) -> Result<u16> {
        let t = match arg {
            Arg::Atom(a) => return if atom::is_integer(a) { Ok(a) } else { Err(INVALID_PARAMETER) },
            Arg::Text(t) => t,
        };
        match atom::classify(t) {
            Name::Integer(a) => Ok(a),
            Name::BadInteger => Err(INVALID_PARAMETER),
            Name::String([]) => Err(INVALID_NAME),
            Name::String(t) if t.len() > atom::MAX_NAME => Err(INVALID_PARAMETER),
            Name::String(t) => self.find_string(t).ok_or(FILE_NOT_FOUND),
        }
    }

    /// `DeleteAtom`: one reference less; an integer atom is left alone.
    pub fn delete(&mut self, a: u16) -> Result<()> {
        if a < atom::FIRST_STRING {
            return Ok(());
        }
        let i = (a - atom::FIRST_STRING) as usize;
        let e = self.slots.get_mut(i).and_then(Option::as_mut).ok_or(INVALID_HANDLE)?;
        if !e.pinned {
            e.refs -= 1;
            if e.refs == 0 {
                self.slots[i] = None;
            }
        }
        Ok(())
    }

    /// The name of string atom `a`.
    pub fn name(&self, a: u16) -> Option<&[u16]> {
        let i = a.checked_sub(atom::FIRST_STRING)? as usize;
        self.slots.get(i)?.as_ref().map(|e| e.name.as_slice())
    }

    /// The references of string atom `a`, and whether it is pinned.
    pub fn count(&self, a: u16) -> Option<(u32, bool)> {
        let i = a.checked_sub(atom::FIRST_STRING)? as usize;
        self.slots.get(i)?.as_ref().map(|e| (e.refs, e.pinned))
    }

    /// The string atoms, in order.
    pub fn list(&self) -> Vec<u16> {
        let used = self.slots.iter().enumerate().filter(|(_, s)| s.is_some());
        used.map(|(i, _)| atom::FIRST_STRING + i as u16).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn strings_are_counted_and_keep_their_first_case() {
        let mut t = Atoms::default();
        let a = t.add(Arg::Text(&w("MfcAtom"))).unwrap();
        assert_eq!(a, 0xC000);
        assert_eq!(t.add(Arg::Text(&w("MFCATOM"))), Ok(a), "case aside, the same atom");
        assert_eq!(t.name(a), Some(&w("MfcAtom")[..]), "the first case is kept");
        assert_eq!(t.find(Arg::Text(&w("mfcatom"))), Ok(a));
        assert_eq!(t.find(Arg::Atom(a)), Err(INVALID_PARAMETER), "MAKEINTATOM takes integer atoms only");
        // Two references: the first delete keeps the name.
        assert_eq!(t.delete(a), Ok(()));
        assert_eq!(t.find(Arg::Text(&w("MfcAtom"))), Ok(a));
        assert_eq!(t.delete(a), Ok(()));
        assert_eq!(t.find(Arg::Text(&w("MfcAtom"))), Err(FILE_NOT_FOUND));
        assert_eq!(t.name(a), None);
        assert_eq!(t.delete(a), Err(INVALID_HANDLE), "a stale atom");
        // The number is given out again.
        assert_eq!(t.add(Arg::Text(&w("Other"))), Ok(a));
    }

    #[test]
    fn integer_atoms_need_no_table() {
        let mut t = Atoms::default();
        assert_eq!(t.add(Arg::Text(&w("#1234"))), Ok(1234));
        assert_eq!(t.add(Arg::Atom(0x10)), Ok(0x10));
        assert_eq!(t.add(Arg::Atom(0)), Err(INVALID_PARAMETER));
        assert_eq!(t.add(Arg::Atom(0xC000)), Err(INVALID_PARAMETER));
        assert_eq!(t.add(Arg::Text(&w("#0"))), Err(INVALID_PARAMETER));
        assert_eq!(t.add(Arg::Text(&w("#49152"))), Err(INVALID_PARAMETER));
        assert_eq!(t.find(Arg::Text(&w("#1234"))), Ok(1234));
        assert_eq!(t.find(Arg::Atom(0xBFFF)), Ok(0xBFFF));
        assert_eq!(t.delete(1234), Ok(()));
        assert_eq!(t.name(1234), None, "the caller names integer atoms");
        assert!(t.slots.is_empty());
    }

    #[test]
    fn bad_names_are_refused() {
        let mut t = Atoms::default();
        assert_eq!(t.add(Arg::Text(&[])), Err(INVALID_NAME));
        assert_eq!(t.find(Arg::Text(&[])), Err(INVALID_NAME));
        let long = vec![u16::from(b'x'); 256];
        assert_eq!(t.add(Arg::Text(&long)), Err(INVALID_PARAMETER));
        assert_eq!(t.find(Arg::Text(&long)), Err(INVALID_PARAMETER));
        assert!(t.add(Arg::Text(&long[..255])).is_ok(), "255 characters are allowed");
        assert_eq!(t.delete(0xFFFF), Err(INVALID_HANDLE));
        assert_eq!(t.name(0xFFFF), None);
    }

    #[test]
    fn pinned_atoms_stay() {
        let mut t = Atoms::default();
        let a = t.add_pinned(Arg::Text(&w("Name"))).unwrap();
        assert_eq!(t.add(Arg::Text(&w("name"))), Ok(a));
        assert_eq!(t.delete(a), Ok(()));
        assert_eq!(t.delete(a), Ok(()));
        assert_eq!(t.delete(a), Ok(()));
        assert_eq!(t.find(Arg::Text(&w("NAME"))), Ok(a));
        assert_eq!(t.count(a), Some((2, true)));
        let b = t.add(Arg::Text(&w("other"))).unwrap();
        assert_eq!((t.count(b), t.list()), (Some((1, false)), vec![a, b]));
        assert_eq!((t.count(0x1234), t.count(0xFFFF)), (None, None));
    }

    #[test]
    fn a_full_table_is_out_of_memory() {
        let mut t = Atoms::default();
        assert_eq!(t.add(Arg::Text(&w("a0"))), Ok(0xC000));
        let filler = Entry { name: w("x"), refs: 1, pinned: false };
        t.slots.resize(CAPACITY, Some(filler));
        assert_eq!(t.add(Arg::Text(&w("one more"))), Err(NOT_ENOUGH_MEMORY));
        assert_eq!(t.add(Arg::Text(&w("A0"))), Ok(0xC000), "an existing name still counts");
        assert_eq!(t.delete(0xC005), Ok(()));
        assert_eq!(t.add(Arg::Text(&w("one more"))), Ok(0xC005), "a freed slot is used");
    }
}
