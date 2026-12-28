//! The file copy of `CopyFileExW`, `CopyFile2` and `MoveFileWithProgressW`
//! (M9 Task 17, D302): 1 MiB chunks, each copied on the host by
//! `FSCTL_MINWINE_COPY_RANGE` (a read/write loop where that is refused),
//! with the progress routine or the `CopyFile2` messages between chunks on
//! the calling thread, the cancel flag read after each, and the cleanup
//! Windows does (native runs r1 and r2).

use guest_common::field;
use guest_common::ptr::Arg64;
use nt_types::abi::{
    Copyfile2ChunkFinished, Copyfile2ChunkStarted, Copyfile2Message, Copyfile2StreamFinished, Copyfile2StreamStarted,
    DuplicateExtentsData, IoStatusBlock,
};
use nt_types::file::{access as acc, attribute, disposition, fsctl, info_class as ic, options as opt, share};
use nt_types::{NtStatus, SPtr, narrow, wide};

use crate::answer::*;
use crate::handle::{FileHandle, Handle};
use crate::nt::{self, Basic, IoContext, NtPath, OBJ_CASE_INSENSITIVE, Param, Standard, imports as ntdll};
use crate::owned::File;
use crate::ptr::{FnPtr, GuestPtr, Pod, start_of_mut};
use crate::text::{Bytes, Char, zeroed};
use crate::touch;

/// The chunk Windows copies (r1: one call per 1 MiB).
const CHUNK: u32 = 1 << 20;

/// `COPY_FILE_*` flags Windows documents; any other bit is
/// `ERROR_INVALID_PARAMETER` (r1).
const VALID_FLAGS: u32 = 0x0000_0001 // FAIL_IF_EXISTS
    | 0x0000_0002 // RESTARTABLE
    | 0x0000_0004 // OPEN_SOURCE_FOR_WRITE
    | 0x0000_0008 // ALLOW_DECRYPTED_DESTINATION
    | 0x0000_0080 // DIRECTORY
    | 0x0000_0800 // COPY_SYMLINK
    | 0x0000_1000 // NO_BUFFERING
    | 0x0000_2000 // REQUEST_SECURITY_PRIVILEGES
    | 0x0000_4000 // RESUME_FROM_PAUSE
    | 0x0000_8000 // SKIP_ALTERNATE_STREAMS
    | 0x0004_0000 // NO_OFFLOAD
    | 0x0020_0000 // OPEN_AND_COPY_REPARSE_POINT
    | 0x0040_0000 // IGNORE_EDP_BLOCK
    | 0x0080_0000 // IGNORE_SOURCE_ENCRYPTION
    | 0x0200_0000 // DONT_REQUEST_DEST_WRITE_DAC
    | 0x0400_0000 // DISABLE_PRE_ALLOCATION
    | 0x0800_0000 // ENABLE_LOW_FREE_SPACE_MODE
    | 0x1000_0000 // REQUEST_COMPRESSED_TRAFFIC
    | 0x2000_0000; // ENABLE_SPARSE_COPY
pub const COPY_FILE_FAIL_IF_EXISTS: u32 = 1;

/// `FILE_ATTRIBUTE_NOT_CONTENT_INDEXED`.
const NOT_CONTENT_INDEXED: u32 = 0x2000;

/// `dwCallbackReason`.
const CALLBACK_CHUNK_FINISHED: u32 = 0;
const CALLBACK_STREAM_SWITCH: u32 = 1;
/// `PROGRESS_*`.
const PROGRESS_CANCEL: u32 = 1;
const PROGRESS_STOP: u32 = 2;
const PROGRESS_QUIET: u32 = 3;

/// `COPYFILE2_MESSAGE_TYPE`.
const C2_CHUNK_STARTED: u32 = 1;
const C2_CHUNK_FINISHED: u32 = 2;
const C2_STREAM_STARTED: u32 = 3;
const C2_STREAM_FINISHED: u32 = 4;

/// `LPPROGRESS_ROUTINE`: the file's and the stream's size and bytes copied, the
/// stream's number, the reason, the two files and the program's own.
pub type Progress = extern "system" fn(Arg64, Arg64, Arg64, Arg64, u32, u32, FileHandle, FileHandle, Param) -> u32;

/// `PCOPYFILE2_PROGRESS_ROUTINE`.
pub type Progress2 = extern "system" fn(GuestPtr<Copyfile2Message>, Param) -> u32;

/// Who hears about the copy.
#[derive(Clone, Copy)]
pub enum Reporter {
    None,
    /// `CopyFileEx`'s routine and its `lpData`.
    Ex {
        routine: FnPtr<Progress>,
        data: Param,
    },
    /// `CopyFile2`'s routine and its context.
    Two {
        routine: FnPtr<Progress2>,
        context: Param,
    },
}

/// What the routine asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Next {
    Go,
    /// Fail with `ERROR_REQUEST_ABORTED` and delete the destination.
    Cancel,
    /// Fail with `ERROR_REQUEST_ABORTED` and leave the destination
    /// (`PROGRESS_STOP` at the first call, r1).
    Stop,
}

struct Copy {
    reporter: Reporter,
    /// `pbCancel`: another thread sets it while the copy runs.
    cancel: GuestPtr<u32>,
    source: FileHandle,
    destination: FileHandle,
    size: u64,
    message: Copyfile2Message,
}

/// A file's handle in a structure that the program reads.
fn field_of(file: FileHandle) -> SPtr {
    narrow(file.wide())
}

impl Copy {
    /// `CopyFileEx`'s routine with `reason` after `done` bytes.
    fn call_ex(&mut self, reason: u32, done: u64, first: bool) -> Next {
        let Reporter::Ex { routine, data } = self.reporter else { return Next::Go };
        let Some(routine) = routine.get() else { return Next::Go };
        let (size, done) = (Arg64(self.size), Arg64(done));
        match routine.call((size, done, size, done, 1, reason, self.source, self.destination, data)) {
            PROGRESS_CANCEL => Next::Cancel,
            PROGRESS_STOP if first => Next::Stop,
            PROGRESS_STOP => Next::Cancel,
            PROGRESS_QUIET => {
                self.reporter = Reporter::None;
                Next::Go
            }
            // PROGRESS_CONTINUE, and any other value (r1).
            _ => Next::Go,
        }
    }

    /// One `CopyFile2` message of `kind`, whose `Info` arm `info` makes
    /// from the stream number (1) and the two handles. The message is
    /// zeroed whole first, so every byte the arm leaves out is zero.
    fn message<I: Pod>(&mut self, kind: u32, info: impl FnOnce(u32, SPtr, SPtr) -> I) -> Next {
        const { assert!(size_of::<I>() + 8 <= size_of::<Copyfile2Message>()) };
        let Reporter::Two { routine, context } = self.reporter else { return Next::Go };
        let Some(routine) = routine.get() else { return Next::Go };
        self.message = Copyfile2Message { message_type: kind, ..Default::default() };
        let message = GuestPtr::of(&mut self.message);
        let info = info(1, field_of(self.source), field_of(self.destination));
        field!(message, Copyfile2Message.info).cast::<I>().write(info);
        match routine.call((message, context)) {
            // COPYFILE2_PROGRESS_CANCEL and _STOP (r1: both delete).
            1 | 2 => Next::Cancel,
            3 => {
                self.reporter = Reporter::None;
                Next::Go
            }
            _ => Next::Go,
        }
    }

    fn stream_finished(&mut self, done: u64) {
        let size = self.size;
        self.message(C2_STREAM_FINISHED, |stream_number, source_file, destination_file| Copyfile2StreamFinished {
            stream_number,
            source_file,
            destination_file,
            stream_size: size,
            stream_bytes_transferred: done,
            total_file_size: size,
            total_bytes_transferred: done,
            ..Default::default()
        });
    }

    /// Is `*pbCancel` (`*pfCancel`) set?
    fn cancelled(&self) -> bool {
        !self.cancel.is_null() && self.cancel.read_once() != 0
    }
}

/// Copy `[off, off + n)`: on the host, or through a read and a write.
/// Returns the bytes copied (fewer at the source's end) or the status.
fn chunk(from: FileHandle, to: FileHandle, off: u64, n: u32, buffer: &mut Option<Bytes>) -> N<u32> {
    let mut input = DuplicateExtentsData {
        file_handle: field_of(from),
        _pad0: Default::default(),
        source_file_offset: off as i64,
        target_file_offset: off as i64,
        byte_count: i64::from(n),
    };
    let mut iosb = IoStatusBlock::default();
    let status = ntdll::NtFsControlFile(
        to,
        Handle::NULL,
        FnPtr::null(),
        IoContext::NONE,
        GuestPtr::of(&mut iosb),
        fsctl::MINWINE_COPY_RANGE,
        GuestPtr::of(&mut input).cast(),
        size_of::<DuplicateExtentsData>() as u32,
        GuestPtr::null(),
        0,
    );
    if status == NtStatus::SUCCESS {
        return Ok(wide(iosb.information) as u32);
    }
    if status != NtStatus::INVALID_DEVICE_REQUEST {
        return Err(status);
    }
    // Refused (not two host files): read and write.
    let buffer = match buffer {
        Some(b) => b,
        None => buffer.insert(zeroed(CHUNK as usize).map_err(|_| NtStatus::NO_MEMORY)?),
    };
    let at = start_of_mut(buffer);
    let (mut offset, mut iosb) = (off, IoStatusBlock::default());
    let status = ntdll::NtReadFile(
        from,
        Handle::NULL,
        FnPtr::null(),
        IoContext::NONE,
        GuestPtr::of(&mut iosb),
        at,
        n,
        GuestPtr::of(&mut offset),
        GuestPtr::null(),
    );
    if status == NtStatus::END_OF_FILE {
        return Ok(0);
    }
    success(status)?;
    let got = wide(iosb.information) as u32;
    let (mut offset, mut iosb) = (off, IoStatusBlock::default());
    success(ntdll::NtWriteFile(
        to,
        Handle::NULL,
        FnPtr::null(),
        IoContext::NONE,
        GuestPtr::of(&mut iosb),
        at,
        got,
        GuestPtr::of(&mut offset),
        GuestPtr::null(),
    ))?;
    Ok(got)
}

/// Is `to` the file `source`? The same file through any alias is a sharing
/// violation (r1).
fn same_file(source: &File, to: &mut NtPath) -> bool {
    let Ok(probe) = to.open(acc::FILE_READ_ATTRIBUTES, opt::FILE_NON_DIRECTORY_FILE) else { return false };
    matches!((id(source), id(&probe)), (Ok(a), Ok(b)) if a == b)
}

/// The file's id.
pub fn id(file: &File) -> N<u64> {
    file.query(ic::FILE_INTERNAL_INFORMATION)
}

/// The file at `from`, to be copied: read, sharing read, write and delete (r1,
/// r2).
pub fn source(from: &mut NtPath) -> N<File> {
    from.open(acc::GENERIC_READ | acc::FILE_READ_ATTRIBUTES, opt::FILE_NON_DIRECTORY_FILE | opt::FILE_SEQUENTIAL_ONLY)
}

/// `CopyFileEx`, with the program's own names.
pub fn copy_file<T: Char>(
    from: GuestPtr<T>,
    to: GuestPtr<T>,
    flags: u32,
    reporter: Reporter,
    cancel: GuestPtr<u32>,
) -> R<()> {
    if flags & !VALID_FLAGS != 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    touch!(from, to);
    if !cancel.is_null() {
        cancel.read_once();
    }
    let source = source(&mut T::path(from)?).map_err(of_status)?;
    copy(&source, &mut T::path(to)?, flags, reporter, cancel)
}

/// Copy `source` to `to`. The path is an NT one of our own: what the program
/// does to its text or to its current directory while the routine runs changes
/// neither the file that is made nor the one that a cancelled copy deletes
/// (D1444).
pub fn copy(source: &File, to: &mut NtPath, flags: u32, reporter: Reporter, cancel: GuestPtr<u32>) -> R<()> {
    let basic: Basic = source.query(ic::FILE_BASIC_INFORMATION).map_err(of_status)?;
    let standard: Standard = source.query(ic::FILE_STANDARD_INFORMATION).map_err(of_status)?;
    if same_file(source, to) {
        return Err(SHARING_VIOLATION);
    }
    // The copy's attributes: the source's, with ARCHIVE, without the
    // sparse and not-indexed flags (r1, r2); READONLY once the data is in.
    let attributes = (basic.attributes
        & !(attribute::DIRECTORY | attribute::SPARSE_FILE | NOT_CONTENT_INDEXED | attribute::NORMAL))
        | attribute::ARCHIVE;
    // The destination: write, sharing read and write, no delete (r1, r2).
    let create = nt::Create {
        access: acc::GENERIC_WRITE | acc::SYNCHRONIZE | acc::FILE_READ_ATTRIBUTES,
        attributes: attributes & !attribute::READONLY & nt_types::file::FILE_ATTRIBUTE_VALID_FLAGS,
        share: share::READ | share::WRITE,
        disposition: if flags & COPY_FILE_FAIL_IF_EXISTS != 0 {
            disposition::FILE_CREATE
        } else {
            disposition::FILE_OVERWRITE_IF
        },
        options: opt::FILE_SYNCHRONOUS_IO_NONALERT | opt::FILE_NON_DIRECTORY_FILE,
    };
    let (destination, _) = create
        .file(&mut to.attributes(OBJ_CASE_INSENSITIVE))
        .map_err(|status| if status == NtStatus::OBJECT_NAME_COLLISION { FILE_EXISTS } else { of_status(status) })?;
    let done = run(&mut Copy {
        reporter,
        cancel,
        source: source.handle(),
        destination: destination.handle(),
        size: standard.end_of_file,
        message: Copyfile2Message::default(),
    });
    match done {
        Ok(()) => {
            destination
                .set(ic::FILE_BASIC_INFORMATION, Basic { written: basic.written, attributes, ..Default::default() });
        }
        Err((_, Next::Stop)) => {}
        Err(_) => {
            // It shares no delete, so it is closed first.
            drop(destination);
            nt::delete(to, false);
        }
    }
    done.map_err(|(e, _)| e)
}

/// The size, the first call, the chunks and their calls.
fn run(c: &mut Copy) -> Result<(), (Win32, Next)> {
    let abort = |next: Next| (REQUEST_ABORTED, next);
    let failed = |status: NtStatus| (of_status(status), Next::Cancel);
    let mut size = c.size;
    let end = GuestPtr::of(&mut size).cast();
    success(crate::owned::set(c.destination, ic::FILE_END_OF_FILE_INFORMATION, end, 8)).map_err(failed)?;
    let size = c.size;
    let mut next = c.call_ex(CALLBACK_STREAM_SWITCH, 0, true);
    if next == Next::Go {
        next = c.message(C2_STREAM_STARTED, |stream_number, source_file, destination_file| Copyfile2StreamStarted {
            stream_number,
            source_file,
            destination_file,
            stream_size: size,
            total_file_size: size,
            ..Default::default()
        });
    }
    if next == Next::Go && c.cancelled() {
        next = Next::Cancel;
    }
    if next != Next::Go {
        c.stream_finished(0);
        return Err(abort(next));
    }
    let mut buffer = None;
    let mut done = 0u64;
    let mut number = 0u64;
    while done < size {
        let n = (size - done).min(u64::from(CHUNK)) as u32;
        // The chunk size a started chunk reports: 1 MiB, or the whole file
        // when it is smaller (r1: 5 for a 5-byte file, 1 MiB for the 1-byte
        // last chunk of a larger one).
        let mut next =
            c.message(C2_CHUNK_STARTED, |stream_number, source_file, destination_file| Copyfile2ChunkStarted {
                stream_number,
                source_file,
                destination_file,
                chunk_number: number,
                chunk_size: u64::from(CHUNK).min(size),
                stream_size: size,
                total_file_size: size,
                ..Default::default()
            });
        if next == Next::Go && c.cancelled() {
            next = Next::Cancel;
        }
        if next != Next::Go {
            c.stream_finished(0);
            return Err(abort(next));
        }
        let got = u64::from(chunk(c.source, c.destination, done, n, &mut buffer).map_err(failed)?);
        if got == 0 {
            break;
        }
        done += got;
        let mut next = c.call_ex(CALLBACK_CHUNK_FINISHED, done, false);
        if next == Next::Go {
            next =
                c.message(C2_CHUNK_FINISHED, |stream_number, source_file, destination_file| Copyfile2ChunkFinished {
                    stream_number,
                    source_file,
                    destination_file,
                    chunk_number: number,
                    chunk_size: got,
                    stream_size: size,
                    stream_bytes_transferred: done,
                    total_file_size: size,
                    total_bytes_transferred: done,
                    ..Default::default()
                });
        }
        if next == Next::Go && c.cancelled() {
            next = Next::Cancel;
        }
        if next != Next::Go {
            c.stream_finished(0);
            return Err(abort(next));
        }
        number += 1;
    }
    c.stream_finished(done);
    Ok(())
}
