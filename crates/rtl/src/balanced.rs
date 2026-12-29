//! AVL and red-black balancing (D1275): `RTL_BALANCED_NODE` trees
//! (`RtlRbInsertNodeEx`, `RtlAvlInsertNodeEx`, ...), and the AVL half that
//! the generic tables of [`crate::avl_table`] share.
//!
//! The caller finds the place of a new node and compares keys; these
//! functions only link nodes and rebalance.

use crate::field;
use crate::mem::{At, Memory, Word};

/// `RTL_BALANCED_NODE`. The low two bits of `parent_value` are the node's
/// colour (1 for red) or its AVL balance.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct BalancedNode<P> {
    pub left: P,
    pub right: P,
    pub parent_value: P,
}

/// `RTL_RB_TREE`. Bit 0 of `min` says that the links are encoded: each link
/// but a NULL one is kept XORed with the address of the structure it is in, the
/// tree or the node (run r1, D1400). A node's colour is not.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RbTree<P> {
    pub root: P,
    pub min: P,
}

const _: () = assert!(size_of::<BalancedNode<u64>>() == 24 && size_of::<BalancedNode<u32>>() == 12);
const _: () = assert!(size_of::<RbTree<u64>>() == 16 && size_of::<RbTree<u32>>() == 8);

/// A tree whose nodes carry a mark: a balance of -1 to 1 or a colour. 0 is
/// no node, and as a parent the place of the root.
pub(crate) trait Tree {
    fn child(&self, n: u64, right: bool) -> u64;
    fn parent(&self, n: u64) -> u64;
    fn mark(&self, n: u64) -> i8;
    fn set_mark(&mut self, n: u64, mark: i8);
    /// Hang `n` below `parent`, or make it the root. `n`'s mark stays.
    fn attach(&mut self, parent: u64, right: bool, n: u64);

    /// Is `n` a right child? The root is not.
    fn is_right(&self, n: u64) -> bool {
        let p = self.parent(n);
        p != 0 && self.child(p, true) == n
    }

    /// Put `new` where `old` hangs.
    fn replace(&mut self, old: u64, new: u64) {
        let (p, right) = (self.parent(old), self.is_right(old));
        self.attach(p, right, new);
    }

    /// Lift `n` over its parent.
    fn rotate(&mut self, n: u64) {
        let (p, right) = (self.parent(n), self.is_right(n));
        self.replace(p, n);
        self.attach(p, right, self.child(n, !right));
        self.attach(n, !right, p);
    }

    /// The last node down `n`'s `right` children.
    fn edge(&self, mut n: u64, right: bool) -> u64 {
        loop {
            match self.child(n, right) {
                0 => return n,
                next => n = next,
            }
        }
    }

    /// The node after `n` in order.
    fn next(&self, mut n: u64) -> u64 {
        match self.child(n, true) {
            0 => {
                while self.is_right(n) {
                    n = self.parent(n);
                }
                self.parent(n)
            }
            c => self.edge(c, false),
        }
    }

    /// Take `n` out. With two children, its neighbour on the side `side`
    /// takes its place and its mark.
    fn unlink(&mut self, n: u64, side: bool) -> Gap {
        let (left, right) = (self.child(n, false), self.child(n, true));
        if left == 0 || right == 0 {
            let gap = Gap { parent: self.parent(n), right: self.is_right(n), below: left | right, mark: self.mark(n) };
            self.replace(n, gap.below);
            return gap;
        }
        let sub = self.edge(self.child(n, side), !side);
        let below = self.child(sub, side);
        let gap = match self.parent(sub) {
            p if p == n => Gap { parent: sub, right: side, below, mark: self.mark(sub) },
            p => Gap { parent: p, right: !side, below, mark: self.mark(sub) },
        };
        self.replace(sub, below);
        self.replace(n, sub);
        for right in [false, true] {
            self.attach(sub, right, self.child(n, right));
        }
        self.set_mark(sub, self.mark(n));
        gap
    }
}

/// The place a node left: below `parent` (0 for the root's place) on the
/// `right` or left, where `below` hangs now. `mark` was the node's there.
pub(crate) struct Gap {
    parent: u64,
    right: bool,
    below: u64,
    mark: i8,
}

/// Rebalance after the leaf `n` was attached with mark 0. Did the tree
/// grow higher?
pub(crate) fn avl_inserted<T: Tree>(t: &mut T, mut n: u64) -> bool {
    loop {
        let p = t.parent(n);
        if p == 0 {
            return true;
        }
        let side = t.is_right(n);
        let d = if side { 1 } else { -1 };
        match t.mark(p) {
            0 => {
                t.set_mark(p, d);
                n = p;
            }
            b if b != d => {
                t.set_mark(p, 0);
                return false;
            }
            _ => {
                level(t, p, n, d);
                return false;
            }
        }
    }
}

/// Rotate at `p`, two levels too high on the side `d` of its child `c`. The
/// subtree gets one level lower unless `c` was in balance.
fn level<T: Tree>(t: &mut T, p: u64, c: u64, d: i8) {
    match t.mark(c) {
        0 => {
            t.rotate(c);
            t.set_mark(c, -d);
            t.set_mark(p, d);
        }
        b if b == d => {
            t.rotate(c);
            t.set_mark(c, 0);
            t.set_mark(p, 0);
        }
        _ => {
            let inner = t.child(c, d < 0);
            t.rotate(inner);
            t.rotate(inner);
            let b = t.mark(inner);
            t.set_mark(p, if b == d { -d } else { 0 });
            t.set_mark(c, if b == -d { d } else { 0 });
            t.set_mark(inner, 0);
        }
    }
}

/// Take `n` out of an AVL tree. Did the tree get lower?
pub(crate) fn avl_remove<T: Tree>(t: &mut T, n: u64) -> bool {
    // The neighbour on the higher side takes the place of a node with two
    // children.
    let side = t.mark(n) >= 0;
    let gap = t.unlink(n, side);
    let (mut p, mut right) = (gap.parent, gap.right);
    while p != 0 {
        let d = if right { 1 } else { -1 };
        let (up, up_right) = (t.parent(p), t.is_right(p));
        match t.mark(p) {
            0 => {
                t.set_mark(p, -d);
                return false;
            }
            b if b == d => t.set_mark(p, 0),
            _ => {
                let c = t.child(p, !right);
                let same = t.mark(c) == 0;
                level(t, p, c, -d);
                if same {
                    return false;
                }
            }
        }
        (p, right) = (up, up_right);
    }
    true
}

const RED: i8 = 1;
const BLACK: i8 = 0;

fn is_red<T: Tree>(t: &T, n: u64) -> bool {
    n != 0 && t.mark(n) == RED
}

/// Rebalance after the leaf `n` was attached.
fn rb_inserted<T: Tree>(t: &mut T, mut n: u64) {
    t.set_mark(n, RED);
    loop {
        let mut p = t.parent(n);
        if p == 0 {
            return t.set_mark(n, BLACK);
        }
        if !is_red(t, p) {
            return;
        }
        // A red node is never the root.
        let (above, side) = (t.parent(p), t.is_right(p));
        let uncle = t.child(above, !side);
        if is_red(t, uncle) {
            t.set_mark(p, BLACK);
            t.set_mark(uncle, BLACK);
            t.set_mark(above, RED);
            n = above;
            continue;
        }
        if t.is_right(n) != side {
            t.rotate(n);
            p = n;
        }
        t.rotate(p);
        t.set_mark(p, BLACK);
        return t.set_mark(above, RED);
    }
}

/// Take `n` out of a red-black tree; its successor takes the place of a
/// node with two children.
fn rb_removed<T: Tree>(t: &mut T, n: u64) {
    let gap = t.unlink(n, true);
    if gap.mark == RED {
        return;
    }
    let (mut n, mut p, mut right) = (gap.below, gap.parent, gap.right);
    // The paths through `n` are one black node short.
    loop {
        if is_red(t, n) {
            return t.set_mark(n, BLACK);
        }
        if p == 0 {
            return;
        }
        let mut s = t.child(p, !right);
        if is_red(t, s) {
            t.set_mark(s, BLACK);
            t.set_mark(p, RED);
            t.rotate(s);
            s = t.child(p, !right);
        }
        let (near, mut far) = (t.child(s, right), t.child(s, !right));
        if !is_red(t, near) && !is_red(t, far) {
            t.set_mark(s, RED);
            (n, p, right) = (p, t.parent(p), t.is_right(p));
            continue;
        }
        if !is_red(t, far) {
            t.rotate(near);
            (s, far) = (near, s);
        }
        t.rotate(s);
        t.set_mark(s, t.mark(p));
        t.set_mark(p, BLACK);
        return t.set_mark(far, BLACK);
    }
}

/// `RTL_BALANCED_NODE`s below the root pointer at `root`, the first word of
/// the tree.
struct Nodes<'a, M: Memory> {
    m: &'a mut M,
    root: At<M::Ptr>,
    /// Are the links XORed with the address of what they are in?
    encoded: bool,
}

/// A link in the structure at `owner`, from its value there or to it.
fn coded(encoded: bool, owner: u64, link: u64) -> u64 {
    if encoded && link != 0 { link ^ owner } else { link }
}

type Node<M> = BalancedNode<<M as Memory>::Ptr>;

impl<M: Memory> Nodes<'_, M> {
    fn child_at(n: u64, right: bool) -> At<M::Ptr> {
        if right { field!(n, Node<M>, right) } else { field!(n, Node<M>, left) }
    }

    /// Hang the new node `n` below `parent`.
    fn add(&mut self, parent: u64, right: bool, n: u64) {
        for side in [false, true] {
            self.m.set_ptr(Self::child_at(n, side), 0);
        }
        self.m.set_ptr(field!(n, Node<M>, parent_value), 0);
        self.attach(parent, right, n);
    }
}

impl<M: Memory> Tree for Nodes<'_, M> {
    fn child(&self, n: u64, right: bool) -> u64 {
        coded(self.encoded, n, self.m.ptr(Self::child_at(n, right)))
    }
    fn parent(&self, n: u64) -> u64 {
        coded(self.encoded, n, self.m.ptr(field!(n, Node<M>, parent_value)) & !3)
    }
    fn mark(&self, n: u64) -> i8 {
        match self.m.ptr(field!(n, Node<M>, parent_value)) & 3 {
            3 => -1,
            b => b as i8,
        }
    }
    fn set_mark(&mut self, n: u64, mark: i8) {
        let at = field!(n, Node<M>, parent_value);
        let v = self.m.ptr(at) & !3 | (mark as u64 & 3);
        self.m.set_ptr(at, v);
    }
    fn attach(&mut self, parent: u64, right: bool, n: u64) {
        let (owner, slot) = match parent {
            0 => (self.root.addr(), self.root),
            p => (p, Self::child_at(p, right)),
        };
        self.m.set_ptr(slot, coded(self.encoded, owner, n));
        if n != 0 {
            let at = field!(n, Node<M>, parent_value);
            let mark = self.m.ptr(at) & 3;
            self.m.set_ptr(at, coded(self.encoded, n, parent) | mark);
        }
    }
}

/// `RtlAvlInsertNodeEx`: hang `n` below `parent` (0 for an empty tree) in
/// the tree whose root pointer is at `root`. Did the tree grow higher?
pub fn avl_insert_node<M: Memory>(m: &mut M, root: u64, parent: u64, right: bool, n: u64) -> bool {
    let mut t = Nodes { m, root: At::new(root), encoded: false };
    t.add(parent, right, n);
    avl_inserted(&mut t, n)
}

/// `RtlAvlRemoveNode`.
pub fn avl_remove_node<M: Memory>(m: &mut M, root: u64, n: u64) {
    avl_remove(&mut Nodes { m, root: At::new(root), encoded: false }, n);
}

/// The first node of the tree at `tree`, and whether its links are encoded.
fn rb_min<M: Memory>(m: &M, tree: u64) -> (u64, bool) {
    let min = m.ptr(field!(tree, RbTree<M::Ptr>, min));
    let encoded = min & 1 != 0;
    (coded(encoded, tree, min & !1), encoded)
}

fn set_rb_min<M: Memory>(m: &mut M, tree: u64, n: u64, encoded: bool) {
    let min = coded(encoded, tree, n) | u64::from(encoded);
    m.set_ptr(field!(tree, RbTree<M::Ptr>, min), min);
}

/// `RtlRbInsertNodeEx`: hang `n` below `parent` (0 for an empty tree).
pub fn rb_insert_node<M: Memory>(m: &mut M, tree: u64, parent: u64, right: bool, n: u64) {
    let (min, encoded) = rb_min(m, tree);
    if parent == 0 || (parent == min && !right) {
        set_rb_min(m, tree, n, encoded);
    }
    let mut t = Nodes { m, root: field!(tree, RbTree<M::Ptr>, root), encoded };
    t.add(parent, right, n);
    rb_inserted(&mut t, n);
}

/// `RtlRbRemoveNode`.
pub fn rb_remove_node<M: Memory>(m: &mut M, tree: u64, n: u64) {
    let (min, encoded) = rb_min(m, tree);
    let mut t = Nodes { m, root: field!(tree, RbTree<M::Ptr>, root), encoded };
    let next = if min == n { t.next(n) } else { min };
    rb_removed(&mut t, n);
    set_rb_min(t.m, tree, next, encoded);
}

/// Do the parent and the children of the node `n` know it? One without a parent is the
/// `root`. Windows ends the process when it removes a node of which that is not so (native
/// runs A46 and A47, D1430).
fn is_known<T: Tree>(t: &T, root: u64, n: u64) -> bool {
    let p = t.parent(n);
    let children = [false, true].map(|right| t.child(n, right));
    (if p == 0 { root == n } else { t.child(p, false) == n || t.child(p, true) == n })
        && children.into_iter().all(|c| c == 0 || (c != n && t.parent(c) == n))
}

/// [`is_known`] for a node of the tree whose root pointer is at `root`
/// (`RtlAvlRemoveNode`).
pub fn avl_is_known<M: Memory>(m: &mut M, root: u64, n: u64) -> bool {
    let top = m.ptr(At::new(root));
    is_known(&Nodes { m, root: At::new(root), encoded: false }, top, n)
}

/// [`is_known`] for a node of the tree at `tree` (`RtlRbRemoveNode`).
pub fn rb_is_known<M: Memory>(m: &mut M, tree: u64, n: u64) -> bool {
    let (_, encoded) = rb_min(m, tree);
    let root = field!(tree, RbTree<M::Ptr>, root);
    let top = coded(encoded, tree, m.ptr(root));
    is_known(&Nodes { m, root, encoded }, top, n)
}

/// A pointer-keyed map over [`RbTree`], its nodes from the caller
/// (`RtlCompareExchangePointerMapping`).
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Mapping<P> {
    pub node: BalancedNode<P>,
    pub key: P,
    pub value: P,
}

/// Where a key is or belongs in the map at a tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    At(u64),
    Below { parent: u64, right: bool },
}

/// Look `key` up in the map at `tree`.
pub fn map_find<M: Memory>(m: &M, tree: u64, key: u64) -> Place {
    let (mut parent, mut right) = (0, false);
    let mut slot = field!(tree, RbTree<M::Ptr>, root);
    loop {
        let n = m.ptr(slot);
        if n == 0 {
            return Place::Below { parent, right };
        }
        let k = m.ptr(field!(n, Mapping<M::Ptr>, key));
        if k == key {
            return Place::At(n);
        }
        (parent, right) = (n, key > k);
        slot = Nodes::<M>::child_at(n, right);
    }
}

/// The bytes of a map's node.
pub const fn mapping_len<P: Word>() -> u64 {
    size_of::<Mapping<P>>() as u64
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::vec::Vec;

    use super::*;
    use crate::mem::testing::{Fake, Lcg};

    /// The subtree's height (`avl`) or black height, with every link, mark
    /// and key checked.
    fn verify<P: Word>(t: &Nodes<'_, Fake<P>>, n: u64, up: u64, avl: bool, keys: &mut Vec<u64>) -> i32 {
        if n == 0 {
            return 0;
        }
        assert_eq!(t.parent(n), up);
        let l = verify(t, t.child(n, false), n, avl, keys);
        keys.push(t.m.ptr(field!(n, Mapping<P>, key)));
        let r = verify(t, t.child(n, true), n, avl, keys);
        if avl {
            assert_eq!(i32::from(t.mark(n)), r - l);
            return l.max(r) + 1;
        }
        assert_eq!(l, r);
        assert!(!is_red(t, n) || !(is_red(t, up) || up == 0));
        l + i32::from(!is_red(t, n))
    }

    /// Where `key` is in the tree, or belongs.
    fn find<P: Word>(t: &Nodes<'_, Fake<P>>, key: u64) -> Place {
        let (mut parent, mut right) = (0, false);
        let mut n = coded(t.encoded, t.root.addr(), t.m.ptr(t.root));
        while n != 0 {
            let k = t.m.ptr(field!(n, Mapping<P>, key));
            if k == key {
                return Place::At(n);
            }
            (parent, right) = (n, key > k);
            n = t.child(n, right);
        }
        Place::Below { parent, right }
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Avl,
        Red,
        Encoded,
    }

    fn run<P: Word>(kind: Kind) {
        let (avl, encoded) = (kind == Kind::Avl, kind == Kind::Encoded);
        let mut m = Fake::<P>::default();
        let mut r = Lcg(11);
        let tree = m.alloc(2 * P::BYTES);
        m.fill(tree, 2 * P::BYTES, 0);
        m.set_ptr(field!(tree, RbTree<P>, min), encoded.into());
        let mut live: Vec<(u64, u64)> = Vec::new();
        for step in 0..600 {
            if live.is_empty() || (step < 300) == (r.below(4) != 0) {
                let key = u64::from(r.below(500));
                let n = m.alloc(mapping_len::<P>());
                m.set_ptr(field!(n, Mapping<P>, key), key);
                let place = find(&Nodes { m: &mut m, root: At::new(tree), encoded }, key);
                assert!(encoded || place == map_find(&m, tree, key));
                match place {
                    Place::At(there) => assert!(live.contains(&(key, there))),
                    Place::Below { parent, right } => {
                        if avl {
                            avl_insert_node(&mut m, tree, parent, right, n);
                        } else {
                            rb_insert_node(&mut m, tree, parent, right, n);
                        }
                        live.push((key, n));
                    }
                }
            } else {
                let (_, n) = live.swap_remove(r.below(live.len() as u32) as usize);
                if avl {
                    avl_remove_node(&mut m, tree, n);
                } else {
                    rb_remove_node(&mut m, tree, n);
                }
            }
            for &(_, n) in &live {
                assert!(if avl { avl_is_known(&mut m, tree, n) } else { rb_is_known(&mut m, tree, n) });
            }
            let root = coded(encoded, tree, m.ptr(field!(tree, RbTree<P>, root)));
            let mut keys = Vec::new();
            verify(&Nodes { m: &mut m, root: At::new(tree), encoded }, root, 0, avl, &mut keys);
            live.sort_unstable();
            assert_eq!(keys, live.iter().map(|&(k, _)| k).collect::<Vec<_>>());
            if !avl {
                let min = live.first().map_or(0, |&(_, n)| n);
                assert_eq!(rb_min(&m, tree), (min, encoded));
            }
        }
    }

    /// A node that is in no tree, or whose links were overwritten.
    #[test]
    fn strangers_are_not_known() {
        type P = u64;
        let mut m = Fake::<P>::default();
        let tree = m.alloc(2 * P::BYTES);
        m.fill(tree, 2 * P::BYTES, 0);
        let nodes: Vec<u64> = (0..4).map(|_| m.alloc(mapping_len::<P>())).collect();
        let &[top, low, high, stranger] = &nodes[..] else { unreachable!() };
        for &n in &nodes {
            m.fill(n, mapping_len::<P>(), 0);
        }
        rb_insert_node(&mut m, tree, 0, false, top);
        rb_insert_node(&mut m, tree, top, false, low);
        rb_insert_node(&mut m, tree, top, true, high);
        assert!([top, low, high].iter().all(|&n| rb_is_known(&mut m, tree, n)));
        assert!(!rb_is_known(&mut m, tree, stranger), "no parent, and not the root");
        m.set_ptr(At::<P>::new(stranger + 16), high);
        assert!(!rb_is_known(&mut m, tree, stranger));
        let right = |n| At::<P>::new(n + 8);
        m.set_ptr(right(low), stranger);
        assert!(!rb_is_known(&mut m, tree, low), "a child that knows another parent");
        m.set_ptr(right(low), 0);
        m.set_ptr(At::<P>::new(high + 16), high);
        assert!(!rb_is_known(&mut m, tree, high), "its own parent");
        assert!(!rb_is_known(&mut m, tree, top), "a child that is astray");
        assert!(rb_is_known(&mut m, tree, low));
    }

    #[test]
    fn random_trees_stay_balanced() {
        for kind in [Kind::Avl, Kind::Red, Kind::Encoded] {
            run::<u32>(kind);
            run::<u64>(kind);
        }
    }

    /// The words Windows left in run r1: node 1, then node 0 on its left.
    #[test]
    fn encoded_links_are_those_of_run_r1() {
        let mut m = Fake::<u64>::default();
        let (tree, one, zero) = (m.alloc(16), m.alloc(24), m.alloc(24));
        let words = |m: &Fake<u64>, at, n| (0..n).map(|i| m.get(At::<u64>::new(at).add(i))).collect::<Vec<_>>();
        m.set(At::<u64>::new(tree), 0);
        m.set(At::<u64>::new(tree).add(1), 1);
        rb_insert_node(&mut m, tree, 0, false, one);
        assert_eq!((words(&m, tree, 2), words(&m, one, 3)), ([one ^ tree, one ^ tree | 1].into(), [0; 3].into()));
        rb_insert_node(&mut m, tree, one, false, zero);
        assert_eq!(words(&m, tree, 2), [one ^ tree, zero ^ tree | 1]);
        assert_eq!((words(&m, one, 3), words(&m, zero, 3)), ([zero ^ one, 0, 0].into(), [0, 0, one ^ zero | 1].into()));
        rb_remove_node(&mut m, tree, one);
        rb_remove_node(&mut m, tree, zero);
        assert_eq!(words(&m, tree, 2), [0, 1]);
    }
}
