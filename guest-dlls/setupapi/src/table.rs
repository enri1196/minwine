//! Handles of INF files and file queues: a number that is never given twice
//! names what it was made for until it is closed.

use alloc::sync::Arc;
use alloc::vec::Vec;

use crate::error::Error;
use crate::imports::{ProcessHeap, RwLock};

/// What a handle names, kept while a call uses it.
pub type Shared<T> = Arc<T>;

/// The open ones, and the last number given.
struct Open<T> {
    last: u32,
    all: Option<Vec<(u32, Shared<T>), ProcessHeap>>,
}

pub struct Table<T>(RwLock<Open<T>>);

impl<T> Table<T> {
    pub const fn new() -> Table<T> {
        Table(RwLock::new(Open { last: 0, all: None }))
    }

    /// A number for `x`, a multiple of 4 as handles are.
    pub fn insert(&self, x: T) -> Result<u32, Error> {
        let x = Arc::new(x);
        let mut open = self.0.write();
        let number = open.last.checked_add(4).ok_or(Error::NotEnoughMemory)?;
        let all = open.all.get_or_insert_with(|| Vec::new_in(ProcessHeap::new()));
        all.try_reserve(1).map_err(|_| Error::NotEnoughMemory)?;
        all.push((number, x));
        open.last = number;
        Ok(number)
    }

    pub fn get(&self, number: u64) -> Result<Shared<T>, Error> {
        let open = self.0.read();
        let found = open.all.iter().flatten().find(|(n, _)| u64::from(*n) == number);
        found.map(|(_, x)| x.clone()).ok_or(Error::InvalidHandle)
    }

    pub fn remove(&self, number: u64) -> Result<(), Error> {
        let mut open = self.0.write();
        let all = open.all.as_mut().ok_or(Error::InvalidHandle)?;
        let at = all.iter().position(|(n, _)| u64::from(*n) == number).ok_or(Error::InvalidHandle)?;
        let gone = all.swap_remove(at);
        // Its memory goes without the lock.
        drop(open);
        drop(gone);
        Ok(())
    }
}
