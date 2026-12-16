use std::alloc::System;
use std::vec::Vec as StdVec;

use super::*;
use crate::tests::{Fake, utf16};
use crate::{FileInfo, Root, value_type};

/// A package with no files: the script tests write registry values and
/// folders only, or files whose source fails.
struct NoFiles;

impl Package<System> for NoFiles {
    fn table(&mut self, _: &str) -> Result<Option<crate::Table<System>>, u32> {
        Ok(None)
    }

    fn file(&mut self, _: FileSource<'_>, out: &mut Text<System>) -> Result<(), u32> {
        out.extend_from_slice(b"new");
        Ok(())
    }

    fn word_count(&mut self) -> i32 {
        2
    }

    fn package_code(&mut self, _: &mut Text<System>) {}
}

fn t(s: &str) -> Text<System> {
    text(&System, s)
}

fn key(path: &str) -> RegKey<System> {
    RegKey { root: Root::LocalMachine, path: t(path), wow64_32: false }
}

fn settings() -> Settings<'static> {
    Settings { reinstall_mode: "", product_language: 1033 }
}

fn file_op(path: &str) -> Op<System> {
    Op::InstallFile {
        path: t(path),
        source: Source::Cabinet { cabinet: t("#c.cab"), key: t("k") },
        size: 3,
        version: None,
        languages: t(""),
    }
}

fn value(name: &str, v: &str) -> Op<System> {
    Op::WriteValue { key: key("Software\\A\\B"), name: t(name), value: registry::encode(&System, v).unwrap() }
}

fn run_ops(m: &mut Fake, ops: &[Op<System>]) -> Result<(), Failed> {
    run(&System, m, &mut NoFiles, ops, settings())
}

#[test]
fn files_and_folders_are_created_with_their_parents() {
    let mut m = Fake::new();
    run_ops(&mut m, &[Op::CreateFolder { path: t("C:\\a\\b\\c") }, file_op("C:\\x\\y\\f.txt")]).unwrap();
    assert!(m.dirs.contains("c:\\a\\b\\c"));
    assert_eq!(m.file("C:\\x\\y\\f.txt"), Some(&b"new"[..]));
}

#[test]
fn a_failure_undoes_every_done_operation() {
    let mut m = Fake::new();
    m.put_file("C:\\app\\keep.txt", b"old", FileInfo::default());
    m.set(Root::LocalMachine, "Software\\A", "v", value_type::SZ, &utf16("before"));
    let before = m.state();
    m.fail_writes = Some("fails".into());
    let ops = [
        Op::CreateFolder { path: t("C:\\new\\dir") },
        file_op("C:\\app\\keep.txt"),
        file_op("C:\\app\\added.txt"),
        value("x", "1"),
        Op::WriteValue { key: key("Software\\A"), name: t("v"), value: registry::encode(&System, "after").unwrap() },
        Op::RemoveKey { key: key("Software\\A\\B") },
        Op::RemoveFile { path: t("C:\\app\\keep.txt") },
        file_op("C:\\app\\fails.txt"),
    ];
    let err = run_ops(&mut m, &ops).unwrap_err();
    assert_eq!((err.op, err.error), (7, 5));
    assert_eq!(m.state(), before);
}

#[test]
fn a_replaced_file_is_backed_up_and_the_backup_removed() {
    let mut m = Fake::new();
    m.put_file("C:\\app\\f.txt", b"old", FileInfo::default());
    run_ops(&mut m, &[file_op("C:\\app\\f.txt")]).unwrap();
    assert_eq!(m.file("C:\\app\\f.txt"), Some(&b"new"[..]));
    assert!(m.files.keys().all(|k| !k.contains("config.msi")));
    assert!(!m.dirs.contains("c:\\config.msi"));
}

#[test]
fn versioning_keeps_a_newer_file() {
    let mut m = Fake::new();
    let newer = FileInfo { version: crate::version::parse("2.0"), ..FileInfo::default() };
    m.put_file("C:\\app\\f.dll", b"old", newer);
    let op = Op::InstallFile {
        path: t("C:\\app\\f.dll"),
        source: Source::Cabinet { cabinet: t("#c.cab"), key: t("k") },
        size: 3,
        version: crate::version::parse("1.0"),
        languages: t(""),
    };
    run_ops(&mut m, &[op]).unwrap();
    assert_eq!(m.file("C:\\app\\f.dll"), Some(&b"old"[..]));
    assert!(m.logged("kept the existing"));
}

#[test]
fn multi_strings_append_and_come_off_again() {
    let mut m = Fake::new();
    let mut old = utf16("a");
    old.extend(utf16("b"));
    old.extend_from_slice(&[0, 0]);
    m.set(Root::LocalMachine, "Software\\A\\B", "m", value_type::MULTI_SZ, &old);
    run_ops(&mut m, &[value("m", "\0c")]).unwrap();
    let mut want: StdVec<u8> = utf16("a");
    want.extend(utf16("b"));
    want.extend(utf16("c"));
    want.extend_from_slice(&[0, 0]);
    assert_eq!(m.value(Root::LocalMachine, "Software\\A\\B", false, "m"), Some((value_type::MULTI_SZ, want)));
    let added = registry::encode(&System, "\0c").unwrap().data;
    run_ops(&mut m, &[Op::RemoveValue { key: key("Software\\A\\B"), name: t("m"), multi: Some(added) }]).unwrap();
    assert_eq!(m.value(Root::LocalMachine, "Software\\A\\B", false, "m"), Some((value_type::MULTI_SZ, old)));
}

#[test]
fn only_empty_keys_go_with_remove_empty_key() {
    let mut m = Fake::new();
    m.set(Root::LocalMachine, "Software\\Full", "v", value_type::SZ, &utf16("x"));
    run_ops(&mut m, &[Op::CreateKey { key: key("Software\\Empty") }]).unwrap();
    run_ops(
        &mut m,
        &[Op::RemoveEmptyKey { key: key("Software\\Full") }, Op::RemoveEmptyKey { key: key("Software\\Empty") }],
    )
    .unwrap();
    assert!(m.has_key(Root::LocalMachine, "Software\\Full", false));
    assert!(!m.has_key(Root::LocalMachine, "Software\\Empty", false));
}
