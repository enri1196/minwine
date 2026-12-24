//! Our msi.dll (M11, installer slices 3c and 3d, D921, D924, D927): the
//! read-only database API and the install API, from Microsoft's
//! documentation of each function.
//!
//! A database is a package the host opened (`MinwineMsi`, D921). A view's
//! SQL is parsed, checked and run on the host (D923); this DLL keeps the
//! handles, the records and the view states, and copies strings out with
//! the documented `ERROR_MORE_DATA` protocol. The install API (`install`)
//! runs msi-install over the same package reads (D925, D926, D927), and a
//! program can drive a session itself (`driven`, D1198); every other export
//! is absent (D54).
//!
//! An `MSIHANDLE` is 32 bits, so the handles are small integers of this
//! DLL's own table (one table for databases, views, records and summary
//! information, as on Windows; never 0), not guest-common's address-keyed
//! one.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod driven;
mod host;
mod imports;
mod install;
mod server;
mod session;
mod text;

use alloc::vec::Vec;
use nt_types::Ptr;

use guest_common::ptr::{self, GuestPtr};
use guest_common::sync::SpinLock;
use imports::{self as k, ProcessHeap};
use nt_types::abi::Plain;
use nt_types::msi::{
    ColumnRecord, ExecuteRequest, FetchRequest, RowsHeader, SummaryEntry, SummaryHeader, ValueHeader, ViewHeader,
    column_flags, column_kind, op, reason, value_tag, vt,
};

use host::Bytes;
use text::Wide;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

// Export each function at Windows' ordinal (native run 49670324904, D931):
// rustc would export a `#[no_mangle]` function itself, with an ordinal of
// its own choosing, so each export is an assembly label that jumps to the
// Rust function, and `exports.def`'s `name @N` line exports that label
// (as oleaut32 does, D321). Custom action DLLs import msi.dll by ordinal.
guest_common::own_entry! {
    DllGetVersion => DllGetVersion,
    MsiCloseAllHandles => MsiCloseAllHandles,
    MsiCloseHandle => MsiCloseHandle,
    MsiConfigureProductA => install::MsiConfigureProductA,
    MsiConfigureProductExA => install::MsiConfigureProductExA,
    MsiConfigureProductExW => install::MsiConfigureProductExW,
    MsiConfigureProductW => install::MsiConfigureProductW,
    MsiCreateRecord => MsiCreateRecord,
    MsiDatabaseGetPrimaryKeysA => MsiDatabaseGetPrimaryKeysA,
    MsiDatabaseGetPrimaryKeysW => MsiDatabaseGetPrimaryKeysW,
    MsiDatabaseIsTablePersistentA => MsiDatabaseIsTablePersistentA,
    MsiDatabaseIsTablePersistentW => MsiDatabaseIsTablePersistentW,
    MsiDatabaseOpenViewA => MsiDatabaseOpenViewA,
    MsiDatabaseOpenViewW => MsiDatabaseOpenViewW,
    MsiDoActionA => driven::MsiDoActionA,
    MsiDoActionW => driven::MsiDoActionW,
    MsiEnableLogA => install::MsiEnableLogA,
    MsiEnableLogW => install::MsiEnableLogW,
    MsiEnumProductsA => install::MsiEnumProductsA,
    MsiEnumProductsW => install::MsiEnumProductsW,
    MsiEnumRelatedProductsA => install::MsiEnumRelatedProductsA,
    MsiEnumRelatedProductsW => install::MsiEnumRelatedProductsW,
    MsiEvaluateConditionA => session::MsiEvaluateConditionA,
    MsiEvaluateConditionW => session::MsiEvaluateConditionW,
    MsiFormatRecordA => session::MsiFormatRecordA,
    MsiFormatRecordW => session::MsiFormatRecordW,
    MsiGetActiveDatabase => session::MsiGetActiveDatabase,
    MsiGetComponentStateA => session::MsiGetComponentStateA,
    MsiGetComponentStateW => session::MsiGetComponentStateW,
    MsiGetDatabaseState => MsiGetDatabaseState,
    MsiGetFeatureStateA => session::MsiGetFeatureStateA,
    MsiGetFeatureStateW => session::MsiGetFeatureStateW,
    MsiGetLanguage => session::MsiGetLanguage,
    MsiGetLastErrorRecord => MsiGetLastErrorRecord,
    MsiGetMode => session::MsiGetMode,
    minwine_custom_action => server::minwine_custom_action,
    MsiGetProductInfoA => install::MsiGetProductInfoA,
    MsiGetProductInfoW => install::MsiGetProductInfoW,
    MsiGetPropertyA => session::MsiGetPropertyA,
    MsiGetPropertyW => session::MsiGetPropertyW,
    MsiGetSummaryInformationA => MsiGetSummaryInformationA,
    MsiGetSummaryInformationW => MsiGetSummaryInformationW,
    MsiGetTargetPathA => session::MsiGetTargetPathA,
    MsiGetTargetPathW => session::MsiGetTargetPathW,
    MsiInstallProductA => install::MsiInstallProductA,
    MsiInstallProductW => install::MsiInstallProductW,
    MsiOpenDatabaseA => MsiOpenDatabaseA,
    MsiOpenDatabaseW => MsiOpenDatabaseW,
    MsiOpenPackageA => driven::MsiOpenPackageA,
    MsiOpenPackageW => driven::MsiOpenPackageW,
    MsiProcessMessage => session::MsiProcessMessage,
    MsiQueryProductStateA => install::MsiQueryProductStateA,
    MsiQueryProductStateW => install::MsiQueryProductStateW,
    MsiRecordClearData => MsiRecordClearData,
    MsiRecordDataSize => MsiRecordDataSize,
    MsiRecordGetFieldCount => MsiRecordGetFieldCount,
    MsiRecordGetInteger => MsiRecordGetInteger,
    MsiRecordGetStringA => MsiRecordGetStringA,
    MsiRecordGetStringW => MsiRecordGetStringW,
    MsiRecordIsNull => MsiRecordIsNull,
    MsiRecordReadStream => MsiRecordReadStream,
    MsiRecordSetInteger => MsiRecordSetInteger,
    MsiRecordSetStringA => MsiRecordSetStringA,
    MsiRecordSetStringW => MsiRecordSetStringW,
    MsiSequenceA => driven::MsiSequenceA,
    MsiSequenceW => driven::MsiSequenceW,
    MsiSetExternalUIA => install::MsiSetExternalUIA,
    MsiSetExternalUIW => install::MsiSetExternalUIW,
    MsiSetFeatureStateA => session::MsiSetFeatureStateA,
    MsiSetFeatureStateW => session::MsiSetFeatureStateW,
    MsiSetInternalUI => install::MsiSetInternalUI,
    MsiSetPropertyA => session::MsiSetPropertyA,
    MsiSetPropertyW => session::MsiSetPropertyW,
    MsiSetTargetPathA => session::MsiSetTargetPathA,
    MsiSetTargetPathW => session::MsiSetTargetPathW,
    MsiSummaryInfoGetPropertyA => MsiSummaryInfoGetPropertyA,
    MsiSummaryInfoGetPropertyCount => MsiSummaryInfoGetPropertyCount,
    MsiSummaryInfoGetPropertyW => MsiSummaryInfoGetPropertyW,
    MsiViewClose => MsiViewClose,
    MsiViewExecute => MsiViewExecute,
    MsiViewFetch => MsiViewFetch,
    MsiViewGetColumnInfo => MsiViewGetColumnInfo,
    MsiViewModify => MsiViewModify,
}

guest_common::dll_entry!();

guest_common::explicit_allocators_only!();

// Win32 and Windows Installer errors (Learn, "System Error Codes").
const ERROR_SUCCESS: u32 = 0;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_OPEN_FAILED: u32 = 110;
const ERROR_CALL_NOT_IMPLEMENTED: u32 = 120;
const ERROR_MORE_DATA: u32 = 234;
const ERROR_NO_MORE_ITEMS: u32 = 259;
const ERROR_UNKNOWN_FEATURE: u32 = 1606;
const ERROR_UNKNOWN_COMPONENT: u32 = 1607;
const ERROR_UNKNOWN_PROPERTY: u32 = 1608;
const ERROR_BAD_QUERY_SYNTAX: u32 = 1615;
const ERROR_FUNCTION_FAILED: u32 = 1627;
const ERROR_INVALID_TABLE: u32 = 1628;
const ERROR_INVALID_DATATYPE: u32 = 1804;

/// `HRESULT DllGetVersion(DLLVERSIONINFO *)`: Windows Installer 5.0, as the
/// `VersionMsi` property says (run 49606840429), of build 26100 (inferred:
/// Learn, "Released Versions of Windows Installer", gives each release its
/// Windows' build). 2008's setup programs ask it before they install (D1198).
pub extern "system" fn DllGetVersion(info: Ptr) -> u32 {
    guest_common::dllversion::answer(info, (5, 0, 26100))
}

/// `MsiRecordGetInteger`'s answer for a null or non-integer field.
const MSI_NULL_INTEGER: i32 = i32::MIN;
/// `MSICONDITION`.
const MSICONDITION_TRUE: u32 = 1;
const MSICONDITION_NONE: u32 = 2;
const MSICONDITION_ERROR: u32 = 3;
/// `MSIDBSTATE`.
const MSIDBSTATE_ERROR: i32 = -1;
const MSIDBSTATE_READ: i32 = 0;
/// `MSIMODIFY_INSERT_TEMPORARY`, and the first and last `MSIMODIFY`.
const MSIMODIFY_INSERT_TEMPORARY: i32 = 7;
const MSIMODIFY_SEEK: i32 = -1;
const MSIMODIFY_VALIDATE_DELETE: i32 = 11;
/// `MSICOLINFO`.
const MSICOLINFO_NAMES: u32 = 0;
const MSICOLINFO_TYPES: u32 = 1;
/// The most fields `MsiCreateRecord` makes (Learn: 65535).
const MAX_FIELDS: u32 = 65535;
/// The live handles one process may hold.
const SLOTS: usize = 4096;

/// One field of a record.
enum Field {
    Null,
    Int(i32),
    Str(Wide),
    /// A stream column's value: the package's stream of that name, read
    /// from `at` on by `MsiRecordReadStream`.
    Stream {
        package: u64,
        name: Bytes,
        at: u64,
    },
}

/// A record: field 0, then fields 1 to its count.
struct Record {
    fields: Vec<Field, ProcessHeap>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewState {
    Prepared,
    /// Executed: `total` rows, `next` the next to fetch.
    Executed {
        total: u32,
        next: u32,
    },
}

struct View {
    package: u64,
    id: u32,
    markers: u32,
    /// PREPARE's column records and names.
    columns: Bytes,
    count: u32,
    state: ViewState,
}

enum Object {
    Database {
        package: u64,
    },
    View(View),
    Record(Record),
    /// SUMMARY's answer after its outcome.
    Summary {
        answer: Bytes,
    },
    /// A DLL custom action's `hInstall` (D930): the install's package and,
    /// while the action runs, its state; in a custom action server the
    /// link to the process that has it (D1151). Or a session a program
    /// opened (D1198), with its state except while an action runs.
    Session {
        package: u64,
        state: Option<session::Install>,
        link: Option<server::Link>,
        /// The package's path, for a session of `MsiOpenPackage`.
        opened: Option<Bytes>,
    },
}

impl Object {
    /// The host package this object keeps open.
    fn package(&self) -> Option<u64> {
        match self {
            Object::Database { package } | Object::Session { package, .. } => Some(*package),
            Object::View(v) => Some(v.package),
            Object::Record(_) | Object::Summary { .. } => None,
        }
    }

    /// Whether it keeps `package` open, its record's streams included.
    fn holds(&self, package: u64) -> bool {
        match self {
            Object::Record(r) => {
                r.fields.iter().any(|f| matches!(f, Field::Stream { package: p, .. } if *p == package))
            }
            o => o.package() == Some(package),
        }
    }
}

static OBJECTS: SpinLock<[Option<Object>; SLOTS]> = SpinLock::new([const { None }; SLOTS]);

/// Register `o`; its handle, 0 when the table is full.
fn insert(o: Object) -> u32 {
    let mut slots = OBJECTS.lock();
    match slots.iter().position(Option::is_none) {
        Some(i) => {
            slots[i] = Some(o);
            i as u32 + 1
        }
        None => 0,
    }
}

/// `f` on the object behind `h`; `None` if `h` is not live.
fn with<R>(h: u32, f: impl FnOnce(&mut Object) -> R) -> Option<R> {
    let i = (h as usize).checked_sub(1)?;
    let mut slots = OBJECTS.lock();
    slots.get_mut(i)?.as_mut().map(f)
}

fn with_record<R>(h: u32, f: impl FnOnce(&mut Record) -> R) -> Option<R> {
    with(h, |o| match o {
        Object::Record(r) => Some(f(r)),
        _ => None,
    })
    .flatten()
}

fn database(h: u32) -> Option<u64> {
    with(h, |o| match o {
        Object::Database { package } => Some(*package),
        _ => None,
    })
    .flatten()
}

/// Close handle `h`: drop its object and, when nothing else holds its
/// package, the host's package. False if `h` is not live.
fn close(h: u32) -> bool {
    let Some(i) = (h as usize).checked_sub(1) else { return false };
    let (object, orphan) = {
        let mut slots = OBJECTS.lock();
        // A session closes when its action returns, not by handle (D930);
        // one a program opened, by handle, when no action runs in it.
        if let Some(Some(Object::Session { state, opened, .. })) = slots.get(i)
            && (opened.is_none() || state.is_none())
        {
            return true;
        }
        let Some(object) = slots.get_mut(i).and_then(Option::take) else { return false };
        let mut packages: Vec<u64, ProcessHeap> = Vec::new_in(ProcessHeap::new());
        if let Some(p) = object.package() {
            let _ = packages.try_reserve(1).map(|()| packages.push(p));
        }
        if let Object::Record(r) = &object {
            for f in r.fields.iter() {
                if let Field::Stream { package, .. } = f
                    && !packages.contains(package)
                    && packages.try_reserve(1).is_ok()
                {
                    packages.push(*package);
                }
            }
        }
        packages.retain(|p| !slots.iter().flatten().any(|o| o.holds(*p)));
        (object, packages)
    };
    if let Object::View(v) = &object {
        // The view's host state goes even while the package stays.
        let _ = host::call(v.package, op::FINISH, &v.id.to_le_bytes(), host::OUTCOME_ONLY);
    }
    drop(object);
    for p in orphan {
        let _ = host::call(p, op::CLOSE, &[], host::OUTCOME_ONLY);
    }
    true
}

/// End session `h`: its slot freed, its state back. The install's package
/// stays open: the install holds it.
fn close_session(h: u32) -> Option<session::Install> {
    let i = (h as usize).checked_sub(1)?;
    let mut slots = OBJECTS.lock();
    match slots.get_mut(i)?.take() {
        Some(Object::Session { state, .. }) => state,
        other => {
            slots[i] = other;
            None
        }
    }
}

/// The package of a stream field being replaced, to [`release`] after.
fn stream_package(f: &Field) -> Option<u64> {
    match f {
        Field::Stream { package, .. } => Some(*package),
        _ => None,
    }
}

/// Close the host's `package` when no handle holds it any more.
fn release(package: Option<u64>) {
    let Some(p) = package else { return };
    let held = OBJECTS.lock().iter().flatten().any(|o| o.holds(p));
    if !held {
        let _ = host::call(p, op::CLOSE, &[], host::OUTCOME_ONLY);
    }
}

fn new_record(count: u32) -> Option<Record> {
    let mut fields = Vec::new_in(ProcessHeap::new());
    fields.try_reserve_exact(count as usize + 1).ok()?;
    for _ in 0..=count {
        fields.push(Field::Null);
    }
    Some(Record { fields })
}

/// Store `o` and write its handle to `out`; the error of a full table.
fn hand_out(o: Object, out: GuestPtr<u32>) -> u32 {
    let h = insert(o);
    if h == 0 {
        return ERROR_NOT_ENOUGH_MEMORY;
    }
    out.write(h);
    ERROR_SUCCESS
}

// ---------------------------------------------------------------- handles

/// `UINT MsiCloseHandle(MSIHANDLE hAny)`. Closing 0 succeeds (inferred);
/// any other handle that is not live is `ERROR_INVALID_HANDLE`.
pub extern "system" fn MsiCloseHandle(h: u32) -> u32 {
    if h == 0 || close(h) { ERROR_SUCCESS } else { ERROR_INVALID_HANDLE }
}

/// `UINT MsiCloseAllHandles()`: closes every handle; the number that were
/// open (Learn).
pub extern "system" fn MsiCloseAllHandles() -> u32 {
    let mut n = 0;
    for h in 1..=SLOTS as u32 {
        if close(h) {
            n += 1;
        }
    }
    n
}

// --------------------------------------------------------------- database

/// `MSIDBOPEN_PATCHFILE` in a W call's `szPersist` (`32 /
/// sizeof(WCHAR)`); 32 in an A call's.
const PATCHFILE_W: u64 = 16;
const PATCHFILE_A: u64 = 32;
/// Below this, `szPersist` is a mode, not a pointer (inferred: the modes
/// are 0 to 4, plus the patch flag).
const MODE_LIMIT: u64 = 0x10000;

fn open_database(path: Option<Wide>, persist: u64, patch_flag: u64, out: u64) -> u32 {
    let (Some(path), true) = (path, out != 0) else { return ERROR_INVALID_PARAMETER };
    if persist >= MODE_LIMIT {
        guest_common::log::log(&[b"msi: MsiOpenDatabase to an output file is not implemented (D924)"]);
        return ERROR_CALL_NOT_IMPLEMENTED;
    }
    match persist & !patch_flag {
        0 => {}
        1..=4 => {
            guest_common::log::log(&[b"msi: MsiOpenDatabase opens read-only only (D924); a write mode was asked"]);
            return ERROR_CALL_NOT_IMPLEMENTED;
        }
        _ => return ERROR_INVALID_PARAMETER,
    }
    match host::open(&path) {
        Ok(package) => hand_out(Object::Database { package }, GuestPtr::new(out)),
        Err(e) => e,
    }
}

/// `UINT MsiOpenDatabaseW(LPCWSTR szDatabasePath, LPCWSTR szPersist,
/// MSIHANDLE *phDatabase)`: `MSIDBOPEN_READONLY`, with or without
/// `MSIDBOPEN_PATCHFILE`; every other mode `ERROR_CALL_NOT_IMPLEMENTED`
/// (D924). A file that does not open, or is no package,
/// `ERROR_OPEN_FAILED` (inferred).
pub extern "system" fn MsiOpenDatabaseW(path: Ptr, persist: Ptr, out: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let persist = nt_types::wide(persist);
    let out = nt_types::wide(out);
    open_database(text::wide_in(path), persist, PATCHFILE_W, out)
}

/// `MsiOpenDatabaseA`: [`MsiOpenDatabaseW`] with ANSI strings.
pub extern "system" fn MsiOpenDatabaseA(path: Ptr, persist: Ptr, out: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let persist = nt_types::wide(persist);
    let out = nt_types::wide(out);
    open_database(text::ansi_in(path), persist, PATCHFILE_A, out)
}

/// `MSIDBSTATE MsiGetDatabaseState(MSIHANDLE hDatabase)`: always
/// `MSIDBSTATE_READ`, the database being read-only (D924).
pub extern "system" fn MsiGetDatabaseState(h: u32) -> i32 {
    if database(h).is_some() { MSIDBSTATE_READ } else { MSIDBSTATE_ERROR }
}

/// Table `table`'s columns from the host: the column records and names,
/// or `None` when the package has no such table.
fn table_columns(package: u64, table: &[u8]) -> Result<Option<(u32, Bytes)>, u32> {
    let mut input = host::bytes();
    if !host::push_str(&mut input, table) {
        return Err(ERROR_NOT_ENOUGH_MEMORY);
    }
    let (outcome, rest) = host::call(package, op::COLUMNS, &input, 4096)?;
    match outcome.reason {
        reason::OK => {}
        reason::NO_TABLE => return Ok(None),
        _ => return Err(ERROR_FUNCTION_FAILED),
    }
    let count = u32::read_from(&rest).ok_or(ERROR_FUNCTION_FAILED)?;
    let mut columns = host::bytes();
    if columns.try_reserve_exact(rest.len() - 4).is_err() {
        return Err(ERROR_NOT_ENOUGH_MEMORY);
    }
    columns.extend_from_slice(&rest[4..]);
    Ok(Some((count, columns)))
}

/// Each column record and its name, of `count` in `bytes`.
fn each_column(bytes: &[u8], count: u32, mut f: impl FnMut(&ColumnRecord, &[u8])) -> bool {
    let mut at = 0usize;
    for _ in 0..count {
        let Some(c) = bytes.get(at..).and_then(ColumnRecord::read_from) else { return false };
        at += ColumnRecord::SIZE;
        let Some(name) = bytes.get(at..at + c.name_len as usize) else { return false };
        f(&c, name);
        at += c.name_len as usize;
    }
    true
}

fn primary_keys(h: u32, table: Option<Wide>, out: u64) -> u32 {
    let Some(package) = database(h) else { return ERROR_INVALID_HANDLE };
    let (Some(table), true) = (table, out != 0) else { return ERROR_INVALID_PARAMETER };
    let Some(name) = text::utf8_of(&table) else { return ERROR_NOT_ENOUGH_MEMORY };
    let (count, columns) = match table_columns(package, &name) {
        Ok(Some(c)) => c,
        Ok(None) => return ERROR_INVALID_TABLE,
        Err(e) => return e,
    };
    let mut keys = 0u32;
    each_column(&columns, count, |c, _| keys += u32::from(c.flags & column_flags::PRIMARY_KEY != 0));
    let Some(mut record) = new_record(keys) else { return ERROR_NOT_ENOUGH_MEMORY };
    record.fields[0] = Field::Str(table);
    let mut i = 1;
    let mut ok = true;
    each_column(&columns, count, |c, n| {
        if c.flags & column_flags::PRIMARY_KEY != 0 {
            match text::wide_of_utf8(n) {
                Some(w) => record.fields[i] = Field::Str(w),
                None => ok = false,
            }
            i += 1;
        }
    });
    if !ok {
        return ERROR_NOT_ENOUGH_MEMORY;
    }
    hand_out(Object::Record(record), GuestPtr::new(out))
}

/// `UINT MsiDatabaseGetPrimaryKeysW(MSIHANDLE hDatabase, LPCWSTR
/// szTableName, MSIHANDLE *phRecord)`: a record of the key columns' names,
/// field 0 the table's name (Learn). A table the package lacks is
/// `ERROR_INVALID_TABLE`.
pub extern "system" fn MsiDatabaseGetPrimaryKeysW(h: u32, table: Ptr, out: Ptr) -> u32 {
    let table = nt_types::wide(table);
    let out = nt_types::wide(out);
    primary_keys(h, text::wide_in(table), out)
}

/// `MsiDatabaseGetPrimaryKeysA`: [`MsiDatabaseGetPrimaryKeysW`] with an
/// ANSI name.
pub extern "system" fn MsiDatabaseGetPrimaryKeysA(h: u32, table: Ptr, out: Ptr) -> u32 {
    let table = nt_types::wide(table);
    let out = nt_types::wide(out);
    primary_keys(h, text::ansi_in(table), out)
}

fn is_table_persistent(h: u32, table: Option<Wide>) -> u32 {
    let Some(package) = database(h) else { return MSICONDITION_ERROR };
    let Some(table) = table else { return MSICONDITION_ERROR };
    let Some(name) = text::utf8_of(&table) else { return MSICONDITION_ERROR };
    match table_columns(package, &name) {
        Ok(Some(_)) => MSICONDITION_TRUE,
        Ok(None) => MSICONDITION_NONE,
        Err(_) => MSICONDITION_ERROR,
    }
}

/// `MSICONDITION MsiDatabaseIsTablePersistentW(MSIHANDLE hDatabase,
/// LPCWSTR szTableName)`: `MSICONDITION_TRUE` for a table of the package
/// (a read-only database has no temporary tables), `MSICONDITION_NONE` for
/// none, `MSICONDITION_ERROR` for a bad handle or name (Learn).
pub extern "system" fn MsiDatabaseIsTablePersistentW(h: u32, table: Ptr) -> u32 {
    let table = nt_types::wide(table);
    is_table_persistent(h, text::wide_in(table))
}

/// `MsiDatabaseIsTablePersistentA`: [`MsiDatabaseIsTablePersistentW`] with
/// an ANSI name.
pub extern "system" fn MsiDatabaseIsTablePersistentA(h: u32, table: Ptr) -> u32 {
    let table = nt_types::wide(table);
    is_table_persistent(h, text::ansi_in(table))
}

// ------------------------------------------------------------------ views

fn open_view(h: u32, sql: Option<Wide>, out: u64) -> u32 {
    let Some(package) = database(h) else { return ERROR_INVALID_HANDLE };
    let (Some(sql), true) = (sql, out != 0) else { return ERROR_INVALID_PARAMETER };
    let Some(sql) = text::utf8_of(&sql) else { return ERROR_NOT_ENOUGH_MEMORY };
    let mut input = host::bytes();
    if !host::push_str(&mut input, &sql) {
        return ERROR_NOT_ENOUGH_MEMORY;
    }
    let (outcome, rest) = match host::call(package, op::PREPARE, &input, 4096) {
        Ok(r) => r,
        Err(e) => return e,
    };
    match outcome.reason {
        reason::OK => {}
        reason::BAD_QUERY | reason::NO_TABLE => return ERROR_BAD_QUERY_SYNTAX,
        _ => return ERROR_FUNCTION_FAILED,
    }
    let Some(header) = ViewHeader::read_from(&rest) else { return ERROR_FUNCTION_FAILED };
    let mut columns = host::bytes();
    if columns.try_reserve_exact(rest.len() - ViewHeader::SIZE).is_err() {
        return ERROR_NOT_ENOUGH_MEMORY;
    }
    columns.extend_from_slice(&rest[ViewHeader::SIZE..]);
    let view = View {
        package,
        id: header.view,
        markers: header.markers,
        columns,
        count: header.count,
        state: ViewState::Prepared,
    };
    let h = insert(Object::View(view));
    if h == 0 {
        let _ = host::call(package, op::FINISH, &header.view.to_le_bytes(), host::OUTCOME_ONLY);
        return ERROR_NOT_ENOUGH_MEMORY;
    }
    GuestPtr::<u32>::new(out).write(h);
    ERROR_SUCCESS
}

/// `UINT MsiDatabaseOpenViewW(MSIHANDLE hDatabase, LPCWSTR szQuery,
/// MSIHANDLE *phView)`: the query prepared on the host (D923). A query
/// outside the documented SELECT form, or on a table the package lacks,
/// is `ERROR_BAD_QUERY_SYNTAX`.
pub extern "system" fn MsiDatabaseOpenViewW(h: u32, sql: Ptr, out: Ptr) -> u32 {
    let sql = nt_types::wide(sql);
    let out = nt_types::wide(out);
    open_view(h, text::wide_in(sql), out)
}

/// `MsiDatabaseOpenViewA`: [`MsiDatabaseOpenViewW`] with ANSI SQL.
pub extern "system" fn MsiDatabaseOpenViewA(h: u32, sql: Ptr, out: Ptr) -> u32 {
    let sql = nt_types::wide(sql);
    let out = nt_types::wide(out);
    open_view(h, text::ansi_in(sql), out)
}

/// The view behind `h`, copied: (package, id, markers, state).
fn view_of(h: u32) -> Option<(u64, u32, u32, ViewState)> {
    with(h, |o| match o {
        Object::View(v) => Some((v.package, v.id, v.markers, v.state)),
        _ => None,
    })
    .flatten()
}

fn set_state(h: u32, state: ViewState) {
    with(h, |o| {
        if let Object::View(v) = o {
            v.state = state;
        }
    });
}

/// `EXECUTE`'s or `INSERT`'s input for `view`: fields 1 to `count` of
/// `record`, or `count` nulls for no record. A field the record lacks is
/// null; a stream field is `ERROR_FUNCTION_FAILED`.
fn values_input(view: u32, record: u32, count: u32) -> Result<Bytes, u32> {
    let mut input = host::bytes();
    if input.try_reserve(ExecuteRequest::SIZE).is_err() {
        return Err(ERROR_NOT_ENOUGH_MEMORY);
    }
    input.resize(ExecuteRequest::SIZE, 0);
    ExecuteRequest { view, count }.write_to(&mut input);
    let mut push = |field: Option<&Field>| {
        let ok = match field {
            None | Some(Field::Null) => host::push_value(&mut input, value_tag::NULL, 0, &[]),
            Some(Field::Int(i)) => host::push_value(&mut input, value_tag::INT, *i as u32, &[]),
            Some(Field::Str(w)) => match text::utf8_of(w) {
                Some(s) => host::push_value(&mut input, value_tag::STRING, s.len() as u32, &s),
                None => false,
            },
            Some(Field::Stream { .. }) => return Err(ERROR_FUNCTION_FAILED),
        };
        if ok { Ok(()) } else { Err(ERROR_NOT_ENOUGH_MEMORY) }
    };
    if record == 0 {
        (0..count).try_for_each(|_| push(None))?;
    } else {
        with_record(record, |r| (1..=count as usize).try_for_each(|n| push(r.fields.get(n))))
            .ok_or(ERROR_INVALID_HANDLE)??;
    }
    Ok(input)
}

/// `UINT MsiViewExecute(MSIHANDLE hView, MSIHANDLE hRecord)`: field `n` of
/// `hRecord` is the `n`th `?`'s value (Learn). A field the record lacks,
/// or no record, is null (inferred, as `MsiRecordIsNull` answers for a
/// field past the count). A view executed and not fetched to its end must
/// be closed first: `ERROR_FUNCTION_FAILED` (Learn's rule; the code
/// inferred). A stream field as a value is `ERROR_FUNCTION_FAILED`
/// (inferred).
pub extern "system" fn MsiViewExecute(h: u32, record: u32) -> u32 {
    let Some((package, id, markers, state)) = view_of(h) else { return ERROR_INVALID_HANDLE };
    if let ViewState::Executed { total, next } = state
        && next < total
    {
        return ERROR_FUNCTION_FAILED;
    }
    let input = match values_input(id, record, markers) {
        Ok(input) => input,
        Err(e) => return e,
    };
    let (outcome, rest) = match host::call(package, op::EXECUTE, &input, host::OUTCOME_ONLY + 4) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let total = match (outcome.reason, u32::read_from(&rest)) {
        (reason::OK, Some(total)) => total,
        _ => return ERROR_FUNCTION_FAILED,
    };
    set_state(h, ViewState::Executed { total, next: 0 });
    ERROR_SUCCESS
}

/// A record of one row of `count` values from the host.
fn decode_row(package: u64, bytes: &[u8], count: u32) -> Option<Record> {
    let mut record = new_record(count)?;
    let mut at = 0usize;
    for slot in record.fields.iter_mut().skip(1) {
        let v = ValueHeader::read_from(bytes.get(at..)?)?;
        at += ValueHeader::SIZE;
        *slot = match v.tag {
            value_tag::NULL => Field::Null,
            value_tag::INT => Field::Int(v.value as i32),
            value_tag::STRING | value_tag::STREAM => {
                let s = bytes.get(at..at + v.value as usize)?;
                at += v.value as usize;
                if v.tag == value_tag::STRING {
                    Field::Str(text::wide_of_utf8(s)?)
                } else {
                    let mut name = host::bytes();
                    name.try_reserve_exact(s.len()).ok()?;
                    name.extend_from_slice(s);
                    Field::Stream { package, name, at: 0 }
                }
            }
            _ => return None,
        };
    }
    Some(record)
}

/// `UINT MsiViewFetch(MSIHANDLE hView, MSIHANDLE *phRecord)`: a new record
/// of the next row; `ERROR_NO_MORE_ITEMS` after the last, and
/// `ERROR_FUNCTION_FAILED` before `MsiViewExecute` (Learn). Rows come one
/// per host call.
pub extern "system" fn MsiViewFetch(h: u32, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let Some((package, id, _, state)) = view_of(h) else { return ERROR_INVALID_HANDLE };
    if out == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    let ViewState::Executed { total, next } = state else { return ERROR_FUNCTION_FAILED };
    if next >= total {
        return ERROR_NO_MORE_ITEMS;
    }
    let count = with(h, |o| match o {
        Object::View(v) => v.count,
        _ => 0,
    })
    .unwrap_or(0);
    let mut input = [0u8; FetchRequest::SIZE];
    FetchRequest { view: id, first: next, max: 1, reserved: 0 }.write_to(&mut input);
    let (outcome, rest) = match host::call(package, op::FETCH, &input, 4096) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let header = match (outcome.reason, RowsHeader::read_from(&rest)) {
        (reason::OK, Some(h)) if h.count == 1 => h,
        _ => return ERROR_FUNCTION_FAILED,
    };
    let _ = header;
    let Some(record) = decode_row(package, &rest[RowsHeader::SIZE..], count) else { return ERROR_FUNCTION_FAILED };
    let r = hand_out(Object::Record(record), GuestPtr::new(out));
    if r == ERROR_SUCCESS {
        set_state(h, ViewState::Executed { total, next: next + 1 });
    }
    r
}

/// `UINT MsiViewClose(MSIHANDLE hView)`: releases the result set; the view
/// can execute again (Learn). A view not executed closes too (inferred).
pub extern "system" fn MsiViewClose(h: u32) -> u32 {
    if view_of(h).is_none() {
        return ERROR_INVALID_HANDLE;
    }
    set_state(h, ViewState::Prepared);
    ERROR_SUCCESS
}

/// `UINT MsiViewModify(MSIHANDLE hView, MSIMODIFY eModifyMode, MSIHANDLE
/// hRecord)`: `MSIMODIFY_INSERT_TEMPORARY` only (D1197), a row that is in the
/// table until the database closes. The view need not have been executed,
/// as Microsoft's own custom actions expect. A row the table does not take
/// (its primary key is there already, Learn) is `ERROR_FUNCTION_FAILED`; the
/// other modes write the database, or read it back, and are
/// `ERROR_CALL_NOT_IMPLEMENTED` (D924).
pub extern "system" fn MsiViewModify(h: u32, mode: i32, record: u32) -> u32 {
    let Some((package, id, _, _)) = view_of(h) else { return ERROR_INVALID_HANDLE };
    if !(MSIMODIFY_SEEK..=MSIMODIFY_VALIDATE_DELETE).contains(&mode) {
        return ERROR_INVALID_PARAMETER;
    }
    if mode != MSIMODIFY_INSERT_TEMPORARY {
        guest_common::log::log(&[b"msi: MsiViewModify adds temporary rows only (D1197); another mode was asked"]);
        return ERROR_CALL_NOT_IMPLEMENTED;
    }
    let Some(count) = with_record(record, |r| r.fields.len() as u32 - 1) else { return ERROR_INVALID_HANDLE };
    let input = match values_input(id, record, count) {
        Ok(input) => input,
        Err(e) => return e,
    };
    match host::call(package, op::INSERT, &input, host::OUTCOME_ONLY) {
        Ok((outcome, _)) if outcome.reason == reason::OK => ERROR_SUCCESS,
        Ok(_) => ERROR_FUNCTION_FAILED,
        Err(e) => e,
    }
}

/// `MSIHANDLE MsiGetLastErrorRecord()`: always 0, which Learn gives for no
/// error to report: minwine keeps no error record, so a program that asks
/// after a failure learns nothing more (D1197).
pub extern "system" fn MsiGetLastErrorRecord() -> u32 {
    guest_common::log::log(&[b"msi: MsiGetLastErrorRecord has no record to give (D1197)"]);
    0
}

/// A column's `MSICOLINFO_TYPES` text: its type letter, upper case when
/// nullable, and its width (Learn, "Column Definition Format").
fn type_text(c: &ColumnRecord) -> Option<Wide> {
    let (letter, width) = match c.kind {
        column_kind::INT16 => (b'i', 2),
        column_kind::INT32 => (b'i', 4),
        column_kind::STRING if c.flags & column_flags::LOCALIZABLE != 0 => (b'l', c.width),
        column_kind::STRING => (b's', c.width),
        _ => (b'v', 0),
    };
    let letter = if c.flags & column_flags::NULLABLE != 0 { letter.to_ascii_uppercase() } else { letter };
    let mut digits = [0u8; 10];
    let mut n = width;
    let mut len = 0;
    loop {
        digits[len] = b'0' + (n % 10) as u8;
        len += 1;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    let mut out = text::wide();
    out.try_reserve_exact(len + 1).ok()?;
    out.push(u16::from(letter));
    for &d in digits[..len].iter().rev() {
        out.push(u16::from(d));
    }
    Some(out)
}

/// `UINT MsiViewGetColumnInfo(MSIHANDLE hView, MSICOLINFO eColumnInfo,
/// MSIHANDLE *phRecord)`: a record of the selected columns' names or type
/// texts (Learn).
pub extern "system" fn MsiViewGetColumnInfo(h: u32, info: u32, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let built = with(h, |o| {
        let Object::View(v) = o else { return Err(ERROR_INVALID_HANDLE) };
        if info != MSICOLINFO_NAMES && info != MSICOLINFO_TYPES {
            return Err(ERROR_INVALID_PARAMETER);
        }
        if out == 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let mut record = new_record(v.count).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        let mut i = 1;
        let mut ok = true;
        each_column(&v.columns, v.count, |c, name| {
            let text = if info == MSICOLINFO_NAMES { text::wide_of_utf8(name) } else { type_text(c) };
            match text {
                Some(w) => record.fields[i] = Field::Str(w),
                None => ok = false,
            }
            i += 1;
        });
        if ok { Ok(record) } else { Err(ERROR_NOT_ENOUGH_MEMORY) }
    });
    match built {
        None => ERROR_INVALID_HANDLE,
        Some(Err(e)) => e,
        Some(Ok(record)) => hand_out(Object::Record(record), GuestPtr::new(out)),
    }
}

// ---------------------------------------------------------------- records

/// `MSIHANDLE MsiCreateRecord(UINT cParams)`: a record of `cParams` null
/// fields, field 0 included; 0 past 65535 fields (Learn) or with no room.
pub extern "system" fn MsiCreateRecord(count: u32) -> u32 {
    if count > MAX_FIELDS {
        return 0;
    }
    match new_record(count) {
        Some(r) => insert(Object::Record(r)),
        None => 0,
    }
}

/// `UINT MsiRecordGetFieldCount(MSIHANDLE hRecord)`: the count, or
/// `(UINT)-1` for a handle that is not a record (Learn).
pub extern "system" fn MsiRecordGetFieldCount(h: u32) -> u32 {
    with_record(h, |r| r.fields.len() as u32 - 1).unwrap_or(u32::MAX)
}

/// `BOOL MsiRecordIsNull(MSIHANDLE hRecord, UINT iField)`: TRUE for a
/// null field or one past the count, FALSE for a bad handle (Learn).
pub extern "system" fn MsiRecordIsNull(h: u32, field: u32) -> u32 {
    with_record(h, |r| u32::from(matches!(r.fields.get(field as usize), None | Some(Field::Null)))).unwrap_or(0)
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

/// `int MsiRecordGetInteger(MSIHANDLE hRecord, UINT iField)`: the integer,
/// a string field's integer value, else `MSI_NULL_INTEGER` (Learn).
pub extern "system" fn MsiRecordGetInteger(h: u32, field: u32) -> i32 {
    with_record(h, |r| match r.fields.get(field as usize) {
        Some(Field::Int(i)) => *i,
        Some(Field::Str(w)) => parse_int(w).unwrap_or(MSI_NULL_INTEGER),
        _ => MSI_NULL_INTEGER,
    })
    .unwrap_or(MSI_NULL_INTEGER)
}

/// `UINT MsiRecordSetInteger(MSIHANDLE hRecord, UINT iField, int iValue)`:
/// `MSI_NULL_INTEGER` sets null; a field past the count is
/// `ERROR_INVALID_PARAMETER` (Learn).
pub extern "system" fn MsiRecordSetInteger(h: u32, field: u32, value: i32) -> u32 {
    let (r, old) = with_record(h, |r| match r.fields.get_mut(field as usize) {
        Some(f) => {
            let old = stream_package(f);
            *f = if value == MSI_NULL_INTEGER { Field::Null } else { Field::Int(value) };
            (ERROR_SUCCESS, old)
        }
        None => (ERROR_INVALID_PARAMETER, None),
    })
    .unwrap_or((ERROR_INVALID_HANDLE, None));
    release(old);
    r
}

fn set_string(h: u32, field: u32, value: u64, ansi: bool) -> u32 {
    // Read the text before the table is locked: the conversion calls
    // kernelbase.
    let text = if value == 0 {
        None
    } else {
        match if ansi { text::ansi_in(value) } else { text::wide_in(value) } {
            Some(w) => Some(w),
            None => return ERROR_NOT_ENOUGH_MEMORY,
        }
    };
    let (r, old) = with_record(h, |r| match r.fields.get_mut(field as usize) {
        Some(f) => {
            let old = stream_package(f);
            // An empty or NULL string is a null field (inferred: Windows
            // Installer has no empty strings).
            *f = match text {
                Some(w) if !w.is_empty() => Field::Str(w),
                _ => Field::Null,
            };
            (ERROR_SUCCESS, old)
        }
        None => (ERROR_INVALID_PARAMETER, None),
    })
    .unwrap_or((ERROR_INVALID_HANDLE, None));
    release(old);
    r
}

/// `UINT MsiRecordSetStringW(MSIHANDLE hRecord, UINT iField, LPCWSTR
/// szValue)`.
pub extern "system" fn MsiRecordSetStringW(h: u32, field: u32, value: Ptr) -> u32 {
    let value = nt_types::wide(value);
    set_string(h, field, value, false)
}

/// `MsiRecordSetStringA`: [`MsiRecordSetStringW`] with an ANSI string.
pub extern "system" fn MsiRecordSetStringA(h: u32, field: u32, value: Ptr) -> u32 {
    let value = nt_types::wide(value);
    set_string(h, field, value, true)
}

/// A field's text: a string as it is, an integer in decimal, null and a
/// field past the count empty; a stream `ERROR_INVALID_DATATYPE`
/// (inferred).
fn field_text(h: u32, field: u32) -> Result<Wide, u32> {
    with_record(h, |r| match r.fields.get(field as usize) {
        None | Some(Field::Null) => Ok(text::wide()),
        Some(Field::Str(w)) => text::copy(w).ok_or(ERROR_NOT_ENOUGH_MEMORY),
        Some(Field::Int(i)) => text::decimal(*i).ok_or(ERROR_NOT_ENOUGH_MEMORY),
        Some(Field::Stream { .. }) => Err(ERROR_INVALID_DATATYPE),
    })
    .unwrap_or(Err(ERROR_INVALID_HANDLE))
}

/// `UINT MsiRecordGetStringW(MSIHANDLE hRecord, UINT iField, LPWSTR
/// szValueBuf, LPDWORD pcchValueBuf)`: Learn's `ERROR_MORE_DATA` protocol
/// ([`text::out_w`]).
pub extern "system" fn MsiRecordGetStringW(h: u32, field: u32, buf: Ptr, count: Ptr) -> u32 {
    let buf = nt_types::wide(buf);
    let count = nt_types::wide(count);
    match field_text(h, field) {
        Ok(w) => text::out_w(&w, buf, count),
        Err(e) => e,
    }
}

/// `MsiRecordGetStringA`: [`MsiRecordGetStringW`] in ANSI, counted in
/// bytes.
pub extern "system" fn MsiRecordGetStringA(h: u32, field: u32, buf: Ptr, count: Ptr) -> u32 {
    let buf = nt_types::wide(buf);
    let count = nt_types::wide(count);
    match field_text(h, field) {
        Ok(w) => text::out_a(&w, buf, count),
        Err(e) => e,
    }
}

/// The size of stream `name` of `package`.
fn stream_size(package: u64, name: &[u8]) -> Option<u64> {
    let (outcome, rest) = host::stream_chunk(package, name, 0, 0).ok()?;
    (outcome.reason == reason::OK).then(|| u64::read_from(&rest)).flatten()
}

/// `UINT MsiRecordDataSize(MSIHANDLE hRecord, UINT iField)`: 0 for null,
/// `sizeof(int)` for an integer, a string's length in characters, a
/// stream's size in bytes; 0 for a bad handle (Learn).
pub extern "system" fn MsiRecordDataSize(h: u32, field: u32) -> u32 {
    let found = with_record(h, |r| match r.fields.get(field as usize) {
        None | Some(Field::Null) => Ok(0),
        Some(Field::Int(_)) => Ok(4),
        Some(Field::Str(w)) => Ok(w.len() as u32),
        Some(Field::Stream { package, name, .. }) => {
            let mut copy = host::bytes();
            if copy.try_reserve_exact(name.len()).is_err() {
                return Ok(0);
            }
            copy.extend_from_slice(name);
            Err((*package, copy))
        }
    });
    match found {
        None => 0,
        Some(Ok(n)) => n,
        Some(Err((package, name))) => stream_size(package, &name).map_or(0, |n| n.min(u64::from(u32::MAX)) as u32),
    }
}

/// `UINT MsiRecordReadStream(MSIHANDLE hRecord, UINT iField, char
/// *szDataBuf, DWORD *pcbDataBuf)`: with a buffer, the next bytes of the
/// stream, at most `*pcbDataBuf`, their count back; with none, the bytes
/// left (Learn). A field that is not a stream is `ERROR_INVALID_DATATYPE`
/// (inferred).
pub extern "system" fn MsiRecordReadStream(h: u32, field: u32, buf: Ptr, count: Ptr) -> u32 {
    let buf = nt_types::wide(buf);
    let count = nt_types::wide(count);
    if count == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    let found = with_record(h, |r| match r.fields.get(field as usize) {
        Some(Field::Stream { package, name, at }) => {
            let mut copy = host::bytes();
            copy.try_reserve_exact(name.len()).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
            copy.extend_from_slice(name);
            Ok((*package, copy, *at))
        }
        _ => Err(ERROR_INVALID_DATATYPE),
    });
    let (package, name, at) = match found {
        None => return ERROR_INVALID_HANDLE,
        Some(Err(e)) => return e,
        Some(Ok(s)) => s,
    };
    let count = GuestPtr::<u32>::new(count);
    let Some(size) = stream_size(package, &name) else { return ERROR_FUNCTION_FAILED };
    let left = size.saturating_sub(at);
    if buf == 0 {
        count.write(left.min(u64::from(u32::MAX)) as u32);
        return ERROR_SUCCESS;
    }
    let want = u64::from(count.read()).min(left);
    let mut done = 0u64;
    while done < want {
        let room = (want - done).min(host::CHUNK);
        let (outcome, rest) = match host::stream_chunk(package, &name, at + done, room as usize) {
            Ok(r) => r,
            Err(e) => return e,
        };
        let data = rest.get(8..).unwrap_or(&[]);
        if outcome.reason != reason::OK || data.is_empty() {
            return ERROR_FUNCTION_FAILED;
        }
        let take = (data.len() as u64).min(want - done);
        ptr::write_bytes(GuestPtr::new(buf + done), &data[..take as usize]);
        done += take;
    }
    with_record(h, |r| {
        if let Some(Field::Stream { at: pos, .. }) = r.fields.get_mut(field as usize) {
            *pos = at + done;
        }
    });
    count.write(done as u32);
    ERROR_SUCCESS
}

/// `UINT MsiRecordClearData(MSIHANDLE hRecord)`: every field null (Learn).
pub extern "system" fn MsiRecordClearData(h: u32) -> u32 {
    let cleared = with_record(h, |r| {
        let mut packages: Vec<u64, ProcessHeap> = Vec::new_in(ProcessHeap::new());
        for f in r.fields.iter_mut() {
            if let Some(p) = stream_package(f)
                && !packages.contains(&p)
                && packages.try_reserve(1).is_ok()
            {
                packages.push(p);
            }
            *f = Field::Null;
        }
        packages
    });
    let Some(packages) = cleared else { return ERROR_INVALID_HANDLE };
    for p in packages {
        release(Some(p));
    }
    ERROR_SUCCESS
}

// ---------------------------------------------------- summary information

fn get_summary(h: u32, path: Option<Option<Wide>>, out: u64) -> u32 {
    if out == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    let (package, opened) = if h != 0 {
        match database(h) {
            Some(p) => (p, false),
            None => return ERROR_INVALID_HANDLE,
        }
    } else {
        let Some(Some(path)) = path else { return ERROR_INVALID_PARAMETER };
        match host::open(&path) {
            Ok(p) => (p, true),
            Err(e) => return e,
        }
    };
    let answer = host::call(package, op::SUMMARY, &[], 4096);
    if opened {
        let _ = host::call(package, op::CLOSE, &[], host::OUTCOME_ONLY);
    }
    let answer = match answer {
        Ok((o, rest)) if o.reason == reason::OK => rest,
        Ok(_) => return ERROR_FUNCTION_FAILED,
        Err(e) => return e,
    };
    hand_out(Object::Summary { answer }, GuestPtr::new(out))
}

/// `UINT MsiGetSummaryInformationW(MSIHANDLE hDatabase, LPCWSTR
/// szDatabasePath, UINT uiUpdateCount, MSIHANDLE *phSummaryInfo)`: the
/// database's, or with `hDatabase` 0 the package at the path's (Learn).
/// The update count is accepted; no property can be set (D924).
pub extern "system" fn MsiGetSummaryInformationW(h: u32, path: Ptr, _updates: u32, out: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let out = nt_types::wide(out);
    get_summary(h, (h == 0).then(|| text::wide_in(path)), out)
}

/// `MsiGetSummaryInformationA`: [`MsiGetSummaryInformationW`] with an ANSI
/// path.
pub extern "system" fn MsiGetSummaryInformationA(h: u32, path: Ptr, _updates: u32, out: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let out = nt_types::wide(out);
    get_summary(h, (h == 0).then(|| text::ansi_in(path)), out)
}

/// `UINT MsiSummaryInfoGetPropertyCount(MSIHANDLE hSummaryInfo, PUINT
/// puiPropertyCount)`.
pub extern "system" fn MsiSummaryInfoGetPropertyCount(h: u32, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let count = with(h, |o| match o {
        Object::Summary { answer } => SummaryHeader::read_from(answer).map(|s| s.count),
        _ => None,
    })
    .flatten();
    match (count, out) {
        (None, _) => ERROR_INVALID_HANDLE,
        (Some(_), 0) => ERROR_INVALID_PARAMETER,
        (Some(n), out) => {
            GuestPtr::<u32>::new(out).write(n);
            ERROR_SUCCESS
        }
    }
}

/// A summary property: its entry and, for a string, its text.
fn summary_entry(h: u32, pid: u32) -> Option<Option<(SummaryEntry, Wide)>> {
    with(h, |o| {
        let Object::Summary { answer } = o else { return None };
        let header = SummaryHeader::read_from(answer)?;
        let mut at = SummaryHeader::SIZE;
        for _ in 0..header.count {
            let e = SummaryEntry::read_from(answer.get(at..)?)?;
            at += SummaryEntry::SIZE;
            let text = if e.vt == vt::LPSTR {
                let s = answer.get(at..at + e.value as usize)?;
                at += e.value as usize;
                Some(s)
            } else {
                None
            };
            if e.pid == pid {
                let w = match text {
                    Some(s) => text::wide_of_utf8(s)?,
                    None => text::wide(),
                };
                return Some(Some((e, w)));
            }
        }
        Some(None)
    })
    .flatten()
}

/// `MsiSummaryInfoGetProperty`'s output pointers.
struct PropertyOut {
    kind: u64,
    int: u64,
    time: u64,
    buf: u64,
    count: u64,
}

fn summary_property(h: u32, pid: u32, o: PropertyOut, ansi: bool) -> u32 {
    let PropertyOut { kind, int, time, buf, count } = o;
    if pid > 19 {
        return ERROR_UNKNOWN_PROPERTY;
    }
    let Some(found) = summary_entry(h, pid) else { return ERROR_INVALID_HANDLE };
    let put = |p: u64, v: u32| {
        if p != 0 {
            GuestPtr::<u32>::new(p).write(v);
        }
    };
    match found {
        // An absent property is VT_EMPTY (Learn).
        None => {
            put(kind, 0);
            ERROR_SUCCESS
        }
        Some((e, w)) => {
            put(kind, e.vt);
            match e.vt {
                vt::I2 | vt::I4 => {
                    put(int, e.value as u32);
                    ERROR_SUCCESS
                }
                vt::FILETIME => {
                    if time != 0 {
                        GuestPtr::<u64>::new(time).write(e.value);
                    }
                    ERROR_SUCCESS
                }
                _ if ansi => text::out_a(&w, buf, count),
                _ => text::out_w(&w, buf, count),
            }
        }
    }
}

/// `UINT MsiSummaryInfoGetPropertyW(MSIHANDLE hSummaryInfo, UINT uiProperty,
/// PUINT puiDataType, LPINT piValue, PFILETIME pftValue, LPWSTR szValueBuf,
/// LPDWORD pcchValueBuf)`: the property's type and value, `VT_EMPTY` for
/// one the package lacks; a property id past 19 is
/// `ERROR_UNKNOWN_PROPERTY` (Learn).
pub extern "system" fn MsiSummaryInfoGetPropertyW(
    h: u32,
    pid: u32,
    kind: Ptr,
    int: Ptr,
    time: Ptr,
    buf: Ptr,
    count: Ptr,
) -> u32 {
    let kind = nt_types::wide(kind);
    let int = nt_types::wide(int);
    let time = nt_types::wide(time);
    let buf = nt_types::wide(buf);
    let count = nt_types::wide(count);
    summary_property(h, pid, PropertyOut { kind, int, time, buf, count }, false)
}

/// `MsiSummaryInfoGetPropertyA`: [`MsiSummaryInfoGetPropertyW`] in ANSI.
pub extern "system" fn MsiSummaryInfoGetPropertyA(
    h: u32,
    pid: u32,
    kind: Ptr,
    int: Ptr,
    time: Ptr,
    buf: Ptr,
    count: Ptr,
) -> u32 {
    let kind = nt_types::wide(kind);
    let int = nt_types::wide(int);
    let time = nt_types::wide(time);
    let buf = nt_types::wide(buf);
    let count = nt_types::wide(count);
    summary_property(h, pid, PropertyOut { kind, int, time, buf, count }, true)
}

/// The file behind a path, opened for reading as `MsiOpenDatabase` reads
/// it; the handle, or `None`.
fn open_file(path: &[u16]) -> Option<u64> {
    const GENERIC_READ: u32 = 0x8000_0000;
    const FILE_SHARE_READ: u32 = 1;
    const OPEN_EXISTING: u32 = 3;
    const INVALID_HANDLE_VALUE: u64 = u64::MAX;
    let mut z = text::wide();
    z.try_reserve_exact(path.len() + 1).ok()?;
    z.extend_from_slice(path);
    z.push(0);
    let h = k::CreateFileW(z.as_ptr() as u64, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    (h != INVALID_HANDLE_VALUE && h != 0).then_some(h)
}
