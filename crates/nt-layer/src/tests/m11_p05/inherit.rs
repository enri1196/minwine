//! What a child inherits of this package's objects (D1301): a parent's export
//! and a child's import between two NT layers, as in `tests/inherit.rs`.

use super::super::inherit::child_of;
use super::*;
use nt_types::sync::directory as dir;

const LOCAL: &str = r"\Sessions\1\BaseNamedObjects";
const EVENT: u64 = 0x001F_0003;

impl T {
    /// A child with every inheritable handle of this process, at its value.
    fn child(&mut self, name: &str) -> T {
        let export = self.b.export_inheritable(None, 40, &[]).unwrap();
        let t = child_of(self, &export, name).unwrap();
        export.commit();
        t
    }

    fn passes(&mut self, handles: &[u64]) {
        for &h in handles {
            self.b.handles.get_mut(Handle(h)).unwrap().inherit = true;
        }
    }

    fn event_in(&mut self, nr: Sysno, root: u64, name: &str) -> (NtStatus, u64) {
        self.m.write_u64(OUT, 0).unwrap();
        let oa = self.oa_under(root, name, 0);
        let s = self.nt(nr, &[OUT, EVENT, oa, 0, 0][..nr.desc().argc as usize]);
        (s, self.m.read_u64(OUT).unwrap())
    }

    fn compare(&mut self, a: u64, b: u64) -> NtStatus {
        self.nt(Sysno::NtCompareObjects, &[a, b])
    }

    fn a_copy(&mut self, h: u64) -> u64 {
        self.new_handle(Sysno::NtDuplicateObject, &[ME, h, ME, OUT, 0, 0, 2])
    }

    fn a_directory(&mut self, oa: u64) -> u64 {
        self.new_handle(Sysno::NtCreateDirectoryObjectEx, &[OUT, u64::from(dir::ALL_ACCESS), oa, 0, 0])
    }
}

#[test]
fn directories_and_links_are_the_parents() {
    let mut p = T::new("p05-inh-dir");
    let oa = p.oa_under(0, &format!(r"{LOCAL}\Shared"), 0);
    let named = p.a_directory(oa);
    let (unnamed, twin) = (p.a_directory(0), p.a_copy(named));
    let target: Vec<u8> = LOCAL.encode_utf16().flat_map(u16::to_le_bytes).collect();
    p.poke(IN + 16, &target);
    let us = p.string(IN, target.len() / 2, IN + 16);
    let oa = p.oa_under(named, "l", 0);
    let link = p.new_handle(Sysno::NtCreateSymbolicLinkObject, &[OUT, 0xF_0001, oa, us]);
    let (_, e) = p.event_in(Sysno::NtCreateEvent, named, "e");
    p.passes(&[named, unnamed, twin, link]);
    let mut c = p.child("p05-inh-dir-c");
    assert_eq!((c.compare(named, twin), c.compare(named, unnamed)), (NtStatus::SUCCESS, NtStatus::NOT_SAME_OBJECT));
    // What is in them is the same, whoever made it.
    let (s, there) = c.event_in(Sysno::NtOpenEvent, named, "e");
    assert_eq!((s, c.nt(Sysno::NtSetEvent, &[there, 0])), (NtStatus::SUCCESS, NtStatus::SUCCESS));
    p.poke(LEN, &0i64.to_le_bytes());
    assert_eq!(p.nt(Sysno::NtWaitForSingleObject, &[e, 0, LEN]), NtStatus::SUCCESS);
    let (_, _made) = c.event_in(Sysno::NtCreateEvent, unnamed, "of the child");
    assert_eq!(p.event_in(Sysno::NtOpenEvent, unnamed, "of the child").0, NtStatus::SUCCESS);
    // The names are there while the child's handles are.
    for h in [named, twin, link] {
        assert_eq!(p.nt(Sysno::NtClose, &[h]), NtStatus::SUCCESS);
    }
    assert_eq!(p.event_in(Sysno::NtOpenEvent, 0, &format!(r"{LOCAL}\Shared\e")).0, NtStatus::SUCCESS);
    let (_, _x) = c.event_in(Sysno::NtCreateEvent, 0, &format!(r"{LOCAL}\Shared\l\x"));
    assert_eq!(p.event_in(Sysno::NtOpenEvent, 0, &format!(r"{LOCAL}\x")).0, NtStatus::SUCCESS);
    for h in [named, twin, link] {
        assert_eq!(c.nt(Sysno::NtClose, &[h]), NtStatus::SUCCESS);
    }
    assert_eq!(p.event_in(Sysno::NtOpenEvent, 0, &format!(r"{LOCAL}\Shared\e")).0, NtStatus::OBJECT_PATH_NOT_FOUND);
}

#[test]
fn a_deleted_directory_name_is_not_the_childs() {
    // Inherited under a name that another directory has by then.
    let mut p = T::new("p05-inh-old");
    let (header, text) = ([1u32, 1, 32, 0], [1u32, 10, 0x0061_0061 & 0xFFFF, 0]);
    let boundary = p.put_words(IN, &header);
    p.put_words(IN + 16, &text);
    let create = |t: &mut T, nr| {
        t.m.write_u64(OUT, 0).unwrap();
        let s = t.nt(nr, &[OUT, u64::from(dir::ALL_ACCESS), 0, boundary]);
        (s, t.m.read_u64(OUT).unwrap())
    };
    let (s, old) = create(&mut p, Sysno::NtCreatePrivateNamespace);
    assert_eq!(s, NtStatus::SUCCESS);
    let (_, e) = p.event_in(Sysno::NtCreateEvent, old, "e");
    assert_eq!(p.nt(Sysno::NtDeletePrivateNamespace, &[old]), NtStatus::SUCCESS);
    let (s, new) = create(&mut p, Sysno::NtCreatePrivateNamespace);
    assert_eq!(s, NtStatus::SUCCESS);
    p.passes(&[old, new, e]);
    let mut c = p.child("p05-inh-old-c");
    c.put_words(IN, &header);
    c.put_words(IN + 16, &text);
    c.m.write_u64(OUT, 0).unwrap();
    let open = RawCall::new(Sysno::NtOpenPrivateNamespace, &[OUT, u64::from(dir::ALL_ACCESS), 0, boundary]);
    // By the child's own thread, whose token it is.
    let s = c.call_as(&CallCtx { pid: 40, tid: 44 }, open);
    let found = c.m.read_u64(OUT).unwrap();
    assert_eq!((s, c.compare(found, new)), (NtStatus::SUCCESS, NtStatus::SUCCESS));
    assert_eq!(c.compare(found, old), NtStatus::NOT_SAME_OBJECT);
    // The inherited event and the one found by its name are one.
    let (s, by_name) = c.event_in(Sysno::NtOpenEvent, old, "e");
    assert_eq!((s, c.compare(by_name, e)), (NtStatus::SUCCESS, NtStatus::SUCCESS));
    assert_eq!(c.event_in(Sysno::NtOpenEvent, new, "e").0, NtStatus::OBJECT_NAME_NOT_FOUND);
}

#[test]
fn a_token_crosses_as_it_is() {
    let mut p = T::new("p05-inh-token");
    let own = p.new_handle(Sysno::NtOpenProcessToken, &[ME, 0xF_01FF, OUT]);
    // DISABLE_MAX_PRIVILEGE, and restricted by Everyone.
    p.put_words(IN, &[1, 0]);
    p.poke(IN + 8, &(IN + 64).to_le_bytes());
    p.put_words(IN + 16, &[0, 0]);
    p.poke(IN + 64, &[1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0]);
    let filtered = p.new_handle(Sysno::NtFilterToken, &[own, 1, 0, 0, IN, OUT]);
    let twin = p.a_copy(filtered);
    p.passes(&[own, filtered, twin]);
    let mut c = p.child("p05-inh-token-c");
    assert_eq!((c.compare(filtered, twin), c.compare(own, twin)), (NtStatus::SUCCESS, NtStatus::NOT_SAME_OBJECT));
    // Every class says what it says in the parent, the identifiers too.
    for h in [own, filtered] {
        for class in (1..=41).filter(|c| *c != 19) {
            let ask = |t: &mut T| {
                t.poke(INFO, &[0; 0x1000]);
                let s = t.nt(Sysno::NtQueryInformationToken, &[h, class, INFO, 0x1000, LEN]);
                (s, t.word(LEN), t.m.read_vec(INFO, 0x1000).unwrap())
            };
            let (a, b) = (ask(&mut p), ask(&mut c));
            assert!(a == b, "class {class}");
        }
    }
    // The bytes of a token are checked.
    let t = p.b.handles.get(Handle(filtered)).unwrap().object.clone();
    let Object::Token(t) = t else { panic!() };
    let bytes = t.pack();
    let back = crate::tokens::TokenObject::unpack(&bytes).unwrap();
    assert_eq!(back.pack(), bytes);
    for n in 0..bytes.len() {
        assert!(crate::tokens::TokenObject::unpack(&bytes[..n]).is_none(), "{n} bytes");
    }
    assert!(crate::tokens::TokenObject::unpack(&[&bytes[..], &[0]].concat()).is_none());
}

#[test]
fn the_system_objects_cross_and_a_process_state_does_not() {
    let mut p = T::new("p05-inh-known");
    let mut open = |nr, name: &str, access: u64| {
        let oa = p.oa_under(0, name, 0);
        p.new_handle(nr, &[OUT, access, oa])
    };
    let dlls = open(Sysno::NtOpenDirectoryObject, r"\KnownDlls", 1);
    let root = open(Sysno::NtOpenDirectoryObject, r"\", 1);
    let link = open(Sysno::NtOpenSymbolicLinkObject, r"\KnownDlls\KnownDllPath", 1);
    let session = open(Sysno::NtOpenSession, r"\KernelObjects\Session1", 1);
    let activity = p.new_handle(Sysno::NtAcquireProcessActivityReference, &[OUT, ME, 0]);
    let all = [dlls, root, link, session, activity];
    p.passes(&all);
    let mut c = p.child("p05-inh-known-c");
    for h in all {
        // ObjectTypeInformation and the name.
        for class in [2, 1] {
            let ask = |t: &mut T| {
                t.poke(INFO, &[0; 0x200]);
                (t.nt(Sysno::NtQueryObject, &[h, class, INFO, 0x200, LEN]), t.m.read_vec(INFO, 0x200).unwrap())
            };
            assert_eq!(ask(&mut p), ask(&mut c));
        }
    }
    // What backs a process's own queues, or holds one suspended, stays.
    let change = p.new_handle(Sysno::NtCreateProcessStateChange, &[OUT, 0xF_0001, 0, ME, 0]);
    let reserve = p.new_handle(Sysno::NtAllocateReserveObject, &[OUT, 0, 0]);
    for h in [change, reserve] {
        p.passes(&[h]);
        assert_eq!(p.b.export_inheritable(None, 40, &[]).err(), Some(NtStatus::NOT_SUPPORTED));
        // As a standard handle, it is none in the child.
        assert_eq!(p.b.export_inheritable(Some(&[]), 40, &[Handle(h)]).unwrap().duplicates, [None]);
        p.nt(Sysno::NtClose, &[h]);
    }
}

#[test]
fn both_ends_of_a_mailslot_cross() {
    let mut p = T::new("p05-inh-ms");
    let name = r"\??\mailslot\inherited";
    p.oa_under(0, name, 0);
    let slot = p.new_handle(Sysno::NtCreateMailslotFile, &[OUT, u64::from(acc::GENERIC_READ), OA, IOSB, 0, 9, 0, 0]);
    let access = u64::from(acc::GENERIC_WRITE | acc::SYNCHRONIZE);
    let open = [OUT, access, OA, IOSB, 0, 0, 3, 1, 0x20, 0, 0];
    let client = p.new_handle(Sysno::NtCreateFile, &open);
    p.passes(&[slot, client]);
    let mut c = p.child("p05-inh-ms-c");
    c.poke(IN, b"hello");
    assert_eq!(c.nt(Sysno::NtWriteFile, &[client, 0, 0, 0, IOSB, IN, 5, 0, 0]), NtStatus::SUCCESS);
    for h in [slot, client] {
        assert_eq!((p.slot_state(h), c.slot_state(h)), (([0, 9, 5, 1], -1), ([0, 9, 5, 1], -1)));
    }
    // A time one sets is the other's.
    p.poke(RESULT, &(-5i64).to_le_bytes());
    p.poke(IN, &RESULT.to_le_bytes());
    assert_eq!(p.nt(Sysno::NtSetInformationFile, &[slot, IOSB, IN, 8, 27]), NtStatus::SUCCESS);
    assert_eq!(c.slot_state(slot).1, -5);
    // The mailslot is there while the child has it.
    assert_eq!(p.nt(Sysno::NtClose, &[slot]), NtStatus::SUCCESS);
    p.oa_under(0, name, 0);
    let again = p.new_handle(Sysno::NtCreateFile, &open);
    p.oa_under(0, name, 0);
    let create = [OUT, u64::from(acc::GENERIC_READ), OA, IOSB, 0, 9, 0, 0];
    assert_eq!(p.nt(Sysno::NtCreateMailslotFile, &create), NtStatus::OBJECT_NAME_COLLISION);
    assert_eq!(p.nt(Sysno::NtWriteFile, &[again, 0, 0, 0, IOSB, IN, 2, 0, 0]), NtStatus::SUCCESS);
    assert_eq!(c.slot_state(slot).0, [0, 9, 5, 2]);
    drop(c);
    let _new = p.new_handle(Sysno::NtCreateMailslotFile, &create);
    assert_eq!(p.nt(Sysno::NtWriteFile, &[again, 0, 0, 0, IOSB, IN, 2, 0, 0]), NtStatus::FILE_CLOSED);
}
