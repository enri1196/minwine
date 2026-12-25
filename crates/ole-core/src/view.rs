//! Transactions: a transacted storage's own view of what is below it.
//!
//! Level 0 is the file. Each transacted storage adds a level over the
//! storage it was opened from, holding only what changed: the elements
//! looked at, and the 4096-byte pages written. A commit makes the same
//! changes in the level below, a revert forgets them. A commit that fails
//! has lost nothing: the level keeps its changes until all of them are
//! below, and in the file saved.

use alloc::boxed::Box;
use alloc::vec::Vec;

use com::hr;

use crate::cfb::{File, Kind, Meta};
use crate::names::Name;
use crate::{Alloc, Bytes, Result, copied, extend, push, zeroed};

const PAGE: usize = 4096;

/// A storage or stream: its level, and its number there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Node {
    pub level: usize,
    pub id: u32,
}

#[derive(Debug)]
struct Item<A: Alloc> {
    /// The same element one level down.
    base: Option<u32>,
    meta: Meta,
    meta_changed: bool,
    gone: bool,
    /// A storage's elements, by name; `None` until they are looked at.
    children: Option<Vec<u32, A>>,
    /// Elements of the storage below to remove at the commit.
    removed: Vec<u32, A>,
    size: u64,
    /// How much of the stream below still shows.
    base_size: u64,
    data_changed: bool,
    /// The pages written, by number.
    pages: Vec<(u64, Box<[u8], A>), A>,
}

#[derive(Debug)]
struct Level<A: Alloc> {
    below: Node,
    items: Vec<Item<A>, A>,
}

/// What the flags of a commit ask of [`Views::save`].
#[derive(Clone, Copy, Debug)]
pub struct Save {
    pub only_if_current: bool,
    pub to_cache: bool,
    pub consolidate: bool,
}

/// A file and the open transactions over it.
#[derive(Debug)]
pub struct Views<B, A: Alloc> {
    pub file: File<B, A>,
    a: A,
    /// Level *n* is `levels[n - 1]`.
    levels: Vec<Option<Level<A>>, A>,
}

impl<B: Bytes, A: Alloc> Views<B, A> {
    pub fn new(file: File<B, A>, a: A) -> Self {
        Views { file, levels: Vec::new_in(a.clone()), a }
    }

    fn item(&self, n: Node) -> &Item<A> {
        let level = self.levels[n.level - 1].as_ref().expect("an open level");
        &level.items[n.id as usize]
    }

    fn item_mut(&mut self, n: Node) -> &mut Item<A> {
        let level = self.levels[n.level - 1].as_mut().expect("an open level");
        &mut level.items[n.id as usize]
    }

    fn below(&self, n: Node) -> Option<Node> {
        let level = self.levels[n.level - 1].as_ref().expect("an open level");
        Some(Node { level: level.below.level, id: self.item(n).base? })
    }

    fn new_item(&self, base: Option<u32>, meta: Meta, size: u64) -> Item<A> {
        let children = (base.is_none() && meta.kind == Kind::Storage).then(|| Vec::new_in(self.a.clone()));
        Item {
            base,
            meta,
            meta_changed: base.is_none(),
            gone: false,
            children,
            removed: Vec::new_in(self.a.clone()),
            size,
            base_size: if base.is_some() { size } else { 0 },
            data_changed: false,
            pages: Vec::new_in(self.a.clone()),
        }
    }

    fn put_item(&mut self, level: usize, item: Item<A>) -> Result<u32> {
        let l = self.levels[level - 1].as_mut().expect("an open level");
        push(&mut l.items, item)?;
        Ok(l.items.len() as u32 - 1)
    }

    /// A transaction over storage `n`: its root in the new level.
    pub fn open_level(&mut self, n: Node) -> Result<Node> {
        let root = self.new_item(Some(n.id), self.meta(n), 0);
        let mut items = Vec::new_in(self.a.clone());
        push(&mut items, root)?;
        let level = Some(Level { below: n, items });
        let at = match self.levels.iter().position(|l| l.is_none()) {
            Some(i) => {
                self.levels[i] = level;
                i
            }
            None => {
                push(&mut self.levels, level)?;
                self.levels.len() - 1
            }
        };
        Ok(Node { level: at + 1, id: 0 })
    }

    pub fn close_level(&mut self, level: usize) {
        self.levels[level - 1] = None;
    }

    /// Forget what changed in `level`.
    pub fn revert(&mut self, level: usize) -> Result<()> {
        let below = self.levels[level - 1].as_ref().expect("an open level").below;
        let root = self.new_item(Some(below.id), self.meta(below), 0);
        let items = &mut self.levels[level - 1].as_mut().expect("an open level").items;
        items.clear();
        push(items, root)
    }

    pub fn meta(&self, n: Node) -> Meta {
        if n.level == 0 { self.file.meta(n.id) } else { self.item(n).meta }
    }

    pub fn size(&self, n: Node) -> u64 {
        if n.level == 0 { self.file.size(n.id) } else { self.item(n).size }
    }

    /// Look at the elements of storage `n`.
    fn load(&mut self, n: Node) -> Result<()> {
        if n.level == 0 || self.item(n).children.is_some() {
            return Ok(());
        }
        let Some(b) = self.below(n) else { return Ok(()) };
        let below = self.children(b)?;
        let mut ids = Vec::new_in(self.a.clone());
        for id in below {
            let c = Node { level: b.level, id };
            let item = self.new_item(Some(id), self.meta(c), self.size(c));
            let id = self.put_item(n.level, item)?;
            push(&mut ids, id)?;
        }
        self.item_mut(n).children = Some(ids);
        Ok(())
    }

    /// The elements of storage `n`, in the order of their names.
    pub fn children(&mut self, n: Node) -> Result<Vec<u32, A>> {
        self.load(n)?;
        if n.level == 0 {
            return copied(&self.a, self.file.children(n.id));
        }
        copied(&self.a, self.item(n).children.as_deref().unwrap_or(&[]))
    }

    /// The element `name` of storage `n`.
    pub fn find(&mut self, n: Node, name: &Name) -> Result<Option<Node>> {
        self.load(n)?;
        let level = n.level;
        let ids = if level == 0 { self.file.children(n.id) } else { self.item(n).children.as_deref().unwrap_or(&[]) };
        let r = ids.binary_search_by(|&id| self.meta(Node { level, id }).name.cmp(name));
        Ok(r.ok().map(|i| Node { level, id: ids[i] }))
    }

    /// A new element of storage `n`; the caller has checked the name.
    pub fn add(&mut self, n: Node, meta: Meta) -> Result<Node> {
        self.load(n)?;
        if n.level == 0 {
            return Ok(Node { level: 0, id: self.file.add(n.id, meta)? });
        }
        let item = self.new_item(None, meta, 0);
        let id = self.put_item(n.level, item)?;
        let names = |&c: &u32| self.meta(Node { level: n.level, id: c }).name.cmp(&meta.name);
        let at = self.item(n).children.as_deref().unwrap_or(&[]).binary_search_by(names).unwrap_or_else(|at| at);
        if let Some(c) = &mut self.item_mut(n).children {
            c.try_reserve(1).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
            c.insert(at, id);
        }
        Ok(Node { level: n.level, id })
    }

    /// Remove `child`, an element of storage `n`.
    pub fn remove(&mut self, n: Node, child: Node) -> Result<()> {
        if n.level == 0 {
            return self.file.remove(n.id, child.id);
        }
        let base = self.item(child).base;
        let i = self.item_mut(n);
        if let Some(b) = base {
            push(&mut i.removed, b)?;
        }
        if let Some(c) = &mut i.children {
            c.retain(|&c| c != child.id);
        }
        let i = self.item_mut(child);
        i.gone = true;
        i.pages.clear();
        Ok(())
    }

    pub fn set_meta(&mut self, n: Node, meta: Meta) {
        if n.level == 0 {
            return self.file.set_meta(n.id, meta);
        }
        let i = self.item_mut(n);
        i.meta = meta;
        i.meta_changed = true;
    }

    /// Give `child`, an element of storage `n`, the name `name`.
    pub fn rename(&mut self, n: Node, child: Node, name: Name) {
        let meta = Meta { name, ..self.meta(child) };
        self.set_meta(child, meta);
        if n.level == 0 {
            return self.file.resort(n.id);
        }
        let Some(mut c) = self.item_mut(n).children.take() else { return };
        c.sort_unstable_by(|&a, &b| {
            let name = |id| self.meta(Node { level: n.level, id }).name;
            name(a).cmp(&name(b))
        });
        self.item_mut(n).children = Some(c);
    }

    /// Read stream `n` at `at`, up to its end.
    pub fn read(&mut self, n: Node, at: u64, buf: &mut [u8]) -> Result<usize> {
        if n.level == 0 {
            return self.file.read(n.id, at, buf);
        }
        let want = self.item(n).size.saturating_sub(at).min(buf.len() as u64) as usize;
        let mut done = 0;
        while done < want {
            let pos = at + done as u64;
            let within = (pos % PAGE as u64) as usize;
            let k = (PAGE - within).min(want - done);
            let part = &mut buf[done..done + k];
            let i = self.item(n);
            match i.pages.binary_search_by_key(&(pos / PAGE as u64), |p| p.0) {
                Ok(p) => part.copy_from_slice(&i.pages[p].1[within..within + k]),
                Err(_) => self.read_below(n, pos, part)?,
            }
            done += k;
        }
        Ok(want)
    }

    /// What shows of the stream below at `at`; zeros past it.
    fn read_below(&mut self, n: Node, at: u64, buf: &mut [u8]) -> Result<()> {
        let shown = self.item(n).base_size.saturating_sub(at).min(buf.len() as u64) as usize;
        let got = match self.below(n) {
            Some(b) if shown > 0 => self.read(b, at, &mut buf[..shown])?,
            _ => 0,
        };
        buf[got..].fill(0);
        Ok(())
    }

    /// Write in stream `n` at `at`; the stream grows as needed, and what it
    /// skips is zero.
    pub fn write(&mut self, n: Node, at: u64, data: &[u8]) -> Result<()> {
        if n.level == 0 {
            return self.file.write(n.id, at, data);
        }
        let end = at.checked_add(data.len() as u64).ok_or(hr::STG_E_MEDIUMFULL)?;
        let mut done = 0;
        while done < data.len() {
            let pos = at + done as u64;
            let (page, within) = (pos / PAGE as u64, (pos % PAGE as u64) as usize);
            let k = (PAGE - within).min(data.len() - done);
            let p = match self.item(n).pages.binary_search_by_key(&page, |p| p.0) {
                Ok(p) => p,
                Err(p) => {
                    let mut new = zeroed(&self.a, PAGE)?;
                    self.read_below(n, page * PAGE as u64, &mut new)?;
                    let pages = &mut self.item_mut(n).pages;
                    pages.try_reserve(1).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
                    pages.insert(p, (page, new.into_boxed_slice()));
                    p
                }
            };
            self.item_mut(n).pages[p].1[within..within + k].copy_from_slice(&data[done..done + k]);
            done += k;
        }
        let i = self.item_mut(n);
        i.size = i.size.max(end);
        i.data_changed = true;
        Ok(())
    }

    pub fn set_size(&mut self, n: Node, size: u64) -> Result<()> {
        if n.level == 0 {
            return self.file.set_size(n.id, size);
        }
        let i = self.item_mut(n);
        if size < i.size {
            // What is cut off must read as zeros if the stream grows again.
            i.base_size = i.base_size.min(size);
            i.pages.retain(|p| p.0 * (PAGE as u64) < size);
            if let Some(last) = i.pages.last_mut().filter(|p| p.0 == size / PAGE as u64) {
                last.1[(size % PAGE as u64) as usize..].fill(0);
            }
        }
        i.data_changed |= size != i.size;
        i.size = size;
        Ok(())
    }

    /// Make the changes of `level` in the level below. The level stays
    /// open, unchanged over what it committed. After a failure the level
    /// below may have some of them; the next try makes the rest.
    pub fn commit(&mut self, level: usize) -> Result<()> {
        self.apply(level, None)?;
        self.settle(level);
        Ok(())
    }

    /// Commit `level`, which is over the file's root, and save the file. A
    /// failure leaves the file, on the array too, and the level as they
    /// were.
    pub fn save(&mut self, level: usize, how: Save) -> Result<()> {
        self.file.begin(how.only_if_current)?;
        let mut added = Vec::new_in(self.a.clone());
        let r = self.apply(level, Some(&mut added)).and_then(|()| self.file.save(how.to_cache, how.consolidate));
        if r.is_ok() {
            self.settle(level);
        } else {
            for n in added {
                self.item_mut(n).base = None;
            }
            self.file.cancel();
        }
        r
    }

    /// The level below has all of `level`'s changes.
    fn settle(&mut self, level: usize) {
        for i in &mut self.levels[level - 1].as_mut().expect("an open level").items {
            i.meta_changed = false;
            i.removed.clear();
            i.pages.clear();
            if i.data_changed {
                (i.base_size, i.data_changed) = (i.size, false);
            }
        }
    }

    /// Make the changes. All of them can be made twice, but for removing an
    /// element: with `added`, which gets the elements that are new below,
    /// the caller undoes them all, and without it what is removed is not
    /// removed again.
    fn apply(&mut self, level: usize, mut added: Option<&mut Vec<Node, A>>) -> Result<()> {
        let below = self.levels[level - 1].as_ref().expect("an open level").below;
        let mut storages = Vec::new_in(self.a.clone());
        push(&mut storages, (Node { level, id: 0 }, below))?;
        while let Some((n, b)) = storages.pop() {
            if self.item(n).meta_changed {
                // The element's name is its parent's to set, below.
                let meta = Meta { name: self.meta(b).name, ..self.meta(n) };
                self.set_meta(b, meta);
            }
            let mut k = 0;
            while let Some(&id) = self.item(n).removed.get(k) {
                self.remove(b, Node { level: b.level, id })?;
                if added.is_some() {
                    k += 1;
                } else {
                    self.item_mut(n).removed.swap_remove(k);
                }
            }
            let Some(children) = self.item(n).children.as_deref() else { continue };
            for id in copied(&self.a, children)? {
                let c = Node { level, id };
                let meta = self.meta(c);
                let cb = match self.item(c).base {
                    Some(id) => {
                        let cb = Node { level: b.level, id };
                        if self.meta(cb).name.units() != meta.name.units() {
                            self.rename(b, cb, meta.name);
                        }
                        cb
                    }
                    None => {
                        if let Some(added) = &mut added {
                            push(added, c)?;
                        }
                        let cb = self.add(b, meta)?;
                        self.item_mut(c).base = Some(cb.id);
                        cb
                    }
                };
                if meta.kind == Kind::Storage {
                    push(&mut storages, (c, cb))?;
                } else {
                    self.apply_stream(c, cb)?;
                }
            }
        }
        Ok(())
    }

    fn apply_stream(&mut self, c: Node, b: Node) -> Result<()> {
        let i = self.item(c);
        if !i.data_changed {
            return Ok(());
        }
        let (size, base_size) = (i.size, i.base_size);
        if base_size < self.size(b) {
            self.set_size(b, base_size)?;
        }
        self.set_size(b, size)?;
        let none = Vec::new_in(self.a.clone());
        let pages = core::mem::replace(&mut self.item_mut(c).pages, none);
        let r = pages.iter().try_for_each(|(page, data)| {
            let at = page * PAGE as u64;
            let n = size.saturating_sub(at).min(PAGE as u64) as usize;
            self.write(b, at, &data[..n])
        });
        self.item_mut(c).pages = pages;
        r
    }

    /// Copy the data of stream `from` over stream `to`.
    pub fn copy_data(&mut self, from: Node, to: Node) -> Result<()> {
        let mut buf = Vec::new_in(self.a.clone());
        extend(&mut buf, PAGE, 0)?;
        let mut at = 0;
        loop {
            let n = self.read(from, at, &mut buf)?;
            if n == 0 {
                return Ok(());
            }
            self.write(to, at, &buf[..n])?;
            at += n as u64;
        }
    }
}
