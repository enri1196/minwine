//! msi.dll's package reads (M11, installer slice 3, D887): the NT side of
//! `MinwineMsi` (`nt_types::msi`). The operations, the package ids, the
//! paging and the cabinet cache are `msi_package::service`'s; this module
//! checks the file handles the guest passes, reads their files and writes
//! the answer to guest memory.
//!
//! A package or external cabinet is read through an NT file handle the
//! guest opened, so the guest's own open (its path, its share mode, its
//! access) decides what can be read. The handle needs `FILE_READ_DATA`;
//! a directory is `STATUS_FILE_IS_A_DIRECTORY`; any other handle gets the
//! status `NtReadFile` gives it.

use std::os::unix::fs::FileExt;

use guest_mem::GuestPtr;
use msi_package::service::Refused;
use nt_abi::{NtReply, Output};
use nt_types::Handle;
use nt_types::status::NtStatus;

use crate::NtLayer;
use crate::handles::Access;

/// The whole file behind the guest's handle `h`.
fn read_file(b: &mut NtLayer, h: u64) -> Result<Vec<u8>, NtStatus> {
    // The handle is checked as `NtReadFile` checks it: a pseudo-handle is
    // the wrong type, a stream or a device has no file to read.
    let (f, access) = crate::files::file_of(b, Handle(h))?;
    if !access.contains(Access::READ) {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let meta = f.file.metadata().map_err(|_| NtStatus::UNSUCCESSFUL)?;
    if meta.is_dir() {
        return Err(NtStatus::FILE_IS_A_DIRECTORY);
    }
    let len = usize::try_from(meta.len()).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(len).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
    bytes.resize(len, 0);
    f.file.read_exact_at(&mut bytes, 0).map_err(|_| NtStatus::UNSUCCESSFUL)?;
    Ok(bytes)
}

/// One `MinwineMsi` call, under the NT-layer lock.
pub(crate) fn request(
    b: &mut NtLayer,
    package: u64,
    operation: u32,
    input: &[u8],
    output: GuestPtr<u8>,
    output_length: u32,
    return_length: Option<GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    // The service is taken out for the call, so its file reads can borrow
    // the layer's handles.
    let mut service = std::mem::take(&mut b.msi);
    let result = service.call(package, operation, input, output_length as usize, &mut |h| read_file(b, h));
    b.msi = service;
    match result {
        Ok(reply) => {
            let mut outputs = vec![Output::new(output.addr(), reply.bytes)];
            if let Some(p) = return_length {
                outputs.push(Output::u32(p, reply.return_length));
            }
            Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
        }
        Err(Refused { status, needed }) => match (needed, return_length) {
            (Some(n), Some(p)) => Ok(NtReply::Out { status, outputs: vec![Output::u32(p, n)] }),
            _ => Err(status),
        },
    }
}
