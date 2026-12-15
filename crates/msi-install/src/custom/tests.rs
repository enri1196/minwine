//! DLL custom actions (D896) on the fixture package, with CustomAction
//! rows and a Binary stream added, and the DLL modelled by the machine.

use std::alloc::System;
use std::string::{String, ToString};

use alloc::vec::Vec;

use crate::actions::{self, Stop};
use crate::session::{Session, State};
use crate::tests::{Dll, FILE_NOT_FOUND, Fake, Fixture, init};
use crate::{
    ERROR_INSTALL_FAILURE, ERROR_INSTALL_USEREXIT, ERROR_NO_MORE_ITEMS, Field, FileSource, Package, Table, Text, text,
};

const DLL: &[u8] = b"MZ a custom action DLL";

/// The fixture with custom actions of types 1 and 17 and one Binary row.
struct WithActions {
    fixture: Fixture,
    installed: String,
}

const ROWS: &[(&str, i32, &str, &str)] = &[
    ("DllOk", 1, "CA", "Ok"),
    ("DllFail", 1, "CA", "Fail"),
    ("DllFailContinue", 1 | 0x40, "CA", "Fail"),
    ("DllSkip", 1, "CA", "Skip"),
    ("DllCancel", 1, "CA", "Cancel"),
    ("DllNotCalled", 1, "CA", "NotCalled"),
    ("DllOnce", 1 | 0x100, "CA", "Ok"),
    ("DllInScript", 1 | 0x400, "CA", "Ok"),
    ("DllNoRow", 1, "Nope", "Ok"),
    ("DllNoEntry", 1, "CA", "Missing"),
];

impl Package<System> for WithActions {
    fn table(&mut self, name: &str) -> Result<Option<Table<System>>, u32> {
        let mut t = self.fixture.table(name)?;
        if name == "CustomAction"
            && let Some(t) = t.as_mut()
        {
            let installed = self.installed.clone();
            let extra =
                ROWS.iter().map(|r| (r.0, r.1, r.2, r.3)).chain([("DllInstalled", 17, installed.as_str(), "Ok")]);
            for (action, ty, source, target) in extra {
                let mut row = Vec::new_in(System);
                for c in &t.columns {
                    row.push(match c.as_slice() {
                        b"Action" => Field::Str(text(&System, action)),
                        b"Type" => Field::Int(ty),
                        b"Source" => Field::Str(text(&System, source)),
                        b"Target" => Field::Str(text(&System, target)),
                        _ => Field::Null,
                    });
                }
                t.rows.push(row);
            }
        }
        if name == "TestSequence" {
            let mut columns = Vec::new_in(System);
            let mut rows = Vec::new_in(System);
            for c in ["Action", "Condition", "Sequence"] {
                columns.push(text(&System, c));
            }
            for (action, n) in [("DllOk", 1), ("DllSkip", 2), ("DllFail", 3)] {
                let mut row = Vec::new_in(System);
                row.push(Field::Str(text(&System, action)));
                row.push(Field::Null);
                row.push(Field::Int(n));
                rows.push(row);
            }
            return Ok(Some(Table { columns, rows }));
        }
        Ok(t)
    }

    fn file(&mut self, source: FileSource<'_>, out: &mut Text<System>) -> Result<(), u32> {
        self.fixture.file(source, out)
    }

    fn word_count(&mut self) -> i32 {
        self.fixture.word_count()
    }

    fn package_code(&mut self, out: &mut Text<System>) {
        self.fixture.package_code(out)
    }

    fn stream(&mut self, name: &str, out: &mut Text<System>) -> Result<(), u32> {
        if name != "Binary.CA" {
            return Err(FILE_NOT_FOUND);
        }
        out.extend_from_slice(DLL);
        Ok(())
    }
}

/// The model DLL: its entry points by name. `Ok` records the call in the
/// properties and checks the DLL's bytes are on the machine.
fn model(m: &mut Fake, path: &str, entry: &str, state: &mut State<System>) -> Result<u32, u32> {
    let calls = state.get("CALLS").to_string();
    let mut calls = if calls.is_empty() { String::new() } else { calls + ";" };
    calls.push_str(entry);
    state.set("CALLS", &calls);
    state.set("LASTPATH", path);
    let bytes = m.file(path).map(<[u8]>::to_vec);
    match entry {
        "Ok" => {
            state.set("DLLBYTES", if bytes.as_deref() == Some(DLL) { "yes" } else { "no" });
            Ok(0)
        }
        "Fail" => Ok(ERROR_INSTALL_FAILURE),
        "Skip" => Ok(ERROR_NO_MORE_ITEMS),
        "Cancel" => Ok(ERROR_INSTALL_USEREXIT),
        "NotCalled" => Ok(1626),
        // GetProcAddress's ERROR_PROC_NOT_FOUND.
        _ => Err(127),
    }
}

fn machine() -> Fake {
    let mut m = Fake::windows();
    m.dirs.insert("c:\\temp".into());
    m.dll = Some(Dll(model));
    m
}

/// Run `body` on a prepared session over the fixture with the actions.
fn session<R>(m: &mut Fake, body: impl FnOnce(&mut Session<'_, System>) -> R) -> R {
    let mut package = WithActions { fixture: Fixture::open(), installed: String::new() };
    let mut s = Session::new(System, &mut package, m);
    actions::prepare(&mut s, &init("")).unwrap();
    s.state.set("TempFolder", "C:\\Temp\\");
    body(&mut s)
}

#[test]
fn a_binary_dll_runs_from_a_temporary_file_that_is_deleted_after() {
    let mut m = machine();
    let (path, bytes) = session(&mut m, |s| {
        assert_eq!(actions::action(s, "DllOk"), Ok(()));
        (s.state.get("LASTPATH").to_string(), s.state.get("DLLBYTES").to_string())
    });
    assert!(path.starts_with("C:\\Temp\\MSI") && path.ends_with(".tmp"), "{path}");
    assert_eq!(bytes, "yes");
    assert!(m.file(&path).is_none(), "the temporary file is deleted");
    assert!(m.logged("custom action DllOk: Ok returned 0"));
}

#[test]
fn the_entry_return_maps_as_documented() {
    let mut m = machine();
    session(&mut m, |s| {
        assert_eq!(actions::action(s, "DllFail"), Err(Stop(ERROR_INSTALL_FAILURE)));
        assert_eq!(actions::action(s, "DllFailContinue"), Ok(()));
        assert_eq!(actions::action(s, "DllSkip"), Err(Stop(ERROR_NO_MORE_ITEMS)));
        assert_eq!(actions::action(s, "DllCancel"), Err(Stop(ERROR_INSTALL_USEREXIT)));
        assert_eq!(actions::action(s, "DllNotCalled"), Ok(()));
        assert_eq!(actions::action(s, "DllOnce"), Ok(()));
        assert_eq!(s.state.get("CALLS"), "Fail;Fail;Skip;Cancel;NotCalled;Ok");
    });
}

#[test]
fn what_cannot_run_fails_the_install_visibly() {
    let mut m = machine();
    session(&mut m, |s| {
        assert_eq!(actions::action(s, "DllInScript"), Err(Stop(ERROR_INSTALL_FAILURE)));
        assert_eq!(actions::action(s, "DllNoRow"), Err(Stop(ERROR_INSTALL_FAILURE)));
        assert_eq!(actions::action(s, "DllNoEntry"), Err(Stop(ERROR_INSTALL_FAILURE)));
        // Not yet installed: [#key] is empty before costing.
        assert_eq!(actions::action(s, "DllInstalled"), Err(Stop(ERROR_INSTALL_FAILURE)));
        assert_eq!(s.state.get("CALLS"), "Missing");
    });
    assert!(m.logged("custom action DllNoRow: the Binary table has no row Nope"));
    assert!(m.logged("custom action DllNoEntry: Missing could not be called (error 127)"));
    let mut m = machine();
    m.dll = None;
    session(&mut m, |s| assert_eq!(actions::action(s, "DllOk"), Err(Stop(ERROR_INSTALL_FAILURE))));
}

#[test]
fn an_installed_dll_runs_where_the_install_put_it() {
    let mut m = machine();
    let mut package = WithActions { fixture: Fixture::open(), installed: String::new() };
    let key = {
        let t = package.fixture.table("File").unwrap().unwrap();
        let k = t.column("File");
        crate::session::str_at(&t.rows[0], k).unwrap().to_string()
    };
    package.installed = key;
    let mut s = Session::new(System, &mut package, &mut m);
    actions::prepare(&mut s, &init("")).unwrap();
    for a in ["CostInitialize", "FileCost", "CostFinalize"] {
        actions::action(&mut s, a).unwrap();
    }
    assert_eq!(actions::action(&mut s, "DllInstalled"), Ok(()));
    let path = s.state.get("LASTPATH").to_string();
    drop(s);
    assert!(path.starts_with("C:\\Program Files\\Minwine Fixture\\"), "{path}");
}

#[test]
fn skip_the_rest_ends_the_sequence_with_success() {
    let mut m = machine();
    session(&mut m, |s| {
        assert_eq!(actions::run_sequence(s, "TestSequence"), Ok(()));
        assert_eq!(s.state.get("CALLS"), "Ok;Skip");
    });
    assert!(m.logged("Action DllSkip skips the rest of TestSequence."));
}
