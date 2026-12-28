//! Functions of older Windows versions that kernel32 implements itself
//! (native run 49113584341: each is code in Windows' kernel32): the 16-bit
//! file functions (`_lopen` ...), the timer queue functions of the Windows
//! 2000 betas, and three ANSI or pipe forms.

use nt_types::Ptr;
use nt_types::abi::{FileTime, OfStruct};

use crate::error::*;
use crate::handle::{FileHandle, Handle};
use crate::imports;
use crate::nt;
use crate::owned::{CREATE_ALWAYS, File, GENERIC_READ, GENERIC_WRITE, OPEN_EXISTING, SHARE_READ, SHARE_READ_WRITE};
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice};
use crate::text::{self, ACP, Char, copied, copy_in};

// ------------------------------------------------------------ _l* files

/// An `HFILE`: a file's handle in an `int`, for the handle values fit 32 bits.
/// The functions of this group answer a count or a truth in one too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct HFile(i32);

impl HFile {
    /// `HFILE_ERROR`.
    pub const ERROR: HFile = HFile(-1);

    /// The file it stands for: its sign is extended.
    pub fn file(self) -> FileHandle {
        FileHandle::from_wide(i64::from(self.0) as u64)
    }

    /// `h` as an `HFILE`; `INVALID_HANDLE_VALUE` is `HFILE_ERROR`.
    pub fn of(h: FileHandle) -> HFile {
        HFile(h.wide() as i32)
    }

    /// The number, for a function that takes other handles in an `int` too.
    pub const fn number(self) -> i32 {
        self.0
    }

    pub const fn new(number: i32) -> HFile {
        HFile(number)
    }
}

/// What `_lread` and its like answer: a count, or `HFILE_ERROR`.
fn count(r: R<u32>) -> i32 {
    or(r.map(|n| n as i32), HFile::ERROR.0)
}

/// `FILE_SHARE_WRITE`.
const SHARE_WRITE: u32 = 2;

/// The access and share mode of `OF_READ`, `OF_WRITE` or `OF_READWRITE` with
/// an `OF_SHARE_*` mode. An access mode of 3 and a sharing mode of 0x50 open
/// the file too (seen with `_lopen`, D1158). Inferred: mode 3 reads and
/// writes, `OF_SHARE_COMPAT` and the undefined sharing modes share for reading
/// and writing, and other bits are ignored.
fn of_mode(mode: u32) -> (u32, u32) {
    let access = match mode & 3 {
        0 => GENERIC_READ,
        1 => GENERIC_WRITE,
        _ => GENERIC_READ | GENERIC_WRITE,
    };
    let share = match mode & 0x70 {
        // OF_SHARE_EXCLUSIVE.
        0x10 => 0,
        // OF_SHARE_DENY_WRITE.
        0x20 => SHARE_READ,
        // OF_SHARE_DENY_READ.
        0x30 => SHARE_WRITE,
        // OF_SHARE_COMPAT, OF_SHARE_DENY_NONE.
        _ => SHARE_READ_WRITE,
    };
    (access, share)
}

/// `CreateFileA`, without security attributes or a template.
fn create(name: GuestPtr<u8>, access: u32, share: u32, disposition: u32, attributes: u32) -> R<File> {
    File::new(imports::CreateFileA(name, access, share, GuestPtr::null(), disposition, attributes, Handle::NULL))
}

fn opened(file: R<File>) -> HFile {
    HFile::of(or_invalid(file.map(File::into_handle)))
}

/// `HFILE _lopen(LPCSTR lpPathName, int iReadWrite)`: `OF_READ`, `OF_WRITE`
/// or `OF_READWRITE` with an `OF_SHARE_*` mode (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn _lopen(name: GuestPtr<u8>, mode: u32) -> HFile {
    let (access, share) = of_mode(mode);
    opened(create(name, access, share, OPEN_EXISTING, 0))
}

/// `HFILE _lcreat(LPCSTR lpPathName, int iAttribute)`: a new file, or an
/// existing one cut to no length, for reading and writing (Learn). The
/// attribute is 0 or the read-only (1), hidden (2) and system (4) bits;
/// other bits are ignored, and the file is shared for reading and writing
/// (both inferred).
#[unsafe(no_mangle)]
pub extern "system" fn _lcreat(name: GuestPtr<u8>, attribute: u32) -> HFile {
    opened(create(name, GENERIC_READ | GENERIC_WRITE, SHARE_READ_WRITE, CREATE_ALWAYS, attribute & 7))
}

/// `long _hread(HFILE hFile, LPVOID lpBuffer, long lBytes)`: the bytes read,
/// or `HFILE_ERROR`.
#[unsafe(no_mangle)]
pub extern "system" fn _hread(file: HFile, buffer: GuestPtr<u8>, n: u32) -> i32 {
    let mut got = 0;
    let read = imports::ReadFile(file.file(), buffer, n, GuestPtr::of(&mut got), GuestPtr::null());
    count(done(read).map(|()| got))
}

/// `long _hwrite(HFILE hFile, LPCCH lpBuffer, long lBytes)`: the bytes
/// written, or `HFILE_ERROR`. Zero bytes set the file's end at the file
/// pointer, as MS-DOS' write call did (inferred: Learn does not say).
#[unsafe(no_mangle)]
pub extern "system" fn _hwrite(file: HFile, buffer: GuestPtr<u8>, n: u32) -> i32 {
    let mut put = 0;
    let written = if n == 0 {
        imports::SetEndOfFile(file.file())
    } else {
        imports::WriteFile(file.file(), buffer, n, GuestPtr::of(&mut put), GuestPtr::null())
    };
    count(done(written).map(|()| put))
}

/// `UINT _lread(HFILE hFile, LPVOID lpBuffer, UINT uBytes)`.
#[unsafe(no_mangle)]
pub extern "system" fn _lread(file: HFile, buffer: GuestPtr<u8>, n: u32) -> i32 {
    _hread(file, buffer, n)
}

/// `UINT _lwrite(HFILE hFile, LPCCH lpBuffer, UINT uBytes)`.
#[unsafe(no_mangle)]
pub extern "system" fn _lwrite(file: HFile, buffer: GuestPtr<u8>, n: u32) -> i32 {
    _hwrite(file, buffer, n)
}

/// `LONG _llseek(HFILE hFile, LONG lOffset, int iOrigin)`: the new position,
/// or `HFILE_ERROR`. Only a position's low 32 bits are returned, as by
/// `SetFilePointer` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn _llseek(file: HFile, offset: i32, origin: u32) -> i32 {
    let mut at = 0u64;
    let moved = imports::SetFilePointerEx(file.file(), i64::from(offset), GuestPtr::of(&mut at), origin);
    count(done(moved).map(|()| at as u32))
}

/// `HFILE _lclose(HFILE hFile)`: 0, or `HFILE_ERROR` (Learn's text says
/// only "handle to file to close"; the values are the 16-bit ones, inferred).
#[unsafe(no_mangle)]
pub extern "system" fn _lclose(file: HFile) -> HFile {
    or(done(imports::CloseHandle(file.file().into())).map(|()| HFile(0)), HFile::ERROR)
}

/// `OpenFile`'s style bits (Learn) past the access and share modes.
const OF_PARSE: u32 = 0x100;
const OF_DELETE: u32 = 0x200;
const OF_VERIFY: u32 = 0x400;
const OF_CREATE: u32 = 0x1000;
const OF_PROMPT: u32 = 0x2000;
const OF_EXIST: u32 = 0x4000;
const OF_REOPEN: u32 = 0x8000;
const DRIVE_FIXED: u32 = 3;
/// `OFS_MAXPATHNAME`.
const PATH_NAME: usize = 128;

/// Why [`open_file`] gives no file.
enum Refused {
    Error(Win32),
    /// `OF_VERIFY` finds the file changed, which sets no error.
    Changed,
}

impl From<Win32> for Refused {
    fn from(e: Win32) -> Refused {
        Refused::Error(e)
    }
}

/// `HFILE OpenFile(LPCSTR lpFileName, LPOFSTRUCT lpReOpenBuff, UINT uStyle)`
/// (D1202): the handle, or `HFILE_ERROR` with the last error in `nErrCode`
/// too. A bare name is searched for as `SearchPath` does (Learn lists the
/// same directories); with `OF_CREATE` or `OF_PARSE` it is taken in the
/// current directory (inferred), as any name with a path is. The full path
/// goes to `szPathName`; one longer than it holds is ERROR_INVALID_DATA, and
/// a file `OF_VERIFY` finds changed is `HFILE_ERROR` without an error
/// (observed, native run 51756426351, D1240).
#[unsafe(no_mangle)]
pub extern "system" fn OpenFile(name: GuestPtr<u8>, reopen: GuestPtr<OfStruct>, style: u32) -> HFile {
    if reopen.is_null() || name.is_null() && style & OF_REOPEN == 0 {
        return or(Err(Win32::INVALID_PARAMETER), HFile::ERROR);
    }
    let before = reopen.read();
    // Before there is a file that a fault below would leave open.
    reopen.probe_write();
    let mut of = OfStruct {
        c_bytes: size_of::<OfStruct>() as u8,
        fixed_disk: 0,
        err_code: 0,
        date: 0,
        time: 0,
        path_name: [0; PATH_NAME],
    };
    let r = open_file(name, &before, &mut of, style);
    if let Err(Refused::Error(e)) = r {
        of.err_code = e.0 as u16;
    }
    reopen.write(of);
    match r {
        Ok(file) => file,
        Err(Refused::Error(e)) => or(Err(e), HFile::ERROR),
        Err(Refused::Changed) => HFile::ERROR,
    }
}

/// `OpenFile`'s work: `of` gets what the structure is to hold, `before` is
/// what it held. What only asks about a file answers 0 or 1 for one.
fn open_file(name: GuestPtr<u8>, before: &OfStruct, of: &mut OfStruct, style: u32) -> Result<HFile, Refused> {
    let mode = of_mode(style & 0x7F);
    let path = GuestPtr::of(&mut of.path_name).cast::<u8>();
    // Learn: a file that is not there is asked about.
    let refused = |e: Win32| {
        if e == Win32::FILE_NOT_FOUND {
            prompt_refused(style);
        }
        Refused::Error(e)
    };
    if style & OF_REOPEN != 0 {
        // The name the structure holds (Learn).
        of.path_name = before.path_name;
        of.path_name[PATH_NAME - 1] = 0;
    } else {
        let mut given = GuestSlice::new(name, u8::length(name)).iter();
        let bare = !given.any(|c| matches!(c, b'\\' | b'/' | b':'));
        let (room, null) = (PATH_NAME as u32, GuestPtr::null());
        let n = if bare && style & (OF_CREATE | OF_PARSE) == 0 {
            imports::SearchPathA(null, name, null, room, path, GuestPtr::null())
        } else {
            imports::GetFullPathNameA(name, room, path, GuestPtr::null())
        };
        if n as usize >= PATH_NAME {
            of.path_name = [0; PATH_NAME];
            return Err(Win32::INVALID_DATA.into());
        }
        if n == 0 {
            return Err(refused(last()));
        }
    }
    // "X:\\", or the current directory's drive for a path without one.
    let mut root = [of.path_name[0], of.path_name[1], b'\\', 0];
    let root = if of.path_name[1] == b':' { ptr::start_of_mut(&mut root) } else { GuestPtr::null() };
    of.fixed_disk = u8::from(imports::GetDriveTypeA(root) == DRIVE_FIXED);
    if style & OF_PARSE != 0 {
        return Ok(HFile(0));
    }
    if style & OF_DELETE != 0 {
        done(imports::DeleteFileA(path))?;
        return Ok(HFile(1));
    }
    let (access, share) = mode;
    let (access, disposition) =
        if style & OF_CREATE != 0 { (GENERIC_READ | GENERIC_WRITE, CREATE_ALWAYS) } else { (access, OPEN_EXISTING) };
    let file = create(path, access, share, disposition, 0).map_err(refused)?;
    let (mut written, mut local) = (FileTime::default(), FileTime::default());
    let null = GuestPtr::null();
    if imports::GetFileTime(file.handle(), null, null, GuestPtr::of(&mut written)) != 0
        && imports::FileTimeToLocalFileTime(GuestPtr::of(&mut written), GuestPtr::of(&mut local)) != 0
    {
        let (date, time) = (GuestPtr::of(&mut of.date), GuestPtr::of(&mut of.time));
        imports::FileTimeToDosDateTime(GuestPtr::of(&mut local), date, time);
    }
    if style & OF_VERIFY != 0 && (of.date, of.time) != (before.date, before.time) {
        return Err(Refused::Changed);
    }
    if style & OF_EXIST != 0 {
        return Ok(HFile(1));
    }
    Ok(HFile::of(file.into_handle()))
}

/// `OF_PROMPT` asks the user about a file that is not there. minwine shows
/// no such box: the call fails as if Cancel was chosen, and a log line says
/// so once.
fn prompt_refused(style: u32) {
    static LOGGED: guest_common::log::Once = guest_common::log::Once::new();
    if style & OF_PROMPT != 0 {
        LOGGED.log(1, &[b"kernel32: OpenFile's OF_PROMPT box is not implemented; the call fails (D1202)"]);
    }
}

// ------------------------------------------------------------ timer queues

guest_common::handle_types! {
    /// A timer queue; NULL is the default one.
    HTimerQueue;
    /// A timer of a timer queue.
    HTimer;
}

/// `WAITORTIMERCALLBACK`.
pub type TimerCallback = extern "system" fn(Ptr, u8);

/// `WT_EXECUTEINIOTHREAD`.
const WT_EXECUTEINIOTHREAD: u32 = 1;

/// `HANDLE SetTimerQueueTimer(HANDLE TimerQueue, WAITORTIMERCALLBACK
/// Callback, PVOID Parameter, DWORD DueTime, DWORD Period, BOOL PreferIo)`:
/// `CreateTimerQueueTimer` as Windows 2000's betas had it. Only the SDK's
/// prototype is documented: that it returns the new timer or NULL, and that
/// `PreferIo` is `WT_EXECUTEINIOTHREAD`, is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn SetTimerQueueTimer(
    queue: HTimerQueue,
    callback: FnPtr<TimerCallback>,
    parameter: Ptr, // raw-address: the program's own value, which its callback gets back
    due: u32,
    period: u32,
    prefer_io: u32,
) -> HTimer {
    let mut timer = HTimer::NULL;
    let flags = if prefer_io != 0 { WT_EXECUTEINIOTHREAD } else { 0 };
    let parameter = nt_types::wide(parameter);
    let to = GuestPtr::of(&mut timer);
    let made = imports::CreateTimerQueueTimer(to, queue, callback, parameter, due, period, flags);
    or(done(made).map(|()| timer), HTimer::NULL)
}

/// `BOOL CancelTimerQueueTimer(HANDLE TimerQueue, HANDLE Timer)`:
/// `DeleteTimerQueueTimer` with no completion event (inferred; only the
/// SDK's prototype is documented).
#[unsafe(no_mangle)]
pub extern "system" fn CancelTimerQueueTimer(queue: HTimerQueue, timer: HTimer) -> u32 {
    imports::DeleteTimerQueueTimer(queue, timer, Handle::NULL)
}

// ------------------------------------------------------------ pipes

/// `BOOL SetNamedPipeAttribute(HANDLE Pipe, PIPE_ATTRIBUTE_TYPE
/// AttributeType, PSTR AttributeName, PVOID AttributeValue, SIZE_T
/// AttributeValueLength)` (D1121): one attribute of the pipe (0), the
/// connection (1) or the handle (2), through the matching
/// `FSCTL_PIPE_SET_*_ATTRIBUTE`, whose input is the name with its NUL and
/// then the value (inferred: Learn has no page). The value is kept with this
/// end of the pipe (D1261).
#[unsafe(no_mangle)]
pub extern "system" fn SetNamedPipeAttribute(
    pipe: FileHandle,
    kind: u32,
    name: GuestPtr<u8>,
    value: GuestPtr<u8>,
    length: usize,
) -> u32 {
    use nt_types::file::pipe as code;
    let set = || {
        let code = match kind {
            0 => code::FSCTL_PIPE_SET_PIPE_ATTRIBUTE,
            1 => code::FSCTL_PIPE_SET_CONNECTION_ATTRIBUTE,
            2 => code::FSCTL_PIPE_SET_HANDLE_ATTRIBUTE,
            _ => return Err(Win32::INVALID_PARAMETER),
        };
        // No attribute is near this size.
        if name.is_null() || value.is_null() && length != 0 || length > 0x10000 {
            return Err(Win32::INVALID_PARAMETER);
        }
        let (name, value) = (GuestSlice::new(name, u8::length(name)), GuestSlice::new(value, length));
        text::touch_data(value);
        let mut input = copy_in(name, 1 + length)?;
        input.push(0);
        input.extend(value.iter());
        let input = GuestSlice::new(ptr::start_of(&input), input.len());
        // Any other status than success is a failure, a warning too.
        match nt::control(pipe, code, input, GuestSlice::new(GuestPtr::null(), 0)) {
            nt_types::NtStatus::SUCCESS => Ok(()),
            status => Err(imports::RtlNtStatusToDosError(status)),
        }
    };
    boolean(set())
}

/// `BOOL GetNamedPipeHandleStateA(HANDLE hNamedPipe, LPDWORD lpState,
/// LPDWORD lpCurInstances, LPDWORD lpMaxCollectionCount, LPDWORD
/// lpCollectDataTimeout, LPSTR lpUserName, DWORD nMaxUserNameSize)`: the W
/// form with the user name in the ANSI code page. A name that does not fit
/// is `ERROR_INSUFFICIENT_BUFFER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetNamedPipeHandleStateA(
    pipe: FileHandle,
    state: GuestPtr<u32>,
    instances: GuestPtr<u32>,
    max_count: GuestPtr<u32>,
    collect_timeout: GuestPtr<u32>,
    user: GuestPtr<u8>,
    user_size: u32,
) -> u32 {
    let get =
        |user, size| imports::GetNamedPipeHandleStateW(pipe, state, instances, max_count, collect_timeout, user, size);
    if user.is_null() {
        return get(GuestPtr::null(), 0);
    }
    // UNLEN is 256: a longer buffer holds nothing more.
    let mut wide = [0u16; 257];
    if get(ptr::start_of_mut(&mut wide), user_size.min(257)) == 0 {
        return 0;
    }
    let size = user_size.min(i32::MAX as u32) as i32;
    let (from, null) = (ptr::start_of(&wide), GuestPtr::null());
    u32::from(imports::WideCharToMultiByte(ACP, 0, from, -1, user, size, null, GuestPtr::null()) != 0)
}

// ------------------------------------------------------------ environment

/// `BOOL SetEnvironmentStringsA(LPCH NewEnvironment)`: the block through the
/// ANSI code page (inferred, as `SetEnvironmentVariableA`), then the W form.
#[unsafe(no_mangle)]
pub extern "system" fn SetEnvironmentStringsA(new: GuestPtr<u8>) -> u32 {
    let set = || {
        let new = given(new)?;
        // The strings with their NULs. An empty string ends the block.
        let mut n = 0;
        while new.add(n).read() != 0 {
            n += u8::length(new.add(n)) + 1;
        }
        let strings = u8::read(GuestSlice::new(new, n))?;
        // The copy ends in two NULs, an empty block too.
        let mut block = copied(&strings, 2)?;
        block.extend_from_slice(&[0, 0]);
        done(imports::SetEnvironmentStringsW(ptr::start_of(&block)))
    };
    boolean(set())
}
