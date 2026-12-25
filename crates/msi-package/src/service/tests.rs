//! `MinwineMsi`'s operations over packages built by `crate::tests::Spec`.

use nt_types::msi::{
    Chunk, ChunkHeader, ColumnRecord, ExecuteRequest, FetchRequest, FileRequest, RowsHeader, RowsRequest, SummaryEntry,
    SummaryHeader, ValueHeader, ViewHeader, bad_query, column_flags, column_kind, op, package_type, reason, value_tag,
    vt,
};
use redist::fixture::stored;

use super::*;
use crate::tests::{APP, EXTRA, README, Spec};

const PACKAGE: u64 = 0x40;
const CABINET: u64 = 0x44;
const BIG: usize = MAX_TRANSFER as usize;

/// A service and the files its NT handles name.
struct Fixture {
    service: Service,
    package: Vec<u8>,
    cabinet: Vec<u8>,
}

impl Fixture {
    fn new(spec: &Spec) -> Fixture {
        Fixture { service: Service::new(), package: spec.build(), cabinet: stored(&[("extra", EXTRA)]) }
    }

    fn call(&mut self, handle: u64, operation: u32, input: &[u8], capacity: usize) -> Result<Reply, Refused> {
        let (package, cabinet) = (self.package.clone(), self.cabinet.clone());
        let mut read = move |h: u64| match h {
            PACKAGE => Ok(package.clone()),
            CABINET => Ok(cabinet.clone()),
            _ => Err(NtStatus::INVALID_HANDLE),
        };
        self.service.call(handle, operation, input, capacity, &mut read)
    }

    /// Open the package; its id.
    fn open(&mut self) -> u64 {
        let reply = self.call(0, op::OPEN, &PACKAGE.to_le_bytes(), BIG).unwrap();
        assert_eq!(reason_of(&reply), reason::OK);
        u64::read_from(&reply.bytes[8..]).unwrap()
    }
}

fn reason_of(reply: &Reply) -> u32 {
    Outcome::read_from(&reply.bytes).unwrap().reason
}

fn refused(result: Result<Reply, Refused>) -> Refused {
    result.expect_err("the call should be refused")
}

fn named(name: &str) -> Vec<u8> {
    let mut out = Vec::new();
    push_str(&mut out, name);
    out
}

fn with<T: Plain>(head: T, tail: &[u8]) -> Vec<u8> {
    let mut out = vec![0; T::SIZE];
    head.write_to(&mut out);
    out.extend_from_slice(tail);
    out
}

fn file_input(offset: u64, cabinet_file: u64, cabinet: &str, key: &str) -> Vec<u8> {
    let head = FileRequest { offset, cabinet_file, cabinet_len: cabinet.len() as u32, key_len: key.len() as u32 };
    with(head, &[cabinet.as_bytes(), key.as_bytes()].concat())
}

/// The decoded values of an answer's rows.
fn decode_rows(bytes: &[u8], columns: usize) -> (RowsHeader, Vec<Vec<(u32, String)>>) {
    let header = RowsHeader::read_from(&bytes[8..]).unwrap();
    let mut at = 8 + RowsHeader::SIZE;
    let mut rows = Vec::new();
    for _ in 0..header.count {
        let mut row = Vec::new();
        for _ in 0..columns {
            let v = ValueHeader::read_from(&bytes[at..]).unwrap();
            at += ValueHeader::SIZE;
            if v.tag == value_tag::STRING || v.tag == value_tag::STREAM {
                row.push((v.tag, String::from_utf8(bytes[at..at + v.value as usize].to_vec()).unwrap()));
                at += v.value as usize;
            } else {
                row.push((v.tag, (v.value as i32).to_string()));
            }
        }
        rows.push(row);
    }
    assert_eq!(at, bytes.len());
    (header, rows)
}

#[test]
fn open_takes_a_handle_and_gives_ids_from_one() {
    let mut f = Fixture::new(&Spec::compressed());
    assert_eq!(f.open(), 1);
    assert_eq!(f.open(), 2);
    // A closed id is not given again.
    assert_eq!(reason_of(&f.call(2, op::CLOSE, &[], BIG).unwrap()), reason::OK);
    assert_eq!(f.open(), 3);
}

#[test]
fn open_refuses_bad_arguments_and_reports_a_non_package() {
    let mut f = Fixture::new(&Spec::compressed());
    let handle = PACKAGE.to_le_bytes();
    assert_eq!(refused(f.call(5, op::OPEN, &handle, BIG)).status, NtStatus::INVALID_PARAMETER);
    assert_eq!(refused(f.call(0, op::OPEN, &handle[..4], BIG)).status, NtStatus::INVALID_PARAMETER);
    assert_eq!(refused(f.call(0, op::OPEN, &[handle, handle].concat(), BIG)).status, NtStatus::INVALID_PARAMETER);
    // The read's own status passes through.
    assert_eq!(refused(f.call(0, op::OPEN, &9u64.to_le_bytes(), BIG)).status, NtStatus::INVALID_HANDLE);
    // A short output: the size needed, and no id is used up.
    assert_eq!(refused(f.call(0, op::OPEN, &handle, 15)), Refused::too_small(16));
    assert_eq!(f.open(), 1);
    // The external cabinet is a file, but not a package.
    let reply = f.call(0, op::OPEN, &CABINET.to_le_bytes(), BIG).unwrap();
    assert_eq!((reason_of(&reply), reply.bytes.len()), (reason::NOT_PACKAGE, 8));
    assert_eq!(f.open(), 2);
}

#[test]
fn calls_on_unknown_ids_and_operations_are_refused() {
    let mut f = Fixture::new(&Spec::compressed());
    let id = f.open();
    assert_eq!(refused(f.call(id + 1, op::TABLES, &[], BIG)).status, NtStatus::INVALID_HANDLE);
    assert_eq!(refused(f.call(0, op::TABLES, &[], BIG)).status, NtStatus::INVALID_HANDLE);
    assert_eq!(refused(f.call(id, 0, &[], BIG)).status, NtStatus::INVALID_PARAMETER);
    assert_eq!(refused(f.call(id, 99, &[], BIG)).status, NtStatus::INVALID_PARAMETER);
    assert_eq!(refused(f.call(id, op::TABLES, &[1], BIG)).status, NtStatus::INVALID_PARAMETER);
    assert_eq!(refused(f.call(id, op::TABLES, &[], BIG + 1)).status, NtStatus::INVALID_PARAMETER);
    assert_eq!(refused(f.call(id, op::TABLES, &vec![0; BIG + 1], 64)).status, NtStatus::INVALID_PARAMETER);
    assert_eq!(reason_of(&f.call(id, op::CLOSE, &[], BIG).unwrap()), reason::OK);
    assert_eq!(refused(f.call(id, op::CLOSE, &[], BIG)).status, NtStatus::INVALID_HANDLE);
    assert_eq!(refused(f.call(id, op::SUMMARY, &[], BIG)).status, NtStatus::INVALID_HANDLE);
}

#[test]
fn summary_lists_the_properties_present_in_pid_order() {
    let mut f = Fixture::new(&Spec::compressed());
    let id = f.open();
    let reply = f.call(id, op::SUMMARY, &[], BIG).unwrap();
    let header = SummaryHeader::read_from(&reply.bytes[8..]).unwrap();
    assert_eq!(header.package_type, package_type::INSTALLER);
    let mut at = 8 + SummaryHeader::SIZE;
    let mut found = Vec::new();
    for _ in 0..header.count {
        let e = SummaryEntry::read_from(&reply.bytes[at..]).unwrap();
        at += SummaryEntry::SIZE;
        let text = (e.vt == vt::LPSTR).then(|| {
            let s = String::from_utf8(reply.bytes[at..at + e.value as usize].to_vec()).unwrap();
            at += e.value as usize;
            s
        });
        found.push((e.pid, e.vt, e.value, text));
    }
    assert_eq!(at, reply.bytes.len());
    assert!(found.windows(2).all(|w| w[0].0 < w[1].0));
    // Word Count 2 (compressed), the code page, and the writer's title.
    assert!(found.contains(&(15, vt::I4, 2, None)));
    assert!(found.iter().any(|e| e.0 == 1 && e.1 == vt::I2));
    assert!(found.iter().any(|e| e.0 == 2 && e.3.is_some()));
    assert_eq!(refused(f.call(id, op::SUMMARY, &[], 8)).needed, Some(reply.bytes.len() as u32));
}

#[test]
fn tables_and_columns_describe_the_schema() {
    let mut f = Fixture::new(&Spec::compressed());
    let id = f.open();
    let reply = f.call(id, op::TABLES, &[], BIG).unwrap();
    let count = u32::read_from(&reply.bytes[8..]).unwrap();
    let mut at = 12;
    let mut names = Vec::new();
    for _ in 0..count {
        let (s, end) = read_str(&reply.bytes, at).unwrap();
        names.push(s.to_owned());
        at = end;
    }
    assert!(names.iter().any(|n| n == "File") && names.iter().any(|n| n == "Media"));

    let reply = f.call(id, op::COLUMNS, &named("File"), BIG).unwrap();
    assert_eq!(u32::read_from(&reply.bytes[8..]).unwrap(), 6);
    let first = ColumnRecord::read_from(&reply.bytes[12..]).unwrap();
    assert_eq!((first.kind, first.flags, first.width), (column_kind::STRING, column_flags::PRIMARY_KEY, 72));
    let name = &reply.bytes[12 + ColumnRecord::SIZE..12 + ColumnRecord::SIZE + first.name_len as usize];
    assert_eq!(name, b"File");

    assert_eq!(reason_of(&f.call(id, op::COLUMNS, &named("Nope"), BIG).unwrap()), reason::NO_TABLE);
    assert_eq!(refused(f.call(id, op::COLUMNS, &named(""), BIG)).status, NtStatus::INVALID_PARAMETER);
    assert_eq!(
        refused(f.call(id, op::COLUMNS, &[named("File"), vec![0]].concat(), BIG)).status,
        NtStatus::INVALID_PARAMETER
    );
    assert_eq!(
        refused(f.call(id, op::COLUMNS, &[4, 0, 0, 0, 0xFF, 0xFE, 0, 0], BIG)).status,
        NtStatus::INVALID_PARAMETER
    );
}

#[test]
fn rows_page_by_count_and_by_room() {
    let mut f = Fixture::new(&Spec::compressed());
    let id = f.open();
    let all = with(RowsRequest { first: 0, max: 0 }, &named("Property"));
    let reply = f.call(id, op::ROWS, &all, BIG).unwrap();
    let (header, rows) = decode_rows(&reply.bytes, 2);
    assert_eq!((header.total, header.count), (3, 3));
    assert!(rows.contains(&vec![(value_tag::STRING, "ProductName".into()), (value_tag::STRING, "Test App".into())]));
    assert!(rows.contains(&vec![(value_tag::STRING, "Empty".into()), (value_tag::NULL, "0".into())]));

    // One at a time, by max.
    let one = with(RowsRequest { first: 1, max: 1 }, &named("Property"));
    let (header, rows) = decode_rows(&f.call(id, op::ROWS, &one, BIG).unwrap().bytes, 2);
    assert_eq!((header.total, header.count, rows.len()), (3, 1, 1));

    // By room: only the first row fits.
    let first_len = {
        let one = with(RowsRequest { first: 0, max: 1 }, &named("Property"));
        f.call(id, op::ROWS, &one, BIG).unwrap().bytes.len()
    };
    let (header, _) = decode_rows(&f.call(id, op::ROWS, &all, first_len).unwrap().bytes, 2);
    assert_eq!(header.count, 1);
    assert_eq!(refused(f.call(id, op::ROWS, &all, first_len - 1)), Refused::too_small(first_len));
    assert_eq!(refused(f.call(id, op::ROWS, &all, 15)), Refused::too_small(16));

    // The end of the table, and past it.
    let end = with(RowsRequest { first: 3, max: 0 }, &named("Property"));
    assert_eq!(decode_rows(&f.call(id, op::ROWS, &end, BIG).unwrap().bytes, 2).0.count, 0);
    let past = with(RowsRequest { first: 4, max: 0 }, &named("Property"));
    assert_eq!(refused(f.call(id, op::ROWS, &past, BIG)).status, NtStatus::INVALID_PARAMETER);
    let missing = with(RowsRequest { first: 0, max: 0 }, &named("Registry"));
    assert_eq!(reason_of(&f.call(id, op::ROWS, &missing, BIG).unwrap()), reason::NO_TABLE);
    assert_eq!(refused(f.call(id, op::ROWS, &[0; 4], BIG)).status, NtStatus::INVALID_PARAMETER);
}

#[test]
fn integers_keep_their_sign() {
    let mut spec = Spec::compressed();
    spec.files[0].3 = -7;
    let mut f = Fixture::new(&spec);
    let id = f.open();
    let input = with(RowsRequest { first: 0, max: 1 }, &named("File"));
    let (_, rows) = decode_rows(&f.call(id, op::ROWS, &input, BIG).unwrap().bytes, 6);
    assert_eq!(rows[0][3], (value_tag::INT, "-7".into()));
}

#[test]
fn streams_page_from_an_offset() {
    let mut f = Fixture::new(&Spec::compressed());
    let id = f.open();
    let cab = Spec::compressed().streams[0].1.clone();
    let input = |offset: u64| with(Chunk { offset }, &named("data1.cab"));
    let reply = f.call(id, op::STREAM, &input(0), 16 + 10).unwrap();
    assert_eq!(ChunkHeader::read_from(&reply.bytes[8..]).unwrap().total, cab.len() as u64);
    assert_eq!(&reply.bytes[16..], &cab[..10]);
    let reply = f.call(id, op::STREAM, &input(10), BIG).unwrap();
    assert_eq!(&reply.bytes[16..], &cab[10..]);
    let reply = f.call(id, op::STREAM, &input(cab.len() as u64), BIG).unwrap();
    assert_eq!(reply.bytes.len(), 16);
    assert_eq!(refused(f.call(id, op::STREAM, &input(cab.len() as u64 + 1), BIG)).status, NtStatus::INVALID_PARAMETER);
    assert_eq!(refused(f.call(id, op::STREAM, &input(0), 15)), Refused::too_small(16));
    let missing = with(Chunk { offset: 0 }, &named("nope.cab"));
    assert_eq!(reason_of(&f.call(id, op::STREAM, &missing, BIG).unwrap()), reason::NO_STREAM);
}

#[test]
fn files_come_from_embedded_and_external_cabinets() {
    let mut f = Fixture::new(&Spec::compressed());
    let id = f.open();
    let reply = f.call(id, op::FILE, &file_input(0, 0, "data1.cab", "app.exe"), BIG).unwrap();
    assert_eq!(ChunkHeader::read_from(&reply.bytes[8..]).unwrap().total, APP.len() as u64);
    assert_eq!(&reply.bytes[16..], APP);
    // Paged.
    let reply = f.call(id, op::FILE, &file_input(3, 0, "data1.cab", "readme"), 16 + 2).unwrap();
    assert_eq!(&reply.bytes[16..], &README[3..5]);
    // An external cabinet, through the guest's handle.
    let reply = f.call(id, op::FILE, &file_input(0, CABINET, "disk2.cab", "extra"), BIG).unwrap();
    assert_eq!(&reply.bytes[16..], EXTRA);
    // Back to the first cabinet after the cache moved on.
    let reply = f.call(id, op::FILE, &file_input(0, 0, "data1.cab", "readme"), BIG).unwrap();
    assert_eq!(&reply.bytes[16..], README);
}

#[test]
fn file_errors_are_reasons_or_statuses() {
    let mut spec = Spec::compressed();
    spec.streams.push(("junk.cab", b"not a cabinet".to_vec()));
    let mut f = Fixture::new(&spec);
    let id = f.open();
    let call = |f: &mut Fixture, input: Vec<u8>| f.call(id, op::FILE, &input, BIG);
    assert_eq!(reason_of(&call(&mut f, file_input(0, 0, "data1.cab", "nope")).unwrap()), reason::NO_FILE);
    assert_eq!(reason_of(&call(&mut f, file_input(0, 0, "none.cab", "app.exe")).unwrap()), reason::NO_STREAM);
    assert_eq!(reason_of(&call(&mut f, file_input(0, 0, "junk.cab", "app.exe")).unwrap()), reason::CORRUPT);
    assert_eq!(refused(call(&mut f, file_input(0, 0x99, "disk9.cab", "x"))).status, NtStatus::INVALID_HANDLE);
    assert_eq!(refused(call(&mut f, file_input(0, 0, "", "app.exe"))).status, NtStatus::INVALID_PARAMETER);
    assert_eq!(refused(call(&mut f, file_input(0, 0, "data1.cab", ""))).status, NtStatus::INVALID_PARAMETER);
    assert_eq!(refused(call(&mut f, file_input(99, 0, "data1.cab", "app.exe"))).status, NtStatus::INVALID_PARAMETER);
    let mut long = file_input(0, 0, "data1.cab", "app.exe");
    long.push(0);
    assert_eq!(refused(call(&mut f, long)).status, NtStatus::INVALID_PARAMETER);
    let mut lying = file_input(0, 0, "data1.cab", "app.exe");
    lying[20] = 200;
    assert_eq!(refused(call(&mut f, lying)).status, NtStatus::INVALID_PARAMETER);
}

#[test]
fn filetime_counts_from_1601() {
    assert_eq!(filetime(UNIX_EPOCH), 116_444_736_000_000_000);
    assert_eq!(filetime(UNIX_EPOCH + std::time::Duration::from_nanos(1_500)), 116_444_736_000_000_015);
}

#[test]
fn a_stream_column_answers_the_stream_name_from_the_primary_keys() {
    use std::io::{Cursor, Write};

    use msi::{Column, Insert};
    let mut db = msi::Package::create(PackageType::Installer, Cursor::new(Vec::new())).unwrap();
    db.create_table(
        "Binary",
        vec![Column::build("Name").primary_key().id_string(72), Column::build("Data").nullable().binary()],
    )
    .unwrap();
    db.insert_rows(Insert::into("Binary").row(vec![Value::from("WixDepCA"), Value::Binary])).unwrap();
    db.write_stream("Binary.WixDepCA").unwrap().write_all(b"MZ custom action").unwrap();
    let mut f = Fixture::new(&Spec::compressed());
    f.package = db.into_inner().unwrap().into_inner();
    let id = f.open();
    let columns = f.call(id, op::COLUMNS, &named("Binary"), BIG).unwrap();
    let data = ColumnRecord::read_from(&columns.bytes[12 + ColumnRecord::SIZE + 4..]).unwrap();
    assert_eq!((data.kind, data.flags), (column_kind::BINARY, column_flags::NULLABLE));
    let input = with(RowsRequest { first: 0, max: 0 }, &named("Binary"));
    let (_, rows) = decode_rows(&f.call(id, op::ROWS, &input, BIG).unwrap().bytes, 2);
    assert_eq!(rows, vec![vec![(value_tag::STRING, "WixDepCA".into()), (value_tag::STREAM, "Binary.WixDepCA".into())]]);
    let stream = f.call(id, op::STREAM, &with(Chunk { offset: 0 }, &named("Binary.WixDepCA")), BIG).unwrap();
    assert_eq!(&stream.bytes[16..], b"MZ custom action");
}

/// The NT layer is `Send`, and holds a `Service`.
#[test]
fn the_service_can_move_between_threads() {
    fn send<T: Send>() {}
    send::<Service>();
}

/// Prepare `sql`; the view header and the columns' names and kinds.
fn prepare_view(f: &mut Fixture, id: u64, sql: &str) -> (ViewHeader, Vec<(String, u32)>) {
    let reply = f.call(id, op::PREPARE, &named(sql), BIG).unwrap();
    assert_eq!(reason_of(&reply), reason::OK, "{sql}");
    let header = ViewHeader::read_from(&reply.bytes[8..]).unwrap();
    let mut at = 8 + ViewHeader::SIZE;
    let mut columns = Vec::new();
    for _ in 0..header.count {
        let c = ColumnRecord::read_from(&reply.bytes[at..]).unwrap();
        at += ColumnRecord::SIZE;
        columns.push((String::from_utf8(reply.bytes[at..at + c.name_len as usize].to_vec()).unwrap(), c.kind));
        at += c.name_len as usize;
    }
    assert_eq!(at, reply.bytes.len());
    (header, columns)
}

/// `EXECUTE` with `values` already encoded; the row count.
fn execute_view(f: &mut Fixture, id: u64, view: u32, count: u32, values: &[u8]) -> u32 {
    let reply = f.call(id, op::EXECUTE, &with(ExecuteRequest { view, count }, values), BIG).unwrap();
    assert_eq!(reason_of(&reply), reason::OK);
    u32::read_from(&reply.bytes[8..]).unwrap()
}

fn fetch_all(f: &mut Fixture, id: u64, view: u32, columns: usize) -> Vec<Vec<(u32, String)>> {
    let mut input = vec![0; FetchRequest::SIZE];
    FetchRequest { view, first: 0, max: 0, reserved: 0 }.write_to(&mut input);
    decode_rows(&f.call(id, op::FETCH, &input, BIG).unwrap().bytes, columns).1
}

fn text_value(s: &str) -> Vec<u8> {
    with(ValueHeader { tag: value_tag::STRING, value: s.len() as u32 }, s.as_bytes())
}

#[test]
fn a_view_prepares_executes_and_fetches_a_join() {
    let mut f = Fixture::new(&Spec::compressed());
    let id = f.open();
    let sql = "SELECT `File`, `Directory_`, `FileSize` FROM `File`, `Component` \
               WHERE `Component_` = `Component` AND `Directory_` = ? ORDER BY `Sequence`";
    let (header, columns) = prepare_view(&mut f, id, sql);
    assert_eq!((header.view, header.markers, header.count), (1, 1, 3));
    assert_eq!(
        columns,
        [
            ("File".to_owned(), column_kind::STRING),
            ("Directory_".to_owned(), column_kind::STRING),
            ("FileSize".to_owned(), column_kind::INT32)
        ]
    );
    assert_eq!(execute_view(&mut f, id, 1, 1, &text_value("DocsDir")), 1);
    let rows = fetch_all(&mut f, id, 1, 3);
    assert_eq!(
        rows,
        [vec![
            (value_tag::STRING, "readme".into()),
            (value_tag::STRING, "DocsDir".into()),
            (value_tag::INT, README.len().to_string())
        ]]
    );
    // Executed again with another value, from scratch.
    assert_eq!(execute_view(&mut f, id, 1, 1, &text_value("INSTALLDIR")), 1);
    assert_eq!(fetch_all(&mut f, id, 1, 3)[0][0], (value_tag::STRING, "app.exe".into()));
    // A null marker matches nothing.
    assert_eq!(execute_view(&mut f, id, 1, 1, &with(ValueHeader { tag: value_tag::NULL, value: 0 }, &[])), 0);
    assert_eq!(f.call(id, op::FINISH, &1u32.to_le_bytes(), BIG).map(|r| reason_of(&r)), Ok(reason::OK));
    assert_eq!(refused(f.call(id, op::FINISH, &1u32.to_le_bytes(), BIG)).status, NtStatus::INVALID_HANDLE);
    // Ids are not reused.
    assert_eq!(prepare_view(&mut f, id, "SELECT * FROM `Media`").0.view, 2);
}

#[test]
fn a_view_pages_by_count_and_by_room() {
    let mut f = Fixture::new(&Spec::compressed());
    let id = f.open();
    let (header, _) = prepare_view(&mut f, id, "SELECT `Property` FROM `Property` ORDER BY `Property`");
    assert_eq!(execute_view(&mut f, id, header.view, 0, &[]), 3);
    let fetch = |first: u32, max: u32| {
        let mut input = vec![0; FetchRequest::SIZE];
        FetchRequest { view: header.view, first, max, reserved: 0 }.write_to(&mut input);
        input
    };
    let (h, rows) = decode_rows(&f.call(id, op::FETCH, &fetch(1, 1), BIG).unwrap().bytes, 1);
    assert_eq!((h.total, h.count, rows.len()), (3, 1, 1));
    assert_eq!(decode_rows(&f.call(id, op::FETCH, &fetch(3, 0), BIG).unwrap().bytes, 1).0.count, 0);
    assert_eq!(refused(f.call(id, op::FETCH, &fetch(4, 0), BIG)).status, NtStatus::INVALID_PARAMETER);
    assert_eq!(refused(f.call(id, op::FETCH, &fetch(0, 0), 15)), Refused::too_small(16));
}

#[test]
fn is_not_null_reaches_a_nullable_column() {
    let mut f = Fixture::new(&Spec::compressed());
    let id = f.open();
    let (header, _) = prepare_view(&mut f, id, "SELECT `DiskId` FROM `Media` WHERE `Cabinet` IS NOT NULL");
    assert_eq!(execute_view(&mut f, id, header.view, 0, &[]), 1);
    assert_eq!(fetch_all(&mut f, id, header.view, 1), [vec![(value_tag::INT, "1".to_owned())]]);
}

/// `INSERT` with `values` already encoded; the outcome's reason.
fn insert_row(f: &mut Fixture, id: u64, view: u32, count: u32, values: &[u8]) -> u32 {
    reason_of(&f.call(id, op::INSERT, &with(ExecuteRequest { view, count }, values), BIG).unwrap())
}

fn int_value(i: i32) -> Vec<u8> {
    with(ValueHeader { tag: value_tag::INT, value: i as u32 }, &[])
}

#[test]
fn a_temporary_row_is_in_the_table_until_the_package_closes() {
    let mut f = Fixture::new(&Spec::compressed());
    let id = f.open();
    // Holding the table is a view of no columns and no rows.
    let (hold, columns) = prepare_view(&mut f, id, "ALTER TABLE `Property` HOLD");
    assert_eq!((columns.len(), execute_view(&mut f, id, hold.view, 0, &[])), (0, 0));
    assert!(fetch_all(&mut f, id, hold.view, 0).is_empty());
    assert_eq!(prepare_view(&mut f, id, "alter table Property free").0.count, 0);

    // The view need not have been executed.
    let (view, _) = prepare_view(&mut f, id, "SELECT * FROM `Property`");
    let row = [text_value("Added"), int_value(7)].concat();
    assert_eq!(insert_row(&mut f, id, view.view, 2, &row), reason::OK);
    // The same key again.
    assert_eq!(insert_row(&mut f, id, view.view, 2, &row), reason::REFUSED_ROW);
    let added = vec![(value_tag::STRING, "Added".to_owned()), (value_tag::STRING, "7".to_owned())];
    assert_eq!(execute_view(&mut f, id, view.view, 0, &[]), 4);
    assert_eq!(fetch_all(&mut f, id, view.view, 2).last(), Some(&added));
    // The whole table has it, as the install reads it.
    let all = with(RowsRequest { first: 0, max: 0 }, &named("Property"));
    assert_eq!(decode_rows(&f.call(id, op::ROWS, &all, BIG).unwrap().bytes, 2).1.last(), Some(&added));
    // Another opening of the file does not.
    let other = f.open();
    assert_eq!(decode_rows(&f.call(other, op::ROWS, &all, BIG).unwrap().bytes, 2).0.total, 3);
}

#[test]
fn a_row_that_does_not_fit_is_refused() {
    let mut f = Fixture::new(&Spec::compressed());
    let id = f.open();
    let null = with(ValueHeader { tag: value_tag::NULL, value: 0 }, &[]);
    let (media, _) = prepare_view(&mut f, id, "SELECT `DiskId`, `LastSequence` FROM `Media`");
    let v = media.view;
    // A string of digits goes into an integer column, other text does not.
    assert_eq!(insert_row(&mut f, id, v, 2, &[text_value("9"), int_value(1)].concat()), reason::OK);
    assert_eq!(insert_row(&mut f, id, v, 2, &[text_value("x"), int_value(1)].concat()), reason::REFUSED_ROW);
    // A null key, a missing value, too many values, an INT16 out of range.
    assert_eq!(insert_row(&mut f, id, v, 2, &[null, int_value(1)].concat()), reason::REFUSED_ROW);
    assert_eq!(insert_row(&mut f, id, v, 0, &[]), reason::REFUSED_ROW);
    let three = [int_value(10), int_value(1), int_value(1)].concat();
    assert_eq!(insert_row(&mut f, id, v, 3, &three), reason::REFUSED_ROW);
    assert_eq!(insert_row(&mut f, id, v, 2, &[int_value(70_000), int_value(1)].concat()), reason::REFUSED_ROW);
    // A view of two tables, and of none.
    let (join, _) = prepare_view(&mut f, id, "SELECT `File` FROM `File`, `Component` WHERE `Component_` = `Component`");
    assert_eq!(insert_row(&mut f, id, join.view, 1, &text_value("x")), reason::REFUSED_ROW);
    let (hold, _) = prepare_view(&mut f, id, "ALTER TABLE `Media` HOLD");
    assert_eq!(insert_row(&mut f, id, hold.view, 0, &[]), reason::REFUSED_ROW);
    // Bad input is the call's error.
    let bad = with(ExecuteRequest { view: v, count: 2 }, &int_value(1));
    assert_eq!(refused(f.call(id, op::INSERT, &bad, BIG)).status, NtStatus::INVALID_PARAMETER);
    let gone = with(ExecuteRequest { view: 99, count: 0 }, &[]);
    assert_eq!(refused(f.call(id, op::INSERT, &gone, BIG)).status, NtStatus::INVALID_HANDLE);
}

#[test]
fn bad_queries_answer_their_reason() {
    let mut f = Fixture::new(&Spec::compressed());
    let id = f.open();
    let outcome_of = |f: &mut Fixture, sql: &str| {
        Outcome::read_from(&f.call(id, op::PREPARE, &named(sql), BIG).unwrap().bytes).unwrap()
    };
    assert_eq!(outcome_of(&mut f, "SELECT * FROM `Registry`"), Outcome { reason: reason::NO_TABLE, detail: 0 });
    let bad = |detail| Outcome { reason: reason::BAD_QUERY, detail };
    assert_eq!(outcome_of(&mut f, "DELETE FROM `File`"), bad(bad_query::SYNTAX));
    assert_eq!(outcome_of(&mut f, "ALTER TABLE `File` ADD `New` INT"), bad(bad_query::SYNTAX));
    assert_eq!(outcome_of(&mut f, "ALTER TABLE `Nope` HOLD"), Outcome { reason: reason::NO_TABLE, detail: 0 });
    assert_eq!(outcome_of(&mut f, "SELECT `Nope` FROM `File`"), bad(bad_query::NO_COLUMN));
    let many = (0..33).map(|i| format!("`FileSize` <> {i}")).collect::<Vec<_>>().join(" OR ");
    assert_eq!(outcome_of(&mut f, &format!("SELECT * FROM `File` WHERE {many}")), bad(bad_query::TOO_MANY_OPERATIONS));
    assert_eq!(outcome_of(&mut f, "SELECT * FROM `File` WHERE `FileName` > 'a'"), bad(bad_query::TYPE));
    // A refused query takes no id.
    assert_eq!(prepare_view(&mut f, id, "SELECT * FROM `File`").0.view, 1);
}

#[test]
fn view_calls_check_their_input() {
    let mut f = Fixture::new(&Spec::compressed());
    let id = f.open();
    let (header, _) = prepare_view(&mut f, id, "SELECT `Value` FROM `Property` WHERE `Property` = ?");
    let v = header.view;
    // Fetch before execute, unknown views, wrong value counts and tags.
    let mut fetch = vec![0; FetchRequest::SIZE];
    FetchRequest { view: v, first: 0, max: 0, reserved: 0 }.write_to(&mut fetch);
    assert_eq!(refused(f.call(id, op::FETCH, &fetch, BIG)).status, NtStatus::INVALID_PARAMETER);
    let exec = |view, count, tail: &[u8]| with(ExecuteRequest { view, count }, tail);
    assert_eq!(
        refused(f.call(id, op::EXECUTE, &exec(v + 1, 1, &text_value("x")), BIG)).status,
        NtStatus::INVALID_HANDLE
    );
    assert_eq!(refused(f.call(id, op::EXECUTE, &exec(v, 0, &[]), BIG)).status, NtStatus::INVALID_PARAMETER);
    assert_eq!(
        refused(f.call(id, op::EXECUTE, &exec(v, 2, &text_value("x")), BIG)).status,
        NtStatus::INVALID_PARAMETER
    );
    let stream = with(ValueHeader { tag: value_tag::STREAM, value: 1 }, b"x");
    assert_eq!(refused(f.call(id, op::EXECUTE, &exec(v, 1, &stream), BIG)).status, NtStatus::INVALID_PARAMETER);
    let trailing = [text_value("x"), vec![0]].concat();
    assert_eq!(refused(f.call(id, op::EXECUTE, &exec(v, 1, &trailing), BIG)).status, NtStatus::INVALID_PARAMETER);
    let short = with(ValueHeader { tag: value_tag::STRING, value: 5 }, b"x");
    assert_eq!(refused(f.call(id, op::EXECUTE, &exec(v, 1, &short), BIG)).status, NtStatus::INVALID_PARAMETER);
    assert_eq!(refused(f.call(id, op::PREPARE, &[], BIG)).status, NtStatus::INVALID_PARAMETER);
    assert_eq!(refused(f.call(id, op::FINISH, &[1, 0], BIG)).status, NtStatus::INVALID_PARAMETER);
    // Executed, the view fetches.
    assert_eq!(execute_view(&mut f, id, v, 1, &text_value("ProductName")), 1);
    assert_eq!(fetch_all(&mut f, id, v, 1), [vec![(value_tag::STRING, "Test App".to_owned())]]);
    // Closing the package frees its views.
    assert_eq!(reason_of(&f.call(id, op::CLOSE, &[], BIG).unwrap()), reason::OK);
    assert_eq!(refused(f.call(id, op::FETCH, &fetch, BIG)).status, NtStatus::INVALID_HANDLE);
}
