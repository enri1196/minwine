//! A list other threads see, which takes its memory outside its lock (D1277).

use alloc::vec::Vec;

use guest_common::sync::SpinLock;

use crate::heap::ProcessHeap;

/// Values in the order they were added, each with a cookie that is never 0
/// and never given twice.
pub(crate) struct SharedList<T>(SpinLock<State<T>>);

struct State<T> {
    last: u64,
    /// `None` until something is added.
    items: Option<Vec<(u64, T), ProcessHeap>>,
}

impl<T> State<T> {
    fn items(&self) -> &[(u64, T)] {
        self.items.as_deref().unwrap_or_default()
    }
}

impl<T> SharedList<T> {
    pub const fn new() -> SharedList<T> {
        SharedList(SpinLock::new(State { last: 0, items: None }))
    }

    /// Add `value`: its cookie, or `None` without memory.
    pub fn add(&self, value: T) -> Option<u64> {
        let mut value = Some(value);
        loop {
            let n = self.0.with(|s| s.items().len());
            let mut longer = Vec::new_in(ProcessHeap::new());
            longer.try_reserve_exact(n + 1).ok()?;
            // The old items' memory comes back in `longer`, freed once the
            // lock is let go.
            let cookie = self.0.with(|s| {
                if longer.capacity() <= s.items().len() {
                    return None;
                }
                if let Some(items) = &mut s.items {
                    longer.append(items);
                    core::mem::swap(items, &mut longer);
                }
                s.last += 1;
                let new = (s.last, value.take()?);
                match &mut s.items {
                    Some(items) => items.push(new),
                    None => s.items.insert(core::mem::replace(&mut longer, Vec::new_in(ProcessHeap::new()))).push(new),
                }
                Some(s.last)
            });
            if cookie.is_some() {
                return cookie;
            }
        }
    }

    /// What `f` finds in the first value that it finds something in.
    pub fn find<R>(&self, mut f: impl FnMut(u64, &T) -> Option<R>) -> Option<R> {
        self.0.with(|s| s.items().iter().find_map(|(cookie, v)| f(*cookie, v)))
    }

    /// Take out the first value `which` picks.
    pub fn take(&self, mut which: impl FnMut(u64, &T) -> bool) -> Option<T> {
        self.0.with(|s| {
            let i = s.items().iter().position(|(cookie, v)| which(*cookie, v))?;
            Some(s.items.as_mut()?.remove(i).1)
        })
    }

    /// What `f` says of the first value added after the one of `cookie` (0:
    /// the first of all), with its cookie: a walk that holds no lock between
    /// its steps.
    pub fn after<R>(&self, cookie: u64, f: impl FnOnce(&T) -> R) -> Option<(u64, R)> {
        self.0.with(|s| s.items().iter().find(|i| i.0 > cookie).map(|(c, v)| (*c, f(v))))
    }
}
