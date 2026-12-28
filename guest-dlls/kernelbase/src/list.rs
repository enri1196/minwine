//! What a program registers, in the order of a stack (D1445). A node is made before
//! the lock of its list is taken and freed after it is given back: nothing allocates
//! while others spin.

use alloc::boxed::Box;

use guest_common::try_box;

use crate::answer::{R, Win32};
use crate::imports::ProcessHeap;

type Link<T> = Option<Box<Node<T>, ProcessHeap>>;

pub struct Node<T> {
    next: Link<T>,
    pub value: T,
}

impl<T> Node<T> {
    pub fn new(value: T) -> R<Box<Node<T>, ProcessHeap>> {
        try_box!(Node { next: None, value }, ProcessHeap::new()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)
    }
}

pub struct List<T>(Link<T>);

impl<T> List<T> {
    pub const fn new() -> List<T> {
        List(None)
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        core::iter::successors(self.0.as_deref(), |node| node.next.as_deref()).map(|node| &node.value)
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        let mut next = self.0.as_deref_mut();
        core::iter::from_fn(move || {
            let node = next.take()?;
            next = node.next.as_deref_mut();
            Some(&mut node.value)
        })
    }

    pub fn push(&mut self, mut node: Box<Node<T>, ProcessHeap>) {
        node.next = self.0.take();
        self.0 = Some(node);
    }

    /// The last one pushed that `is` it, out of the list.
    pub fn take(&mut self, is: impl Fn(&T) -> bool) -> Link<T> {
        let mut at = &mut self.0;
        while at.as_ref().is_some_and(|node| !is(&node.value)) {
            at = &mut at.as_mut()?.next;
        }
        let mut found = at.take()?;
        *at = found.next.take();
        Some(found)
    }
}
