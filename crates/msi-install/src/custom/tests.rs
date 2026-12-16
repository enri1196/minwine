//! DLL (D930) and EXE (D932) custom actions on the fixture package, with
//! CustomAction rows and Binary streams added, and the DLL and the
//! processes modelled by the machine.

use std::alloc::System;
use std::string::{String, ToString};
use std::vec::Vec as StdVec;

use alloc::vec::Vec;

use crate::actions::{self, Stop};
use crate::session::{Session, State};
use crate::tests::{Dll, FILE_NOT_FOUND, Fake, Fixture, init};
use crate::{
    ERROR_INSTALL_FAILURE, ERROR_INSTALL_USEREXIT, ERROR_NO_MORE_ITEMS, Field, FileSource, Package, Table, Text, text,
};

const DLL: &[u8] = b"MZ a custom action DLL";
const EXE: &[u8] = b"MZ a custom action EXE";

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
    ("DllAsync", 1 | 0x80, "CA", "Ok"),
    ("ExeOk", 2, "EXE", "run [ProductName]"),
    ("ExeNoArguments", 2, "EXE", ""),
    ("ExeFail", 2, "EXE", "exit 3"),
    ("ExeFailContinue", 2 | 0x40, "EXE", "exit 3"),
    ("ExeAsync", 2 | 0x80, "EXE", "exit 4"),
    ("ExeAsyncOk", 2 | 0x80, "EXE", "exit 0"),
    ("ExeNoWait", 2 | 0xC0, "EXE", "exit 5"),
    ("ExeInScript", 2 | 0x400, "EXE", ""),
    ("ExeNoRow", 2, "Nope", ""),
    ("ExeProperty", 50, "TOOL", "exit [EXITCODE]"),
    ("ExeDirectory", 34, "TARGETDIR", "\"C:\\Tools\\tool.exe\" go"),
    ("ExeNoDirectory", 34, "NOSUCHDIR", "tool.exe"),
    // In-script actions (D934).
    ("RbA", 1 | 0xD00, "CA", "Rec"),
    ("DefA", 1 | 0xC00, "CA", "Rec"),
    ("CmA", 1 | 0xE00, "CA", "Rec"),
    ("DefB", 1 | 0x4400, "CA", "Rec"),
    ("DefFail", 1 | 0x400, "CA", "RecFail"),
    ("DefFailContinue", 1 | 0x440, "CA", "RecFail"),
    ("RbLate", 1 | 0x500, "CA", "Rec"),
    ("CmFail", 1 | 0x600, "CA", "RecFail"),
    ("DefHidden", 1 | 0x2400, "CA", "Rec"),
    ("DefExe", 34 | 0x400, "TARGETDIR", "\"[TOOL]\" go"),
    ("DefExeBinary", 2 | 0x400, "EXE", "exit 0"),
    ("DefExeFail", 2 | 0x400, "EXE", "exit 3"),
    ("DefAsync", 2 | 0x480, "EXE", "exit 6"),
    ("RbAsync", 2 | 0x580, "EXE", "exit 0"),
    ("DefAsyncContinue", 2 | 0x4C0, "EXE", "exit 0"),
    ("DllAsyncDeferred", 1 | 0x480, "CA", "Rec"),
    ("DefSkip", 1 | 0x400, "CA", "Skip"),
    ("DefScript", 6 | 0x400, "CA", "Rec"),
    ("DefBoth", 1 | 0x700, "CA", "Rec"),
];

impl Package<System> for WithActions {
    fn table(&mut self, name: &str) -> Result<Option<Table<System>>, u32> {
        let mut t = self.fixture.table(name)?;
        if name == "CustomAction"
            && let Some(t) = t.as_mut()
        {
            let installed = self.installed.clone();
            let extra = ROWS.iter().map(|r| (r.0, r.1, r.2, r.3)).chain([
                ("DllInstalled", 17, installed.as_str(), "Ok"),
                ("ExeInstalled", 18, installed.as_str(), "exit 0"),
            ]);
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
        let sequence: &[(&str, i32)] = match name {
            "TestSequence" => &[("DllOk", 1), ("DllSkip", 2), ("DllFail", 3)],
            "AsyncSequence" => &[("ExeAsync", 1), ("ExeNoWait", 2), ("DllOk", 3)],
            "AsyncOkSequence" => &[("ExeAsyncOk", 1), ("DllOk", 2)],
            "ScriptSequence" => &[
                ("InstallInitialize", 1),
                ("RbA", 2),
                ("DefA", 3),
                ("CmA", 4),
                ("DefB", 5),
                ("DllOk", 6),
                ("InstallFinalize", 7),
            ],
            "ScriptFailSequence" => &[
                ("InstallInitialize", 1),
                ("RbA", 2),
                ("DefA", 3),
                ("CmA", 4),
                ("DefB", 5),
                ("DefFail", 6),
                ("RbLate", 7),
                ("InstallFinalize", 8),
            ],
            "CommitFailSequence" => &[
                ("InstallInitialize", 1),
                ("RbA", 2),
                ("DefA", 3),
                ("CmFail", 4),
                ("RbLate", 5),
                ("InstallFinalize", 6),
            ],
            _ => &[],
        };
        if !sequence.is_empty() {
            let mut columns = Vec::new_in(System);
            let mut rows = Vec::new_in(System);
            for c in ["Action", "Condition", "Sequence"] {
                columns.push(text(&System, c));
            }
            for &(action, n) in sequence {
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
        out.extend_from_slice(match name {
            "Binary.CA" => DLL,
            "Binary.EXE" => EXE,
            _ => return Err(FILE_NOT_FOUND),
        });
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
        // In-script actions (D934): what the session gives, to the log.
        "Rec" | "RecFail" => {
            let (mode, language) = match state.deferred {
                Some(d) => (std::format!("{:?}", d.when), d.language),
                None => ("Immediate".to_string(), 0),
            };
            // Leave out the model's own CALLS and LASTPATH.
            let names: StdVec<&str> =
                state.properties().map(|(k, _)| k).filter(|k| !matches!(*k, "CALLS" | "LASTPATH")).collect();
            m.log.push(std::format!(
                "ran {} {mode} {language} [{}] data={} bytes={}",
                entry,
                names.join(","),
                state.get("CustomActionData"),
                bytes.as_deref() == Some(DLL),
            ));
            Ok(if entry == "Rec" { 0 } else { ERROR_INSTALL_FAILURE })
        }
        // GetProcAddress's ERROR_PROC_NOT_FOUND.
        _ => Err(127),
    }
}

fn machine() -> Fake {
    let mut m = Fake::windows();
    m.dirs.insert("c:\\temp".into());
    m.dll = Some(Dll(model));
    m.exe = true;
    m
}

/// Run `body` on a prepared session over the fixture with the actions.
fn session<R>(m: &mut Fake, body: impl FnOnce(&mut Session<'_, System>) -> R) -> R {
    let mut package = WithActions { fixture: Fixture::open(), installed: String::new() };
    let mut s = Session::new(System, &mut package, m);
    actions::prepare(&mut s, &init("")).unwrap();
    s.state.set("TempFolder", "C:\\Temp\\");
    s.state.set("System64Folder", "C:\\Windows\\System32\\");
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

#[test]
fn a_binary_exe_runs_from_a_temporary_file_with_its_arguments() {
    let mut m = machine();
    session(&mut m, |s| {
        assert_eq!(actions::action(s, "ExeOk"), Ok(()));
        assert_eq!(actions::action(s, "ExeNoArguments"), Ok(()));
    });
    let [ok, bare] = &m.processes[..] else { panic!("{:?}", m.processes) };
    let (program, arguments) = ok.command.strip_prefix('"').unwrap().split_once('"').unwrap();
    assert!(program.starts_with("C:\\Temp\\MSI") && program.ends_with(".tmp"), "{program}");
    assert_eq!(arguments, " run Minwine Fixture");
    assert!(ok.file_present && ok.waited);
    // System32, where Windows runs them (D933).
    assert_eq!(ok.directory.as_deref(), Some("C:\\Windows\\System32\\"));
    assert!(m.file(program).is_none(), "the temporary file is deleted");
    assert!(bare.command.ends_with(".tmp\""), "no space without arguments: {}", bare.command);
    assert!(m.logged("custom action ExeOk: its program exited with 0"));
}

#[test]
fn an_exe_fails_on_a_nonzero_exit_code_unless_continue() {
    let mut m = machine();
    session(&mut m, |s| {
        assert_eq!(actions::action(s, "ExeFail"), Err(Stop(ERROR_INSTALL_FAILURE)));
        assert_eq!(actions::action(s, "ExeFailContinue"), Ok(()));
        s.state.set("TOOL", "C:\\Tools\\tool.exe");
        s.state.set("EXITCODE", "259");
        // The DLL codes mean nothing special for an EXE (D932).
        assert_eq!(actions::action(s, "ExeProperty"), Err(Stop(ERROR_INSTALL_FAILURE)));
    });
    assert_eq!(m.processes[2].command, "\"C:\\Tools\\tool.exe\" exit 259");
    assert!(m.logged("custom action ExeFail: its program exited with 3"));
}

#[test]
fn what_cannot_start_fails_the_install_visibly() {
    let mut m = machine();
    session(&mut m, |s| {
        assert_eq!(actions::action(s, "ExeInScript"), Err(Stop(ERROR_INSTALL_FAILURE)));
        assert_eq!(actions::action(s, "DllAsync"), Err(Stop(ERROR_INSTALL_FAILURE)));
        assert_eq!(actions::action(s, "ExeNoRow"), Err(Stop(ERROR_INSTALL_FAILURE)));
        // TOOL is not set.
        assert_eq!(actions::action(s, "ExeProperty"), Err(Stop(ERROR_INSTALL_FAILURE)));
        assert_eq!(actions::action(s, "ExeNoDirectory"), Err(Stop(ERROR_INSTALL_FAILURE)));
    });
    assert!(m.processes.is_empty());
    assert!(m.logged("custom action ExeProperty: property TOOL is empty"));
    let mut m = machine();
    m.exe = false;
    session(&mut m, |s| assert_eq!(actions::action(s, "ExeOk"), Err(Stop(ERROR_INSTALL_FAILURE))));
    assert!(m.logged("custom action ExeOk: its program could not be started (error 2)"));
    assert!(!m.files.keys().any(|f| f.ends_with(".tmp")), "the temporary file is deleted");
}

#[test]
fn installed_and_directory_exes_run_after_costing() {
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
    assert_eq!(actions::action(&mut s, "ExeInstalled"), Ok(()));
    assert_eq!(actions::action(&mut s, "ExeDirectory"), Ok(()));
    let target = s.state.directory_path("TARGETDIR").unwrap();
    let target = core::str::from_utf8(&target).unwrap().to_string();
    drop(s);
    let [installed, directory] = &m.processes[..] else { panic!("{:?}", m.processes) };
    assert!(installed.command.starts_with("\"C:\\Program Files\\Minwine Fixture\\"), "{}", installed.command);
    // Without System64Folder, the installing process's directory.
    assert!(installed.command.ends_with("\" exit 0") && installed.directory.is_none());
    assert_eq!(directory.command, "\"C:\\Tools\\tool.exe\" go");
    assert_eq!(directory.directory.as_deref(), Some(target.as_str()));
}

#[test]
fn async_exes_are_waited_for_when_the_sequence_ends() {
    let mut m = machine();
    session(&mut m, |s| {
        // ExeAsync exits with 4 once the sequence ends: ignored (D933).
        assert_eq!(actions::run_sequence(s, "AsyncSequence"), Ok(()));
        assert_eq!(s.state.get("CALLS"), "Ok");
        assert!(s.pending.is_empty());
    });
    let [async_, no_wait] = &m.processes[..] else { panic!("{:?}", m.processes) };
    assert!(async_.waited && !async_.released);
    assert!(no_wait.released && !no_wait.waited);
    let after = m.log.iter().position(|l| l == "Action ended: DllOk. Return value 1.").unwrap();
    let exited = m.log.iter().position(|l| l == "custom action ExeAsync: its program exited with 4").unwrap();
    assert!(after < exited, "waited for at the end of the sequence");
    // 0xC0 leaves the temporary file: the program may still run from it.
    let left = no_wait.command.strip_prefix('"').unwrap().split('"').next().unwrap();
    assert!(m.file(left).is_some());
    let waited = async_.command.strip_prefix('"').unwrap().split('"').next().unwrap();
    assert!(m.file(waited).is_none());

    let mut m = machine();
    session(&mut m, |s| assert_eq!(actions::run_sequence(s, "AsyncOkSequence"), Ok(())));
    assert!(m.processes[0].waited);
}

// ---- in-script actions (D934) ---------------------------------------------

/// The `ran` lines the model DLL logged, in order.
fn ran(m: &Fake) -> StdVec<String> {
    m.log.iter().filter(|l| l.starts_with("ran ")).cloned().collect()
}

#[test]
fn deferred_actions_run_in_the_script_with_their_data() {
    let mut m = machine();
    session(&mut m, |s| {
        s.state.set("UserSID", "S-1-5-21-1");
        s.state.set("RbA", "rb");
        s.state.set("DefA", "one");
        s.state.set("CmA", "cm");
        s.state.set("DefB", "two");
        assert_eq!(actions::run_sequence(s, "ScriptSequence"), Ok(()));
    });
    // DllOk (immediate, after them in the sequence) runs first; DefA and
    // DefB in script order; CmA after the script; RbA never.
    assert!(m.logged("custom action DefA: scheduled (deferred)"));
    let ok = m.log.iter().position(|l| l == "custom action DllOk: Ok returned 0").unwrap();
    let def = m.log.iter().position(|l| l.starts_with("ran Rec Deferred")).unwrap();
    assert!(ok < def);
    assert_eq!(
        ran(&m),
        [
            "ran Rec Deferred 1033 [CustomActionData,ProductCode,UserSID] data=one bytes=true",
            "ran Rec Deferred 1033 [CustomActionData,ProductCode,UserSID] data=two bytes=true",
            // A commit action's session has no ProductCode, language 0 (D935).
            "ran Rec Commit 0 [CustomActionData,UserSID] data=cm bytes=true",
        ]
    );
    assert!(m.logged("custom action DefA: runs (deferred), CustomActionData one"));
    assert!(!m.files.keys().any(|f| f.ends_with(".tmp")), "the temporary files are deleted");
}

#[test]
fn custom_action_data_is_taken_when_the_action_is_scheduled() {
    let mut m = machine();
    session(&mut m, |s| {
        actions::action(s, "InstallInitialize").unwrap();
        s.state.set("DefA", "scheduled");
        actions::action(s, "DefA").unwrap();
        s.state.set("DefA", "changed");
        actions::action(s, "DefHidden").unwrap();
        actions::action(s, "InstallFinalize").unwrap();
    });
    let ran = ran(&m);
    assert!(ran[0].ends_with("data=scheduled bytes=true"), "{ran:?}");
    // HideTarget keeps the data out of the log.
    assert!(m.logged("custom action DefHidden: runs (deferred)"));
    assert!(!m.log.iter().any(|l| l.starts_with("custom action DefHidden: runs") && l.contains("CustomActionData")));
}

#[test]
fn a_failing_deferred_action_runs_the_rollback_actions_before_it() {
    let mut m = machine();
    session(&mut m, |s| {
        for a in ["RbA", "DefA", "CmA", "DefB", "DefFail", "RbLate"] {
            s.state.set(a, a);
        }
        assert_eq!(actions::run_sequence(s, "ScriptFailSequence"), Err(Stop(ERROR_INSTALL_FAILURE)));
    });
    let modes: StdVec<String> = ran(&m).iter().map(|l| l.split(' ').take(4).collect::<StdVec<_>>().join(" ")).collect();
    // RbLate comes after the failure, CmA needs a successful script.
    assert_eq!(
        modes,
        ["ran Rec Deferred 1033", "ran Rec Deferred 1033", "ran RecFail Deferred 1033", "ran Rec Rollback 1033",]
    );
    assert!(ran(&m)[3].contains("data=RbA"));
}

#[test]
fn continue_ignores_a_deferred_failure() {
    let mut m = machine();
    session(&mut m, |s| {
        actions::action(s, "InstallInitialize").unwrap();
        actions::action(s, "DefFailContinue").unwrap();
        assert_eq!(actions::action(s, "InstallFinalize"), Ok(()));
    });
    assert_eq!(ran(&m).len(), 1);
}

#[test]
fn a_failing_commit_action_starts_the_rollback() {
    let mut m = machine();
    session(&mut m, |s| {
        assert_eq!(actions::run_sequence(s, "CommitFailSequence"), Err(Stop(ERROR_INSTALL_FAILURE)));
    });
    let modes: StdVec<String> = ran(&m).iter().map(|l| l.split(' ').take(3).collect::<StdVec<_>>().join(" ")).collect();
    assert_eq!(modes, ["ran Rec Deferred", "ran RecFail Commit", "ran Rec Rollback", "ran Rec Rollback"]);
    assert!(m.logged("script: commit custom action CmFail failed; rolling back"));
}

#[test]
fn deferred_exes_take_their_command_line_when_scheduled() {
    let mut m = machine();
    session(&mut m, |s| {
        // TARGETDIR is placed by costing.
        for a in ["CostInitialize", "FileCost", "CostFinalize", "InstallInitialize"] {
            actions::action(s, a).unwrap();
        }
        s.state.set("TOOL", "C:\\Tools\\tool.exe");
        actions::action(s, "DefExe").unwrap();
        actions::action(s, "DefExeBinary").unwrap();
        s.state.set("TOOL", "C:\\Other\\other.exe");
        assert!(only_queued(s));
        assert_eq!(actions::action(s, "InstallFinalize"), Ok(()));
    });
    let [directory, binary] = &m.processes[..] else { panic!("{:?}", m.processes) };
    assert_eq!(directory.command, "\"C:\\Tools\\tool.exe\" go");
    assert!(directory.waited);
    assert!(binary.command.starts_with("\"C:\\Temp\\MSI") && binary.file_present && binary.waited);
    assert_eq!(binary.directory.as_deref(), Some("C:\\Windows\\System32\\"));
    let mut m = machine();
    session(&mut m, |s| {
        actions::action(s, "InstallInitialize").unwrap();
        actions::action(s, "DefExeFail").unwrap();
        assert_eq!(actions::action(s, "InstallFinalize"), Err(Stop(ERROR_INSTALL_FAILURE)));
    });
    assert!(m.logged("custom action DefExeFail: its program exited with 3"));
}

/// Nothing has started a process yet: in-script actions only queue.
fn only_queued(s: &mut Session<'_, System>) -> bool {
    s.script.as_ref().is_some_and(|ops| ops.len() == 2)
}

#[test]
fn in_script_actions_that_cannot_run_fail_visibly() {
    let mut m = machine();
    session(&mut m, |s| {
        // Outside InstallInitialize and InstallFinalize.
        assert_eq!(actions::action(s, "DefA"), Err(Stop(ERROR_INSTALL_FAILURE)));
        actions::action(s, "InstallInitialize").unwrap();
        // Async other than on a deferred EXE without Continue, a script
        // action, and rollback with commit.
        for a in ["RbAsync", "DefAsyncContinue", "DllAsyncDeferred", "DefScript", "DefBoth"] {
            assert_eq!(actions::action(s, a), Err(Stop(ERROR_INSTALL_FAILURE)), "{a}");
        }
    });
    assert!(m.logged("an action that writes ran outside InstallInitialize and InstallFinalize"));
    assert!(m.logged("custom action RbAsync: its in-script type is not implemented in minwine (D934)"));
    assert!(m.processes.is_empty() && ran(&m).is_empty());
}

#[test]
fn no_more_items_from_a_deferred_action_skips_the_rest_of_the_script() {
    let mut m = machine();
    session(&mut m, |s| {
        actions::action(s, "InstallInitialize").unwrap();
        s.state.set("DefA", "after");
        s.state.set("CmA", "cm");
        for a in ["DefSkip", "DefA", "CmA"] {
            actions::action(s, a).unwrap();
        }
        assert_eq!(actions::action(s, "InstallFinalize"), Ok(()));
    });
    // DefA is skipped; the script ends with success (run 49816191734, D935).
    let ran = ran(&m);
    assert!(!ran.iter().any(|l| l.contains("data=after")), "{ran:?}");
    assert!(m.logged("custom action DefSkip: Skip returned 259"));
    assert!(m.logged("script: a custom action skips the rest of the script"));
}

#[test]
fn an_async_deferred_exe_is_waited_for_when_the_script_ends() {
    let mut m = machine();
    session(&mut m, |s| {
        actions::action(s, "InstallInitialize").unwrap();
        s.state.set("DefA", "after");
        actions::action(s, "DefAsync").unwrap();
        actions::action(s, "DefA").unwrap();
        // Its exit code 6 is ignored (D933, D935).
        assert_eq!(actions::action(s, "InstallFinalize"), Ok(()));
    });
    let [p] = &m.processes[..] else { panic!("{:?}", m.processes) };
    assert!(p.waited && !p.released);
    let started =
        m.log.iter().position(|l| l.contains("DefAsync: started, waited for at the end of the script")).unwrap();
    let after = m.log.iter().position(|l| l.starts_with("ran Rec Deferred")).unwrap();
    let exited = m.log.iter().position(|l| l == "custom action DefAsync: its program exited with 6").unwrap();
    assert!(started < after && after < exited);
    assert!(!m.files.keys().any(|f| f.ends_with(".tmp")), "the temporary file is deleted");
}
