//! The folder tree's pure rules (`SHBrowseForFolder`, D1145): which parts
//! of a path lie under a folder, what a folder of the tree is called, and
//! the name a new folder is offered.

use crate::Sink;

const BACKSLASH: u16 = b'\\' as u16;

/// Whether two names of the file system are one, ASCII letters in either
/// case. (A name with other letters matches in its own case, which is how
/// the tree itself spells it.)
pub fn same(a: &[u16], b: &[u16]) -> bool {
    let up = |c: u16| if (0x61..=0x7A).contains(&c) { c - 0x20 } else { c };
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| up(x) == up(y))
}

/// The names from the folder `root` down to `path` (none when they are
/// one); `None` when `path` is not under it. Both are absolute, with `\`.
pub fn below<'a>(root: &[u16], path: &'a [u16]) -> Option<impl Iterator<Item = &'a [u16]>> {
    let bare = root.strip_suffix(&[BACKSLASH]).unwrap_or(root);
    let (head, tail) = path.split_at_checked(bare.len())?;
    if !same(head, bare) || tail.first().is_some_and(|&c| c != BACKSLASH) {
        return None;
    }
    Some(tail.split(|&c| c == BACKSLASH).filter(|n| !n.is_empty()))
}

/// The `n`th name a new folder is offered: "New folder", "New folder (2)".
pub fn new_folder(n: u32, out: &mut impl Sink) {
    let mut put = |s: &str| {
        for c in s.encode_utf16() {
            out.push(c);
        }
    };
    put("New folder");
    if n > 1 {
        put(" (");
        let mut digits = [0u8; 10];
        let (mut at, mut v) = (digits.len(), n);
        while v > 0 {
            at -= 1;
            digits[at] = b'0' + (v % 10) as u8;
            v /= 10;
        }
        put(core::str::from_utf8(&digits[at..]).unwrap_or(""));
        put(")");
    }
}
