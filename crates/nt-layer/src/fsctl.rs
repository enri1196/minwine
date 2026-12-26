//! `NtFsControlFile` on a file that is not a pipe end (M9 Task 17, D302):
//! the sparse flag, zeroed and allocated ranges in 64 KiB units, symlink
//! reparse points (D833) and mount points (D1304), the compression query, and minwine's
//! private range copy, question whether a name is the file's own (D1282) and
//! list of a file's names (D1304).
//!
//! Each request is checked under the NT-layer lock and runs on the blocking
//! executor without it (D95, D255): its one terminal completion publishes
//! the output (as a read's data), the `IO_STATUS_BLOCK`, the event, the APC
//! or the port packet. The requests complete before the call returns, also
//! on an asynchronous file object, as Windows' do (D302, r1 and r2).

use std::os::fd::AsFd;

use guest_mem::to_bytes;
use nt_abi::NtRequest;
use nt_types::abi::{DuplicateExtentsData, FileAllocatedRangeBuffer, FileZeroDataInformation, Plain};
use nt_types::file::{access as acc, fsctl};
use nt_types::{Handle, NtStatus};

use crate::files::{Prepared, io_status};
use crate::handles::{Access, FileObject, Object};
use crate::vfs::NtPath;
use crate::{CallCtx, NtLayer, pending};

const UNIT: u64 = fsctl::SPARSE_UNIT;

/// Does `NtFsControlFile` on `h` belong here: a file that is not a pipe
/// end?
pub(crate) fn serves(b: &NtLayer, h: Handle) -> bool {
    !h.is_pseudo() && b.handles.get(h).is_ok_and(|e| matches!(&e.object, Object::File(f) if f.pipe.is_none()))
}

/// Check the request under the lock and hand it to the blocking executor.
pub(crate) fn prepare(b: &mut NtLayer, ctx: &CallCtx, req: NtRequest) -> Result<Prepared, NtStatus> {
    let NtRequest::FsControlFile { file, notify, io_status, code, mut input, output, output_length } = req else {
        unreachable!("only NtFsControlFile")
    };
    let e = b.handles.get(file)?;
    let (object, access) = (e.object.clone(), e.access);
    let Object::File(f) = &object else { unreachable!("serves() admitted a file") };
    let f = f.clone();
    // Symlink reparse points (D833): done or built under the lock.
    if matches!(code, fsctl::SET_REPARSE_POINT | fsctl::GET_REPARSE_POINT | fsctl::DELETE_REPARSE_POINT) {
        input = crate::reparse::control(b, &f, access, code, &input, output_length)?;
    }
    if code == fsctl::MINWINE_OWN_NAME {
        let dir = <[u8; 8]>::try_from(input.as_slice()).map_err(|_| NtStatus::INVALID_PARAMETER)?;
        let (dir, _) = crate::files::file_of(b, Handle(u64::from_le_bytes(dir)))?;
        input = u32::from(own_name(b, &f, &dir)?).to_le_bytes().to_vec();
    }
    if code == fsctl::MINWINE_LINK_NAMES {
        input = crate::links::place(&b.vfs, &f)?;
    }
    let source = check(b, &f, access, code, &input, output_length)?;
    let event = crate::files::event_of(b, notify)?;
    let mode = crate::files::mode_of(&object);
    let (apc, port) = crate::files::apc_and_port(&object, notify, mode)?;
    let id = b.pending.prepare(pending::Prepare {
        initiator: *ctx,
        file: object.clone(),
        access,
        mode,
        operation: pending::Operation::Control { code, input, length: output_length as usize, source },
        io_status: io_status.addr(),
        buffer: output.addr(),
        event,
        apc,
        port,
        cancellable: false,
    })?;
    let job = b.submit_request(id);
    Ok(Prepared::Block(crate::files::job_op(b, object, access, job)))
}

/// Does `f` itself, not a link to it, stand in the open directory `dir`
/// under the last part of its name? Neither a device nor a console is asked.
fn own_name(b: &NtLayer, f: &FileObject, dir: &FileObject) -> Result<bool, NtStatus> {
    use std::os::unix::fs::MetadataExt;
    let path = f.nt_path();
    if !matches!(&path, NtPath::File { .. }) {
        return Err(NtStatus::INVALID_DEVICE_REQUEST);
    }
    if !dir.is_dir || !matches!(dir.nt_path(), NtPath::File { .. }) {
        return Err(NtStatus::NOT_A_DIRECTORY);
    }
    let m = f.file.metadata().map_err(|e| io_status(&e))?;
    b.vfs.names_the_file(&dir.file, &path, (m.dev(), m.ino()))
}

/// Everything a control code can refuse before it runs (D302): the file
/// kind, the access, the input, the output's size; the source of a copy.
fn check(
    b: &mut NtLayer,
    f: &FileObject,
    access: Access,
    code: u32,
    input: &[u8],
    output_length: u32,
) -> Result<Option<pending::SourceFile>, NtStatus> {
    let has = |rights: u32| access.0 & rights != 0;
    match code {
        fsctl::SET_SPARSE => {
            if f.is_dir {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            if !has(acc::FILE_WRITE_DATA | acc::FILE_WRITE_ATTRIBUTES) {
                return Err(NtStatus::ACCESS_DENIED);
            }
        }
        fsctl::SET_ZERO_DATA => {
            if f.is_dir {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            if !has(acc::FILE_WRITE_DATA) {
                return Err(NtStatus::ACCESS_DENIED);
            }
            let Some(z) = FileZeroDataInformation::read_from(input) else {
                return Err(NtStatus::INVALID_PARAMETER);
            };
            let (from, beyond) = (z.file_offset, z.beyond_final_zero);
            if from < 0 || beyond < from {
                return Err(NtStatus::INVALID_PARAMETER);
            }
        }
        fsctl::QUERY_ALLOCATED_RANGES => {
            if f.is_dir {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            if !has(acc::FILE_READ_DATA) {
                return Err(NtStatus::ACCESS_DENIED);
            }
            let Some(r) = FileAllocatedRangeBuffer::read_from(input) else {
                return Err(NtStatus::INVALID_PARAMETER);
            };
            let (off, len) = (r.file_offset, r.length);
            if off < 0 || len < 0 || off.checked_add(len).is_none() {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            if (output_length as usize) < FileAllocatedRangeBuffer::SIZE {
                return Err(NtStatus::BUFFER_TOO_SMALL);
            }
        }
        // Checked by `reparse::control` (D833).
        fsctl::GET_REPARSE_POINT | fsctl::SET_REPARSE_POINT | fsctl::DELETE_REPARSE_POINT => {}
        // Checked by `links::place` (D1304).
        fsctl::MINWINE_LINK_NAMES => {}
        fsctl::GET_COMPRESSION => {
            if output_length < 2 {
                return Err(NtStatus::BUFFER_TOO_SMALL);
            }
        }
        fsctl::MINWINE_OWN_NAME => {
            if output_length < 4 {
                return Err(NtStatus::BUFFER_TOO_SMALL);
            }
        }
        fsctl::MINWINE_COPY_RANGE => {
            if f.is_dir {
                return Err(NtStatus::INVALID_DEVICE_REQUEST);
            }
            let Some(d) = DuplicateExtentsData::read_from(input) else {
                return Err(NtStatus::INVALID_PARAMETER);
            };
            let (h, from, to, len) = (d.file_handle, d.source_file_offset, d.target_file_offset, d.byte_count);
            if from < 0 || to < 0 || len < 0 || len as u64 > fsctl::MAX_COPY_RANGE {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            if !has(acc::FILE_WRITE_DATA) {
                return Err(NtStatus::ACCESS_DENIED);
            }
            let (src, granted) = crate::files::file_of(b, Handle(h))?;
            if src.is_dir || src.pipe.is_some() {
                return Err(NtStatus::INVALID_DEVICE_REQUEST);
            }
            if !granted.contains(Access::READ) {
                return Err(NtStatus::ACCESS_DENIED);
            }
            return Ok(Some(pending::SourceFile(src)));
        }
        _ => return Err(NtStatus::INVALID_DEVICE_REQUEST),
    }
    Ok(None)
}

/// Run a checked request without the NT-layer lock: its outcome and its
/// output.
pub(crate) fn execute(
    f: &FileObject,
    code: u32,
    input: &[u8],
    length: usize,
    source: Option<&pending::SourceFile>,
) -> (pending::IoResult, Vec<u8>) {
    let r = match code {
        // No input, or a first byte that is not 0, sets the flag (D302).
        fsctl::SET_SPARSE => {
            set_sparse(f, input.first().is_none_or(|&b| b != 0)).map(|()| (NtStatus::SUCCESS, 0, vec![]))
        }
        // `check` admitted the input: at least the struct's bytes.
        fsctl::SET_ZERO_DATA => {
            let z = FileZeroDataInformation::read_from(input).expect("checked");
            zero_data(f, z.file_offset as u64, z.beyond_final_zero as u64).map(|()| (NtStatus::SUCCESS, 0, vec![]))
        }
        fsctl::QUERY_ALLOCATED_RANGES => {
            let r = FileAllocatedRangeBuffer::read_from(input).expect("checked");
            allocated_ranges(f, r.file_offset as u64, r.length as u64, length)
        }
        // COMPRESSION_FORMAT_NONE.
        fsctl::GET_COMPRESSION => Ok((NtStatus::SUCCESS, 2, vec![0, 0])),
        // Done under the lock (D833).
        fsctl::SET_REPARSE_POINT | fsctl::DELETE_REPARSE_POINT => Ok((NtStatus::SUCCESS, 0, vec![])),
        // What was built under the lock, cut to the output.
        fsctl::GET_REPARSE_POINT | fsctl::MINWINE_OWN_NAME => Ok(cut(input, length)),
        fsctl::MINWINE_LINK_NAMES => crate::links::names(f, input).map(|names| cut(&names, length)),
        fsctl::MINWINE_COPY_RANGE => match source {
            Some(src) => {
                let d = DuplicateExtentsData::read_from(input).expect("checked");
                let (from, to, len) = (d.source_file_offset as u64, d.target_file_offset as u64, d.byte_count as usize);
                sys::fs::copy_range(&src.0.file, from, &f.file, to, len)
                    .map(|n| (NtStatus::SUCCESS, n as u64, vec![]))
                    .map_err(|e| io_status(&e))
            }
            None => Err(NtStatus::INVALID_PARAMETER),
        },
        _ => Err(NtStatus::INVALID_DEVICE_REQUEST),
    };
    match r {
        Ok((status, information, data)) => (Ok((status, information)), data),
        Err(s) => (Err(s), Vec::new()),
    }
}

/// `data` as an output of `length` bytes: `STATUS_BUFFER_OVERFLOW` when it does
/// not all fit.
fn cut(data: &[u8], length: usize) -> (NtStatus, u64, Vec<u8>) {
    let n = data.len().min(length);
    let status = if n < data.len() { NtStatus::BUFFER_OVERFLOW } else { NtStatus::SUCCESS };
    (status, n as u64, data[..n].to_vec())
}

/// The status of an xattr call: a filesystem without user xattrs is one
/// without sparse support (D302).
fn xattr_status(e: &std::io::Error) -> NtStatus {
    const ENOTSUP: i32 = 95;
    match e.raw_os_error() {
        Some(ENOTSUP) => NtStatus::INVALID_DEVICE_REQUEST,
        _ => io_status(e),
    }
}

/// Set the flag, or clear it and allocate the holes (r1, r2).
fn set_sparse(f: &FileObject, on: bool) -> Result<(), NtStatus> {
    let fd = f.file.as_fd();
    if on {
        return sys::fs::set_sparse(fd, true).map_err(|e| xattr_status(&e));
    }
    if !sys::fs::is_sparse(fd) {
        return Ok(());
    }
    let len = f.file.metadata().map_err(|e| io_status(&e))?.len();
    sys::fs::fill_holes(&f.file, 0, len).map_err(|e| io_status(&e))?;
    sys::fs::set_sparse(fd, false).map_err(|e| xattr_status(&e))
}

/// Zero `[from, beyond)`, cut at the end of file. A sparse file frees each
/// whole unit inside and writes zeros elsewhere; an ordinary file gets
/// zeros written and keeps its blocks as data (r2), which no `fallocate`
/// mode gives on every host filesystem.
fn zero_data(f: &FileObject, from: u64, beyond: u64) -> Result<(), NtStatus> {
    let st = |e: std::io::Error| io_status(&e);
    let eof = f.file.metadata().map_err(st)?.len();
    let to = beyond.min(eof);
    if from >= to {
        return Ok(());
    }
    if !sys::fs::is_sparse(f.file.as_fd()) {
        return sys::fs::write_zeros(&f.file, from, to - from).map_err(st);
    }
    let (inner_from, inner_to) = (from.next_multiple_of(UNIT), to / UNIT * UNIT);
    if inner_from >= inner_to {
        return sys::fs::write_zeros(&f.file, from, to - from).map_err(st);
    }
    // A filesystem without punch-hole support gets zeros (D302's
    // differences).
    if sys::fs::punch_hole(&f.file, inner_from, inner_to - inner_from).is_err() {
        sys::fs::write_zeros(&f.file, inner_from, inner_to - inner_from).map_err(st)?;
    }
    sys::fs::write_zeros(&f.file, from, inner_from - from).map_err(st)?;
    sys::fs::write_zeros(&f.file, inner_to, to - inner_to).map_err(st)
}

/// The allocated ranges of `[off, off + len)`, cut at the end of file: the
/// whole range for an ordinary file; for a sparse one the host's data
/// extents widened to whole units, merged, then cut (r1, r2). As many as
/// fit in `length` bytes, `STATUS_BUFFER_OVERFLOW` if not all do.
fn allocated_ranges(f: &FileObject, off: u64, len: u64, length: usize) -> Result<(NtStatus, u64, Vec<u8>), NtStatus> {
    let eof = f.file.metadata().map_err(|e| io_status(&e))?.len();
    let end = (off + len).min(eof);
    if off >= end {
        return Ok((NtStatus::SUCCESS, 0, Vec::new()));
    }
    let ranges = if sys::fs::is_sparse(f.file.as_fd()) {
        let extents = sys::fs::data_extents(&f.file, off / UNIT * UNIT, end.next_multiple_of(UNIT).min(eof))
            .map_err(|e| io_status(&e))?;
        units(&extents, off, end)
    } else {
        vec![(off, end)]
    };
    let fit = length / FileAllocatedRangeBuffer::SIZE;
    let mut data = Vec::with_capacity(ranges.len().min(fit) * FileAllocatedRangeBuffer::SIZE);
    for &(s, e) in ranges.iter().take(fit) {
        data.extend_from_slice(&to_bytes(&FileAllocatedRangeBuffer { file_offset: s as i64, length: (e - s) as i64 }));
    }
    let status = if ranges.len() > fit { NtStatus::BUFFER_OVERFLOW } else { NtStatus::SUCCESS };
    Ok((status, data.len() as u64, data))
}

/// Extents widened to whole units, merged, and cut to `[off, end)`.
pub(crate) fn units(extents: &[(u64, u64)], off: u64, end: u64) -> Vec<(u64, u64)> {
    let mut out: Vec<(u64, u64)> = Vec::new();
    for &(s, e) in extents {
        let (s, e) = (s / UNIT * UNIT, e.next_multiple_of(UNIT));
        match out.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => out.push((s, e)),
        }
    }
    out.into_iter().map(|(s, e)| (s.max(off), e.min(end))).filter(|(s, e)| s < e).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extents_widen_to_units_merge_and_cut() {
        const U: u64 = UNIT;
        assert_eq!(units(&[], 0, 10 * U), vec![]);
        // A 4-byte write into a hole is its whole unit (r2: [589824, 655360)).
        assert_eq!(units(&[(586 * 1024, 590 * 1024)], 0, 1 << 20), vec![(589_824, 655_360)]);
        // Two extents in one unit, and neighbours, merge.
        assert_eq!(units(&[(0, 100), (200, 300), (U, U + 1)], 0, 10 * U), vec![(0, 2 * U)]);
        assert_eq!(units(&[(0, U), (3 * U, 4 * U)], 0, 10 * U), vec![(0, U), (3 * U, 4 * U)]);
        // Cut to the query and the end of file (r2: [16 MiB, 16 MiB + 3)).
        assert_eq!(units(&[(16 << 20, (16 << 20) + 3)], 0, (16 << 20) + 3), vec![(16 << 20, (16 << 20) + 3)]);
        assert_eq!(units(&[(0, 10 * U)], 1000, 4000), vec![(1000, 4000)]);
        assert_eq!(units(&[(0, U), (4 * U, 5 * U)], 2 * U, 3 * U), vec![], "a query inside a hole");
    }
}
