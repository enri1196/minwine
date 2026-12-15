//! The package of the conformance case `m11_msi_database` (D890), built
//! here with the `msi` crate's writer and committed in the case's folder.
//! `MSI_WRITE_FIXTURES=1 cargo test -p msi-package fixtures` writes it; a
//! plain run fails when the committed file differs from what this builds.
//! The queries the guest program runs are run here too, through the
//! `MinwineMsi` service, so the program's expectations and the host agree.

use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use msi::{Column, Insert, LanguageId, PackageType, Value};

use crate::query::{self, Kind};

/// Binary.Blob: longer than one 64 KiB stream read of the guest's.
pub(crate) fn blob() -> Vec<u8> {
    (0..70_000u32).map(|i| (i * 7 % 251) as u8).collect()
}

/// The package, its bytes the same on every run.
pub(crate) fn package() -> Vec<u8> {
    let mut db = msi::Package::create(PackageType::Installer, Cursor::new(Vec::new())).unwrap();
    {
        let info = db.summary_info_mut();
        info.set_title("Installation Database");
        info.set_subject("minwine fixture");
        info.set_author("minwine");
        info.set_arch("x64");
        info.set_languages(&[LanguageId::from(1033)]);
        info.set_page_count(500);
        info.set_word_count(2);
        info.set_creating_application("msi-package fixtures");
        info.set_creation_time(UNIX_EPOCH + Duration::from_secs(1_700_000_000));
    }
    db.create_table(
        "Property",
        vec![
            Column::build("Property").primary_key().id_string(72),
            Column::build("Value").localizable().text_string(0),
        ],
    )
    .unwrap();
    db.create_table(
        "Feature",
        vec![
            Column::build("Feature").primary_key().id_string(38),
            Column::build("Feature_Parent").nullable().id_string(38),
            Column::build("Title").nullable().localizable().text_string(64),
            Column::build("Display").nullable().int16(),
            Column::build("Level").int16(),
            Column::build("Attributes").int16(),
        ],
    )
    .unwrap();
    db.create_table(
        "Component",
        vec![
            Column::build("Component").primary_key().id_string(72),
            Column::build("ComponentId").nullable().string(38),
            Column::build("Directory_").id_string(72),
            Column::build("Attributes").int16(),
            Column::build("Condition").nullable().string(255),
        ],
    )
    .unwrap();
    db.create_table(
        "FeatureComponents",
        vec![
            Column::build("Feature_").primary_key().id_string(38),
            Column::build("Component_").primary_key().id_string(72),
        ],
    )
    .unwrap();
    db.create_table("Binary", vec![Column::build("Name").primary_key().id_string(72), Column::build("Data").binary()])
        .unwrap();
    let s = |v: &str| Value::from(v);
    let mut q = Insert::into("Property");
    for (name, value) in [
        ("ProductName", "Fixture App"),
        ("ProductVersion", "1.0.0"),
        ("Manufacturer", "minwine"),
        ("Accent", "Caf\u{e9}"),
        ("ALLUSERS", "1"),
    ] {
        q = q.row(vec![s(name), s(value)]);
    }
    db.insert_rows(q).unwrap();
    db.insert_rows(
        Insert::into("Feature")
            .row(vec![s("Main"), Value::Null, s("Main Feature"), Value::Int(2), Value::Int(1), Value::Int(0)])
            .row(vec![s("Docs"), s("Main"), s("Documentation"), Value::Int(4), Value::Int(3), Value::Int(0)])
            .row(vec![s("Tools"), s("Main"), Value::Null, Value::Null, Value::Int(200), Value::Int(0)]),
    )
    .unwrap();
    db.insert_rows(
        Insert::into("Component")
            .row(vec![
                s("Core"),
                s("{11111111-2222-3333-4444-555555555555}"),
                s("INSTALLDIR"),
                Value::Int(0),
                Value::Null,
            ])
            .row(vec![s("Help"), Value::Null, s("DOCDIR"), Value::Int(4), s("VersionNT")])
            .row(vec![
                s("Cli"),
                s("{66666666-7777-8888-9999-AAAAAAAAAAAA}"),
                s("INSTALLDIR"),
                Value::Int(256),
                Value::Null,
            ]),
    )
    .unwrap();
    let mut q = Insert::into("FeatureComponents");
    for (f, c) in [("Main", "Core"), ("Docs", "Help"), ("Tools", "Cli"), ("Tools", "Core")] {
        q = q.row(vec![s(f), s(c)]);
    }
    db.insert_rows(q).unwrap();
    db.insert_rows(Insert::into("Binary").row(vec![s("Blob"), Value::Binary]).row(vec![s("Tiny"), Value::Binary]))
        .unwrap();
    db.write_stream("Binary.Blob").unwrap().write_all(&blob()).unwrap();
    db.write_stream("Binary.Tiny").unwrap().write_all(b"abc").unwrap();
    let mut bytes = db.into_inner().unwrap().into_inner();
    zero_root_times(&mut bytes);
    bytes
}

/// Zero the compound file's root entry creation and modification times,
/// which `cfb` sets to now (MS-CFB 2.6.3: the root's times may be 0).
fn zero_root_times(bytes: &mut [u8]) {
    let shift = u16::from_le_bytes([bytes[30], bytes[31]]);
    let sector = 1usize << shift;
    let first_dir = u32::from_le_bytes(bytes[48..52].try_into().unwrap()) as usize;
    let root = (first_dir + 1) * sector;
    assert_eq!(&bytes[root..root + 20], "Root Entry".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>());
    bytes[root + 100..root + 116].fill(0);
}

fn path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/conformance/m11_msi_database/package.msi")
}

#[test]
fn guest_case_fixtures() {
    let built = package();
    assert_eq!(built, package(), "the package must be the same on every build");
    if std::env::var_os("MSI_WRITE_FIXTURES").is_some() {
        std::fs::write(path(), &built).unwrap();
        return;
    }
    let have = std::fs::read(path()).unwrap_or_else(|e| panic!("{}: {e}", path().display()));
    assert!(
        have == built,
        "package.msi differs from what the test makes: MSI_WRITE_FIXTURES=1 cargo test -p msi-package fixtures"
    );
}

/// The queries m11_msi_database.c runs, and what it expects of them.
#[test]
fn guest_case_queries() {
    let mut p = crate::Package::open(package()).unwrap();
    let mut tables = std::collections::BTreeMap::new();
    for name in ["Property", "Feature", "Component", "FeatureComponents", "Binary"] {
        tables.insert(name, p.table(name).unwrap().unwrap());
    }
    let kinds = |t: &str| -> Option<Vec<query::Column>> {
        let kind = |c: &str| match c {
            "Display" | "Level" | "Attributes" => Kind::Int,
            "Data" => Kind::Stream,
            _ => Kind::Str,
        };
        let table = tables.get(t)?;
        Some(table.columns.iter().map(|c| query::Column { name: c.clone(), kind: kind(c) }).collect())
    };
    let run = |sql: &str, params: &[Value]| -> Vec<Vec<Value>> {
        let plan = query::prepare(sql, &kinds).unwrap();
        let data: Vec<&[Vec<Value>]> = plan.tables.iter().map(|t| tables[t.as_str()].rows.as_slice()).collect();
        let rows = plan.execute(&data, params).unwrap();
        (0..rows.len())
            .map(|i| {
                plan.output.iter().map(|r| data[r.table][rows.get(i)[r.table] as usize][r.column].clone()).collect()
            })
            .collect()
    };
    let s = |v: &str| Value::from(v);
    assert_eq!(run("SELECT `Value` FROM `Property` WHERE `Property` = 'ProductName'", &[]), [[s("Fixture App")]]);
    assert_eq!(run("select Value from Property where Property = ?", &[s("Accent")]), [[s("Caf\u{e9}")]]);
    assert_eq!(
        run("SELECT `Feature`, `Level` FROM `Feature` WHERE `Level` > ? ORDER BY `Level`", &[Value::Int(1)]),
        [vec![s("Docs"), Value::Int(3)], vec![s("Tools"), Value::Int(200)]]
    );
    // Without ORDER BY the rows come in the table's stored order, which
    // the program does not rely on.
    let mut joined = run(
        "SELECT `FeatureComponents`.`Component_`, `Directory_` FROM `FeatureComponents`, `Component` \
         WHERE `FeatureComponents`.`Component_` = `Component`.`Component` AND `Feature_` = 'Tools'",
        &[],
    );
    joined.sort();
    assert_eq!(joined, [vec![s("Cli"), s("INSTALLDIR")], vec![s("Core"), s("INSTALLDIR")]]);
    assert_eq!(run("SELECT DISTINCT `Feature_` FROM `FeatureComponents`", &[]).len(), 3);
    assert_eq!(run("SELECT `Feature` FROM `Feature` WHERE `Title` IS NULL", &[]), [[s("Tools")]]);
    assert_eq!(run("SELECT `Name`, `Data` FROM `Binary` ORDER BY `Name`", &[]).len(), 2);
    assert_eq!(p.stream("Binary.Blob").unwrap(), blob());
}
