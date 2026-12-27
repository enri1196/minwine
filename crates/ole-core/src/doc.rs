//! The storages and streams a program has open in a compound file: their
//! access modes, sharing and transactions, by the rules Learn gives for
//! `IStorage`, `IStream` and the STGM constants.

use alloc::vec::Vec;

use com::hr;

use crate::cfb::{File, Kind, Meta};
use crate::names::Name;
use crate::view::{Node, Save, Views};
use crate::{Alloc, Bytes, Result, push};

pub const STGM_READ: u32 = 0;
pub const STGM_WRITE: u32 = 1;
pub const STGM_READWRITE: u32 = 2;
pub const STGM_SHARE_EXCLUSIVE: u32 = 0x10;
pub const STGM_SHARE_DENY_WRITE: u32 = 0x20;
pub const STGM_SHARE_DENY_READ: u32 = 0x30;
pub const STGM_SHARE_DENY_NONE: u32 = 0x40;
pub const STGM_CREATE: u32 = 0x1000;
pub const STGM_TRANSACTED: u32 = 0x1_0000;
pub const STGM_CONVERT: u32 = 0x2_0000;
pub const STGM_PRIORITY: u32 = 0x4_0000;
pub const STGM_NOSCRATCH: u32 = 0x10_0000;
pub const STGM_NOSNAPSHOT: u32 = 0x20_0000;
pub const STGM_DIRECT_SWMR: u32 = 0x40_0000;
pub const STGM_DELETEONRELEASE: u32 = 0x400_0000;
pub const STGM_SIMPLE: u32 = 0x800_0000;

const ACCESS: u32 = 3;
const SHARE: u32 = 0x70;
const ALL: u32 = ACCESS
    | SHARE
    | STGM_CREATE
    | STGM_TRANSACTED
    | STGM_CONVERT
    | STGM_PRIORITY
    | STGM_NOSCRATCH
    | STGM_NOSNAPSHOT
    | STGM_DIRECT_SWMR
    | STGM_DELETEONRELEASE
    | STGM_SIMPLE;

/// The flags of `Commit`: `STGC_OVERWRITE`, `_ONLYIFCURRENT`,
/// `_DANGEROUSLYCOMMITMERELYTODISKCACHE` and `_CONSOLIDATE`. A commit never
/// overwrites the old state, which `STGC_OVERWRITE` only allows.
pub const STGC_ONLYIFCURRENT: u32 = 2;
pub const STGC_TO_CACHE: u32 = 4;
pub const STGC_CONSOLIDATE: u32 = 8;
const STGC_ALL: u32 = 15;

fn writes(mode: u32) -> bool {
    mode & ACCESS != STGM_READ
}
fn reads(mode: u32) -> bool {
    mode & ACCESS != STGM_WRITE
}

/// The bits of `mode` that are no valid STGM value: `STG_E_INVALIDFLAG`.
fn known(mode: u32) -> Result<()> {
    let share = mode & SHARE;
    if mode & !ALL != 0 || mode & ACCESS == 3 || share > STGM_SHARE_DENY_NONE {
        return Err(hr::STG_E_INVALIDFLAG);
    }
    Ok(())
}

/// What the root's mode must be to open (`create`: to make) a file, by the
/// combinations Learn's STGM page lists.
pub fn check_root(mode: u32, create: bool) -> Result<()> {
    known(mode)?;
    let bad = Err(hr::STG_E_INVALIDFLAG);
    // The single writer, and its readers (run r1): nothing else.
    if mode & STGM_DIRECT_SWMR != 0 {
        const WRITER: u32 = STGM_DIRECT_SWMR | STGM_READWRITE | STGM_SHARE_DENY_WRITE;
        const READER: u32 = STGM_DIRECT_SWMR | STGM_READ | STGM_SHARE_DENY_NONE;
        return if !create && matches!(mode, WRITER | READER) { Ok(()) } else { bad };
    }
    let share = mode & SHARE;
    let transacted = mode & STGM_TRANSACTED != 0;
    if !create && mode & (STGM_CREATE | STGM_CONVERT | STGM_DELETEONRELEASE) != 0 {
        return bad;
    }
    if mode & STGM_CONVERT != 0 && mode & (STGM_CREATE | STGM_DELETEONRELEASE) != 0 {
        return bad;
    }
    if transacted {
        let never = STGM_SIMPLE | STGM_PRIORITY;
        let snapshot = mode & (STGM_CREATE | STGM_CONVERT) != 0 && mode & STGM_NOSNAPSHOT != 0;
        return if mode & never != 0 || snapshot { bad } else { Ok(()) };
    }
    if mode & (STGM_NOSCRATCH | STGM_NOSNAPSHOT) != 0 {
        return bad;
    }
    if mode & STGM_PRIORITY != 0 {
        return if create || writes(mode) || mode & STGM_DELETEONRELEASE != 0 { bad } else { Ok(()) };
    }
    if create && !writes(mode) {
        return bad;
    }
    match share {
        STGM_SHARE_EXCLUSIVE => Ok(()),
        STGM_SHARE_DENY_WRITE if !writes(mode) => Ok(()),
        _ => bad,
    }
}

/// What an element's mode must be: exclusive, and none of the root's own
/// flags. Which error says so is run r1's (D1333): a combination that would
/// be wrong for a root too is `STG_E_INVALIDFLAG`, one that only an element
/// has not is `STG_E_INVALIDFUNCTION`.
fn check_element(mode: u32, kind: Kind, create: bool) -> Result<()> {
    known(mode)?;
    let stream = kind == Kind::Stream;
    let share = mode & SHARE;
    let not_here = STGM_PRIORITY | STGM_NOSCRATCH | STGM_NOSNAPSHOT | STGM_DIRECT_SWMR;
    if mode & STGM_DELETEONRELEASE != 0 {
        return Err(hr::STG_E_INVALIDFUNCTION);
    }
    let direct = mode & (STGM_TRANSACTED | STGM_PRIORITY) == 0;
    let alone = share == STGM_SHARE_EXCLUSIVE || (share == STGM_SHARE_DENY_WRITE && !writes(mode));
    let makes = STGM_CREATE | STGM_CONVERT;
    if (direct && !alone)
        || (mode & STGM_TRANSACTED != 0 && mode & (STGM_SIMPLE | STGM_PRIORITY) != 0)
        || (!create && mode & makes != 0)
        || mode & makes == makes
    {
        return Err(hr::STG_E_INVALIDFLAG);
    }
    if share != STGM_SHARE_EXCLUSIVE || mode & not_here != 0 || (stream && mode & (STGM_TRANSACTED | STGM_CONVERT) != 0)
    {
        return Err(hr::STG_E_INVALIDFUNCTION);
    }
    Ok(())
}

#[derive(Debug)]
struct Open {
    parent: Option<usize>,
    /// The element, in the view of the storage it was opened from.
    node: Node,
    /// A storage's own contents: another level when it is transacted.
    view: Node,
    mode: u32,
    kind: Kind,
    reverted: bool,
}

/// What `Stat` and an enumerator say of an element.
#[derive(Clone, Copy, Debug)]
pub struct Stat {
    pub meta: Meta,
    pub size: u64,
    pub mode: u32,
}

/// The storages and streams open in one file; each is a number.
#[derive(Debug)]
pub struct Doc<B, A: Alloc> {
    views: Views<B, A>,
    a: A,
    open: Vec<Option<Open>, A>,
}

/// The number of the root storage.
pub const ROOT: usize = 0;

impl<B: Bytes, A: Alloc> Doc<B, A> {
    /// The file `file`, its root open in `mode` as [`ROOT`].
    pub fn new(mut file: File<B, A>, a: A, mode: u32) -> Result<Self> {
        if mode & STGM_TRANSACTED != 0 {
            file.transact();
        }
        let mut d = Doc { views: Views::new(file, a.clone()), open: Vec::new_in(a.clone()), a };
        let node = Node { level: 0, id: 0 };
        d.enter(None, node, mode, Kind::Storage)?;
        Ok(d)
    }

    /// The byte array the file is in.
    pub fn bytes(&mut self) -> &mut B {
        self.views.file.bytes()
    }

    fn enter(&mut self, parent: Option<usize>, node: Node, mode: u32, kind: Kind) -> Result<usize> {
        let view =
            if kind == Kind::Storage && mode & STGM_TRANSACTED != 0 { self.views.open_level(node)? } else { node };
        let o = Some(Open { parent, node, view, mode, kind, reverted: false });
        match self.open.iter().position(|o| o.is_none()) {
            Some(i) => {
                self.open[i] = o;
                Ok(i)
            }
            None => {
                push(&mut self.open, o)?;
                Ok(self.open.len() - 1)
            }
        }
    }

    fn get(&self, i: usize) -> Result<&Open> {
        match self.open.get(i) {
            Some(Some(o)) if !o.reverted => Ok(o),
            _ => Err(hr::STG_E_REVERTED),
        }
    }

    /// Storage `i` to look into.
    fn storage(&self, i: usize) -> Result<Node> {
        let o = self.get(i)?;
        if !reads(o.mode) {
            return Err(hr::STG_E_ACCESSDENIED);
        }
        Ok(o.view)
    }

    /// Storage `i` to change: a transacted one may be, even one it cannot
    /// commit (Learn, `StgCreateStorageEx`).
    fn changing(&self, i: usize) -> Result<Node> {
        let o = self.get(i)?;
        if !writes(o.mode) && o.mode & STGM_TRANSACTED == 0 {
            return Err(hr::STG_E_ACCESSDENIED);
        }
        Ok(o.view)
    }

    fn is_open(&self, n: Node) -> bool {
        self.open.iter().flatten().any(|o| !o.reverted && o.node == n && o.parent.is_some())
    }

    /// Whether `i` still works: a revert or a release above it ends it.
    pub fn check(&self, i: usize) -> Result<()> {
        self.get(i).map(|_| ())
    }

    pub fn mode(&self, i: usize) -> Result<u32> {
        Ok(self.get(i)?.mode)
    }

    /// End what was opened below `i` (Learn: it answers `STG_E_REVERTED`
    /// from now on), and the transactions there.
    fn end_below(&mut self, i: usize) {
        for k in 0..self.open.len() {
            let mut up = self.open[k].as_ref().and_then(|o| o.parent);
            while let Some(p) = up {
                if p == i {
                    self.end(k);
                    break;
                }
                up = self.open[p].as_ref().and_then(|o| o.parent);
            }
        }
    }

    fn end(&mut self, k: usize) {
        if let Some(o) = &mut self.open[k]
            && !o.reverted
        {
            o.reverted = true;
            let (view, node) = (o.view, o.node);
            if view != node {
                self.views.close_level(view.level);
            }
        }
    }

    /// The last release of `i`. The root's writes what is left of a file in
    /// direct mode; an uncommitted transaction is lost.
    pub fn release(&mut self, i: usize) -> Result<()> {
        self.end_below(i);
        let direct = self.get(i).is_ok_and(|o| o.parent.is_none() && o.view == o.node && writes(o.mode));
        let r = if direct { self.views.file.flush(false) } else { Ok(()) };
        // Its children keep their numbers until their own release.
        self.end(i);
        for o in self.open.iter_mut().flatten() {
            if o.parent == Some(i) {
                o.parent = None;
            }
        }
        self.open[i] = None;
        r
    }

    /// The element `name` of storage `i`, of kind `kind`.
    fn element(&mut self, view: Node, name: &Name, kind: Option<Kind>) -> Result<Node> {
        let n = self.views.find(view, name)?.ok_or(hr::STG_E_FILENOTFOUND)?;
        if kind.is_some_and(|k| k != self.views.meta(n).kind) {
            return Err(hr::STG_E_FILENOTFOUND);
        }
        Ok(n)
    }

    /// `OpenStream` and `OpenStorage`.
    pub fn open(&mut self, i: usize, name: &[u16], mode: u32, kind: Kind) -> Result<usize> {
        self.get(i)?;
        check_element(mode, kind, false)?;
        // To write in what is only read is a wrong flag here (run r1).
        if writes(mode) && self.changing(i).is_err() {
            return Err(hr::STG_E_INVALIDFLAG);
        }
        let name = Name::new(name)?;
        let view = if writes(mode) { self.changing(i)? } else { self.storage(i)? };
        if writes(mode) && reads(mode) {
            self.storage(i)?;
        }
        let n = self.element(view, &name, Some(kind))?;
        if self.is_open(n) {
            return Err(hr::STG_E_ACCESSDENIED);
        }
        self.enter(Some(i), n, mode, kind)
    }

    /// `CreateStream` and `CreateStorage`; whether an old stream was
    /// converted (`STG_S_CONVERTED`).
    pub fn create(&mut self, i: usize, name: &[u16], mode: u32, kind: Kind, now: u64) -> Result<(usize, bool)> {
        self.get(i)?;
        check_element(mode, kind, true)?;
        let name = Name::new(name)?;
        let view = self.changing(i)?;
        let old = self.views.find(view, &name)?;
        let mut converted = None;
        if let Some(old) = old {
            if mode & STGM_CONVERT != 0 && self.views.meta(old).kind == Kind::Stream {
                if self.is_open(old) {
                    return Err(hr::STG_E_ACCESSDENIED);
                }
                converted = Some(old);
            } else if mode & STGM_CREATE != 0 {
                self.destroy_node(view, old)?;
            } else {
                return Err(hr::STG_E_FILEALREADYEXISTS);
            }
        }
        let n = self.views.add(view, Meta::new(name, kind, now))?;
        if let Some(old) = converted {
            let c = self.views.add(n, Meta::new(Name::ascii("CONTENTS"), Kind::Stream, now))?;
            self.views.copy_data(old, c)?;
            self.destroy_node(view, old)?;
        }
        self.modified(view, now);
        Ok((self.enter(Some(i), n, mode, kind)?, converted.is_some()))
    }

    fn modified(&mut self, view: Node, now: u64) {
        let meta = Meta { mtime: now, ..self.views.meta(view) };
        self.views.set_meta(view, meta);
    }

    /// Remove `n` from the storage at `view`; its open instances end.
    fn destroy_node(&mut self, view: Node, n: Node) -> Result<()> {
        for k in 0..self.open.len() {
            if self.open[k].as_ref().is_some_and(|o| !o.reverted && o.node == n && o.parent.is_some()) {
                self.end_below(k);
                self.end(k);
            }
        }
        self.views.remove(view, n)
    }

    pub fn destroy(&mut self, i: usize, name: &[u16], now: u64) -> Result<()> {
        let view = self.changing(i)?;
        let n = self.element(view, &Name::new(name)?, None)?;
        self.destroy_node(view, n)?;
        self.modified(view, now);
        Ok(())
    }

    pub fn rename(&mut self, i: usize, old: &[u16], new: &[u16], now: u64) -> Result<()> {
        let view = self.changing(i)?;
        let new = Name::new(new)?;
        let n = self.element(view, &Name::new(old)?, None)?;
        match self.views.find(view, &new)? {
            // Not `STG_E_FILEALREADYEXISTS` (run r1).
            Some(other) if other != n => return Err(hr::STG_E_ACCESSDENIED),
            // An open element cannot be renamed (Learn).
            _ if self.is_open(n) => return Err(hr::STG_E_ACCESSDENIED),
            _ => {}
        }
        self.views.rename(view, n, new);
        self.modified(view, now);
        Ok(())
    }

    /// `SetElementTimes`: of element `name`, or of the storage itself.
    pub fn set_times(&mut self, i: usize, name: Option<&[u16]>, ctime: Option<u64>, mtime: Option<u64>) -> Result<()> {
        let view = self.changing(i)?;
        let n = match name {
            Some(name) => self.element(view, &Name::new(name)?, None)?,
            None => view,
        };
        let mut meta = self.views.meta(n);
        // A stream has no times ([MS-CFB] 2.6.1).
        if meta.kind == Kind::Storage {
            meta.ctime = ctime.unwrap_or(meta.ctime);
            meta.mtime = mtime.unwrap_or(meta.mtime);
            self.views.set_meta(n, meta);
        }
        Ok(())
    }

    pub fn set_class(&mut self, i: usize, clsid: [u8; 16]) -> Result<()> {
        let view = self.changing(i)?;
        let meta = Meta { clsid, ..self.views.meta(view) };
        self.views.set_meta(view, meta);
        Ok(())
    }

    pub fn set_state(&mut self, i: usize, bits: u32, mask: u32) -> Result<()> {
        let view = self.changing(i)?;
        let meta = self.views.meta(view);
        self.views.set_meta(view, Meta { state: meta.state & !mask | bits & mask, ..meta });
        Ok(())
    }

    /// `Stat` of `i` itself.
    pub fn stat(&self, i: usize) -> Result<Stat> {
        let o = self.get(i)?;
        let mut meta = self.views.meta(o.view);
        meta.name = self.views.meta(o.node).name;
        let size = if o.kind == Kind::Stream { self.views.size(o.node) } else { 0 };
        Ok(Stat { meta, size, mode: o.mode })
    }

    /// Element `k` of storage `i`, in the order of the names; `None` past
    /// the last.
    pub fn nth(&mut self, i: usize, k: usize) -> Result<Option<Stat>> {
        let view = self.storage(i)?;
        let ids = self.views.children(view)?;
        let Some(&id) = ids.get(k) else { return Ok(None) };
        let n = Node { level: view.level, id };
        let meta = self.views.meta(n);
        let size = if meta.kind == Kind::Stream { self.views.size(n) } else { 0 };
        Ok(Some(Stat { meta, size, mode: 0 }))
    }

    /// Open element `name` of storage `i` to copy from it, whether it is
    /// open already or not.
    pub fn peek(&mut self, i: usize, name: &Name) -> Result<usize> {
        let view = self.storage(i)?;
        let n = self.element(view, name, None)?;
        let kind = self.views.meta(n).kind;
        let k = self.enter(Some(i), n, STGM_READ | STGM_SHARE_EXCLUSIVE, kind)?;
        Ok(k)
    }

    /// Whether an element of storage `i` with this name is open.
    pub fn is_element_open(&mut self, i: usize, name: &Name) -> Result<bool> {
        let view = self.storage(i)?;
        let n = self.element(view, name, None)?;
        Ok(self.is_open(n))
    }

    /// Whether `k` is `i`, or was opened from it (from an element of it).
    pub fn is_within(&self, k: usize, i: usize) -> bool {
        let mut up = Some(k);
        while let Some(k) = up {
            if k == i {
                return true;
            }
            up = self.open.get(k).and_then(|o| o.as_ref()?.parent);
        }
        false
    }

    /// `Commit` of storage or stream `i`. In direct mode only the root's
    /// does something: it writes the tables.
    pub fn commit(&mut self, i: usize, flags: u32) -> Result<()> {
        let o = self.get(i)?;
        if flags & !STGC_ALL != 0 {
            return Err(hr::STG_E_INVALIDFLAG);
        }
        let (kind, view, node, root) = (o.kind, o.view, o.node, o.parent.is_none());
        if kind == Kind::Stream {
            return Ok(());
        }
        if view == node {
            return if root && writes(o.mode) { self.views.file.flush(flags & STGC_TO_CACHE != 0) } else { Ok(()) };
        }
        if !writes(o.mode) {
            return Err(hr::STG_E_ACCESSDENIED);
        }
        if !root {
            return self.views.commit(view.level);
        }
        let how = Save {
            only_if_current: flags & STGC_ONLYIFCURRENT != 0,
            to_cache: flags & STGC_TO_CACHE != 0,
            consolidate: flags & STGC_CONSOLIDATE != 0,
        };
        self.views.save(view.level, how)
    }

    /// `IRootStorage::SwitchToFile`: go on in `new`, an empty byte array,
    /// with the contents as last committed. What a transaction has not
    /// committed stays uncommitted.
    pub fn switch_to(&mut self, new: B) -> Result<()> {
        let o = self.get(ROOT)?;
        if o.view == o.node && writes(o.mode) {
            self.views.file.flush(false)?;
        }
        self.views.file.switch_to(new)
    }

    /// `Revert`: a transacted storage forgets its changes and ends what was
    /// opened from it; nothing in direct mode.
    pub fn revert(&mut self, i: usize) -> Result<()> {
        let o = self.get(i)?;
        let (view, node) = (o.view, o.node);
        if view == node || o.kind == Kind::Stream {
            return Ok(());
        }
        self.end_below(i);
        self.views.revert(view.level)
    }

    /// `StgOpenStorage`'s excluded elements: emptied.
    pub fn empty(&mut self, i: usize, name: &[u16]) -> Result<()> {
        let view = self.changing(i)?;
        let Some(n) = self.views.find(view, &Name::new(name)?)? else { return Ok(()) };
        if self.views.meta(n).kind == Kind::Stream {
            return self.views.set_size(n, 0);
        }
        for id in self.views.children(n)? {
            self.views.remove(n, Node { level: n.level, id })?;
        }
        Ok(())
    }

    fn stream(&self, i: usize, write: bool) -> Result<Node> {
        let o = self.get(i)?;
        if o.kind != Kind::Stream || !(if write { writes(o.mode) } else { reads(o.mode) }) {
            return Err(hr::STG_E_ACCESSDENIED);
        }
        Ok(o.node)
    }

    pub fn size(&self, i: usize) -> Result<u64> {
        Ok(self.views.size(self.get(i)?.node))
    }

    pub fn read(&mut self, i: usize, at: u64, buf: &mut [u8]) -> Result<usize> {
        let n = self.stream(i, false)?;
        self.views.read(n, at, buf)
    }

    pub fn write(&mut self, i: usize, at: u64, data: &[u8]) -> Result<()> {
        let n = self.stream(i, true)?;
        self.views.write(n, at, data)
    }

    pub fn set_size(&mut self, i: usize, size: u64) -> Result<()> {
        let n = self.stream(i, true)?;
        self.views.set_size(n, size)
    }

    /// The allocator the document's own state is in.
    pub fn allocator(&self) -> &A {
        &self.a
    }
}
