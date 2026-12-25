//! The host side of `MinwineMsi` (D921): the operations of
//! `nt_types::msi` over the packages a process opened.
//!
//! The NT layer's adapter checks the call's pointers and lengths, copies
//! the input in and the answer out, and reads the files behind the NT
//! handles the guest passes. Everything else is here, testable without the
//! runtime: the package ids, the encoding, the paging and the cabinet cache.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use msi::{ColumnType, PackageType};
use nt_types::NtStatus;
use nt_types::abi::Plain;
use nt_types::msi::{
    Chunk, ChunkHeader, ColumnRecord, ExecuteRequest, FetchRequest, FileRequest, MAX_TRANSFER, Outcome, RowsHeader,
    RowsRequest, SummaryEntry, SummaryHeader, ValueHeader, ViewHeader, bad_query, column_flags, column_kind, op,
    package_type, read_str, reason, value_tag, vt,
};
use redist::cab::{CabError, Cabinet};

use crate::query::{self, Bad, Kind, Plan};
use crate::{Package, Table, Value};

/// A call's answer: the bytes for the output, and the `ReturnLength`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub bytes: Vec<u8>,
    pub return_length: u32,
}

/// A call that was wrong. `needed` is the `ReturnLength` to report with
/// `STATUS_BUFFER_TOO_SMALL`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused {
    pub status: NtStatus,
    pub needed: Option<u32>,
}

impl Refused {
    fn status(status: NtStatus) -> Refused {
        Refused { status, needed: None }
    }

    fn too_small(needed: usize) -> Refused {
        Refused { status: NtStatus::BUFFER_TOO_SMALL, needed: Some(needed as u32) }
    }
}

fn invalid() -> Refused {
    Refused::status(NtStatus::INVALID_PARAMETER)
}

/// One open package and what was read from it. `msi::Package` is not
/// `Send` and the NT layer is, so the package is kept as its bytes, with
/// the answers that need no rows computed at `OPEN`; it is reopened, over
/// the same bytes, only to read a table, a stream or a cabinet the cache
/// does not hold.
struct Open {
    bytes: Arc<[u8]>,
    summary: Vec<u8>,
    names: Vec<String>,
    schema: BTreeMap<String, Schema>,
    tables: BTreeMap<String, Table>,
    /// The prepared views, by id (D923).
    views: BTreeMap<u32, View>,
    /// The last view id given; ids start at 1 and are never reused.
    last_view: u32,
    /// The last stream read whole, for paging.
    stream: Option<(String, Vec<u8>)>,
    /// The last cabinet's files, by key, for paging and for the files that
    /// follow (InstallFiles asks for them in sequence order). The whole
    /// cabinet is decompressed at its first request; a cabinet larger than
    /// memory is a known limit of this first version (D921, sub-slice 3a).
    cabinet: Option<(String, BTreeMap<String, Vec<u8>>)>,
}

/// One table's columns.
struct Schema {
    /// The `COLUMNS` answer.
    answer: Vec<u8>,
    /// The primary key columns, for stream names.
    keys: Vec<usize>,
    /// Each column's record and name, for `PREPARE`.
    columns: Vec<(ColumnRecord, String)>,
}

/// A prepared view and, once executed, its rows.
struct View {
    plan: Plan,
    rows: Option<query::Rows>,
}

/// The packages of one process.
#[derive(Default)]
pub struct Service {
    packages: BTreeMap<u64, Open>,
    /// The last id given; ids start at 1 and are never reused.
    last: u64,
}

impl std::fmt::Debug for Service {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Service").field("open", &self.packages.len()).field("last", &self.last).finish()
    }
}

/// Reads the whole file behind a guest NT handle.
pub type ReadFile<'a> = dyn FnMut(u64) -> Result<Vec<u8>, NtStatus> + 'a;

impl Service {
    pub fn new() -> Service {
        Service::default()
    }

    /// Run `operation` on package `handle` with `input`, answering at most
    /// `capacity` bytes.
    pub fn call(
        &mut self,
        handle: u64,
        operation: u32,
        input: &[u8],
        capacity: usize,
        read: &mut ReadFile<'_>,
    ) -> Result<Reply, Refused> {
        if input.len() > MAX_TRANSFER as usize || capacity > MAX_TRANSFER as usize {
            return Err(invalid());
        }
        if operation == op::OPEN {
            return self.open(handle, input, capacity, read);
        }
        if !matches!(
            operation,
            op::SUMMARY
                | op::TABLES
                | op::COLUMNS
                | op::ROWS
                | op::STREAM
                | op::FILE
                | op::CLOSE
                | op::PREPARE
                | op::EXECUTE
                | op::FETCH
                | op::FINISH
                | op::INSERT
        ) {
            return Err(invalid());
        }
        if operation == op::CLOSE {
            self.packages.remove(&handle).ok_or(Refused::status(NtStatus::INVALID_HANDLE))?;
            return whole(outcome(reason::OK), capacity);
        }
        let open = self.packages.get_mut(&handle).ok_or(Refused::status(NtStatus::INVALID_HANDLE))?;
        match operation {
            op::SUMMARY => {
                if !input.is_empty() {
                    return Err(invalid());
                }
                whole(open.summary.clone(), capacity)
            }
            op::TABLES => {
                if !input.is_empty() {
                    return Err(invalid());
                }
                let mut out = outcome(reason::OK);
                out.extend_from_slice(&(open.names.len() as u32).to_le_bytes());
                for name in &open.names {
                    push_str(&mut out, name);
                }
                whole(out, capacity)
            }
            op::COLUMNS => {
                let name = only_str(input)?;
                match open.schema.get(name) {
                    Some(table) => whole(table.answer.clone(), capacity),
                    None => whole(outcome(reason::NO_TABLE), capacity),
                }
            }
            op::ROWS => {
                let request = RowsRequest::read_from(input).ok_or_else(invalid)?;
                let name = only_str(&input[RowsRequest::SIZE..])?;
                rows(open, name, request, capacity)
            }
            op::STREAM => {
                let chunk = Chunk::read_from(input).ok_or_else(invalid)?;
                let name = only_str(&input[Chunk::SIZE..])?;
                stream(open, name, chunk.offset, capacity)
            }
            op::PREPARE => prepare(open, only_str(input)?, capacity),
            op::EXECUTE => {
                let request = ExecuteRequest::read_from(input).ok_or_else(invalid)?;
                execute(open, request, &input[ExecuteRequest::SIZE..], capacity)
            }
            op::INSERT => {
                let request = ExecuteRequest::read_from(input).ok_or_else(invalid)?;
                insert(open, request, &input[ExecuteRequest::SIZE..], capacity)
            }
            op::FETCH => {
                let request = FetchRequest::read_from(input).ok_or_else(invalid)?;
                if input.len() != FetchRequest::SIZE || request.reserved != 0 {
                    return Err(invalid());
                }
                fetch(open, request, capacity)
            }
            op::FINISH => {
                if input.len() != 4 {
                    return Err(invalid());
                }
                let id = u32::read_from(input).ok_or_else(invalid)?;
                open.views.remove(&id).ok_or(Refused::status(NtStatus::INVALID_HANDLE))?;
                whole(outcome(reason::OK), capacity)
            }
            _ => {
                let request = FileRequest::read_from(input).ok_or_else(invalid)?;
                let (cabinet, at) = read_str_at(input, FileRequest::SIZE, request.cabinet_len)?;
                let (key, end) = read_str_at(input, at, request.key_len)?;
                if end != input.len() || cabinet.is_empty() || key.is_empty() {
                    return Err(invalid());
                }
                file(open, cabinet, request.cabinet_file, key, request.offset, capacity, read)
            }
        }
    }

    fn open(&mut self, handle: u64, input: &[u8], capacity: usize, read: &mut ReadFile<'_>) -> Result<Reply, Refused> {
        if handle != 0 || input.len() != 8 {
            return Err(invalid());
        }
        let file = u64::read_from(input).ok_or_else(invalid)?;
        let bytes = read(file).map_err(Refused::status)?;
        let bytes: Arc<[u8]> = Arc::from(bytes);
        let Ok(package) = Package::open_shared(bytes.clone()) else {
            return whole(outcome(reason::NOT_PACKAGE), capacity);
        };
        let names = package.table_names();
        let schema = names.iter().filter_map(|n| Some((n.clone(), columns(&package, n)?))).collect();
        let summary = summary(&package);
        let mut out = outcome(reason::OK);
        let id = self.last + 1;
        out.extend_from_slice(&id.to_le_bytes());
        // Check the answer fits before the id is taken.
        let reply = whole(out, capacity)?;
        self.last = id;
        let open = Open {
            bytes,
            summary,
            names,
            schema,
            tables: BTreeMap::new(),
            views: BTreeMap::new(),
            last_view: 0,
            stream: None,
            cabinet: None,
        };
        self.packages.insert(id, open);
        Ok(reply)
    }
}

fn push_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn outcome(reason: u32) -> Vec<u8> {
    let mut out = vec![0; Outcome::SIZE];
    Outcome { reason, detail: 0 }.write_to(&mut out);
    out
}

/// An answer that must fit whole.
fn whole(bytes: Vec<u8>, capacity: usize) -> Result<Reply, Refused> {
    if bytes.len() > capacity {
        return Err(Refused::too_small(bytes.len()));
    }
    let return_length = bytes.len() as u32;
    Ok(Reply { bytes, return_length })
}

/// The input is exactly one string, its length included.
fn only_str(input: &[u8]) -> Result<&str, Refused> {
    match read_str(input, 0) {
        Some((s, end)) if end == input.len() && !s.is_empty() => Ok(s),
        _ => Err(invalid()),
    }
}

/// `len` bytes of UTF-8 at `at`, and the position after them.
fn read_str_at(input: &[u8], at: usize, len: u32) -> Result<(&str, usize), Refused> {
    let end = at.checked_add(len as usize).ok_or_else(invalid)?;
    let bytes = input.get(at..end).ok_or_else(invalid)?;
    Ok((std::str::from_utf8(bytes).map_err(|_| invalid())?, end))
}

/// FILETIME: 100 ns units since 1601-01-01.
fn filetime(time: SystemTime) -> u64 {
    const UNIX_TO_1601: u64 = 11_644_473_600;
    match time.duration_since(UNIX_EPOCH) {
        Ok(d) => (d.as_secs() + UNIX_TO_1601) * 10_000_000 + u64::from(d.subsec_nanos() / 100),
        Err(before) => {
            let back = before.duration();
            (UNIX_TO_1601 * 10_000_000)
                .saturating_sub(back.as_secs() * 10_000_000 + u64::from(back.subsec_nanos() / 100))
        }
    }
}

/// The summary information properties the package holds.
///
/// Inferred, not stated: the `msi` crate gives the Template (PID 7) and
/// the Revision Number (PID 9) only parsed, so their text is rebuilt:
/// `arch;lang,lang` and `{GUID}` in upper case. A package whose own text
/// differs in form (a lower-case GUID, a Template without `;`) is
/// answered in this form.
fn summary(package: &Package) -> Vec<u8> {
    let info = package.db.summary_info();
    let mut entries: Vec<(u32, u32, u64, Option<String>)> = Vec::new();
    let mut text = |pid: u32, value: Option<String>| {
        if let Some(value) = value {
            entries.push((pid, vt::LPSTR, value.len() as u64, Some(value)));
        }
    };
    text(2, info.title().map(str::to_owned));
    text(3, info.subject().map(str::to_owned));
    text(4, info.author().map(str::to_owned));
    let keywords = info.keywords();
    text(5, (!keywords.is_empty()).then(|| keywords.join("; ")));
    text(6, info.comments().map(str::to_owned));
    let languages = info.languages();
    let template = match (info.arch(), languages.is_empty()) {
        (None, true) => None,
        (arch, _) => {
            let langs: Vec<String> = languages.iter().map(|l| u16::from(*l).to_string()).collect();
            Some(format!("{};{}", arch.unwrap_or(""), langs.join(",")))
        }
    };
    text(7, template);
    text(8, info.last_saved_by().map(str::to_owned));
    text(9, info.uuid().map(|u| format!("{{{}}}", u.to_string().to_uppercase())));
    text(18, info.creating_application().map(str::to_owned));
    entries.push((1, vt::I2, info.codepage().id() as u16 as u64, None));
    for (pid, time) in [(11, info.last_printed()), (12, info.creation_time()), (13, info.last_saved_time())] {
        if let Some(time) = time {
            entries.push((pid, vt::FILETIME, filetime(time), None));
        }
    }
    for (pid, value) in
        [(14, info.page_count()), (15, info.word_count()), (16, info.character_count()), (19, info.doc_security())]
    {
        if let Some(value) = value {
            entries.push((pid, vt::I4, value as u32 as u64, None));
        }
    }
    entries.sort_by_key(|e| e.0);
    let kind = match package.package_type() {
        PackageType::Installer => package_type::INSTALLER,
        PackageType::Patch => package_type::PATCH,
        PackageType::Transform => package_type::TRANSFORM,
    };
    let mut out = outcome(reason::OK);
    let at = out.len();
    out.resize(at + SummaryHeader::SIZE, 0);
    SummaryHeader { package_type: kind, count: entries.len() as u32 }.write_to(&mut out[at..]);
    for (pid, vt, value, text) in entries {
        let at = out.len();
        out.resize(at + SummaryEntry::SIZE, 0);
        SummaryEntry { pid, vt, value }.write_to(&mut out[at..]);
        if let Some(text) = text {
            out.extend_from_slice(text.as_bytes());
        }
    }
    out
}

/// Table `name`'s columns.
fn columns(package: &Package, name: &str) -> Option<Schema> {
    let table = package.db.get_table(name)?;
    let keys = table.columns().iter().enumerate().filter(|(_, c)| c.is_primary_key()).map(|(i, _)| i).collect();
    let mut out = outcome(reason::OK);
    out.extend_from_slice(&(table.columns().len() as u32).to_le_bytes());
    let mut records = Vec::new();
    for column in table.columns() {
        let (kind, width) = match column.coltype() {
            ColumnType::Int16 => (column_kind::INT16, 0),
            ColumnType::Int32 => (column_kind::INT32, 0),
            ColumnType::Str(width) => (column_kind::STRING, width as u32),
            ColumnType::Binary => (column_kind::BINARY, 0),
        };
        let mut flags = 0;
        if column.is_nullable() {
            flags |= column_flags::NULLABLE;
        }
        if column.is_primary_key() {
            flags |= column_flags::PRIMARY_KEY;
        }
        if column.is_localizable() {
            flags |= column_flags::LOCALIZABLE;
        }
        let record = ColumnRecord { kind, flags, width, name_len: column.name().len() as u32 };
        push_column(&mut out, &record, column.name());
        records.push((record, column.name().to_owned()));
    }
    Some(Schema { answer: out, keys, columns: records })
}

/// A [`ColumnRecord`] and its name.
fn push_column(out: &mut Vec<u8>, record: &ColumnRecord, name: &str) {
    let at = out.len();
    out.resize(at + ColumnRecord::SIZE, 0);
    record.write_to(&mut out[at..]);
    out.extend_from_slice(name.as_bytes());
}

/// A row's encoded values. A stream column's value is the stream's name:
/// the table name and the row's primary keys, joined by `.` (Microsoft's
/// documentation of binary data in a table).
fn encode_row(name: &str, keys: &[usize], row: &[Value]) -> Vec<u8> {
    let mut out = Vec::new();
    for value in row {
        encode_value(&mut out, name, keys, row, value);
    }
    out
}

/// One value of `row` (of table `name`, primary key columns `keys`).
fn encode_value(out: &mut Vec<u8>, name: &str, keys: &[usize], row: &[Value], value: &Value) {
    let mut put = |tag: u32, value: u32, text: Option<&str>| {
        let at = out.len();
        out.resize(at + ValueHeader::SIZE, 0);
        ValueHeader { tag, value }.write_to(&mut out[at..]);
        if let Some(text) = text {
            out.extend_from_slice(text.as_bytes());
        }
    };
    match value {
        Value::Null => put(value_tag::NULL, 0, None),
        Value::Int(i) => put(value_tag::INT, *i as u32, None),
        Value::Str(s) => put(value_tag::STRING, s.len() as u32, Some(s)),
        Value::Binary => {
            let mut stream = name.to_owned();
            for &k in keys {
                stream.push('.');
                match &row[k] {
                    Value::Str(s) => stream.push_str(s),
                    Value::Int(i) => stream.push_str(&i.to_string()),
                    _ => {}
                }
            }
            put(value_tag::STREAM, stream.len() as u32, Some(&stream));
        }
    }
}

/// Read table `name` into the cache; the outcome reason when it cannot.
fn load(open: &mut Open, name: &str) -> Result<(), u32> {
    if open.tables.contains_key(name) {
        return Ok(());
    }
    let Ok(mut package) = Package::open_shared(open.bytes.clone()) else { return Err(reason::CORRUPT) };
    match package.table(name) {
        Ok(Some(table)) => {
            open.tables.insert(name.to_owned(), table);
            Ok(())
        }
        Ok(None) => Err(reason::NO_TABLE),
        Err(_) => Err(reason::CORRUPT),
    }
}

/// [`RowsHeader`] and as many of `total` rows from `first` as fit, each
/// encoded by `row`; the first must fit.
fn page(
    total: usize,
    first: usize,
    max: u32,
    capacity: usize,
    mut row: impl FnMut(usize) -> Vec<u8>,
) -> Result<Reply, Refused> {
    if first > total {
        return Err(invalid());
    }
    let head = Outcome::SIZE + RowsHeader::SIZE;
    if capacity < head {
        return Err(Refused::too_small(head));
    }
    let mut body = Vec::new();
    let mut count = 0usize;
    for i in first..total {
        if max != 0 && count == max as usize {
            break;
        }
        let encoded = row(i);
        if head + body.len() + encoded.len() > capacity {
            if count == 0 {
                return Err(Refused::too_small(head + encoded.len()));
            }
            break;
        }
        body.extend_from_slice(&encoded);
        count += 1;
    }
    let mut out = outcome(reason::OK);
    let at = out.len();
    out.resize(at + RowsHeader::SIZE, 0);
    RowsHeader { total: total as u32, count: count as u32 }.write_to(&mut out[at..]);
    out.extend_from_slice(&body);
    let return_length = out.len() as u32;
    Ok(Reply { bytes: out, return_length })
}

fn rows(open: &mut Open, name: &str, request: RowsRequest, capacity: usize) -> Result<Reply, Refused> {
    if !open.schema.contains_key(name) {
        return whole(outcome(reason::NO_TABLE), capacity);
    }
    if let Err(why) = load(open, name) {
        return whole(outcome(why), capacity);
    }
    let keys = &open.schema[name].keys;
    let table = &open.tables[name];
    page(table.rows.len(), request.first as usize, request.max, capacity, |i| encode_row(name, keys, &table.rows[i]))
}

/// The view outcome of a refused query.
fn refusal(bad: Bad) -> Vec<u8> {
    let detail = match bad {
        Bad::NoTable => return outcome(reason::NO_TABLE),
        Bad::Syntax => bad_query::SYNTAX,
        Bad::NoColumn => bad_query::NO_COLUMN,
        Bad::Ambiguous => bad_query::AMBIGUOUS,
        Bad::Type => bad_query::TYPE,
        Bad::TooManyOperations => bad_query::TOO_MANY_OPERATIONS,
    };
    let mut out = vec![0; Outcome::SIZE];
    Outcome { reason: reason::BAD_QUERY, detail }.write_to(&mut out);
    out
}

fn prepare(open: &mut Open, sql: &str, capacity: usize) -> Result<Reply, Refused> {
    let schema = |table: &str| -> Option<Vec<query::Column>> {
        let t = open.schema.get(table)?;
        let kind = |r: &ColumnRecord| match r.kind {
            column_kind::INT16 | column_kind::INT32 => Kind::Int,
            column_kind::STRING => Kind::Str,
            _ => Kind::Stream,
        };
        Some(t.columns.iter().map(|(r, n)| query::Column { name: n.clone(), kind: kind(r) }).collect())
    };
    let plan = match query::prepare(sql, &schema) {
        Ok(plan) => plan,
        Err(bad) => return whole(refusal(bad), capacity),
    };
    let id = open.last_view.checked_add(1).ok_or(Refused::status(NtStatus::INSUFFICIENT_RESOURCES))?;
    let mut out = outcome(reason::OK);
    let at = out.len();
    out.resize(at + ViewHeader::SIZE, 0);
    let header = ViewHeader { view: id, markers: plan.markers as u32, count: plan.output.len() as u32, reserved: 0 };
    header.write_to(&mut out[at..]);
    for r in &plan.output {
        let (record, name) = &open.schema[&plan.tables[r.table]].columns[r.column];
        push_column(&mut out, record, name);
    }
    let reply = whole(out, capacity)?;
    open.last_view = id;
    open.views.insert(id, View { plan, rows: None });
    Ok(reply)
}

/// The values of `EXECUTE` or `INSERT`: exactly `count` NULL, INT or STRING.
fn values(input: &[u8], count: u32) -> Result<Vec<Value>, Refused> {
    let mut out = Vec::new();
    let mut at = 0;
    for _ in 0..count {
        let h = ValueHeader::read_from(input.get(at..).ok_or_else(invalid)?).ok_or_else(invalid)?;
        at += ValueHeader::SIZE;
        out.push(match h.tag {
            value_tag::NULL if h.value == 0 => Value::Null,
            value_tag::INT => Value::Int(h.value as i32),
            value_tag::STRING => {
                let (s, end) = read_str_at(input, at, h.value)?;
                at = end;
                Value::Str(s.to_owned())
            }
            _ => return Err(invalid()),
        });
    }
    if at != input.len() {
        return Err(invalid());
    }
    Ok(out)
}

fn execute(open: &mut Open, request: ExecuteRequest, input: &[u8], capacity: usize) -> Result<Reply, Refused> {
    let view = open.views.get(&request.view).ok_or(Refused::status(NtStatus::INVALID_HANDLE))?;
    if request.count as usize != view.plan.markers {
        return Err(invalid());
    }
    let params = values(input, request.count)?;
    let names = view.plan.tables.clone();
    for name in &names {
        if let Err(why) = load(open, name) {
            return whole(outcome(why), capacity);
        }
    }
    let tables: Vec<&[Vec<Value>]> = names.iter().map(|n| open.tables[n].rows.as_slice()).collect();
    let view = open.views.get_mut(&request.view).ok_or(Refused::status(NtStatus::INVALID_HANDLE))?;
    let Ok(rows) = view.plan.execute(&tables, &params) else {
        view.rows = None;
        return whole(outcome(reason::UNSUPPORTED), capacity);
    };
    let mut out = outcome(reason::OK);
    out.extend_from_slice(&(rows.len() as u32).to_le_bytes());
    let reply = whole(out, capacity)?;
    view.rows = Some(rows);
    Ok(reply)
}

/// Add a temporary row through a view of one table (D1197). A view's rows
/// are row numbers, so the ones already executed stay as they are.
fn insert(open: &mut Open, request: ExecuteRequest, input: &[u8], capacity: usize) -> Result<Reply, Refused> {
    let view = open.views.get(&request.view).ok_or(Refused::status(NtStatus::INVALID_HANDLE))?;
    let given = values(input, request.count)?;
    let [name] = &view.plan.tables[..] else { return whole(outcome(reason::REFUSED_ROW), capacity) };
    let name = name.clone();
    if given.len() > view.plan.output.len() {
        return whole(outcome(reason::REFUSED_ROW), capacity);
    }
    let columns: Vec<usize> = view.plan.output.iter().map(|r| r.column).collect();
    if let Err(why) = load(open, &name) {
        return whole(outcome(why), capacity);
    }
    let schema = &open.schema[&name];
    let mut row = vec![Value::Null; schema.columns.len()];
    for (value, column) in given.into_iter().zip(columns) {
        row[column] = value;
    }
    for (value, (record, _)) in row.iter_mut().zip(&schema.columns) {
        let Some(fits) = fit(std::mem::replace(value, Value::Null), record) else {
            return whole(outcome(reason::REFUSED_ROW), capacity);
        };
        *value = fits;
    }
    let table = open.tables.get_mut(&name).expect("loaded above");
    if table.rows.iter().any(|r| schema.keys.iter().all(|&k| r[k] == row[k])) {
        return whole(outcome(reason::REFUSED_ROW), capacity);
    }
    let reply = whole(outcome(reason::OK), capacity)?;
    table.rows.push(row);
    Ok(reply)
}

/// `value` as `column` holds it: an integer column takes a string of
/// digits, a string column an integer as text (both inferred, from the
/// record functions, which read a field either way). `None` when the column
/// does not take it.
fn fit(value: Value, column: &ColumnRecord) -> Option<Value> {
    let int = |i: i32| match column.kind {
        column_kind::INT16 => i16::try_from(i).is_ok().then_some(Value::Int(i)),
        _ => Some(Value::Int(i)),
    };
    match (value, column.kind) {
        (Value::Null, _) => (column.flags & column_flags::NULLABLE != 0).then_some(Value::Null),
        (_, column_kind::BINARY) => None,
        (Value::Int(i), column_kind::STRING) => Some(Value::Str(i.to_string())),
        (Value::Str(s), column_kind::STRING) => Some(Value::Str(s)),
        (Value::Int(i), _) => int(i),
        (Value::Str(s), _) => int(s.parse().ok()?),
        (Value::Binary, _) => None,
    }
}

fn fetch(open: &mut Open, request: FetchRequest, capacity: usize) -> Result<Reply, Refused> {
    let view = open.views.get(&request.view).ok_or(Refused::status(NtStatus::INVALID_HANDLE))?;
    let rows = view.rows.as_ref().ok_or_else(invalid)?;
    let plan = &view.plan;
    let tables: Vec<(&str, &Schema, &Table)> =
        plan.tables.iter().map(|n| (n.as_str(), &open.schema[n], &open.tables[n])).collect();
    page(rows.len(), request.first as usize, request.max, capacity, |i| {
        let picked = rows.get(i);
        let mut out = Vec::new();
        for r in &plan.output {
            let (name, schema, table) = tables[r.table];
            let row = &table.rows[picked[r.table] as usize];
            encode_value(&mut out, name, &schema.keys, row, &row[r.column]);
        }
        out
    })
}

/// `bytes` from `offset`, after an OK outcome and the total.
fn chunk(bytes: &[u8], offset: u64, capacity: usize) -> Result<Reply, Refused> {
    let head = Outcome::SIZE + ChunkHeader::SIZE;
    if capacity < head {
        return Err(Refused::too_small(head));
    }
    let start = usize::try_from(offset).ok().filter(|&o| o <= bytes.len()).ok_or_else(invalid)?;
    let take = (bytes.len() - start).min(capacity - head);
    let mut out = outcome(reason::OK);
    let at = out.len();
    out.resize(at + ChunkHeader::SIZE, 0);
    ChunkHeader { total: bytes.len() as u64 }.write_to(&mut out[at..]);
    out.extend_from_slice(&bytes[start..start + take]);
    let return_length = out.len() as u32;
    Ok(Reply { bytes: out, return_length })
}

fn stream(open: &mut Open, name: &str, offset: u64, capacity: usize) -> Result<Reply, Refused> {
    if open.stream.as_ref().is_none_or(|(cached, _)| cached != name) {
        match read_stream(&open.bytes, name) {
            Ok(bytes) => open.stream = Some((name.to_owned(), bytes)),
            Err(why) => return whole(outcome(why), capacity),
        }
    }
    let (_, bytes) = open.stream.as_ref().expect("cached above");
    chunk(bytes, offset, capacity)
}

/// Stream `name` of the package in `bytes`, read whole, or the reason it
/// cannot be.
fn read_stream(bytes: &Arc<[u8]>, name: &str) -> Result<Vec<u8>, u32> {
    let mut package = Package::open_shared(bytes.clone()).map_err(|_| reason::CORRUPT)?;
    if !package.db.has_stream(name) {
        return Err(reason::NO_STREAM);
    }
    package.stream(name).map_err(|_| reason::CORRUPT)
}

fn cab_reason(error: &CabError) -> u32 {
    match error {
        CabError::Spanned | CabError::Unsupported(_) | CabError::Version(..) => reason::UNSUPPORTED,
        _ => reason::CORRUPT,
    }
}

fn file(
    open: &mut Open,
    cabinet: &str,
    cabinet_file: u64,
    key: &str,
    offset: u64,
    capacity: usize,
    read: &mut ReadFile<'_>,
) -> Result<Reply, Refused> {
    if open.cabinet.as_ref().is_none_or(|(cached, _)| cached != cabinet) {
        let bytes = if cabinet_file == 0 {
            match read_stream(&open.bytes, cabinet) {
                Ok(bytes) => bytes,
                Err(why) => return whole(outcome(why), capacity),
            }
        } else {
            read(cabinet_file).map_err(Refused::status)?
        };
        let files = match Cabinet::parse(&bytes).and_then(|c| c.extract(|_| true)) {
            Ok(files) => files.into_iter().collect(),
            Err(error) => return whole(outcome(cab_reason(&error)), capacity),
        };
        open.cabinet = Some((cabinet.to_owned(), files));
    }
    let (_, files) = open.cabinet.as_ref().expect("cached above");
    match files.get(key) {
        Some(bytes) => chunk(bytes, offset, capacity),
        None => whole(outcome(reason::NO_FILE), capacity),
    }
}

#[cfg(test)]
mod tests;
