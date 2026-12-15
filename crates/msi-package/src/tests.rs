//! Packages built with the `msi` crate's writer, and cabinets from
//! `redist`'s fixtures (stored and MSZIP data).

use std::io::{Cursor, Write};

use msi::{Column, Insert, PackageType};
use redist::cab::{CabError, MSZIP};
use redist::fixture::{cabinet, mszip_stored, stored};

use super::*;

mod fixtures;

pub(crate) const APP: &[u8] = b"MZ app bytes";
pub(crate) const README: &[u8] = b"read me\r\n";
pub(crate) const EXTRA: &[u8] = b"in the second cabinet";

/// A File row: (key, component, FileName, FileSize, Attributes, Sequence).
pub(crate) type FileRow = (&'static str, &'static str, &'static str, i32, Option<i32>, i32);

/// The parts of a test package; `build` writes it.
pub(crate) struct Spec {
    pub(crate) word_count: i32,
    pub(crate) properties: Vec<(&'static str, Option<&'static str>)>,
    pub(crate) media: Vec<(i32, i32, Option<&'static str>)>,
    pub(crate) files: Vec<FileRow>,
    pub(crate) components: Vec<(&'static str, &'static str)>,
    pub(crate) streams: Vec<(&'static str, Vec<u8>)>,
}

impl Spec {
    /// Compressed, short and long names, two files in one MSZIP cabinet.
    pub(crate) fn compressed() -> Spec {
        let block = [APP, README].concat();
        let cab = cabinet(
            MSZIP,
            &[mszip_stored(&block)],
            &[("app.exe", 0, APP.len() as u32), ("readme", APP.len() as u32, README.len() as u32)],
            None,
        );
        Spec {
            word_count: 2,
            properties: vec![("ProductName", Some("Test App")), ("ProductVersion", Some("1.2.3")), ("Empty", None)],
            media: vec![(1, 2, Some("#data1.cab"))],
            files: vec![
                ("app.exe", "C_App", "APP.EXE|Test App.exe", APP.len() as i32, None, 1),
                ("readme", "C_Docs", "README.TXT|Read Me.txt", README.len() as i32, None, 2),
            ],
            components: vec![("C_App", "INSTALLDIR"), ("C_Docs", "DocsDir")],
            streams: vec![("data1.cab", cab)],
        }
    }

    pub(crate) fn build(&self) -> Vec<u8> {
        let mut db = msi::Package::create(PackageType::Installer, Cursor::new(Vec::new())).unwrap();
        db.summary_info_mut().set_word_count(self.word_count);
        db.create_table(
            "Property",
            vec![
                Column::build("Property").primary_key().id_string(72),
                Column::build("Value").nullable().text_string(0),
            ],
        )
        .unwrap();
        db.create_table(
            "Directory",
            vec![
                Column::build("Directory").primary_key().id_string(72),
                Column::build("Directory_Parent").nullable().id_string(72),
                Column::build("DefaultDir").text_string(255),
            ],
        )
        .unwrap();
        db.create_table(
            "Component",
            vec![Column::build("Component").primary_key().id_string(72), Column::build("Directory_").id_string(72)],
        )
        .unwrap();
        db.create_table(
            "File",
            vec![
                Column::build("File").primary_key().id_string(72),
                Column::build("Component_").id_string(72),
                Column::build("FileName").text_string(255),
                Column::build("FileSize").int32(),
                Column::build("Attributes").nullable().int16(),
                Column::build("Sequence").int32(),
            ],
        )
        .unwrap();
        db.create_table(
            "Media",
            vec![
                Column::build("DiskId").primary_key().int16(),
                Column::build("LastSequence").int32(),
                Column::build("Cabinet").nullable().text_string(255),
            ],
        )
        .unwrap();
        let opt = |v: Option<&str>| v.map_or(Value::Null, Value::from);
        let opt_int = |v: Option<i32>| v.map_or(Value::Null, Value::from);
        let mut q = Insert::into("Property");
        for (name, value) in &self.properties {
            q = q.row(vec![Value::from(*name), opt(*value)]);
        }
        db.insert_rows(q).unwrap();
        let dirs = [
            ("TARGETDIR", None, "SourceDir"),
            ("ProgramFiles64Folder", Some("TARGETDIR"), "PFiles"),
            ("INSTALLDIR", Some("ProgramFiles64Folder"), "TESTAPP|Test App"),
            ("DocsDir", Some("INSTALLDIR"), "DOCS|Documents:Docs"),
        ];
        let mut q = Insert::into("Directory");
        for (key, parent, default_dir) in dirs {
            q = q.row(vec![Value::from(key), opt(parent), Value::from(default_dir)]);
        }
        db.insert_rows(q).unwrap();
        let mut q = Insert::into("Component");
        for (key, dir) in &self.components {
            q = q.row(vec![Value::from(*key), Value::from(*dir)]);
        }
        db.insert_rows(q).unwrap();
        let mut q = Insert::into("File");
        for (key, component, name, size, attributes, sequence) in &self.files {
            q = q.row(vec![
                Value::from(*key),
                Value::from(*component),
                Value::from(*name),
                Value::from(*size),
                opt_int(*attributes),
                Value::from(*sequence),
            ]);
        }
        db.insert_rows(q).unwrap();
        let mut q = Insert::into("Media");
        for (disk, last, cab) in &self.media {
            q = q.row(vec![Value::Int(*disk), Value::Int(*last), opt(*cab)]);
        }
        db.insert_rows(q).unwrap();
        for (name, bytes) in &self.streams {
            db.write_stream(name).unwrap().write_all(bytes).unwrap();
        }
        db.into_inner().unwrap().into_inner()
    }
}

fn open(spec: &Spec) -> Package {
    Package::open(spec.build()).unwrap()
}

fn files_of(p: &mut Package) -> Result<Vec<File>, MsiError> {
    let dirs = p.directories(&|_| None)?;
    p.files(&dirs)
}

fn v(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|p| p.to_string()).collect()
}

fn file_error(result: Result<impl std::fmt::Debug, MsiError>) -> (String, String) {
    match result {
        Err(MsiError::File { key, reason }) => (key, reason),
        other => panic!("expected a file error, got {other:?}"),
    }
}

#[test]
fn word_count_bits_are_the_four_flags() {
    assert_eq!(Flags::from_word_count(0), Flags::default());
    let all = Flags { short_names: true, compressed: true, admin_image: true, no_elevation: true };
    assert_eq!(Flags::from_word_count(15), all);
    assert_eq!(Flags::from_word_count(2), Flags { compressed: true, ..Flags::default() });
    assert_eq!(open(&Spec::compressed()).flags(), Flags { compressed: true, ..Flags::default() });
}

#[test]
fn not_an_msi_is_an_open_error() {
    assert!(matches!(Package::open(b"MZ not a compound file".to_vec()), Err(MsiError::Open(_))));
    assert!(matches!(Package::open(Vec::new()), Err(MsiError::Open(_))));
}

#[test]
fn properties_skip_null_values() {
    let props = open(&Spec::compressed()).properties().unwrap();
    assert_eq!(props.get("ProductName").map(String::as_str), Some("Test App"));
    assert_eq!(props.get("ProductVersion").map(String::as_str), Some("1.2.3"));
    assert!(!props.contains_key("Empty"));
}

#[test]
fn any_table_reads_generically_and_a_missing_one_is_none() {
    let mut p = open(&Spec::compressed());
    assert!(p.table_names().iter().any(|t| t == "Media"));
    let media = p.table("Media").unwrap().unwrap();
    assert_eq!(media.columns, v(&["DiskId", "LastSequence", "Cabinet"]));
    assert_eq!(media.rows, vec![vec![Value::Int(1), Value::Int(2), Value::from("#data1.cab")]]);
    assert_eq!(p.table("Registry").unwrap(), None);
}

#[test]
fn compressed_files_join_component_directory_and_cabinet() {
    let mut p = open(&Spec::compressed());
    let files = files_of(&mut p).unwrap();
    assert_eq!(files.len(), 2);
    let app = &files[0];
    assert_eq!((app.key.as_str(), app.component.as_str(), app.directory.as_str()), ("app.exe", "C_App", "INSTALLDIR"));
    assert_eq!(app.name, Name { short: Some("APP.EXE".into()), long: "Test App.exe".into() });
    assert_eq!((app.size, app.sequence, app.disk), (APP.len() as u32, 1, 1));
    assert_eq!(app.target, v(&["SourceDir", "PFiles", "Test App", "Test App.exe"]));
    assert_eq!(app.source, Source::Embedded { stream: "data1.cab".into() });
    assert_eq!(files[1].target, v(&["SourceDir", "PFiles", "Test App", "Documents", "Read Me.txt"]));
}

#[test]
fn directory_properties_place_the_files() {
    let mut p = open(&Spec::compressed());
    let dirs =
        p.directories(&|key| (key == "ProgramFiles64Folder").then(|| "C:\\Program Files\\".to_string())).unwrap();
    let files = p.files(&dirs).unwrap();
    assert_eq!(files[0].target, v(&["C:", "Program Files", "Test App", "Test App.exe"]));
}

#[test]
fn extract_returns_each_file_in_the_order_asked() {
    let mut p = open(&Spec::compressed());
    let files = files_of(&mut p).unwrap();
    let reversed: Vec<File> = files.iter().rev().cloned().collect();
    let out = p.extract(&reversed).unwrap();
    assert_eq!(out, vec![("readme".to_string(), README.to_vec()), ("app.exe".to_string(), APP.to_vec())]);
    // A subset reads only what it names.
    assert_eq!(p.extract(&files[..1]).unwrap(), vec![("app.exe".to_string(), APP.to_vec())]);
}

#[test]
fn media_rows_split_files_by_sequence_and_attributes_override_the_flag() {
    let mut spec = Spec::compressed();
    spec.media = vec![(1, 2, Some("#data1.cab")), (2, 3, Some("disk2.cab")), (3, 5, Some("#data3.cab"))];
    spec.files.push(("extra", "C_App", "Extra.dat", EXTRA.len() as i32, None, 3));
    // Sequence 4 is under media 3; the attribute makes it uncompressed.
    spec.files.push(("loose", "C_Docs", "LOOSE.TXT|Loose File.txt", 4, Some(FILE_NONCOMPRESSED), 4));
    spec.files.push(("stored", "C_App", "Stored.bin", EXTRA.len() as i32, None, 5));
    spec.streams.push(("data3.cab", stored(&[("stored", EXTRA)])));
    let mut p = open(&spec);
    let files = files_of(&mut p).unwrap();
    assert_eq!(files[2].source, Source::External { cabinet: "disk2.cab".into() });
    assert_eq!(files[2].disk, 2);
    assert_eq!(files[3].source, Source::Uncompressed { path: v(&["PFiles", "Test App", "Docs", "Loose File.txt"]) });
    assert_eq!(files[4].source, Source::Embedded { stream: "data3.cab".into() });
    // Two embedded cabinets in one call.
    let both = p.extract(&[files[4].clone(), files[0].clone()]).unwrap();
    assert_eq!(both, vec![("stored".to_string(), EXTRA.to_vec()), ("app.exe".to_string(), APP.to_vec())]);
    assert_eq!(file_error(p.extract(&files[2..3])), ("extra".into(), "it is not in an embedded cabinet".into()));
    assert_eq!(file_error(p.extract(&files[3..4])), ("loose".into(), "it is not in an embedded cabinet".into()));
}

#[test]
fn an_uncompressed_package_uses_short_source_names_when_flagged() {
    let mut spec = Spec::compressed();
    spec.word_count = 1;
    // The attribute compresses this one file against the summary. DocsDir's
    // source part, `Docs`, has no short name, so it stays as it is.
    spec.files[0].4 = Some(FILE_COMPRESSED);
    let mut p = open(&spec);
    let files = files_of(&mut p).unwrap();
    assert_eq!(files[0].source, Source::Embedded { stream: "data1.cab".into() });
    assert_eq!(files[1].source, Source::Uncompressed { path: v(&["PFiles", "TESTAPP", "Docs", "README.TXT"]) });
}

#[test]
fn rows_that_cannot_be_placed_are_errors() {
    let case = |edit: &dyn Fn(&mut Spec)| {
        let mut spec = Spec::compressed();
        edit(&mut spec);
        file_error(files_of(&mut open(&spec)))
    };
    assert_eq!(case(&|s| s.files[0].1 = "C_Missing").1, "its component is not in the table");
    assert_eq!(case(&|s| s.components[0].1 = "NoSuchDir").1, "its directory is not in the table");
    assert_eq!(case(&|s| s.files[1].5 = 9).1, "no Media row covers its sequence");
    assert_eq!(case(&|s| s.files[0].3 = -1).1, "a negative FileSize");
    assert_eq!(case(&|s| s.media[0].2 = None).1, "it is compressed and its Media row names no cabinet");
    assert_eq!(case(&|s| s.media[0].2 = Some("#")).1, "it is compressed and its Media row names no cabinet");
}

#[test]
fn a_cabinet_that_disagrees_with_the_file_table_is_an_error() {
    let mut spec = Spec::compressed();
    spec.files[0].3 += 1;
    let mut p = open(&spec);
    let files = files_of(&mut p).unwrap();
    assert_eq!(file_error(p.extract(&files)).1, "its cabinet entry's size differs from FileSize");

    let mut spec = Spec::compressed();
    spec.streams[0].1 = stored(&[("other", APP), ("readme", README)]);
    let mut p = open(&spec);
    let files = files_of(&mut p).unwrap();
    assert_eq!(file_error(p.extract(&files)), ("app.exe".into(), "its cabinet has no entry of its key".into()));
}

#[test]
fn a_missing_or_broken_cabinet_stream_is_an_error() {
    let mut spec = Spec::compressed();
    spec.streams[0].1 = b"not a cabinet".to_vec();
    let mut p = open(&spec);
    let files = files_of(&mut p).unwrap();
    match p.extract(&files) {
        Err(MsiError::Cabinet { stream, error }) => {
            assert_eq!((stream.as_str(), error), ("data1.cab", CabError::NotCabinet))
        }
        other => panic!("expected a cabinet error, got {other:?}"),
    }

    let mut spec = Spec::compressed();
    spec.streams.clear();
    let mut p = open(&spec);
    let files = files_of(&mut p).unwrap();
    assert!(matches!(p.extract(&files), Err(MsiError::Read { .. })));
}

#[test]
fn a_table_without_a_required_column_is_an_error() {
    let mut db = msi::Package::create(PackageType::Installer, Cursor::new(Vec::new())).unwrap();
    db.create_table("Property", vec![Column::build("Property").primary_key().id_string(72)]).unwrap();
    let mut p = Package::open(db.into_inner().unwrap().into_inner()).unwrap();
    match p.properties() {
        Err(MsiError::Table { table, reason, .. }) => {
            assert_eq!((table.as_str(), reason.as_str()), ("Property", "the table has no Value column"))
        }
        other => panic!("expected a table error, got {other:?}"),
    }
}
