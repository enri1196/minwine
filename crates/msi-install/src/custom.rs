//! DLL custom actions: types 1 (a DLL in the Binary table) and 17 (a DLL
//! the install put in place), run in the installing process (installer
//! slice 4a, D896). The machine loads the DLL and calls its entry point
//! with a session handle over the install's properties; this module finds
//! the DLL, places a Binary row's bytes in a temporary file, and maps the
//! entry's return as Microsoft documents for custom actions.

use core::sync::atomic::{AtomicU32, Ordering};

use crate::actions::{Done, Stop, fail};
use crate::session::Session;
use crate::{
    Alloc, ERROR_FUNCTION_NOT_CALLED, ERROR_INSTALL_USEREXIT, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, Text, as_str, text,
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
    let path = if temporary {
        let mut stream = text(&a, "Binary.");
        stream.extend_from_slice(source.as_bytes());
        let mut bytes = text(&a, "");
        if s.package.stream(as_str(&stream), &mut bytes).is_err() {
            s.log(&["custom action ", name, ": the Binary table has no row ", source]);
            return Err(fail());
        }
        let folder = s.state.get("TempFolder");
        if folder.is_empty() {
            s.log(&["custom action ", name, ": TempFolder is not set"]);
            return Err(fail());
        }
        let mut path = text(&a, folder);
        if !folder.ends_with('\\') {
            path.push(b'\\');
        }
        path.extend_from_slice(b"MSI");
        push_number(&mut path, NEXT.fetch_add(1, Ordering::Relaxed));
        path.extend_from_slice(b".tmp");
        if s.machine.write_file(as_str(&path), &bytes).is_err() {
            s.log(&["custom action ", name, ": its DLL could not be written to ", as_str(&path)]);
            return Err(fail());
        }
        path
    } else {
        let mut template = text(&a, "[#");
        template.extend_from_slice(source.as_bytes());
        template.push(b']');
        let path = s.state.format(as_str(&template));
        if path.is_empty() {
            s.log(&["custom action ", name, ": file ", source, " is not installed"]);
            return Err(fail());
        }
        path
    };
    let result = s.machine.run_dll(as_str(&path), target, &mut s.state);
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

#[cfg(test)]
mod tests;
