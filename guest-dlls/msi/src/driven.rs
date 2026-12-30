//! The sessions a program opens itself (D1198): `MsiOpenPackage`, and the
//! actions it runs there one by one, as 2005-2010 setup programs do to show
//! the features and their cost before they install.
//!
//! The session is a [`Session`] that keeps its state between the calls and
//! closes with its handle. A DLL custom action's session does not run
//! actions: its install does.

use msi_install::driven::Run;

use crate::handle::MsiHandle;
use crate::host;
use crate::install::{self, as_str};
use crate::object::{OBJECTS, Object, Session, SessionState, hand_out};
use crate::ptr::GuestPtr;
use crate::text::{self, Char, text_in};
use crate::{
    ERROR_CALL_NOT_IMPLEMENTED, ERROR_FUNCTION_FAILED, ERROR_INVALID_HANDLE, ERROR_INVALID_PARAMETER,
    ERROR_NOT_ENOUGH_MEMORY, code,
};

fn open<C: Char>(path: GuestPtr<C>, out: GuestPtr<MsiHandle>) -> Result<(), u32> {
    let path = text_in(path)?;
    if out.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    if path.first() == Some(&u16::from(b'#')) {
        guest_common::log::log(&[b"msi: MsiOpenPackage of a database handle is not implemented (D1198)"]);
        return Err(ERROR_CALL_NOT_IMPLEMENTED);
    }
    let (package, path, state) = install::open_session(&path)?;
    hand_out(
        Object::Session(Session { package: Some(package), state: SessionState::Here(Some(state)), opened: Some(path) }),
        out,
    )
}

/// `UINT MsiOpenPackageW(LPCWSTR szPackagePath, MSIHANDLE *hProduct)`: a
/// session over the package, in which no action has run (Learn). The form
/// `#<database handle>` is not implemented.
pub extern "system" fn MsiOpenPackageW(path: GuestPtr<u16>, out: GuestPtr<MsiHandle>) -> u32 {
    code(open(path, out))
}

/// `MsiOpenPackageA`: [`MsiOpenPackageW`] with an ANSI path.
pub extern "system" fn MsiOpenPackageA(path: GuestPtr<u8>, out: GuestPtr<MsiHandle>) -> u32 {
    code(open(path, out))
}

fn open_product<C: Char>(product: GuestPtr<C>, out: GuestPtr<MsiHandle>) -> Result<(), u32> {
    if out.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let path = install::cached_package(product)?;
    let (package, path, state) = install::open_session(&path)?;
    hand_out(
        Object::Session(Session { package: Some(package), state: SessionState::Here(Some(state)), opened: Some(path) }),
        out,
    )
}

/// `UINT MsiOpenProductW(LPCWSTR szProduct, MSIHANDLE *hProduct)`: a session
/// over the package that an installed product keeps, as [`MsiOpenPackageW`]
/// opens one; `ERROR_UNKNOWN_PRODUCT` for a product that is not installed
/// (Learn; D1633).
pub extern "system" fn MsiOpenProductW(product: GuestPtr<u16>, out: GuestPtr<MsiHandle>) -> u32 {
    code(open_product(product, out))
}

/// `MsiOpenProductA`: [`MsiOpenProductW`] with an ANSI product.
pub extern "system" fn MsiOpenProductA(product: GuestPtr<u8>, out: GuestPtr<MsiHandle>) -> u32 {
    code(open_product(product, out))
}

/// Run action or sequence table `name` in session `h`.
fn run<C: Char>(h: MsiHandle, name: GuestPtr<C>, what: for<'a> fn(&'a str) -> Run<'a>) -> Result<(), u32> {
    let name = text::utf8_of(&text_in(name)?).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    if name.is_empty() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let taken = {
        let mut objects = OBJECTS.lock();
        let session = objects.session(h)?;
        match (&session.opened, &mut session.state) {
            (Some(path), SessionState::Here(state)) => {
                let path = host::bytes_of(path)?;
                let package = session.package.clone().ok_or(ERROR_FUNCTION_FAILED)?;
                // None while another call runs an action in it.
                Some((package, path, state.take().ok_or(ERROR_INVALID_HANDLE)?))
            }
            // A custom action's.
            _ => None,
        }
    };
    let Some((package, path, state)) = taken else {
        guest_common::log::log(&[b"msi: a custom action's session runs no action (D1198): ", &name]);
        return Err(ERROR_CALL_NOT_IMPLEMENTED);
    };
    let (state, result) = install::in_session(package, &path, state, what(as_str(&name)));
    // The session is still there: it does not close while its state is out.
    if let Ok(session) = OBJECTS.lock().session(h) {
        session.state = SessionState::Here(Some(state));
    }
    result
}

/// `UINT MsiDoActionW(MSIHANDLE hInstall, LPCWSTR szAction)`: run a standard
/// action, a custom action, or `INSTALL`, the whole execute sequence (Learn).
/// `ERROR_FUNCTION_NOT_CALLED` for an action the package lacks. An install
/// script is not kept from one call to the next (D1198).
pub extern "system" fn MsiDoActionW(h: MsiHandle, action: GuestPtr<u16>) -> u32 {
    code(run(h, action, |n| Run::Action(n)))
}

/// `MsiDoActionA`: [`MsiDoActionW`] with an ANSI name.
pub extern "system" fn MsiDoActionA(h: MsiHandle, action: GuestPtr<u8>) -> u32 {
    code(run(h, action, |n| Run::Action(n)))
}

/// `UINT MsiSequenceW(MSIHANDLE hInstall, LPCWSTR szTable, INT
/// iSequenceMode)`: run a sequence table (Learn). The mode is not used, as
/// Learn has only 0.
pub extern "system" fn MsiSequenceW(h: MsiHandle, table: GuestPtr<u16>, _mode: i32) -> u32 {
    code(run(h, table, |n| Run::Sequence(n)))
}

/// `MsiSequenceA`: [`MsiSequenceW`] with an ANSI name.
pub extern "system" fn MsiSequenceA(h: MsiHandle, table: GuestPtr<u8>, _mode: i32) -> u32 {
    code(run(h, table, |n| Run::Sequence(n)))
}
