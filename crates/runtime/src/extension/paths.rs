//! File names for a host extension (D1043): an absolute DOS name to the host
//! path it names, and back, over the NT layer's namespace.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use gateway::InProcessGateway;
use nt_layer::{NtPath, Vfs};
use nt_types::NtStatus;
use rtl::path::PathType;

/// The names an extension converts. Each call does its own host work and
/// returns: no lock is held when it is back.
pub trait PathMap {
    /// The host path the DOS name `dos` names. `dos` is absolute (the guest
    /// applied its own current directory): any other name is
    /// `STATUS_OBJECT_PATH_SYNTAX_BAD`, a drive with nothing behind it or a
    /// UNC name `STATUS_OBJECT_PATH_NOT_FOUND`, a device
    /// `STATUS_OBJECT_TYPE_MISMATCH`. Existing components are found without
    /// regard to case and come back as the host spells them; the others stay
    /// as given, so a file that is not there yet has a path too.
    fn host_path(&self, dos: &[u16]) -> Result<Vec<u8>, NtStatus>;

    /// The DOS name of the absolute host path `host`, with its links
    /// resolved: the form the process's own module names have. There is no
    /// separator at the end, but for a drive's root.
    fn dos_path(&self, host: &[u8]) -> Result<Vec<u16>, NtStatus>;
}

/// [`PathMap`] over the process's namespace. The NT-layer lock is held only
/// to take a reference to it.
pub(crate) struct VfsPaths<'a>(Option<&'a InProcessGateway>);

impl<'a> VfsPaths<'a> {
    /// `None` without an in-process gateway (unit tests): every conversion
    /// is `STATUS_NOT_SUPPORTED`.
    pub(crate) const fn new(gateway: Option<&'a InProcessGateway>) -> Self {
        VfsPaths(gateway)
    }

    fn vfs(&self) -> Result<Arc<Vfs>, NtStatus> {
        Ok(self.0.ok_or(NtStatus::NOT_SUPPORTED)?.with_nt_layer(|nt| nt.vfs()))
    }
}

impl PathMap for VfsPaths<'_> {
    fn host_path(&self, dos: &[u16]) -> Result<Vec<u8>, NtStatus> {
        use nt_layer::vfs::utf16_name;
        if !matches!(
            rtl::path::path_type(dos),
            PathType::DriveAbsolute | PathType::UncAbsolute | PathType::LocalDevice | PathType::RootLocalDevice
        ) {
            return Err(NtStatus::OBJECT_PATH_SYNTAX_BAD);
        }
        let mut nt = vec![0; rtl::path::scratch_len(dos, &[])];
        let (len, _) = rtl::path::nt_path(dos, &[], &mut nt).map_err(|_| NtStatus::NAME_TOO_LONG)?;
        let name = utf16_name(&nt[..len])?;
        let layer = self.0.ok_or(NtStatus::NOT_SUPPORTED)?;
        match layer.with_nt_layer(|nt| nt.normalize_name(&name))? {
            file @ NtPath::File { .. } => self.vfs()?.host_path(&file),
            _ => Err(NtStatus::OBJECT_TYPE_MISMATCH),
        }
    }

    fn dos_path(&self, host: &[u8]) -> Result<Vec<u16>, NtStatus> {
        if !host.starts_with(b"/") {
            return Err(NtStatus::OBJECT_PATH_SYNTAX_BAD);
        }
        let real = resolved(Path::new(OsStr::from_bytes(host))).into_os_string().into_vec();
        Ok(self.vfs()?.dos_path(&real).encode_utf16().collect())
    }
}

/// `path` (absolute) with its links resolved, as far as it exists; the rest
/// is kept, less its `.` and `..`.
fn resolved(path: &Path) -> PathBuf {
    let mut rest: Vec<OsString> = Vec::new();
    let mut at = path.components();
    loop {
        if let Ok(mut real) = at.as_path().canonicalize() {
            for c in rest.iter().rev() {
                if c == ".." {
                    real.pop();
                } else {
                    real.push(c);
                }
            }
            return real;
        }
        match at.next_back() {
            Some(c @ (Component::Normal(_) | Component::ParentDir)) => rest.push(c.as_os_str().to_owned()),
            Some(_) => {}
            // The root always resolves; an unreadable one leaves the name.
            None => return path.to_owned(),
        }
    }
}
