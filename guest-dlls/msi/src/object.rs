//! The objects behind the `MSIHANDLE`s, and the table that has them (D1350).
//!
//! A function locks the table, takes what it needs and lets go:
//! `let package = OBJECTS.lock().database(h)?.clone();`. Nothing reads or
//! writes the program's memory, calls the host or waits while the table is
//! locked. So what comes out of an object to be dropped leaves the lock first:
//! a [`View`] and the last [`Package`] tell the host.

use alloc::vec::Vec;

use guest_common::sync::SpinLock;
use nt_types::msi::op;

use crate::handle::MsiHandle;
use crate::host::{self, Bytes, Columns, Package, Summary};
use crate::imports::{self as k, ProcessHeap};
use crate::ptr::GuestPtr;
use crate::session::Install;
use crate::text::{self, Wide};
use crate::{
    ERROR_FUNCTION_FAILED, ERROR_INVALID_DATATYPE, ERROR_INVALID_HANDLE, ERROR_INVALID_PARAMETER, ERROR_NO_MORE_ITEMS,
    ERROR_NOT_ENOUGH_MEMORY, MSI_NULL_INTEGER,
};

/// The live handles one process may hold.
pub(crate) const SLOTS: usize = 4096;

// ---------------------------------------------------------------- records

/// One field of a record.
pub(crate) enum Field {
    Null,
    Int(i32),
    Str(Wide),
    Stream(Stream),
}

/// A stream column's value: the package's stream of that name, read from `at`
/// on by `MsiRecordReadStream`.
pub(crate) struct Stream {
    pub(crate) package: Package,
    pub(crate) name: Bytes,
    pub(crate) at: u64,
}

/// A record: field 0, then fields 1 to its count.
pub(crate) struct Record {
    fields: Vec<Field, ProcessHeap>,
}

impl Record {
    /// A record of `count` null fields, field 0 not counted.
    pub(crate) fn new(count: u32) -> Result<Record, u32> {
        let mut fields = Vec::new_in(ProcessHeap::new());
        fields.try_reserve_exact(count as usize + 1).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
        fields.resize_with(count as usize + 1, || Field::Null);
        Ok(Record { fields })
    }

    pub(crate) fn count(&self) -> u32 {
        self.fields.len() as u32 - 1
    }

    /// Field `i`, `None` past the count.
    pub(crate) fn get(&self, i: u32) -> Option<&Field> {
        self.fields.get(i as usize)
    }

    /// Whether field `i` is null or past the count.
    pub(crate) fn is_null(&self, i: u32) -> bool {
        matches!(self.get(i), None | Some(Field::Null))
    }

    /// Put `value` in field `i`: what was there, for the caller to drop once
    /// the table is unlocked. A field past the count is
    /// `ERROR_INVALID_PARAMETER`.
    pub(crate) fn set(&mut self, i: u32, value: Field) -> Result<Field, u32> {
        let field = self.fields.get_mut(i as usize).ok_or(ERROR_INVALID_PARAMETER)?;
        Ok(core::mem::replace(field, value))
    }

    /// Make every field null. The package of its streams comes back, one for
    /// all (they are of one row), so that the last one drops outside the lock.
    pub(crate) fn clear(&mut self) -> Option<Package> {
        let package = self.fields.iter().find_map(|f| match f {
            Field::Stream(s) => Some(s.package.clone()),
            _ => None,
        });
        self.fields.fill_with(|| Field::Null);
        package
    }

    /// Field `i` as an integer: a string field's integer value, else
    /// `MSI_NULL_INTEGER` (Learn).
    pub(crate) fn integer(&self, i: u32) -> i32 {
        match self.get(i) {
            Some(Field::Int(n)) => *n,
            Some(Field::Str(w)) => parse_int(w).unwrap_or(MSI_NULL_INTEGER),
            _ => MSI_NULL_INTEGER,
        }
    }

    /// Field `i`'s text: a string as it is, an integer in decimal, null and a
    /// field past the count empty; a stream `ERROR_INVALID_DATATYPE`
    /// (inferred).
    pub(crate) fn text(&self, i: u32) -> Result<Wide, u32> {
        match self.get(i) {
            None | Some(Field::Null) => Ok(text::wide()),
            Some(Field::Str(w)) => text::copy(w).ok_or(ERROR_NOT_ENOUGH_MEMORY),
            Some(Field::Int(n)) => text::decimal(*n).ok_or(ERROR_NOT_ENOUGH_MEMORY),
            Some(Field::Stream(_)) => Err(ERROR_INVALID_DATATYPE),
        }
    }

    /// The stream in field `i`.
    pub(crate) fn stream(&mut self, i: u32) -> Result<&mut Stream, u32> {
        match self.fields.get_mut(i as usize) {
            Some(Field::Stream(s)) => Ok(s),
            _ => Err(ERROR_INVALID_DATATYPE),
        }
    }
}

/// The integer a string field holds: optional sign, then decimal digits
/// only, within `i32` (inferred).
fn parse_int(w: &[u16]) -> Option<i32> {
    let (negative, digits) = match w.first() {
        Some(&c) if c == u16::from(b'-') => (true, &w[1..]),
        Some(&c) if c == u16::from(b'+') => (false, &w[1..]),
        _ => (false, w),
    };
    if digits.is_empty() {
        return None;
    }
    let mut n: i64 = 0;
    for &c in digits {
        let d = c.checked_sub(u16::from(b'0')).filter(|d| *d <= 9)?;
        n = n * 10 + i64::from(d);
        if n > i64::from(u32::MAX) {
            return None;
        }
    }
    i32::try_from(if negative { -n } else { n }).ok()
}

// ------------------------------------------------------------------ views

/// A view that the host prepared; dropping it ends the host's side.
pub(crate) struct View {
    pub(crate) package: Package,
    /// The host's id of it, in the package.
    pub(crate) id: u32,
    pub(crate) markers: u32,
    pub(crate) columns: Columns,
    pub(crate) state: ViewState,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ViewState {
    Prepared,
    /// Executed: `total` rows, `next` the next to fetch.
    Executed {
        total: u32,
        next: u32,
    },
}

/// A row that one `MsiViewFetch` has to itself.
pub(crate) struct Row {
    pub(crate) package: Package,
    pub(crate) view: u32,
    pub(crate) index: u32,
    pub(crate) columns: u32,
}

impl View {
    /// Take the next row: no other call gets it (D1350). `ERROR_NO_MORE_ITEMS`
    /// after the last, `ERROR_FUNCTION_FAILED` when not executed.
    pub(crate) fn take_row(&mut self) -> Result<Row, u32> {
        let ViewState::Executed { total, next } = &mut self.state else { return Err(ERROR_FUNCTION_FAILED) };
        if *next >= *total {
            return Err(ERROR_NO_MORE_ITEMS);
        }
        let index = *next;
        *next += 1;
        Ok(Row { package: self.package.clone(), view: self.id, index, columns: self.columns.count })
    }

    /// Give back a row that was not fetched, unless another call went on.
    pub(crate) fn put_back(&mut self, row: &Row) {
        if let ViewState::Executed { next, .. } = &mut self.state
            && *next == row.index + 1
        {
            *next = row.index;
        }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // The view's host state goes even while the package stays.
        let _ = self.package.call(op::FINISH, &self.id.to_le_bytes(), host::OUTCOME_ONLY);
    }
}

// --------------------------------------------------------------- sessions

/// A DLL custom action's `hInstall` (D930), or a session that a program
/// opened (D1198).
pub(crate) struct Session {
    /// The package it is over; none in a custom action server that could not
    /// open it.
    pub(crate) package: Option<Package>,
    pub(crate) state: SessionState,
    /// The package's path, for a session of `MsiOpenPackage`.
    pub(crate) opened: Option<Bytes>,
}

pub(crate) enum SessionState {
    /// The install's properties, tables and costing; none while an action
    /// runs in a session that a program opened.
    Here(Option<Install>),
    /// They are the installing process's, which `server` asks (D1151).
    Installer,
}

impl Session {
    /// Whether `MsiCloseHandle` ends it: a custom action's ends when the
    /// action returns (D930), a program's own is kept while an action runs in
    /// it.
    fn closes_by_handle(&self) -> bool {
        self.opened.is_some() && !matches!(self.state, SessionState::Here(None))
    }

    /// The state, if it is here.
    pub(crate) fn here(&mut self) -> Result<&mut Install, u32> {
        match &mut self.state {
            SessionState::Here(Some(state)) => Ok(state),
            _ => Err(ERROR_INVALID_HANDLE),
        }
    }
}

// ---------------------------------------------------------------- the table

pub(crate) enum Object {
    Database(Package),
    View(View),
    Record(Record),
    Summary(Summary),
    Session(Session),
}

impl Object {
    fn closes_by_handle(&self) -> bool {
        match self {
            Object::Session(session) => session.closes_by_handle(),
            _ => true,
        }
    }
}

/// A live handle.
struct Slot {
    /// The thread that made it: `MsiCloseAllHandles` closes that thread's.
    thread: u32,
    object: Object,
}

/// The live objects, by slot. A lookup is for one kind of object: another
/// kind's handle is `ERROR_INVALID_HANDLE`, as one that is not live is.
pub(crate) struct Objects([Option<Slot>; SLOTS]);

pub(crate) static OBJECTS: SpinLock<Objects> = SpinLock::new(Objects([const { None }; SLOTS]));

impl Objects {
    fn slot(&mut self, h: MsiHandle) -> Option<&mut Option<Slot>> {
        self.0.get_mut(h.slot()?)
    }

    fn get(&mut self, h: MsiHandle) -> Option<&mut Object> {
        self.slot(h)?.as_mut().map(|slot| &mut slot.object)
    }

    /// The package behind a database handle.
    pub(crate) fn database(&mut self, h: MsiHandle) -> Result<&Package, u32> {
        match self.get(h) {
            Some(Object::Database(p)) => Ok(p),
            _ => Err(ERROR_INVALID_HANDLE),
        }
    }

    pub(crate) fn view(&mut self, h: MsiHandle) -> Result<&mut View, u32> {
        match self.get(h) {
            Some(Object::View(v)) => Ok(v),
            _ => Err(ERROR_INVALID_HANDLE),
        }
    }

    pub(crate) fn record(&mut self, h: MsiHandle) -> Result<&mut Record, u32> {
        match self.get(h) {
            Some(Object::Record(r)) => Ok(r),
            _ => Err(ERROR_INVALID_HANDLE),
        }
    }

    pub(crate) fn summary(&mut self, h: MsiHandle) -> Result<&Summary, u32> {
        match self.get(h) {
            Some(Object::Summary(s)) => Ok(s),
            _ => Err(ERROR_INVALID_HANDLE),
        }
    }

    pub(crate) fn session(&mut self, h: MsiHandle) -> Result<&mut Session, u32> {
        match self.get(h) {
            Some(Object::Session(s)) => Ok(s),
            _ => Err(ERROR_INVALID_HANDLE),
        }
    }
}

/// Register `o`: its handle, or `ERROR_NOT_ENOUGH_MEMORY` when the table is
/// full.
pub(crate) fn insert(o: Object) -> Result<MsiHandle, u32> {
    // Dropped, if it is still here, after the lock.
    let mut slot = Some(Slot { thread: k::GetCurrentThreadId(), object: o });
    let mut objects = OBJECTS.lock();
    match objects.0.iter().position(Option::is_none) {
        Some(i) => {
            objects.0[i] = slot.take();
            Ok(MsiHandle::of_slot(i))
        }
        None => Err(ERROR_NOT_ENOUGH_MEMORY),
    }
}

/// Register `o` and write its handle to `out`.
pub(crate) fn hand_out(o: Object, out: GuestPtr<MsiHandle>) -> Result<(), u32> {
    let h = insert(o)?;
    out.write(h);
    Ok(())
}

/// Close handle `h`. A session that does not close by handle stays, and that
/// is success.
pub(crate) fn close(h: MsiHandle) -> Result<(), u32> {
    let closed = {
        let mut objects = OBJECTS.lock();
        let slot = objects.slot(h).ok_or(ERROR_INVALID_HANDLE)?;
        if slot.as_ref().ok_or(ERROR_INVALID_HANDLE)?.object.closes_by_handle() { slot.take() } else { None }
    };
    drop(closed);
    Ok(())
}

/// Close every handle that this thread made; how many there were.
pub(crate) fn close_own() -> u32 {
    let thread = k::GetCurrentThreadId();
    let mut count = 0;
    for i in 0..SLOTS {
        let closed = OBJECTS.lock().0[i].take_if(|slot| slot.thread == thread && slot.object.closes_by_handle());
        count += u32::from(closed.is_some());
    }
    count
}

/// End session `h`, whatever it is.
pub(crate) fn close_session(h: MsiHandle) -> Option<Session> {
    let mut objects = OBJECTS.lock();
    objects.session(h).ok()?;
    match objects.slot(h)?.take() {
        Some(Slot { object: Object::Session(s), .. }) => Some(s),
        _ => None,
    }
}
