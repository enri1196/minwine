//! In-script custom actions (installer slice 4c, D934): deferred, rollback
//! and commit actions. When its sequence row is reached, an in-script action
//! is resolved (its program, command line, directory and `CustomActionData`)
//! and queued in the install script. The script runs a deferred one in its
//! place, keeps a rollback one for the rollback and a commit one for after
//! the last operation. Each runs with a deferred session that holds only
//! `CustomActionData`, `ProductCode` and `UserSID` (Learn, "Obtaining
//! Context Information for Deferred Execution Custom Actions").

use super::{log, push_number, write_binary};
use crate::actions::{Done, fail, queue};
use crate::script::{Op, Program, ProgramFile, Scheduled, When};
use crate::session::{Deferred, Session, State};
use crate::{
    Alloc, ERROR_FUNCTION_NOT_CALLED, ERROR_INSTALL_FAILURE, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, Machine, Package,
    Text, as_str, text,
};

/// The options an in-script action may carry (D934): Continue (0x40),
/// Rollback (0x100), Commit (0x200), InScript (0x400), NoImpersonate
/// (0x800), 64BitScript (0x1000), HideTarget (0x2000) and TSAware (0x4000).
/// Async (0x80) is taken on a deferred EXE action without Continue only
/// (D935); elsewhere it fails visibly.
const OPTIONS: i32 = 0x40 | 0x100 | 0x200 | 0x400 | 0x800 | 0x1000 | 0x2000 | 0x4000;
const ROLLBACK: i32 = 0x100;
const COMMIT: i32 = 0x200;
const HIDE_TARGET: i32 = 0x2000;

/// Queue in-script custom action `name` of type `ty` in the script.
pub(crate) fn schedule<A: Alloc>(s: &mut Session<'_, A>, name: &str, ty: i32, source: &str, target: &str) -> Done {
    let a = s.state.a.clone();
    let base = ty & 0x3F;
    if !matches!(base, 1 | 2 | 17 | 18 | 34 | 50)
        || ty & !(0x3F | OPTIONS | super::CA_ASYNC) != 0
        || ty & (ROLLBACK | COMMIT) == ROLLBACK | COMMIT
    {
        s.log(&["custom action ", name, ": its in-script type is not implemented in minwine (D934)"]);
        return Err(fail());
    }
    let when = match ty & (ROLLBACK | COMMIT) {
        ROLLBACK => When::Rollback,
        COMMIT => When::Commit,
        _ => When::Deferred,
    };
    // An asynchronous deferred EXE ran and was waited for before the
    // install returned (run 49816191734, D935). Learn forbids it for
    // rollback actions; the rest was not observed.
    let asynchronous = ty & super::CA_ASYNC != 0;
    if asynchronous && (!matches!(base, 2 | 18 | 34 | 50) || when != When::Deferred || ty & super::CA_CONTINUE != 0) {
        s.log(&["custom action ", name, ": its in-script type is not implemented in minwine (D934)"]);
        return Err(fail());
    }
    let binary = |s: &mut Session<'_, A>| -> Result<ProgramFile<A>, crate::actions::Stop> {
        let folder = s.state.get("TempFolder");
        if folder.is_empty() {
            s.log(&["custom action ", name, ": TempFolder is not set"]);
            return Err(fail());
        }
        Ok(ProgramFile::Binary { row: text(&a, source), folder: text(&a, folder) })
    };
    let program = match base {
        1 => Program::Dll { file: binary(s)?, entry: text(&a, target) },
        17 => {
            Program::Dll { file: ProgramFile::Path(super::installed_file(s, name, source)?), entry: text(&a, target) }
        }
        34 => {
            let Some(directory) = s.state.directory_path(source) else {
                s.log(&["custom action ", name, ": directory ", source, " is not known"]);
                return Err(fail());
            };
            Program::Exe { program: None, arguments: s.state.format(target), directory: Some(directory) }
        }
        _ => {
            let file = match base {
                2 => binary(s)?,
                18 => ProgramFile::Path(super::installed_file(s, name, source)?),
                _ => {
                    let value = s.state.get(source);
                    if value.is_empty() {
                        s.log(&["custom action ", name, ": property ", source, " is empty"]);
                        return Err(fail());
                    }
                    ProgramFile::Path(text(&a, value))
                }
            };
            // System32, as for immediate EXE actions (D933).
            let system = s.state.get("System64Folder");
            let directory = (!system.is_empty()).then(|| text(&a, system));
            Program::Exe { program: Some(file), arguments: s.state.format(target), directory }
        }
    };
    let action = Scheduled {
        name: text(&a, name),
        when,
        program,
        // The value when the row is reached (Learn, CustomActionData).
        data: text(&a, s.state.get(name)),
        product_code: text(&a, s.state.get("ProductCode")),
        user_sid: text(&a, s.state.get("UserSID")),
        language: s.state.get("ProductLanguage").parse::<u16>().unwrap_or(0),
        ignore: ty & super::CA_CONTINUE != 0,
        hide: ty & HIDE_TARGET != 0,
        asynchronous,
    };
    queue(s, Op::Action(action))?;
    s.log(&["custom action ", name, ": scheduled (", kind(when), ")"]);
    Ok(())
}

fn kind(when: When) -> &'static str {
    match when {
        When::Deferred => "deferred",
        When::Rollback => "rollback",
        When::Commit => "commit",
    }
}

/// Where `file` is when the action runs: its path, and whether it is a
/// temporary file to delete after.
fn place<A: Alloc>(
    a: &A,
    machine: &mut dyn Machine<A>,
    package: &mut dyn Package<A>,
    name: &str,
    file: &ProgramFile<A>,
) -> Result<(Text<A>, bool), ()> {
    match file {
        ProgramFile::Binary { row, folder } => {
            write_binary(a, machine, package, name, as_str(row), as_str(folder)).map(|p| (p, true))
        }
        ProgramFile::Path(p) => Ok((p.clone(), false)),
    }
}

/// How an in-script action ended.
#[derive(Debug)]
pub(crate) enum Ran<A: Alloc> {
    Done,
    /// A deferred action returned `ERROR_NO_MORE_ITEMS`: the rest of the
    /// script is skipped and the install succeeds (run 49816191734, D935).
    SkipRest,
    /// An asynchronous EXE action's process, waited for when the script
    /// ends (D935), with a type 2 action's temporary file.
    Started {
        process: u64,
        temporary: Option<Text<A>>,
    },
}

/// Run in-script action `action` from the script. `Err` with a Windows
/// error when it failed and its return is not ignored.
pub(crate) fn run<A: Alloc>(
    a: &A,
    machine: &mut dyn Machine<A>,
    package: &mut dyn Package<A>,
    action: &Scheduled<A>,
) -> Result<Ran<A>, u32> {
    let name = as_str(&action.name);
    if action.hide {
        log(a, machine, &["custom action ", name, ": runs (", kind(action.when), ")"]);
    } else {
        let data = as_str(&action.data);
        log(a, machine, &["custom action ", name, ": runs (", kind(action.when), "), CustomActionData ", data]);
    }
    let mut number = text(a, "");
    let failed = |ignore: bool| if ignore { Ok(Ran::Done) } else { Err(ERROR_INSTALL_FAILURE) };
    match &action.program {
        Program::Dll { file, entry } => {
            let Ok((path, temporary)) = place(a, machine, package, name, file) else { return failed(action.ignore) };
            let mut state = session(a, action);
            let result = machine.run_dll(as_str(&path), as_str(entry), &mut state);
            if temporary {
                let _ = machine.delete_file(as_str(&path));
            }
            match result {
                Ok(code) => {
                    push_number(&mut number, code);
                    log(a, machine, &["custom action ", name, ": ", as_str(entry), " returned ", as_str(&number)]);
                    match code {
                        ERROR_SUCCESS | ERROR_FUNCTION_NOT_CALLED => Ok(Ran::Done),
                        ERROR_NO_MORE_ITEMS if action.ignore || action.when != When::Deferred => Ok(Ran::Done),
                        ERROR_NO_MORE_ITEMS => Ok(Ran::SkipRest),
                        _ => failed(action.ignore),
                    }
                }
                Err(e) => {
                    push_number(&mut number, e);
                    log(
                        a,
                        machine,
                        &[
                            "custom action ",
                            name,
                            ": ",
                            as_str(entry),
                            " could not be called (error ",
                            as_str(&number),
                            ")",
                        ],
                    );
                    failed(action.ignore)
                }
            }
        }
        Program::Exe { program, arguments, directory } => {
            let (command, temporary) = match program {
                None => (arguments.clone(), None),
                Some(file) => {
                    let Ok((path, temporary)) = place(a, machine, package, name, file) else {
                        return failed(action.ignore);
                    };
                    let mut command = text(a, "\"");
                    command.extend_from_slice(&path);
                    command.push(b'"');
                    if !arguments.is_empty() {
                        command.push(b' ');
                        command.extend_from_slice(arguments);
                    }
                    (command, temporary.then_some(path))
                }
            };
            let started = machine.start_process(as_str(&command), directory.as_ref().map(as_str));
            if action.asynchronous
                && let Ok(process) = started
            {
                log(a, machine, &["custom action ", name, ": started, waited for at the end of the script"]);
                return Ok(Ran::Started { process, temporary });
            }
            let result = started.and_then(|process| machine.wait_process(process));
            if let Some(path) = &temporary {
                let _ = machine.delete_file(as_str(path));
            }
            match result {
                Ok(code) => {
                    push_number(&mut number, code);
                    log(a, machine, &["custom action ", name, ": its program exited with ", as_str(&number)]);
                    if code == ERROR_SUCCESS { Ok(Ran::Done) } else { failed(action.ignore) }
                }
                Err(e) => {
                    push_number(&mut number, e);
                    log(
                        a,
                        machine,
                        &["custom action ", name, ": its program could not be run (error ", as_str(&number), ")"],
                    );
                    failed(action.ignore)
                }
            }
        }
    }
}

/// The deferred session's state: only `CustomActionData`, `ProductCode`
/// and `UserSID` (D934). A commit action's session has no `ProductCode`
/// and language 0 (run 49816191734, D935).
fn session<A: Alloc>(a: &A, action: &Scheduled<A>) -> State<A> {
    let mut state = State::new(a.clone());
    let commit = action.when == When::Commit;
    state.set("CustomActionData", as_str(&action.data));
    if !commit {
        state.set("ProductCode", as_str(&action.product_code));
    }
    state.set("UserSID", as_str(&action.user_sid));
    let language = if commit { 0 } else { action.language };
    state.deferred = Some(Deferred { when: action.when, language });
    state
}
