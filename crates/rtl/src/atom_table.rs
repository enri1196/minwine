//! Private atom tables (`RtlCreateAtomTable`, ...), in the naming rules of
//! [`crate::atom`] (D1275). The layout is ours, but for the signature
//! `Atom` in front.
//!
//! An integer atom (1 to 0xBFFF) is in no table: every operation answers it
//! as an atom that is pinned and has one reference.

use nt_types::status::NtStatus;

use crate::atom::{FIRST_STRING, INTEGER_NAME_UNITS, MAX_NAME, integer_name, is_integer};
use crate::case::upcase;
use crate::field;
use crate::mem::{At, Heap, Memory, Word};

/// A table; its bucket heads follow.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct AtomTable<P> {
    /// `Atom`.
    pub signature: u32,
    pub buckets: u32,
    /// The SRW lock the caller holds.
    pub lock: P,
    /// The atoms by number, `capacity` pointers.
    pub atoms: P,
    pub capacity: u32,
}

/// An atom; its name follows, without a NUL.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
struct Atom<P> {
    next: P,
    references: u32,
    number: u16,
    /// [`PINNED`].
    flags: u8,
    length: u8,
}

const SIGNATURE: u32 = u32::from_le_bytes(*b"Atom");
/// `RTL_ATOM_TABLE_DEFAULT_NUMBER_OF_BUCKETS`.
const DEFAULT_BUCKETS: u32 = 37;
/// `RTL_ATOM_PINNED`.
const PINNED: u8 = 1;
/// The atoms 0xC000 to 0xFFFF.
const MOST: u32 = 0x4000;

type Table<M> = AtomTable<<M as Memory>::Ptr>;
type Entry<M> = Atom<<M as Memory>::Ptr>;
type Result<T> = core::result::Result<T, NtStatus>;

/// A name argument.
#[derive(Clone, Copy, Debug)]
enum Name {
    Integer(u16),
    /// `#` and a number that is no atom.
    BadInteger,
    Text {
        at: At<u16>,
        len: u32,
    },
}

/// What `name` stands for: an atom below 0x10000, or a string's address.
/// The number of an integer atom is not limited in digits.
fn classify<M: Memory>(m: &M, name: u64) -> Result<Name> {
    if name < 0x10000 {
        return match name as u16 {
            0 => Ok(Name::BadInteger),
            n if is_integer(n) => Ok(Name::Integer(n)),
            // Not an address either.
            _ => Err(NtStatus::ACCESS_VIOLATION),
        };
    }
    let at = At::<u16>::new(name);
    let mut len = 0u32;
    let mut value = (m.get(at) == u16::from(b'#')).then_some(0u32);
    loop {
        let c = m.get(at.add(len.into()));
        if c == 0 {
            break;
        }
        if len > 0 {
            value = value.filter(|_| (0x30..=0x39).contains(&c));
            value = value.map(|v| v.saturating_mul(10).saturating_add(u32::from(c - 0x30)));
        }
        len += 1;
    }
    Ok(match value {
        Some(v) if len > 1 => u16::try_from(v).ok().filter(|&v| is_integer(v)).map_or(Name::BadInteger, Name::Integer),
        _ => Name::Text { at, len },
    })
}

/// `RtlGetIntegerAtom`: 0xC000 for a number that is no atom, `None` for
/// any other string.
pub fn integer_atom<M: Memory>(m: &M, name: u64) -> Option<u16> {
    match classify(m, name) {
        Ok(Name::Integer(n)) => Some(n),
        Ok(Name::BadInteger) => Some(FIRST_STRING),
        _ => None,
    }
}

/// `RtlCreateAtomTable`: 0 without memory.
pub fn create<M: Heap>(m: &mut M, buckets: u32) -> u64 {
    let buckets = if buckets <= 1 { DEFAULT_BUCKETS } else { buckets };
    let table = m.allocate(size_of::<Table<M>>() as u64 + u64::from(buckets) * M::Ptr::BYTES);
    if table != 0 {
        m.set(field!(table, Table<M>, buckets), buckets);
        m.set(field!(table, Table<M>, signature), SIGNATURE);
    }
    table
}

/// Is `table` an atom table?
pub fn is_table<M: Memory>(m: &M, table: u64) -> bool {
    table != 0 && m.get(field!(table, Table<M>, signature)) == SIGNATURE
}

/// The SRW lock of `table`.
pub fn lock<M: Memory>(table: u64) -> u64 {
    field!(table, Table<M>, lock).addr()
}

/// The unit `i` of an atom's name.
fn unit<M: Memory>(atom: u64, i: u32) -> At<u16> {
    At::new(atom + size_of::<Entry<M>>() as u64).add(i.into())
}

/// The pointer to the first atom in the chain of the name.
fn chain<M: Memory>(m: &M, table: u64, at: At<u16>, len: u32) -> At<M::Ptr> {
    let hash = (0..len).fold(0u32, |h, i| h.wrapping_mul(31).wrapping_add(upcase(m.get(at.add(i.into()))).into()));
    let bucket = hash % m.get(field!(table, Table<M>, buckets));
    At::new(table + size_of::<Table<M>>() as u64).add(bucket.into())
}

/// The atom named by the string, case aside.
fn find<M: Memory>(m: &M, table: u64, at: At<u16>, len: u32) -> Option<u64> {
    let mut atom = m.ptr(chain(m, table, at, len));
    while atom != 0 {
        let same = u32::from(m.get(field!(atom, Entry<M>, length))) == len
            && (0..len).all(|i| upcase(m.get(unit::<M>(atom, i))) == upcase(m.get(at.add(i.into()))));
        if same {
            return Some(atom);
        }
        atom = m.ptr(field!(atom, Entry<M>, next));
    }
    None
}

/// The pointer to string atom `n` in the table's array, and its value.
fn numbered<M: Memory>(m: &M, table: u64, n: u16) -> Option<(At<M::Ptr>, u64)> {
    let i = u32::from(n.checked_sub(FIRST_STRING)?);
    if i >= m.get(field!(table, Table<M>, capacity)) {
        return None;
    }
    let at = At::new(m.ptr(field!(table, Table<M>, atoms))).add(i.into());
    match m.ptr(at) {
        0 => None,
        atom => Some((at, atom)),
    }
}

/// The lowest number without an atom, with room in the array.
fn free_number<M: Heap>(m: &mut M, table: u64) -> Option<u32> {
    let (atoms_at, capacity_at) = (field!(table, Table<M>, atoms), field!(table, Table<M>, capacity));
    let (atoms, capacity) = (m.ptr(atoms_at), m.get(capacity_at));
    if let Some(i) = (0..capacity).find(|&i| m.ptr(At::new(atoms).add(i.into())) == 0) {
        return Some(i);
    }
    if capacity == MOST {
        return None;
    }
    let more = (2 * capacity).max(64);
    let new = m.allocate(u64::from(more) * M::Ptr::BYTES);
    if new == 0 {
        return None;
    }
    m.copy(new, atoms, u64::from(capacity) * M::Ptr::BYTES);
    m.free(atoms);
    m.set_ptr(atoms_at, new);
    m.set(capacity_at, more);
    Some(capacity)
}

/// The string a name must be for [`add`] and [`lookup`]. One too long is none
/// to [`lookup`] (run r1).
fn string(name: Name) -> Result<core::result::Result<u16, (At<u16>, u32)>> {
    match name {
        Name::Integer(n) => Ok(Ok(n)),
        Name::BadInteger => Err(NtStatus::INVALID_PARAMETER),
        Name::Text { len: 0, .. } => Err(NtStatus::OBJECT_NAME_INVALID),
        Name::Text { len, .. } if len as usize > MAX_NAME => Err(NtStatus::INVALID_PARAMETER),
        Name::Text { at, len } => Ok(Err((at, len))),
    }
}

/// The value `*Atom` gets with a failure: 0 for a number that is no atom,
/// otherwise it stays.
fn on_failure(name: Name, status: NtStatus) -> (NtStatus, Option<u16>) {
    (status, matches!(name, Name::BadInteger).then_some(0))
}

/// `RtlAddAtomToAtomTable`: the status, and what `*Atom` gets.
pub fn add<M: Heap>(m: &mut M, table: u64, name: u64) -> (NtStatus, Option<u16>) {
    let name = match classify(m, name) {
        Ok(name) => name,
        Err(status) => return (status, None),
    };
    match add_name(m, table, name) {
        Ok(n) => (NtStatus::SUCCESS, Some(n)),
        Err(status) => on_failure(name, status),
    }
}

fn add_name<M: Heap>(m: &mut M, table: u64, name: Name) -> Result<u16> {
    let (at, len) = match string(name)? {
        Ok(integer) => return Ok(integer),
        Err(text) => text,
    };
    if let Some(atom) = find(m, table, at, len) {
        let references = field!(atom, Entry<M>, references);
        m.set(references, m.get(references).saturating_add(1));
        return Ok(m.get(field!(atom, Entry<M>, number)));
    }
    let i = free_number(m, table).ok_or(NtStatus::NO_MEMORY)?;
    let atom = m.allocate(size_of::<Entry<M>>() as u64 + 2 * u64::from(len));
    if atom == 0 {
        return Err(NtStatus::NO_MEMORY);
    }
    let first = chain(m, table, at, len);
    let next = m.ptr(first);
    m.set_ptr(field!(atom, Entry<M>, next), next);
    m.set(field!(atom, Entry<M>, references), 1);
    m.set(field!(atom, Entry<M>, number), FIRST_STRING + i as u16);
    m.set(field!(atom, Entry<M>, length), len as u8);
    m.copy(unit::<M>(atom, 0).addr(), at.addr(), 2 * u64::from(len));
    m.set_ptr(first, atom);
    let atoms = m.ptr(field!(table, Table<M>, atoms));
    m.set_ptr(At::new(atoms).add(i.into()), atom);
    Ok(FIRST_STRING + i as u16)
}

/// `RtlLookupAtomInAtomTable`: as [`add`].
pub fn lookup<M: Memory>(m: &M, table: u64, name: u64) -> (NtStatus, Option<u16>) {
    let name = match classify(m, name) {
        Ok(name) => name,
        Err(status) => return (status, None),
    };
    match string(name) {
        Ok(Ok(integer)) => (NtStatus::SUCCESS, Some(integer)),
        Err(NtStatus::INVALID_PARAMETER) if matches!(name, Name::Text { .. }) => {
            (NtStatus::OBJECT_NAME_NOT_FOUND, None)
        }
        Ok(Err((at, len))) => match find(m, table, at, len) {
            Some(atom) => (NtStatus::SUCCESS, Some(m.get(field!(atom, Entry<M>, number)))),
            None => (NtStatus::OBJECT_NAME_NOT_FOUND, None),
        },
        Err(status) => on_failure(name, status),
    }
}

/// Free string atom `n`.
fn drop_atom<M: Heap>(m: &mut M, table: u64, n: u16) {
    let Some((slot, atom)) = numbered(m, table, n) else {
        return;
    };
    let len = m.get(field!(atom, Entry<M>, length));
    let mut link = chain(m, table, unit::<M>(atom, 0), len.into());
    while m.ptr(link) != atom {
        link = field!(m.ptr(link), Entry<M>, next);
    }
    let next = m.ptr(field!(atom, Entry<M>, next));
    m.set_ptr(link, next);
    m.set_ptr(slot, 0);
    m.free(atom);
}

/// `RtlDeleteAtomFromAtomTable`: one reference less. A pinned atom keeps
/// its, and the status says so.
pub fn delete<M: Heap>(m: &mut M, table: u64, n: u16) -> NtStatus {
    if is_integer(n) {
        return NtStatus::SUCCESS;
    }
    let Some((_, atom)) = numbered(m, table, n) else {
        return NtStatus::INVALID_HANDLE;
    };
    if m.get(field!(atom, Entry<M>, flags)) & PINNED != 0 {
        return NtStatus::WAS_LOCKED;
    }
    let references = field!(atom, Entry<M>, references);
    match m.get(references) {
        0 | 1 => drop_atom(m, table, n),
        r => m.set(references, r - 1),
    }
    NtStatus::SUCCESS
}

/// `RtlPinAtomInAtomTable`.
pub fn pin<M: Memory>(m: &mut M, table: u64, n: u16) -> NtStatus {
    if is_integer(n) {
        return NtStatus::SUCCESS;
    }
    let Some((_, atom)) = numbered(m, table, n) else {
        return NtStatus::INVALID_HANDLE;
    };
    m.set(field!(atom, Entry<M>, flags), PINNED);
    NtStatus::SUCCESS
}

/// `RtlEmptyAtomTable`: free the atoms, the pinned ones too if `pinned`.
pub fn empty<M: Heap>(m: &mut M, table: u64, pinned: bool) {
    for i in 0..m.get(field!(table, Table<M>, capacity)) {
        let n = FIRST_STRING + i as u16;
        if let Some((_, atom)) = numbered(m, table, n)
            && (pinned || m.get(field!(atom, Entry<M>, flags)) & PINNED == 0)
        {
            drop_atom(m, table, n);
        }
    }
}

/// `RtlDestroyAtomTable`.
pub fn destroy<M: Heap>(m: &mut M, table: u64) {
    empty(m, table, true);
    let atoms = m.ptr(field!(table, Table<M>, atoms));
    m.free(atoms);
    m.set(field!(table, Table<M>, signature), 0);
    m.free(table);
}

/// The pointers of `RtlQueryAtomInAtomTable`, each 0 for NULL.
#[derive(Clone, Copy, Debug, Default)]
pub struct Query {
    pub usage: u64,
    pub flags: u64,
    pub name: u64,
    pub name_length: u64,
}

/// `RtlQueryAtomInAtomTable`. The name is cut to the buffer, whose size in
/// bytes counts its NUL; the length written does not. With no room for a
/// character and its NUL the length is the whole name's, or stays if there
/// is room for a NUL (run r1).
pub fn query<M: Memory>(m: &mut M, table: u64, n: u16, q: Query) -> NtStatus {
    let mut own = [0; INTEGER_NAME_UNITS];
    let (references, flags, len, atom) = if is_integer(n) {
        (1, PINNED, integer_name(n, &mut own) as u32, 0)
    } else if n == 0 {
        return NtStatus::INVALID_PARAMETER;
    } else if let Some((_, atom)) = numbered(m, table, n) {
        let len = m.get(field!(atom, Entry<M>, length));
        (m.get(field!(atom, Entry<M>, references)), m.get(field!(atom, Entry<M>, flags)), len.into(), atom)
    } else {
        return NtStatus::INVALID_HANDLE;
    };
    if q.usage != 0 {
        m.set(At::new(q.usage), references);
    }
    if q.flags != 0 {
        m.set(At::new(q.flags), u32::from(flags));
    }
    if q.name == 0 || q.name_length == 0 {
        return NtStatus::SUCCESS;
    }
    let length = At::<u32>::new(q.name_length);
    let Some(room) = (m.get(length) / 2).checked_sub(1) else {
        m.set(length, 2 * len);
        return NtStatus::BUFFER_TOO_SMALL;
    };
    if room == 0 {
        return NtStatus::BUFFER_TOO_SMALL;
    }
    let to = At::<u16>::new(q.name);
    let len = len.min(room);
    for i in 0..len {
        let c = if atom == 0 { own[i as usize] } else { m.get(unit::<M>(atom, i)) };
        m.set(to.add(i.into()), c);
    }
    m.set(to.add(len.into()), 0);
    m.set(length, 2 * len);
    NtStatus::SUCCESS
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::string::String;
    use std::vec::Vec;

    use super::*;
    use crate::mem::testing::{Fake, Lcg};

    fn string<P: Word>(m: &mut Fake<P>, s: &str) -> u64 {
        let units: Vec<u16> = s.encode_utf16().chain([0]).collect();
        // Fake addresses are above 0x10000, as real ones are.
        let at = m.alloc(2 * units.len() as u64);
        for (i, u) in units.into_iter().enumerate() {
            m.set(At::new(at).add(i as u64), u);
        }
        at
    }

    fn named<P: Word>(m: &mut Fake<P>, table: u64, s: &str) -> (NtStatus, Option<u16>) {
        let s = string(m, s);
        add(m, table, s)
    }

    fn name_of<P: Word>(m: &mut Fake<P>, table: u64, n: u16, room: u32) -> (NtStatus, u32, String) {
        let (name, name_length) = (m.alloc(room.into()), m.alloc(4));
        m.set(At::new(name_length), room);
        let status = query(m, table, n, Query { name, name_length, ..Query::default() });
        let len = m.get(At::<u32>::new(name_length));
        let units: Vec<u16> = match status {
            NtStatus::SUCCESS => (0..=len / 2).map(|i| m.get(At::new(name).add(i.into()))).collect(),
            _ => Vec::new(),
        };
        (status, len, String::from_utf16(&units).unwrap())
    }

    const OK: NtStatus = NtStatus::SUCCESS;

    #[test]
    fn strings_are_counted_and_pinned() {
        let mut m = Fake::<u64>::default();
        let t = create(&mut m, 0);
        assert!(is_table(&m, t) && !is_table(&m, 0));
        assert_eq!(named(&mut m, t, "Oder"), (OK, Some(0xC000)));
        assert_eq!(named(&mut m, t, "oDER"), (OK, Some(0xC000)));
        assert_eq!(named(&mut m, t, "Neisse"), (OK, Some(0xC001)));
        let (usage, flags) = (m.alloc(4), m.alloc(4));
        let q = Query { usage, flags, ..Query::default() };
        assert_eq!(query(&mut m, t, 0xC000, q), OK);
        assert_eq!((m.get(At::<u32>::new(usage)), m.get(At::<u32>::new(flags))), (2, 0));
        assert_eq!(name_of(&mut m, t, 0xC000, 64), (OK, 8, "Oder\0".into()));
        assert_eq!(name_of(&mut m, t, 0xC000, 8), (OK, 6, "Ode\0".into()));
        assert_eq!(name_of(&mut m, t, 0xC000, 0), (NtStatus::BUFFER_TOO_SMALL, 8, "".into()));
        assert_eq!(name_of(&mut m, t, 0xC000, 3), (NtStatus::BUFFER_TOO_SMALL, 3, "".into()));
        assert_eq!(delete(&mut m, t, 0xC000), OK);
        assert_eq!(delete(&mut m, t, 0xC000), OK);
        assert_eq!(delete(&mut m, t, 0xC000), NtStatus::INVALID_HANDLE);
        assert_eq!(pin(&mut m, t, 0xC001), OK);
        assert_eq!(delete(&mut m, t, 0xC001), NtStatus::WAS_LOCKED);
        assert_eq!(named(&mut m, t, "third"), (OK, Some(0xC000)));
        empty(&mut m, t, false);
        let (third, other) = (string(&mut m, "third"), string(&mut m, "NEISSE"));
        assert_eq!(lookup(&m, t, third), (NtStatus::OBJECT_NAME_NOT_FOUND, None));
        assert_eq!(lookup(&m, t, other), (OK, Some(0xC001)));
        empty(&mut m, t, true);
        assert_eq!(lookup(&m, t, other), (NtStatus::OBJECT_NAME_NOT_FOUND, None));
        destroy(&mut m, t);
        assert!(m.blocks.is_empty());
    }

    #[test]
    fn integers_and_bad_names() {
        let mut m = Fake::<u32>::default();
        let t = create(&mut m, 7);
        let invalid = (NtStatus::INVALID_PARAMETER, Some(0));
        assert_eq!(add(&mut m, t, 0), invalid);
        assert_eq!(add(&mut m, t, 0xBFFF), (OK, Some(0xBFFF)));
        assert_eq!(add(&mut m, t, 0xC000), (NtStatus::ACCESS_VIOLATION, None));
        assert_eq!(lookup(&m, t, 806), (OK, Some(806)));
        let zeros = String::from("#") + &"0".repeat(300);
        for (s, want) in [
            ("#8", (OK, Some(8))),
            ("#00806", (OK, Some(806))),
            (&*(zeros.clone() + "35"), (OK, Some(35))),
            ("#49151", (OK, Some(0xBFFF))),
            ("#49152", invalid),
            (&zeros, invalid),
            ("#", (OK, Some(0xC000))),
            ("#64k", (OK, Some(0xC001))),
            ("", (NtStatus::OBJECT_NAME_INVALID, None)),
            (&"x".repeat(256), (NtStatus::INVALID_PARAMETER, None)),
            (&"x".repeat(255), (OK, Some(0xC002))),
        ] {
            assert_eq!(named(&mut m, t, s), want, "{s}");
            let found =
                if s.starts_with("xx") && want.1.is_none() { (NtStatus::OBJECT_NAME_NOT_FOUND, None) } else { want };
            let s = string(&mut m, s);
            assert_eq!(lookup(&m, t, s), found);
        }
        assert_eq!((delete(&mut m, t, 5), pin(&mut m, t, 5)), (OK, OK));
        for n in [0, 0xC003, 0xFFFF] {
            assert_eq!((delete(&mut m, t, n), pin(&mut m, t, n)), (NtStatus::INVALID_HANDLE, NtStatus::INVALID_HANDLE));
        }
        assert_eq!(query(&mut m, t, 0, Query::default()), NtStatus::INVALID_PARAMETER);
        assert_eq!(query(&mut m, t, 0xC003, Query::default()), NtStatus::INVALID_HANDLE);
        assert_eq!(name_of(&mut m, t, 0xBFFF, 64), (OK, 12, "#49151\0".into()));
        let text = ["#2718", "#0", "#", "2718"].map(|s| string(&mut m, s));
        assert_eq!(text.map(|s| integer_atom(&m, s)), [Some(2718), Some(0xC000), None, None]);
        assert_eq!([0, 5, 0xC000].map(|n| integer_atom(&m, n)), [Some(0xC000), Some(5), None]);
    }

    #[test]
    fn a_failed_allocation_changes_nothing() {
        let mut m = Fake::<u64>::default();
        m.fail_after = Some(0);
        assert_eq!(create(&mut m, 0), 0);
        m.fail_after = None;
        let t = create(&mut m, 0);
        for n in 0..2 {
            m.fail_after = Some(n);
            assert_eq!(named(&mut m, t, "a"), (NtStatus::NO_MEMORY, None));
        }
        m.fail_after = None;
        assert_eq!(named(&mut m, t, "a"), (OK, Some(0xC000)));
    }

    #[test]
    fn random_tables_agree_with_a_list() {
        let mut m = Fake::<u32>::default();
        let mut r = Lcg(2);
        let t = create(&mut m, 3);
        let mut live: Vec<(String, u16)> = Vec::new();
        for _ in 0..3000 {
            let s = std::format!("name{}", r.below(300));
            if r.below(3) != 0 {
                let (status, n) = named(&mut m, t, &s);
                assert_eq!(status, OK);
                let n = n.unwrap();
                assert!(live.iter().all(|l| (l.0 == s) == (l.1 == n)));
                live.push((s, n));
            } else if !live.is_empty() {
                let (s, n) = live.swap_remove(r.below(live.len() as u32) as usize);
                assert_eq!(delete(&mut m, t, n), OK);
                let at = string(&mut m, &s);
                let there = live.iter().any(|l| l.0 == s);
                assert_eq!(lookup(&m, t, at).1, there.then_some(n));
            }
        }
        destroy(&mut m, t);
        assert!(m.blocks.is_empty());
    }
}
