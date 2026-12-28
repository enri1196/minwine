//! `CreateProcess` and the process identity functions (M9 Task 14, D278):
//! the Win32 side. Name resolution, the command line, the environment block,
//! the current directory, `STARTUPINFO` and attribute lists are done here;
//! the runtime launches the child through the private `MinwineCreateProcess`
//! call (`nt_types::create_process::CreateProcessRequest`, D701).

use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use guest_common::field;
use nt_types::abi::{
    ClientId, FileTime, GroupAffinity, KernelUserTimes, ObjectAttributes, ProcessBasicInformation, ProcessInformation,
    SecurityAttributes, StartupInfoExW, StartupInfoW, SystemBasicInformation,
};
use nt_types::create_process::{self as cp, CreateProcessRequest};
use nt_types::{RawCall, Sysno, narrow, wide, wide_s};

use crate::answer::{
    BAD_LENGTH, DIRECTORY, FILENAME_EXCED_RANGE, GEN_FAILURE, NOACCESS, R, Win32, boolean, check, given, of_status,
    or_null, or_zero,
};
use crate::handle::Handle;
use crate::imports::ProcessHeap;
use crate::nt::{self, CURRENT_PROCESS, imports as ntdll};
use crate::owned::Owned;
use crate::ptr::{self, GuestPtr, GuestSlice, Pod};
use crate::text::{Char, Text, Units, copy_in, touch_out, widened, with_room};
use crate::{fileops, touch};

/// `PROC_THREAD_ATTRIBUTE_LIST`, our opaque layout (D278): this header, then an
/// [`AttributeEntry`] per attribute. The sizes are those
/// `InitializeProcThreadAttributeList` reports on Windows (24 and 24 bytes each,
/// D688 rule 3; 20 and 12 in 32-bit code, native run 52289337856), which a
/// program sees through `lpSize`. The program allocates the list, so it is only
/// ever reached through a `GuestPtr` (rule 1).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct AttributeList {
    _flags: u32,
    capacity: u32,
    count: u32,
    _reserved0: u32,
    _reserved1: usize,
}

/// One attribute: its id, its value's size and the value's address.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct AttributeEntry {
    attribute: usize,
    size: usize,
    /// The value itself for a pseudoconsole.
    value: GuestPtr<u8>,
}

const _: () = assert!(size_of::<AttributeList>() == 16 + size_of::<usize>());
const _: () = assert!(size_of::<AttributeEntry>() == 3 * size_of::<usize>());

/// Windows refuses more attributes (`PROC_THREAD_ATTRIBUTE_*` has fewer
/// kinds).
const MAX_ATTRIBUTES: u32 = 30;

/// The bytes a list of `count` attributes takes.
const fn list_size(count: u32) -> usize {
    size_of::<AttributeList>() + size_of::<AttributeEntry>() * count as usize
}

/// The entries of `list`, after its header.
fn entries(list: GuestPtr<AttributeList>, count: u32) -> GuestSlice<AttributeEntry> {
    GuestSlice::new(list.add(1).cast(), count as usize)
}

const SPACE: u16 = b' ' as u16;
const TAB: u16 = b'\t' as u16;
const QUOTE: u16 = b'"' as u16;
const EQUALS: u16 = b'=' as u16;
const BACKSLASH: u16 = b'\\' as u16;

/// The longest path and command line, its NUL with it.
const MAX_UNITS: usize = cp::MAX_STRING as usize + 1;

// ------------------------------------------------------------ what to run

/// The module to run when `lpApplicationName` is NULL (D278): the first
/// token of the command line, quoted or each longer prefix ending before a
/// white space, searched with `.exe`. A command line with nothing in it is
/// `ERROR_INVALID_PARAMETER` (observed through `WinExec`, D1157, and native
/// run 52289337856).
fn module_of_line(line: &[u16]) -> R<Text> {
    let blank = |&c: &u16| c == SPACE || c == TAB;
    if line.iter().all(blank) {
        return Err(Win32::INVALID_PARAMETER);
    }
    let program = |name: &[u16]| match name {
        [] => None,
        name => crate::search::program(name).ok().filter(|path| path.units().len() < MAX_UNITS),
    };
    let found = if let [QUOTE, quoted @ ..] = line {
        program(quoted.split(|&c| c == QUOTE).next().unwrap_or(&[]))
    } else {
        // Each white space ends a candidate; the whole line is the last.
        let ends = (1..line.len()).filter(|&i| blank(&line[i])).chain([line.len()]);
        ends.map(|end| &line[..end]).find_map(program)
    };
    found.ok_or(Win32::FILE_NOT_FOUND)
}

/// The full path of `application`: as given, completed from the current
/// directory, with no search and no default extension.
fn module_of_name(application: &Text) -> R<Text> {
    crate::text::named(application.ptr())?;
    let (mut path, _) = fileops::full_path(application.ptr())?;
    if path.len() >= MAX_UNITS {
        return Err(FILENAME_EXCED_RANGE);
    }
    path.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    Ok(Text::ended(path))
}

// ------------------------------------------------------------ the environment

/// How many characters the environment block at `block` has before its double NUL.
fn block_length<T: Pod + Default + PartialEq>(block: GuestPtr<T>) -> usize {
    let ends = |&n: &usize| block.add(n).read() == T::default() && block.add(n + 1).read() == T::default();
    (0..).find(ends).unwrap_or(0)
}

/// The environment block at `block`, copied, without its double NUL.
fn block_of<T: Pod + Default + PartialEq>(block: GuestPtr<T>) -> R<Vec<T, ProcessHeap>> {
    copy_in(GuestSlice::new(block, block_length(block)), 2)
}

/// The child's environment (D278): NULL is this process's; else a copy up to
/// its double NUL, UTF-16 with `CREATE_UNICODE_ENVIRONMENT`, else in the ANSI
/// code page. An entry without a `=` is `ERROR_INVALID_PARAMETER` (native run
/// 52289337856).
fn environment(block: GuestPtr<u8>, unicode: bool) -> R<Units> {
    if block.is_null() {
        return crate::env::own_block();
    }
    let mut units = if unicode { block_of(block.cast::<u16>())? } else { widened(&block_of(block)?, 2)? };
    if units.split(|&c| c == 0).any(|entry| !entry.is_empty() && !entry.contains(&EQUALS)) {
        return Err(Win32::INVALID_PARAMETER);
    }
    units.extend([0, 0]);
    Ok(units)
}

/// The child's current directory: a full path with a trailing backslash.
fn directory(name: Option<&Text>) -> R<Units> {
    let mut path = match name {
        None => fileops::current()?,
        Some(name) if name.units().is_empty() => return Err(Win32::INVALID_NAME),
        Some(name) => {
            let is_directory = |a: u32| a & nt_types::file::attribute::DIRECTORY != 0;
            if !fileops::attributes(name.ptr()).is_ok_and(is_directory) {
                return Err(DIRECTORY);
            }
            fileops::full_path(name.ptr()).map_err(|_| DIRECTORY)?.0
        }
    };
    if path.is_empty() || path.len() >= MAX_UNITS {
        return Err(DIRECTORY);
    }
    if path.last() != Some(&BACKSLASH) {
        path.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        path.push(BACKSLASH);
    }
    Ok(path)
}

// ------------------------------------------------------------ the attributes

/// The attributes `CreateProcess` takes from a list: the
/// `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` (D278), the
/// `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`'s `HPCON` (its value is the
/// `HPCON` itself, D655 item 4), and the parent process and the job list
/// (D1110), each `None` if absent, whether shell32 asks for an elevated
/// child (D1138), and the machine the image must be for.
#[derive(Default)]
struct Attributes {
    handles: Option<GuestSlice<Handle>>,
    pseudoconsole: Option<Handle>,
    parent: Option<Handle>,
    jobs: Option<GuestSlice<Handle>>,
    elevated: bool,
    machine: Option<u16>,
}

/// The attributes of `list`, each accepted or refused as D1110 says:
///
/// - the handle list, the pseudoconsole, the parent process and the job list
///   take effect;
/// - the hints (preferred node, group affinity, ideal processor) are checked
///   and change nothing, as minwine's affinity calls;
/// - the policies that restrict the child or report on it (mitigation,
///   audit, child process, desktop app, all application packages, component
///   filter, win32k filter) are accepted and not enforced (D89), and the
///   child's `GetProcessMitigationPolicy` reports them off;
/// - the machine is 0 or that of the image, which [`create`] looks at;
/// - anything else is `ERROR_NOT_SUPPORTED`: security capabilities
///   (AppContainer) and the trusted app.
///
/// Observed (native run 51620172278, `attr-*`, D1157): another machine is
/// `ERROR_EXE_MACHINE_TYPE_MISMATCH`; a hint out of range, a mitigation the
/// options mask lacks, an audit of one that cannot be audited, a protection
/// level without `CREATE_PROTECTED_PROCESS`, optional `XSTATE` features, none
/// included, and security capabilities without an AppContainer are
/// `ERROR_INVALID_PARAMETER`. Inferred: that the options mask decides, and
/// that DEP's and SEHOP's byte is what cannot be audited (bit 0 observed).
fn attributes(list: GuestPtr<AttributeList>, creation: u32) -> R<Attributes> {
    let mut found = Attributes::default();
    if list.is_null() {
        return Ok(found);
    }
    for AttributeEntry { attribute, size, value: at } in entries(list, field!(list, AttributeList.count).read()).iter()
    {
        let ok = match attribute as u64 {
            cp::ATTRIBUTE_HANDLE_LIST => {
                found.handles = Some(handles(at.cast(), size)?);
                true
            }
            cp::ATTRIBUTE_ELEVATED => {
                found.elevated = true;
                true
            }
            cp::ATTRIBUTE_JOB_LIST => {
                found.jobs = Some(handles(at.cast(), size)?);
                true
            }
            cp::ATTRIBUTE_PSEUDOCONSOLE => {
                found.pseudoconsole = Some(Handle::from_wide(at.addr()));
                true
            }
            cp::ATTRIBUTE_PARENT_PROCESS => {
                let parent = at.cast::<Handle>().read();
                // 32-bit Windows does not know a pseudo handle here (native
                // run 51756426351, `attr-parent-self`, D1260).
                if cfg!(target_pointer_width = "32") && (parent.wide() as i64) < 0 {
                    return Err(Win32::INVALID_HANDLE);
                }
                found.parent = Some(parent);
                true
            }
            cp::ATTRIBUTE_MACHINE_TYPE => {
                found.machine = Some(at.cast::<u16>().read()).filter(|&machine| machine != 0);
                true
            }
            cp::ATTRIBUTE_PREFERRED_NODE => {
                let mut mask = GroupAffinity::default();
                crate::cpu::GetNumaNodeProcessorMaskEx(at.cast::<u16>().read(), GuestPtr::of(&mut mask)) != 0
            }
            // The mask, then the group and three words 0.
            cp::ATTRIBUTE_GROUP_AFFINITY => {
                let (a, active) = (at.cast::<GroupAffinity>().read(), active_processors()?);
                let mask = wide(a.mask);
                a.group | a.reserved0 | a.reserved1 | a.reserved2 == 0 && mask != 0 && mask & !active == 0
            }
            // PROCESSOR_NUMBER: the group, the number, a byte 0.
            cp::ATTRIBUTE_IDEAL_PROCESSOR => {
                let (n, active) = (at.cast::<u32>().read(), active_processors()?);
                n & 0xFF00_FFFF == 0 && active.checked_shr(n >> 16).is_some_and(|m| m & 1 != 0)
            }
            cp::ATTRIBUTE_MITIGATION_POLICY => {
                let valid = crate::mitigation::OPTIONS;
                policy_words(at, size).iter().zip(valid).all(|(given, valid)| given & !valid == 0)
            }
            cp::ATTRIBUTE_MITIGATION_AUDIT_POLICY => policy_words(at, size)[0] & 0xFF == 0,
            cp::ATTRIBUTE_CHILD_PROCESS_POLICY
            | cp::ATTRIBUTE_DESKTOP_APP_POLICY
            | cp::ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY
            | cp::ATTRIBUTE_WIN32K_FILTER
            | cp::ATTRIBUTE_COMPONENT_FILTER => true,
            // A protected process is refused with its creation flag.
            cp::ATTRIBUTE_PROTECTION_LEVEL => creation & cp::CREATE_PROTECTED_PROCESS != 0,
            cp::ATTRIBUTE_ENABLE_OPTIONAL_XSTATE_FEATURES => false,
            // SECURITY_CAPABILITIES.AppContainerSid.
            cp::ATTRIBUTE_SECURITY_CAPABILITIES if at.cast::<GuestPtr<nt::Sid>>().read().is_null() => false,
            _ => return Err(Win32::NOT_SUPPORTED),
        };
        if !ok {
            return Err(Win32::INVALID_PARAMETER);
        }
    }
    Ok(found)
}

/// The handles of an attribute whose value is the `size` bytes at `list`, all
/// of them there: one list has at most [`cp::MAX_HANDLES`].
fn handles(list: GuestPtr<Handle>, size: usize) -> R<GuestSlice<Handle>> {
    let count = size / size_of::<Handle>();
    if list.is_null() && count != 0 {
        return Err(NOACCESS);
    }
    if count > cp::MAX_HANDLES as usize {
        return Err(Win32::INVALID_PARAMETER);
    }
    let list = GuestSlice::new(list, count);
    list.iter().for_each(|_| ());
    Ok(list)
}

/// A mitigation policy of 4, 8 or 16 bytes as two words.
fn policy_words(value: GuestPtr<u8>, size: usize) -> [u64; 2] {
    match size {
        4 => [value.cast::<u32>().read().into(), 0],
        8 => [value.cast().read(), 0],
        _ => value.cast().read(),
    }
}

/// A list of handles as the request has it: of 8 bytes, whatever the
/// caller's are.
fn wide_handles(list: GuestSlice<Handle>) -> R<Vec<u64, ProcessHeap>> {
    let mut handles = with_room(list.len())?;
    handles.extend(list.iter().map(Handle::wide));
    Ok(handles)
}

/// `NtQuerySystemInformation(SystemBasicInformation)`.
fn system() -> R<SystemBasicInformation> {
    let mut b = SystemBasicInformation::default();
    let (at, size) = (GuestPtr::of(&mut b).cast(), size_of::<SystemBasicInformation>() as u32);
    check(ntdll::NtQuerySystemInformation(0, at, size, GuestPtr::null()))?;
    Ok(b)
}

/// The mask of the system's processors.
fn active_processors() -> R<u64> {
    system().map(|b| wide(b.active_processors_affinity_mask))
}

// ------------------------------------------------------------ CreateProcess

/// What a program asks `CreateProcess` for, its texts of `T`.
struct Asked<T> {
    application: GuestPtr<T>,
    line: GuestPtr<T>,
    process: GuestPtr<SecurityAttributes>,
    thread: GuestPtr<SecurityAttributes>,
    inherit: u32,
    flags: u32,
    /// Bytes or UTF-16, as `CREATE_UNICODE_ENVIRONMENT` says.
    environment: GuestPtr<u8>,
    directory: GuestPtr<T>,
    /// `STARTUPINFOA` has the same layout; of its texts none is read.
    startup: GuestPtr<StartupInfoW>,
    to: GuestPtr<ProcessInformation>,
}

/// Start the process `asked` for.
///
/// All that is the program's is read, and the place for the answer tried,
/// before the first thing is made: a bad pointer would leave a child behind
/// that nobody has a handle of.
fn create<T: Char>(asked: &Asked<T>) -> R<()> {
    const EXE_MACHINE_TYPE_MISMATCH: Win32 = Win32(216);
    /// `CREATE_SEPARATE_WOW_VDM` and `CREATE_SHARED_WOW_VDM`, which exclude each other (run B28).
    const WOW_VDM: u32 = 0x1800;
    let startup = given(asked.startup)?;
    let to = given(asked.to)?;
    if asked.application.is_null() && asked.line.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    // A flag that is none is let go (0x2000 in native run 52289337856).
    let flags = asked.flags & (cp::ACCEPTED | cp::UNSUPPORTED);
    if flags & WOW_VDM == WOW_VDM {
        return Err(Win32::INVALID_PARAMETER);
    }
    let unicode = flags & cp::CREATE_UNICODE_ENVIRONMENT != 0;
    touch!(asked.application, asked.line, asked.directory);
    if !asked.environment.is_null() {
        if unicode {
            block_length(asked.environment.cast::<u16>())
        } else {
            block_length(asked.environment)
        };
    }
    touch_out(to);
    let inherited = |security| nt::inherit(security) != 0;
    let (process, thread) = (inherited(asked.process), inherited(asked.thread));
    let si = startup.read();
    let attributes = if flags & cp::EXTENDED_STARTUPINFO_PRESENT == 0 {
        Ok(Attributes::default())
    } else if si.cb < size_of::<StartupInfoExW>() as u32 {
        Err(Win32::INVALID_PARAMETER)
    } else {
        let list = field!(startup.cast::<StartupInfoExW>(), StartupInfoExW.attribute_list).read();
        attributes(GuestPtr::new(wide(list)), flags)
    };

    let application = Text::optional(asked.application)?;
    // The command line: as given, else the application name.
    let line = Text::new(if asked.line.is_null() { asked.application } else { asked.line })?;
    if line.units().len() >= MAX_UNITS - 1 {
        return Err(FILENAME_EXCED_RANGE);
    }
    let image = match &application {
        Some(name) => module_of_name(name)?,
        None => module_of_line(line.units())?,
    };
    let environment = environment(asked.environment, unicode)?;
    let directory = directory(Text::optional(asked.directory)?.as_ref())?;
    let attributes = attributes?;
    // A file that has no machine fails later, with its own error.
    if let Some(machine) = attributes.machine
        && crate::procinfo::file_machine(image.ptr()).is_ok_and(|m| m != machine)
    {
        return Err(EXE_MACHINE_TYPE_MISMATCH);
    }
    let handles = attributes.handles.map(wide_handles).transpose()?;
    let jobs = attributes.jobs.map(wide_handles).transpose()?;

    // The request (D701): built whole on this stack, every field not set
    // here zero. What it points at stays until the call is over.
    let mut req = CreateProcessRequest {
        creation_flags: flags,
        startup_flags: si.flags,
        show_window: si.show_window.into(),
        ..Default::default()
    };
    let text = |text: &[u16]| (ptr::start_of(text).addr(), text.len() as u32);
    (req.image, req.image_len) = text(image.units());
    (req.command_line, req.command_line_len) = text(line.units());
    (req.environment, req.environment_len) = text(&environment);
    (req.current_directory, req.current_directory_len) = text(&directory);
    let mut with = |flag, is: bool| req.flags |= if is { flag } else { 0 };
    with(cp::FLAG_INHERIT_HANDLES, asked.inherit != 0);
    with(cp::FLAG_INHERIT_PROCESS_HANDLE, process);
    with(cp::FLAG_INHERIT_THREAD_HANDLE, thread);
    with(cp::FLAG_ELEVATED, attributes.elevated);
    with(cp::FLAG_HANDLE_LIST, handles.is_some());
    with(cp::FLAG_JOB_LIST, jobs.is_some());
    with(cp::FLAG_PSEUDOCONSOLE, attributes.pseudoconsole.is_some());
    with(cp::FLAG_PARENT_PROCESS, attributes.parent.is_some());
    let list = |list: &[u64]| (ptr::start_of(list).addr(), list.len() as u32);
    (req.handle_list, req.handle_count) = handles.as_deref().map_or((0, 0), list);
    (req.job_list, req.job_count) = jobs.as_deref().map_or((0, 0), list);
    req.pseudoconsole = attributes.pseudoconsole.map_or(0, Handle::wide);
    req.parent_process = attributes.parent.map_or(0, Handle::wide);
    // The calling thread's debug object (D1326).
    if flags & (cp::DEBUG_PROCESS | cp::DEBUG_ONLY_THIS_PROCESS) != 0 {
        req.flags |= cp::FLAG_DEBUG_OBJECT;
        req.debug_object = crate::debug::connect()?.wide() as u32;
    }
    // The C runtime's data (D674 item 7): cbReserved2 bytes at lpReserved2,
    // which the child finds in its RuntimeData. Microsoft documents both as
    // reserved, 0 and NULL; a count without a buffer, or a buffer without a
    // count, passes nothing.
    if si.cb_reserved2 != 0 && si.reserved2 != 0 {
        req.flags |= cp::FLAG_RUNTIME_DATA;
        req.runtime_data = wide(si.reserved2);
        req.runtime_data_len = si.cb_reserved2.into();
    }
    // The standard handles: STARTUPINFO's with STARTF_USESTDHANDLES, else
    // the creator's current ones (what GetStdHandle returns, after any
    // SetStdHandle). The runtime decides what the child gets (D328).
    req.std_handles = if si.flags & cp::STARTF_USESTDHANDLES != 0 {
        [si.std_input, si.std_output, si.std_error].map(wide_s)
    } else {
        const STD_INPUT_OUTPUT_ERROR: [u32; 3] = [0xFFFF_FFF6, 0xFFFF_FFF5, 0xFFFF_FFF4];
        STD_INPUT_OUTPUT_ERROR.map(|which| crate::process::std_handle(which).map_or(0, |slot| slot.read().wide()))
    };
    // The runtime writes the outputs into the block: read them back through
    // its address only.
    let r = GuestPtr::of(&mut req);
    check(ptr::gate_call(&RawCall::new(Sysno::MinwineCreateProcess, &[r.addr()])))?;
    to.write(ProcessInformation {
        process: narrow(field!(r, CreateProcessRequest.process_handle).read()),
        thread: narrow(field!(r, CreateProcessRequest.thread_handle).read()),
        process_id: field!(r, CreateProcessRequest.process_id).read(),
        thread_id: field!(r, CreateProcessRequest.thread_id).read(),
    });
    Ok(())
}

/// `BOOL CreateProcessW(LPCWSTR lpApplicationName, LPWSTR lpCommandLine,
/// LPSECURITY_ATTRIBUTES lpProcessAttributes, LPSECURITY_ATTRIBUTES
/// lpThreadAttributes, BOOL bInheritHandles, DWORD dwCreationFlags, LPVOID
/// lpEnvironment, LPCWSTR lpCurrentDirectory, LPSTARTUPINFOW lpStartupInfo,
/// LPPROCESS_INFORMATION lpProcessInformation)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateProcessW(
    application: GuestPtr<u16>,
    line: GuestPtr<u16>,
    process: GuestPtr<SecurityAttributes>,
    thread: GuestPtr<SecurityAttributes>,
    inherit: u32,
    flags: u32,
    environment: GuestPtr<u8>,
    directory: GuestPtr<u16>,
    startup: GuestPtr<StartupInfoW>,
    to: GuestPtr<ProcessInformation>,
) -> u32 {
    boolean(create(&Asked { application, line, process, thread, inherit, flags, environment, directory, startup, to }))
}

/// `BOOL CreateProcessA(...)`: the strings in code page 1252; the
/// environment block stays as `CREATE_UNICODE_ENVIRONMENT` says.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateProcessA(
    application: GuestPtr<u8>,
    line: GuestPtr<u8>,
    process: GuestPtr<SecurityAttributes>,
    thread: GuestPtr<SecurityAttributes>,
    inherit: u32,
    flags: u32,
    environment: GuestPtr<u8>,
    directory: GuestPtr<u8>,
    startup: GuestPtr<StartupInfoW>,
    to: GuestPtr<ProcessInformation>,
) -> u32 {
    boolean(create(&Asked { application, line, process, thread, inherit, flags, environment, directory, startup, to }))
}

/// `BOOL CreateProcessInternalW(HANDLE hUserToken, ..., PHANDLE
/// hRestrictedUserToken)`: `CreateProcessW` without a token.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateProcessInternalW(
    token: Handle,
    application: GuestPtr<u16>,
    line: GuestPtr<u16>,
    process: GuestPtr<SecurityAttributes>,
    thread: GuestPtr<SecurityAttributes>,
    inherit: u32,
    flags: u32,
    environment: GuestPtr<u8>,
    directory: GuestPtr<u16>,
    startup: GuestPtr<StartupInfoW>,
    to: GuestPtr<ProcessInformation>,
    new_token: GuestPtr<Handle>,
) -> u32 {
    if !token.is_null() || !new_token.is_null() {
        return boolean(Err(Win32::NOT_SUPPORTED));
    }
    boolean(create(&Asked { application, line, process, thread, inherit, flags, environment, directory, startup, to }))
}

// ------------------------------------------------------------ what a process is

/// `PROCESS_BASIC_INFORMATION` of `process`.
pub(crate) fn basic(process: Handle) -> R<ProcessBasicInformation> {
    nt::process_information(process, 0).map_err(of_status)
}

/// The id of `process`.
pub(crate) fn process_id(process: Handle) -> R<u32> {
    if process == CURRENT_PROCESS {
        return Ok(crate::process::GetCurrentProcessId());
    }
    basic(process).map(|b| wide_s(b.unique_process_id) as u32)
}

// ---------------------------------------------------------------------------
// Priority classes (D798 item 2).

/// The classes, in the order in which one is taken of several
/// (`IDLE_PRIORITY_CLASS`, `BELOW_NORMAL_`, `NORMAL_`, `ABOVE_NORMAL_`, `HIGH_`
/// and `REALTIME_`): 0x21 is the normal one, 0x60 the idle one (native run
/// 52289337856; the rest of the order is inferred).
const CLASSES: [u32; 6] = [0x40, 0x4000, NORMAL, 0x8000, HIGH, REALTIME];
const NORMAL: u32 = 0x20;
const HIGH: u32 = 0x80;
const REALTIME: u32 = 0x100;
const PROCESS_MODE_BACKGROUND_BEGIN: u32 = 0x0010_0000;
const PROCESS_MODE_BACKGROUND_END: u32 = 0x0020_0000;
const PROCESS_MODE_ALREADY_BACKGROUND: Win32 = Win32(402);
const PROCESS_MODE_NOT_BACKGROUND: Win32 = Win32(403);

/// This process's priority class, and whether it is in background mode.
static PRIORITY_CLASS: AtomicU32 = AtomicU32::new(NORMAL);
static BACKGROUND: AtomicBool = AtomicBool::new(false);

/// Is `process` this one, by its id?
fn is_current(process: Handle) -> R<bool> {
    process_id(process).map(|id| id == crate::process::GetCurrentProcessId())
}

/// `BOOL SetPriorityClass(HANDLE hProcess, DWORD dwPriorityClass)` (D798
/// item 2): one of Learn's six classes, or the background mode's begin or
/// end on this process (Learn: `ERROR_PROCESS_MODE_ALREADY_BACKGROUND` and
/// `ERROR_PROCESS_MODE_NOT_BACKGROUND`, and only the current process).
/// Of several one is taken
/// ([`CLASSES`]); none is `ERROR_INVALID_PARAMETER`. The background mode's begin
/// makes the class the normal one (native run 52289337856). The class is
/// recorded for this process and read back by `GetPriorityClass`; nothing
/// changes in the host's scheduling (`limit priority-class-not-applied`).
/// `REALTIME_PRIORITY_CLASS` is recorded as `HIGH_PRIORITY_CLASS`: the
/// standard user's token has no `SeIncreaseBasePriorityPrivilege` (D798
/// item 5), and Windows then sets the high class (inferred, not observed).
/// Another process is `ERROR_NOT_SUPPORTED` (`limit priority-class-other`).
#[unsafe(no_mangle)]
pub extern "system" fn SetPriorityClass(process: Handle, class: u32) -> u32 {
    boolean(set_class(process, class))
}

fn set_class(process: Handle, class: u32) -> R<()> {
    let mode = match class {
        PROCESS_MODE_BACKGROUND_BEGIN => Some(true),
        PROCESS_MODE_BACKGROUND_END => Some(false),
        _ => None,
    };
    let one = CLASSES.into_iter().find(|bit| class & bit != 0).unwrap_or(0);
    if mode.is_none() && one == 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    if !is_current(process)? {
        return Err(if mode.is_some() { Win32::INVALID_PARAMETER } else { Win32::NOT_SUPPORTED });
    }
    match mode {
        Some(begin) if BACKGROUND.swap(begin, Relaxed) == begin => {
            return Err(if begin { PROCESS_MODE_ALREADY_BACKGROUND } else { PROCESS_MODE_NOT_BACKGROUND });
        }
        Some(true) => PRIORITY_CLASS.store(NORMAL, Relaxed),
        Some(false) => {}
        None => PRIORITY_CLASS.store(if one == REALTIME { HIGH } else { one }, Relaxed),
    }
    Ok(())
}

/// `DWORD GetPriorityClass(HANDLE hProcess)` (D798 item 2): this process's
/// class as last set (`NORMAL_PRIORITY_CLASS` at start, Learn's default),
/// never the background mode (inferred); another process's is
/// `NORMAL_PRIORITY_CLASS` (inferred: minwine does not keep a child's
/// creation class, `limit priority-class-other`). A handle the query
/// refuses is 0 with its error (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetPriorityClass(process: Handle) -> u32 {
    or_zero(is_current(process).map(|own| if own { PRIORITY_CLASS.load(Relaxed) } else { NORMAL }))
}

/// `BOOL GetExitCodeProcess(HANDLE hProcess, LPDWORD lpExitCode)`:
/// `STILL_ACTIVE` (259) while it runs.
#[unsafe(no_mangle)]
pub extern "system" fn GetExitCodeProcess(process: Handle, code: GuestPtr<u32>) -> u32 {
    boolean(basic(process).map(|b| code.write(b.exit_status)))
}

/// `DWORD GetProcessId(HANDLE Process)`: 0 on failure.
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessId(process: Handle) -> u32 {
    or_zero(process_id(process))
}

/// `BOOL GetProcessAffinityMask(HANDLE hProcess, PDWORD_PTR
/// lpProcessAffinityMask, PDWORD_PTR lpSystemAffinityMask)` (D738): the
/// process's `PROCESS_BASIC_INFORMATION.AffinityMask` and the system's
/// `SYSTEM_BASIC_INFORMATION.ActiveProcessorsAffinityMask`. Both pointers
/// are written; a bad one faults (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessAffinityMask(
    process: Handle,
    process_mask: GuestPtr<usize>,
    system_mask: GuestPtr<usize>,
) -> u32 {
    boolean(basic(process).and_then(|b| {
        let active = active_processors()?;
        process_mask.write(b.affinity_mask as usize);
        system_mask.write(active as usize);
        Ok(())
    }))
}

/// `BOOL GetProcessTimes(HANDLE hProcess, LPFILETIME lpCreationTime,
/// LPFILETIME lpExitTime, LPFILETIME lpKernelTime, LPFILETIME lpUserTime)`
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessTimes(
    process: Handle,
    create: GuestPtr<FileTime>,
    exit: GuestPtr<FileTime>,
    kernel: GuestPtr<FileTime>,
    user: GuestPtr<FileTime>,
) -> u32 {
    let times = nt::process_information(process, nt_types::memory::PROCESS_TIMES).map_err(of_status);
    boolean(times.map(|t: KernelUserTimes| {
        for (to, ticks) in [(create, t.create_time), (exit, t.exit_time), (kernel, t.kernel_time), (user, t.user_time)]
        {
            to.write(FileTime::from_ticks(ticks as u64));
        }
    }))
}

/// Open the process `pid`.
pub(crate) fn open_process(access: u32, inherit: bool, pid: u32) -> R<Owned> {
    let mut attributes = ObjectAttributes::new(0, if inherit { nt_types::file::OBJ_INHERIT } else { 0 });
    let mut id = ClientId { unique_process: narrow(pid.into()), unique_thread: narrow(0) };
    let mut process = Handle::NULL;
    let (at, id) = (GuestPtr::of(&mut process), GuestPtr::of(&mut id));
    check(ntdll::NtOpenProcess(at, access, GuestPtr::of(&mut attributes), id))?;
    Ok(Owned::new(process))
}

/// `HANDLE OpenProcess(DWORD dwDesiredAccess, BOOL bInheritHandle, DWORD
/// dwProcessId)`: NULL on failure.
#[unsafe(no_mangle)]
pub extern "system" fn OpenProcess(access: u32, inherit: u32, pid: u32) -> Handle {
    or_null(open_process(access, inherit != 0, pid).map(Owned::into_handle))
}

// ------------------------------------------------------------ attribute lists

/// `BOOL InitializeProcThreadAttributeList(LPPROC_THREAD_ATTRIBUTE_LIST
/// lpAttributeList, DWORD dwAttributeCount, DWORD dwFlags, PSIZE_T lpSize)`
#[unsafe(no_mangle)]
pub extern "system" fn InitializeProcThreadAttributeList(
    list: GuestPtr<AttributeList>,
    count: u32,
    flags: u32,
    size: GuestPtr<usize>,
) -> u32 {
    if flags != 0 || count > MAX_ATTRIBUTES {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    let room = size.read();
    size.write(list_size(count));
    if list.is_null() || room < list_size(count) {
        return boolean(Err(Win32::INSUFFICIENT_BUFFER));
    }
    let entries = entries(list, count);
    let none = AttributeEntry { attribute: 0, size: 0, value: GuestPtr::null() };
    (0..entries.len()).for_each(|i| entries.set(i, none));
    list.write(AttributeList { capacity: count, ..Default::default() });
    1
}

/// A handle's size in this code.
const HANDLE: usize = size_of::<Handle>();

/// Does an attribute take a value of `size` bytes? `None` for one Windows
/// does not know. The sizes are those native run 51620172278 took
/// (`attr-sizes-*`, D1157), with the pointers of the caller's width.
fn attribute_fits(attribute: usize, size: usize) -> Option<bool> {
    Some(match attribute as u64 {
        cp::ATTRIBUTE_HANDLE_LIST | cp::ATTRIBUTE_JOB_LIST => size != 0 && size.is_multiple_of(HANDLE),
        cp::ATTRIBUTE_PARENT_PROCESS | cp::ATTRIBUTE_PSEUDOCONSOLE => size == HANDLE,
        // 32-bit Windows does not know it (native run 51756426351, D1260).
        cp::ATTRIBUTE_ENABLE_OPTIONAL_XSTATE_FEATURES if cfg!(target_pointer_width = "32") => return None,
        cp::ATTRIBUTE_ENABLE_OPTIONAL_XSTATE_FEATURES | cp::ATTRIBUTE_WIN32K_FILTER => size == 8,
        cp::ATTRIBUTE_ELEVATED => size == 4, // shell32's runas (D1138)
        cp::ATTRIBUTE_GROUP_AFFINITY => size == size_of::<GroupAffinity>(),
        cp::ATTRIBUTE_PREFERRED_NODE | cp::ATTRIBUTE_MACHINE_TYPE => size == 2,
        cp::ATTRIBUTE_IDEAL_PROCESSOR
        | cp::ATTRIBUTE_PROTECTION_LEVEL
        | cp::ATTRIBUTE_CHILD_PROCESS_POLICY
        | cp::ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY
        | cp::ATTRIBUTE_DESKTOP_APP_POLICY
        | cp::ATTRIBUTE_COMPONENT_FILTER => size == 4,
        cp::ATTRIBUTE_SECURITY_CAPABILITIES => size == 2 * HANDLE + 8,
        cp::ATTRIBUTE_MITIGATION_POLICY | cp::ATTRIBUTE_MITIGATION_AUDIT_POLICY => matches!(size, 4 | 8 | 16),
        cp::ATTRIBUTE_TRUSTED_APP => size != 0,
        _ => return None,
    })
}

const OBJECT_NAME_EXISTS: Win32 = Win32(698);

/// `BOOL UpdateProcThreadAttribute(LPPROC_THREAD_ATTRIBUTE_LIST
/// lpAttributeList, DWORD dwFlags, DWORD_PTR Attribute, PVOID lpValue,
/// SIZE_T cbSize, PVOID lpPreviousValue, PSIZE_T lpReturnSize)`: the size
/// checked and the value's address stored (Learn: the value must stay until
/// the list is deleted); [`attributes`] says what `CreateProcess` does with
/// it. A full list is `ERROR_GEN_FAILURE`, also for an attribute it holds
/// (observed, D1157) or of a wrong size (observed, D1260; that an unknown
/// attribute is still refused as unknown is inferred); one it holds with room for more is
/// `ERROR_OBJECT_NAME_EXISTS` (run B27). A place for the old value or for the size is
/// `ERROR_INVALID_PARAMETER`, when the list is not full (runs B27, B28).
#[unsafe(no_mangle)]
pub extern "system" fn UpdateProcThreadAttribute(
    list: GuestPtr<AttributeList>,
    flags: u32,
    attribute: usize,
    value: GuestPtr<u8>,
    size: usize,
    previous: GuestPtr<u8>,
    return_size: GuestPtr<usize>,
) -> u32 {
    boolean(if flags != 0 {
        Err(Win32::INVALID_PARAMETER)
    } else {
        let places = !previous.is_null() || !return_size.is_null();
        update(list, AttributeEntry { attribute, size, value }, places)
    })
}

/// `places`: the caller wants the old value or the size.
fn update(list: GuestPtr<AttributeList>, new: AttributeEntry, places: bool) -> R<()> {
    let head = list.read();
    let fits = attribute_fits(new.attribute, new.size).ok_or(Win32::NOT_SUPPORTED)?;
    if head.count >= head.capacity {
        return Err(GEN_FAILURE);
    }
    if places {
        return Err(Win32::INVALID_PARAMETER);
    }
    if !fits {
        let capabilities = new.attribute as u64 == cp::ATTRIBUTE_SECURITY_CAPABILITIES;
        return Err(if capabilities { Win32::INVALID_PARAMETER } else { BAD_LENGTH });
    }
    let entries = entries(list, head.capacity);
    if entries.iter().take(head.count as usize).any(|entry| entry.attribute == new.attribute) {
        return Err(OBJECT_NAME_EXISTS);
    }
    // The entry first, then the count that publishes it.
    entries.set(head.count as usize, new);
    field!(list, AttributeList.count).write(head.count + 1);
    Ok(())
}

/// `void DeleteProcThreadAttributeList(LPPROC_THREAD_ATTRIBUTE_LIST
/// lpAttributeList)`: nothing to free.
#[unsafe(no_mangle)]
pub extern "system" fn DeleteProcThreadAttributeList(_list: GuestPtr<AttributeList>) {}
