//! ANSI prefix tables (`PfxInsertPrefix`, `PfxFindPrefix`, ...): path
//! names, looked up by the longest one that a full name starts with at a
//! component boundary (D1275).
//!
//! The table chains one splay tree for each number of components, the
//! highest number first. The links are in the entries, which the caller
//! owns; an entry in a chain is the root of its tree.

use core::cmp::Ordering;

use crate::field;
use crate::mem::{At, Memory};
use crate::splay::{self, SplayLinks};

/// `PREFIX_TABLE`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct PrefixTable<P> {
    pub node_type_code: u16,
    pub name_length: u16,
    pub next_prefix_tree: P,
}

/// `PREFIX_TABLE_ENTRY`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct PrefixTableEntry<P> {
    pub node_type_code: u16,
    pub name_length: u16,
    pub next_prefix_tree: P,
    pub links: SplayLinks<P>,
    pub prefix: P,
}

/// `STRING`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct AnsiString<P> {
    pub length: u16,
    pub maximum_length: u16,
    pub buffer: P,
}

const _: () = assert!(size_of::<PrefixTable<u64>>() == 16 && size_of::<PrefixTable<u32>>() == 8);
const _: () = assert!(size_of::<PrefixTableEntry<u64>>() == 48 && size_of::<PrefixTableEntry<u32>>() == 24);

const TABLE: u16 = 0x0200;
/// An entry that is its tree's root, and one that is not.
const ROOT: u16 = 0x0201;
const CHILD: u16 = 0x0202;

type Entry<M> = PrefixTableEntry<<M as Memory>::Ptr>;

/// A name in the process.
#[derive(Clone, Copy)]
struct Name {
    at: At<u8>,
    len: u64,
}

impl Name {
    /// The `STRING` at `string`.
    fn load<M: Memory>(m: &M, string: u64) -> Name {
        type S<M> = AnsiString<<M as Memory>::Ptr>;
        let len = m.get(field!(string, S<M>, length));
        Name { at: At::new(m.ptr(field!(string, S<M>, buffer))), len: len.into() }
    }

    fn separator<M: Memory>(self, m: &M, i: u64) -> bool {
        m.get(self.at.add(i)) == b'\\'
    }

    /// One more than the backslashes in front of the last character:
    /// 1 for `\`, 2 for `\a`, 3 for `\a\b`.
    fn components<M: Memory>(self, m: &M) -> u16 {
        1 + (1..self.len).filter(|&i| self.separator(m, i - 1)).count() as u16
    }

    /// What a prefix with `n` components, fewer than this name has, must
    /// be: `\` itself, or everything in front of a backslash.
    fn head<M: Memory>(self, m: &M, n: u16) -> Name {
        let mut cuts = (0..self.len).filter(|&i| self.separator(m, i));
        let len = cuts.nth(usize::from(n) - 1).unwrap_or(self.len);
        Name { at: self.at, len: len.max(1).min(self.len) }
    }

    fn compare<M: Memory>(self, m: &M, other: Name) -> Ordering {
        let bytes = |n: Name| (0..n.len).map(move |i| n.at.add(i));
        bytes(self).map(|at| m.get(at)).cmp(bytes(other).map(|at| m.get(at)))
    }
}

fn next_at<M: Memory>(tree: u64) -> At<M::Ptr> {
    // The same offset in the table and an entry.
    field!(tree, Entry<M>, next_prefix_tree)
}

fn links_of<M: Memory>(entry: u64) -> u64 {
    field!(entry, Entry<M>, links).addr()
}

fn entry_of<M: Memory>(links: u64) -> u64 {
    links - core::mem::offset_of!(Entry<M>, links) as u64
}

fn name_of<M: Memory>(m: &M, entry: u64) -> Name {
    Name::load(m, m.ptr(field!(entry, Entry<M>, prefix)))
}

/// `PfxInitialize`.
pub fn init<M: Memory>(m: &mut M, table: u64) {
    m.set(field!(table, Entry<M>, node_type_code), TABLE);
    m.set(field!(table, Entry<M>, name_length), 0);
    m.set_ptr(next_at::<M>(table), table);
}

/// The first tree of names of at most `components`, or the table, and what
/// is before it in the chain.
fn tree<M: Memory>(m: &M, table: u64, components: u16) -> (u64, u64) {
    let mut before = table;
    loop {
        let at = m.ptr(next_at::<M>(before));
        if at == table || m.get(field!(at, Entry<M>, name_length)) <= components {
            return (before, at);
        }
        before = at;
    }
}

/// The entry named `name` in the tree of `root`, or the one it belongs
/// below.
fn search<M: Memory>(m: &M, root: u64, name: Name) -> (u64, Ordering) {
    let mut links = links_of::<M>(root);
    loop {
        let entry = entry_of::<M>(links);
        let order = name.compare(m, name_of(m, entry));
        let next = match order {
            Ordering::Equal => 0,
            _ => splay::child(m, links, order == Ordering::Greater),
        };
        if next == 0 {
            return (entry, order);
        }
        links = next;
    }
}

/// Put the tree whose root is `new` in the chain behind `before`, in place
/// of the tree of `old`; `next` follows it.
fn set_tree<M: Memory>(m: &mut M, before: u64, old: u64, new: u64, next: u64) {
    if old != new {
        m.set(field!(old, Entry<M>, node_type_code), CHILD);
        m.set_ptr(next_at::<M>(old), 0);
    }
    m.set(field!(new, Entry<M>, node_type_code), ROOT);
    m.set_ptr(next_at::<M>(new), next);
    m.set_ptr(next_at::<M>(before), new);
}

/// `PfxInsertPrefix`: put the name in the `STRING` at `prefix` into the
/// table with the caller's `entry`; false when it is there already.
pub fn insert<M: Memory>(m: &mut M, table: u64, prefix: u64, entry: u64) -> bool {
    let name = Name::load(m, prefix);
    let components = name.components(m);
    let (before, root) = tree(m, table, components);
    let new_tree = root == table || m.get(field!(root, Entry<M>, name_length)) != components;
    let (parent, order) = if new_tree { (0, Ordering::Less) } else { search(m, root, name) };
    if order == Ordering::Equal {
        return false;
    }
    m.set(field!(entry, Entry<M>, name_length), components);
    m.set_ptr(field!(entry, Entry<M>, prefix), prefix);
    let links = links_of::<M>(entry);
    splay::init(m, links);
    if new_tree {
        set_tree(m, before, entry, entry, root);
        return true;
    }
    let next = m.ptr(next_at::<M>(root));
    splay::attach(m, links_of::<M>(parent), order == Ordering::Greater, links);
    splay::splay(m, links);
    set_tree(m, before, root, entry, next);
    true
}

/// `PfxRemovePrefix`: take `entry` out. One that is in no table is left
/// alone.
pub fn remove<M: Memory>(m: &mut M, table: u64, entry: u64) {
    let code = m.get(field!(entry, Entry<M>, node_type_code));
    if code != ROOT && code != CHILD {
        return;
    }
    let (before, root) = tree(m, table, m.get(field!(entry, Entry<M>, name_length)));
    if root == table {
        return;
    }
    let next = m.ptr(next_at::<M>(root));
    match splay::delete(m, links_of::<M>(entry)) {
        0 => m.set_ptr(next_at::<M>(before), next),
        top => set_tree(m, before, root, entry_of::<M>(top), next),
    }
    m.set(field!(entry, Entry<M>, node_type_code), 0);
}

/// `PfxFindPrefix`: the entry with the longest name that the `STRING` at
/// `full` is, or starts with in front of a backslash; 0 without one.
pub fn find<M: Memory>(m: &M, table: u64, full: u64) -> u64 {
    let name = Name::load(m, full);
    let components = name.components(m);
    let mut at = tree(m, table, components).1;
    while at != table {
        let n = m.get(field!(at, Entry<M>, name_length));
        // The whole name first: `\a\` has as many components as `\a`.
        for name in [(n == components).then_some(name), Some(name.head(m, n))].into_iter().flatten() {
            if let (entry, Ordering::Equal) = search(m, at, name) {
                return entry;
            }
        }
        at = m.ptr(next_at::<M>(at));
    }
    0
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::string::{String, ToString};
    use std::vec::Vec;

    use super::*;
    use crate::mem::Word;
    use crate::mem::testing::{Fake, Lcg};

    fn string<P: Word>(m: &mut Fake<P>, s: &str) -> u64 {
        let text = m.alloc(s.len() as u64);
        for (i, b) in s.bytes().enumerate() {
            m.set(At::new(text).add(i as u64), b);
        }
        let at = m.alloc(size_of::<AnsiString<P>>() as u64);
        m.set(field!(at, AnsiString<P>, length), s.len() as u16);
        m.set_ptr(field!(at, AnsiString<P>, buffer), text);
        at
    }

    fn setup<P: Word>() -> (Fake<P>, u64) {
        let mut m = Fake::<P>::default();
        let table = m.alloc(16);
        init(&mut m, table);
        (m, table)
    }

    fn add<P: Word>(m: &mut Fake<P>, table: u64, s: &str) -> Option<u64> {
        let name = string(m, s);
        let entry = m.alloc(size_of::<PrefixTableEntry<P>>() as u64);
        insert(m, table, name, entry).then_some(entry)
    }

    #[test]
    fn the_longest_prefix_wins_at_component_boundaries() {
        let (mut m, table) = setup::<u64>();
        let probe = |m: &mut Fake<u64>, s: &str| {
            let s = string(m, s);
            find(m, table, s)
        };
        assert_eq!(probe(&mut m, "\\a"), 0);
        let ab = add(&mut m, table, "\\a\\b").unwrap();
        let a = add(&mut m, table, "\\a").unwrap();
        let cd = add(&mut m, table, "\\c\\d").unwrap();
        assert_eq!(add(&mut m, table, "\\a"), None);
        for (name, want) in [
            ("\\a\\b\\c", ab),
            ("\\a\\b", ab),
            ("\\a\\bc", a),
            ("\\a\\c", a),
            ("\\a", a),
            ("\\a\\", a),
            ("\\ab", 0),
            ("\\A", 0),
            ("\\c", 0),
            ("\\c\\d\\e\\f", cd),
            ("\\", 0),
            ("x", 0),
            ("", 0),
        ] {
            assert_eq!(probe(&mut m, name), want, "{name}");
        }
        // The root is a prefix of every absolute name.
        let root = add(&mut m, table, "\\").unwrap();
        let x = add(&mut m, table, "x").unwrap();
        for (name, want) in [("\\", root), ("\\c", root), ("\\ab\\c", root), ("x", x), ("x\\y", x), ("xy", 0)] {
            assert_eq!(probe(&mut m, name), want, "{name}");
        }
        remove(&mut m, table, a);
        assert_eq!(probe(&mut m, "\\a\\c"), root);
        remove(&mut m, table, a);
        remove(&mut m, table, ab);
        assert_eq!(probe(&mut m, "\\a\\b"), root);
        assert_eq!(probe(&mut m, "\\c\\d"), cd);
    }

    /// Everything a name may be found by, longest first.
    fn slow(names: &[(String, u64)], full: &str) -> u64 {
        let hit = |p: &str| {
            full == p
                || (p == "\\" && full.starts_with('\\'))
                || full.strip_prefix(p).is_some_and(|r| r.starts_with('\\'))
        };
        let found = names.iter().filter(|(n, _)| hit(n)).max_by_key(|(n, _)| n.len());
        found.map_or(0, |f| f.1)
    }

    fn run<P: Word>() {
        let (mut m, table) = setup::<P>();
        let mut r = Lcg(9);
        let mut names: Vec<(String, u64)> = Vec::new();
        for _ in 0..500 {
            let mut s = String::new();
            for _ in 0..=r.below(3) {
                s.push('\\');
                s.push_str(["a", "b", "ab"][r.below(3) as usize]);
            }
            match r.below(3) {
                0 => match (add(&mut m, table, &s), names.iter().any(|n| n.0 == s)) {
                    (Some(entry), false) => names.push((s.to_string(), entry)),
                    (new, there) => assert_eq!((new, there), (None, true)),
                },
                1 if !names.is_empty() => {
                    let (_, entry) = names.swap_remove(r.below(names.len() as u32) as usize);
                    remove(&mut m, table, entry);
                }
                _ => {
                    let full = string(&mut m, &s);
                    assert_eq!(find(&m, table, full), slow(&names, &s), "{s}");
                }
            }
        }
    }

    #[test]
    fn random_tables_agree_with_a_list() {
        run::<u32>();
        run::<u64>();
    }
}
