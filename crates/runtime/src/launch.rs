//! `MinwineCreateProcess`: the parent side of an application child launch
//! (M9 Task 14, D278).
//!
//! The calling guest thread validates the request, prepares the bootstrap
//! (D271) and the exec plan, starts `minwine-child` through
//! `sys::process::spawn` (clone3 and an exec stub), sends the bootstrap and
//! waits for the child's acknowledgement, all outside the NT-layer lock; then
//! it publishes the process and thread handles and arms the reap on the
//! pidfd's readiness. Every failure rolls back what it made: the export (its
//! member reservation and references), the child (killed and reaped), the
//! descriptors.

use std::ffi::OsStr;
use std::os::fd::{AsFd, BorrowedFd};
use std::path::PathBuf;
use std::sync::Arc;

use nt_abi::local::CreateProcess;
use nt_layer::inherit::StdSource;
use nt_layer::process::{ChildProcess, ChildSpec};
use nt_types::create_process as cp;
use nt_types::{Handle, NtStatus};

use crate::children::{self, Bootstrap, Prefix};
use crate::dispatch::Runtime;
use crate::vm::Host;

/// What a process needs to launch children: the private child entry and the
/// prefix its children run in (D278). Absent, `CreateProcess` is
/// `STATUS_NOT_SUPPORTED`.
#[derive(Clone, Debug)]
pub struct Launch {
    /// The `minwine-child` executable.
    pub child_entry: PathBuf,
    pub prefix: Prefix,
    /// The terminal command new consoles run (`--new-console-terminal`,
    /// D655 item 2): children get it as [`NEW_CONSOLE_TERMINAL`].
    pub new_console_terminal: Option<String>,
    /// The embedder's host setup, which children inherit (D837).
    pub host: crate::extension::HostSetup,
}

/// The environment variable naming the terminal command of new consoles
/// (D655 item 2): `--new-console-terminal`'s default, and how a child's
/// runtime learns it.
pub const NEW_CONSOLE_TERMINAL: &str = "MINWINE_NEW_CONSOLE_TERMINAL";

/// What a successful launch returns to the guest.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Created {
    pub process: Handle,
    pub thread: Handle,
    pub pid: u32,
    pub tid: u32,
}

/// What a child's standard handle is to be (D328).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Std {
    Null,
    /// The value as the creator gave it, inherited or not.
    Value(u64),
    /// A copy of the creator's handle at a value of the child's own.
    Duplicate(Handle),
}

/// The rules Windows Server 2025 follows (D328, probe run 43875426758). With
/// `STARTF_USESTDHANDLES`: `STARTUPINFO`'s values as they are with
/// `bInheritHandles`, NULL without. Otherwise from the creator's current
/// standard handles: NULL for `DETACHED_PROCESS`, NULL for
/// `CREATE_NEW_CONSOLE` or `CREATE_NO_WINDOW` (the child's new console then
/// gives each NULL handle its own, D655 item 1, D658 item 5), the values
/// as they are with `bInheritHandles`, and duplicates at the child's own
/// values without. A NULL handle stays NULL on the creator's console.
pub(crate) fn std_plan(req: &CreateProcess, inherit: bool) -> [Std; 3] {
    req.std_handles.map(|h| {
        if req.startup_flags & cp::STARTF_USESTDHANDLES != 0 {
            if inherit && h.0 != 0 { Std::Value(h.0) } else { Std::Null }
        } else if req.creation_flags & cp::DETACHED_PROCESS != 0 || new_console(req.creation_flags) || h.0 == 0 {
            // No console, a new console (it fills them), or NULL as given.
            Std::Null
        } else if inherit {
            Std::Value(h.0)
        } else {
            Std::Duplicate(h)
        }
    })
}

/// Does a child created with `flags` attach to its creator's console (D651
/// item 1, D655 item 1)? Flags 0 and `CREATE_NEW_PROCESS_GROUP` do;
/// `CREATE_NEW_CONSOLE` and `CREATE_NO_WINDOW` get a new console,
/// `DETACHED_PROCESS` none.
pub(crate) fn attaches(flags: u32) -> bool {
    flags & (cp::CREATE_NEW_CONSOLE | cp::DETACHED_PROCESS | cp::CREATE_NO_WINDOW) == 0
}

/// Does a child created with `flags` get a new console of its own (D655
/// item 1)? `CREATE_NEW_CONSOLE`, and `CREATE_NO_WINDOW` unless with
/// `DETACHED_PROCESS` ("ignored if used with ... DETACHED_PROCESS", as
/// Windows documents).
pub fn new_console(flags: u32) -> bool {
    flags & cp::CREATE_NEW_CONSOLE != 0 || flags & (cp::CREATE_NO_WINDOW | cp::DETACHED_PROCESS) == cp::CREATE_NO_WINDOW
}

/// Is a new console of a child created with `flags` windowless (output
/// mode 0x3, no terminal launched, r1 `grand-nowindow-std-out mode=0x3`)?
/// `CREATE_NO_WINDOW` "is ignored if used with ... CREATE_NEW_CONSOLE".
pub fn new_console_without_window(flags: u32) -> bool {
    flags & cp::CREATE_NO_WINDOW != 0 && flags & cp::CREATE_NEW_CONSOLE == 0
}

/// The console process group of a child `pid` created with `flags` by a
/// process of group `creator` (D654 item 3): a new group, identified by
/// the child's id, with `CREATE_NEW_PROCESS_GROUP`; else its creator's.
pub(crate) fn console_group(flags: u32, pid: u32, creator: u32) -> u32 {
    if flags & cp::CREATE_NEW_PROCESS_GROUP != 0 { pid } else { creator }
}

/// The child's initial `ConsoleFlags` (D654 item 2 as D662 item 1 amends
/// it): bit 0, `CTRL_C_EVENT` ignored, is the creator's bit, whatever the
/// creation flags (r4 `ctrl-inherit-grand-ign-*-params consoleflags=0x1`,
/// `grand-clr-zero-params 0x0`). `CREATE_NEW_PROCESS_GROUP` sets it too
/// when the child shares its creator's console (`shares`; r1
/// `grand-group-params consoleflags=0x1`), not with a console of its own
/// (D662 item 2, r4 `newconsole-group-grand-with-group-params 0x0`).
pub fn initial_console_flags(flags: u32, creator_ignores: bool, shares: bool) -> u32 {
    let group = flags & cp::CREATE_NEW_PROCESS_GROUP != 0 && shares;
    if creator_ignores || group { nt_types::abi::RtlUserProcessParameters::CONSOLE_IGNORE_CTRL_C } else { 0 }
}

/// The creation flags of D278's table: refused, invalid, or accepted.
pub(crate) fn check_flags(flags: u32) -> Result<(), NtStatus> {
    if flags & cp::UNSUPPORTED != 0 {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    if flags & !cp::ACCEPTED != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    // "This flag cannot be used with CREATE_NEW_CONSOLE" (DETACHED_PROCESS).
    if flags & cp::DETACHED_PROCESS != 0 && flags & cp::CREATE_NEW_CONSOLE != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    Ok(())
}

/// An `execve` error of the child entry, as the creation's status.
fn exec_status(errno: i32) -> NtStatus {
    const ENOENT: i32 = 2;
    const EACCES: i32 = 13;
    match errno {
        ENOENT => NtStatus::OBJECT_NAME_NOT_FOUND,
        EACCES => NtStatus::ACCESS_DENIED,
        _ => NtStatus::UNSUCCESSFUL,
    }
}

/// The log's line for the program `image`, which ended with `code` (D1614).
pub(crate) fn ended(image: &str, code: u32) -> String {
    format!("program {} ended with exit code {code} ({code:#010x})", file_name(image))
}

/// The log's line for the program `image`, which was not started (D1614).
fn not_started(image: &str, status: NtStatus) -> String {
    format!("program {} did not start: status {:#010x}", file_name(image), status.to_raw())
}

fn file_name(image: &str) -> &str {
    image.rsplit(['\\', '/']).next().unwrap_or(image)
}

/// A started child that has not been handed to the NT layer: dropping it
/// kills (it is ours) and reaps it.
struct Started {
    spawned: Option<sys::process::Spawned>,
}

impl Started {
    fn take(mut self) -> sys::process::Spawned {
        self.spawned.take().expect("taken once")
    }
}

impl Drop for Started {
    fn drop(&mut self) {
        if let Some(s) = &self.spawned {
            let _ = sys::process::pidfd_kill(s.pidfd.as_fd());
            let _ = sys::process::wait_exit(s.pidfd.as_fd(), false, false);
        }
    }
}

fn utf16_string(units: &[u16]) -> Result<String, NtStatus> {
    String::from_utf16(units).map_err(|_| NtStatus::OBJECT_NAME_INVALID)
}

impl<H: Host> Runtime<H> {
    /// `MinwineCreateProcess` (D278), on the calling thread, outside every
    /// lock but for the short NT-layer sections.
    pub(crate) fn launch(&self, req: &CreateProcess) -> Result<Created, NtStatus> {
        self.launch_image(req, false)
    }

    /// The program a 32-bit creator's `image` names with its file system
    /// redirection (D1128, D1139): `System32`'s is `SysWOW64`'s, and
    /// `Sysnative`'s the real `System32`'s. `None` if it stays as it is. A
    /// program SysWOW64 lacks is then System32's: minwine has some of its
    /// own only for x64.
    fn wow64_image(&self, image: &str) -> Option<String> {
        if !self.is_wow64() {
            return None;
        }
        let teb = crate::threads::current().map_or(0, |c| c.info.teb);
        let nt: Vec<u16> = r"\??\".encode_utf16().chain(image.encode_utf16()).collect();
        let nt = nt_abi::wow64::redirect_system32(&nt, self.fs_redirect(teb))?;
        String::from_utf16(&nt[4..]).ok()
    }

    /// [`Runtime::launch`]; with `dll_image`, the image may be a DLL, as
    /// `NtCreateUserProcess` allows (D991): the child runs its entry as the
    /// process's start. A failure is a line in the log if the host setup
    /// asks for it (D1614).
    pub(crate) fn launch_image(&self, req: &CreateProcess, dll_image: bool) -> Result<Created, NtStatus> {
        let created = self.start_image(req, dll_image);
        if let Err(status) = created
            && self.launch.get().is_some_and(|l| l.host.report_programs)
        {
            self.log(&not_started(&String::from_utf16_lossy(&req.image), status));
        }
        created
    }

    fn start_image(&self, req: &CreateProcess, dll_image: bool) -> Result<Created, NtStatus> {
        let gateway = self.in_process.clone().ok_or(NtStatus::NOT_SUPPORTED)?;
        let launch = self.launch.get().cloned().ok_or(NtStatus::NOT_SUPPORTED)?;
        check_flags(req.creation_flags)?;
        let inherit = req.flags & cp::FLAG_INHERIT_HANDLES != 0;
        let plan = std_plan(req, inherit);
        // The creator's ignore bit, which every child inherits (D662 item 1).
        let creator_ignores = self.ignores_ctrl_c();
        if req.handle_list.is_some() && !inherit {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        // The image: found, a PE32+ x86-64 executable (D278), or a PE32 i386
        // one, which runs as a 32-bit (WoW64) child (D1126).
        let mut image = utf16_string(&req.image)?;
        let mut found = None;
        if let Some(other) = self.wow64_image(&image)
            && let Ok(bytes) = self.read_image(&format!(r"\??\{other}"))
        {
            image = other;
            found = Some(bytes);
        }
        let bytes = match found {
            Some(bytes) => bytes,
            None => self.read_image(&format!(r"\??\{image}"))?,
        };
        // D281: an empty file is a bad image (193); a non-empty file with no PE
        // signature at e_lfanew is not an image at all (216).
        if bytes.is_empty() {
            return Err(NtStatus::INVALID_IMAGE_FORMAT);
        }
        if !pe::has_pe_signature(&bytes) {
            return Err(NtStatus::INVALID_IMAGE_NOT_MZ);
        }
        // An AnyCPU .NET program is a 64-bit one (D1621).
        let bytes = pe::managed::for_x64(&bytes, pe::managed::Use::Program);
        let (pe, wow64) = match pe::parse(&bytes) {
            Ok(pe) => (pe, false),
            Err(_) => (pe::parse_x86(&bytes).map_err(|_| NtStatus::INVALID_IMAGE_FORMAT)?, true),
        };
        let is_dll = pe.is_dll;
        if is_dll && !dll_image {
            return Err(NtStatus::INVALID_IMAGE_FORMAT);
        }
        // A manifest Windows would refuse fails the creation here, in the
        // parent (D314: error 14001, 1006 or 14105).
        crate::actctx::process_context(self, &image, &bytes, wow64).map_err(|e| NtStatus(e.status()))?;
        drop(bytes);
        // The directory: it must open as one.
        let cwd = utf16_string(&req.current_directory)?;
        let dir = self.open_directory(&cwd).map_err(|s| match s {
            NtStatus::OBJECT_NAME_NOT_FOUND | NtStatus::OBJECT_PATH_NOT_FOUND | NtStatus::NOT_A_DIRECTORY => {
                NtStatus::NOT_A_DIRECTORY
            }
            s => s,
        })?;
        let _ = self.with_client(|c| c.close(dir));

        // Ids and the export, under the NT-layer lock.
        let prepared = gateway.with_nt_layer(|nt| {
            let family = nt.family()?;
            let pid = u32::try_from(family.allocate_id()?).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
            let tid = u32::try_from(family.allocate_id()?).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
            let only: Option<Vec<Handle>> = match (&req.handle_list, inherit) {
                (_, false) => Some(Vec::new()),
                (Some(list), true) => Some(list.iter().map(|h| Handle(h.0 & !3)).collect()),
                (None, true) => None,
            };
            let duplicates: Vec<Handle> = plan
                .iter()
                .filter_map(|s| match s {
                    Std::Duplicate(h) => Some(*h),
                    _ => None,
                })
                .collect();
            // The parent and the jobs its attributes name (D1110).
            let links = nt.child_links(req.parent_process, &req.job_list, inherit)?;
            let export = nt.export_inheritable(only.as_deref(), pid, &duplicates)?;
            if wow64 {
                family.mark_wow64(export.member);
            }
            // What the child records itself once its DLLs are mapped, for
            // whoever asks before (D1220).
            family.set_member_image_path(export.member, &image.encode_utf16().collect::<Vec<_>>());
            if let Some(parent) = &links.parent_member {
                family.set_parent(export.member, parent)?;
            }
            // Its debugger: this process, or this process's own (D1326).
            let debug = req.debug_object.map(|h| nt.debugger(h)).transpose()?;
            let debugger = match &debug {
                Some((_, place)) => {
                    // A 32-bit debugger has no 64-bit debuggees, as on Windows.
                    if self.is_wow64() && !wow64 {
                        return Err(NtStatus::NOT_SUPPORTED);
                    }
                    Some(*place)
                }
                None => family.debugger_of_children(),
            };
            if let Some(place) = &debugger {
                let only = req.creation_flags & cp::DEBUG_ONLY_THIS_PROCESS != 0;
                family.mark_debugged(export.member, place, only);
            }
            // A child started with a pseudoconsole attribute attaches to it,
            // as its first process (D655 item 4); one without a console
            // flag attaches to its creator's console (D651 item 1): the
            // record and the terminal cross.
            let dup = |fd: BorrowedFd<'_>| fd.try_clone_to_owned().map_err(|_| NtStatus::INSUFFICIENT_RESOURCES);
            let console = match (req.pseudoconsole, nt.console()) {
                (Some(hpc), _) => {
                    let (record, tty) = nt.pseudoconsole_source(hpc)?;
                    Some((record, Some(tty), console_group(req.creation_flags, pid, 0), true))
                }
                (None, Some(c)) if attaches(req.creation_flags) => {
                    let tty = c.tty().map(dup).transpose()?;
                    Some((dup(c.record_fd())?, tty, console_group(req.creation_flags, pid, c.group()), false))
                }
                _ => None,
            };
            let parent_pid = links.parent_pid().unwrap_or(nt.process_id() as u32);
            Ok::<_, NtStatus>((pid, tid, parent_pid, export, console, links, nt.elevated(), debug, debugger))
        })?;
        let (pid, tid, parent_pid, export, console, links, creator_elevated, debug, debugger) = prepared;
        let elevated = creator_elevated || req.flags & cp::FLAG_ELEVATED != 0;
        // Their indices follow the export's (index 0 is the metadata).
        let console_source = console.as_ref().map(|(_, tty, group, fresh)| {
            let next = export.fds.len() as u32 + 1;
            children::ConsoleSource {
                record_fd: next,
                tty_fd: tty.as_ref().map(|_| next + 1),
                group: *group,
                fresh: *fresh,
            }
        });
        let mut copies = export.duplicates.iter();
        let std_handles = plan.map(|s| match s {
            Std::Null => StdSource::Null,
            Std::Value(v) => StdSource::Value(v),
            Std::Duplicate(_) => copies.next().copied().flatten().map_or(StdSource::Null, StdSource::Value),
        });
        let suspended = req.creation_flags & cp::CREATE_SUSPENDED != 0;
        let boot = Bootstrap {
            process_id: pid,
            thread_id: tid,
            parent_process_id: parent_pid,
            member: export.member,
            creation_flags: req.creation_flags,
            thread_flags: if suspended { children::THREAD_SUSPENDED } else { 0 }
                | if is_dll { children::THREAD_DLL_IMAGE } else { 0 }
                | if elevated { children::THREAD_ELEVATED } else { 0 },
            show_window: req.show_window,
            console_flags: initial_console_flags(
                req.creation_flags,
                creator_ignores,
                req.pseudoconsole.is_none() && attaches(req.creation_flags),
            ),
            image: image.encode_utf16().collect(),
            command_line: req.command_line.clone(),
            environment: req.environment.clone(),
            current_directory: req.current_directory.clone(),
            prefix: launch.prefix.clone(),
            std_handles,
            family_fd: 1,
            family_version: nt_layer::family::VERSION,
            handles: export.records.clone(),
            console: console_source,
            // STARTUPINFO.lpReserved2's bytes, for the child's RuntimeData
            // (D674 item 7).
            runtime_data: req.runtime_data.clone(),
            // The host extensions and export redirects (D837).
            host: launch.host.clone(),
            debugger,
        };

        // Everything the child needs, prepared before the clone.
        let host = |e: std::io::Error| {
            self.log(&format!("CreateProcess: {e}"));
            NtStatus::INSUFFICIENT_RESOURCES
        };
        let (ours, theirs) = sys::fd::socketpair().map_err(host)?;
        let (status_r, status_w) = sys::process::status_pipe().map_err(host)?;
        // The new consoles' terminal command reaches the child (D655 item 2).
        let mut env: Vec<(std::ffi::OsString, std::ffi::OsString)> =
            std::env::vars_os().filter(|(k, _)| k != NEW_CONSOLE_TERMINAL).collect();
        if let Some(t) = &launch.new_console_terminal {
            env.push((NEW_CONSOLE_TERMINAL.into(), t.into()));
        }
        let plan = sys::process::ExecPlan::new(
            launch.child_entry.as_os_str(),
            &[OsStr::new("minwine-child")],
            env.iter().map(|(k, v)| (k.as_os_str(), v.as_os_str())),
            theirs.as_fd(),
            status_w.as_fd(),
        )
        .map_err(host)?;
        let started = match sys::process::spawn(&plan) {
            Ok(s) => Started { spawned: Some(s) },
            Err(sys::process::SpawnError::Exec(errno)) => {
                self.log(&format!(
                    "CreateProcess: the child entry {} did not start: errno {errno}",
                    launch.child_entry.display()
                ));
                return Err(exec_status(errno));
            }
            Err(sys::process::SpawnError::Setup(e)) => return Err(host(e)),
        };
        drop((plan, theirs, status_w));

        // The bootstrap and the acknowledgement (D271), with no lock held.
        let mut fds: Vec<BorrowedFd<'_>> = export.fds.iter().map(|f| f.as_fd()).collect();
        if let Some((record, tty, _, _)) = &console {
            fds.push(record.as_fd());
            fds.extend(tty.as_ref().map(|t| t.as_fd()));
        }
        let sent = children::send(ours.as_fd(), &boot, &fds).and_then(|()| children::wait_ack(ours.as_fd()));
        drop(fds);
        if let Err(e) = sent {
            // Ours: killed if it still runs, and reaped; then its reason: the
            // status it acknowledged, else its terminal record.
            drop(started);
            return Err(match e {
                children::BootError::Refused(s) => NtStatus(s),
                _ => sys::process::read_status(status_r.as_fd()).map_or(NtStatus::UNSUCCESSFUL, |(_, s)| NtStatus(s)),
            });
        }
        export.commit();

        let spawned = started.take();
        let pidfd = Arc::new(spawned.pidfd);
        let spec = ChildSpec {
            pid,
            tid,
            host_pid: spawned.pid,
            pidfd: pidfd.clone(),
            channel: ours,
            status: status_r,
            create_time: self.time().system_time(),
            suspended,
            links,
        };
        // It came to its debugger before it acknowledged, and is a debuggee
        // from its first moment here.
        let debug = debug.map(|(object, _)| (object.wait_for(pid), object));
        let attrs = |bit: u32| if req.flags & bit != 0 { nt_types::file::OBJ_INHERIT } else { 0 };
        let process = (nt_layer::handles::PROCESS_ALL_ACCESS, attrs(cp::FLAG_INHERIT_PROCESS_HANDLE));
        let thread = (nt_layer::handles::THREAD_ALL_ACCESS, attrs(cp::FLAG_INHERIT_THREAD_HANDLE));
        let inserted = gateway.with_nt_layer(|nt| nt.insert_child(spec, process, thread));
        let (child, ph, th) = match inserted {
            Ok(r) => r,
            Err(s) => {
                // Ours: killed and reaped, never left behind.
                let _ = sys::process::pidfd_kill(pidfd.as_fd());
                let _ = sys::process::wait_exit(pidfd.as_fd(), false, false);
                return Err(s);
            }
        };
        // Its PEB, which a debugger may read at once. One whose image does not
        // load ends without it, as one that is not debugged does.
        if let Some(link) = debug.and_then(|(_, o)| o.link(pid)) {
            let _ = link.wait_ready();
        }
        self.watch_child(child);
        Ok(Created { process: ph, thread: th, pid, tid })
    }

    /// Reap `child` when its pidfd is readable (D278): on the reactor's
    /// thread, or on a host thread of its own if the reactor refuses. A
    /// family member opened by id is watched the same way (D534).
    pub(crate) fn watch_child(&self, child: Arc<ChildProcess>) {
        let time = self.time();
        if let Some(io) = &self.io {
            let holder: sys::uring::Holder = child.pidfd.clone();
            let c = child.clone();
            let t = time.clone();
            let sink = Box::new(move |revents: i32| {
                // The reactor stopping (the process ends) needs no reap.
                if revents == -ECANCELED {
                    return;
                }
                // A poll error, or readable but not yet waitable: a thread of
                // its own waits, never the reactor's.
                if revents < 0 || !c.reap(t.system_time()) {
                    reap_on_thread(c, t);
                }
            });
            if io.poll(holder, POLLIN, sink).is_ok() {
                return;
            }
        }
        if !reap_on_thread(child, time) {
            self.log("CreateProcess: no host thread to reap the child; its handles never signal");
        }
    }
}

const POLLIN: u32 = 1;
const ECANCELED: i32 = 125;

/// Reap `child` on a host thread of its own (D278): it blocks until the
/// child has ended. False if no thread could be started.
fn reap_on_thread(child: Arc<ChildProcess>, time: crate::clock::TimeBase) -> bool {
    let name = format!("minwine-child-{}", child.pid);
    std::thread::Builder::new()
        .name(name)
        .spawn(move || {
            child.wait_end();
            child.reap(time.system_time());
        })
        .is_ok()
}

#[cfg(test)]
mod tests;
