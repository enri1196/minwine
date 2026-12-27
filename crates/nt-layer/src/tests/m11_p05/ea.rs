//! The extended attributes of a file (D1301).

use super::*;

const NEED: u8 = 0x80;
const RIGHTS: u32 = acc::FILE_READ_EA | acc::FILE_WRITE_EA | acc::FILE_READ_ATTRIBUTES | acc::SYNCHRONIZE;

/// A `FILE_FULL_EA_INFORMATION` list.
fn full(entries: &[(u8, &str, &[u8])]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    for (i, (flags, name, value)) in entries.iter().enumerate() {
        let at = out.len();
        out.extend([0, 0, 0, 0, *flags, name.len() as u8]);
        out.extend((value.len() as u16).to_le_bytes());
        out.extend(name.as_bytes());
        out.push(0);
        out.extend(*value);
        if i + 1 < entries.len() {
            out.resize(out.len().next_multiple_of(4), 0);
            let next = (out.len() - at) as u32;
            out.splice(at..at + 4, next.to_le_bytes());
        }
    }
    out
}

/// A `FILE_GET_EA_INFORMATION` list.
fn get(names: &[&str]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let size = (5 + name.len() + 1).next_multiple_of(4) as u32;
        out.extend(if i + 1 < names.len() { size } else { 0 }.to_le_bytes());
        out.push(name.len() as u8);
        out.extend(name.as_bytes());
        out.push(0);
        if i + 1 < names.len() {
            out.resize(out.len().next_multiple_of(4), 0);
        }
    }
    out
}

/// How a query goes on: the names asked for, the index and the two flags.
#[derive(Default)]
struct How<'a> {
    names: &'a [&'a str],
    index: Option<u32>,
    single: bool,
    restart: bool,
}

impl T {
    fn set_ea(&mut self, h: Handle, list: &[u8]) -> NtStatus {
        self.poke(IN, list);
        self.nt(Sysno::NtSetEaFile, &[h.0, IOSB, IN, list.len() as u64])
    }

    /// The status and what a query of `room` bytes gave.
    fn ea(&mut self, h: Handle, room: u64, how: How) -> (NtStatus, Vec<u8>) {
        let names = if how.names.is_empty() { Vec::new() } else { get(how.names) };
        self.poke(IN, &names);
        let list = if names.is_empty() { 0 } else { IN };
        let index = how.index.map_or(0, |i| self.put_words(LEN, &[i]));
        let a = [h.0, IOSB, INFO, room, u64::from(how.single), list, names.len() as u64, index, u64::from(how.restart)];
        let s = self.nt(Sysno::NtQueryEaFile, &a);
        let n = if s.is_error() { 0 } else { self.info() as usize };
        (s, self.m.read_vec(INFO, n).unwrap())
    }

    fn ea_size(&mut self, h: Handle) -> u32 {
        assert_eq!(self.query_file(h, 7, 4), NtStatus::SUCCESS);
        self.buf::<u32>()
    }

    /// `NtCreateFile` with the list `ea`.
    fn create_ea(&mut self, name: &str, disposition: u32, options: u32, ea: &[u8]) -> (NtStatus, Handle) {
        self.set_name(0, name);
        self.m.write_u64(OUT, 0).unwrap();
        self.poke(IN, ea);
        let a = [
            OUT,
            RIGHTS.into(),
            OA,
            IOSB,
            0,
            0x80,
            7,
            disposition.into(),
            u64::from(options | SYNC),
            IN,
            ea.len() as u64,
        ];
        let s = self.nt(Sysno::NtCreateFile, &a);
        (s, Handle(self.m.read_u64(OUT).unwrap()))
    }

    /// A new file, or `None` where the host keeps no user xattrs.
    fn ea_file(&mut self) -> Option<Handle> {
        let (s, h) = self.create(0, r"\??\C:\work\ea", RIGHTS, disp::FILE_CREATE, SYNC);
        assert_eq!(s, NtStatus::SUCCESS);
        match self.set_ea(h, &full(&[(0, "a", b"1")])) {
            NtStatus::EAS_NOT_SUPPORTED => None,
            s => {
                assert_eq!(s, NtStatus::SUCCESS);
                assert_eq!(self.set_ea(h, &full(&[(0, "A", b"")])), NtStatus::SUCCESS);
                Some(h)
            }
        }
    }
}

#[test]
fn a_file_keeps_its_attributes() {
    let mut t = T::new("p05-ea");
    let Some(h) = t.ea_file() else { return };
    assert_eq!(t.ea(h, 0x100, How::default()).0, NtStatus::NO_EAS_ON_FILE);
    assert_eq!(t.ea_size(h), 0);
    assert_eq!(t.set_ea(h, &full(&[(0, "one", b"first"), (NEED, "Two", b"2")])), NtStatus::SUCCESS);
    assert_eq!(t.ea_size(h), (8 + 4 + 5 + 3) + (8 + 4 + 1 + 3));
    let both = full(&[(0, "ONE", b"first"), (NEED, "TWO", b"2")]);
    assert_eq!(t.ea(h, 0x100, How::default()), (NtStatus::SUCCESS, both.clone()));
    // The next one goes on, a restarted one does not.
    assert_eq!(t.ea(h, 0x100, How::default()).0, NtStatus::NO_MORE_EAS);
    let again = How { restart: true, ..How::default() };
    assert_eq!(t.ea(h, 0x100, again), (NtStatus::SUCCESS, both));
    // One replaced, one taken away, one added.
    let list = full(&[(0, "ONE", b"changed"), (0, "two", b""), (0, "three", &[7; 300])]);
    assert_eq!(t.set_ea(h, &list), NtStatus::SUCCESS);
    let now = full(&[(0, "ONE", b"changed"), (0, "THREE", &[7; 300])]);
    let again = || How { restart: true, ..How::default() };
    assert_eq!(t.ea(h, 0x400, again()), (NtStatus::SUCCESS, now));
    // Another open finds them, and begins at the first.
    let other = t.open(r"\??\C:\work\ea", acc::FILE_READ_EA);
    let single = || How { single: true, ..How::default() };
    assert_eq!(t.ea(other, 0x400, single()), (NtStatus::SUCCESS, full(&[(0, "ONE", b"changed")])));
    assert_eq!(t.ea(other, 0x400, single()), (NtStatus::SUCCESS, full(&[(0, "THREE", &[7; 300])])));
    assert_eq!(t.ea(other, 0x400, single()).0, NtStatus::NO_MORE_EAS);
    // What does not fit.
    let first = full(&[(0, "ONE", b"changed")]);
    assert_eq!(t.ea(h, 0x40, again()), (NtStatus::BUFFER_OVERFLOW, first.clone()));
    assert_eq!(t.ea(h, first.len() as u64 - 1, again()).0, NtStatus::BUFFER_TOO_SMALL);
    assert_eq!(t.ea(h, first.len() as u64, again()).0, NtStatus::BUFFER_OVERFLOW);
    // By index and by name.
    let at = |i| How { index: Some(i), ..How::default() };
    assert_eq!(t.ea(h, 0x400, at(2)), (NtStatus::SUCCESS, full(&[(0, "THREE", &[7; 300])])));
    assert_eq!(t.ea(h, 0x400, at(3)).0, NtStatus::NO_MORE_EAS);
    assert_eq!(t.ea(h, 0x400, at(4)).0, NtStatus::NONEXISTENT_EA_ENTRY);
    assert_eq!(t.ea(h, 0x400, at(0)).0, NtStatus::NONEXISTENT_EA_ENTRY);
    let by = How { names: &["none", "one"], index: Some(9), ..How::default() };
    assert_eq!(t.ea(h, 0x400, by), (NtStatus::SUCCESS, full(&[(0, "NONE", b""), (0, "ONE", b"changed")])));
}

#[test]
fn a_new_file_gets_the_attributes_it_is_made_with() {
    let mut t = T::new("p05-ea-create");
    if t.ea_file().is_none() {
        return;
    }
    let name = r"\??\C:\work\made";
    let list = full(&[(NEED, "KIND", b"x")]);
    let (s, h) = t.create_ea(name, disp::FILE_CREATE, 0, &list);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.ea(h, 0x100, How::default()), (NtStatus::SUCCESS, list.clone()));
    // A program that says it does not know them.
    assert_eq!(t.create_ea(name, disp::FILE_OPEN, opt::FILE_NO_EA_KNOWLEDGE, &[]).0, NtStatus::ACCESS_DENIED);
    // An open leaves them, whatever it gives.
    let (s, o) = t.create_ea(name, disp::FILE_OPEN_IF, 0, &full(&[(0, "OTHER", b"y")]));
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.ea(o, 0x100, How::default()), (NtStatus::SUCCESS, list));
    // Contents replaced: the ones given then, or none.
    let list = full(&[(0, "OTHER", b"y")]);
    let (s, o) = t.create_ea(name, disp::FILE_OVERWRITE, 0, &list);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.ea(o, 0x100, How::default()), (NtStatus::SUCCESS, list));
    let (s, o) = t.create_ea(name, disp::FILE_SUPERSEDE, 0, &[]);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.ea(o, 0x100, How::default()).0, NtStatus::NO_EAS_ON_FILE);
    // A list that is wrong, or longer than a file can have: no file.
    let none = r"\??\C:\work\none";
    let bad = full(&[(0, "a*", b"y")]);
    assert_eq!(t.create_ea(none, disp::FILE_CREATE, 0, &bad).0, NtStatus::INVALID_EA_NAME);
    let values: Vec<String> = (0..0x90).map(|i| format!("N{i}")).collect();
    let long: Vec<_> = values.iter().map(|n| (0, n.as_str(), [1u8; 40].as_slice())).collect();
    let long = full(&long);
    let cut = &long[..long.len() - 1];
    assert_eq!(t.create_ea(none, disp::FILE_CREATE, 0, cut).0, NtStatus::EA_LIST_INCONSISTENT);
    // The host may have room for this one (`limit ea-size`).
    let (s, o) = t.create_ea(none, disp::FILE_CREATE, 0, &long);
    let there = t._dirs.path("work/none").exists();
    assert_eq!((s, there), if there { (NtStatus::SUCCESS, true) } else { (NtStatus::EA_TOO_LARGE, false) });
    let none = r"\??\C:\work\never";
    let _ = t.nt(Sysno::NtClose, &[o.0]);
    assert_eq!(t.create_ea(none, disp::FILE_OPEN, 0, &[]).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    // What is no file has none.
    for device in [r"\??\NUL", r"\??\pipe\none", r"\Device\CNG"] {
        assert_eq!(t.create_ea(device, disp::FILE_OPEN, 0, &list_of_one()).0, NtStatus::EAS_NOT_SUPPORTED, "{device}");
    }
}

fn list_of_one() -> Vec<u8> {
    full(&[(0, "A", b"1")])
}

#[test]
fn a_wrong_list_names_the_entry_at_fault() {
    let mut t = T::new("p05-ea-bad");
    let Some(h) = t.ea_file() else { return };
    let good = full(&[(0, "A", b"1"), (0, "B", b"2")]);
    let second = 12;
    let edit = |at: usize, byte: u8| {
        let mut l = good.clone();
        l[at] = byte;
        l
    };
    let wrong = NtStatus::EA_LIST_INCONSISTENT;
    let cases: [(Vec<u8>, NtStatus, u64); 11] = [
        (Vec::new(), wrong, 0),
        (vec![0; 3], wrong, 0),
        // Not a multiple of four, inside the entry, and past the list.
        (edit(0, 13), wrong, 0),
        (edit(0, 8), wrong, 0),
        (edit(0, 0x40), wrong, 0x40),
        // A value past the list, a name without its NUL.
        (edit(second + 6, 9), wrong, second as u64),
        (edit(second + 9, b'x'), wrong, second as u64),
        // Names and flags no attribute has.
        (edit(second + 8, b':'), NtStatus::INVALID_EA_NAME, second as u64),
        (edit(second + 8, 7), NtStatus::INVALID_EA_NAME, second as u64),
        (edit(second + 4, 1), NtStatus::INVALID_EA_NAME, second as u64),
        (vec![0; 9], NtStatus::INVALID_EA_NAME, 0),
    ];
    for (i, (list, want, at)) in cases.iter().enumerate() {
        assert_eq!((t.set_ea(h, list), t.info()), (*want, *at), "{i}");
    }
    // Nothing was kept of them.
    assert_eq!(t.ea(h, 0x100, How::default()).0, NtStatus::NO_EAS_ON_FILE);
    assert_eq!(t.set_ea(h, &good), NtStatus::SUCCESS);
    let star = How { names: &["a", "*"], ..How::default() };
    assert_eq!((t.ea(h, 0x100, star).0, t.info()), (NtStatus::INVALID_EA_NAME, 8));
}

#[test]
fn extended_attributes_malicious_arguments() {
    let mut t = T::new("p05-ea-malicious");
    let Some(h) = t.ea_file() else { return };
    let list = list_of_one();
    let n = list.len() as u64;
    let e = t.an_event();
    let weak = t.open(r"\??\C:\work\ea", acc::FILE_READ_ATTRIBUTES);
    let (_, null) = t.create(0, r"\??\NUL", RIGHTS, disp::FILE_OPEN, SYNC);
    t.poke(IN, &list);
    for (h, want) in [
        (0, NtStatus::INVALID_HANDLE),
        (STALE, NtStatus::INVALID_HANDLE),
        (ME, NtStatus::OBJECT_TYPE_MISMATCH),
        (e, NtStatus::OBJECT_TYPE_MISMATCH),
        (weak.0, NtStatus::ACCESS_DENIED),
        (null.0, NtStatus::INVALID_DEVICE_REQUEST),
    ] {
        assert_eq!(t.nt(Sysno::NtSetEaFile, &[h, IOSB, IN, n]), want, "{h:x}");
        assert_eq!(t.nt(Sysno::NtQueryEaFile, &[h, IOSB, INFO, 0x100, 0, 0, 0, 0, 0]), want, "{h:x}");
    }
    let mis = NtStatus::DATATYPE_MISALIGNMENT;
    let fault = NtStatus::ACCESS_VIOLATION;
    for (iosb, at, length, want) in [
        (0, IN, n, fault),
        (IOSB + 4, IN, n, mis),
        (IOSB, 0, n, NtStatus::INVALID_USER_BUFFER),
        (IOSB, IN + 2, n, mis),
        (IOSB, UNMAPPED, n, fault),
        (IOSB, PAST, n, fault),
        (IOSB, IN, u64::from(u32::MAX), NtStatus::EA_TOO_LARGE),
    ] {
        assert_eq!(t.nt(Sysno::NtSetEaFile, &[h.0, iosb, at, length]), want);
    }
    assert_eq!(t.set_ea(h, &list), NtStatus::SUCCESS);
    for (i, bad, want) in [
        (1, 0, fault),
        (1, IOSB + 4, mis),
        (2, 0, fault),
        (2, INFO + 2, mis),
        (2, UNMAPPED, fault),
        (5, IN + 2, mis),
        (5, UNMAPPED, fault),
        (6, u64::from(u32::MAX), NtStatus::EA_TOO_LARGE),
        (7, UNMAPPED, fault),
    ] {
        t.poke(IN, &get(&["a"]));
        let mut a = [h.0, IOSB, INFO, 0x100, 0, IN, 7, 0, 1];
        a[i] = bad;
        assert_eq!(t.nt(Sysno::NtQueryEaFile, &a), want, "{i} {bad:x}");
    }
}
