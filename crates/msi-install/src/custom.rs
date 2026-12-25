//! DLL and EXE custom actions. DLL actions, types 1 (a DLL in the Binary
//! table) and 17 (a DLL the install put in place), run in the installing
//! process (installer slice 4a, D930): the machine loads the DLL and calls
//! its entry point with a session handle over the install's properties.
//! EXE actions, types 2, 18, 34 and 50, run as child processes (slice 4b,
//! D932). This module finds the program, places a Binary row's bytes in a
//! temporary file, builds the command line and maps the return as
//! Microsoft documents for custom actions.

use core::sync::atomic::{AtomicU32, Ordering};

use crate::actions::{Done, Stop, fail};
use crate::session::{Pending, Session};
use crate::{
    Alloc, ERROR_FUNCTION_NOT_CALLED, ERROR_INSTALL_USEREXIT, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, Machine, Package,
    Text, as_str, text,
};

/// The next temporary file's number, `MSI<n>.tmp`.
static NEXT: AtomicU32 = AtomicU32::new(1);

fn push_number<A: Alloc>(out: &mut Text<A>, mut n: u32) {
    let mut digits = [0u8; 10];
    let mut i = digits.len();
    loop {
        i -= 1;
        digits[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    out.extend_from_slice(&digits[i..]);
}

/// `msidbCustomActionTypeContinue` and `msidbCustomActionTypeAsync`.
pub(crate) const CA_CONTINUE: i32 = 0x40;
pub(crate) const CA_ASYNC: i32 = 0x80;

/// Binary row `source`'s bytes, written to a new `MSI<n>.tmp` in
/// `TempFolder`: that file's path.
fn binary_file<A: Alloc>(s: &mut Session<'_, A>, name: &str, source: &str) -> Result<Text<A>, Stop> {
    let a = s.state.a.clone();
    let folder = text(&a, s.state.get("TempFolder"));
    if folder.is_empty() {
        s.log(&["custom action ", name, ": TempFolder is not set"]);
        return Err(fail());
    }
    write_binary(&a, s.machine, s.package, name, source, as_str(&folder)).map_err(|()| fail())
}

/// Binary row `row`'s bytes, written to a new `MSI<n>.tmp` in `folder`:
/// that file's path. The failure is logged.
fn write_binary<A: Alloc>(
    a: &A,
    machine: &mut dyn Machine<A>,
    package: &mut dyn Package<A>,
    name: &str,
    row: &str,
    folder: &str,
) -> Result<Text<A>, ()> {
    let mut stream = text(a, "Binary.");
    stream.extend_from_slice(row.as_bytes());
    let mut bytes = text(a, "");
    if package.stream(as_str(&stream), &mut bytes).is_err() {
        log(a, machine, &["custom action ", name, ": the Binary table has no row ", row]);
        return Err(());
    }
    let mut path = text(a, folder);
    if !folder.ends_with('\\') {
        path.push(b'\\');
    }
    path.extend_from_slice(b"MSI");
    push_number(&mut path, NEXT.fetch_add(1, Ordering::Relaxed));
    path.extend_from_slice(b".tmp");
    if machine.write_file(as_str(&path), &bytes).is_err() {
        log(a, machine, &["custom action ", name, ": its program could not be written to ", as_str(&path)]);
        return Err(());
    }
    Ok(path)
}

/// One log line, as `parts` joined, without a session.
fn log<A: Alloc>(a: &A, machine: &mut dyn Machine<A>, parts: &[&str]) {
    let mut line = text(a, "");
    for p in parts {
        line.extend_from_slice(p.as_bytes());
    }
    machine.log(as_str(&line));
}

/// The path of installed file `source` (`[#source]`).
fn installed_file<A: Alloc>(s: &mut Session<'_, A>, name: &str, source: &str) -> Result<Text<A>, Stop> {
    let mut template = text(&s.state.a, "[#");
    template.extend_from_slice(source.as_bytes());
    template.push(b']');
    let path = s.state.format(as_str(&template));
    if path.is_empty() {
        s.log(&["custom action ", name, ": file ", source, " is not installed"]);
        return Err(fail());
    }
    Ok(path)
}

/// Run DLL custom action `name` of base type `base` (1 or 17): `source` is
/// its Binary row or File key, `target` the entry point's name. `ignore`:
/// the Continue option (0x40), which ignores the entry's return.
pub(crate) fn dll<A: Alloc>(
    s: &mut Session<'_, A>,
    name: &str,
    base: i32,
    source: &str,
    target: &str,
    ignore: bool,
) -> Done {
    let a = s.state.a.clone();
    let temporary = base == 1;
    let path = if temporary { binary_file(s, name, source)? } else { installed_file(s, name, source)? };
    let result = s.machine.run_dll(as_str(&path), target, &mut s.state);
    s.state.after_custom_action();
    if temporary {
        let _ = s.machine.delete_file(as_str(&path));
    }
    let code = match result {
        Ok(code) => code,
        Err(e) => {
            let mut why = text(&a, "");
            push_number(&mut why, e);
            s.log(&["custom action ", name, ": ", target, " could not be called (error ", as_str(&why), ")"]);
            return Err(fail());
        }
    };
    let mut returned = text(&a, "");
    push_number(&mut returned, code);
    s.log(&["custom action ", name, ": ", target, " returned ", as_str(&returned)]);
    if ignore {
        return Ok(());
    }
    match code {
        ERROR_SUCCESS | ERROR_FUNCTION_NOT_CALLED => Ok(()),
        ERROR_NO_MORE_ITEMS | ERROR_INSTALL_USEREXIT => Err(Stop(code)),
        _ => Err(fail()),
    }
}

/// Run EXE custom action `name` of base type `base` (2, 18, 34 or 50,
/// D932) with type bits `options` (Continue, Async).
pub(crate) fn exe<A: Alloc>(
    s: &mut Session<'_, A>,
    name: &str,
    base: i32,
    source: &str,
    target: &str,
    options: i32,
) -> Done {
    let a = s.state.a.clone();
    let arguments = s.state.format(target);
    let mut temporary = None;
    let mut directory = None;
    let command = if base == 34 {
        match s.state.directory_path(source) {
            Some(path) => directory = Some(path),
            None => {
                s.log(&["custom action ", name, ": directory ", source, " is not known"]);
                return Err(fail());
            }
        }
        arguments
    } else {
        let program = match base {
            2 => {
                let path = binary_file(s, name, source)?;
                temporary = Some(path.clone());
                path
            }
            18 => installed_file(s, name, source)?,
            _ => {
                let value = s.state.get(source);
                if value.is_empty() {
                    s.log(&["custom action ", name, ": property ", source, " is empty"]);
                    return Err(fail());
                }
                text(&a, value)
            }
        };
        let mut command = text(&a, "\"");
        command.extend_from_slice(&program);
        command.push(b'"');
        if !arguments.is_empty() {
            command.push(b' ');
            command.extend_from_slice(&arguments);
        }
        command
    };
    if directory.is_none() {
        // Windows runs them in System32, the installer service's current
        // directory (D933, run 49789757277).
        let system = s.state.get("System64Folder");
        if !system.is_empty() {
            directory = Some(text(&a, system));
        }
    }
    let ignore = options & CA_CONTINUE != 0;
    let process = match s.machine.start_process(as_str(&command), directory.as_ref().map(as_str)) {
        Ok(process) => process,
        Err(e) => {
            if let Some(path) = &temporary {
                let _ = s.machine.delete_file(as_str(path));
            }
            let mut why = text(&a, "");
            push_number(&mut why, e);
            s.log(&["custom action ", name, ": its program could not be started (error ", as_str(&why), ")"]);
            return Err(fail());
        }
    };
    if options & CA_ASYNC != 0 {
        if ignore {
            // 0xC0: never waited for; a type 2 file stays, the program may
            // still run from it (D932).
            s.machine.release_process(process);
            s.log(&["custom action ", name, ": started, not waited for"]);
        } else {
            s.pending.push(Pending { action: text(&a, name), process, temporary });
            s.log(&["custom action ", name, ": started, waited for at the end of the sequence"]);
        }
        return Ok(());
    }
    let result = s.machine.wait_process(process);
    exited(s, name, result, temporary, ignore)
}

/// An EXE action's process has ended with `result`: delete its temporary
/// file and map its exit code (D932).
fn exited<A: Alloc>(
    s: &mut Session<'_, A>,
    name: &str,
    result: Result<u32, u32>,
    temporary: Option<Text<A>>,
    ignore: bool,
) -> Done {
    if let Some(path) = &temporary {
        let _ = s.machine.delete_file(as_str(path));
    }
    let mut number = text(&s.state.a, "");
    match result {
        Ok(code) => {
            push_number(&mut number, code);
            s.log(&["custom action ", name, ": its program exited with ", as_str(&number)]);
            if ignore || code == ERROR_SUCCESS { Ok(()) } else { Err(fail()) }
        }
        Err(e) => {
            push_number(&mut number, e);
            s.log(&["custom action ", name, ": its program could not be waited for (error ", as_str(&number), ")"]);
            if ignore { Ok(()) } else { Err(fail()) }
        }
    }
}

/// Wait for the asynchronous EXE actions the sequence started (D932).
/// Their exit codes are logged and ignored, as Windows does (D933).
pub(crate) fn wait_pending<A: Alloc>(s: &mut Session<'_, A>) {
    let a = s.state.a.clone();
    let pending = core::mem::replace(&mut s.pending, alloc::vec::Vec::new_in(a));
    for p in pending {
        let r = s.machine.wait_process(p.process);
        let _ = exited(s, as_str(&p.action), r, p.temporary, true);
    }
}

pub(crate) mod in_script;

#[cfg(test)]
mod tests;
