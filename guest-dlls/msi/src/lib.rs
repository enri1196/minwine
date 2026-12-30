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
//! DLL's own table (`object`; one table for databases, views, records and
//! summary information, as on Windows; never 0), not guest-common's
//! address-keyed one.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod driven;
mod handle;
mod host;
mod imports;
mod install;
mod object;
mod ptr;
mod server;
mod session;
mod text;

use nt_types::Ptr;
use nt_types::abi::{FileTime, Plain};
use nt_types::msi::{
    ColumnRecord, ExecuteRequest, FetchRequest, RowsHeader, ValueHeader, ViewHeader, column_flags, column_kind, op,
    reason, value_tag, vt,
};

use handle::MsiHandle;
use host::{Bytes, Columns, Package};
use object::{Field, OBJECTS, Object, Record, Row, Stream, View, ViewState, hand_out, insert};
use ptr::{GuestPtr, GuestSlice};
use text::{Char, TextOut, Wide, text_in, text_or_none};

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
    MsiEnumComponentCostsA => session::MsiEnumComponentCostsA,
    MsiEnumComponentCostsW => session::MsiEnumComponentCostsW,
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
    MsiGetFeatureCostA => session::MsiGetFeatureCostA,
    MsiGetFeatureCostW => session::MsiGetFeatureCostW,
    MsiGetFeatureStateA => session::MsiGetFeatureStateA,
    MsiGetFeatureStateW => session::MsiGetFeatureStateW,
    MsiGetFeatureValidStatesA => session::MsiGetFeatureValidStatesA,
    MsiGetFeatureValidStatesW => session::MsiGetFeatureValidStatesW,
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
    MsiOpenProductA => driven::MsiOpenProductA,
    MsiOpenProductW => driven::MsiOpenProductW,
    MsiProcessMessage => session::MsiProcessMessage,
    MsiQueryFeatureStateA => install::MsiQueryFeatureStateA,
    MsiQueryFeatureStateW => install::MsiQueryFeatureStateW,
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
    MsiSetExternalUIRecord => install::MsiSetExternalUIRecord,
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

/// What an export returns for `r`: `ERROR_SUCCESS` or the error.
fn code(r: Result<(), u32>) -> u32 {
    r.err().unwrap_or(ERROR_SUCCESS)
}

/// The outcome that the Windows error `code` says.
fn result(code: u32) -> Result<(), u32> {
    if code == ERROR_SUCCESS { Ok(()) } else { Err(code) }
}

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

// ---------------------------------------------------------------- handles

/// `UINT MsiCloseHandle(MSIHANDLE hAny)`. Closing 0 succeeds (inferred);
/// any other handle that is not live is `ERROR_INVALID_HANDLE`.
pub extern "system" fn MsiCloseHandle(h: MsiHandle) -> u32 {
    if h.is_null() { ERROR_SUCCESS } else { code(object::close(h)) }
}

/// `UINT MsiCloseAllHandles()`: closes every handle that the calling thread
/// made, and "does not affect handles allocated by other threads, such as the
/// install handle passed to custom actions" (Learn); how many there were.
pub extern "system" fn MsiCloseAllHandles() -> u32 {
    object::close_own()
}

// --------------------------------------------------------------- database

/// `MSIDBOPEN_PATCHFILE` in bytes: `szPersist` has it in units of the
/// function's characters.
const PATCHFILE: u64 = 32;

/// Below this, `szPersist` is a mode, not a pointer (inferred: the modes
/// are 0 to 4, plus the patch flag).
const MODE_LIMIT: u64 = 0x10000;

fn open_database<C: Char>(path: GuestPtr<C>, persist: GuestPtr<C>, out: GuestPtr<MsiHandle>) -> Result<(), u32> {
    let path = text_in(path)?;
    if out.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let mode = persist.addr();
    if mode >= MODE_LIMIT {
        guest_common::log::log(&[b"msi: MsiOpenDatabase to an output file is not implemented (D924)"]);
        return Err(ERROR_CALL_NOT_IMPLEMENTED);
    }
    match mode & !(PATCHFILE / size_of::<C>() as u64) {
        0 => {}
        1..=4 => {
            guest_common::log::log(&[b"msi: MsiOpenDatabase opens read-only only (D924); a write mode was asked"]);
            return Err(ERROR_CALL_NOT_IMPLEMENTED);
        }
        _ => return Err(ERROR_INVALID_PARAMETER),
    }
    hand_out(Object::Database(Package::open(&path)?), out)
}

/// `UINT MsiOpenDatabaseW(LPCWSTR szDatabasePath, LPCWSTR szPersist,
/// MSIHANDLE *phDatabase)`: `MSIDBOPEN_READONLY`, with or without
/// `MSIDBOPEN_PATCHFILE`; every other mode `ERROR_CALL_NOT_IMPLEMENTED`
/// (D924). A file that does not open, or is no package,
/// `ERROR_OPEN_FAILED` (inferred).
pub extern "system" fn MsiOpenDatabaseW(path: GuestPtr<u16>, persist: GuestPtr<u16>, out: GuestPtr<MsiHandle>) -> u32 {
    code(open_database(path, persist, out))
}

/// `MsiOpenDatabaseA`: [`MsiOpenDatabaseW`] with ANSI strings.
pub extern "system" fn MsiOpenDatabaseA(path: GuestPtr<u8>, persist: GuestPtr<u8>, out: GuestPtr<MsiHandle>) -> u32 {
    code(open_database(path, persist, out))
}

/// `MSIDBSTATE MsiGetDatabaseState(MSIHANDLE hDatabase)`: always
/// `MSIDBSTATE_READ`, the database being read-only (D924).
pub extern "system" fn MsiGetDatabaseState(h: MsiHandle) -> i32 {
    if OBJECTS.lock().database(h).is_ok() { MSIDBSTATE_READ } else { MSIDBSTATE_ERROR }
}

fn primary_keys<C: Char>(h: MsiHandle, table: GuestPtr<C>, out: GuestPtr<MsiHandle>) -> Result<(), u32> {
    let table = text_in(table);
    let package = OBJECTS.lock().database(h)?.clone();
    let table = table?;
    if out.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let name = text::utf8_of(&table).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let columns = package.columns(&name)?.ok_or(ERROR_INVALID_TABLE)?;
    let is_key = |c: &ColumnRecord| c.flags & column_flags::PRIMARY_KEY != 0;
    let mut keys = 0u32;
    columns.each(|c, _| keys += u32::from(is_key(c)));
    let mut record = Record::new(keys)?;
    record.set(0, Field::Str(table))?;
    fill(&mut record, &columns, |c, name| is_key(c).then(|| text::wide_of_utf8(name)))?;
    hand_out(Object::Record(record), out)
}

/// Fill `record`'s fields, from the first, with the texts that `f` has for the
/// columns; a column it has none for takes no field.
fn fill(
    record: &mut Record,
    columns: &Columns,
    mut f: impl FnMut(&ColumnRecord, &[u8]) -> Option<Option<Wide>>,
) -> Result<(), u32> {
    let mut i = 0;
    let mut done = Ok(());
    columns.each(|c, name| {
        let Some(text) = f(c, name) else { return };
        i += 1;
        if let Err(e) = text.ok_or(ERROR_NOT_ENOUGH_MEMORY).and_then(|w| record.set(i, Field::Str(w))) {
            done = Err(e);
        }
    });
    done
}

/// `UINT MsiDatabaseGetPrimaryKeysW(MSIHANDLE hDatabase, LPCWSTR
/// szTableName, MSIHANDLE *phRecord)`: a record of the key columns' names,
/// field 0 the table's name (Learn). A table the package lacks is
/// `ERROR_INVALID_TABLE`.
pub extern "system" fn MsiDatabaseGetPrimaryKeysW(h: MsiHandle, table: GuestPtr<u16>, out: GuestPtr<MsiHandle>) -> u32 {
    code(primary_keys(h, table, out))
}

/// `MsiDatabaseGetPrimaryKeysA`: [`MsiDatabaseGetPrimaryKeysW`] with an
/// ANSI name.
pub extern "system" fn MsiDatabaseGetPrimaryKeysA(h: MsiHandle, table: GuestPtr<u8>, out: GuestPtr<MsiHandle>) -> u32 {
    code(primary_keys(h, table, out))
}

fn is_table_persistent<C: Char>(h: MsiHandle, table: GuestPtr<C>) -> Result<bool, u32> {
    let table = text_in(table)?;
    let package = OBJECTS.lock().database(h)?.clone();
    let name = text::utf8_of(&table).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    Ok(package.columns(&name)?.is_some())
}

/// The `MSICONDITION` of [`is_table_persistent`]'s answer.
fn condition(persistent: Result<bool, u32>) -> u32 {
    match persistent {
        Ok(true) => MSICONDITION_TRUE,
        Ok(false) => MSICONDITION_NONE,
        Err(_) => MSICONDITION_ERROR,
    }
}

/// `MSICONDITION MsiDatabaseIsTablePersistentW(MSIHANDLE hDatabase,
/// LPCWSTR szTableName)`: `MSICONDITION_TRUE` for a table of the package
/// (a read-only database has no temporary tables), `MSICONDITION_NONE` for
/// none, `MSICONDITION_ERROR` for a bad handle or name (Learn).
pub extern "system" fn MsiDatabaseIsTablePersistentW(h: MsiHandle, table: GuestPtr<u16>) -> u32 {
    condition(is_table_persistent(h, table))
}

/// `MsiDatabaseIsTablePersistentA`: [`MsiDatabaseIsTablePersistentW`] with
/// an ANSI name.
pub extern "system" fn MsiDatabaseIsTablePersistentA(h: MsiHandle, table: GuestPtr<u8>) -> u32 {
    condition(is_table_persistent(h, table))
}

// ------------------------------------------------------------------ views

fn open_view<C: Char>(h: MsiHandle, sql: GuestPtr<C>, out: GuestPtr<MsiHandle>) -> Result<(), u32> {
    let sql = text_in(sql);
    let package = OBJECTS.lock().database(h)?.clone();
    let sql = sql?;
    if out.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let sql = text::utf8_of(&sql).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let mut input = host::bytes();
    if !host::push_str(&mut input, &sql) {
        return Err(ERROR_NOT_ENOUGH_MEMORY);
    }
    let (outcome, rest) = package.call(op::PREPARE, &input, 4096)?;
    match outcome.reason {
        reason::OK => {}
        reason::BAD_QUERY | reason::NO_TABLE => return Err(ERROR_BAD_QUERY_SYNTAX),
        _ => return Err(ERROR_FUNCTION_FAILED),
    }
    let header = ViewHeader::read_from(&rest).ok_or(ERROR_FUNCTION_FAILED)?;
    let mut view = View {
        package,
        id: header.view,
        markers: header.markers,
        columns: Columns { count: header.count, records: host::bytes() },
        state: ViewState::Prepared,
    };
    view.columns.records = host::bytes_of(&rest[ViewHeader::SIZE..])?;
    hand_out(Object::View(view), out)
}

/// `UINT MsiDatabaseOpenViewW(MSIHANDLE hDatabase, LPCWSTR szQuery,
/// MSIHANDLE *phView)`: the query prepared on the host (D923). A query
/// outside the documented SELECT form, or on a table the package lacks,
/// is `ERROR_BAD_QUERY_SYNTAX`.
pub extern "system" fn MsiDatabaseOpenViewW(h: MsiHandle, sql: GuestPtr<u16>, out: GuestPtr<MsiHandle>) -> u32 {
    code(open_view(h, sql, out))
}

/// `MsiDatabaseOpenViewA`: [`MsiDatabaseOpenViewW`] with ANSI SQL.
pub extern "system" fn MsiDatabaseOpenViewA(h: MsiHandle, sql: GuestPtr<u8>, out: GuestPtr<MsiHandle>) -> u32 {
    code(open_view(h, sql, out))
}

/// `EXECUTE`'s or `INSERT`'s input for view `id`: fields 1 to `count` of
/// `record`, or `count` nulls for no record. A field the record lacks is
/// null; a stream field is `ERROR_FUNCTION_FAILED`.
fn values_input(id: u32, record: MsiHandle, count: u32) -> Result<Bytes, u32> {
    let mut input = host::bytes();
    if input.try_reserve(ExecuteRequest::SIZE).is_err() {
        return Err(ERROR_NOT_ENOUGH_MEMORY);
    }
    input.resize(ExecuteRequest::SIZE, 0);
    ExecuteRequest { view: id, count }.write_to(&mut input);
    let mut push = |field: Option<&Field>| {
        let ok = match field {
            None | Some(Field::Null) => host::push_value(&mut input, value_tag::NULL, 0, &[]),
            Some(Field::Int(i)) => host::push_value(&mut input, value_tag::INT, *i as u32, &[]),
            Some(Field::Str(w)) => match text::utf8_of(w) {
                Some(s) => host::push_value(&mut input, value_tag::STRING, s.len() as u32, &s),
                None => false,
            },
            Some(Field::Stream(_)) => return Err(ERROR_FUNCTION_FAILED),
        };
        if ok { Ok(()) } else { Err(ERROR_NOT_ENOUGH_MEMORY) }
    };
    if record.is_null() {
        (0..count).try_for_each(|_| push(None))?;
    } else {
        let mut objects = OBJECTS.lock();
        let record = objects.record(record)?;
        (1..=count).try_for_each(|n| push(record.get(n)))?;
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
pub extern "system" fn MsiViewExecute(h: MsiHandle, record: MsiHandle) -> u32 {
    code(execute(h, record))
}

fn execute(h: MsiHandle, record: MsiHandle) -> Result<(), u32> {
    let (package, id, markers) = {
        let mut objects = OBJECTS.lock();
        let view = objects.view(h)?;
        if let ViewState::Executed { total, next } = view.state
            && next < total
        {
            return Err(ERROR_FUNCTION_FAILED);
        }
        (view.package.clone(), view.id, view.markers)
    };
    let input = values_input(id, record, markers)?;
    let (outcome, rest) = package.call(op::EXECUTE, &input, host::OUTCOME_ONLY + 4)?;
    let (reason::OK, Some(total)) = (outcome.reason, u32::read_from(&rest)) else {
        return Err(ERROR_FUNCTION_FAILED);
    };
    // The handle may be another view's by now.
    if let Ok(view) = OBJECTS.lock().view(h)
        && view.id == id
        && view.package == package
    {
        view.state = ViewState::Executed { total, next: 0 };
    }
    Ok(())
}

/// A record of one row of `count` values from the host.
fn decode_row(package: &Package, bytes: &[u8], count: u32) -> Option<Record> {
    let mut record = Record::new(count).ok()?;
    let mut at = 0usize;
    for i in 1..=count {
        let v = ValueHeader::read_from(bytes.get(at..)?)?;
        at += ValueHeader::SIZE;
        let value = match v.tag {
            value_tag::NULL => Field::Null,
            value_tag::INT => Field::Int(v.value as i32),
            value_tag::STRING | value_tag::STREAM => {
                let s = bytes.get(at..at + v.value as usize)?;
                at += v.value as usize;
                if v.tag == value_tag::STRING {
                    Field::Str(text::wide_of_utf8(s)?)
                } else {
                    Field::Stream(Stream { package: package.clone(), name: host::bytes_of(s).ok()?, at: 0 })
                }
            }
            _ => return None,
        };
        record.set(i, value).ok()?;
    }
    Some(record)
}

/// `UINT MsiViewFetch(MSIHANDLE hView, MSIHANDLE *phRecord)`: a new record
/// of the next row; `ERROR_NO_MORE_ITEMS` after the last, and
/// `ERROR_FUNCTION_FAILED` before `MsiViewExecute`. Without a row `*phRecord`
/// is 0 (Learn): programs close it whatever the outcome (D1633). Rows come one
/// per host call.
pub extern "system" fn MsiViewFetch(h: MsiHandle, out: GuestPtr<MsiHandle>) -> u32 {
    code(fetch(h, out))
}

fn fetch(h: MsiHandle, out: GuestPtr<MsiHandle>) -> Result<(), u32> {
    let row = {
        let mut objects = OBJECTS.lock();
        let view = objects.view(h)?;
        if out.is_null() {
            return Err(ERROR_INVALID_PARAMETER);
        }
        out.write(MsiHandle::NULL);
        view.take_row()?
    };
    let fetched = fetch_row(&row).and_then(|record| hand_out(Object::Record(record), out));
    if fetched.is_err()
        && let Ok(view) = OBJECTS.lock().view(h)
        && view.id == row.view
        && view.package == row.package
    {
        view.put_back(&row);
    }
    fetched
}

/// The record of `row`, from the host.
fn fetch_row(row: &Row) -> Result<Record, u32> {
    let mut input = [0u8; FetchRequest::SIZE];
    FetchRequest { view: row.view, first: row.index, max: 1, reserved: 0 }.write_to(&mut input);
    let (outcome, rest) = row.package.call(op::FETCH, &input, 4096)?;
    match (outcome.reason, RowsHeader::read_from(&rest)) {
        (reason::OK, Some(header)) if header.count == 1 => {}
        _ => return Err(ERROR_FUNCTION_FAILED),
    }
    decode_row(&row.package, &rest[RowsHeader::SIZE..], row.columns).ok_or(ERROR_FUNCTION_FAILED)
}

/// `UINT MsiViewClose(MSIHANDLE hView)`: releases the result set; the view
/// can execute again (Learn). A view not executed closes too (inferred).
pub extern "system" fn MsiViewClose(h: MsiHandle) -> u32 {
    code(OBJECTS.lock().view(h).map(|view| view.state = ViewState::Prepared))
}

/// `UINT MsiViewModify(MSIHANDLE hView, MSIMODIFY eModifyMode, MSIHANDLE
/// hRecord)`: `MSIMODIFY_INSERT_TEMPORARY` only (D1197), a row that is in the
/// table until the database closes. The view need not have been executed,
/// as Microsoft's own custom actions expect. A row the table does not take
/// (its primary key is there already, Learn) is `ERROR_FUNCTION_FAILED`; the
/// other modes write the database, or read it back, and are
/// `ERROR_CALL_NOT_IMPLEMENTED` (D924).
pub extern "system" fn MsiViewModify(h: MsiHandle, mode: i32, record: MsiHandle) -> u32 {
    code(modify(h, mode, record))
}

fn modify(h: MsiHandle, mode: i32, record: MsiHandle) -> Result<(), u32> {
    let (package, id) = {
        let mut objects = OBJECTS.lock();
        let view = objects.view(h)?;
        (view.package.clone(), view.id)
    };
    if !(MSIMODIFY_SEEK..=MSIMODIFY_VALIDATE_DELETE).contains(&mode) {
        return Err(ERROR_INVALID_PARAMETER);
    }
    if mode != MSIMODIFY_INSERT_TEMPORARY {
        guest_common::log::log(&[b"msi: MsiViewModify adds temporary rows only (D1197); another mode was asked"]);
        return Err(ERROR_CALL_NOT_IMPLEMENTED);
    }
    let count = OBJECTS.lock().record(record)?.count();
    let input = values_input(id, record, count)?;
    let (outcome, _) = package.call(op::INSERT, &input, host::OUTCOME_ONLY)?;
    if outcome.reason == reason::OK { Ok(()) } else { Err(ERROR_FUNCTION_FAILED) }
}

/// `MSIHANDLE MsiGetLastErrorRecord()`: always 0, which Learn gives for no
/// error to report: minwine keeps no error record, so a program that asks
/// after a failure learns nothing more (D1197).
pub extern "system" fn MsiGetLastErrorRecord() -> MsiHandle {
    guest_common::log::log(&[b"msi: MsiGetLastErrorRecord has no record to give (D1197)"]);
    MsiHandle::NULL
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
pub extern "system" fn MsiViewGetColumnInfo(h: MsiHandle, info: u32, out: GuestPtr<MsiHandle>) -> u32 {
    code(column_info(h, info, out))
}

fn column_info(h: MsiHandle, info: u32, out: GuestPtr<MsiHandle>) -> Result<(), u32> {
    let record = {
        let mut objects = OBJECTS.lock();
        let columns = &objects.view(h)?.columns;
        if (info != MSICOLINFO_NAMES && info != MSICOLINFO_TYPES) || out.is_null() {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let mut record = Record::new(columns.count)?;
        fill(&mut record, columns, |c, name| {
            Some(if info == MSICOLINFO_NAMES { text::wide_of_utf8(name) } else { type_text(c) })
        })?;
        record
    };
    hand_out(Object::Record(record), out)
}

// ---------------------------------------------------------------- records

/// `MSIHANDLE MsiCreateRecord(UINT cParams)`: a record of `cParams` null
/// fields, field 0 included; 0 past 65535 fields (Learn) or with no room.
pub extern "system" fn MsiCreateRecord(count: u32) -> MsiHandle {
    if count > MAX_FIELDS {
        return MsiHandle::NULL;
    }
    Record::new(count).and_then(|r| insert(Object::Record(r))).unwrap_or(MsiHandle::NULL)
}

/// `UINT MsiRecordGetFieldCount(MSIHANDLE hRecord)`: the count, or
/// `(UINT)-1` for a handle that is not a record (Learn).
pub extern "system" fn MsiRecordGetFieldCount(h: MsiHandle) -> u32 {
    OBJECTS.lock().record(h).map_or(u32::MAX, |r| r.count())
}

/// `BOOL MsiRecordIsNull(MSIHANDLE hRecord, UINT iField)`: TRUE for a
/// null field or one past the count, FALSE for a bad handle (Learn).
pub extern "system" fn MsiRecordIsNull(h: MsiHandle, field: u32) -> u32 {
    OBJECTS.lock().record(h).map_or(0, |r| u32::from(r.is_null(field)))
}

/// `int MsiRecordGetInteger(MSIHANDLE hRecord, UINT iField)`: the integer,
/// a string field's integer value, else `MSI_NULL_INTEGER` (Learn).
pub extern "system" fn MsiRecordGetInteger(h: MsiHandle, field: u32) -> i32 {
    OBJECTS.lock().record(h).map_or(MSI_NULL_INTEGER, |r| r.integer(field))
}

/// `UINT MsiRecordSetInteger(MSIHANDLE hRecord, UINT iField, int iValue)`:
/// `MSI_NULL_INTEGER` sets null; a field past the count is
/// `ERROR_INVALID_PARAMETER` (Learn).
pub extern "system" fn MsiRecordSetInteger(h: MsiHandle, field: u32, value: i32) -> u32 {
    code(set_field(h, field, if value == MSI_NULL_INTEGER { Field::Null } else { Field::Int(value) }))
}

/// Put `value` in field `field` of record `h`.
fn set_field(h: MsiHandle, field: u32, value: Field) -> Result<(), u32> {
    let old = OBJECTS.lock().record(h)?.set(field, value)?;
    // A stream may have the last of its package: dropped unlocked.
    drop(old);
    Ok(())
}

fn set_string<C: Char>(h: MsiHandle, field: u32, value: GuestPtr<C>) -> Result<(), u32> {
    // An empty or NULL string is a null field (inferred: Windows
    // Installer has no empty strings).
    let value = match text_or_none(value)? {
        Some(w) if !w.is_empty() => Field::Str(w),
        _ => Field::Null,
    };
    set_field(h, field, value)
}

/// `UINT MsiRecordSetStringW(MSIHANDLE hRecord, UINT iField, LPCWSTR
/// szValue)`.
pub extern "system" fn MsiRecordSetStringW(h: MsiHandle, field: u32, value: GuestPtr<u16>) -> u32 {
    code(set_string(h, field, value))
}

/// `MsiRecordSetStringA`: [`MsiRecordSetStringW`] with an ANSI string.
pub extern "system" fn MsiRecordSetStringA(h: MsiHandle, field: u32, value: GuestPtr<u8>) -> u32 {
    code(set_string(h, field, value))
}

fn get_string<C: Char>(h: MsiHandle, field: u32, out: TextOut<C>) -> Result<(), u32> {
    let text = OBJECTS.lock().record(h)?.text(field)?;
    out.write(&text)
}

/// `UINT MsiRecordGetStringW(MSIHANDLE hRecord, UINT iField, LPWSTR
/// szValueBuf, LPDWORD pcchValueBuf)`: Learn's `ERROR_MORE_DATA` protocol
/// ([`TextOut::write`]).
pub extern "system" fn MsiRecordGetStringW(h: MsiHandle, field: u32, buf: GuestPtr<u16>, count: GuestPtr<u32>) -> u32 {
    code(get_string(h, field, TextOut { buf, count }))
}

/// `MsiRecordGetStringA`: [`MsiRecordGetStringW`] in ANSI, counted in
/// bytes.
pub extern "system" fn MsiRecordGetStringA(h: MsiHandle, field: u32, buf: GuestPtr<u8>, count: GuestPtr<u32>) -> u32 {
    code(get_string(h, field, TextOut { buf, count }))
}

/// `UINT MsiRecordDataSize(MSIHANDLE hRecord, UINT iField)`: 0 for null,
/// `sizeof(int)` for an integer, a string's length in characters, a
/// stream's size in bytes; 0 for a bad handle (Learn).
pub extern "system" fn MsiRecordDataSize(h: MsiHandle, field: u32) -> u32 {
    data_size(h, field).unwrap_or(0)
}

fn data_size(h: MsiHandle, field: u32) -> Result<u32, u32> {
    let (package, name) = {
        let mut objects = OBJECTS.lock();
        match objects.record(h)?.get(field) {
            None | Some(Field::Null) => return Ok(0),
            Some(Field::Int(_)) => return Ok(4),
            Some(Field::Str(w)) => return Ok(w.len() as u32),
            Some(Field::Stream(s)) => (s.package.clone(), host::bytes_of(&s.name)?),
        }
    };
    let size = package.stream_size(&name).ok_or(ERROR_FUNCTION_FAILED)?;
    Ok(size.min(u64::from(u32::MAX)) as u32)
}

/// `UINT MsiRecordReadStream(MSIHANDLE hRecord, UINT iField, char
/// *szDataBuf, DWORD *pcbDataBuf)`: with a buffer, the next bytes of the
/// stream, at most `*pcbDataBuf`, their count back; with none, the bytes
/// left (Learn). A field that is not a stream is `ERROR_INVALID_DATATYPE`
/// (inferred).
pub extern "system" fn MsiRecordReadStream(h: MsiHandle, field: u32, buf: GuestPtr<u8>, count: GuestPtr<u32>) -> u32 {
    code(read_stream(h, field, buf, count))
}

fn read_stream(h: MsiHandle, field: u32, buf: GuestPtr<u8>, count: GuestPtr<u32>) -> Result<(), u32> {
    if count.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let (package, name, start) = {
        let mut objects = OBJECTS.lock();
        let stream = objects.record(h)?.stream(field)?;
        (stream.package.clone(), host::bytes_of(&stream.name)?, stream.at)
    };
    let size = package.stream_size(&name).ok_or(ERROR_FUNCTION_FAILED)?;
    if buf.is_null() {
        count.write(size.saturating_sub(start).min(u64::from(u32::MAX)) as u32);
        return Ok(());
    }
    let room = u64::from(count.read());
    // These bytes are this call's: another one goes on behind them (D1350).
    let (at, want) = {
        let mut objects = OBJECTS.lock();
        let stream = objects.record(h)?.stream(field)?;
        let (at, want) = (stream.at, room.min(size.saturating_sub(stream.at)));
        stream.at += want;
        (at, want)
    };
    let read = copy_stream(&package, &name, at, GuestSlice::new(buf, want as usize));
    match read {
        Ok(()) => count.write(want as u32),
        // Give them back, unless another call went on.
        Err(_) => {
            if let Ok(record) = OBJECTS.lock().record(h)
                && let Ok(stream) = record.stream(field)
                && stream.at == at + want
            {
                stream.at = at;
            }
        }
    }
    read
}

/// The bytes of stream `name` from `at`, to fill `out`.
fn copy_stream(package: &Package, name: &[u8], at: u64, out: GuestSlice<u8>) -> Result<(), u32> {
    let mut done = 0;
    while done < out.len() {
        let room = (out.len() - done).min(host::CHUNK as usize);
        let (outcome, rest) = package.stream_chunk(name, at + done as u64, room)?;
        let data = rest.get(8..).unwrap_or(&[]);
        if outcome.reason != reason::OK || data.is_empty() {
            return Err(ERROR_FUNCTION_FAILED);
        }
        let take = data.len().min(out.len() - done);
        GuestSlice::new(out.ptr().add(done), take).copy_from(&data[..take]);
        done += take;
    }
    Ok(())
}

/// `UINT MsiRecordClearData(MSIHANDLE hRecord)`: every field null (Learn).
pub extern "system" fn MsiRecordClearData(h: MsiHandle) -> u32 {
    let package = OBJECTS.lock().record(h).map(Record::clear);
    code(package.map(drop))
}

// ---------------------------------------------------- summary information

fn get_summary<C: Char>(h: MsiHandle, path: GuestPtr<C>, out: GuestPtr<MsiHandle>) -> Result<(), u32> {
    let path = h.is_null().then(|| text_in(path));
    if out.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let package = match path {
        Some(path) => Package::open(&path?)?,
        None => OBJECTS.lock().database(h)?.clone(),
    };
    let summary = package.summary()?.ok_or(ERROR_FUNCTION_FAILED)?;
    hand_out(Object::Summary(summary), out)
}

/// `UINT MsiGetSummaryInformationW(MSIHANDLE hDatabase, LPCWSTR
/// szDatabasePath, UINT uiUpdateCount, MSIHANDLE *phSummaryInfo)`: the
/// database's, or with `hDatabase` 0 the package at the path's (Learn).
/// The update count is accepted; no property can be set (D924).
pub extern "system" fn MsiGetSummaryInformationW(
    h: MsiHandle,
    path: GuestPtr<u16>,
    _updates: u32,
    out: GuestPtr<MsiHandle>,
) -> u32 {
    code(get_summary(h, path, out))
}

/// `MsiGetSummaryInformationA`: [`MsiGetSummaryInformationW`] with an ANSI
/// path.
pub extern "system" fn MsiGetSummaryInformationA(
    h: MsiHandle,
    path: GuestPtr<u8>,
    _updates: u32,
    out: GuestPtr<MsiHandle>,
) -> u32 {
    code(get_summary(h, path, out))
}

/// `UINT MsiSummaryInfoGetPropertyCount(MSIHANDLE hSummaryInfo, PUINT
/// puiPropertyCount)`.
pub extern "system" fn MsiSummaryInfoGetPropertyCount(h: MsiHandle, out: GuestPtr<u32>) -> u32 {
    code(property_count(h, out))
}

fn property_count(h: MsiHandle, out: GuestPtr<u32>) -> Result<(), u32> {
    let count = OBJECTS.lock().summary(h)?.count().ok_or(ERROR_FUNCTION_FAILED)?;
    if out.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    out.write(count);
    Ok(())
}

/// `MsiSummaryInfoGetProperty`'s output pointers.
struct PropertyOut<C> {
    kind: GuestPtr<u32>,
    int: GuestPtr<i32>,
    time: GuestPtr<FileTime>,
    text: TextOut<C>,
}

fn summary_property<C: Char>(h: MsiHandle, pid: u32, out: PropertyOut<C>) -> Result<(), u32> {
    if pid > 19 {
        return Err(ERROR_UNKNOWN_PROPERTY);
    }
    let found = {
        let mut objects = OBJECTS.lock();
        match objects.summary(h)?.property(pid)? {
            Some((e, s)) => Some((e, text::wide_of_utf8(s).ok_or(ERROR_NOT_ENOUGH_MEMORY)?)),
            None => None,
        }
    };
    if !out.kind.is_null() {
        // An absent property is VT_EMPTY (Learn).
        out.kind.write(found.as_ref().map_or(0, |(e, _)| e.vt));
    }
    let Some((e, text)) = found else { return Ok(()) };
    match e.vt {
        vt::I2 | vt::I4 => {
            if !out.int.is_null() {
                out.int.write(e.value as i32);
            }
        }
        vt::FILETIME => {
            if !out.time.is_null() {
                out.time.write(FileTime::from_ticks(e.value));
            }
        }
        _ => return out.text.write(&text),
    }
    Ok(())
}

/// `UINT MsiSummaryInfoGetPropertyW(MSIHANDLE hSummaryInfo, UINT uiProperty,
/// PUINT puiDataType, LPINT piValue, PFILETIME pftValue, LPWSTR szValueBuf,
/// LPDWORD pcchValueBuf)`: the property's type and value, `VT_EMPTY` for
/// one the package lacks; a property id past 19 is
/// `ERROR_UNKNOWN_PROPERTY` (Learn).
pub extern "system" fn MsiSummaryInfoGetPropertyW(
    h: MsiHandle,
    pid: u32,
    kind: GuestPtr<u32>,
    int: GuestPtr<i32>,
    time: GuestPtr<FileTime>,
    buf: GuestPtr<u16>,
    count: GuestPtr<u32>,
) -> u32 {
    code(summary_property(h, pid, PropertyOut { kind, int, time, text: TextOut { buf, count } }))
}

/// `MsiSummaryInfoGetPropertyA`: [`MsiSummaryInfoGetPropertyW`] in ANSI.
pub extern "system" fn MsiSummaryInfoGetPropertyA(
    h: MsiHandle,
    pid: u32,
    kind: GuestPtr<u32>,
    int: GuestPtr<i32>,
    time: GuestPtr<FileTime>,
    buf: GuestPtr<u8>,
    count: GuestPtr<u32>,
) -> u32 {
    code(summary_property(h, pid, PropertyOut { kind, int, time, text: TextOut { buf, count } }))
}
