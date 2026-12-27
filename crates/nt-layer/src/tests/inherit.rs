//! Inherited handles (D271, D272, D273): a parent's export and a child's
//! import between two NT layers of one process, as a parent and the child
//! it bootstraps would hold them. The real two-process and three-generation
//! tests are `tests/family.rs` and the runtime's bootstrap tests.

use std::os::fd::OwnedFd;
use std::os::unix::fs::FileExt;

use nt_types::abi::ClientId;
use nt_types::memory::PAGE_READWRITE;
use nt_types::section::{self as s, sec};
use nt_types::sync::{OBJ_OPENIF, event, mutant};

use super::*;
use crate::inherit::{HandleRecord, Inherited};

/// A section's `MaximumSize`.
const SIZE: GuestPtr<i64> = field!(buf(), Buf.slot_a).cast::<i64>();

nt_types::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// `NtRemoveIoCompletion`'s `KeyContext` and `ApcContext` outputs, side
    /// by side at `BUF` (the tests' own layout; the call takes two
    /// pointers).
    #[repr(C)]
    struct CompletionOut {
        key: u64 = 0,
        context: u64 = 8,
    }
}

/// The child's main thread (its ids are (40, 44) in these tests).
const CHILD: CallCtx = CallCtx { pid: 40, tid: 44 };

impl T {
    fn out_handle(&mut self, c: RawCall) -> (NtStatus, Handle) {
        self.m.write_u64(OUT, 0).unwrap();
        let s = self.call(c);
        (s, Handle(self.m.read_u64(OUT).unwrap()))
    }

    fn oa_named(&self, name: Option<&str>) -> u64 {
        match name {
            Some(n) => self.set_name(0, n),
            None => {
                self.m.write_pod(GuestPtr::new(OA), &ObjectAttributes::new(0, 0)).unwrap();
            }
        }
        OA
    }

    fn inh_event(&mut self, name: Option<&str>) -> Handle {
        let oa = self.oa_named(name);
        let (s, h) = self.out_handle(RawCall::new(
            Sysno::NtCreateEvent,
            &[OUT, event::ALL_ACCESS as u64, oa, event::SYNCHRONIZATION as u64, 0],
        ));
        assert_eq!(s, NtStatus::SUCCESS);
        h
    }

    fn open_mutant(&mut self, name: &str) -> (NtStatus, Handle) {
        let oa = self.oa_named(Some(name));
        self.out_handle(RawCall::new(Sysno::NtOpenMutant, &[OUT, mutant::ALL_ACCESS as u64, oa]))
    }

    fn inh_poll(&mut self, h: Handle) -> NtStatus {
        self.inh_poll_as(&CTX, h)
    }

    fn inh_poll_as(&mut self, ctx: &CallCtx, h: Handle) -> NtStatus {
        let timeout = field!(buf(), Buf.slot_b).cast::<i64>();
        self.m.write_pod(timeout, &0).unwrap();
        self.call_as(ctx, RawCall::new(Sysno::NtWaitForSingleObject, &[h.0, 0, timeout.addr()]))
    }

    fn inheritable(&mut self, h: Handle) {
        self.b.handles.get_mut(h).unwrap().inherit = true;
    }

    fn position(&mut self, h: Handle) -> u64 {
        assert_eq!(self.query_file(h, 14, 8), NtStatus::SUCCESS);
        self.m.read_u64(BUF).unwrap()
    }
}

/// A child layer from `export`, with this test's mock memory.
pub(super) fn child_of(parent: &T, export: &crate::inherit::ChildExport, name: &str) -> Result<T, NtStatus> {
    let _ = parent;
    let fam = attach(export);
    child_with(fam, &export.records, fds_of(export), name)
}

pub(super) fn attach(export: &crate::inherit::ChildExport) -> Arc<crate::family::Family> {
    let arena = export.fds[0].try_clone().unwrap();
    Arc::new(crate::family::Family::attach(arena, export.member).unwrap())
}

/// The bootstrap's descriptors by index: 0 (the metadata) and 1 (the arena,
/// attached already) taken.
pub(super) fn fds_of(export: &crate::inherit::ChildExport) -> Vec<Option<OwnedFd>> {
    let mut v: Vec<Option<OwnedFd>> = vec![None];
    v.extend(export.fds.iter().map(|f| Some(f.try_clone().unwrap())));
    v[1] = None;
    v
}

fn child_with(
    fam: Arc<crate::family::Family>,
    records: &[HandleRecord],
    fds: Vec<Option<OwnedFd>>,
    name: &str,
) -> Result<T, NtStatus> {
    // As launch does with inheritance: the creator's standard handles, now
    // inheritable records at 4, 8 and 12 (D328).
    let std = [4u64, 8, 12].map(|v| {
        if records.iter().any(|r| r.value == v) {
            crate::inherit::StdSource::Value(v)
        } else {
            crate::inherit::StdSource::Host
        }
    });
    child_with_std(fam, records, fds, name, std)
}

pub(super) fn child_with_std(
    fam: Arc<crate::family::Family>,
    records: &[HandleRecord],
    mut fds: Vec<Option<OwnedFd>>,
    name: &str,
    std: [crate::inherit::StdSource; 3],
) -> Result<T, NtStatus> {
    let dirs = Dirs::new(name);
    let (out, err) = (Capture::default(), Capture::default());
    let streams = Streams::new(Box::new(&b""[..]), Box::new(out.clone()), Box::new(err.clone()));
    let b = NtLayer::new_child(streams, dirs.vfs(), SYSTEM, (40, 44), fam, records, &mut fds, std, None)?;
    let m = VecMemory::new();
    m.map(BUF, 0x1_0000).map(IOSB, 16).map(OUT, 16).map(OA, 0x100).map(NAME, 0x1000);
    Ok(T { b, m, out, err, _dirs: dirs })
}

#[test]
fn inherited_handles_keep_their_values_access_flags_and_objects() {
    let mut p = T::new("inherit-parent");
    let (st, f) = p.create(0, r"\??\C:\app\shared.txt", RW, disp::FILE_OVERWRITE_IF, SYNC);
    assert_eq!(st, NtStatus::SUCCESS);
    let private = p.inh_event(None);
    let ev = p.inh_event(None);
    let oa = p.oa_named(Some(r"\BaseNamedObjects\inherit-m"));
    let (st, m) = p.out_handle(RawCall::new(Sysno::NtCreateMutant, &[OUT, mutant::ALL_ACCESS as u64, oa, 0]));
    assert_eq!(st, NtStatus::SUCCESS);
    p.m.write_pod(SIZE, &0x2000).unwrap();
    let (st, section) = p.out_handle(RawCall::new(
        Sysno::NtCreateSection,
        &[OUT, s::ALL_ACCESS as u64, 0, SIZE.addr(), PAGE_READWRITE as u64, sec::COMMIT as u64, 0],
    ));
    assert_eq!(st, NtStatus::SUCCESS);
    for h in [f, ev, m, section] {
        p.inheritable(h);
    }
    // A protected handle stays protected in the child.
    p.b.handles.get_mut(ev).unwrap().protect = true;
    assert_eq!(p.write(f, b"hello", None), NtStatus::SUCCESS);

    let export = p.b.export_inheritable(None, 40, &[]).unwrap();
    let mut c = child_of(&p, &export, "inherit-child").unwrap();
    export.commit();

    // Values, access and flags; the private event is not there.
    for h in [f, ev, m, section] {
        let (pe, ce) = (p.b.handles.get(h).unwrap(), c.b.handles.get(h).unwrap());
        assert_eq!((pe.access, pe.inherit, pe.protect), (ce.access, ce.inherit, ce.protect), "{h:?}");
    }
    assert!(c.b.handles.get(private).is_err(), "a handle that is not inheritable stays behind");
    // The child's std handles went to the lowest free values.
    assert!(c.b.std_handles.iter().all(|h| ![f, ev, m, section].contains(h)));

    // One file position: each process moves the other's.
    assert_eq!(c.position(f), 5);
    assert_eq!(c.write(f, b" world", None), NtStatus::SUCCESS);
    assert_eq!(p.position(f), 11);
    assert_eq!(p.read(f, 64, Some(0)), (NtStatus::SUCCESS, b"hello world".to_vec()));
    assert_eq!(c.position(f), 11, "a synchronous read sets the position after what it read");

    // One event.
    assert_eq!(p.inh_poll(ev), NtStatus::TIMEOUT);
    assert_eq!(c.call(RawCall::new(Sysno::NtSetEvent, &[ev.0, 0])), NtStatus::SUCCESS);
    assert_eq!(p.inh_poll(ev), NtStatus::SUCCESS);
    assert_eq!(c.inh_poll(ev), NtStatus::TIMEOUT, "auto-reset: taken once across both");

    // One mutex, found by name in the child too (D273).
    assert_eq!(c.inh_poll_as(&CHILD, m), NtStatus::SUCCESS);
    let (st, by_name) = c.open_mutant(r"\BaseNamedObjects\inherit-m");
    assert_eq!(st, NtStatus::SUCCESS);
    assert_eq!(p.inh_poll(m), NtStatus::TIMEOUT, "owned by the child's thread");
    assert_eq!(c.call_as(&CHILD, RawCall::new(Sysno::NtReleaseMutant, &[by_name.0, 0])), NtStatus::SUCCESS);
    assert_eq!(p.inh_poll(m), NtStatus::SUCCESS);

    // One section backing.
    let Object::Section(ps) = &p.b.handles.get(section).unwrap().object else { panic!("section") };
    let Object::Section(cs) = &c.b.handles.get(section).unwrap().object else { panic!("section") };
    let pf = std::fs::File::from(ps.core.backing.descriptor().try_clone_to_owned().unwrap());
    let cf = std::fs::File::from(cs.core.backing.descriptor().try_clone_to_owned().unwrap());
    pf.write_all_at(b"from the parent", 0x1000).unwrap();
    let mut got = [0u8; 15];
    cf.read_exact_at(&mut got, 0x1000).unwrap();
    assert_eq!(&got, b"from the parent");
    assert_eq!((cs.core.size(), cs.core.protection, cs.core.file), (0x2000, PAGE_READWRITE, false));
}

/// NT layers that never joined a prefix region (unit tests, embeddings
/// without a prefix) keep separate namespaces (D223, D273); real roots join
/// the region (D537, the next test).
#[test]
fn a_name_in_one_family_is_not_found_by_a_root_outside_the_region() {
    let mut p = T::new("inherit-root-a");
    let e = p.inh_event(Some(r"\BaseNamedObjects\only-in-a"));
    p.inheritable(e);
    let export = p.b.export_inheritable(None, 40, &[]).unwrap();
    let mut c = child_of(&p, &export, "inherit-root-a-child").unwrap();
    export.commit();
    let oa = c.oa_named(Some(r"\BaseNamedObjects\only-in-a"));
    let (st, _) = c.out_handle(RawCall::new(Sysno::NtOpenEvent, &[OUT, event::ALL_ACCESS as u64, oa]));
    assert_eq!(st, NtStatus::SUCCESS, "found within the family");
    // A separate root launch: its own NT layer, no family.
    let mut other = T::new("inherit-root-b");
    let oa = other.oa_named(Some(r"\BaseNamedObjects\only-in-a"));
    let (st, _) = other.out_handle(RawCall::new(Sysno::NtOpenEvent, &[OUT, event::ALL_ACCESS as u64, oa]));
    assert_eq!(st, NtStatus::OBJECT_NAME_NOT_FOUND, "no region joined: separate namespaces (D273, D537)");
}

#[test]
fn objects_that_do_not_transfer_end_the_export_and_roll_it_back() {
    for which in ["thread", "delete-on-close"] {
        let mut p = T::new(&format!("inherit-refuse-{which}"));
        let ev = p.inh_event(None);
        p.inheritable(ev);
        let h = match which {
            "thread" => {
                let (st, h) = p.out_handle(RawCall::new(
                    Sysno::NtDuplicateObject,
                    &[u64::MAX, u64::MAX - 1, u64::MAX, OUT, 0, 0, nt_types::file::duplicate::SAME_ACCESS as u64],
                ));
                assert_eq!(st, NtStatus::SUCCESS);
                h
            }
            _ => {
                let (st, h) = p.create(
                    0,
                    r"\??\C:\app\doomed.txt",
                    RW | acc::DELETE,
                    disp::FILE_OVERWRITE_IF,
                    SYNC | opt::FILE_DELETE_ON_CLOSE,
                );
                assert_eq!(st, NtStatus::SUCCESS);
                h
            }
        };
        p.inheritable(h);
        assert_eq!(p.b.export_inheritable(None, 40, &[]).unwrap_err(), NtStatus::NOT_SUPPORTED, "{which}");
        let fam = p.b.engine.family().unwrap().clone();
        assert_eq!(fam.member_info(1), None, "{which}: the child's reservation was rolled back");
        // Without that handle the export goes through.
        p.b.handles.get_mut(h).unwrap().inherit = false;
        let export = p.b.export_inheritable(None, 40, &[]).unwrap();
        // The standard handles (inheritable, D328) and the one handle.
        assert_eq!(export.records.len(), 4, "{which}");
        drop(export);
        assert_eq!(fam.member_info(1), None, "an export dropped without commit is rolled back");
    }
}

#[test]
fn an_attribute_list_names_only_inheritable_handles() {
    let mut p = T::new("inherit-list");
    let a = p.inh_event(None);
    let b = p.inh_event(None);
    p.inheritable(a);
    p.inheritable(b);
    let export = p.b.export_inheritable(Some(&[b]), 40, &[]).unwrap();
    assert_eq!(export.records.iter().map(|r| r.value).collect::<Vec<_>>(), vec![b.0]);
    drop(export);
    let c = p.inh_event(None);
    assert_eq!(p.b.export_inheritable(Some(&[c]), 40, &[]).unwrap_err(), NtStatus::INVALID_PARAMETER);
    assert_eq!(p.b.export_inheritable(Some(&[Handle(0x400)]), 40, &[]).unwrap_err(), NtStatus::INVALID_HANDLE);
}

#[test]
fn an_import_refuses_inconsistent_records_before_building_anything() {
    let mut p = T::new("inherit-bad");
    let ev = p.inh_event(None);
    p.inheritable(ev);
    let (st, f) = p.create(0, r"\??\C:\app\bad.txt", RW, disp::FILE_OVERWRITE_IF, SYNC);
    assert_eq!(st, NtStatus::SUCCESS);
    p.inheritable(f);
    let export = p.b.export_inheritable(None, 40, &[]).unwrap();
    let fam = attach(&export);
    let fds = || fds_of(&export);
    let good = export.records.clone();
    let mut dup = good.clone();
    dup[1].value = dup[0].value;
    let mut unaligned = good.clone();
    unaligned[0].value = 6;
    let mut out_of_range = good.clone();
    for r in &mut out_of_range {
        if let Inherited::File { fd, .. } = &mut r.object {
            *fd = 99;
        }
    }
    let mut stale = good.clone();
    for r in &mut stale {
        if let Inherited::Sync { id, .. } = &mut r.object {
            id.generation += 1;
        }
    }
    for (what, records, status) in [
        ("repeated value", dup, NtStatus::INVALID_PARAMETER),
        ("unaligned value", unaligned, NtStatus::INVALID_PARAMETER),
        ("descriptor out of range", out_of_range, NtStatus::INVALID_PARAMETER),
        ("stale generation", stale, NtStatus::INVALID_HANDLE),
    ] {
        let r = child_with(fam.clone(), &records, fds(), &format!("inherit-bad-{}", what.replace(' ', "-")));
        assert_eq!(r.err(), Some(status), "{what}");
    }
    assert!(child_with(fam, &good, fds(), "inherit-bad-good").is_ok());
}

#[test]
fn ids_come_from_one_family_allocator_once_a_family_exists() {
    let mut p = T::new("inherit-ids");
    let before = p.b.client_ids.allocate().unwrap();
    let fam = p.b.family().unwrap();
    let after = p.b.client_ids.allocate().unwrap();
    assert_eq!(after, before + 4, "the arena continues the process's own counter");
    let e = p.inh_event(None);
    p.inheritable(e);
    let export = p.b.export_inheritable(None, fam.allocate_id().unwrap() as u32, &[]).unwrap();
    let mut c = child_of(&p, &export, "inherit-ids-child").unwrap();
    export.commit();
    let mut ids = vec![
        p.b.client_ids.allocate().unwrap(),
        c.b.client_ids.allocate().unwrap(),
        p.b.client_ids.allocate().unwrap(),
        c.b.client_ids.allocate().unwrap(),
    ];
    let n = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), n, "never reused across members");
    assert!(ids.windows(2).all(|w| w[1] > w[0]));
    // Pseudo-handles stay each process's own.
    assert_eq!(c.inh_poll(Handle::CURRENT_PROCESS), NtStatus::TIMEOUT, "the child's own process, still running");
}

// ----- family timers (D277) -----

const REAL: u64 = 0x01DB_0000_0000_0000;

impl T {
    /// An inheritable synchronization timer.
    fn inh_timer(&mut self) -> Handle {
        let oa = self.oa_named(None);
        let (st, h) = self.out_handle(RawCall::new(Sysno::NtCreateTimer, &[OUT, 0x1F_0003, oa, 1]));
        assert_eq!(st, NtStatus::SUCCESS);
        self.inheritable(h);
        h
    }

    fn fam_set_timer(&mut self, ctx: &CallCtx, h: Handle, due: i64, period: u32, routine: u64, now: u64) {
        let req = crate::timers::SetTimer { due, routine, context: 7, resume: false, period };
        assert_eq!(self.b.set_timer(ctx, h, req, now).map(|r| r.1), Ok(NtStatus::SUCCESS));
    }
}

/// A parent with an inheritable timer and the child that inherited it.
fn timer_pair(name: &str) -> (T, T, Handle) {
    let mut p = T::new(&format!("{name}-parent"));
    let t = p.inh_timer();
    let export = p.b.export_inheritable(None, 40, &[]).unwrap();
    let c = child_of(&p, &export, &format!("{name}-child")).unwrap();
    export.commit();
    (p, c, t)
}

#[test]
fn a_family_timer_fires_once_in_its_driver_and_signals_every_member() {
    let (mut p, mut c, t) = timer_pair("ftimer");
    assert!(p.b.has_family_timers() && c.b.has_family_timers());
    // The child sets it: the child drives it.
    c.fam_set_timer(&CHILD, t, -10_000, 0, 0, 1_000_000);
    assert_eq!(p.b.fire_due(2_000_000, REAL).signalled, 0, "the parent does not drive it");
    assert_eq!(p.inh_poll(t), NtStatus::TIMEOUT);
    assert_eq!(c.b.fire_due(2_000_000, REAL).signalled, 1);
    assert_eq!(c.b.fire_due(3_000_000, REAL).signalled, 0, "one expiry");
    assert_eq!(p.inh_poll(t), NtStatus::SUCCESS, "set through the arena");
    assert_eq!(c.inh_poll_as(&CHILD, t), NtStatus::TIMEOUT, "a synchronization timer is taken once");
    // The parent re-sets it: now the parent drives it, and the child's old
    // state cannot fire.
    p.fam_set_timer(&CTX, t, -10_000, 0, 0, 5_000_000);
    assert_eq!(c.b.fire_due(9_000_000, REAL).signalled, 0);
    assert_eq!(p.b.fire_due(9_000_000, REAL).signalled, 1);
    assert_eq!(c.inh_poll_as(&CHILD, t), NtStatus::SUCCESS);
    // A cancel in one member disarms it for all.
    p.fam_set_timer(&CTX, t, -10_000, 0, 0, 10_000_000);
    assert_eq!(c.b.cancel_timer(t), Ok(false));
    assert_eq!(p.b.fire_due(20_000_000, REAL).signalled, 0, "cancelled by the child");
}

#[test]
fn a_member_that_holds_a_timer_it_does_not_drive_watches_for_orphans() {
    let (mut p, mut c, t) = timer_pair("fwatch");
    c.fam_set_timer(&CHILD, t, -10_000_000, 0, 0, 1_000_000);
    p.b.fire_due(1_000_000, REAL);
    let (mono, _) = p.b.timer_deadlines();
    assert_eq!(mono, Some(1_000_000 + 250 * 10_000), "a 250 ms watch tick");
    let (mono, _) = c.b.timer_deadlines();
    assert_eq!(mono, Some(11_000_000), "the driver's own deadline");
}

#[test]
fn a_timer_whose_driver_died_is_adopted_and_fires_once() {
    let (mut p, mut c, t) = timer_pair("fadopt");
    c.fam_set_timer(&CHILD, t, -10_000, 2, 0, 1_000_000);
    drop(c);
    let fam = p.b.engine.family().unwrap().clone();
    fam.sweep();
    // Overdue by many periods: it fires once, then every period.
    assert_eq!(p.b.fire_due(50_000_000, REAL).signalled, 1);
    assert_eq!(p.inh_poll(t), NtStatus::SUCCESS);
    assert_eq!(p.b.fire_due(50_000_000 + 20_000, REAL).signalled, 1, "periodic, now driven here");
}

#[test]
fn a_timer_with_an_apc_of_a_dead_driver_is_cancelled() {
    let (mut p, mut c, t) = timer_pair("fapc");
    c.fam_set_timer(&CHILD, t, -10_000, 0, 0x1000, 1_000_000);
    drop(c);
    p.b.engine.family().unwrap().sweep();
    assert_eq!(p.b.fire_due(50_000_000, REAL).signalled, 0, "its setting thread is gone (D253)");
    assert_eq!(p.inh_poll(t), NtStatus::TIMEOUT);
}

#[test]
fn an_armed_timer_exported_keeps_its_driver() {
    let mut p = T::new("farmed-parent");
    let t = p.inh_timer();
    p.fam_set_timer(&CTX, t, -10_000, 0, 0, 1_000_000);
    let export = p.b.export_inheritable(None, 40, &[]).unwrap();
    let mut c = child_of(&p, &export, "farmed-child").unwrap();
    export.commit();
    assert_eq!(c.b.fire_due(2_000_000, REAL).signalled, 0);
    assert_eq!(p.b.fire_due(2_000_000, REAL).signalled, 1, "the exporter drives it");
    assert_eq!(c.inh_poll_as(&CHILD, t), NtStatus::SUCCESS);
}

#[test]
fn an_inherited_port_is_one_port() {
    let mut p = T::new("fport-parent");
    let (st, port) = p.out_handle(RawCall::new(Sysno::NtCreateIoCompletion, &[OUT, 0x1F_0003, 0, 2]));
    assert_eq!(st, NtStatus::SUCCESS);
    p.inheritable(port);
    let export = p.b.export_inheritable(None, 40, &[]).unwrap();
    let mut c = child_of(&p, &export, "fport-child").unwrap();
    export.commit();
    // NtSetIoCompletion in the child, NtRemoveIoCompletion in the parent.
    let set = [port.0, 0x1122_3344_5566_7788, 0x99, 0xC000_0005, 0x42];
    assert_eq!(c.call_as(&CHILD, RawCall::new(Sysno::NtSetIoCompletion, &set)), NtStatus::SUCCESS);
    let timeout = field!(buf(), Buf.slot_c).cast::<i64>();
    p.m.write_pod(timeout, &0).unwrap();
    let out = GuestPtr::<CompletionOut>::new(BUF);
    let (key, context) = (field!(out, CompletionOut.key), field!(out, CompletionOut.context));
    let rm = [port.0, key.addr(), context.addr(), IOSB, timeout.addr()];
    assert_eq!(p.call(RawCall::new(Sysno::NtRemoveIoCompletion, &rm)), NtStatus::SUCCESS);
    assert_eq!(p.m.read_pod(key).unwrap(), 0x1122_3344_5566_7788, "the key");
    assert_eq!(p.m.read_pod(context).unwrap(), 0x99, "the context");
    assert_eq!(p.m.read_pod(information(IOSB)).unwrap(), 0x42);
    // The parent closes its handle; the child's keeps the port open.
    assert_eq!(p.close(port), NtStatus::SUCCESS);
    assert_eq!(c.call_as(&CHILD, RawCall::new(Sysno::NtSetIoCompletion, &set)), NtStatus::SUCCESS);
}

#[test]
fn an_inherited_pipe_end_is_one_open_description_and_the_export_keeps_no_copy() {
    use super::m9_pipes::Create;
    use nt_types::file::info_class as ic;
    let mut p = T::new("inherit-pipe-parent");
    let (r, w) = p.anon(Create::default());
    // An asynchronous instance too: its end's event becomes a family object.
    let (ar, aw) = p.anon(Create { options: 0, ..Create::default() });
    for h in [r, w, aw] {
        p.inheritable(h);
    }
    // The pipe root does not transfer (D282).
    let root = p.pipe_root();
    p.inheritable(root);
    assert_eq!(p.b.export_inheritable(None, 40, &[]).unwrap_err(), NtStatus::NOT_SUPPORTED);
    assert_eq!(p.close(root), NtStatus::SUCCESS);

    let export = p.b.export_inheritable(None, 40, &[]).unwrap();
    // The pipe ends and the standard handles (inheritable, D328).
    assert!(
        export
            .records
            .iter()
            .all(|r| matches!(r.object.kind(), crate::inherit::kind::PIPE | crate::inherit::kind::STD_STREAM))
    );
    let mut c = child_of(&p, &export, "inherit-pipe-child").unwrap();
    // The ack: the parent's copies go with the committed export.
    export.commit();
    for h in [r, w, aw] {
        let (pe, ce) = (p.b.handles.get(h).unwrap(), c.b.handles.get(h).unwrap());
        assert_eq!((pe.access, pe.inherit, pe.protect), (ce.access, ce.inherit, ce.protect), "{h:?}");
    }
    assert!(c.b.handles.get(ar).is_err(), "not inheritable, not there");
    // A write in the child is read in the parent.
    assert_eq!(c.write(w, b"from the child", None), NtStatus::SUCCESS);
    assert_eq!(p.read(r, 64, None), (NtStatus::SUCCESS, b"from the child".to_vec()));
    // The child's end answers as the parent's: the client end, the quotas.
    assert_eq!(c.query_file(w, ic::FILE_PIPE_LOCAL_INFORMATION, 40), NtStatus::SUCCESS);
    assert_eq!(c.words(10), [0, 2, 1, 1, 4096, 0, 4096, 4096, 3, 0]);
    // One description: the nonblocking flag is shared.
    assert_eq!(p.set_pipe(w, 0, 1, 8), NtStatus::SUCCESS);
    assert_eq!(c.query_file(w, ic::FILE_PIPE_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(c.words(2), [0, 1]);
    // The asynchronous end stays asynchronous in the child.
    let Object::File(f) = &c.b.handles.get(aw).unwrap().object else { panic!("a file object") };
    assert!(f.signal.is_some() && f.pipe.is_some());
    // End of file once both processes closed the write end: no copy of it
    // survives the export. (The read end is nonblocking here, so a copy
    // left behind shows as STATUS_PIPE_EMPTY instead of a hang.)
    assert_eq!(p.set_pipe(r, 0, 1, 8), NtStatus::SUCCESS);
    assert_eq!(p.close(w), NtStatus::SUCCESS);
    assert_eq!(p.read(r, 8, None).0, NtStatus::PIPE_EMPTY, "the child still holds the write end");
    assert_eq!(c.close(w), NtStatus::SUCCESS);
    assert_eq!(p.read(r, 8, None).0, NtStatus::PIPE_BROKEN);
}

/// D328: a process's own standard handles are inheritable; a creation
/// without inheritance copies the creator's standard handles into the child
/// at values of its own (inheritable there), NULL stays NULL, and a value
/// copied as it is may name nothing in the child.
#[test]
fn standard_handles_duplicate_into_the_child_and_values_may_dangle() {
    use crate::inherit::StdSource;
    let mut p = T::new("std-parent");
    for h in [Handle::STD_INPUT, Handle::STD_OUTPUT, Handle::STD_ERROR] {
        assert!(p.b.handles.get(h).unwrap().inherit, "{h:?}");
    }
    let (st, f) = p.create(0, r"\??\C:\app\std.txt", RW, disp::FILE_OVERWRITE_IF, SYNC);
    assert_eq!(st, NtStatus::SUCCESS);
    assert!(!p.b.handles.get(f).unwrap().inherit);
    let export = p.b.export_inheritable(Some(&[]), 40, &[f, Handle::STD_ERROR, Handle(0x4000)]).unwrap();
    assert_eq!(export.duplicates, vec![Some(4), Some(8), None], "the lowest free values; nothing at 0x4000");
    let fam = attach(&export);
    let std = [StdSource::Value(4), StdSource::Value(0x400), StdSource::Null];
    let mut c = child_with_std(fam, &export.records, fds_of(&export), "std-child", std).unwrap();
    export.commit();
    assert_eq!(c.b.std_handles, [Handle(4), Handle(0x400), Handle::NULL]);
    let e = c.b.handles.get(Handle(4)).unwrap();
    assert!(e.inherit && !e.protect, "a duplicate is inheritable in the child");
    assert!(matches!(c.b.handles.get(Handle(8)).unwrap().object, Object::StdStream(StdStream::Stderr)));
    assert!(c.b.handles.get(Handle(0x400)).is_err(), "a copied value that names nothing");
    // One object: the child's write shows through the parent's handle.
    assert_eq!(c.write(Handle(4), b"dup", Some(0)), NtStatus::SUCCESS);
    assert_eq!(p.read(f, 16, Some(0)), (NtStatus::SUCCESS, b"dup".to_vec()));
}

/// A root that joined the prefix region in `run` (D537), with its sections
/// in `run/sections/` as in a real prefix.
fn root_in(run: &std::path::Path, name: &str) -> T {
    let dirs = Dirs::new(name);
    let vfs = Vfs::new(&Roots { drive_c: &dirs.base, system32: Some(&dirs.path("system32")), work: None }).unwrap();
    std::fs::create_dir_all(dirs.path(".pipes")).unwrap();
    assert!(vfs.set_pipe_root(&dirs.path(".pipes")));
    assert!(vfs.set_run_dir(run));
    let streams = Streams::new(Box::new(&b""[..]), Box::new(Capture::default()), Box::new(Capture::default()));
    let m = VecMemory::new();
    m.map(BUF, 0x1_0000).map(IOSB, 16).map(OUT, 16).map(OA, 0x100).map(NAME, 0x1000);
    let mut t =
        T { b: NtLayer::new(streams, vfs, SYSTEM), m, out: Capture::default(), err: Capture::default(), _dirs: dirs };
    t.b.join_prefix().unwrap();
    t
}

#[test]
fn roots_that_join_the_prefix_region_share_names_sections_and_ids() {
    let run = std::env::temp_dir().join(format!("minwine-region-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&run);
    std::fs::create_dir_all(&run).unwrap();
    let mut a = root_in(&run, "region-a");
    let mut b = root_in(&run, "region-b");
    // Ids from the region: the first root gets D40's, the second the next.
    assert_eq!((a.b.process_id(), a.b.main_thread_id), (8, 12));
    assert_eq!((b.b.process_id(), b.b.main_thread_id), (16, 20));
    assert!(run.join("objects").is_file());
    let b_ctx = CallCtx { pid: 16, tid: 20 };
    // A named event made by one root is opened by the other (D532).
    let e = a.inh_event(Some(r"\BaseNamedObjects\in-the-prefix"));
    let oa = b.oa_named(Some(r"\BaseNamedObjects\in-the-prefix"));
    b.m.write_u64(OUT, 0).unwrap();
    let st = b.call_as(&b_ctx, RawCall::new(Sysno::NtOpenEvent, &[OUT, event::ALL_ACCESS as u64, oa]));
    assert_eq!(st, NtStatus::SUCCESS, "found from another root");
    let be = Handle(b.m.read_u64(OUT).unwrap());
    assert_eq!(b.call_as(&b_ctx, RawCall::new(Sysno::NtSetEvent, &[be.0, 0])), NtStatus::SUCCESS);
    assert_eq!(a.inh_poll(e), NtStatus::SUCCESS, "the other root's set is seen");
    // A named section too.
    a.m.write_pod(SIZE, &0x2000).unwrap();
    let oa = a.oa_named(Some(r"\BaseNamedObjects\prefix-section"));
    let (st, _sec) = a.out_handle(RawCall::new(
        Sysno::NtCreateSection,
        &[OUT, s::ALL_ACCESS as u64, oa, SIZE.addr(), PAGE_READWRITE as u64, sec::COMMIT as u64, 0],
    ));
    assert_eq!(st, NtStatus::SUCCESS);
    let oa = b.oa_named(Some(r"\BaseNamedObjects\prefix-section"));
    b.m.write_u64(OUT, 0).unwrap();
    let st = b.call_as(&b_ctx, RawCall::new(Sysno::NtOpenSection, &[OUT, s::MAP_READ as u64, oa]));
    assert_eq!(st, NtStatus::SUCCESS, "a section of another root");
    // And the other root's process, by id (D534).
    // No name (the root is already 0), and the CLIENT_ID.
    a.m.write_pod(GuestPtr::new(OA), &ObjectAttributes::new(0, 0)).unwrap();
    const CID: u64 = BUF + 0xC000;
    a.m.write_pod(GuestPtr::new(CID), &ClientId { unique_process: 16, unique_thread: 0 }).unwrap();
    let (st, _) = a.out_handle(RawCall::new(Sysno::NtOpenProcess, &[OUT, 0x0010_1000, OA, CID]));
    assert_eq!(st, NtStatus::SUCCESS, "OpenProcess on another root");
    drop((a, b));
    let _ = std::fs::remove_dir_all(&run);
}

/// Two roots of a fresh prefix region, and the region's directory.
fn two_roots(name: &str) -> (std::path::PathBuf, T, T) {
    let run = std::env::temp_dir().join(format!("minwine-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&run);
    std::fs::create_dir_all(&run).unwrap();
    let (a, b) = (root_in(&run, &format!("{name}-a")), root_in(&run, &format!("{name}-b")));
    (run, a, b)
}

impl T {
    /// OBJECT_ATTRIBUTES at `OA` naming `name`, with `attributes`.
    fn oa_with(&self, name: &str, attributes: u32) -> u64 {
        let oa = self.oa_named(Some(name));
        let at = field!(GuestPtr::<ObjectAttributes>::new(OA), ObjectAttributes.attributes);
        self.m.write_pod(at, &attributes).unwrap();
        oa
    }

    /// Create the event, mutex or semaphore `name`.
    fn create_named(&mut self, nr: Sysno, name: &str, attributes: u32) -> (NtStatus, Handle) {
        let oa = self.oa_with(name, attributes);
        const ALL: u64 = 0x1F_0003;
        self.out_handle(match nr {
            Sysno::NtCreateEvent => RawCall::new(nr, &[OUT, ALL, oa, event::NOTIFICATION as u64, 0]),
            Sysno::NtCreateMutant => RawCall::new(nr, &[OUT, mutant::ALL_ACCESS as u64, oa, 0]),
            Sysno::NtCreateSemaphore => RawCall::new(nr, &[OUT, ALL, oa, 0, 5]),
            other => panic!("not one of the three: {other:?}"),
        })
    }

    /// The request of a pagefile section `name` of `size` bytes.
    fn section_request(&self, name: &str, attributes: u32, size: i64) -> NtRequest {
        self.m.write_pod(SIZE, &size).unwrap();
        let oa = self.oa_with(name, attributes);
        let c = RawCall::new(
            Sysno::NtCreateSection,
            &[OUT, s::ALL_ACCESS as u64, oa, SIZE.addr(), PAGE_READWRITE as u64, sec::COMMIT as u64, 0],
        );
        nt_abi::decode(&c, &self.m, &Limits::default()).unwrap()
    }

    fn create_section(&mut self, name: &str, attributes: u32, size: i64) -> (NtStatus, Handle) {
        let r = self.section_request(name, attributes, size);
        match self.b.handle(&CTX, r) {
            NtReply::Handle { status, handle, .. } => (status, handle),
            NtReply::Status(s) => (s, Handle::NULL),
            other => panic!("{other:?}"),
        }
    }
}

/// D1257: processes that create one name at the same moment get one object.
/// With `OBJ_OPENIF`, which every Win32 create passes, one of them makes it
/// and the other opens it; neither is told of a collision.
#[test]
fn roots_that_create_one_name_at_once_get_one_object() {
    const ROUNDS: usize = 1500;
    let (run, mut a, mut b) = two_roots("name-race");
    let kinds = [Sysno::NtCreateEvent, Sysno::NtCreateMutant, Sysno::NtCreateSemaphore];
    for (attributes, second) in [(OBJ_OPENIF, NtStatus::OBJECT_NAME_EXISTS), (0, NtStatus::OBJECT_NAME_COLLISION)] {
        let start = std::sync::Barrier::new(2);
        let race = |t: &mut T| {
            let mut made = Vec::new();
            for i in 0..ROUNDS {
                let name = format!(r"\BaseNamedObjects\race-{attributes}-{i}");
                start.wait();
                made.push(t.create_named(kinds[i % 3], &name, attributes));
                // Both have it before either closes it.
                start.wait();
                if i % 3 == 0 && attributes != 0 && made[i].0.is_success() {
                    // Each sets the event only the other then waits for.
                    let h = made[i].1;
                    if made[i].0 == NtStatus::SUCCESS {
                        assert_eq!(t.call(RawCall::new(Sysno::NtSetEvent, &[h.0, 0])), NtStatus::SUCCESS);
                    }
                    start.wait();
                    assert_eq!(t.inh_poll(h), NtStatus::SUCCESS, "round {i}: one event");
                } else if i % 3 == 0 && attributes != 0 {
                    start.wait();
                }
                start.wait();
                if made[i].1 != Handle::NULL {
                    assert_eq!(t.close(made[i].1), NtStatus::SUCCESS);
                }
            }
            made
        };
        let (of_a, of_b) = std::thread::scope(|sc| {
            let other = sc.spawn(|| race(&mut b));
            let of_a = race(&mut a);
            (of_a, other.join().unwrap())
        });
        for (i, (x, y)) in of_a.iter().zip(&of_b).enumerate() {
            let one_each = (x.0 == NtStatus::SUCCESS && y.0 == second) || (y.0 == NtStatus::SUCCESS && x.0 == second);
            assert!(one_each, "round {i}, attributes {attributes:#x}: {:?} and {:?}", x.0, y.0);
        }
    }
    assert_eq!(a.b.family().unwrap().objects_in_use(), 0, "every object went with its last handle");
    drop((a, b));
    let _ = std::fs::remove_dir_all(&run);
}

/// D1257: a section's name that another root makes between this create's
/// phases 1 and 3 is opened with `OBJ_OPENIF`, and collides without.
#[test]
fn a_section_another_root_makes_meanwhile_is_opened() {
    let (run, mut a, mut b) = two_roots("section-race");
    let begin = |t: &mut T, name: &str, attributes: u32| {
        let r = t.section_request(name, attributes, 0x1000);
        let Handled::Block(op) = t.b.dispatch(&CTX, r) else { panic!("phase 2 runs without the lock") };
        let Unblocked::Finish(f) = op.run() else { panic!("phase 3 follows") };
        f
    };
    let name = r"\BaseNamedObjects\raced-section";
    let ours = begin(&mut a, name, OBJ_OPENIF);
    let (st, theirs) = b.create_section(name, OBJ_OPENIF, 0x5000);
    assert_eq!(st, NtStatus::SUCCESS);
    let reply = a.b.finish(&CTX, ours);
    let NtReply::Handle { status, handle, .. } = reply else { panic!("a handle, not {reply:?}") };
    assert_eq!(status, NtStatus::OBJECT_NAME_EXISTS);
    let Object::Section(got) = &a.b.handles.get(handle).unwrap().object else { panic!("not a section") };
    assert_eq!(got.core.size(), 0x5000, "theirs, not ours");
    let files = || std::fs::read_dir(run.join("sections")).unwrap().count();
    assert_eq!(files(), 1, "our file went with our section");
    // It lives until the last of the two closes it.
    assert_eq!(b.close(theirs), NtStatus::SUCCESS);
    assert_eq!(files(), 1);
    assert_eq!(a.close(handle), NtStatus::SUCCESS);
    assert_eq!(files(), 0);

    // Without OBJ_OPENIF the name collides.
    let ours = begin(&mut a, name, 0);
    let (_, theirs) = b.create_section(name, 0, 0x5000);
    let reply = a.b.finish(&CTX, ours);
    assert!(matches!(reply, NtReply::Status(NtStatus::OBJECT_NAME_COLLISION)), "{reply:?}");
    assert_eq!(b.close(theirs), NtStatus::SUCCESS);

    // An event of that name is not a section.
    let ours = begin(&mut a, name, OBJ_OPENIF);
    let (st, theirs) = b.create_named(Sysno::NtCreateEvent, name, 0);
    assert_eq!(st, NtStatus::SUCCESS);
    let reply = a.b.finish(&CTX, ours);
    assert!(matches!(reply, NtReply::Status(NtStatus::OBJECT_TYPE_MISMATCH)), "{reply:?}");
    assert_eq!(b.close(theirs), NtStatus::SUCCESS);
    assert_eq!((files(), a.b.family().unwrap().objects_in_use()), (0, 0));
    drop((a, b));
    let _ = std::fs::remove_dir_all(&run);
}

/// D1257: an event, mutex or semaphore cannot take or open the name of
/// another root's section, as within one process, and the attempt leaves
/// this root no reference to it.
#[test]
fn another_roots_section_name_is_a_type_mismatch_and_keeps_no_reference() {
    let (run, mut a, mut b) = two_roots("name-types");
    let name = r"\BaseNamedObjects\a-section";
    let (st, h) = a.create_section(name, 0, 0x1000);
    assert_eq!(st, NtStatus::SUCCESS);
    for nr in [Sysno::NtCreateEvent, Sysno::NtCreateMutant, Sysno::NtCreateSemaphore] {
        // As in the section's own process.
        for t in [&mut a, &mut b] {
            assert_eq!(t.create_named(nr, name, OBJ_OPENIF).0, NtStatus::OBJECT_TYPE_MISMATCH);
            assert_eq!(t.create_named(nr, name, 0).0, NtStatus::OBJECT_NAME_COLLISION);
        }
    }
    assert_eq!(a.open_mutant(name).0, NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(b.open_mutant(name).0, NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(a.close(h), NtStatus::SUCCESS);
    assert_eq!(b.b.family().unwrap().objects_in_use(), 0, "gone with its only handle");
    assert_eq!(b.open_mutant(name).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    drop((a, b));
    let _ = std::fs::remove_dir_all(&run);
}
