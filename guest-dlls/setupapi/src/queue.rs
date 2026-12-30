//! File queues: the deletions, renamings and copies of an installation, done in
//! that order, each told to a function of the program's (Learn, "File Queues"
//! and "Notifications").
//!
//! The source of a copy is a file under the root the caller names; one that is
//! not there is taken out of the cabinet its disk names. Not here
//! (`docs/status.md`): files compressed on their own (`name.dl_`),
//! `SPFILENOTIFY_NEEDMEDIA` and a copy put off to the next start.

use alloc::vec::Vec;

use guest_common::hwnd::Hwnd;
use guest_common::win32::Win32;
use inf::copy::style;
use nt_types::abi::FilePaths;

use crate::cabinet::{self, Callback, Context, Param};
use crate::error::{Error, bool_of, done, or};
use crate::files::{self, Temporary};
use crate::imports::{self as k, ProcessHeap, RwLock};
use crate::ptr::{FnPtr, GuestFn, GuestPtr, start_of, start_of_mut};
use crate::table::{Shared, Table};
use crate::text::{BACKSLASH, Chars};
use crate::units::{Text, Units, Width, path, wanted, z};

guest_common::handle_types! {
    /// An `HSPFILEQ`.
    HQueue;
}

impl HQueue {
    /// `INVALID_HANDLE_VALUE`.
    const INVALID: HQueue = HQueue::new(Param::MAX);

    pub fn queue(self) -> Result<Shared<Queue>, Error> {
        QUEUES.get(self.wide()) // raw-address: the table is kept by the handle's number
    }
}

static QUEUES: Table<Queue> = Table::new();

/// `SPFILENOTIFY_*`.
mod tell {
    pub const START_QUEUE: u32 = 0x1;
    pub const END_QUEUE: u32 = 0x2;
    pub const START_SUBQUEUE: u32 = 0x3;
    pub const END_SUBQUEUE: u32 = 0x4;
    /// Each kind's start, end and error follow each other.
    pub const START_DELETE: u32 = 0x5;
    pub const DELETE_ERROR: u32 = 0x7;
    pub const START_RENAME: u32 = 0x8;
    pub const RENAME_ERROR: u32 = 0xA;
    pub const START_COPY: u32 = 0xB;
    pub const COPY_ERROR: u32 = 0xD;
    pub const TARGET_EXISTS: u32 = 0x2_0000;
    pub const TARGET_NEWER: u32 = 0x4_0000;
}

/// `FILEOP_*`: the kinds, and the answers.
const COPY: u32 = 0;
const RENAME: u32 = 1;
const DELETE: u32 = 2;
const ABORT: u32 = 0;
const DO_IT: u32 = 1;
const SKIP: u32 = 2;
const NEW_PATH: u32 = 4;

/// One file's operation.
pub struct Op {
    kind: u32,
    target: Units,
    /// What is copied or renamed; empty for a deletion.
    source: Units,
    /// The cabinet that has the source if there is no such file.
    cabinet: Option<Units>,
    style: u32,
}

pub struct Queue(RwLock<Vec<Op, ProcessHeap>>);

impl Queue {
    pub fn new() -> Queue {
        Queue(RwLock::new(Vec::new_in(ProcessHeap::new())))
    }

    fn push(&self, op: Op) -> Result<(), Error> {
        let mut ops = self.0.write();
        ops.try_reserve(1).map_err(|_| Error::NotEnoughMemory)?;
        ops.push(op);
        Ok(())
    }

    pub fn delete(&self, target: Units) -> Result<(), Error> {
        self.push(Op { kind: DELETE, target, source: crate::units::empty(), cabinet: None, style: 0 })
    }

    pub fn rename(&self, source: Units, target: Units) -> Result<(), Error> {
        self.push(Op { kind: RENAME, target, source, cabinet: None, style: 0 })
    }

    pub fn copy(&self, source: Units, cabinet: Option<Units>, target: Units, style: u32) -> Result<(), Error> {
        self.push(Op { kind: COPY, target, source, cabinet, style })
    }

    /// Do all of it. The queue is empty afterwards, however it went.
    pub fn commit(&self, owner: Hwnd, listener: &Listener) -> Result<(), Error> {
        let mut queued = self.0.write();
        let ops = core::mem::replace(&mut *queued, Vec::new_in(ProcessHeap::new()));
        // The program's function may use the queue.
        drop(queued);
        let owner = nt_types::narrow(owner.wide()); // raw-address: a parameter is a number
        if listener.tell(tell::START_QUEUE, owner, 0) == 0 {
            return Err(Error::last());
        }
        let all = [DELETE, RENAME, COPY].into_iter().try_for_each(|kind| {
            let n = ops.iter().filter(|op| op.kind == kind).count();
            if n == 0 {
                return Ok(());
            }
            if listener.tell(tell::START_SUBQUEUE, kind as Param, n as Param) == ABORT {
                return Err(Error::Cancelled);
            }
            let r = ops.iter().filter(|op| op.kind == kind).try_for_each(|op| op.run(listener));
            listener.tell(tell::END_SUBQUEUE, kind as Param, 0);
            r
        });
        listener.tell(tell::END_QUEUE, all.is_ok() as Param, 0);
        all
    }
}

/// The program's function, its context and the width of its texts.
pub struct Listener {
    pub callback: GuestFn<Callback>,
    pub context: GuestPtr<Context>,
    pub width: Width,
}

impl Listener {
    fn tell(&self, what: u32, one: Param, two: Param) -> u32 {
        self.callback.call((self.context, what, one, two))
    }

    /// Tell of an operation's files.
    fn files(&self, what: u32, op: &Op, source: &[u16], error: u32, two: Param) -> Result<u32, Error> {
        let target = Text::new(&op.target, self.width)?;
        let source = if source.is_empty() { None } else { Some(Text::new(source, self.width)?) };
        let source = source.as_ref().map_or(0, Text::arg);
        let mut paths = FilePaths { target: target.arg(), source, error, flags: op.style };
        Ok(self.tell(what, GuestPtr::of(&mut paths).arg(), two))
    }
}

/// A source out of its cabinet, or why it did not come; `None` if it was not
/// needed in front of its copy.
type Taken = Option<Result<Temporary, Error>>;

/// The file's name in a path.
fn name_of(path: &[u16]) -> &[u16] {
    &path[path.iter().rposition(|&u| u == BACKSLASH).map_or(0, |i| i + 1)..]
}

/// `MAX_PATH`.
const PATH_ROOM: usize = 260;

impl Op {
    fn run(&self, listener: &Listener) -> Result<(), Error> {
        let start = match self.kind {
            DELETE => tell::START_DELETE,
            RENAME => tell::START_RENAME,
            _ => tell::START_COPY,
        };
        let mut source = crate::units::join(&[&self.source])?;
        let taken = if self.kind == COPY { self.taken(&source)? } else { None };
        if self.kind == COPY && !self.wanted(&source, &taken, listener)? {
            return Ok(());
        }
        match listener.files(start, self, &source, 0, self.kind as Param)? {
            DO_IT => {}
            SKIP => return Ok(()),
            _ => return Err(Error::Cancelled),
        }
        let result = loop {
            let Err(e) = self.once(&source, &taken) else { break Ok(()) };
            // The folder the program may name for the source.
            let mut folder = [0u16; PATH_ROOM];
            let at = start_of_mut(&mut folder);
            match listener.files(start + 2, self, &source, e.code(), at.arg())? {
                DO_IT => {}
                SKIP => break Ok(()),
                NEW_PATH if self.kind == COPY => {
                    folder[PATH_ROOM - 1] = 0;
                    let folder = match listener.width {
                        Width::Ansi => wanted(Chars::Ansi(start_of(&folder).cast()))?,
                        Width::Wide => wanted(Chars::Wide(start_of(&folder)))?,
                    };
                    source = path(&folder, name_of(&source))?;
                }
                _ => break Err(e),
            }
        };
        let code = result.map_or_else(Error::code, |()| 0);
        listener.files(start + 1, self, &source, code, 0)?;
        result
    }

    /// Does the copy's style compare the versions of its two files?
    fn compares(&self) -> bool {
        self.style & (style::NEWER | style::NEWER_ONLY | style::FORCE_NEWER) != 0
    }

    /// Take a source that is still in its cabinet out of it, if its version is
    /// asked for. That one cannot be taken is told of when it is copied: its
    /// version is not known, and nothing is written over.
    fn taken(&self, source: &[u16]) -> Result<Taken, Error> {
        let Some(cabinet) = self.cabinet.as_ref().filter(|_| self.compares()) else { return Ok(None) };
        if files::exists(source)? || !files::exists(&self.target)? {
            return Ok(None);
        }
        let take = |to: Temporary| cabinet::extract(cabinet, name_of(source), to.name()).map(|()| to);
        Ok(Some(Temporary::new().and_then(take)))
    }

    /// Does the copy's style want this file copied (Learn, `SP_COPY_*`)? `taken`
    /// is the source, out of its cabinet.
    fn wanted(&self, source: &[u16], taken: &Taken, listener: &Listener) -> Result<bool, Error> {
        let has = |bits: u32| self.style & bits != 0;
        if !files::exists(&self.target)? {
            return Ok(!has(style::REPLACEONLY));
        }
        if has(style::FORCE_NOOVERWRITE) {
            return Ok(false);
        }
        if has(style::NOOVERWRITE) && listener.files(tell::TARGET_EXISTS, self, source, 0, 0)? == 0 {
            return Ok(false);
        }
        let from = match taken {
            Some(Ok(taken)) => taken.name(),
            _ => source,
        };
        // A source that is nowhere goes on to its copy, which says so.
        if self.compares()
            && files::exists(from)?
            && let Some(there) = files::version(&self.target)?
        {
            // A source without a version is older than any.
            let new = files::version(from)?.unwrap_or(0);
            let older = if has(style::NEWER_ONLY) { new <= there } else { new < there };
            if older {
                return Ok(!has(style::FORCE_NEWER) && listener.files(tell::TARGET_NEWER, self, source, 0, 0)? != 0);
            }
        }
        Ok(true)
    }

    fn once(&self, source: &[u16], taken: &Taken) -> Result<(), Error> {
        const REPLACE: u32 = 1;
        const NORMAL: u32 = 0x80;
        let target = z(&self.target)?;
        match self.kind {
            DELETE => {
                k::SetFileAttributesW(start_of(&target), NORMAL);
                done(k::DeleteFileW(start_of(&target)))
            }
            RENAME => done(k::MoveFileExW(start_of(&z(source)?), start_of(&target), REPLACE)),
            _ => {
                files::make_folder_of(&self.target)?;
                // A read-only file is written over as well.
                k::SetFileAttributesW(start_of(&target), NORMAL);
                let copy = |from: &[u16]| done(k::CopyFileW(start_of(&z(from)?), start_of(&target), 0));
                match (&self.cabinet, taken) {
                    _ if files::exists(source)? => copy(source)?,
                    (_, Some(taken)) => copy(taken.as_ref().map_err(|e| *e)?.name())?,
                    (Some(cabinet), None) => cabinet::extract(cabinet, name_of(source), &self.target)?,
                    (None, None) => copy(source)?,
                }
                if self.style & style::DELETESOURCE != 0 {
                    k::DeleteFileW(start_of(&z(source)?));
                }
                Ok(())
            }
        }
    }
}

/// `HSPFILEQ SetupOpenFileQueue(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn SetupOpenFileQueue() -> HQueue {
    or(QUEUES.insert(Queue::new()).map(|n| HQueue::from_wide(n.into())), HQueue::INVALID)
}

/// `BOOL SetupCloseFileQueue(HSPFILEQ)`: what was not committed is not done.
#[unsafe(no_mangle)]
pub extern "system" fn SetupCloseFileQueue(queue: HQueue) -> u32 {
    bool_of(QUEUES.remove(queue.wide())) // raw-address: the table is kept by the handle's number
}

fn commit(owner: Hwnd, queue: HQueue, callback: FnPtr<Callback>, context: GuestPtr<Context>, width: Width) -> u32 {
    let callback = callback.get().ok_or(Error::InvalidParameter);
    let queue = callback.and_then(|callback| Ok((queue.queue()?, Listener { callback, context, width })));
    bool_of(queue.and_then(|(queue, listener)| queue.commit(owner, &listener)))
}

/// `BOOL SetupCommitFileQueueW(HWND Owner, HSPFILEQ, PSP_FILE_CALLBACK_W,
/// PVOID Context)`
#[unsafe(no_mangle)]
pub extern "system" fn SetupCommitFileQueueW(
    owner: Hwnd,
    queue: HQueue,
    callback: FnPtr<Callback>,
    context: GuestPtr<Context>,
) -> u32 {
    commit(owner, queue, callback, context, Width::Wide)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetupCommitFileQueueA(
    owner: Hwnd,
    queue: HQueue,
    callback: FnPtr<Callback>,
    context: GuestPtr<Context>,
) -> u32 {
    commit(owner, queue, callback, context, Width::Ansi)
}

/// What `SetupInitDefaultQueueCallback` gives: that it is there says all, since
/// the default callback shows no window here.
static CONTEXT: [u32; 1] = [0];

/// `PVOID SetupInitDefaultQueueCallback(HWND OwnerWindow)`
#[unsafe(no_mangle)]
pub extern "system" fn SetupInitDefaultQueueCallback(_owner: Hwnd) -> GuestPtr<u32> {
    start_of(&CONTEXT)
}

/// `PVOID SetupInitDefaultQueueCallbackEx(HWND OwnerWindow, HWND
/// AlternateProgressWindow, UINT ProgressMessage, DWORD, PVOID)`
#[unsafe(no_mangle)]
pub extern "system" fn SetupInitDefaultQueueCallbackEx(
    _owner: Hwnd,
    _progress: Hwnd,
    _message: u32,
    _reserved1: u32,
    _reserved2: GuestPtr<Context>,
) -> GuestPtr<u32> {
    start_of(&CONTEXT)
}

/// `VOID SetupTermDefaultQueueCallback(PVOID Context)`
#[unsafe(no_mangle)]
pub extern "system" fn SetupTermDefaultQueueCallback(_context: GuestPtr<Context>) {}

/// The default answers. Windows shows its progress and asks the user about
/// errors and older files; here an error ends the queue, but for a file to
/// delete that is not there, and a newer or protected target stays.
fn answer(what: u32, one: Param) -> u32 {
    const FILE_NOT_FOUND: u32 = 2;
    const PATH_NOT_FOUND: u32 = 3;
    match what {
        tell::START_QUEUE | tell::START_SUBQUEUE => 1,
        tell::START_DELETE | tell::START_RENAME | tell::START_COPY => DO_IT,
        tell::DELETE_ERROR | tell::RENAME_ERROR | tell::COPY_ERROR => {
            let paths = GuestPtr::<FilePaths>::new(nt_types::wide(one)); // raw-address: the parameter is a pointer in these
            let error = if paths.is_null() { 0 } else { paths.read().error };
            if what != tell::COPY_ERROR && matches!(error, FILE_NOT_FOUND | PATH_NOT_FOUND) {
                return SKIP;
            }
            crate::ptr::set_last_error(Win32(error).0);
            ABORT
        }
        _ => 0,
    }
}

/// `UINT SetupDefaultQueueCallbackW(PVOID Context, UINT Notification, UINT_PTR
/// Param1, UINT_PTR Param2)`
#[unsafe(no_mangle)]
pub extern "system" fn SetupDefaultQueueCallbackW(
    _context: GuestPtr<Context>,
    what: u32,
    one: Param,
    _two: Param,
) -> u32 {
    answer(what, one)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetupDefaultQueueCallbackA(
    _context: GuestPtr<Context>,
    what: u32,
    one: Param,
    _two: Param,
) -> u32 {
    answer(what, one)
}
