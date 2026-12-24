//! Splay links (`RtlSplay`, `RtlDelete`, `RtlRealSuccessor`, ...): the
//! binary tree with `RTL_SPLAY_LINKS` nodes that `ntddk.h` publishes. The
//! root is its own parent (D1165).

use crate::field;
use crate::mem::{At, Memory};

/// `RTL_SPLAY_LINKS`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct SplayLinks<P> {
    pub parent: P,
    pub left_child: P,
    pub right_child: P,
}

const _: () = assert!(size_of::<SplayLinks<u64>>() == 24 && size_of::<SplayLinks<u32>>() == 12);

type Links<M> = SplayLinks<<M as Memory>::Ptr>;

fn parent_at<M: Memory>(n: u64) -> At<M::Ptr> {
    field!(n, Links<M>, parent)
}

fn child_at<M: Memory>(n: u64, right: bool) -> At<M::Ptr> {
    if right { field!(n, Links<M>, right_child) } else { field!(n, Links<M>, left_child) }
}

/// `RtlInitializeSplayLinks`: a tree of its own.
pub fn init<M: Memory>(m: &mut M, n: u64) {
    m.set_ptr(parent_at::<M>(n), n);
    m.set_ptr(child_at::<M>(n, false), 0);
    m.set_ptr(child_at::<M>(n, true), 0);
}

pub fn parent<M: Memory>(m: &M, n: u64) -> u64 {
    m.ptr(parent_at::<M>(n))
}

pub fn child<M: Memory>(m: &M, n: u64, right: bool) -> u64 {
    m.ptr(child_at::<M>(n, right))
}

/// `RtlInsertAsLeftChild`, `RtlInsertAsRightChild`; a child of 0 is none.
pub fn attach<M: Memory>(m: &mut M, parent: u64, right: bool, n: u64) {
    m.set_ptr(child_at::<M>(parent, right), n);
    if n != 0 {
        m.set_ptr(parent_at::<M>(n), parent);
    }
}

/// Is `n` the `right` child of its parent?
fn is_child<M: Memory>(m: &M, n: u64, right: bool) -> bool {
    let p = parent(m, n);
    p != n && child(m, p, right) == n
}

/// The last node down `n`'s `right` children, `n` itself without any.
pub fn edge<M: Memory>(m: &M, mut n: u64, right: bool) -> u64 {
    loop {
        match child(m, n, right) {
            0 => return n,
            next => n = next,
        }
    }
}

/// `RtlSubtreeSuccessor` (`next`) and `RtlSubtreePredecessor`: the
/// neighbour among `n`'s descendants, 0 without one.
pub fn subtree_neighbour<M: Memory>(m: &M, n: u64, next: bool) -> u64 {
    match child(m, n, next) {
        0 => 0,
        c => edge(m, c, !next),
    }
}

/// `RtlRealSuccessor` (`next`) and `RtlRealPredecessor`: the neighbour in
/// the whole tree, 0 at its end.
pub fn neighbour<M: Memory>(m: &M, n: u64, next: bool) -> u64 {
    let below = subtree_neighbour(m, n, next);
    if below != 0 {
        return below;
    }
    let mut n = n;
    while is_child(m, n, next) {
        n = parent(m, n);
    }
    if is_child(m, n, !next) { parent(m, n) } else { 0 }
}

/// Put `new` (0 for nothing) where `old` hangs. Of `old` nothing changes.
fn replace<M: Memory>(m: &mut M, old: u64, new: u64) {
    let p = parent(m, old);
    if p != old {
        let right = child(m, p, true) == old;
        attach(m, p, right, new);
    } else if new != 0 {
        m.set_ptr(parent_at::<M>(new), new);
    }
}

/// Lift `n` over its parent.
fn rotate<M: Memory>(m: &mut M, n: u64) {
    let p = parent(m, n);
    let right = child(m, p, true) == n;
    replace(m, p, n);
    let inner = child(m, n, !right);
    attach(m, p, right, inner);
    attach(m, n, !right, p);
}

/// `RtlSplay`: make `n` the root by zig-zig, zig-zag and zig steps from
/// the bottom up; the new root.
pub fn splay<M: Memory>(m: &mut M, n: u64) -> u64 {
    loop {
        let p = parent(m, n);
        if p == n {
            return n;
        }
        if parent(m, p) != p {
            let same = is_child(m, n, true) == is_child(m, p, true);
            rotate(m, if same { p } else { n });
        }
        rotate(m, n);
    }
}

/// Take `n` out of its tree. The parent of the place that came free (0 for
/// none), and the new root when `n` was it.
fn unlink<M: Memory>(m: &mut M, n: u64) -> (u64, Option<u64>) {
    let root = parent(m, n) == n;
    let (left, right) = (child(m, n, false), child(m, n, true));
    if left == 0 || right == 0 {
        let only = left | right;
        let up = if root { 0 } else { parent(m, n) };
        replace(m, n, only);
        return (up, root.then_some(only));
    }
    // Its predecessor, which has no right child, takes its place.
    let sub = edge(m, left, true);
    let up = match parent(m, sub) {
        p if p == n => sub,
        p => p,
    };
    let below = child(m, sub, false);
    replace(m, sub, below);
    let left = child(m, n, false);
    replace(m, n, sub);
    attach(m, sub, false, left);
    attach(m, sub, true, right);
    (up, root.then_some(sub))
}

/// `RtlDelete`: take `n` out and splay the parent of the place that came
/// free; the new root, 0 for an empty tree.
pub fn delete<M: Memory>(m: &mut M, n: u64) -> u64 {
    match unlink(m, n) {
        (0, root) => root.unwrap_or(0),
        (up, _) => splay(m, up),
    }
}

/// `RtlDeleteNoSplay`: take `n` out of the tree whose root is at `root`.
pub fn delete_no_splay<M: Memory>(m: &mut M, n: u64, root: u64) {
    if let (_, Some(new)) = unlink(m, n) {
        m.set_ptr(At::new(root), new);
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::vec::Vec;

    use super::*;
    use crate::mem::testing::{Fake, Lcg};

    /// The tree 5(2(0(-,1),4(3,-)),7(6,8)).
    fn nine() -> (Fake<u64>, Vec<u64>) {
        let mut m = Fake::<u64>::default();
        let n: Vec<u64> = (0..9).map(|_| m.alloc(24)).collect();
        n.iter().for_each(|&n| init(&mut m, n));
        for (p, right, c) in [
            (5, false, 2),
            (5, true, 7),
            (2, false, 0),
            (2, true, 4),
            (0, true, 1),
            (4, false, 3),
            (7, false, 6),
            (7, true, 8),
        ] {
            attach(&mut m, n[p], right, n[c]);
        }
        (m, n)
    }

    /// The tree as text, `-` for no child, with every parent link checked.
    fn show(m: &Fake<u64>, all: &[u64], root: u64) -> std::string::String {
        fn go(m: &Fake<u64>, all: &[u64], n: u64, up: u64, out: &mut std::string::String) {
            if n == 0 {
                return out.push('-');
            }
            assert_eq!(parent(m, n), up);
            out.push_str(&std::format!("{}", all.iter().position(|&a| a == n).unwrap()));
            let (l, r) = (child(m, n, false), child(m, n, true));
            if l | r != 0 {
                out.push('(');
                go(m, all, l, n, out);
                out.push(',');
                go(m, all, r, n, out);
                out.push(')');
            }
        }
        let mut out = std::string::String::new();
        go(m, all, root, root, &mut out);
        out
    }

    // The shapes below are Wine's too: the golden of `m11_b_p03_trees` has the
    // same tree.
    #[test]
    fn splays_to_the_root() {
        for (i, want) in [
            "0(-,2(1,5(4(3,-),7(6,8))))",
            "1(0,5(2(-,4(3,-)),7(6,8)))",
            "2(0(-,1),5(4(3,-),7(6,8)))",
            "3(2(0(-,1),-),5(4,7(6,8)))",
            "4(2(0(-,1),3),5(-,7(6,8)))",
            "5(2(0(-,1),4(3,-)),7(6,8))",
            "6(5(2(0(-,1),4(3,-)),-),7(-,8))",
            "7(5(2(0(-,1),4(3,-)),6),8)",
            "8(7(5(2(0(-,1),4(3,-)),6),-),-)",
        ]
        .into_iter()
        .enumerate()
        {
            let (mut m, n) = nine();
            let root = splay(&mut m, n[i]);
            assert_eq!(show(&m, &n, root), want);
        }
    }

    #[test]
    fn deletes_with_and_without_a_splay() {
        for (i, plain, splayed) in [
            (0, "5(2(1,4(3,-)),7(6,8))", "2(1,5(4(3,-),7(6,8)))"),
            (1, "5(2(0,4(3,-)),7(6,8))", "0(-,2(-,5(4(3,-),7(6,8))))"),
            (2, "5(1(0,4(3,-)),7(6,8))", "0(-,1(-,5(4(3,-),7(6,8))))"),
            (3, "5(2(0(-,1),4),7(6,8))", "4(2(0(-,1),-),5(-,7(6,8)))"),
            (4, "5(2(0(-,1),3),7(6,8))", "2(0(-,1),5(3,7(6,8)))"),
            (5, "4(2(0(-,1),3),7(6,8))", "2(0(-,1),4(3,7(6,8)))"),
            (6, "5(2(0(-,1),4(3,-)),7(-,8))", "7(5(2(0(-,1),4(3,-)),-),8)"),
            (7, "5(2(0(-,1),4(3,-)),6(-,8))", "6(5(2(0(-,1),4(3,-)),-),8)"),
            (8, "5(2(0(-,1),4(3,-)),7(6,-))", "7(5(2(0(-,1),4(3,-)),6),-)"),
        ] {
            let (mut m, n) = nine();
            let at = m.alloc(8);
            m.set(At::new(at), n[5]);
            delete_no_splay(&mut m, n[i], at);
            let root = m.get(At::new(at));
            assert_eq!(show(&m, &n, root), plain);
            let (mut m, n) = nine();
            let root = delete(&mut m, n[i]);
            assert_eq!(show(&m, &n, root), splayed);
        }
        let mut m = Fake::<u64>::default();
        let (n, at) = (m.alloc(24), m.alloc(8));
        init(&mut m, n);
        assert_eq!(delete(&mut m, n), 0);
        delete_no_splay(&mut m, n, at);
        assert_eq!(m.get(At::<u64>::new(at)), 0);
    }

    #[test]
    fn neighbours_in_the_subtree_and_the_tree() {
        let (m, n) = nine();
        let at = |i: i32| if (0..9).contains(&i) { n[i as usize] } else { 0 };
        for i in 0..9 {
            assert_eq!(neighbour(&m, at(i), true), at(i + 1));
            assert_eq!(neighbour(&m, at(i), false), at(i - 1));
            let (left, right) = ([2, 4, 5, 7].contains(&i), [0, 2, 5, 7].contains(&i));
            assert_eq!(subtree_neighbour(&m, at(i), true), if right { at(i + 1) } else { 0 });
            assert_eq!(subtree_neighbour(&m, at(i), false), if left { at(i - 1) } else { 0 });
        }
    }

    #[test]
    fn random_deletions_keep_the_order() {
        let mut r = Lcg(5);
        let mut m = Fake::<u32>::default();
        let mut live: Vec<u64> = (0..64).map(|_| m.alloc(12)).collect();
        // A degenerate tree, each node its predecessor's right child.
        live.iter().for_each(|&n| init(&mut m, n));
        live.windows(2).for_each(|w| attach(&mut m, w[0], true, w[1]));
        let mut root = live[0];
        while !live.is_empty() {
            splay(&mut m, live[r.below(live.len() as u32) as usize]);
            let gone = live.remove(r.below(live.len() as u32) as usize);
            root = delete(&mut m, gone);
            let mut walk = Vec::new();
            let mut n = if root == 0 { 0 } else { edge(&m, root, false) };
            while n != 0 {
                walk.push(n);
                n = neighbour(&m, n, true);
            }
            assert_eq!(walk, live);
        }
        assert_eq!(root, 0);
    }
}
