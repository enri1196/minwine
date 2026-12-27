//! The security descriptors of the manager and the services.

use nt_types::abi::SecurityDescriptor;
use rtl::{descriptor, scm};

use super::database::{self, Database};
use crate::descriptor::SdCopy;
use crate::error::{Win32, done};
use crate::handle::ScHandle;
use crate::objsec::{PARTS, Secured};
use crate::ptr::{self, GuestPtr};
use crate::store::Part;

/// The descriptor of a new service (native run 52144912557, D1421).
const SERVICE_SDDL: &str = "O:SYG:SYD:(A;;0x201fd;;;SY)(A;;0xf01ff;;;BA)(A;;0x2018d;;;IU)(A;;0x2018d;;;SU)";
/// The manager's (the same run). The last entry's is a capability of packaged
/// applications.
const MANAGER_SDDL: &str = "O:SYG:SYD:(A;;0x20014;;;S-1-5-32-578)(A;;0x1;;;AU)(A;;0x20015;;;IU)(A;;0x20015;;;SU)\
    (A;;0x20035;;;SY)(A;;0xf003f;;;BA)(A;;0x1;;;S-1-15-2-1)\
    (A;;0x1;;;S-1-15-3-1024-528118966-3876874398-709513571-1907873084-3598227634-3698730060-278077788-3990600205)";
const CONTROL_SECURITY: &str = "SYSTEM\\CurrentControlSet\\Control\\ServiceGroupOrder\\Security";

/// Run `f` with what holds an object's descriptor: a service's, by its name, or
/// the manager's. The service must be there still.
fn secured<T>(
    database: &Database,
    name: Option<&[u16]>,
    f: impl FnOnce(&Secured) -> Result<T, Win32>,
) -> Result<T, Win32> {
    let Some(name) = name else {
        return f(&Secured {
            key: &[Part::Text(CONTROL_SECURITY)],
            default: MANAGER_SDDL,
            mapping: &scm::MANAGER_MAPPING,
        });
    };
    drop(database.held(name, false)?);
    database::at(name, "\\Security", |key| f(&Secured { key, default: SERVICE_SDDL, mapping: &scm::SERVICE_MAPPING }))
}

fn query(
    h: ScHandle,
    info: u32,
    sd: GuestPtr<SecurityDescriptor>,
    size: u32,
    needed: GuestPtr<u32>,
) -> Result<(), Win32> {
    let name = h.object(descriptor::query_access(info & PARTS))?;
    if info & PARTS == 0 || info & descriptor::LABEL != 0 || needed.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let name = name.as_deref();
    let b = secured(&Database::lock()?, name, |s| s.query(info & PARTS))?;
    needed.write(b.len() as u32);
    if sd.is_null() || (size as usize) < b.len() {
        return Err(Win32::INSUFFICIENT_BUFFER);
    }
    ptr::write_bytes(sd.cast(), &b);
    Ok(())
}

/// `BOOL QueryServiceObjectSecurity(SC_HANDLE hService,
/// SECURITY_INFORMATION dwSecurityInformation, PSECURITY_DESCRIPTOR
/// lpSecurityDescriptor, DWORD cbBufSize, LPDWORD pcbBytesNeeded)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceObjectSecurity(
    h: ScHandle,
    info: u32,
    sd: GuestPtr<SecurityDescriptor>,
    size: u32,
    needed: GuestPtr<u32>,
) -> u32 {
    done(query(h, info, sd, size, needed))
}

fn set(h: ScHandle, info: u32, sd: GuestPtr<SecurityDescriptor>) -> Result<(), Win32> {
    let info = info & PARTS;
    let name = h.object(descriptor::set_access(info))?;
    if info == 0 || sd.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let given = SdCopy::read(sd);
    // A deleted service comes before a bad descriptor.
    let name = name.as_deref();
    secured(&Database::lock()?, name, |s| s.change(info, &given?))
}

/// `BOOL SetServiceObjectSecurity(SC_HANDLE hService, SECURITY_INFORMATION
/// dwSecurityInformation, PSECURITY_DESCRIPTOR lpSecurityDescriptor)`
/// (Learn): kept in the service's `Security` subkey. Nothing is checked
/// against it: every program is the prefix's administrator.
#[unsafe(no_mangle)]
pub extern "system" fn SetServiceObjectSecurity(h: ScHandle, info: u32, sd: GuestPtr<SecurityDescriptor>) -> u32 {
    done(set(h, info, sd))
}
