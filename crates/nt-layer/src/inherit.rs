//! Inherited handles (M9 Task 13, D271): the per-type rules that turn a
//! parent's inheritable handles into transferable records, and a child's
//! records back into a handle table with the same values, access and flags.
//!
//! - **Export** ([`NtLayer::export_inheritable`]) walks the handle table.
//!   Every inheritable entry is transferred or ends the export with
//!   `STATUS_NOT_SUPPORTED`: nothing inheritable is dropped. Events, mutexes
//!   and semaphores are promoted to family objects (D272) and the child's
//!   member gets a reference to each; a synchronous file object's position
//!   moves into its open file description, which the child receives; a
//!   section's backing descriptor crosses.
//! - **Import** ([`NtLayer::new_child`]) validates every record against the
//!   descriptors and the arena before it builds any object, builds one object
//!   per descriptor (two records with one descriptor are two handles to one
//!   object), then fills the table. No host descriptor number is a handle.
//! - **Standard handles** (D328): each of the child's three is NULL, a value
//!   copied as it is (an inherited handle, or a value naming nothing in the
//!   child, as Windows copies it), a duplicate of a creator's handle at a
//!   value of its own, or a host stream.

use std::collections::HashMap;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::fs::MetadataExt;
use std::sync::Arc;

use nt_abi::SyncKind;
use nt_types::{Handle, NtStatus};

use crate::family::{Family, ObjId};
use crate::handles::{Access, DeviceFile, Entry, FileObject, HostName, StdStream};
use crate::sections::{SectionCore, SectionObject};
use crate::sync::Engine;
use crate::vfs::NtPath;
use crate::waits::SyncHandle;
use crate::{NtLayer, Object, Streams, SystemInfo, Vfs};

pub(crate) mod objects;

/// The console a child attaches to at its start (D651 item 1, D655 item 4):
/// the record, its terminal (`None`: headless), the child's console process
/// group, and whether it is a new console of the child's (a pseudoconsole):
/// then the creator's console handles name nothing in the child.
#[derive(Debug)]
pub struct ChildConsole {
    pub record: OwnedFd,
    pub tty: Option<OwnedFd>,
    pub group: u32,
    pub fresh: bool,
}

/// Where a child's standard handle comes from (D328, the bootstrap's tag 7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StdSource {
    /// NULL: no handle.
    #[default]
    Null,
    /// This value, as the creator passed it: an inherited handle, or a value
    /// that names nothing in the child (Windows copies it all the same).
    Value(u64),
    /// A host stream entry at the lowest free value (no console object yet,
    /// D280).
    Host,
}

/// The record kinds of D271's handle table.
pub mod kind {
    pub const FILE: u16 = 1;
    pub const NULL_DEVICE: u16 = 2;
    pub const STD_STREAM: u16 = 3;
    pub const EVENT: u16 = 4;
    pub const MUTANT: u16 = 5;
    pub const SEMAPHORE: u16 = 6;
    pub const SECTION: u16 = 7;
    /// A waitable timer (D277).
    pub const TIMER: u16 = 8;
    /// Reserved: refused on both sides until Task 14.
    pub const PROCESS: u16 = 9;
    pub const THREAD: u16 = 10;
    /// A completion port (D277).
    pub const IO_COMPLETION: u16 = 11;
    /// An anonymous pipe end (D282).
    pub const PIPE: u16 = 12;
    /// `\Device\CNG` (D575): its open's synchronous options.
    pub const CNG_DEVICE: u16 = 13;
    /// A console handle (D651): input or output. The console itself comes
    /// with the bootstrap's console section.
    pub const CONSOLE: u16 = 14;
    /// A Winsock socket (D749 item 11): its descriptor crosses.
    pub const SOCKET: u16 = 15;
    /// A token (D1301), as it is at the creation.
    pub const TOKEN: u16 = 16;
    /// An object directory or private namespace (D1301), and a symbolic link.
    pub const DIRECTORY: u16 = 17;
    pub const LINK: u16 = 18;
    /// `\KnownDlls`, `\KnownDlls32` or the link in it (D984).
    pub const KNOWN_DLLS: u16 = 19;
    /// The session (D1301).
    pub const SESSION: u16 = 20;
    /// A mailslot's end (D1301): its socket and its file cross.
    pub const MAILSLOT: u16 = 22;
    /// A shared GPU object (D1661): its descriptor and its description cross.
    pub const GPU_SHARED: u16 = 23;
}

/// One inherited handle (D271).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandleRecord {
    pub value: u64,
    pub access: u32,
    pub inherit: bool,
    pub protect: bool,
    pub object: Inherited,
}

/// The object of an inherited handle. Descriptor indices count the
/// bootstrap's descriptors (0 is the metadata memfd, 1 the arena).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inherited {
    File {
        fd: u32,
        opened_access: u32,
        share_access: u32,
        mode: u32,
        directory: bool,
        asynchronous: bool,
        path: NtPath,
        /// The directory descriptor and host name, for delete and rename.
        host: Option<(u32, Vec<u8>)>,
        /// An asynchronous file object's own event (D260), a family object.
        event: Option<ObjId>,
    },
    /// `\Device\Null`: which open it is.
    NullDevice {
        file: u64,
    },
    /// `\Device\CNG` (D575): which open it is, and its synchronous options.
    CngDevice {
        file: u64,
        mode: u32,
    },
    StdStream(StdStream),
    /// A console handle (D651): the screen buffer in slot `screen` if
    /// `output` (D653 item 4), else the input buffer, of the console the
    /// child attaches to.
    Console {
        output: bool,
        screen: u8,
    },
    Sync {
        kind: SyncKind,
        id: ObjId,
        name: Option<Vec<u16>>,
    },
    Section {
        fd: u32,
        size: u64,
        protection: u32,
        file: bool,
        name: Option<Vec<u16>>,
    },
    /// A completion port, a family object (D277).
    Port {
        id: ObjId,
        name: Option<Vec<u16>>,
    },
    /// A Winsock socket (D749 item 11): its descriptor crosses with the
    /// neutral family, type and protocol (`nt_types::socket`), its
    /// blocking mode and whether it listens. Its event selection does not.
    Socket {
        fd: u32,
        family: u32,
        kind: u32,
        protocol: u32,
        nonblocking: bool,
        listening: bool,
    },
    /// An anonymous pipe end (D282): its descriptor crosses, so both
    /// processes hold one open file description.
    Pipe {
        fd: u32,
        opened_access: u32,
        share_access: u32,
        mode: u32,
        asynchronous: bool,
        server: bool,
        server_reads: bool,
        inbound_quota: u32,
        outbound_quota: u32,
        max_instances: u32,
        event: Option<ObjId>,
        /// A named pipe's client end (D284): (message type, message read
        /// mode, configuration).
        named: Option<(bool, bool, u32)>,
        /// A named client end's flow block (D285): its pipe's directory
        /// key, slot and connection generation.
        flow: Option<(String, u32, u32)>,
    },
    /// An object of one of the kinds from [`kind::TOKEN`] on, by the bytes
    /// [`objects`] made of it (D1301).
    Packed {
        /// Its number in the bootstrap: records with the same one are handles
        /// to one object.
        object: u32,
        kind: u16,
        /// Its family object, or its file object's event.
        id: Option<ObjId>,
        fds: Vec<u32>,
        data: Vec<u8>,
    },
}

impl Inherited {
    /// The record kind (D271).
    pub fn kind(&self) -> u16 {
        match self {
            Inherited::File { .. } => kind::FILE,
            Inherited::NullDevice { .. } => kind::NULL_DEVICE,
            Inherited::CngDevice { .. } => kind::CNG_DEVICE,
            Inherited::StdStream(_) => kind::STD_STREAM,
            Inherited::Console { .. } => kind::CONSOLE,
            Inherited::Sync { kind: SyncKind::Event, .. } => kind::EVENT,
            Inherited::Sync { kind: SyncKind::Mutant, .. } => kind::MUTANT,
            Inherited::Sync { kind: SyncKind::Semaphore, .. } => kind::SEMAPHORE,
            Inherited::Sync { kind: SyncKind::Timer, .. } => kind::TIMER,
            Inherited::Section { .. } => kind::SECTION,
            Inherited::Port { .. } => kind::IO_COMPLETION,
            Inherited::Pipe { .. } => kind::PIPE,
            Inherited::Socket { .. } => kind::SOCKET,
            Inherited::Packed { kind, .. } => *kind,
        }
    }

    /// The descriptors the record names.
    pub fn fds(&self) -> Vec<u32> {
        match self {
            Inherited::File { fd, host, .. } => std::iter::once(*fd).chain(host.as_ref().map(|h| h.0)).collect(),
            Inherited::Section { fd, .. } | Inherited::Pipe { fd, .. } | Inherited::Socket { fd, .. } => vec![*fd],
            Inherited::Packed { fds, .. } => fds.clone(),
            _ => Vec::new(),
        }
    }

    /// The family objects the record names.
    pub fn family_ids(&self) -> Vec<ObjId> {
        match self {
            Inherited::File { event: Some(e), .. } | Inherited::Pipe { event: Some(e), .. } => vec![*e],
            Inherited::Sync { id, .. } | Inherited::Port { id, .. } | Inherited::Packed { id: Some(id), .. } => {
                vec![*id]
            }
            _ => Vec::new(),
        }
    }
}

/// What an export hands to the bootstrap: the records, the descriptors
/// (index 1 is the arena; record indices count from there) and the child's
/// reserved member. Dropping it without [`commit`](Self::commit) rolls the
/// reservation back (D271).
#[derive(Debug)]
pub struct ChildExport {
    pub member: u32,
    pub records: Vec<HandleRecord>,
    /// Descriptors for indices 1, 2, ...: the arena first.
    pub fds: Vec<OwnedFd>,
    /// For each handle of `export_inheritable`'s `duplicates`, the value of
    /// its copy in the child, or `None` when it names nothing that can cross.
    pub duplicates: Vec<Option<u64>>,
    family: Arc<Family>,
    committed: bool,
}

impl ChildExport {
    /// The child acknowledged its bootstrap: its own liveness lock keeps its
    /// references from now on.
    pub fn commit(mut self) {
        self.committed = true;
        self.family.release_reservation(self.member);
    }

    pub fn family(&self) -> &Arc<Family> {
        &self.family
    }
}

impl Drop for ChildExport {
    fn drop(&mut self) {
        if !self.committed {
            self.family.abort_member(self.member);
        }
    }
}

fn unsupported() -> NtStatus {
    NtStatus::NOT_SUPPORTED
}

fn name_units(name: &Option<String>) -> Option<Vec<u16>> {
    name.as_ref().map(|n| n.encode_utf16().collect())
}

/// Descriptor custody while exporting: one index per host object.
struct Fds {
    list: Vec<OwnedFd>,
    by_key: HashMap<usize, u32>,
    /// The numbers of the packed objects, by address, and how many there are.
    objects: HashMap<usize, u32>,
    taken: u32,
}

impl Fds {
    /// A packed object's number of its own.
    fn next_object(&mut self) -> u32 {
        self.taken += 1;
        self.taken
    }

    /// The number of the packed object at address `key`.
    fn object(&mut self, key: usize) -> u32 {
        if let Some(&n) = self.objects.get(&key) {
            return n;
        }
        let n = self.next_object();
        self.objects.insert(key, n);
        n
    }

    /// The index of the descriptor for the object at address `key`,
    /// duplicated once.
    fn index(&mut self, key: usize, fd: std::os::fd::BorrowedFd<'_>) -> Result<u32, NtStatus> {
        if let Some(&i) = self.by_key.get(&key) {
            return Ok(i);
        }
        let owned = fd.try_clone_to_owned().map_err(|_| NtStatus::TOO_MANY_OPENED_FILES)?;
        self.list.push(owned);
        // Index 0 is the metadata memfd; the list starts at index 1.
        let i = self.list.len() as u32;
        self.by_key.insert(key, i);
        Ok(i)
    }
}

impl NtLayer {
    /// This process's family, created on first use (D272): the engine joins
    /// it, ids come from it from now on, and live named events, mutexes and
    /// semaphores enter its catalog (D273).
    pub fn family(&mut self) -> Result<Arc<Family>, NtStatus> {
        if let Some(f) = self.engine.family() {
            return Ok(f.clone());
        }
        let fam = Arc::new(Family::create(self.process_id as u32, self.client_ids.next)?);
        fam.set_wow64_peb(self.wow64_peb);
        self.give_sections_dir(&fam);
        self.engine.set_family(fam.clone()).map_err(|_| NtStatus::INTERNAL_ERROR)?;
        self.client_ids.family = Some(fam.clone());
        crate::waits::promote_names(self, &fam)?;
        Ok(fam)
    }

    /// Join the prefix's object region (D537) as a root process: from now on
    /// its names, sections and ids are the prefix's. The process and
    /// main-thread ids become the region's. Called by the runtime before
    /// any id is handed out; a process that has a family already (a child)
    /// is left as it is.
    pub fn join_prefix(&mut self) -> Result<(), NtStatus> {
        if self.engine.family().is_some() {
            return Ok(());
        }
        let run = self.vfs.run_dir().ok_or(NtStatus::DEVICE_NOT_READY)?;
        let sections = self.vfs.sections_dir().and_then(|d| d.try_clone_to_owned().ok());
        let (fam, pid, tid) = Family::join_prefix(run, sections)?;
        fam.set_reporter(crate::family::Reporter(Box::new(self.diagnostics.line_writer())));
        let fam = Arc::new(fam);
        self.process_id = pid as u64;
        self.main_thread_id = tid as u64;
        self.threads = crate::threads::Threads::new(
            &self.engine,
            tid,
            crate::threads::process_affinity(self.system.number_of_processors),
        );
        self.engine.set_family(fam.clone()).map_err(|_| NtStatus::INTERNAL_ERROR)?;
        self.client_ids.family = Some(fam.clone());
        crate::waits::promote_names(self, &fam)?;
        Ok(())
    }

    /// The prefix region or family arena this process belongs to, if any
    /// (D537); never made here.
    pub fn region(&self) -> Option<Arc<Family>> {
        self.engine.family().cloned()
    }

    /// Give `fam` this process's `run/sections/` directory (D532), if the
    /// prefix has one.
    fn give_sections_dir(&self, fam: &Family) {
        if let Some(d) = self.vfs.sections_dir().and_then(|d| d.try_clone_to_owned().ok()) {
            fam.set_sections_dir(d);
        }
        // And where a long lock wait is reported (D537).
        fam.set_reporter(crate::family::Reporter(Box::new(self.diagnostics.line_writer())));
    }

    /// Prepare a child's inherited handles (D271): every inheritable handle,
    /// or those of `only` (an attribute list), each transferred or the whole
    /// export refused with `STATUS_NOT_SUPPORTED`. `child_pid` is the child's
    /// Windows process id. `duplicates` are handles copied into the child at
    /// values of their own, whatever their inherit flag (the standard handles
    /// of a creation without inheritance, D328): each becomes an inheritable
    /// record at the lowest value no other record uses. The returned export
    /// holds the child's member reservation until it is committed or dropped.
    pub fn export_inheritable(
        &mut self,
        only: Option<&[Handle]>,
        child_pid: u32,
        duplicates: &[Handle],
    ) -> Result<ChildExport, NtStatus> {
        let family = self.family()?;
        let member = family.reserve_member(child_pid)?;
        let mut export = ChildExport {
            member,
            records: Vec::new(),
            fds: Vec::new(),
            duplicates: Vec::new(),
            family: family.clone(),
            committed: false,
        };
        let arena = family.fd().try_clone_to_owned().map_err(|_| NtStatus::TOO_MANY_OPENED_FILES)?;
        let mut fds = Fds { list: vec![arena], by_key: HashMap::new(), objects: HashMap::new(), taken: 0 };
        let handles: Vec<Handle> = match only {
            Some(list) => {
                for &h in list {
                    let e = self.handles.get(h)?;
                    if !e.inherit {
                        return Err(NtStatus::INVALID_PARAMETER);
                    }
                }
                list.to_vec()
            }
            None => {
                self.handles.values().into_iter().filter(|&h| self.handles.get(h).is_ok_and(|e| e.inherit)).collect()
            }
        };
        // The duplicates' values in the child: the lowest that no inherited
        // record uses. One that names nothing, or an object that cannot
        // cross, gives the child NULL.
        let mut used: std::collections::HashSet<u64> = handles.iter().map(|h| h.0).collect();
        let mut next = 4u64;
        let mut jobs: Vec<(Handle, Option<u64>)> = handles.iter().map(|&h| (h, None)).collect();
        for &d in duplicates {
            let crosses = self.handles.get(d).is_ok_and(|e| match &e.object {
                Object::NamedPipeRoot(_)
                | Object::Process
                | Object::Thread(_)
                | Object::Child(_)
                | Object::ChildThread(_)
                | Object::Key(_)
                | Object::Job(_) => false,
                Object::GpuShared(o) => o.crosses(),
                Object::Base(o) => objects::crosses(o),
                _ => true,
            });
            if !crosses {
                export.duplicates.push(None);
                continue;
            }
            while used.contains(&next) {
                next += 4;
            }
            used.insert(next);
            export.duplicates.push(Some(next));
            jobs.push((d, Some(next)));
        }
        let mut ids = Vec::new();
        let mut ports = Vec::new();
        for (h, copy) in jobs {
            let e = self.handles.get(h)?;
            // A duplicate: inheritable in the child (observed), never
            // protected.
            let (access, inherit, protect) = match copy {
                Some(_) => (e.access.0, true, false),
                None => (e.access.0, e.inherit, e.protect),
            };
            let object = match e.object.clone() {
                Object::File(f) => self.export_file(&f, &mut fds)?,
                Object::NullDevice(f) => Inherited::NullDevice { file: f.0 },
                Object::CngDevice(d) => Inherited::CngDevice { file: d.file.0, mode: d.mode },
                Object::Token(t) => objects::export_token(&t, &mut fds),
                Object::Namespace(o) => objects::export_known(o, &mut fds),
                Object::Base(o) => objects::export_base(self, &o, &mut fds)?,
                Object::GpuShared(o) => objects::export_gpu(&o, &mut fds)?,
                Object::StdStream(s) => Inherited::StdStream(s),
                Object::Console(c) => Inherited::Console { output: c.output, screen: c.screen() as u8 },
                Object::Socket(s) => {
                    let (family, kind, protocol, nonblocking) = s.info();
                    Inherited::Socket {
                        fd: fds.index(Arc::as_ptr(&s) as usize, s.descriptor().as_fd())?,
                        family,
                        kind,
                        protocol,
                        nonblocking,
                        listening: s.listening(),
                    }
                }
                Object::Sync(s) => {
                    let id = if s.kind == SyncKind::Timer {
                        crate::timers::promote(self, &s)?
                    } else {
                        self.engine.promote(&s.obj)?
                    };
                    Inherited::Sync { kind: s.kind, id, name: name_units(&s.name) }
                }
                Object::IoCompletion(p) => {
                    Inherited::Port { id: self.engine.promote(&p.obj)?, name: name_units(&p.name) }
                }
                // An image section's layout does not cross (D445): fail
                // visibly.
                Object::Section(s) if s.core.image.is_some() => return Err(unsupported()),
                Object::Section(s) => Inherited::Section {
                    fd: fds.index(Arc::as_ptr(&s.core) as usize, s.core.backing.descriptor())?,
                    size: s.core.size(),
                    protection: s.core.protection,
                    file: s.core.file,
                    name: name_units(&s.name),
                },
                // Not transferable (D282): a stateless root nobody inherits.
                Object::NamedPipeRoot(_)
                | Object::Process
                | Object::Thread(_)
                | Object::Child(_)
                | Object::ChildThread(_)
                | Object::Key(_)
                | Object::Job(_)
                // Pairs only within one process (D978); not carried over.
                | Object::KeyedEvent(_) => {
                    return Err(unsupported());
                }
            };
            if let Inherited::Port { id, .. } = &object {
                ports.push(*id);
            }
            ids.extend(object.family_ids());
            export.records.push(HandleRecord { value: copy.unwrap_or(h.0), access, inherit, protect, object });
        }
        let g = family.lock();
        for id in ids {
            if !family.add_ref(&g, id, member) {
                return Err(NtStatus::INVALID_HANDLE);
            }
        }
        // The child holds a handle to each port it inherits (D277).
        for id in ports {
            family.add_handle(&g, id, member);
        }
        drop(g);
        export.fds = fds.list;
        Ok(export)
    }

    fn export_file(&mut self, f: &Arc<FileObject>, fds: &mut Fds) -> Result<Inherited, NtStatus> {
        if f.completion.lock().unwrap_or_else(|p| p.into_inner()).is_some()
            || f.delete_on_close.load(std::sync::atomic::Ordering::Relaxed)
            // A HID collection's handle stays (D942).
            || f.hid.is_some()
            // And a TPM handle's (D955).
            || f.tpm.is_some()
            // And a serial port's (D1305).
            || f.serial.is_some()
        {
            return Err(unsupported());
        }
        if f.mailslot.is_some() {
            return objects::export_mailslot(self, f, fds);
        }
        let key = Arc::as_ptr(f) as usize;
        if let Some(p) = &f.pipe {
            // A named server end, or an end holding part of a message, stays
            // (D284, D276 point 1).
            let named = match &p.named {
                Some(n) if n.is_server() || n.rest.lock().unwrap_or_else(|e| e.into_inner()).is_some() => {
                    return Err(unsupported());
                }
                Some(n) => Some((n.message, n.read_message.load(std::sync::atomic::Ordering::Relaxed), n.config)),
                None => None,
            };
            let flow = p.named.as_ref().and_then(|n| n.flow_identity());
            let event = match &f.signal {
                Some(ev) => Some(self.engine.promote(ev)?),
                None => None,
            };
            return Ok(Inherited::Pipe {
                fd: fds.index(key, f.file.as_fd())?,
                opened_access: f.opened_access,
                share_access: f.share_access,
                mode: f.mode,
                asynchronous: f.signal.is_some(),
                server: p.server,
                server_reads: p.server_reads,
                inbound_quota: p.inbound_quota,
                outbound_quota: p.outbound_quota,
                max_instances: p.max_instances,
                event,
                named,
                flow,
            });
        }
        let fd = fds.index(key, f.file.as_fd())?;
        let host = match &*f.host.lock().unwrap_or_else(|p| p.into_inner()) {
            Some(h) => Some((fds.index(key + 1, h.parent.as_fd())?, h.name.clone())),
            None => None,
        };
        let event = match &f.signal {
            Some(ev) => Some(self.engine.promote(ev)?),
            None => None,
        };
        if event.is_none() {
            f.share_position();
        }
        Ok(Inherited::File {
            fd,
            opened_access: f.opened_access,
            share_access: f.share_access,
            mode: f.mode,
            directory: f.is_dir,
            asynchronous: f.signal.is_some(),
            path: f.nt_path(),
            host,
            event,
        })
    }

    /// A child's NT layer (D271): ids `(process, thread)` from its parent,
    /// the family it joined, and its inherited handles at their values. `fds`
    /// are the bootstrap's descriptors by index (0, the metadata, and 1, the
    /// arena, already taken). `std` names the standard handles (D328).
    #[allow(clippy::too_many_arguments)]
    pub fn new_child(
        streams: Streams,
        vfs: Vfs,
        system: SystemInfo,
        ids: (u32, u32),
        family: Arc<Family>,
        records: &[HandleRecord],
        fds: &mut [Option<OwnedFd>],
        std: [StdSource; 3],
        console: Option<ChildConsole>,
    ) -> Result<NtLayer, NtStatus> {
        let mut b = NtLayer::new(streams, vfs, system);
        b.give_sections_dir(&family);
        b.engine.set_family(family.clone()).map_err(|_| NtStatus::INTERNAL_ERROR)?;
        b.client_ids.family = Some(family.clone());
        b.process_id = ids.0 as u64;
        b.main_thread_id = ids.1 as u64;
        // The creator's console (D651 item 1) or a pseudoconsole (D655
        // item 4), in the child's console process group (D654 item 3),
        // before its handles. Inherited console handles name the creator's
        // console only: on a console of its own they name nothing.
        let mut inherited_console = false;
        if let Some(c) = console {
            b.attach_console(c.record, c.tty, c.group)?;
            inherited_console = !c.fresh;
        }
        b.threads = crate::threads::Threads::new(
            &b.engine,
            ids.1,
            crate::threads::process_affinity(b.system.number_of_processors),
        );
        validate(&family, records, fds)?;
        let packed = objects::import(&mut b, records, fds)?;
        // An inherited file of the drives gets the child's own record in the
        // share catalog (D293 "Import", D295): the catalog first.
        let catalog =
            if records.iter().any(|r| matches!(r.object, Inherited::File { .. })) { Some(b.catalog()?) } else { None };
        let (entries, family_timers) = import(
            &b.engine,
            &family,
            records,
            fds,
            &packed,
            &b.sections,
            b.vfs.pipe_root(),
            catalog.as_ref(),
            b.console().filter(|_| inherited_console),
        )?;
        for t in &family_timers {
            crate::timers::register(&mut b, t);
        }
        let mut table = crate::handles::HandleTable::new(crate::handles::HandleTable::DEFAULT_LIMIT);
        for (value, entry) in entries {
            table.insert_at(Handle(value), entry)?;
        }
        let mut std_handles = [Handle::NULL; 3];
        let streams_of = [StdStream::Stdin, StdStream::Stdout, StdStream::Stderr];
        let rights = [
            nt_types::file::access::FILE_GENERIC_READ,
            nt_types::file::access::FILE_GENERIC_WRITE,
            nt_types::file::access::FILE_GENERIC_WRITE,
        ];
        for i in 0..3 {
            std_handles[i] = match std[i] {
                StdSource::Null => Handle::NULL,
                StdSource::Value(v) => Handle(v),
                // Inheritable, as a new console's handles are (observed).
                StdSource::Host => table.insert_entry(Entry {
                    object: Object::StdStream(streams_of[i]),
                    access: Access(rights[i]),
                    inherit: true,
                    protect: false,
                })?,
            };
        }
        b.handles = table;
        b.std_handles = std_handles;
        Ok(b)
    }
}

/// The entries an import built, by handle value, and the family timers
/// among them.
type Imported = (Vec<(u64, Entry)>, Vec<Arc<SyncHandle>>);

/// What the records name, before anything is built: values, descriptors, the
/// arena.
fn validate(family: &Family, records: &[HandleRecord], fds: &[Option<OwnedFd>]) -> Result<(), NtStatus> {
    let bad = NtStatus::INVALID_PARAMETER;
    let mut seen = std::collections::HashSet::new();
    let g = family.lock();
    for r in records {
        if r.value < 4 || r.value % 4 != 0 || r.value > u32::MAX as u64 || !seen.insert(r.value) {
            return Err(bad);
        }
        for i in r.object.fds() {
            if i < 2 || fds.get(i as usize).is_none_or(Option::is_none) {
                return Err(bad);
            }
        }
        for id in r.object.family_ids() {
            if !family.has_ref(&g, id, family.member()) {
                return Err(NtStatus::INVALID_HANDLE);
            }
        }
    }
    Ok(())
}

/// Build every inherited object, one per descriptor or family object,
/// before any is published.
#[allow(clippy::too_many_arguments)]
fn import(
    engine: &Engine,
    family: &Family,
    records: &[HandleRecord],
    fds: &mut [Option<OwnedFd>],
    packed: &HashMap<u32, Object>,
    sections: &crate::sections::Registry,
    pipe_root: Option<std::os::fd::BorrowedFd<'_>>,
    catalog: Option<&Arc<crate::share::Catalog>>,
    console: Option<&Arc<crate::console::Console>>,
) -> Result<Imported, NtStatus> {
    let mut timers = Vec::new();
    let bad = NtStatus::INVALID_PARAMETER;
    let mut files: HashMap<u32, Arc<FileObject>> = HashMap::new();
    let mut socks: HashMap<u32, Arc<crate::sockets::Socket>> = HashMap::new();
    let mut syncs: HashMap<ObjId, Arc<SyncHandle>> = HashMap::new();
    let mut secs: HashMap<u32, Arc<SectionObject>> = HashMap::new();
    let mut port_objs: HashMap<ObjId, Arc<crate::ports::PortObject>> = HashMap::new();
    let mut out = Vec::new();
    for r in records {
        let object = match &r.object {
            Inherited::File { fd, opened_access, share_access, mode, directory, asynchronous, path, host, event } => {
                if let Some(f) = files.get(fd) {
                    Object::File(f.clone())
                } else {
                    let file = std::fs::File::from(fds[*fd as usize].take().ok_or(bad)?);
                    let host = match host {
                        Some((i, name)) => Some(HostName {
                            parent: std::fs::File::from(fds.get_mut(*i as usize).and_then(Option::take).ok_or(bad)?),
                            name: name.clone(),
                        }),
                        None => None,
                    };
                    let id = file.metadata().map(|m| (m.dev(), m.ino())).map_err(|_| bad)?;
                    let mut f = FileObject::new(file, path.clone(), *directory, *mode, host);
                    f.opened_access = *opened_access;
                    f.share_access = *share_access;
                    if let Some(c) = catalog {
                        f.share = Some(c.import(id, *opened_access, *share_access)?);
                    }
                    match (asynchronous, event) {
                        (true, Some(id)) => f.signal = Some(engine.import(*id).map_err(|_| NtStatus::INVALID_HANDLE)?),
                        (false, None) => f.adopt_shared_position(),
                        _ => return Err(bad),
                    }
                    let f = Arc::new(f);
                    files.insert(*fd, f.clone());
                    Object::File(f)
                }
            }
            Inherited::Socket { fd, family, kind, protocol, nonblocking, listening } => {
                if let Some(s) = socks.get(fd) {
                    Object::Socket(s.clone())
                } else {
                    let host = fds[*fd as usize].take().ok_or(bad)?;
                    let s = Arc::new(crate::sockets::Socket::inherited(
                        engine,
                        host,
                        *family,
                        *kind,
                        *protocol,
                        *nonblocking,
                        *listening,
                    ));
                    socks.insert(*fd, s.clone());
                    Object::Socket(s)
                }
            }
            Inherited::Pipe {
                fd,
                opened_access,
                share_access,
                mode,
                asynchronous,
                server,
                server_reads,
                inbound_quota,
                outbound_quota,
                max_instances,
                event,
                named,
                flow,
            } => {
                if let Some(f) = files.get(fd) {
                    Object::File(f.clone())
                } else {
                    let file = std::fs::File::from(fds[*fd as usize].take().ok_or(bad)?);
                    let mut f = FileObject::new(file, NtPath::NamedPipeRoot, false, *mode, None);
                    f.opened_access = *opened_access;
                    f.share_access = *share_access;
                    match (asynchronous, event) {
                        (true, Some(id)) => f.signal = Some(engine.import(*id).map_err(|_| NtStatus::INVALID_HANDLE)?),
                        (false, None) => {}
                        _ => return Err(bad),
                    }
                    f.pipe = Some(crate::handles::PipeState {
                        server: *server,
                        server_reads: *server_reads,
                        inbound_quota: *inbound_quota,
                        outbound_quota: *outbound_quota,
                        max_instances: *max_instances,
                        client: std::sync::Mutex::new(None),
                        instance: crate::handles::next_pipe_instance(),
                        // Not carried by the transfer (D347): unknown here.
                        ids: crate::handles::PipeIds::default(),
                        attributes: std::sync::Mutex::default(),
                        named: match named {
                            Some((m, r, c)) => {
                                let flow = match flow {
                                    Some((key, slot, generation)) => {
                                        let root = pipe_root.ok_or(NtStatus::NOT_SUPPORTED)?;
                                        Some((root, key.as_str(), *slot, *generation))
                                    }
                                    None => None,
                                };
                                Some(crate::named::NamedEnd::transferred(*m, *r, *c, flow)?)
                            }
                            None if flow.is_some() => return Err(bad),
                            None => None,
                        },
                    });
                    let f = Arc::new(f);
                    files.insert(*fd, f.clone());
                    Object::File(f)
                }
            }
            Inherited::NullDevice { file } => Object::NullDevice(DeviceFile(*file)),
            Inherited::CngDevice { file, mode } => {
                Object::CngDevice(crate::cng::CngDevice { file: DeviceFile(*file), mode: *mode })
            }
            Inherited::Packed { object, .. } => packed.get(object).ok_or(bad)?.clone(),
            Inherited::StdStream(s) => Object::StdStream(*s),
            // Without its console (DETACHED_PROCESS and inherited handles),
            // a handle every console call refuses (D651).
            Inherited::Console { output, screen } => {
                // A new handle object in the child: an inherited handle shares
                // no short-read remainder with the parent's (r3 `pending-*`,
                // D660); an output handle names the same screen buffer.
                Object::Console(crate::console::ConsoleHandle::of_slot(*output, console.cloned(), *screen as usize))
            }
            Inherited::Sync { kind, id, name } => {
                let s = match syncs.get(id) {
                    Some(s) => s.clone(),
                    None => {
                        let is_timer = {
                            let g = family.lock();
                            family.timer(&g, *id).is_some()
                        };
                        if is_timer != (*kind == SyncKind::Timer) {
                            return Err(bad);
                        }
                        let obj = engine.import(*id).map_err(|_| NtStatus::INVALID_HANDLE)?;
                        let name = name.as_ref().map(|n| String::from_utf16_lossy(n));
                        let timer = is_timer.then(Default::default);
                        let s = Arc::new(SyncHandle { kind: *kind, obj, name, timer });
                        if is_timer {
                            timers.push(s.clone());
                        }
                        syncs.insert(*id, s.clone());
                        s
                    }
                };
                Object::Sync(s)
            }
            Inherited::Port { id, name } => {
                let p = match port_objs.get(id) {
                    Some(p) => p.clone(),
                    None => {
                        let obj = engine.import(*id).map_err(|_| NtStatus::INVALID_HANDLE)?;
                        let name = name.as_ref().map(|n| String::from_utf16_lossy(n));
                        let p = Arc::new(crate::ports::PortObject { obj, name });
                        port_objs.insert(*id, p.clone());
                        p
                    }
                };
                Object::IoCompletion(p)
            }
            Inherited::Section { fd, size, protection, file, name } => {
                if let Some(s) = secs.get(fd) {
                    Object::Section(s.clone())
                } else {
                    let owned = fds[*fd as usize].take().ok_or(bad)?;
                    if *file {
                        let st =
                            std::fs::File::from(owned.try_clone().map_err(|_| bad)?).metadata().map_err(|_| bad)?;
                        let backing = Arc::new(sys::mm::Backing::from_fd(owned, false));
                        sections.insert((st.dev(), st.ino()), &backing);
                        let core = Arc::new(SectionCore::new(backing, *size, *protection, true));
                        let s =
                            Arc::new(SectionObject { core, name: name.as_ref().map(|n| String::from_utf16_lossy(n)) });
                        secs.insert(*fd, s.clone());
                        Object::Section(s)
                    } else {
                        let backing = Arc::new(sys::mm::Backing::from_fd(owned, true));
                        let core = Arc::new(SectionCore::new(backing, *size, *protection, false));
                        let s =
                            Arc::new(SectionObject { core, name: name.as_ref().map(|n| String::from_utf16_lossy(n)) });
                        secs.insert(*fd, s.clone());
                        Object::Section(s)
                    }
                }
            }
        };
        out.push((r.value, Entry { object, access: Access(r.access), inherit: r.inherit, protect: r.protect }));
    }
    Ok((out, timers))
}
