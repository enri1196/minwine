//! Object directories, symbolic links, private namespaces, and handles
//! compared (D1300).

use super::*;
use crate::base::names;
use nt_types::sync::{directory as dir, symbolic_link as link};

const CI: u32 = 0x40;
const OPENIF: u32 = 0x80;
const PERMANENT: u32 = 0x10;
const EVENT: u32 = 0x001F_0003;
const LOCAL: &str = r"\Sessions\1\BaseNamedObjects";

impl T {
    fn directory(&mut self, root: u64, name: &str, attributes: u32) -> (NtStatus, u64) {
        self.m.write_u64(OUT, 0).unwrap();
        let oa = self.oa_under(root, name, attributes);
        let s = self.nt(Sysno::NtCreateDirectoryObjectEx, &[OUT, u64::from(dir::ALL_ACCESS), oa, 0, 0]);
        (s, self.m.read_u64(OUT).unwrap())
    }

    fn named_event(&mut self, nr: Sysno, root: u64, name: &str, attributes: u32) -> (NtStatus, u64) {
        self.m.write_u64(OUT, 0).unwrap();
        let oa = self.oa_under(root, name, attributes);
        let s = self.nt(nr, &[OUT, u64::from(EVENT), oa, 0, 0][..nr.desc().argc as usize]);
        (s, self.m.read_u64(OUT).unwrap())
    }

    fn link(&mut self, name: &str, target: &str) -> (NtStatus, u64) {
        self.m.write_u64(OUT, 0).unwrap();
        let text: Vec<u8> = target.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        self.poke(IN + 16, &text);
        let target = self.string(IN, text.len() / 2, IN + 16);
        let oa = self.oa_under(0, name, 0);
        let s = self.nt(Sysno::NtCreateSymbolicLinkObject, &[OUT, u64::from(link::ALL_ACCESS), oa, target]);
        (s, self.m.read_u64(OUT).unwrap())
    }

    /// A boundary descriptor of the name `name` and `sids`, at `IN`.
    fn boundary(&self, name: &str, sids: &[(u32, &[u8])]) -> u64 {
        let text: Vec<u8> = name.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        let mut b = Vec::new();
        for (ty, data) in [(1, text.as_slice())].iter().chain(sids) {
            b.extend(ty.to_le_bytes());
            b.extend((8 + data.len() as u32).to_le_bytes());
            b.extend(*data);
            b.resize(b.len().next_multiple_of(8), 0);
        }
        self.poke(IN + 16, &b);
        self.put_words(IN, &[1, 1 + sids.len() as u32, 16 + b.len() as u32, 0])
    }

    fn namespace(&mut self, nr: Sysno, boundary: u64) -> (NtStatus, u64) {
        self.m.write_u64(OUT, 0).unwrap();
        let s = self.nt(nr, &[OUT, u64::from(dir::ALL_ACCESS), 0, boundary]);
        (s, self.m.read_u64(OUT).unwrap())
    }
}

const WORLD: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0];
const SYSTEM: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0];

fn label(rid: u32) -> Vec<u8> {
    [[1, 1, 0, 0, 0, 0, 0, 16].as_slice(), &rid.to_le_bytes()].concat()
}

#[test]
fn objects_live_in_directories_a_program_makes() {
    let mut t = T::new("p05-dir");
    let (s, d) = t.directory(0, &format!(r"{LOCAL}\Mine"), 0);
    assert_eq!(s, NtStatus::SUCCESS);
    let (s, e) = t.named_event(Sysno::NtCreateEvent, d, "x", 0);
    assert_eq!(s, NtStatus::SUCCESS);
    // By the whole name, through the session's link, and by the handle.
    for (root, name) in [(0, format!(r"{LOCAL}\mine\x")), (0, format!(r"{LOCAL}\Local\Mine\x")), (d, "x".to_string())] {
        let (s, o) = t.named_event(Sysno::NtOpenEvent, root, &name, 0);
        assert_eq!(s, NtStatus::SUCCESS, "{name}");
        assert_eq!(t.nt(Sysno::NtCompareObjects, &[e, o]), NtStatus::SUCCESS);
        t.nt(Sysno::NtClose, &[o]);
    }
    // One made again.
    assert_eq!(t.directory(0, &format!(r"{LOCAL}\Mine"), 0).0, NtStatus::OBJECT_NAME_COLLISION);
    let (s, again) = t.directory(0, &format!(r"{LOCAL}\MINE"), OPENIF | CI);
    assert_eq!(s, NtStatus::OBJECT_NAME_EXISTS);
    assert_eq!(t.nt(Sysno::NtCompareObjects, &[d, again]), NtStatus::SUCCESS);
    assert_eq!(t.directory(d, "x", OPENIF).0, NtStatus::OBJECT_TYPE_MISMATCH);
    // The names a directory cannot have, and the places it cannot be.
    assert_eq!(t.directory(d, r"\y", 0).0, NtStatus::OBJECT_PATH_SYNTAX_BAD);
    assert_eq!(t.directory(0, "y", 0).0, NtStatus::OBJECT_PATH_SYNTAX_BAD);
    assert_eq!(t.directory(d, r"y\", 0).0, NtStatus::OBJECT_PATH_NOT_FOUND);
    assert_eq!(t.directory(0, r"\y", 0).0, NtStatus::ACCESS_DENIED);
    assert_eq!(t.directory(d, "y", PERMANENT).0, NtStatus::PRIVILEGE_NOT_HELD);
    assert_eq!(t.directory(d, "y", 0x8000_0000).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(t.directory(e, "y", 0).0, NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.directory(STALE, "y", 0).0, NtStatus::INVALID_HANDLE);
    assert_eq!(t.directory(ME, "y", 0).0, NtStatus::OBJECT_TYPE_MISMATCH);
    // Gone with its last handle.
    for h in [d, again] {
        t.nt(Sysno::NtClose, &[h]);
    }
    let (s, _) = t.named_event(Sysno::NtOpenEvent, 0, &format!(r"{LOCAL}\Mine\x"), 0);
    assert_eq!(s, NtStatus::OBJECT_PATH_NOT_FOUND);
    // The next one of the name does not have its objects, which live on.
    let (_, d) = t.directory(0, &format!(r"{LOCAL}\Mine"), 0);
    assert_eq!(t.named_event(Sysno::NtOpenEvent, d, "x", 0).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    let (s, x) = t.named_event(Sysno::NtCreateEvent, d, "x", 0);
    assert_eq!((s, t.nt(Sysno::NtCompareObjects, &[e, x])), (NtStatus::SUCCESS, NtStatus::NOT_SAME_OBJECT));
}

/// `Local` and `Global` are prefixes in exactly that case unless the call says
/// otherwise (native run, D536); the directories on the way are not (D75).
#[test]
fn the_prefix_links_compare_case_as_the_call_says() {
    let mut t = T::new("p05-prefix");
    let made = [(LOCAL, "Local"), (r"\BaseNamedObjects", "Global")];
    for (dir, link) in made {
        let (s, _) = t.named_event(Sysno::NtCreateEvent, 0, &format!(r"{dir}\{link}\e"), 0);
        assert_eq!(s, NtStatus::SUCCESS);
        for (name, attributes, want) in [
            (format!(r"{dir}\{link}\e"), 0, NtStatus::SUCCESS),
            (format!(r"{dir}\{}\e", link.to_lowercase()), 0, NtStatus::OBJECT_PATH_NOT_FOUND),
            (format!(r"{dir}\{}\e", link.to_uppercase()), 0, NtStatus::OBJECT_PATH_NOT_FOUND),
            (format!(r"{dir}\{}\e", link.to_uppercase()), CI, NtStatus::SUCCESS),
            (format!(r"{}\{link}\e", dir.to_uppercase()), 0, NtStatus::SUCCESS),
        ] {
            assert_eq!(t.named_event(Sysno::NtOpenEvent, 0, &name, attributes).0, want, "{name}");
        }
    }
}

#[test]
fn a_directory_takes_the_name_from_every_other_type() {
    let mut t = T::new("p05-dir-taken");
    let name = format!(r"{LOCAL}\taken");
    t.directory(0, &name, 0);
    for (nr, rest) in [
        (Sysno::NtCreateEvent, &[0, 0][..]),
        (Sysno::NtCreateMutant, &[0]),
        (Sysno::NtCreateKeyedEvent, &[0]),
        (Sysno::NtCreateIoCompletion, &[0]),
        (Sysno::NtCreateJobObject, &[]),
        (Sysno::NtCreateSection, &[LEN, 4, 0x0800_0000, 0]),
    ] {
        t.poke(LEN, &0x1000u64.to_le_bytes());
        for (attributes, want) in [(0, NtStatus::OBJECT_NAME_COLLISION), (OPENIF, NtStatus::OBJECT_TYPE_MISMATCH)] {
            let oa = t.oa_under(0, &name, attributes);
            assert_eq!(t.nt(nr, &[&[OUT, 0x001F_0000, oa][..], rest].concat()), want, "{nr:?} {attributes:x}");
        }
    }
    assert_eq!(t.named_event(Sysno::NtOpenEvent, 0, &name, 0).0, NtStatus::OBJECT_TYPE_MISMATCH);
}

#[test]
fn a_directory_takes_no_room_from_the_names_in_it() {
    let mut t = T::new("p05-dir-long");
    let fam = t.b.family().unwrap();
    let at = t.boundary("wall", &[(2, &WORLD)]);
    let (_, n) = t.namespace(Sysno::NtCreatePrivateNamespace, at);
    let mut d = n;
    let mut long = "Long".repeat(63);
    long.push_str("er!");
    for depth in 0..4 {
        let (s, e) = t.named_event(Sysno::NtCreateEvent, d, &long, 0);
        assert_eq!((s, long.len()), (NtStatus::SUCCESS, 255), "{depth}");
        let (s, o) = t.named_event(Sysno::NtOpenEvent, d, &long.to_uppercase(), CI);
        assert_eq!((s, t.nt(Sysno::NtCompareObjects, &[e, o])), (NtStatus::SUCCESS, NtStatus::SUCCESS));
        // By the catalog alone, as another process finds it.
        let full = format!(r"{}\{long}", names::directory_of(&t.b, Handle(d), 0).unwrap());
        assert!(fam.lookup_name(&fam.lock(), &names::catalog_name(&full), false).is_some());
        assert_eq!(
            names::full_name(&full.to_uppercase(), &names::catalog_name(&full)).rsplit('\\').next(),
            Some(&*long)
        );
        let (s, next) = t.directory(d, &"d".repeat(255), 0);
        assert_eq!(s, NtStatus::SUCCESS);
        d = next;
    }
    // One of the same name in another directory is another one.
    let (_, x) = t.named_event(Sysno::NtCreateEvent, d, "x", 0);
    let (s, y) = t.named_event(Sysno::NtCreateEvent, n, "x", 0);
    assert_eq!((s, t.nt(Sysno::NtCompareObjects, &[x, y])), (NtStatus::SUCCESS, NtStatus::NOT_SAME_OBJECT));
}

#[test]
fn a_name_says_nothing_of_the_instances() {
    let mut t = T::new("p05-dir-shown");
    let name = |t: &mut T, h: u64| {
        // ObjectNameInformation.
        assert_eq!(t.nt(Sysno::NtQueryObject, &[h, 1, INFO, 0x400, LEN]), NtStatus::SUCCESS);
        let text = t.m.read_vec(INFO + 16, (t.word(INFO) & 0xFFFF) as usize).unwrap();
        String::from_utf16(&text.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).unwrap()
    };
    let (_, a) = t.directory(0, &format!(r"{LOCAL}\A"), 0);
    let (_, b) = t.directory(a, "B", 0);
    let (_, e) = t.named_event(Sysno::NtCreateEvent, b, "e", 0);
    let (_, l) = t.link(&format!(r"{LOCAL}\A\l"), LOCAL);
    let (_, plain) = t.named_event(Sysno::NtCreateEvent, 0, &format!(r"{LOCAL}\plain"), 0);
    let names = [a, b, e, l, plain].map(|h| name(&mut t, h));
    assert_eq!(names, [r"A", r"A\B", r"A\B\e", r"A\l", "plain"].map(|n| format!(r"{LOCAL}\{n}")));
}

#[test]
fn a_directory_needs_no_name() {
    let mut t = T::new("p05-dir-unnamed");
    let d = t.new_handle(Sysno::NtCreateDirectoryObjectEx, &[OUT, u64::from(dir::ALL_ACCESS), 0, 0, 0]);
    assert_eq!(t.named_event(Sysno::NtCreateEvent, d, "x", 0).0, NtStatus::SUCCESS);
    assert_eq!(t.named_event(Sysno::NtCreateEvent, d, "x", 0).0, NtStatus::OBJECT_NAME_COLLISION);
    let q = |t: &mut T, h: u64| {
        t.put_words(LEN, &[0]);
        let s = t.nt(Sysno::NtQueryDirectoryObject, &[h, INFO, 0x200, 0, 1, LEN, RESULT]);
        (s, t.word(LEN))
    };
    assert_eq!(q(&mut t, d), (NtStatus::SUCCESS, 1));
    // A right the handle lacks.
    let weak = t.new_handle(Sysno::NtCreateDirectoryObjectEx, &[OUT, u64::from(dir::CREATE_OBJECT), 0, 0, 0]);
    assert_eq!(q(&mut t, weak).0, NtStatus::ACCESS_DENIED);
    // None is needed to name something in it.
    let (s, there) = t.named_event(Sysno::NtCreateEvent, weak, "x", 0);
    assert_eq!((s, t.named_event(Sysno::NtOpenEvent, weak, "x", 0).0), (NtStatus::SUCCESS, NtStatus::SUCCESS));
    assert_eq!(t.nt(Sysno::NtClose, &[there]), NtStatus::SUCCESS);
    // Bad pointers, flags and shadows.
    let all = u64::from(dir::ALL_ACCESS);
    for (args, want) in [
        ([0, all, 0, 0, 0], NtStatus::ACCESS_VIOLATION),
        ([OUT + 2, all, 0, 0, 0], NtStatus::DATATYPE_MISALIGNMENT),
        ([UNMAPPED, all, 0, 0, 0], NtStatus::ACCESS_VIOLATION),
        ([OUT, all, UNMAPPED, 0, 0], NtStatus::ACCESS_VIOLATION),
        ([OUT, all, 0, 0, 1], NtStatus::PRIVILEGE_NOT_HELD),
        ([OUT, all, 0, 0, 4], NtStatus::INVALID_PARAMETER_5),
        ([OUT, all, 0, STALE, 0], NtStatus::INVALID_HANDLE),
        ([OUT, all, 0, d, 0], NtStatus::NOT_IMPLEMENTED),
    ] {
        assert_eq!(t.nt(Sysno::NtCreateDirectoryObjectEx, &args), want, "{args:x?}");
    }
}

#[test]
fn the_system_directories_open() {
    let mut t = T::new("p05-dir-system");
    let mut open = |name: &str, access: u32| {
        let oa = t.oa_under(0, name, CI);
        t.nt(Sysno::NtOpenDirectoryObject, &[OUT, u64::from(access), oa])
    };
    for name in [r"\", r"\BaseNamedObjects", r"\Sessions\1\basenamedobjects", r"\Sessions"] {
        assert_eq!(open(name, dir::QUERY | dir::TRAVERSE), NtStatus::SUCCESS, "{name}");
    }
    assert_eq!(open(LOCAL, dir::CREATE_OBJECT), NtStatus::SUCCESS);
    assert_eq!(open(LOCAL, dir::ALL_ACCESS), NtStatus::ACCESS_DENIED);
    assert_eq!(open(r"\", dir::CREATE_OBJECT), NtStatus::ACCESS_DENIED);
    assert_eq!(open(r"\Sessions\1\BaseNamedObjects\none", dir::QUERY), NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(open(r"\Sessions\none\x", dir::QUERY), NtStatus::OBJECT_PATH_NOT_FOUND);
    assert_eq!(open("", dir::QUERY), NtStatus::OBJECT_PATH_SYNTAX_BAD);
}

#[test]
fn links_lead_elsewhere() {
    let mut t = T::new("p05-link");
    let (s, l) = t.link(&format!(r"{LOCAL}\ln"), LOCAL);
    assert_eq!(s, NtStatus::SUCCESS);
    let (_, e) = t.named_event(Sysno::NtCreateEvent, 0, &format!(r"{LOCAL}\x"), 0);
    let (s, o) = t.named_event(Sysno::NtOpenEvent, 0, &format!(r"{LOCAL}\ln\x"), 0);
    assert_eq!((s, t.nt(Sysno::NtCompareObjects, &[e, o])), (NtStatus::SUCCESS, NtStatus::SUCCESS));
    // What it says.
    t.string(IN, 0, IN + 16);
    t.put_words(IN, &[100 << 16]);
    assert_eq!(t.nt(Sysno::NtQuerySymbolicLinkObject, &[l, IN, LEN]), NtStatus::SUCCESS);
    assert_eq!(t.word(IN) & 0xFFFF, 2 * LOCAL.len() as u32);
    // A loop, a target that is no path, and one that is nothing.
    t.link(&format!(r"{LOCAL}\a"), &format!(r"{LOCAL}\b"));
    t.link(&format!(r"{LOCAL}\b"), &format!(r"{LOCAL}\a"));
    let (s, _) = t.named_event(Sysno::NtOpenEvent, 0, &format!(r"{LOCAL}\a\x"), 0);
    assert_eq!(s, NtStatus::OBJECT_NAME_INVALID);
    t.link(&format!(r"{LOCAL}\c"), "nowhere");
    let (s, _) = t.named_event(Sysno::NtOpenEvent, 0, &format!(r"{LOCAL}\c"), 0);
    assert_eq!(s, NtStatus::OBJECT_PATH_SYNTAX_BAD);
    assert_eq!(t.link(&format!(r"{LOCAL}\d"), "").0, NtStatus::INVALID_PARAMETER);
    assert_eq!(t.link(&format!(r"{LOCAL}\ln"), LOCAL).0, NtStatus::OBJECT_NAME_COLLISION);
    assert_eq!(t.nt(Sysno::NtCreateSymbolicLinkObject, &[OUT, 1, 0, 0]), NtStatus::ACCESS_VIOLATION);
    // The root is a directory.
    assert_eq!(t.link("\\", LOCAL).0, NtStatus::OBJECT_TYPE_MISMATCH);
    let ln = t.oa_under(0, &format!(r"{LOCAL}\ln"), 0);
    // Set: privileged, and the right to set comes first (native run
    // 52106714478, D1417).
    let l2 = t.new_handle(Sysno::NtOpenSymbolicLinkObject, &[OUT, 3, ln]);
    let mut set = |h: u64, class: u64, n: u64| t.nt(Sysno::NtSetInformationSymbolicLink, &[h, class, IN, n]);
    assert_eq!(set(l, 1, 4), NtStatus::ACCESS_DENIED);
    assert_eq!(set(l2, 1, 4), NtStatus::PRIVILEGE_NOT_HELD);
    assert_eq!(set(l2, 2, 3), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(set(l2, 7, 4), NtStatus::INVALID_INFO_CLASS);
    assert_eq!(set(e, 1, 4), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(set(STALE, 1, 4), NtStatus::INVALID_HANDLE);
}

#[test]
fn a_private_namespace_is_known_by_its_boundary() {
    use Sysno::{
        NtCreatePrivateNamespace as CREATE, NtDeletePrivateNamespace as DELETE, NtOpenPrivateNamespace as OPEN,
    };
    let mut t = T::new("p05-private");
    let at = t.boundary("wall", &[(2, &WORLD), (3, &label(0x2000))]);
    assert_eq!(t.namespace(OPEN, at).0, NtStatus::OBJECT_PATH_NOT_FOUND);
    let (s, n) = t.namespace(CREATE, at);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.namespace(CREATE, at).0, NtStatus::OBJECT_NAME_COLLISION);
    let (s, again) = t.namespace(OPEN, at);
    assert_eq!(s, NtStatus::SUCCESS);
    let (_, e) = t.named_event(Sysno::NtCreateEvent, n, "x", 0);
    let (s, o) = t.named_event(Sysno::NtOpenEvent, again, "x", 0);
    assert_eq!((s, t.nt(Sysno::NtCompareObjects, &[e, o])), (NtStatus::SUCCESS, NtStatus::SUCCESS));
    // Other boundaries: another name, one more SID, one this user is not in,
    // a level above its own.
    let at = t.boundary("wal", &[(2, &WORLD)]);
    assert_eq!(t.namespace(OPEN, at).0, NtStatus::OBJECT_PATH_NOT_FOUND);
    let at = t.boundary("wall", &[(2, &WORLD)]);
    assert_eq!(t.namespace(OPEN, at).0, NtStatus::OBJECT_PATH_NOT_FOUND);
    let at = t.boundary("wall", &[(2, &SYSTEM)]);
    assert_eq!(t.namespace(CREATE, at).0, NtStatus::ACCESS_DENIED);
    let at = t.boundary("wall", &[(3, &label(0x4000))]);
    assert_eq!(t.namespace(CREATE, at).0, NtStatus::ACCESS_DENIED);
    // Deleted: found no more, but still there.
    assert_eq!(t.nt(DELETE, &[n]), NtStatus::SUCCESS);
    let at = t.boundary("wall", &[(2, &WORLD), (3, &label(0x2000))]);
    assert_eq!(t.namespace(OPEN, at).0, NtStatus::OBJECT_PATH_NOT_FOUND);
    assert_eq!(t.named_event(Sysno::NtOpenEvent, again, "x", 0).0, NtStatus::SUCCESS);
    // The next one of the boundary is another one, and deleting the old one
    // again leaves it.
    let (s, fresh) = t.namespace(CREATE, at);
    assert_eq!((s, t.nt(Sysno::NtCompareObjects, &[fresh, n])), (NtStatus::SUCCESS, NtStatus::NOT_SAME_OBJECT));
    assert_eq!(t.nt(Sysno::NtCompareObjects, &[again, n]), NtStatus::SUCCESS);
    assert_eq!(t.named_event(Sysno::NtOpenEvent, fresh, "x", 0).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    let (s, x) = t.named_event(Sysno::NtCreateEvent, fresh, "x", 0);
    assert_eq!((s, t.nt(Sysno::NtCompareObjects, &[x, e])), (NtStatus::SUCCESS, NtStatus::NOT_SAME_OBJECT));
    assert_eq!(t.nt(DELETE, &[n]), NtStatus::SUCCESS);
    let at = t.boundary("wall", &[(2, &WORLD), (3, &label(0x2000))]);
    let (s, found) = t.namespace(OPEN, at);
    assert_eq!((s, t.nt(Sysno::NtCompareObjects, &[found, fresh])), (NtStatus::SUCCESS, NtStatus::SUCCESS));
    // What cannot be deleted.
    let (_, d) = t.directory(0, &format!(r"{LOCAL}\d"), 0);
    assert_eq!(t.nt(DELETE, &[d]), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.nt(DELETE, &[e]), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.nt(DELETE, &[ME]), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.nt(DELETE, &[STALE]), NtStatus::INVALID_HANDLE);
}

#[test]
fn a_bad_boundary_is_refused() {
    let mut t = T::new("p05-private-bad");
    let create = |t: &mut T, at: u64| t.namespace(Sysno::NtCreatePrivateNamespace, at).0;
    assert_eq!(create(&mut t, 0), NtStatus::ACCESS_VIOLATION);
    assert_eq!(create(&mut t, UNMAPPED), NtStatus::ACCESS_VIOLATION);
    assert_eq!(create(&mut t, IN + 2), NtStatus::DATATYPE_MISALIGNMENT);
    let at = t.boundary("n", &[(1, b"m\0")]);
    assert_eq!(create(&mut t, at), NtStatus::INVALID_PARAMETER, "two names");
    let at = t.boundary("n", &[(9, b"m\0")]);
    assert_eq!(create(&mut t, at), NtStatus::INVALID_PARAMETER, "no such entry");
    // The header's version, items and size.
    for head in [[2, 1, 32, 0], [1, 2, 32, 0], [1, 0, 16, 0], [1, 1, 8, 0], [1, 1, u32::MAX, 0]] {
        t.boundary("n", &[]);
        let at = t.put_words(IN, &head);
        assert_eq!(create(&mut t, at), NtStatus::INVALID_PARAMETER, "{head:x?}");
    }
    t.put_words(BUF + 0xFFF0, &[1, 1, 0x100, 0]);
    assert_eq!(create(&mut t, BUF + 0xFFF0), NtStatus::ACCESS_VIOLATION, "past the page");
}

#[test]
fn handles_are_compared_and_objects_made_temporary() {
    let mut t = T::new("p05-compare");
    let (a, b) = (t.an_event(), t.an_event());
    let cmp = |t: &mut T, a: u64, b: u64| t.nt(Sysno::NtCompareObjects, &[a, b]);
    assert_eq!(cmp(&mut t, a, a), NtStatus::SUCCESS);
    assert_eq!(cmp(&mut t, a, b), NtStatus::NOT_SAME_OBJECT);
    assert_eq!(cmp(&mut t, ME, ME), NtStatus::SUCCESS);
    assert_eq!(cmp(&mut t, ME, MY_THREAD), NtStatus::NOT_SAME_OBJECT);
    assert_eq!(cmp(&mut t, a, STALE), NtStatus::INVALID_HANDLE);
    assert_eq!(cmp(&mut t, 0, a), NtStatus::INVALID_HANDLE);
    let copy = t.new_handle(Sysno::NtDuplicateObject, &[ME, a, ME, OUT, 0, 0, 2]);
    assert_eq!(cmp(&mut t, a, copy), NtStatus::SUCCESS);
    // Each open of a device is an object, and its copies are it.
    for name in [r"\Device\Null", r"\Device\CNG", r"\Device\NamedPipe\"] {
        let mut open = || {
            let oa = t.oa_under(0, name, CI);
            t.new_handle(Sysno::NtOpenFile, &[OUT, 0x0010_0001, oa, IOSB, 7, 0x20])
        };
        let (x, y) = (open(), open());
        let copy = t.new_handle(Sysno::NtDuplicateObject, &[ME, x, ME, OUT, 0, 0, 2]);
        assert_eq!((cmp(&mut t, x, copy), cmp(&mut t, x, y)), (NtStatus::SUCCESS, NtStatus::NOT_SAME_OBJECT), "{name}");
        assert_eq!(cmp(&mut t, x, a), NtStatus::NOT_SAME_OBJECT);
    }
    assert_eq!(t.nt(Sysno::NtMakeTemporaryObject, &[a]), NtStatus::SUCCESS);
    let weak = t.new_handle(Sysno::NtDuplicateObject, &[ME, a, ME, OUT, 1, 0, 0]);
    assert_eq!(t.nt(Sysno::NtMakeTemporaryObject, &[weak]), NtStatus::ACCESS_DENIED);
    assert_eq!(t.nt(Sysno::NtMakeTemporaryObject, &[STALE]), NtStatus::INVALID_HANDLE);
    assert_eq!(t.nt(Sysno::NtMakePermanentObject, &[a]), NtStatus::PRIVILEGE_NOT_HELD);
}
