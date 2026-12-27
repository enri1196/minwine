//! `LookupPrivilegeValueA/W` (D798 item 5), `LookupPrivilegeNameA/W` and
//! `LookupPrivilegeDisplayNameA/W` (M11, D1281), over `rtl::privilege`'s table.
//! `lpSystemName` NULL, empty or this computer's name is the local system
//! (Learn); another computer is `RPC_S_SERVER_UNAVAILABLE` (inferred: minwine
//! reaches no other computer's LSA). An ANSI name is converted through the ANSI
//! code page.

use nt_types::abi::Luid;

use crate::error::{self, Win32, done};
use crate::ptr::{GuestPtr, GuestSlice, Pod};
use crate::store::{self, Text};

/// `ERROR_NO_SUCH_PRIVILEGE` for a longer name: it names no privilege.
const LONGEST: usize = 64;

fn on_this_computer(system: Text) -> Result<(), Win32> {
    if store::this_computer(system)? { Ok(()) } else { Err(error::RPC_S_SERVER_UNAVAILABLE) }
}

/// The LUID of the privilege `name`, `HighPart` 0. A name not in the SDK's list
/// is `ERROR_NO_SUCH_PRIVILEGE` (Learn: the function fails for a name it does
/// not find; the code is inferred). A NULL name or LUID is
/// `ERROR_INVALID_PARAMETER` (inferred).
fn value(system: Text, name: Text, luid: GuestPtr<Luid>) -> Result<(), Win32> {
    if name.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    on_this_computer(system)?;
    let name = name.copy(LONGEST, error::NO_SUCH_PRIVILEGE)?.ok_or(Win32::INVALID_PARAMETER)?;
    let low_part = rtl::privilege::lookup(name.iter().copied()).ok_or(error::NO_SUCH_PRIVILEGE)?;
    if luid.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    luid.write(Luid { low_part, high_part: 0 });
    Ok(())
}

/// `BOOL LookupPrivilegeValueW(LPCWSTR lpSystemName, LPCWSTR lpName, PLUID
/// lpLuid)`: the LUID the SDK gives the privilege, ASCII case ignored
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn LookupPrivilegeValueW(system: GuestPtr<u16>, name: GuestPtr<u16>, luid: GuestPtr<Luid>) -> u32 {
    done(value(system.into(), name.into(), luid))
}

/// `BOOL LookupPrivilegeValueA(LPCSTR lpSystemName, LPCSTR lpName, PLUID
/// lpLuid)`.
#[unsafe(no_mangle)]
pub extern "system" fn LookupPrivilegeValueA(system: GuestPtr<u8>, name: GuestPtr<u8>, luid: GuestPtr<Luid>) -> u32 {
    done(value(system.into(), name.into(), luid))
}

/// The program's buffer of `*size` characters.
struct Buffer<T> {
    out: GuestPtr<T>,
    size: GuestPtr<u32>,
}

impl<T: Pod + From<u8>> Buffer<T> {
    /// `text`, which is ASCII. Learn: a short buffer gets the size with the
    /// NUL, a success the length without it.
    fn put(self, text: &str) -> Result<(), Win32> {
        let len = text.len() as u32;
        if self.out.is_null() || self.size.read() <= len {
            self.size.write(len + 1);
            return Err(Win32::INSUFFICIENT_BUFFER);
        }
        let out = GuestSlice::new(self.out, text.len() + 1);
        text.bytes().chain([0]).enumerate().for_each(|(i, b)| out.set(i, b.into()));
        self.size.write(len);
        Ok(())
    }
}

/// A LUID that is no privilege's is `ERROR_NO_SUCH_PRIVILEGE`; a NULL LUID
/// or size is `ERROR_INVALID_PARAMETER` (inferred).
fn name<T: Pod + From<u8>>(system: Text, luid: GuestPtr<Luid>, buffer: Buffer<T>) -> Result<(), Win32> {
    if luid.is_null() || buffer.size.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    on_this_computer(system)?;
    let Luid { low_part, high_part } = luid.read();
    buffer.put(rtl::privilege::name(low_part, high_part).ok_or(error::NO_SUCH_PRIVILEGE)?)
}

#[unsafe(no_mangle)]
pub extern "system" fn LookupPrivilegeNameW(
    system: GuestPtr<u16>,
    luid: GuestPtr<Luid>,
    out: GuestPtr<u16>,
    size: GuestPtr<u32>,
) -> u32 {
    done(name(system.into(), luid, Buffer { out, size }))
}

#[unsafe(no_mangle)]
pub extern "system" fn LookupPrivilegeNameA(
    system: GuestPtr<u8>,
    luid: GuestPtr<Luid>,
    out: GuestPtr<u8>,
    size: GuestPtr<u32>,
) -> u32 {
    done(name(system.into(), luid, Buffer { out, size }))
}

/// The name in English, whatever the thread's language. Learn has no name
/// for a user right that is no privilege: `ERROR_NO_SUCH_PRIVILEGE`.
fn display<T: Pod + From<u8>>(
    system: Text,
    name: Text,
    buffer: Buffer<T>,
    language: GuestPtr<u32>,
) -> Result<(), Win32> {
    /// The display names' language, US English.
    const LANG_EN_US: u32 = 0x0409;
    if name.is_null() || buffer.size.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    on_this_computer(system)?;
    let name = name.copy(LONGEST, error::NO_SUCH_PRIVILEGE)?.ok_or(Win32::INVALID_PARAMETER)?;
    buffer.put(rtl::privilege::display(name.iter().copied()).ok_or(error::NO_SUCH_PRIVILEGE)?)?;
    if !language.is_null() {
        language.write(LANG_EN_US);
    }
    Ok(())
}

#[unsafe(no_mangle)]
pub extern "system" fn LookupPrivilegeDisplayNameW(
    system: GuestPtr<u16>,
    name: GuestPtr<u16>,
    out: GuestPtr<u16>,
    size: GuestPtr<u32>,
    language: GuestPtr<u32>,
) -> u32 {
    done(display(system.into(), name.into(), Buffer { out, size }, language))
}

#[unsafe(no_mangle)]
pub extern "system" fn LookupPrivilegeDisplayNameA(
    system: GuestPtr<u8>,
    name: GuestPtr<u8>,
    out: GuestPtr<u8>,
    size: GuestPtr<u32>,
    language: GuestPtr<u32>,
) -> u32 {
    done(display(system.into(), name.into(), Buffer { out, size }, language))
}
