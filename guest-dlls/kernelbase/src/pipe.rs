//! Pipes (D282, D284, D1444): anonymous ones, over `NtCreateNamedPipeFile`, the pipe
//! information classes and `FSCTL_PIPE_PEEK`, as Windows' own kernelbase makes them
//! (the access of each end and the quotas are native observations), and named ones,
//! with `FSCTL_PIPE_LISTEN`/`_DISCONNECT`/`_WAIT` and the error codes observed
//! natively (run r1).

use nt_types::abi::{
    FilePipeInformation, FilePipeLocalInformation, FilePipePeekBuffer, FilePipeWaitForBuffer, IoStatusBlock,
    ObjectAttributes, Overlapped, SecurityAttributes, UnicodeString,
};
use nt_types::file::{access as acc, created, disposition as d, info_class as ic, options as opt, pipe, share};
use nt_types::{NtStatus, narrow, wide};

use crate::answer::*;
use crate::file::{self, Transfer, Way};
use crate::handle::FileHandle;
use crate::imports::HeapBlock;
use crate::io::Control;
use crate::nt::{self, Creation, OBJ_CASE_INSENSITIVE, imports as ntdll};
use crate::owned::{File, query, set};
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::text::*;

const SHARE_READ_WRITE: u32 = share::READ | share::WRITE;
/// `CreatePipe`'s default timeout (120 s, relative), as Windows passes it.
const DEFAULT_TIMEOUT: i64 = -1_200_000_000;

/// The pipe file system's root, `\Device\NamedPipe\`.
fn root(options: u32) -> N<File> {
    const ROOT: [u16; 18] = nt::units("\\Device\\NamedPipe\\");
    let mut name = nt::string(&ROOT)?;
    let open = nt::Create {
        access: acc::GENERIC_READ | acc::SYNCHRONIZE,
        attributes: 0,
        share: SHARE_READ_WRITE,
        disposition: d::FILE_OPEN,
        options,
    };
    let mut attributes = ObjectAttributes::new(GuestPtr::of(&mut name).addr(), OBJ_CASE_INSENSITIVE);
    open.file(&mut attributes).map(|(root, _)| root)
}

/// The server end of an instance of a pipe, to be made.
struct Server {
    access: u32,
    disposition: u32,
    options: u32,
    /// `pipe::MESSAGE_TYPE` or `BYTE_STREAM_TYPE`.
    kind: u32,
    /// `pipe::MESSAGE_MODE` or `BYTE_STREAM_MODE`.
    reads: u32,
    /// `pipe::COMPLETE_OPERATION` or `QUEUE_OPERATION`.
    completes: u32,
    instances: u32,
    inbound: u32,
    outbound: u32,
    timeout: i64,
}

impl Server {
    /// The instance with the name of `attributes`, and whether its pipe is new.
    fn create(mut self, attributes: &mut ObjectAttributes) -> N<(File, bool)> {
        let (mut h, mut iosb) = (FileHandle::NULL, IoStatusBlock::default());
        success(ntdll::NtCreateNamedPipeFile(
            GuestPtr::of(&mut h),
            self.access,
            GuestPtr::of(attributes),
            GuestPtr::of(&mut iosb),
            SHARE_READ_WRITE,
            self.disposition,
            self.options,
            self.kind,
            self.reads,
            self.completes,
            self.instances,
            self.inbound,
            self.outbound,
            GuestPtr::of(&mut self.timeout),
        ))?;
        Ok((File::new(h), wide(iosb.information) == created::FILE_CREATED))
    }
}

/// The two ends of a new anonymous pipe, the one to read from first.
fn anonymous(lookup: u32, size: u32) -> N<(File, File)> {
    let root = root(0)?;
    let mut unnamed = UnicodeString::default();
    let mut attributes = ObjectAttributes::new(GuestPtr::of(&mut unnamed).addr(), lookup);
    // The read end: an unnamed instance's server end.
    attributes.root_directory = narrow(root.handle().wide());
    let quota = if size == 0 { pipe::DEFAULT_QUOTA } else { size };
    let server = Server {
        access: acc::GENERIC_READ | acc::FILE_WRITE_ATTRIBUTES | acc::SYNCHRONIZE,
        disposition: d::FILE_CREATE,
        options: opt::FILE_SYNCHRONOUS_IO_NONALERT,
        kind: pipe::BYTE_STREAM_TYPE,
        reads: pipe::BYTE_STREAM_MODE,
        completes: pipe::QUEUE_OPERATION,
        instances: 1,
        inbound: quota,
        outbound: quota,
        timeout: DEFAULT_TIMEOUT,
    };
    let (read, _) = server.create(&mut attributes)?;
    // The write end: the client end, opened relative to the read end.
    attributes.root_directory = narrow(read.handle().wide());
    let client = nt::Create {
        access: acc::GENERIC_WRITE | acc::FILE_READ_ATTRIBUTES | acc::SYNCHRONIZE,
        attributes: 0,
        share: SHARE_READ_WRITE,
        disposition: d::FILE_OPEN,
        options: opt::FILE_SYNCHRONOUS_IO_NONALERT | opt::FILE_NON_DIRECTORY_FILE,
    };
    let (write, _) = client.file(&mut attributes)?;
    Ok((read, write))
}

/// `BOOL CreatePipe(PHANDLE hReadPipe, PHANDLE hWritePipe,
/// LPSECURITY_ATTRIBUTES lpPipeAttributes, DWORD nSize)`
#[unsafe(no_mangle)]
pub extern "system" fn CreatePipe(
    read: GuestPtr<FileHandle>,
    write: GuestPtr<FileHandle>,
    security: GuestPtr<SecurityAttributes>,
    size: u32,
) -> u32 {
    let lookup = OBJ_CASE_INSENSITIVE | nt::inherit(security);
    // Both, before there is something to lose.
    read.probe_write();
    write.probe_write();
    let ends = anonymous(lookup, size).map_err(of_status);
    boolean(ends.map(|(its_read, its_write)| {
        read.write(its_read.into_handle());
        write.write(its_write.into_handle());
    }))
}

/// Write `value` at `to`, unless the program does not want it.
fn tell(to: GuestPtr<u32>, value: u32) {
    if !to.is_null() {
        to.write(value);
    }
}

/// What `PeekNamedPipe` finds: how many bytes came to `room`, how many there are,
/// and how many the message has left.
fn peek(file: FileHandle, room: GuestSlice<u8>) -> R<(u32, u32, u32)> {
    let header = size_of::<FilePipePeekBuffer>();
    let total = (room.len() as u64).saturating_add(header as u64);
    let length = u32::try_from(total).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    touch_room(room);
    // Not cleared: the program may have much more room than there are bytes.
    let block = HeapBlock::new(total).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
    let found = GuestPtr::<FilePipePeekBuffer>::new(block.addr());
    let output = GuestSlice::new(found.cast(), length as usize);
    match (Control { output, ..Control::new(file, pipe::FSCTL_PIPE_PEEK) }).wait() {
        // More data than room is a success: the room is filled.
        (NtStatus::SUCCESS | NtStatus::BUFFER_OVERFLOW, bytes) => {
            let got = bytes.saturating_sub(header as u32);
            // `Data`, after the fixed part.
            let data = GuestSlice::new(found.add(1).cast::<u8>(), got as usize);
            ptr::copy(room.ptr().addr(), data.ptr().addr(), data.len() as u64);
            let found = found.read();
            // The message length less what was read: wraps for a byte pipe, as
            // observed (D282).
            Ok((got, found.read_data_available, found.message_length.wrapping_sub(got)))
        }
        (status, _) => Err(of_status(status)),
    }
}

/// `BOOL PeekNamedPipe(HANDLE hNamedPipe, LPVOID lpBuffer, DWORD nBufferSize,
/// LPDWORD lpBytesRead, LPDWORD lpTotalBytesAvail, LPDWORD lpBytesLeftThisMessage)`
#[unsafe(no_mangle)]
pub extern "system" fn PeekNamedPipe(
    file: FileHandle,
    buffer: GuestPtr<u8>,
    size: u32,
    read: GuestPtr<u32>,
    available: GuestPtr<u32>,
    left: GuestPtr<u32>,
) -> u32 {
    let room = GuestSlice::new(buffer, if buffer.is_null() { 0 } else { size as usize });
    boolean(peek(file, room).map(|(its_read, its_available, its_left)| {
        tell(read, its_read);
        tell(available, its_available);
        tell(left, its_left);
    }))
}

/// The local information of a pipe.
fn local_info(file: FileHandle) -> R<FilePipeLocalInformation> {
    query(file, ic::FILE_PIPE_LOCAL_INFORMATION).map_err(of_status)
}

/// The read and completion modes of a pipe.
fn pipe_modes(file: FileHandle) -> R<FilePipeInformation> {
    query(file, ic::FILE_PIPE_INFORMATION).map_err(of_status)
}

/// `BOOL GetNamedPipeInfo(HANDLE hNamedPipe, LPDWORD lpFlags, LPDWORD
/// lpOutBufferSize, LPDWORD lpInBufferSize, LPDWORD lpMaxInstances)`
#[unsafe(no_mangle)]
pub extern "system" fn GetNamedPipeInfo(
    file: FileHandle,
    flags: GuestPtr<u32>,
    out_size: GuestPtr<u32>,
    in_size: GuestPtr<u32>,
    instances: GuestPtr<u32>,
) -> u32 {
    boolean(local_info(file).map(|info| {
        let server = if info.named_pipe_end == pipe::SERVER_END { 1 } else { 0 };
        let message = if info.named_pipe_type == pipe::MESSAGE_TYPE { 4 } else { 0 };
        tell(flags, server | message);
        // The outbound and inbound quotas (observed equal for CreatePipe's
        // pair at either end).
        tell(out_size, info.outbound_quota);
        tell(in_size, info.inbound_quota);
        let most = info.maximum_instances;
        tell(instances, if most == pipe::UNLIMITED_INSTANCES { PIPE_UNLIMITED_INSTANCES } else { most });
    }))
}

/// `PIPE_*` of the open and the pipe mode, and `FILE_FLAG_*`.
const PIPE_ACCESS_INBOUND: u32 = 1;
const PIPE_ACCESS_OUTBOUND: u32 = 2;
const FILE_FLAG_FIRST_PIPE_INSTANCE: u32 = 0x0008_0000;
const FILE_FLAG_WRITE_THROUGH: u32 = 0x8000_0000;
const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
const WRITE_DAC: u32 = 0x0004_0000;
const ACCESS_SYSTEM_SECURITY: u32 = 0x0100_0000;
const PIPE_NOWAIT: u32 = 1;
const PIPE_READMODE_MESSAGE: u32 = 2;
const PIPE_TYPE_MESSAGE: u32 = 4;
const PIPE_REJECT_REMOTE_CLIENTS: u32 = 8;
const PIPE_UNLIMITED_INSTANCES: u32 = 255;

/// How a pipe is read, and how its requests end, by `PIPE_READMODE_MESSAGE` and
/// `PIPE_NOWAIT` of `mode`.
fn modes(mode: u32) -> FilePipeInformation {
    FilePipeInformation {
        read_mode: if mode & PIPE_READMODE_MESSAGE != 0 { pipe::MESSAGE_MODE } else { pipe::BYTE_STREAM_MODE },
        completion_mode: if mode & PIPE_NOWAIT != 0 { pipe::COMPLETE_OPERATION } else { pipe::QUEUE_OPERATION },
    }
}

/// Give a pipe the modes of `mode`.
fn set_mode(file: FileHandle, mode: u32) -> R<()> {
    if mode & !(PIPE_READMODE_MESSAGE | PIPE_NOWAIT) != 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    let mut info = modes(mode);
    let (at, length) = (GuestPtr::of(&mut info).cast(), size_of::<FilePipeInformation>());
    check(set(file, ic::FILE_PIPE_INFORMATION, at, length))
}

/// `BOOL SetNamedPipeHandleState(HANDLE hNamedPipe, LPDWORD lpMode,
/// LPDWORD lpMaxCollectionCount, LPDWORD lpCollectDataTimeout)`
#[unsafe(no_mangle)]
pub extern "system" fn SetNamedPipeHandleState(
    file: FileHandle,
    mode: GuestPtr<u32>,
    count: GuestPtr<u32>,
    timeout: GuestPtr<u32>,
) -> u32 {
    let value = |at: GuestPtr<u32>| (!at.is_null()).then(|| at.read());
    let set = || {
        if let Some(mode) = value(mode) {
            set_mode(file, mode)?;
        }
        if count.is_null() && timeout.is_null() {
            return Ok(());
        }
        // FILE_PIPE_REMOTE_INFORMATION { CollectDataTime, MaximumCollectionCount }:
        // a local pipe refuses it (observed: 87).
        let timeout = value(timeout).map_or(0, nt::from_now);
        let mut info = [timeout as u64, value(count).unwrap_or(0).into()];
        let (at, length) = (GuestPtr::of(&mut info).cast(), size_of_val(&info));
        check(set(file, ic::FILE_PIPE_REMOTE_INFORMATION, at, length))
    };
    boolean(set())
}

/// `MAX_PATH`: a pipe name string this long is refused (observed: 260 and
/// longer give ERROR_PATH_NOT_FOUND, 257 works).
const MAX_PATH: usize = 260;
const NMPWAIT_USE_DEFAULT_WAIT: u32 = 0;
const NMPWAIT_WAIT_FOREVER: u32 = 0xFFFF_FFFF;

/// `CreateNamedPipe`. The last error of a success is `ERROR_ALREADY_EXISTS` for a
/// later instance of a pipe that exists (observed).
#[allow(clippy::too_many_arguments)]
fn create<T: Char>(
    name: GuestPtr<T>,
    open_mode: u32,
    pipe_mode: u32,
    instances: u32,
    out_size: u32,
    in_size: u32,
    timeout: u32,
    security: GuestPtr<SecurityAttributes>,
) -> R<FileHandle> {
    const OPEN_VALID: u32 = PIPE_ACCESS_INBOUND
        | PIPE_ACCESS_OUTBOUND
        | FILE_FLAG_FIRST_PIPE_INSTANCE
        | FILE_FLAG_WRITE_THROUGH
        | FILE_FLAG_OVERLAPPED
        | WRITE_DAC
        | ACCESS_SYSTEM_SECURITY;
    const MODE_VALID: u32 = PIPE_NOWAIT | PIPE_READMODE_MESSAGE | PIPE_TYPE_MESSAGE | PIPE_REJECT_REMOTE_CLIENTS;
    // Observed: no direction, unknown bits, byte type with message read
    // mode, and a maximum of 0 or above 255 are all 87.
    if open_mode & !OPEN_VALID != 0
        || open_mode & (PIPE_ACCESS_INBOUND | PIPE_ACCESS_OUTBOUND) == 0
        || pipe_mode & !MODE_VALID != 0
        || pipe_mode & (PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE) == PIPE_READMODE_MESSAGE
        || instances == 0
        || instances > PIPE_UNLIMITED_INSTANCES
    {
        return Err(Win32::INVALID_PARAMETER);
    }
    let lookup = OBJ_CASE_INSENSITIVE | nt::inherit(security);
    let name = Text::optional(name)?;
    if let Some(name) = &name {
        if name.units().len() >= MAX_PATH {
            return Err(Win32::PATH_NOT_FOUND);
        }
        if remote(name.units()) {
            return Err(BAD_NETPATH);
        }
    }
    let mut path = u16::path(ptr_of(&name))?;
    let when = |bit: u32, adds: u32| if open_mode & bit != 0 { adds } else { 0 };
    let FilePipeInformation { read_mode, completion_mode } = modes(pipe_mode);
    let server = Server {
        access: acc::SYNCHRONIZE
            | open_mode & (WRITE_DAC | ACCESS_SYSTEM_SECURITY)
            | when(PIPE_ACCESS_INBOUND, acc::GENERIC_READ)
            | when(PIPE_ACCESS_OUTBOUND, acc::GENERIC_WRITE),
        disposition: if open_mode & FILE_FLAG_FIRST_PIPE_INSTANCE != 0 { d::FILE_CREATE } else { d::FILE_OPEN_IF },
        options: when(FILE_FLAG_WRITE_THROUGH, opt::FILE_WRITE_THROUGH)
            | if open_mode & FILE_FLAG_OVERLAPPED == 0 { opt::FILE_SYNCHRONOUS_IO_NONALERT } else { 0 },
        kind: if pipe_mode & PIPE_TYPE_MESSAGE != 0 { pipe::MESSAGE_TYPE } else { pipe::BYTE_STREAM_TYPE },
        reads: read_mode,
        completes: completion_mode,
        instances: if instances == PIPE_UNLIMITED_INSTANCES { pipe::UNLIMITED_INSTANCES } else { instances },
        inbound: in_size,
        outbound: out_size,
        // nDefaultTimeOut 0 is 50 ms (documented).
        timeout: nt::from_now(if timeout == 0 { 50 } else { timeout }),
    };
    let (file, new) = server.create(&mut path.attributes(lookup)).map_err(of_status)?;
    set_last(if new { Win32::SUCCESS } else { Win32::ALREADY_EXISTS });
    Ok(file.into_handle())
}

/// `HANDLE CreateNamedPipeW(LPCWSTR lpName, DWORD dwOpenMode, DWORD
/// dwPipeMode, DWORD nMaxInstances, DWORD nOutBufferSize, DWORD
/// nInBufferSize, DWORD nDefaultTimeOut, LPSECURITY_ATTRIBUTES)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateNamedPipeW(
    name: GuestPtr<u16>,
    open_mode: u32,
    pipe_mode: u32,
    instances: u32,
    out_size: u32,
    in_size: u32,
    timeout: u32,
    security: GuestPtr<SecurityAttributes>,
) -> FileHandle {
    or_invalid(create(name, open_mode, pipe_mode, instances, out_size, in_size, timeout, security))
}

/// `HANDLE CreateNamedPipeA(...)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateNamedPipeA(
    name: GuestPtr<u8>,
    open_mode: u32,
    pipe_mode: u32,
    instances: u32,
    out_size: u32,
    in_size: u32,
    timeout: u32,
    security: GuestPtr<SecurityAttributes>,
) -> FileHandle {
    or_invalid(create(name, open_mode, pipe_mode, instances, out_size, in_size, timeout, security))
}

/// `\\server\pipe\` names (not `\\.\`, `\\?\`): remote pipes are not
/// supported (default, D284).
fn remote(name: &[u16]) -> bool {
    let is = |unit: u16, bytes: [u8; 2]| bytes.iter().any(|&b| unit == b.into());
    matches!(*name, [a, b, c, ..] if is(a, *b"\\/") && is(b, *b"\\/") && !is(c, *b".?"))
}

/// `BOOL ConnectNamedPipe(HANDLE hNamedPipe, LPOVERLAPPED lpOverlapped)`
#[unsafe(no_mangle)]
pub extern "system" fn ConnectNamedPipe(file: FileHandle, ov: GuestPtr<Overlapped>) -> u32 {
    boolean(Control::new(file, pipe::FSCTL_PIPE_LISTEN).run(ov))
}

/// `BOOL DisconnectNamedPipe(HANDLE hNamedPipe)`
#[unsafe(no_mangle)]
pub extern "system" fn DisconnectNamedPipe(file: FileHandle) -> u32 {
    boolean(Control::new(file, pipe::FSCTL_PIPE_DISCONNECT).run(GuestPtr::null()))
}

/// The pipe name of `\\.\pipe\<name>` (prefix not case sensitive), or
/// `ERROR_BAD_PATHNAME` (observed for `C:\...` and `\\.\foo\x`).
fn pipe_name(name: &[u16]) -> R<&[u16]> {
    const PREFIX: &[u8] = b"\\\\.\\pipe\\";
    let is = |(&unit, b): (&u16, &u8)| u8::try_from(unit).is_ok_and(|unit| unit.eq_ignore_ascii_case(b));
    match name.split_at_checked(PREFIX.len()) {
        Some((prefix, name)) if prefix.iter().zip(PREFIX).all(is) => Ok(name),
        Some(_) if remote(name) => Err(BAD_NETPATH),
        _ => Err(BAD_PATHNAME),
    }
}

/// Wait until an instance of the pipe `name` is free: `FSCTL_PIPE_WAIT` to
/// `\Device\NamedPipe\` (D284).
fn wait(name: &[u16], timeout: u32) -> R<()> {
    let name = pipe_name(name)?;
    let (timeout, timeout_specified) = match timeout {
        NMPWAIT_USE_DEFAULT_WAIT => (0, 0),
        NMPWAIT_WAIT_FOREVER => (i64::MIN, 1),
        ms => (nt::from_now(ms), 1),
    };
    // The fixed part's 14 bytes, the zero after `TimeoutSpecified` included,
    // then `Name`.
    let (header, name_length) = (size_of::<FilePipeWaitForBuffer>(), size_of_val(name));
    let mut buffer: Bytes = with_room(header + name_length)?;
    buffer.resize(header, 0);
    let to = ptr::start_of_mut(&mut buffer).cast();
    to.write(FilePipeWaitForBuffer { timeout, name_length: name_length as u32, timeout_specified, _pad: 0 });
    buffer.extend(name.iter().flat_map(|unit| unit.to_le_bytes()));
    let input = GuestSlice::new(ptr::start_of_mut(&mut buffer), buffer.len());
    let root = root(opt::FILE_SYNCHRONOUS_IO_NONALERT).map_err(of_status)?;
    Control { input, ..Control::new(root.handle(), pipe::FSCTL_PIPE_WAIT) }.run(GuestPtr::null())
}

/// `ERROR_BAD_PATHNAME` for no name.
fn waited_for<T: Char>(name: GuestPtr<T>, timeout: u32) -> R<()> {
    wait(Text::optional(name)?.ok_or(BAD_PATHNAME)?.units(), timeout)
}

/// `BOOL WaitNamedPipeW(LPCWSTR lpNamedPipeName, DWORD nTimeOut)`
#[unsafe(no_mangle)]
pub extern "system" fn WaitNamedPipeW(name: GuestPtr<u16>, timeout: u32) -> u32 {
    boolean(waited_for(name, timeout))
}

/// `BOOL WaitNamedPipeA(LPCSTR lpNamedPipeName, DWORD nTimeOut)`
#[unsafe(no_mangle)]
pub extern "system" fn WaitNamedPipeA(name: GuestPtr<u8>, timeout: u32) -> u32 {
    boolean(waited_for(name, timeout))
}

/// A message to a pipe, and the room for its reply.
#[derive(Clone, Copy)]
struct Exchange {
    message: GuestSlice<u8>,
    reply: GuestSlice<u8>,
    /// How long the reply is; may be NULL.
    read: GuestPtr<u32>,
}

impl Exchange {
    /// After the observed checks (a byte pipe or byte read mode 230, unread data
    /// 231), a write of the message, then a read of the reply as `ReadFile` makes
    /// it.
    fn run(self, file: FileHandle, ov: GuestPtr<Overlapped>) -> R<()> {
        let (info, modes) = (local_info(file)?, pipe_modes(file)?);
        if info.named_pipe_type != pipe::MESSAGE_TYPE || modes.read_mode != pipe::MESSAGE_MODE {
            return Err(of_status(NtStatus::INVALID_PIPE_STATE));
        }
        if info.read_data_available != 0 {
            return Err(of_status(NtStatus::PIPE_BUSY));
        }
        // The write, whole, before the read begins.
        let (buffer, bytes) = (self.message.ptr(), self.message.len() as u32);
        let write = Transfer { way: Way::Write, file, buffer, bytes };
        if ov.is_null() {
            write.run(GuestPtr::null(), ov)?;
        } else {
            let event = nt::event(nt::EventType::Notification).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
            // The low bit: no completion-port packet for this private write.
            let mut own = Overlapped { event: narrow(event.handle().wide() | 1), ..Default::default() };
            let own = GuestPtr::of(&mut own);
            match write.run(GuestPtr::null(), own) {
                Err(IO_PENDING) => file::result(file, own, GuestPtr::null(), u32::MAX, 0)?,
                ended => ended?,
            }
        }
        let (buffer, bytes) = (self.reply.ptr(), self.reply.len() as u32);
        Transfer { way: Way::Read, file, buffer, bytes }.run(self.read, ov)
    }
}

/// `BOOL TransactNamedPipe(HANDLE hNamedPipe, LPVOID lpInBuffer, DWORD
/// nInBufferSize, LPVOID lpOutBuffer, DWORD nOutBufferSize, LPDWORD
/// lpBytesRead, LPOVERLAPPED lpOverlapped)` (D284)
#[unsafe(no_mangle)]
pub extern "system" fn TransactNamedPipe(
    file: FileHandle,
    input: GuestPtr<u8>,
    input_len: u32,
    output: GuestPtr<u8>,
    output_len: u32,
    read: GuestPtr<u32>,
    ov: GuestPtr<Overlapped>,
) -> u32 {
    let (message, reply) = (GuestSlice::new(input, input_len as usize), GuestSlice::new(output, output_len as usize));
    boolean(Exchange { message, reply, read }.run(file, ov))
}

/// `CallNamedPipe` (D284, observed): open (a busy pipe: wait, then one more open,
/// whose error is returned), message read mode, transact, close.
fn call<T: Char>(name: GuestPtr<T>, exchange: Exchange, timeout: u32) -> R<()> {
    // Before there is something to lose.
    touch_out(exchange.read);
    let name = Text::optional(name)?;
    let access = acc::GENERIC_READ | acc::GENERIC_WRITE;
    let open = || file::open(ptr_of(&name), access, 0, GuestPtr::null(), Creation::OpenExisting, 0);
    let file = match (open(), &name) {
        (Err(PIPE_BUSY), Some(name)) => {
            // The second open says whether the wait has helped.
            let _ = wait(name.units(), timeout);
            open()?
        }
        (opened, _) => opened?,
    };
    set_mode(file.handle(), PIPE_READMODE_MESSAGE)?;
    exchange.run(file.handle(), GuestPtr::null())
}

/// `BOOL CallNamedPipeW(LPCWSTR lpNamedPipeName, LPVOID lpInBuffer, DWORD
/// nInBufferSize, LPVOID lpOutBuffer, DWORD nOutBufferSize, LPDWORD
/// lpBytesRead, DWORD nTimeOut)`
#[unsafe(no_mangle)]
pub extern "system" fn CallNamedPipeW(
    name: GuestPtr<u16>,
    input: GuestPtr<u8>,
    input_len: u32,
    output: GuestPtr<u8>,
    output_len: u32,
    read: GuestPtr<u32>,
    timeout: u32,
) -> u32 {
    let (message, reply) = (GuestSlice::new(input, input_len as usize), GuestSlice::new(output, output_len as usize));
    boolean(call(name, Exchange { message, reply, read }, timeout))
}

/// `BOOL CallNamedPipeA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CallNamedPipeA(
    name: GuestPtr<u8>,
    input: GuestPtr<u8>,
    input_len: u32,
    output: GuestPtr<u8>,
    output_len: u32,
    read: GuestPtr<u32>,
    timeout: u32,
) -> u32 {
    let (message, reply) = (GuestSlice::new(input, input_len as usize), GuestSlice::new(output, output_len as usize));
    boolean(call(name, Exchange { message, reply, read }, timeout))
}

/// `BOOL GetNamedPipeHandleStateW(HANDLE hNamedPipe, LPDWORD lpState,
/// LPDWORD lpCurInstances, LPDWORD lpMaxCollectionCount, LPDWORD
/// lpCollectDataTimeout, LPWSTR lpUserName, DWORD nMaxUserNameSize)`
/// (observed, D284): a collection count or timeout is 87 on a local pipe;
/// the user name is answered on a server end only (an empty name here,
/// default), a client's is `ERROR_INVALID_FUNCTION`.
#[unsafe(no_mangle)]
pub extern "system" fn GetNamedPipeHandleStateW(
    file: FileHandle,
    state: GuestPtr<u32>,
    instances: GuestPtr<u32>,
    max_count: GuestPtr<u32>,
    collect_timeout: GuestPtr<u32>,
    user: GuestPtr<u16>,
    user_size: u32,
) -> u32 {
    let get = || {
        if !max_count.is_null() || !collect_timeout.is_null() {
            return Err(Win32::INVALID_PARAMETER);
        }
        // Only what is asked for: each needs an access of its own.
        let modes = if state.is_null() { None } else { Some(pipe_modes(file)?) };
        let info = if instances.is_null() && user.is_null() { None } else { Some(local_info(file)?) };
        if !user.is_null() {
            if info.is_some_and(|info| info.named_pipe_end != pipe::SERVER_END) {
                return Err(of_status(NtStatus::ILLEGAL_FUNCTION));
            }
            if user_size == 0 {
                return Err(Win32::INSUFFICIENT_BUFFER);
            }
            user.write(0);
        }
        if let Some(modes) = modes {
            let nowait = if modes.completion_mode == pipe::COMPLETE_OPERATION { PIPE_NOWAIT } else { 0 };
            let message = if modes.read_mode == pipe::MESSAGE_MODE { PIPE_READMODE_MESSAGE } else { 0 };
            state.write(nowait | message);
        }
        if let Some(info) = info {
            tell(instances, info.current_instances.min(PIPE_UNLIMITED_INSTANCES));
        }
        Ok(())
    };
    boolean(get())
}

/// Which of a pipe's attributes a name is of (`PIPE_ATTRIBUTE_TYPE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AttributeOf {
    Pipe,
    Connection,
    Handle,
}

/// The attribute `name` (its NUL counted) of a pipe to `value`: its length.
pub(crate) fn attribute(file: FileHandle, of: AttributeOf, name: GuestSlice<u8>, value: GuestSlice<u8>) -> R<u32> {
    let code = match of {
        AttributeOf::Pipe => pipe::FSCTL_PIPE_GET_PIPE_ATTRIBUTE,
        AttributeOf::Connection => pipe::FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE,
        AttributeOf::Handle => pipe::FSCTL_PIPE_GET_HANDLE_ATTRIBUTE,
    };
    let (status, length) = Control { file, code, input: name, output: value }.wait();
    check(status)?;
    Ok(length)
}

/// `BOOL GetNamedPipeAttribute(HANDLE Pipe, PIPE_ATTRIBUTE_TYPE AttributeType,
/// PSTR AttributeName, PVOID AttributeValue, PSIZE_T AttributeValueLength)`
/// (D1121): one attribute of the pipe (0), the connection (1) or the handle
/// (2), through the matching `FSCTL_PIPE_GET_*_ATTRIBUTE`. Undocumented on
/// Learn: the prototype is the SDK's `namedpipeapi.h`'s. An unknown name is
/// `ERROR_NOT_FOUND`, an unknown type `ERROR_INVALID_PARAMETER`, and the length
/// is written on success only (native run 51756426351, D1261).
#[unsafe(no_mangle)]
pub extern "system" fn GetNamedPipeAttribute(
    file: FileHandle,
    kind: u32,
    name: GuestPtr<u8>,
    value: GuestPtr<u8>,
    length: GuestPtr<usize>,
) -> u32 {
    let get = || {
        let of = match kind {
            0 => AttributeOf::Pipe,
            1 => AttributeOf::Connection,
            2 => AttributeOf::Handle,
            _ => return Err(Win32::INVALID_PARAMETER),
        };
        given(name)?;
        given(length)?;
        let room = if value.is_null() { 0 } else { length.read().min(u32::MAX as usize) };
        let name = GuestSlice::new(name, u8::length(name) + 1);
        length.write(attribute(file, of, name, GuestSlice::new(value, room))? as usize);
        Ok(())
    };
    boolean(get())
}
