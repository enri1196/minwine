//! File handlers: read, write, and the information classes (plan M3).
//!
//! Every file is synchronous, so each handle has a file pointer. Reads and
//! writes use positional I/O on the host fd with the broker's position, so
//! two handles to the same file keep independent pointers, as on Windows.

use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{FileExt, MetadataExt};

use nt_types::file::{FILE_USE_FILE_POINTER_POSITION, FILE_WRITE_TO_END_OF_FILE, access as acc, info_class};
use nt_types::layout::{file_position_information as fpi, file_standard_information as fsi};
use nt_types::{Handle, NtStatus};

use crate::{Access, Broker, Object, StdStream, known_file_class};

/// The outcome of a read that did not fail.
#[derive(Debug)]
pub(crate) enum ReadResult {
    Data(Vec<u8>),
    /// Nothing to read at the offset (`STATUS_END_OF_FILE`).
    EndOfFile,
}

fn io_status(e: &std::io::Error) -> NtStatus {
    match e.kind() {
        ErrorKind::BrokenPipe => NtStatus::PIPE_BROKEN,
        ErrorKind::StorageFull | ErrorKind::FileTooLarge | ErrorKind::QuotaExceeded => NtStatus::DISK_FULL,
        _ => NtStatus::UNSUCCESSFUL,
    }
}

/// Look up a handle for a file operation: pseudo-handles are processes or
/// threads, not files.
fn entry(b: &mut Broker, h: Handle) -> Result<&mut crate::handles::Entry, NtStatus> {
    if h.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    b.handles.get_mut(h)
}

/// The offset an explicit `ByteOffset` asks for, or `None` for the file
/// pointer.
fn explicit_offset(byte_offset: Option<i64>) -> Result<Option<u64>, NtStatus> {
    match byte_offset {
        None | Some(FILE_USE_FILE_POINTER_POSITION) => Ok(None),
        Some(o) if o >= 0 => Ok(Some(o as u64)),
        Some(_) => Err(NtStatus::INVALID_PARAMETER),
    }
}

pub(crate) fn read(b: &mut Broker, h: Handle, length: usize, byte_offset: Option<i64>) -> Result<ReadResult, NtStatus> {
    let e = entry(b, h)?;
    if !e.access.contains(Access::READ) {
        return Err(NtStatus::ACCESS_DENIED);
    }
    match &mut e.object {
        Object::StdStream(StdStream::Stdin) => {
            let mut buf = vec![0u8; length];
            let n = loop {
                match b.streams.stdin.read(&mut buf) {
                    Ok(n) => break n,
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(e) => return Err(io_status(&e)),
                }
            };
            buf.truncate(n);
            Ok(if n == 0 && length > 0 { ReadResult::EndOfFile } else { ReadResult::Data(buf) })
        }
        Object::StdStream(_) => Err(NtStatus::ACCESS_DENIED),
        Object::NullDevice => Ok(if length > 0 { ReadResult::EndOfFile } else { ReadResult::Data(Vec::new()) }),
        Object::File(f) => {
            if f.is_dir {
                return Err(NtStatus::INVALID_DEVICE_REQUEST);
            }
            let offset = explicit_offset(byte_offset)?.unwrap_or(f.position);
            if length == 0 {
                return Ok(ReadResult::Data(Vec::new()));
            }
            let mut buf = vec![0u8; length];
            let mut n = 0;
            while n < length {
                let at = offset.checked_add(n as u64).ok_or(NtStatus::INVALID_PARAMETER)?;
                match f.file.read_at(&mut buf[n..], at) {
                    Ok(0) => break,
                    Ok(k) => n += k,
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(e) => return Err(io_status(&e)),
                }
            }
            if n == 0 {
                return Ok(ReadResult::EndOfFile);
            }
            buf.truncate(n);
            f.position = offset + n as u64;
            Ok(ReadResult::Data(buf))
        }
    }
}

pub(crate) fn write(b: &mut Broker, h: Handle, data: &[u8], byte_offset: Option<i64>) -> Result<usize, NtStatus> {
    let e = entry(b, h)?;
    if !e.access.intersects(Access::WRITE) {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let append_only = e.access.0 & acc::FILE_WRITE_DATA == 0;
    let sink = match &mut e.object {
        Object::StdStream(StdStream::Stdout) => &mut b.streams.stdout,
        Object::StdStream(StdStream::Stderr) => &mut b.streams.stderr,
        Object::StdStream(StdStream::Stdin) => return Err(NtStatus::ACCESS_DENIED),
        Object::NullDevice => return Ok(data.len()),
        Object::File(f) => {
            if f.is_dir {
                return Err(NtStatus::INVALID_DEVICE_REQUEST);
            }
            let end = || f.file.metadata().map(|m| m.len()).map_err(|e| io_status(&e));
            let offset = match byte_offset {
                _ if append_only => end()?,
                Some(FILE_WRITE_TO_END_OF_FILE) => end()?,
                other => explicit_offset(other)?.unwrap_or(f.position),
            };
            let new_pos = offset.checked_add(data.len() as u64).filter(|&p| p <= i64::MAX as u64);
            let new_pos = new_pos.ok_or(NtStatus::INVALID_PARAMETER)?;
            f.file.write_all_at(data, offset).map_err(|e| io_status(&e))?;
            f.position = new_pos;
            return Ok(data.len());
        }
    };
    // Synchronous I/O only (plan §1); the byte offset is meaningless on a
    // stream and ignored, as Windows does for pipes and consoles.
    sink.write_all(data).and_then(|()| sink.flush()).map_err(|e| match e.kind() {
        ErrorKind::BrokenPipe => NtStatus::PIPE_BROKEN,
        _ => NtStatus::INTERNAL_ERROR,
    })?;
    Ok(data.len())
}

/// `FILE_STANDARD_INFORMATION` and `FILE_POSITION_INFORMATION`. Returns
/// the bytes to copy to the guest's buffer at `buffer`.
pub(crate) fn query_information(
    b: &mut Broker,
    h: Handle,
    class: u32,
    length: u32,
    buffer: u64,
) -> Result<Vec<u8>, NtStatus> {
    let size = match class {
        info_class::FILE_STANDARD_INFORMATION => fsi::SIZE,
        info_class::FILE_POSITION_INFORMATION => fpi::SIZE,
        c if known_file_class(c) => return Err(NtStatus::NOT_IMPLEMENTED),
        _ => return Err(NtStatus::INVALID_INFO_CLASS),
    };
    if (length as usize) < size {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if !buffer.is_multiple_of(8) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    let e = entry(b, h)?;
    let Object::File(f) = &e.object else {
        // Std streams and devices: not implemented yet (they need host
        // fds behind them, plan §4.4).
        return Err(NtStatus::NOT_IMPLEMENTED);
    };
    let mut out = vec![0u8; size];
    match class {
        info_class::FILE_STANDARD_INFORMATION => {
            let m = f.file.metadata().map_err(|e| io_status(&e))?;
            let (alloc, eof) = if f.is_dir { (0, 0) } else { (m.blocks() * 512, m.len()) };
            out[fsi::ALLOCATION_SIZE..fsi::ALLOCATION_SIZE + 8].copy_from_slice(&alloc.to_le_bytes());
            out[fsi::END_OF_FILE..fsi::END_OF_FILE + 8].copy_from_slice(&eof.to_le_bytes());
            let links = m.nlink().min(u32::MAX as u64) as u32;
            out[fsi::NUMBER_OF_LINKS..fsi::NUMBER_OF_LINKS + 4].copy_from_slice(&links.to_le_bytes());
            out[fsi::DIRECTORY] = f.is_dir as u8;
        }
        _ => out.copy_from_slice(&f.position.to_le_bytes()),
    }
    Ok(out)
}

/// `FilePositionInformation` only.
pub(crate) fn set_information(b: &mut Broker, h: Handle, class: u32, data: &[u8]) -> Result<(), NtStatus> {
    match class {
        info_class::FILE_POSITION_INFORMATION => {}
        c if known_file_class(c) => return Err(NtStatus::NOT_IMPLEMENTED),
        _ => return Err(NtStatus::INVALID_INFO_CLASS),
    }
    let Some(pos) = data.get(..fpi::SIZE) else { return Err(NtStatus::INFO_LENGTH_MISMATCH) };
    let pos = i64::from_le_bytes(pos.try_into().expect("8 bytes"));
    let e = entry(b, h)?;
    let Object::File(f) = &mut e.object else { return Err(NtStatus::NOT_IMPLEMENTED) };
    if pos < 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    f.position = pos as u64;
    Ok(())
}
