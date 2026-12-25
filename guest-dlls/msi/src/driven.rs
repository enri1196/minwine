//! The sessions a program opens itself (D1198): `MsiOpenPackage`, and the
//! actions it runs there one by one, as 2005-2010 setup programs do to show
//! the features and their cost before they install.
//!
//! The session is an [`Object::Session`] that keeps its state between the
//! calls and closes with its handle. A DLL custom action's session does not
//! run actions: its install does.

use msi_install::driven::Run;
use nt_types::Ptr;

use guest_common::ptr::GuestPtr;

use crate::install::{self, as_str};
use crate::text::{self, Wide};
use crate::{
    ERROR_CALL_NOT_IMPLEMENTED, ERROR_INVALID_HANDLE, ERROR_INVALID_PARAMETER, ERROR_NOT_ENOUGH_MEMORY, ERROR_SUCCESS,
    Object, hand_out, with,
};

fn open(path: Option<Wide>, out: u64) -> u32 {
    let (Some(path), true) = (path, out != 0) else { return ERROR_INVALID_PARAMETER };
    if path.first() == Some(&u16::from(b'#')) {
        guest_common::log::log(&[b"msi: MsiOpenPackage of a database handle is not implemented (D1198)"]);
        return ERROR_CALL_NOT_IMPLEMENTED;
    }
    let (package, path, state) = match install::open_session(&path) {
        Ok(s) => s,
        Err(e) => return e,
    };
    let e = hand_out(
        Object::Session { package, state: Some(state), link: None, opened: Some(path) },
        GuestPtr::<u32>::new(out),
    );
    if e != ERROR_SUCCESS {
        crate::release(Some(package));
    }
    e
}

/// `UINT MsiOpenPackageW(LPCWSTR szPackagePath, MSIHANDLE *hProduct)`: a
/// session over the package, in which no action has run (Learn). The form
/// `#<database handle>` is not implemented.
pub extern "system" fn MsiOpenPackageW(path: Ptr, out: Ptr) -> u32 {
    open(text::wide_in(nt_types::wide(path)), nt_types::wide(out))
}

/// `MsiOpenPackageA`: [`MsiOpenPackageW`] with an ANSI path.
pub extern "system" fn MsiOpenPackageA(path: Ptr, out: Ptr) -> u32 {
    open(text::ansi_in(nt_types::wide(path)), nt_types::wide(out))
}

/// Run action or sequence table `name` in session `h`.
fn run(h: u32, name: Option<Wide>, what: for<'a> fn(&'a str) -> Run<'a>) -> u32 {
    let Some(name) = name else { return ERROR_INVALID_PARAMETER };
    let Some(name) = text::utf8_of(&name) else { return ERROR_NOT_ENOUGH_MEMORY };
    if name.is_empty() {
        return ERROR_INVALID_PARAMETER;
    }
    let found = with(h, |o| match o {
        Object::Session { package, state, opened: Some(path), .. } => {
            let mut copy = crate::host::bytes();
            if copy.try_reserve_exact(path.len()).is_err() {
                return Err(ERROR_NOT_ENOUGH_MEMORY);
            }
            copy.extend_from_slice(path);
            // None while another call runs an action in it.
            state.take().map(|s| (*package, copy, s)).ok_or(ERROR_INVALID_HANDLE)
        }
        // A custom action's.
        Object::Session { .. } => Err(ERROR_CALL_NOT_IMPLEMENTED),
        _ => Err(ERROR_INVALID_HANDLE),
    });
    let (package, path, state) = match found.unwrap_or(Err(ERROR_INVALID_HANDLE)) {
        Ok(found) => found,
        Err(e) => {
            if e == ERROR_CALL_NOT_IMPLEMENTED {
                guest_common::log::log(&[b"msi: a custom action's session runs no action (D1198): ", &name]);
            }
            return e;
        }
    };
    let (state, result) = install::in_session(package, &path, state, what(as_str(&name)));
    with(h, |o| {
        if let Object::Session { state: slot, opened: Some(_), .. } = o {
            *slot = Some(state);
        }
    });
    result
}

/// `UINT MsiDoActionW(MSIHANDLE hInstall, LPCWSTR szAction)`: run a standard
/// action, a custom action, or `INSTALL`, the whole execute sequence (Learn).
/// `ERROR_FUNCTION_NOT_CALLED` for an action the package lacks. An install
/// script is not kept from one call to the next (D1198).
pub extern "system" fn MsiDoActionW(h: u32, action: Ptr) -> u32 {
    run(h, text::wide_in(nt_types::wide(action)), |n| Run::Action(n))
}

/// `MsiDoActionA`: [`MsiDoActionW`] with an ANSI name.
pub extern "system" fn MsiDoActionA(h: u32, action: Ptr) -> u32 {
    run(h, text::ansi_in(nt_types::wide(action)), |n| Run::Action(n))
}

/// `UINT MsiSequenceW(MSIHANDLE hInstall, LPCWSTR szTable, INT
/// iSequenceMode)`: run a sequence table (Learn). The mode is not used, as
/// Learn has only 0.
pub extern "system" fn MsiSequenceW(h: u32, table: Ptr, _mode: i32) -> u32 {
    run(h, text::wide_in(nt_types::wide(table)), |n| Run::Sequence(n))
}

/// `MsiSequenceA`: [`MsiSequenceW`] with an ANSI name.
pub extern "system" fn MsiSequenceA(h: u32, table: Ptr, _mode: i32) -> u32 {
    run(h, text::ansi_in(nt_types::wide(table)), |n| Run::Sequence(n))
}
