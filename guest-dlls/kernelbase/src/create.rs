//! `CreateProcess` and the process identity functions (M9 Task 14, D278):
//! the Win32 side. Name resolution, the command line, the environment block,
//! the current directory, `STARTUPINFO` and attribute lists are done here;
//! the runtime launches the child through the private `MinwineCreateProcess`
//! call (`nt_types::create_process::CreateProcessRequest`, D701).

use guest_common::field;
use guest_common::ptr::{
    self, GuestPtr, addr_of, read_ptr, read_u16, read_u32, read_u64, write_ptr, write_u32, write_u64,
};
use nt_types::abi::{
    ClientId, GroupAffinity, KernelUserTimes, ProcessBasicInformation, ProcessInformation, StartupInfoExW,
    StartupInfoW, SystemBasicInformation,
};
use nt_types::create_process::{self as cp, CreateProcessRequest};
use nt_types::{Handle, NtStatus, RawCall, Sysno};

use crate::base::{self, ObjectAttributes, TRUE, Wide, err, fail};
use crate::imports::{self, HeapBlock};
use nt_types::{Ptr, SPtr};

nt_types::abi_struct! {
    #[layout(size = 24, no_padding)]
    /// `PROC_THREAD_ATTRIBUTE_LIST`, our opaque layout (D278): this 24-byte
    /// header, then an [`AttributeEntry`] per attribute. The sizes are those
    /// `InitializeProcThreadAttributeList` reports on Windows x64, which a
    /// program sees through `lpSize` (D688 rule 3). The program allocates the
    /// list, so it is only ever reached through a `GuestPtr` (rule 1).
    #[repr(C)]
    struct AttributeList {
        _flags: u32 = 0,
        capacity: u32 = 4,
        count: u32 = 8,
        _reserved0: u32 = 12,
        _reserved1: u64 = 16,
    }
}

nt_types::abi_struct! {
    #[layout(size = 24, no_padding)]
    /// One attribute: its id, its value's size and the value's address.
    #[repr(C)]
    struct AttributeEntry {
        attribute: u64 = 0,
        size: u64 = 8,
        value: u64 = 16,
    }
}

/// Windows refuses more attributes (`PROC_THREAD_ATTRIBUTE_*` has fewer
/// kinds).
const MAX_ATTRIBUTES: u32 = 30;

/// The bytes a list of `count` attributes takes.
const fn list_size(count: u32) -> u64 {
    (size_of::<AttributeList>() + size_of::<AttributeEntry>() * count as usize) as u64
}

/// The `i`th entry of `list`, after its header.
fn entry(list: GuestPtr<AttributeList>, i: u32) -> GuestPtr<AttributeEntry> {
    list.add(1).cast::<AttributeEntry>().add(i as usize)
}

const ERROR_BAD_LENGTH: u32 = 24;

/// A growing UTF-16 buffer on the process heap.
struct Units {
    block: Option<HeapBlock>,
    len: usize,
    cap: usize,
}

impl Units {
    fn new() -> Units {
        Units { block: None, len: 0, cap: 0 }
    }

    fn push(&mut self, u: u16) -> bool {
        if self.len == self.cap {
            let cap = (self.cap * 2).max(64);
            let Some(b) = HeapBlock::new(2 * cap as u64) else { return false };
            if let Some(old) = &self.block {
                ptr::copy(b.addr(), old.addr(), 2 * self.len as u64);
            }
            self.block = Some(b);
            self.cap = cap;
        }
        GuestPtr::<u16>::new(self.ptr()).add(self.len).write(u);
        self.len += 1;
        true
    }

    fn extend_from(&mut self, src: u64, n: usize) -> bool {
        (0..n).all(|i| self.push(GuestPtr::<u16>::new(src).add(i).read()))
    }

    fn ptr(&self) -> u64 {
        self.block.as_ref().map_or(0, |b| b.addr())
    }
}

fn is_space(c: u16) -> bool {
    c == b' ' as u16 || c == b'\t' as u16
}

/// `SearchPathW(NULL, name, ".exe")` (the unsafe mode's) into `out` (32,768 units): the full
/// path's length, or 0.
fn search(name: u64, out: u64) -> u32 {
    let found =
        crate::text::Text::new(GuestPtr::<u16>::new(name)).and_then(|name| crate::search::program(name.units()));
    let room = guest_common::ptr::GuestSlice::new(GuestPtr::<u16>::new(out), 32768);
    let n = crate::answer::or_zero(found.and_then(|path| crate::text::answer(path.units(), room)));
    if n >= 32768 { 0 } else { n }
}

/// The module to run when `lpApplicationName` is NULL (D278): the first
/// token of the command line, quoted or each longer prefix ending before a
/// white space, searched with `.exe`. The full path's length in `out`. An
/// empty command line is `ERROR_INVALID_PARAMETER` (observed through
/// `WinExec`, D1157).
fn module_of_command_line(cmd: u64, out: u64) -> Result<u32, u32> {
    let n = ptr::wcslen(cmd);
    if n == 0 {
        return Err(err::INVALID_PARAMETER);
    }
    let Some(name) = HeapBlock::new(2 * (n as u64 + 1)) else { return Err(err::NOT_ENOUGH_MEMORY) };
    let try_prefix = |from: usize, to: usize| -> u32 {
        ptr::copy(name.addr(), cmd + 2 * from as u64, 2 * (to - from) as u64);
        GuestPtr::<u16>::new(name.addr()).add(to - from).write(0);
        if to == from { 0 } else { search(name.addr(), out) }
    };
    if read_u16(cmd) == b'"' as u16 {
        let end = (1..n).find(|&i| GuestPtr::<u16>::new(cmd).add(i).read() == b'"' as u16).unwrap_or(n);
        return match try_prefix(1, end) {
            0 => Err(err::FILE_NOT_FOUND),
            len => Ok(len),
        };
    }
    // Each white space ends a candidate; the whole line is the last.
    let mut at = 0;
    while at < n {
        let c = GuestPtr::<u16>::new(cmd).add(at).read();
        if is_space(c) && at > 0 {
            let len = try_prefix(0, at);
            if len != 0 {
                return Ok(len);
            }
        }
        at += 1;
    }
    match try_prefix(0, n) {
        0 => Err(err::FILE_NOT_FOUND),
        len => Ok(len),
    }
}

/// Copy an environment block (D278): NULL is this process's; else up to its
/// double NUL, UTF-16 with `CREATE_UNICODE_ENVIRONMENT`, else code page 1252.
fn environment(env: u64, unicode: bool) -> Option<Units> {
    let mut u = Units::new();
    if env == 0 {
        let lock = crate::nt::PebLock::take();
        let block = crate::env::block(&lock);
        return u.extend_from(block.ptr().addr(), block.len()).then_some(u);
    }
    if unicode {
        let mut i = 0usize;
        let units = GuestPtr::<u16>::new(env);
        while units.add(i).read() != 0 || units.add(i + 1).read() != 0 {
            i += 1;
        }
        return u.extend_from(env, i + 2).then_some(u);
    }
    let mut i = 0usize;
    let bytes = GuestPtr::<u8>::new(env);
    while bytes.add(i).read() != 0 || bytes.add(i + 1).read() != 0 {
        i += 1;
    }
    let mut ok = true;
    crate::ansi::decode(env, i + 2, |w| ok &= u.push(w));
    ok.then_some(u)
}

/// Is `p` an existing directory?
fn is_directory(p: u64) -> bool {
    let a = crate::fileops::GetFileAttributesW(GuestPtr::new(p));
    a != u32::MAX && a & nt_types::file::attribute::DIRECTORY != 0
}

/// The attributes `CreateProcess` takes from a list: the
/// `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` (D278), the
/// `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`'s `HPCON` (its value is the
/// `HPCON` itself, D655 item 4), and the parent process and the job list
/// (D1110), each `None` if absent, and whether shell32 asks for an elevated
/// child (D1138).
#[derive(Default)]
struct Attributes {
    handles: Option<(u64, u32)>,
    pseudoconsole: Option<u64>,
    parent: Option<u64>,
    jobs: Option<(u64, u32)>,
    elevated: bool,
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
/// - the machine is 0 or that of the `image` (a full path);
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
fn attributes(list: GuestPtr<AttributeList>, creation: u32, image: u64) -> Result<Attributes, u32> {
    const EXE_MACHINE_TYPE_MISMATCH: u32 = 216;
    let mut found = Attributes::default();
    if list.is_null() {
        return Ok(found);
    }
    for i in 0..field!(list, AttributeList.count).read() {
        let e = entry(list, i);
        let value = field!(e, AttributeEntry.value).read();
        let size = field!(e, AttributeEntry.size).read();
        let handles = Some((value, (size / HANDLE) as u32));
        let ok = match field!(e, AttributeEntry.attribute).read() {
            cp::ATTRIBUTE_HANDLE_LIST => {
                found.handles = handles;
                true
            }
            cp::ATTRIBUTE_ELEVATED => {
                found.elevated = true;
                true
            }
            cp::ATTRIBUTE_JOB_LIST => {
                found.jobs = handles;
                true
            }
            cp::ATTRIBUTE_PSEUDOCONSOLE => {
                found.pseudoconsole = Some(value);
                true
            }
            cp::ATTRIBUTE_PARENT_PROCESS => {
                let parent = nt_types::wide_s(GuestPtr::<nt_types::SPtr>::new(value).read());
                // 32-bit Windows does not know a pseudo handle here (native
                // run 51756426351, `attr-parent-self`, D1260).
                if cfg!(target_pointer_width = "32") && (parent as i64) < 0 {
                    return Err(err::INVALID_HANDLE);
                }
                found.parent = Some(parent);
                true
            }
            cp::ATTRIBUTE_MACHINE_TYPE => {
                let machine = read_u16(value);
                // A file that has no machine fails later, with its own error.
                if machine != 0 && crate::procinfo::file_machine(image).is_ok_and(|m| m != machine) {
                    return Err(EXE_MACHINE_TYPE_MISMATCH);
                }
                true
            }
            cp::ATTRIBUTE_PREFERRED_NODE => {
                let mut mask = GroupAffinity::default();
                crate::cpu::GetNumaNodeProcessorMaskEx(read_u16(value), nt_types::narrow(addr_of(&mut mask))) != 0
            }
            // GROUP_AFFINITY: the mask, then the group and three words 0.
            cp::ATTRIBUTE_GROUP_AFFINITY => {
                let (a, active) = (GuestPtr::<GroupAffinity>::new(value), active_processors()?);
                let mask = nt_types::wide(field!(a, GroupAffinity.mask).read());
                let words = field!(a, GroupAffinity.group).read()
                    | field!(a, GroupAffinity.reserved0).read()
                    | field!(a, GroupAffinity.reserved1).read()
                    | field!(a, GroupAffinity.reserved2).read();
                words == 0 && mask != 0 && mask & !active == 0
            }
            // PROCESSOR_NUMBER: the group, the number, a byte 0.
            cp::ATTRIBUTE_IDEAL_PROCESSOR => {
                let (n, active) = (read_u32(value), active_processors()?);
                n & 0xFF00_FFFF == 0 && active.checked_shr(n >> 16).is_some_and(|m| m & 1 != 0)
            }
            cp::ATTRIBUTE_MITIGATION_POLICY => {
                let valid = crate::mitigation::OPTIONS;
                policy_words(value, size).iter().zip(valid).all(|(given, valid)| given & !valid == 0)
            }
            cp::ATTRIBUTE_MITIGATION_AUDIT_POLICY => policy_words(value, size)[0] & 0xFF == 0,
            cp::ATTRIBUTE_CHILD_PROCESS_POLICY
            | cp::ATTRIBUTE_DESKTOP_APP_POLICY
            | cp::ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY
            | cp::ATTRIBUTE_WIN32K_FILTER
            | cp::ATTRIBUTE_COMPONENT_FILTER => true,
            // A protected process is refused with its creation flag.
            cp::ATTRIBUTE_PROTECTION_LEVEL => creation & cp::CREATE_PROTECTED_PROCESS != 0,
            cp::ATTRIBUTE_ENABLE_OPTIONAL_XSTATE_FEATURES => false,
            // SECURITY_CAPABILITIES.AppContainerSid.
            cp::ATTRIBUTE_SECURITY_CAPABILITIES if read_ptr(value) == 0 => false,
            _ => return Err(err::NOT_SUPPORTED),
        };
        if !ok {
            return Err(err::INVALID_PARAMETER);
        }
    }
    Ok(found)
}

/// A mitigation policy of 4, 8 or 16 bytes as two words.
fn policy_words(value: u64, size: u64) -> [u64; 2] {
    match size {
        4 => [u64::from(read_u32(value)), 0],
        8 => [read_u64(value), 0],
        _ => [read_u64(value), GuestPtr::<u64>::new(value).add(1).read()],
    }
}

/// A list of `HANDLE`s as the request has it, of 8-byte handles whatever the
/// caller's are: its address, its count and the block it was widened into.
/// The runtime refuses a list that is too long (D278).
#[allow(clippy::type_complexity)]
fn wide_handles(list: Option<(u64, u32)>) -> Result<Option<(u64, u32, Option<HeapBlock>)>, u32> {
    let Some((handles, count)) = list else { return Ok(None) };
    if HANDLE == 8 || handles == 0 || count > cp::MAX_HANDLES {
        return Ok(Some((handles, count, None)));
    }
    let Some(block) = HeapBlock::new(8 * u64::from(count).max(1)) else { return Err(err::NOT_ENOUGH_MEMORY) };
    for i in 0..count as usize {
        let h = GuestPtr::<SPtr>::new(handles).add(i).read();
        GuestPtr::<u64>::new(block.addr()).add(i).write(nt_types::wide_s(h));
    }
    Ok(Some((block.addr(), count, Some(block))))
}

/// The mask of the system's processors.
fn active_processors() -> Result<u64, u32> {
    let mut b = SystemBasicInformation::default();
    let s = imports::NtQuerySystemInformation(0, addr_of(&mut b), size_of::<SystemBasicInformation>() as u32, 0);
    if NtStatus(s).is_success() {
        Ok(nt_types::wide(b.active_processors_affinity_mask))
    } else {
        Err(imports::RtlNtStatusToDosError(s))
    }
}

#[allow(clippy::too_many_arguments)]
fn create(
    app: u64,
    cmd: u64,
    process_attributes: u64,
    thread_attributes: u64,
    inherit: u32,
    flags: u32,
    env: u64,
    cwd: u64,
    si: u64,
    pi: u64,
) -> Result<(), u32> {
    if si == 0 || pi == 0 {
        return Err(err::NOACCESS);
    }
    if app == 0 && cmd == 0 {
        return Err(err::INVALID_PARAMETER);
    }
    let Some(image) = HeapBlock::new(2 * 32768) else { return Err(err::NOT_ENOUGH_MEMORY) };
    let image_len = if app != 0 {
        // As given, completed from the current directory; no search, no
        // default extension.
        match crate::fileops::GetFullPathNameW(GuestPtr::new(app), 32768, GuestPtr::new(image.addr()), GuestPtr::null())
        {
            0 => return Err(ptr::last_error()),
            n if n >= 32768 => return Err(err::FILENAME_EXCED_RANGE),
            n => n,
        }
    } else {
        module_of_command_line(cmd, image.addr())?
    };
    // The command line: as given, else the application name.
    let mut line = Units::new();
    let src = if cmd != 0 { cmd } else { app };
    if !line.extend_from(src, ptr::wcslen(src)) {
        return Err(err::NOT_ENOUGH_MEMORY);
    }
    let block = environment(env, flags & cp::CREATE_UNICODE_ENVIRONMENT != 0).ok_or(err::NOT_ENOUGH_MEMORY)?;
    // The current directory: a full path with a trailing backslash.
    let Some(dir) = HeapBlock::new(2 * 32770) else { return Err(err::NOT_ENOUGH_MEMORY) };
    let mut dir_len = if cwd != 0 {
        if !is_directory(cwd) {
            return Err(267); // ERROR_DIRECTORY
        }
        crate::fileops::GetFullPathNameW(GuestPtr::new(cwd), 32768, GuestPtr::new(dir.addr()), GuestPtr::null())
    } else {
        crate::fileops::GetCurrentDirectoryW(32768, GuestPtr::new(dir.addr()))
    } as usize;
    if dir_len == 0 || dir_len >= 32768 {
        return Err(267);
    }
    if GuestPtr::<u16>::new(dir.addr()).add(dir_len - 1).read() != b'\\' as u16 {
        GuestPtr::<u16>::new(dir.addr()).add(dir_len).write(b'\\' as u16);
        dir_len += 1;
    }
    // STARTUPINFO(EX): only the members below are read, each as needed.
    let si = GuestPtr::<StartupInfoW>::new(si);
    let si_flags = field!(si, StartupInfoW.flags).read();
    let attribute_list = if flags & cp::EXTENDED_STARTUPINFO_PRESENT != 0 {
        if field!(si, StartupInfoW.cb).read() < size_of::<StartupInfoExW>() as u32 {
            return Err(err::INVALID_PARAMETER);
        }
        GuestPtr::new(nt_types::wide(field!(si.cast::<StartupInfoExW>(), StartupInfoExW.attribute_list).read()))
    } else {
        GuestPtr::null()
    };
    let attributes = attributes(attribute_list, flags, image.addr())?;
    // The request (D701): built whole on this stack, every field not set
    // here zero.
    let mut req = CreateProcessRequest::default();
    let mut fl = 0;
    if inherit != 0 {
        fl |= cp::FLAG_INHERIT_HANDLES;
    }
    if base::inherit(process_attributes) != 0 {
        fl |= cp::FLAG_INHERIT_PROCESS_HANDLE;
    }
    if base::inherit(thread_attributes) != 0 {
        fl |= cp::FLAG_INHERIT_THREAD_HANDLE;
    }
    if attributes.elevated {
        fl |= cp::FLAG_ELEVATED;
    }
    // The calling thread's debug object (D1326).
    if flags & (cp::DEBUG_PROCESS | cp::DEBUG_ONLY_THIS_PROCESS) != 0 {
        fl |= cp::FLAG_DEBUG_OBJECT;
        req.debug_object = crate::debug::connect()?;
    }
    // Kept until the call: a 32-bit caller's lists, widened.
    let (handles, jobs) = (wide_handles(attributes.handles)?, wide_handles(attributes.jobs)?);
    if let Some((handles, count, _)) = handles {
        fl |= cp::FLAG_HANDLE_LIST;
        req.handle_list = handles;
        req.handle_count = count;
    }
    if let Some(hpc) = attributes.pseudoconsole {
        fl |= cp::FLAG_PSEUDOCONSOLE;
        req.pseudoconsole = hpc;
    }
    if let Some(parent) = attributes.parent {
        fl |= cp::FLAG_PARENT_PROCESS;
        req.parent_process = parent;
    }
    if let Some((jobs, count, _)) = jobs {
        fl |= cp::FLAG_JOB_LIST;
        req.job_list = jobs;
        req.job_count = count;
    }
    // The C runtime's data (D674 item 7): cbReserved2 bytes at lpReserved2,
    // which the child finds in its RuntimeData. Microsoft documents both as
    // reserved, 0 and NULL; a count without a buffer, or a buffer without a
    // count, passes nothing.
    let (cb_reserved2, lp_reserved2) =
        (field!(si, StartupInfoW.cb_reserved2).read(), field!(si, StartupInfoW.reserved2).read());
    if cb_reserved2 != 0 && lp_reserved2 != 0 {
        fl |= cp::FLAG_RUNTIME_DATA;
        req.runtime_data = nt_types::wide(lp_reserved2);
        req.runtime_data_len = u32::from(cb_reserved2);
    }
    req.image = image.addr();
    req.image_len = image_len;
    req.creation_flags = flags;
    req.command_line = line.ptr();
    req.command_line_len = line.len as u32;
    req.startup_flags = si_flags;
    if si_flags & cp::STARTF_USESHOWWINDOW != 0 {
        req.show_window = u32::from(field!(si, StartupInfoW.show_window).read());
    }
    req.environment = block.ptr();
    req.environment_len = block.len as u32;
    req.flags = fl;
    req.current_directory = dir.addr();
    req.current_directory_len = dir_len as u32;
    // The standard handles: STARTUPINFO's with STARTF_USESTDHANDLES, else
    // the creator's current ones (what GetStdHandle returns, after any
    // SetStdHandle). The runtime decides what the child gets (D328).
    let given =
        [field!(si, StartupInfoW.std_input), field!(si, StartupInfoW.std_output), field!(si, StartupInfoW.std_error)];
    for (slot, (which, given)) in
        req.std_handles.iter_mut().zip([0xFFFF_FFF6u32, 0xFFFF_FFF5, 0xFFFF_FFF4].into_iter().zip(given))
    {
        *slot = if si_flags & cp::STARTF_USESTDHANDLES != 0 {
            nt_types::wide(given.read())
        } else {
            base::std_handle_slot(which).map_or(0, |slot| nt_types::wide(slot.read()))
        };
    }
    // The runtime writes the outputs into the block: read them back through
    // its address only.
    let r = GuestPtr::<CreateProcessRequest>::new(addr_of(&mut req));
    let status = ptr::gate_call(&RawCall::new(Sysno::MinwineCreateProcess, &[r.addr()]));
    drop((handles, jobs));
    if !status.is_success() {
        return Err(imports::RtlNtStatusToDosError(status.to_raw()));
    }
    // PROCESS_INFORMATION: all 24 bytes, as before.
    GuestPtr::<ProcessInformation>::new(pi).write(ProcessInformation {
        process: nt_types::narrow(field!(r, CreateProcessRequest.process_handle).read()),
        thread: nt_types::narrow(field!(r, CreateProcessRequest.thread_handle).read()),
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
    app: Ptr,
    cmd: Ptr,
    pa: Ptr,
    ta: Ptr,
    inherit: u32,
    flags: u32,
    env: Ptr,
    cwd: Ptr,
    si: Ptr,
    pi: Ptr,
) -> u32 {
    let app = nt_types::wide(app);
    let cmd = nt_types::wide(cmd);
    let pa = nt_types::wide(pa);
    let ta = nt_types::wide(ta);
    let env = nt_types::wide(env);
    let cwd = nt_types::wide(cwd);
    let si = nt_types::wide(si);
    let pi = nt_types::wide(pi);
    match create(app, cmd, pa, ta, inherit, flags, env, cwd, si, pi) {
        Ok(()) => TRUE,
        Err(e) => fail(e),
    }
}

/// `BOOL CreateProcessA(...)`: the strings in code page 1252; the
/// environment block stays as `CREATE_UNICODE_ENVIRONMENT` says.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateProcessA(
    app: Ptr,
    cmd: Ptr,
    pa: Ptr,
    ta: Ptr,
    inherit: u32,
    flags: u32,
    env: Ptr,
    cwd: Ptr,
    si: Ptr,
    pi: Ptr,
) -> u32 {
    let app = nt_types::wide(app);
    let cmd = nt_types::wide(cmd);
    let pa = nt_types::wide(pa);
    let ta = nt_types::wide(ta);
    let env = nt_types::wide(env);
    let cwd = nt_types::wide(cwd);
    let si = nt_types::wide(si);
    let pi = nt_types::wide(pi);
    let (Some(a), Some(c), Some(d)) = (Wide::from_ansi(app), Wide::from_ansi(cmd), Wide::from_ansi(cwd)) else {
        return fail(err::NOT_ENOUGH_MEMORY);
    };
    // STARTUPINFOA has the same layout; only its flags, handles, C runtime
    // data and attribute list are read.
    CreateProcessW(
        nt_types::narrow(a.ptr()),
        nt_types::narrow(c.ptr()),
        nt_types::narrow(pa),
        nt_types::narrow(ta),
        inherit,
        flags,
        nt_types::narrow(env),
        nt_types::narrow(d.ptr()),
        nt_types::narrow(si),
        nt_types::narrow(pi),
    )
}

/// `BOOL CreateProcessInternalW(HANDLE hUserToken, ..., PHANDLE
/// hRestrictedUserToken)`: `CreateProcessW` without a token.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateProcessInternalW(
    token: SPtr,
    app: Ptr,
    cmd: Ptr,
    pa: Ptr,
    ta: Ptr,
    inherit: u32,
    flags: u32,
    env: Ptr,
    cwd: Ptr,
    si: Ptr,
    pi: Ptr,
    new_token: Ptr,
) -> u32 {
    let token = nt_types::wide_s(token);
    let app = nt_types::wide(app);
    let cmd = nt_types::wide(cmd);
    let pa = nt_types::wide(pa);
    let ta = nt_types::wide(ta);
    let env = nt_types::wide(env);
    let cwd = nt_types::wide(cwd);
    let si = nt_types::wide(si);
    let pi = nt_types::wide(pi);
    let new_token = nt_types::wide(new_token);
    if token != 0 || new_token != 0 {
        return fail(err::NOT_SUPPORTED);
    }
    CreateProcessW(
        nt_types::narrow(app),
        nt_types::narrow(cmd),
        nt_types::narrow(pa),
        nt_types::narrow(ta),
        inherit,
        flags,
        nt_types::narrow(env),
        nt_types::narrow(cwd),
        nt_types::narrow(si),
        nt_types::narrow(pi),
    )
}

/// `PROCESS_BASIC_INFORMATION` of `h`, or the error.
fn basic(h: u64) -> Result<ProcessBasicInformation, u32> {
    let mut pbi = ProcessBasicInformation::default();
    let size = size_of::<ProcessBasicInformation>() as u32;
    let s = imports::NtQueryInformationProcess(h, 0, addr_of(&mut pbi), size, 0);
    if NtStatus(s).is_success() { Ok(pbi) } else { Err(imports::RtlNtStatusToDosError(s)) }
}

// ---------------------------------------------------------------------------
// Priority classes (D798 item 2).

/// `IDLE_`, `BELOW_NORMAL_`, `NORMAL_`, `ABOVE_NORMAL_`, `HIGH_` and
/// `REALTIME_PRIORITY_CLASS`, and `PROCESS_MODE_BACKGROUND_BEGIN`/`END`.
const IDLE_PRIORITY_CLASS: u32 = 0x40;
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;
const NORMAL_PRIORITY_CLASS: u32 = 0x20;
const ABOVE_NORMAL_PRIORITY_CLASS: u32 = 0x8000;
const HIGH_PRIORITY_CLASS: u32 = 0x80;
const REALTIME_PRIORITY_CLASS: u32 = 0x100;
const PROCESS_MODE_BACKGROUND_BEGIN: u32 = 0x0010_0000;
const PROCESS_MODE_BACKGROUND_END: u32 = 0x0020_0000;
/// `ERROR_INVALID_PARAMETER`, `ERROR_NOT_SUPPORTED`,
/// `ERROR_PROCESS_MODE_ALREADY_BACKGROUND`, `ERROR_PROCESS_MODE_NOT_BACKGROUND`.
const INVALID_PARAMETER: u32 = 87;
const NOT_SUPPORTED: u32 = 50;
const PROCESS_MODE_ALREADY_BACKGROUND: u32 = 402;
const PROCESS_MODE_NOT_BACKGROUND: u32 = 403;

/// This process's priority class, and whether it is in background mode.
static PRIORITY_CLASS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(NORMAL_PRIORITY_CLASS);
static BACKGROUND: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Is `h` this process: its pseudo handle, or a handle whose process id is
/// its own? `Err` is the query's error.
fn is_current_process(h: u64) -> Result<bool, u32> {
    if h == Handle::CURRENT_PROCESS.0 {
        return Ok(true);
    }
    Ok(basic(h)?.unique_process_id == nt_types::narrow(u64::from(crate::process::GetCurrentProcessId())))
}

/// `BOOL SetPriorityClass(HANDLE hProcess, DWORD dwPriorityClass)` (D798
/// item 2): one of Learn's six classes, or the background mode's begin or
/// end on this process (Learn: `ERROR_PROCESS_MODE_ALREADY_BACKGROUND` and
/// `ERROR_PROCESS_MODE_NOT_BACKGROUND`, and only the current process).
/// Anything else is `ERROR_INVALID_PARAMETER` (inferred). The class is
/// recorded for this process and read back by `GetPriorityClass`; nothing
/// changes in the host's scheduling (`limit priority-class-not-applied`).
/// `REALTIME_PRIORITY_CLASS` is recorded as `HIGH_PRIORITY_CLASS`: the
/// standard user's token has no `SeIncreaseBasePriorityPrivilege` (D798
/// item 5), and Windows then sets the high class (inferred, not observed).
/// Another process is `ERROR_NOT_SUPPORTED` (`limit priority-class-other`).
#[unsafe(no_mangle)]
pub extern "system" fn SetPriorityClass(process: SPtr, class: u32) -> u32 {
    let process = nt_types::wide_s(process);
    use core::sync::atomic::Ordering::Relaxed;
    let recorded = match class {
        IDLE_PRIORITY_CLASS
        | BELOW_NORMAL_PRIORITY_CLASS
        | NORMAL_PRIORITY_CLASS
        | ABOVE_NORMAL_PRIORITY_CLASS
        | HIGH_PRIORITY_CLASS => Some(class),
        REALTIME_PRIORITY_CLASS => Some(HIGH_PRIORITY_CLASS),
        PROCESS_MODE_BACKGROUND_BEGIN | PROCESS_MODE_BACKGROUND_END => None,
        _ => return fail(INVALID_PARAMETER),
    };
    match is_current_process(process) {
        Err(e) => return fail(e),
        Ok(false) if recorded.is_none() => return fail(INVALID_PARAMETER),
        Ok(false) => return fail(NOT_SUPPORTED),
        Ok(true) => {}
    }
    match recorded {
        Some(c) => PRIORITY_CLASS.store(c, Relaxed),
        None => {
            let begin = class == PROCESS_MODE_BACKGROUND_BEGIN;
            if BACKGROUND.swap(begin, Relaxed) == begin {
                return fail(if begin { PROCESS_MODE_ALREADY_BACKGROUND } else { PROCESS_MODE_NOT_BACKGROUND });
            }
        }
    }
    TRUE
}

/// `DWORD GetPriorityClass(HANDLE hProcess)` (D798 item 2): this process's
/// class as last set (`NORMAL_PRIORITY_CLASS` at start, Learn's default),
/// never the background mode (inferred); another process's is
/// `NORMAL_PRIORITY_CLASS` (inferred: minwine does not keep a child's
/// creation class, `limit priority-class-other`). A handle the query
/// refuses is 0 with its error (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetPriorityClass(process: SPtr) -> u32 {
    let process = nt_types::wide_s(process);
    match is_current_process(process) {
        Ok(true) => PRIORITY_CLASS.load(core::sync::atomic::Ordering::Relaxed),
        Ok(false) => NORMAL_PRIORITY_CLASS,
        Err(e) => {
            base::set_error(e);
            0
        }
    }
}

/// `BOOL GetExitCodeProcess(HANDLE hProcess, LPDWORD lpExitCode)`:
/// `STILL_ACTIVE` (259) while it runs.
#[unsafe(no_mangle)]
pub extern "system" fn GetExitCodeProcess(h: SPtr, code: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let code = nt_types::wide(code);
    match basic(h) {
        Ok(pbi) => {
            write_u32(code, pbi.exit_status);
            TRUE
        }
        Err(e) => fail(e),
    }
}

/// `DWORD GetProcessId(HANDLE Process)`: 0 on failure.
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessId(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    match basic(h) {
        Ok(pbi) => nt_types::wide(pbi.unique_process_id) as u32,
        Err(e) => {
            base::set_error(e);
            0
        }
    }
}

/// `BOOL GetProcessAffinityMask(HANDLE hProcess, PDWORD_PTR
/// lpProcessAffinityMask, PDWORD_PTR lpSystemAffinityMask)` (D738): the
/// process's `PROCESS_BASIC_INFORMATION.AffinityMask` and the system's
/// `SYSTEM_BASIC_INFORMATION.ActiveProcessorsAffinityMask`. Both pointers
/// are written; a bad one faults (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessAffinityMask(h: SPtr, process_mask: Ptr, system_mask: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let process_mask = nt_types::wide(process_mask);
    let system_mask = nt_types::wide(system_mask);
    let pbi = match basic(h) {
        Ok(pbi) => pbi,
        Err(e) => return fail(e),
    };
    let mut sbi = SystemBasicInformation::default();
    let size = size_of::<SystemBasicInformation>() as u32;
    let s = imports::NtQuerySystemInformation(0, addr_of(&mut sbi), size, 0);
    if !NtStatus(s).is_success() {
        return fail(imports::RtlNtStatusToDosError(s));
    }
    write_ptr(process_mask, nt_types::wide(pbi.affinity_mask));
    write_ptr(system_mask, nt_types::wide(sbi.active_processors_affinity_mask));
    TRUE
}

/// `BOOL GetProcessTimes(HANDLE hProcess, LPFILETIME lpCreationTime,
/// LPFILETIME lpExitTime, LPFILETIME lpKernelTime, LPFILETIME lpUserTime)`
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessTimes(h: SPtr, create: Ptr, exit: Ptr, kernel: Ptr, user: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let create = nt_types::wide(create);
    let exit = nt_types::wide(exit);
    let kernel = nt_types::wide(kernel);
    let user = nt_types::wide(user);
    let mut t = KernelUserTimes::default();
    let size = size_of::<KernelUserTimes>() as u32;
    let s = imports::NtQueryInformationProcess(h, nt_types::memory::PROCESS_TIMES, addr_of(&mut t), size, 0);
    if !NtStatus(s).is_success() {
        return fail(imports::RtlNtStatusToDosError(s));
    }
    for (out, v) in
        [create, exit, kernel, user].into_iter().zip([t.create_time, t.exit_time, t.kernel_time, t.user_time])
    {
        write_u64(out, v as u64);
    }
    TRUE
}

/// `HANDLE OpenProcess(DWORD dwDesiredAccess, BOOL bInheritHandle, DWORD
/// dwProcessId)`: NULL on failure.
#[unsafe(no_mangle)]
pub extern "system" fn OpenProcess(access: u32, inherit: u32, pid: u32) -> u64 {
    let mut oa = ObjectAttributes::new(0, 0);
    if inherit != 0 {
        oa.attributes = nt_types::file::OBJ_INHERIT;
    }
    let mut cid = ClientId { unique_process: pid as _, unique_thread: 0 };
    let mut h = 0u64;
    let s = imports::NtOpenProcess(addr_of(&mut h), access, addr_of(&mut oa), addr_of(&mut cid));
    if NtStatus(s).is_success() {
        h
    } else {
        base::set_error(imports::RtlNtStatusToDosError(s));
        Handle::NULL.0
    }
}

/// `BOOL InitializeProcThreadAttributeList(LPPROC_THREAD_ATTRIBUTE_LIST
/// lpAttributeList, DWORD dwAttributeCount, DWORD dwFlags, PSIZE_T lpSize)`
#[unsafe(no_mangle)]
pub extern "system" fn InitializeProcThreadAttributeList(list: Ptr, count: u32, flags: u32, size: Ptr) -> u32 {
    let list = nt_types::wide(list);
    let size = nt_types::wide(size);
    if flags != 0 || count > MAX_ATTRIBUTES || size == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let needed = list_size(count);
    if list == 0 || read_ptr(size) < needed {
        write_ptr(size, needed);
        return fail(err::INSUFFICIENT_BUFFER);
    }
    ptr::fill(list, needed, 0);
    field!(GuestPtr::<AttributeList>::new(list), AttributeList.capacity).write(count);
    write_ptr(size, needed);
    TRUE
}

/// A handle's size in this code.
const HANDLE: u64 = ptr::PTR_BYTES;

/// Does an attribute take a value of `size` bytes? `None` for one Windows
/// does not know. The sizes are those native run 51620172278 took
/// (`attr-sizes-*`, D1157), with the pointers of the caller's width.
fn attribute_fits(attribute: u64, size: u64) -> Option<bool> {
    Some(match attribute {
        cp::ATTRIBUTE_HANDLE_LIST | cp::ATTRIBUTE_JOB_LIST => size != 0 && size.is_multiple_of(HANDLE),
        cp::ATTRIBUTE_PARENT_PROCESS | cp::ATTRIBUTE_PSEUDOCONSOLE => size == HANDLE,
        // 32-bit Windows does not know it (native run 51756426351, D1260).
        cp::ATTRIBUTE_ENABLE_OPTIONAL_XSTATE_FEATURES if cfg!(target_pointer_width = "32") => return None,
        cp::ATTRIBUTE_ENABLE_OPTIONAL_XSTATE_FEATURES | cp::ATTRIBUTE_WIN32K_FILTER => size == 8,
        cp::ATTRIBUTE_ELEVATED => size == 4, // shell32's runas (D1138)
        cp::ATTRIBUTE_GROUP_AFFINITY => size == size_of::<nt_types::abi::GroupAffinity>() as u64,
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

/// `ERROR_OBJECT_NAME_EXISTS`, `ERROR_GEN_FAILURE`.
const ERROR_OBJECT_NAME_EXISTS: u32 = 698;
const ERROR_GEN_FAILURE: u32 = 31;

/// `BOOL UpdateProcThreadAttribute(LPPROC_THREAD_ATTRIBUTE_LIST
/// lpAttributeList, DWORD dwFlags, DWORD_PTR Attribute, PVOID lpValue,
/// SIZE_T cbSize, PVOID lpPreviousValue, PSIZE_T lpReturnSize)`: the size
/// checked and the value's address stored (Learn: the value must stay until
/// the list is deleted); [`attributes`] says what `CreateProcess` does with
/// it. A full list is `ERROR_GEN_FAILURE`, also for an attribute it holds
/// (observed, D1157) or of a wrong size (observed, D1260; that an unknown
/// attribute is still refused as unknown is inferred); one it holds with room for more is
/// `ERROR_OBJECT_NAME_EXISTS` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn UpdateProcThreadAttribute(
    list: Ptr,
    flags: u32,
    attribute: Ptr,
    value: Ptr,
    size: Ptr,
    previous: Ptr,
    return_size: Ptr,
) -> u32 {
    let list = nt_types::wide(list);
    let attribute = nt_types::wide(attribute);
    let value = nt_types::wide(value);
    let size = nt_types::wide(size);
    let previous = nt_types::wide(previous);
    let return_size = nt_types::wide(return_size);
    if list == 0 || flags != 0 || previous != 0 || return_size != 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let fits = attribute_fits(attribute, size);
    let list = GuestPtr::<AttributeList>::new(list);
    let count = field!(list, AttributeList.count).read();
    if fits.is_some() && count >= field!(list, AttributeList.capacity).read() {
        return fail(ERROR_GEN_FAILURE);
    }
    match fits {
        None => return fail(err::NOT_SUPPORTED),
        Some(false) if attribute == cp::ATTRIBUTE_SECURITY_CAPABILITIES => return fail(err::INVALID_PARAMETER),
        Some(false) => return fail(ERROR_BAD_LENGTH),
        Some(true) => {}
    }
    if (0..count).any(|i| field!(entry(list, i), AttributeEntry.attribute).read() == attribute) {
        return fail(ERROR_OBJECT_NAME_EXISTS);
    }
    // The entry first, then the count that publishes it.
    let e = entry(list, count);
    field!(e, AttributeEntry.attribute).write(attribute);
    field!(e, AttributeEntry.size).write(size);
    field!(e, AttributeEntry.value).write(value);
    field!(list, AttributeList.count).write(count + 1);
    TRUE
}

/// `void DeleteProcThreadAttributeList(LPPROC_THREAD_ATTRIBUTE_LIST
/// lpAttributeList)`: nothing to free.
#[unsafe(no_mangle)]
pub extern "system" fn DeleteProcThreadAttributeList(_list: Ptr) {
    let _list = nt_types::wide(_list);
}
