//! Unit tests of the storage (D304): rules of the tree, the format, and
//! stores opened twice in one process (two open file descriptions, so their
//! locks conflict as two processes' do).

use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::format::{self, LOG_HEADER, LogHeader, Next, Record};
use crate::seed::{self, REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_LINK, REG_SZ};
use crate::tree::{ChangeKind, Op, ROOT, Tree, flags};
use crate::{Error, HiveKind, Store, limits, utf16};

const BOOT_A: [u8; 16] = [0xA; 16];
const BOOT_B: [u8; 16] = [0xB; 16];

fn scratch(name: &str) -> PathBuf {
    let base = std::env::var_os("TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let p = base.join(format!("minwine-registry-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn open(p: &Path, boot: [u8; 16]) -> Store {
    Store::open_at_boot(p, "tester", boot).unwrap()
}

fn u(s: &str) -> Vec<u16> {
    utf16(s)
}

/// `path` below the hive's root.
fn lookup(store: &Store, kind: HiveKind, path: &str) -> Option<u64> {
    let comps: Vec<Vec<u16>> = path.split('\\').map(utf16).collect();
    let refs: Vec<&[u16]> = comps.iter().map(Vec::as_slice).collect();
    store.hive(kind).read(|t| t.lookup(ROOT, &refs)).unwrap()
}

fn value(store: &Store, kind: HiveKind, path: &str, name: &str) -> Option<(u32, Vec<u8>)> {
    let id = lookup(store, kind, path)?;
    store.hive(kind).read(|t| t.key(id).and_then(|k| k.value(&u(name))).map(|v| (v.ty, v.data.clone()))).unwrap()
}

fn set(store: &Store, kind: HiveKind, path: &str, name: &str, ty: u32, data: &[u8]) {
    store
        .hive(kind)
        .write(|t| {
            let mut id = ROOT;
            for c in path.split('\\').filter(|c| !c.is_empty()) {
                id = t.create_key(id, &u(c), None, 0)?.0;
            }
            t.set_value(id, &u(name), ty, data)
        })
        .unwrap();
}

fn log_path(p: &Path, kind: HiveKind) -> PathBuf {
    Store::dir(p).join(format!("{}.log", kind.stem()))
}

fn hive_path(p: &Path, kind: HiveKind) -> PathBuf {
    Store::dir(p).join(format!("{}.hive", kind.stem()))
}

// ------------------------------------------------------------------ tree

#[test]
fn names_are_case_insensitive_and_keep_their_spelling() {
    let mut t = Tree::new(1);
    let mut ch = Vec::new();
    t.apply(&Op::CreateKey { id: 2, parent: ROOT, name: u("MixedCase"), class: None, flags: 0 }, 5, &BOOT_A, &mut ch)
        .unwrap();
    assert_eq!(t.root().child(&u("MIXEDCASE")), Some(2));
    assert_eq!(t.root().child(&u("mixedcase")), Some(2));
    assert_eq!(t.key(2).unwrap().name(), u("MixedCase"));
    // Non-ASCII through the upcase table; a lone surrogate is kept as it is.
    let greek = u("αβγ");
    t.apply(&Op::CreateKey { id: 3, parent: ROOT, name: greek, class: None, flags: 0 }, 5, &BOOT_A, &mut ch).unwrap();
    assert_eq!(t.root().child(&u("ΑΒΓ")), Some(3));
    let lone = vec![0xD800, b'x' as u16];
    t.apply(&Op::CreateKey { id: 4, parent: ROOT, name: lone.clone(), class: None, flags: 0 }, 5, &BOOT_A, &mut ch)
        .unwrap();
    assert_eq!(t.root().child(&[0xD800, b'X' as u16]), Some(4));
    assert_eq!(t.key(4).unwrap().name(), lone);
    assert_eq!(
        t.apply(
            &Op::CreateKey { id: 5, parent: ROOT, name: u("MIXEDcase"), class: None, flags: 0 },
            5,
            &BOOT_A,
            &mut ch
        ),
        Err(Error::Exists)
    );
    assert_eq!(t.root().last_write(), 5, "a new subkey is a write of its parent");
}

#[test]
fn subkeys_sort_by_upcased_name_and_values_keep_creation_order() {
    let mut t = Tree::new(1);
    let mut ch = Vec::new();
    for (i, n) in ["b", "C", "a", "_z"].iter().enumerate() {
        let op = Op::CreateKey { id: 2 + i as u64, parent: ROOT, name: u(n), class: None, flags: 0 };
        t.apply(&op, 1, &BOOT_A, &mut ch).unwrap();
    }
    let names: Vec<String> = t.root().subkeys().map(|id| String::from_utf16_lossy(t.key(id).unwrap().name())).collect();
    assert_eq!(names, ["a", "b", "C", "_z"], "upcased: A B C _ (0x5F after the letters)");
    assert_eq!(t.root().subkey_at(2), Some(3));
    for n in ["one", "two", "three"] {
        t.apply(&Op::SetValue { key: ROOT, name: u(n), ty: 1, data: vec![] }, 1, &BOOT_A, &mut ch).unwrap();
    }
    t.apply(&Op::SetValue { key: ROOT, name: u("ONE"), ty: 4, data: vec![1, 0, 0, 0] }, 1, &BOOT_A, &mut ch).unwrap();
    t.apply(&Op::DeleteValue { key: ROOT, name: u("Two") }, 1, &BOOT_A, &mut ch).unwrap();
    let vals: Vec<(String, u32)> =
        t.root().values().iter().map(|v| (String::from_utf16_lossy(&v.name), v.ty)).collect();
    assert_eq!(vals, [("one".to_string(), 4), ("three".to_string(), 1)], "replaced in place, gap closed");
    assert_eq!(t.apply(&Op::DeleteValue { key: ROOT, name: u("two") }, 1, &BOOT_A, &mut ch), Err(Error::NotFound));
}

#[test]
fn deletion_ids_and_rename() {
    let mut t = Tree::new(1);
    let mut ch = Vec::new();
    let mk = |t: &mut Tree, id, parent, n: &str, ch: &mut Vec<_>| {
        t.apply(&Op::CreateKey { id, parent, name: u(n), class: None, flags: 0 }, 1, &BOOT_A, ch)
    };
    mk(&mut t, 2, ROOT, "a", &mut ch).unwrap();
    mk(&mut t, 3, 2, "b", &mut ch).unwrap();
    assert_eq!(t.check(&Op::DeleteKey { id: 2 }), Err(Error::HasSubkeys));
    assert_eq!(t.check(&Op::DeleteKey { id: ROOT }), Err(Error::CannotDelete));
    ch.clear();
    t.apply(&Op::DeleteKey { id: 3 }, 9, &BOOT_A, &mut ch).unwrap();
    assert_eq!(ch[0].kind, ChangeKind::Deleted);
    assert_eq!((ch[1].key, ch[1].kind), (2, ChangeKind::Name));
    assert!(t.key(3).is_none());
    assert_eq!(t.check(&Op::SetValue { key: 3, name: vec![], ty: 1, data: vec![] }), Err(Error::KeyDeleted));
    // A new key of the same name is another key: ids are never reused.
    assert!(mk(&mut t, 3, 2, "b", &mut ch).is_err());
    mk(&mut t, 4, 2, "b", &mut ch).unwrap();
    mk(&mut t, 5, 2, "c", &mut ch).unwrap();
    assert_eq!(t.check(&Op::RenameKey { id: 5, name: u("B") }), Err(Error::Exists));
    t.apply(&Op::RenameKey { id: 4, name: u("B2") }, 1, &BOOT_A, &mut ch).unwrap();
    assert_eq!(t.key(2).unwrap().child(&u("b2")), Some(4));
    assert_eq!(t.key(2).unwrap().child(&u("b")), None);
    assert!(t.is_ancestor_or_self(ROOT, 4) && t.is_ancestor_or_self(2, 4) && !t.is_ancestor_or_self(5, 4));
}

#[test]
fn limits_are_enforced_before_any_change() {
    let mut t = Tree::new(1);
    let mut ch = Vec::new();
    let mk = |id, parent, name: Vec<u16>, flags| Op::CreateKey { id, parent, name, class: None, flags };
    assert!(t.check(&mk(2, ROOT, vec![b'k' as u16; limits::KEY_NAME], 0)).is_ok());
    assert_eq!(t.check(&mk(2, ROOT, vec![b'k' as u16; limits::KEY_NAME + 1], 0)), Err(Error::NameInvalid));
    assert_eq!(t.check(&mk(2, ROOT, vec![], 0)), Err(Error::NameInvalid));
    assert_eq!(t.check(&mk(2, ROOT, u(r"a\b"), 0)), Err(Error::NameInvalid));
    assert_eq!(t.check(&mk(2, ROOT, u("a"), 8)), Err(Error::NameInvalid), "an unknown flag");
    let long_class = Op::CreateKey { id: 2, parent: ROOT, name: u("a"), class: Some(vec![1; 32_768]), flags: 0 };
    assert_eq!(t.check(&long_class), Err(Error::NameInvalid));
    let v = |name: Vec<u16>, data: Vec<u8>| Op::SetValue { key: ROOT, name, ty: 3, data };
    assert!(t.check(&v(vec![b'v' as u16; limits::VALUE_NAME], vec![])).is_ok());
    assert_eq!(t.check(&v(vec![b'v' as u16; limits::VALUE_NAME + 1], vec![])), Err(Error::NameInvalid));
    assert!(t.check(&v(vec![], vec![0; limits::VALUE_DATA])).is_ok());
    assert_eq!(t.check(&v(vec![], vec![0; limits::VALUE_DATA + 1])), Err(Error::TooLarge));
    let sd = |n| Op::SetSecurity { key: ROOT, security: Some(vec![0; n]) };
    assert!(t.check(&sd(limits::SECURITY)).is_ok());
    assert_eq!(t.check(&sd(limits::SECURITY + 1)), Err(Error::TooLarge));
    // Depth.
    let mut parent = ROOT;
    for d in 1..=limits::DEPTH {
        let id = 1 + d as u64;
        t.apply(&mk(id, parent, u("d"), 0), 1, &BOOT_A, &mut ch).unwrap();
        parent = id;
    }
    assert_eq!(t.key(parent).unwrap().depth(), limits::DEPTH);
    assert_eq!(t.check(&mk(parent + 1, parent, u("d"), 0)), Err(Error::TooDeep));
    // Volatility.
    t.apply(&mk(parent + 1, ROOT, u("vol"), flags::VOLATILE), 1, &BOOT_A, &mut ch).unwrap();
    assert_eq!(t.check(&mk(parent + 2, parent + 1, u("p"), 0)), Err(Error::ChildMustBeVolatile));
    assert!(t.check(&mk(parent + 2, parent + 1, u("p"), flags::VOLATILE)).is_ok());
}

#[test]
fn volatile_keys_of_another_boot_are_pruned_with_their_subtree() {
    let mut t = Tree::new(1);
    let mut ch = Vec::new();
    let mk = |id, parent, n: &str, f| Op::CreateKey { id, parent, name: u(n), class: None, flags: f };
    t.apply(&mk(2, ROOT, "v", flags::VOLATILE), 1, &BOOT_A, &mut ch).unwrap();
    t.apply(&mk(3, 2, "w", flags::VOLATILE), 1, &BOOT_A, &mut ch).unwrap();
    t.apply(&mk(4, ROOT, "p", 0), 1, &BOOT_A, &mut ch).unwrap();
    assert_eq!(t.key(2).unwrap().boot(), BOOT_A);
    assert_eq!(t.key(4).unwrap().boot(), [0; 16]);
    assert!(t.prune_volatile(&BOOT_A).is_empty());
    let ch = t.prune_volatile(&BOOT_B);
    assert!(t.key(2).is_none() && t.key(3).is_none() && t.key(4).is_some());
    assert!(t.root().child(&u("v")).is_none());
    assert!(ch.contains(&crate::Change { key: ROOT, kind: ChangeKind::Name }));
    t.apply(&mk(5, ROOT, "v", 0), 1, &BOOT_B, &mut Vec::new()).unwrap();
}

// ----------------------------------------------------------------- format

#[test]
fn records_and_checkpoints_round_trip() {
    let ops = vec![
        Op::CreateKey { id: 2, parent: ROOT, name: u("k"), class: Some(u("cls")), flags: flags::LINK },
        Op::SetValue { key: 2, name: u(""), ty: 0xDEAD_BEEF, data: vec![0, 1, 2] },
        Op::DeleteValue { key: 2, name: u("x") },
        Op::RenameKey { id: 2, name: u("k2") },
        Op::SetLastWrite { key: 2, time: 77 },
        Op::SetUserFlags { key: 2, flags: 3 },
        Op::SetSecurity { key: 2, security: Some(vec![9; 20]) },
        Op::SetSecurity { key: 2, security: None },
        Op::DeleteKey { id: 2 },
        Op::SeedLevel { level: 7 },
    ];
    let r = Record { seq: 42, boot: BOOT_A, time: 1234, ops };
    let bytes = r.encode().unwrap();
    match format::next_record(&bytes, 0).unwrap() {
        Next::Record(back, len) => {
            assert_eq!(back, r);
            assert_eq!(len, bytes.len() as u64);
        }
        other => panic!("{other:?}"),
    }
    let mut bad = bytes.clone();
    *bad.last_mut().unwrap() ^= 1;
    assert!(matches!(format::next_record(&bad, 0).unwrap(), Next::Bad(_)));
    assert!(matches!(format::next_record(&bytes[..bytes.len() - 1], 0).unwrap(), Next::Bad(_)));
    assert!(matches!(format::next_record(&[0u8; 100], 0).unwrap(), Next::Bad(_)));
    assert!(matches!(format::next_record(&bytes, bytes.len() as u64).unwrap(), Next::End));
    let h = LogHeader { kind: HiveKind::User, hive_id: BOOT_B, base_seq: 9, durable_len: 1000 };
    assert_eq!(LogHeader::decode(&h.encode()).unwrap(), h);
    let mut hb = h.encode();
    hb[33] ^= 1;
    assert!(matches!(LogHeader::decode(&hb), Err(Error::Corrupt(_))));
}

// ------------------------------------------------------------------ store

#[test]
fn a_new_store_is_seeded_and_keeps_its_identity() {
    let p = scratch("seeded");
    let s = open(&p, BOOT_A);
    let sid = s.sid().to_string();
    let parts: Vec<&str> = sid.split('-').collect();
    assert_eq!(&parts[..4], ["S", "1", "5", "21"]);
    assert_eq!(parts.len(), 8);
    assert_eq!(parts[7], "1001");
    assert!(parts[4..7].iter().all(|p| p.parse::<u32>().is_ok()));
    let cv = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    assert_eq!(value(&s, HiveKind::Machine, cv, "CurrentBuildNumber"), Some((REG_SZ, seed::sz("26100"))));
    assert_eq!(value(&s, HiveKind::Machine, cv, "currentmajorversionnumber"), Some((REG_DWORD, seed::dword(10))));
    let profile = format!(r"{cv}\ProfileList\{sid}");
    assert_eq!(
        value(&s, HiveKind::Machine, &profile, "ProfileImagePath"),
        Some((REG_EXPAND_SZ, seed::sz(r"C:\Users\tester")))
    );
    assert_eq!(value(&s, HiveKind::Machine, &profile, "Sid"), Some((REG_BINARY, seed::sid_bytes(&sid).unwrap())));
    let ccs = lookup(&s, HiveKind::Machine, r"SYSTEM\CurrentControlSet").unwrap();
    assert!(s.hive(HiveKind::Machine).read(|t| t.key(ccs).unwrap().is_link()).unwrap());
    assert_eq!(
        value(&s, HiveKind::User, r"Software\Classes", "SymbolicLinkValue"),
        Some((REG_LINK, seed::link(&format!(r"\REGISTRY\USER\{sid}_Classes"))))
    );
    assert_eq!(s.hive(HiveKind::Classes).read(|t| t.key_count()).unwrap(), 2, "the root and its Wow6432Node (level 2)");
    assert_eq!(
        String::from_utf16_lossy(s.hive(HiveKind::Classes).identity()),
        format!(r"\REGISTRY\USER\{sid}_Classes")
    );
    for k in HiveKind::ALL {
        assert_eq!(s.hive(k).read(|t| t.seed_level()).unwrap(), seed::LEVEL);
        assert_eq!(s.hive(k).sequence().unwrap(), 0, "seeds are the checkpoint, not a commit");
    }
    drop(s);
    let again = open(&p, BOOT_A);
    assert_eq!(again.sid(), sid, "the identity is the store's, not the opener's");
    assert_eq!(Store::open_at_boot(&p, "someone-else", BOOT_A).unwrap().sid(), sid);
    let _ = std::fs::remove_dir_all(p);
}

#[test]
fn seeds_add_what_is_missing_and_never_overwrite() {
    let mut t = Tree::new(1);
    let ctx = seed::Context { sid: "S-1-5-21-1-2-3-1001", user: "u" };
    {
        let mut txn = crate::Txn::new(&mut t, 1, BOOT_A);
        let (sw, _) = txn.create_key(ROOT, &u("SOFTWARE"), None, 0).unwrap();
        let (ms, _) = txn.create_key(sw, &u("Microsoft"), None, 0).unwrap();
        let (nt, _) = txn.create_key(ms, &u("Windows NT"), None, 0).unwrap();
        let (cv, _) = txn.create_key(nt, &u("CurrentVersion"), None, 0).unwrap();
        txn.set_value(cv, &u("ProductName"), REG_SZ, &seed::sz("changed by a program")).unwrap();
        seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
    }
    let cv = t.lookup(ROOT, &[&u("SOFTWARE"), &u("Microsoft"), &u("Windows NT"), &u("CurrentVersion")]).unwrap();
    assert_eq!(t.key(cv).unwrap().value(&u("ProductName")).unwrap().data, seed::sz("changed by a program"));
    assert_eq!(t.key(cv).unwrap().value(&u("CurrentBuild")).unwrap().data, seed::sz("26100"));
    assert_eq!(t.seed_level(), seed::LEVEL);
    assert_eq!(seed::sid_bytes("S-1-5-18").unwrap(), [1, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0]);
    assert!(seed::sid_bytes("S-1-5").is_none() && seed::sid_bytes("X-1-5-18").is_none());
}

/// Level 4 (D460): a store at an older level gains DirectInput's class
/// registrations when it is next opened, in r2's shape, and a value a
/// program already set there is kept.
#[test]
fn an_older_store_gains_the_directinput_classes_without_overwriting() {
    let mut t = Tree::new(1);
    let ctx = seed::Context { sid: "S-1-5-21-1-2-3-1001", user: "u" };
    let path = |p: &str| -> Vec<Vec<u16>> { p.split('\\').map(u).collect() };
    let find = |t: &Tree, p: &str| {
        let comps = path(p);
        let refs: Vec<&[u16]> = comps.iter().map(Vec::as_slice).collect();
        t.lookup(ROOT, &refs)
    };
    let (di8, di8_server, _, _) = seed::DIRECTINPUT_CLASSES[0];
    {
        let mut txn = crate::Txn::new(&mut t, 1, BOOT_A);
        txn.set_seed_level(3).unwrap();
        let mut id = ROOT;
        for c in path(di8) {
            id = txn.create_key(id, &c, None, 0).unwrap().0;
        }
        txn.set_value(id, &u(""), REG_SZ, &seed::sz("a program's own")).unwrap();
        seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
    }
    assert_eq!(t.seed_level(), seed::LEVEL);
    let class = find(&t, di8).unwrap();
    assert_eq!(t.key(class).unwrap().value(&u("")).unwrap().data, seed::sz("a program's own"));
    let server = find(&t, di8_server).unwrap();
    assert_eq!(t.key(class).unwrap().child(&u("InprocServer32")), Some(server), "opened case-insensitively");
    for (class, server, name, dll) in seed::DIRECTINPUT_CLASSES.into_iter().skip(1) {
        let c = t.key(find(&t, class).unwrap()).unwrap();
        assert_eq!((c.value(&u("")).unwrap().ty, &c.value(&u("")).unwrap().data), (REG_SZ, &seed::sz(name)));
        assert_eq!(c.values().len(), 1);
        assert_eq!(c.subkey_count(), 1);
        let s = t.key(find(&t, server).unwrap()).unwrap();
        assert_eq!(s.name(), u("InProcServer32"), "spelled as Windows enumerates it");
        assert_eq!(s.value(&u("")).unwrap().data, seed::sz(&format!(r"C:\Windows\System32\{dll}")));
        assert_eq!(s.value(&u("ThreadingModel")).map(|v| (v.ty, v.data.clone())), Some((REG_SZ, seed::sz("Both"))));
        assert_eq!(s.values().len(), 2);
    }
}

/// Levels 13 and 14 (D778, D781): a store at level 12 gains the KnownDLLs key, whose
/// values are exactly the DLLs `docs/known-dlls.txt` flags `knowndll`,
/// and the eight MMCSS task keys.
#[test]
fn a_level_12_store_gains_the_known_dlls_and_mmcss_task_keys() {
    let mut t = Tree::new(1);
    let ctx = seed::Context { sid: "S-1-5-21-1-2-3-1001", user: "u" };
    let find = |t: &Tree, p: &str| {
        let comps: Vec<Vec<u16>> = p.split('\\').map(u).collect();
        let refs: Vec<&[u16]> = comps.iter().map(Vec::as_slice).collect();
        t.lookup(ROOT, &refs)
    };
    {
        let mut txn = crate::Txn::new(&mut t, 1, BOOT_A);
        txn.set_seed_level(12).unwrap();
        seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
    }
    let k = t.key(find(&t, seed::KNOWN_DLLS_KEY).unwrap()).unwrap();
    assert_eq!(k.values().len(), seed::KNOWN_DLLS.len());
    for (name, file) in seed::KNOWN_DLLS {
        assert_eq!(k.value(&u(name)).map(|v| (v.ty, v.data.clone())), Some((REG_SZ, seed::sz(file))), "{name}");
    }
    let mut files: Vec<String> = seed::KNOWN_DLLS.iter().map(|&(_, f)| f.to_ascii_lowercase()).collect();
    files.sort_unstable();
    let listed: Vec<&str> = include_str!("../../../docs/known-dlls.txt")
        .lines()
        .filter(|l| !l.starts_with('#') && l.split_whitespace().skip(1).any(|f| f == "knowndll"))
        .filter_map(|l| l.split_whitespace().next())
        .collect();
    assert_eq!(files, listed, "the key and the loader's rule name the same DLLs");
    // D781: Windows' spelling of the data, and the Games task's values.
    assert_eq!(k.value(&u("PSAPI")).map(|v| v.data.clone()), Some(seed::sz("PSAPI.DLL")));
    let games = t
        .key(find(&t, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Games").unwrap())
        .unwrap();
    assert_eq!(games.values().len(), 7);
    assert_eq!(
        games.value(&u("Clock Rate")).map(|v| (v.ty, v.data.clone())),
        Some((REG_DWORD, 10000u32.to_le_bytes().to_vec()))
    );
    for task in [
        "Audio",
        "Capture",
        "DisplayPostProcessing",
        "Distribution",
        "Games",
        "Playback",
        "Pro Audio",
        "Window Manager",
    ] {
        let path = format!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\{task}");
        assert!(find(&t, &path).is_some(), "{task}");
    }
}

/// Level 5 (D479): a store at level 4 gains MMDeviceEnumerator's class
/// registration when it is next opened; a ThreadingModel a program changed
/// is kept.
#[test]
fn a_level_4_store_gains_the_mmdevice_enumerator_class() {
    let mut t = Tree::new(1);
    let ctx = seed::Context { sid: "S-1-5-21-1-2-3-1001", user: "u" };
    let path = |p: &str| -> Vec<Vec<u16>> { p.split('\\').map(u).collect() };
    let find = |t: &Tree, p: &str| {
        let comps = path(p);
        let refs: Vec<&[u16]> = comps.iter().map(Vec::as_slice).collect();
        t.lookup(ROOT, &refs)
    };
    let (class, server) = seed::MMDEVICE_CLASS;
    {
        let mut txn = crate::Txn::new(&mut t, 1, BOOT_A);
        txn.set_seed_level(4).unwrap();
        seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
    }
    assert_eq!(t.seed_level(), seed::LEVEL);
    assert_eq!(seed::LEVEL, 25);
    let c = t.key(find(&t, class).unwrap()).unwrap();
    // D507: the class's name (level 6), as native runs r1 and r2 show it.
    assert_eq!(c.value(&u("")).map(|v| (v.ty, v.data.clone())), Some((REG_SZ, seed::sz("MMDeviceEnumerator class"))));
    assert_eq!(c.values().len(), 1);
    assert_eq!(c.subkey_count(), 1);
    let s = t.key(find(&t, server).unwrap()).unwrap();
    assert_eq!(s.name(), u("InprocServer32"));
    assert_eq!(
        s.value(&u("")).map(|v| (v.ty, v.data.clone())),
        Some((seed::REG_EXPAND_SZ, seed::sz(r"%SystemRoot%\System32\MMDevApi.dll"))),
        "REG_EXPAND_SZ (r1 and r2, D507), spelt as r3 shows it (D512)"
    );
    assert_eq!(s.value(&u("ThreadingModel")).map(|v| (v.ty, v.data.clone())), Some((REG_SZ, seed::sz("Both"))));
    assert_eq!(s.values().len(), 2);
    // Applied again from level 4 over a program's change: nothing overwritten.
    let id = find(&t, server).unwrap();
    {
        let mut txn = crate::Txn::new(&mut t, 2, BOOT_A);
        txn.set_value(id, &u("ThreadingModel"), REG_SZ, &seed::sz("Apartment")).unwrap();
        txn.set_seed_level(4).unwrap();
        seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
    }
    assert_eq!(t.key(id).unwrap().value(&u("ThreadingModel")).unwrap().data, seed::sz("Apartment"));
}

/// Level 11 (D667 item 2): a store at level 10 gains the UI-language
/// values of native run r1, in both hives; a value a program set is kept.
#[test]
fn a_level_10_store_gains_the_ui_language_values() {
    let ctx = seed::Context { sid: "S-1-5-21-1-2-3-1001", user: "u" };
    let path = |p: &str| -> Vec<Vec<u16>> { p.split('\\').map(u).collect() };
    let find = |t: &Tree, p: &str| {
        let comps = path(p);
        let refs: Vec<&[u16]> = comps.iter().map(Vec::as_slice).collect();
        t.lookup(ROOT, &refs)
    };
    let value = |t: &Tree, p: &str, n: &str| {
        let k = t.key(find(t, p).unwrap()).unwrap();
        k.value(&u(n)).map(|v| (v.ty, v.data.clone()))
    };
    let mut m = Tree::new(1);
    {
        let mut txn = crate::Txn::new(&mut m, 1, BOOT_A);
        txn.set_seed_level(10).unwrap();
        seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
    }
    let ui = r"SYSTEM\ControlSet001\Control\MUI\UILanguages\en-US";
    assert_eq!(value(&m, ui, "LCID"), Some((seed::REG_DWORD, seed::dword(0x409))));
    assert_eq!(value(&m, ui, "Type"), Some((seed::REG_DWORD, seed::dword(0x111))));
    let nls = r"SYSTEM\ControlSet001\Control\Nls\Language";
    assert_eq!(value(&m, nls, "InstallLanguage"), Some((REG_SZ, seed::sz("0409"))));
    assert_eq!(value(&m, nls, "Default"), Some((REG_SZ, seed::sz("0409"))));
    let mut usr = Tree::new(1);
    {
        let mut txn = crate::Txn::new(&mut usr, 1, BOOT_A);
        txn.set_seed_level(10).unwrap();
        seed::apply(&mut txn, HiveKind::User, &ctx).unwrap();
    }
    // r1's twelve bytes: "en-US" and one NUL, as REG_MULTI_SZ.
    let cached = value(&usr, r"Control Panel\Desktop\MuiCached", "MachinePreferredUILanguages").unwrap();
    assert_eq!(cached, (seed::REG_MULTI_SZ, seed::sz("en-US")));
    assert_eq!(cached.1.len(), 12);
    let profile = r"Control Panel\International\User Profile";
    assert_eq!(value(&usr, profile, "Languages"), Some((seed::REG_MULTI_SZ, seed::multi_sz(&["en-US"]))));
    let sub = r"Control Panel\International\User Profile\en-US";
    assert_eq!(value(&usr, sub, "0409:00000409"), Some((seed::REG_DWORD, seed::dword(1))));
    let intl = r"Control Panel\International";
    assert_eq!(value(&usr, intl, "LocaleName"), Some((REG_SZ, seed::sz("en-US"))));
    assert_eq!(value(&usr, intl, "sCountry"), None);
    // Applied again from level 10 over a program's change: kept.
    let id = find(&usr, intl).unwrap();
    {
        let mut txn = crate::Txn::new(&mut usr, 2, BOOT_A);
        txn.set_value(id, &u("LocaleName"), REG_SZ, &seed::sz("de-DE")).unwrap();
        txn.set_seed_level(10).unwrap();
        seed::apply(&mut txn, HiveKind::User, &ctx).unwrap();
    }
    assert_eq!(usr.key(id).unwrap().value(&u("LocaleName")).unwrap().data, seed::sz("de-DE"));
}

/// Level 6 (D507): a store seeded at level 5 gains the class's name and
/// keeps the REG_SZ server path level 5 gave it before D507.
#[test]
fn a_level_5_store_gains_the_class_name_and_keeps_its_server_value() {
    let mut t = Tree::new(1);
    let ctx = seed::Context { sid: "S-1-5-21-1-2-3-1001", user: "u" };
    let comps = |p: &str| -> Vec<Vec<u16>> { p.split('\\').map(u).collect() };
    let (class, server) = seed::MMDEVICE_CLASS;
    let old = seed::sz(r"C:\Windows\System32\mmdevapi.dll");
    {
        let mut txn = crate::Txn::new(&mut t, 1, BOOT_A);
        let mut make = |p: &str| {
            let mut id = ROOT;
            for c in comps(p) {
                id = txn.create_key(id, &c, None, 0).unwrap().0;
            }
            id
        };
        make(class);
        let s = make(server);
        txn.set_value(s, &u(""), REG_SZ, &old).unwrap();
        txn.set_value(s, &u("ThreadingModel"), REG_SZ, &seed::sz("Both")).unwrap();
        txn.set_seed_level(5).unwrap();
        seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
    }
    assert_eq!(t.seed_level(), seed::LEVEL);
    let find = |p: &str| {
        let c = comps(p);
        let refs: Vec<&[u16]> = c.iter().map(Vec::as_slice).collect();
        t.lookup(ROOT, &refs).unwrap()
    };
    let c = t.key(find(class)).unwrap();
    assert_eq!(c.value(&u("")).map(|v| (v.ty, v.data.clone())), Some((REG_SZ, seed::sz("MMDeviceEnumerator class"))));
    let s = t.key(find(server)).unwrap();
    assert_eq!(s.value(&u("")).map(|v| (v.ty, v.data.clone())), Some((REG_SZ, old)));
}

/// Level 7 (M9 Task 35, D576 item 6): a store seeded at level 6 gains the
/// FIPS policy, off, below ControlSet001 (CurrentControlSet links there); a
/// value a program set first is kept.
#[test]
fn a_level_6_store_gains_the_fips_policy_without_overwriting() {
    let ctx = seed::Context { sid: "S-1-5-21-1-2-3-1001", user: "u" };
    let comps = |p: &str| -> Vec<Vec<u16>> { p.split('\\').map(u).collect() };
    let find = |t: &Tree, p: &str| {
        let c = comps(p);
        let refs: Vec<&[u16]> = c.iter().map(Vec::as_slice).collect();
        t.lookup(ROOT, &refs)
    };
    let mut t = Tree::new(1);
    {
        let mut txn = crate::Txn::new(&mut t, 1, BOOT_A);
        txn.set_seed_level(6).unwrap();
        seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
    }
    assert_eq!(t.seed_level(), seed::LEVEL);
    let k = t.key(find(&t, seed::FIPS_POLICY).unwrap()).unwrap();
    assert_eq!(k.value(&u("Enabled")).map(|v| (v.ty, v.data.clone())), Some((REG_DWORD, seed::dword(0))));
    assert_eq!(k.values().len(), 1);
    // A program's own value stays.
    let mut t = Tree::new(1);
    {
        let mut txn = crate::Txn::new(&mut t, 1, BOOT_A);
        let mut id = ROOT;
        for c in comps(seed::FIPS_POLICY) {
            id = txn.create_key(id, &c, None, 0).unwrap().0;
        }
        txn.set_value(id, &u("Enabled"), REG_DWORD, &seed::dword(1)).unwrap();
        txn.set_seed_level(6).unwrap();
        seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
    }
    let k = t.key(find(&t, seed::FIPS_POLICY).unwrap()).unwrap();
    assert_eq!(k.value(&u("Enabled")).unwrap().data, seed::dword(1));
}

/// Level 8 (M9 Task 51, D595): a store seeded at level 7 gains 10.0.26100's
/// build values (native run r1 of `m9_version_probe`); a build value still
/// holding level 1's 19045 is replaced, one a program changed is kept.
#[test]
fn a_level_7_store_moves_to_build_26100_and_keeps_a_programs_value() {
    let ctx = seed::Context { sid: "S-1-5-21-1-2-3-1001", user: "u" };
    let comps: Vec<Vec<u16>> = seed::CURRENT_VERSION.split('\\').map(u).collect();
    let mut t = Tree::new(1);
    {
        let mut txn = crate::Txn::new(&mut t, 1, BOOT_A);
        let mut id = ROOT;
        for c in &comps {
            id = txn.create_key(id, c, None, 0).unwrap().0;
        }
        txn.set_value(id, &u("CurrentBuild"), REG_SZ, &seed::sz("19045")).unwrap();
        txn.set_value(id, &u("CurrentBuildNumber"), REG_SZ, &seed::sz("a program's own")).unwrap();
        txn.set_value(id, &u("ProductName"), REG_SZ, &seed::sz("Windows 10 Pro")).unwrap();
        txn.set_seed_level(7).unwrap();
        seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
    }
    assert_eq!(t.seed_level(), seed::LEVEL);
    let refs: Vec<&[u16]> = comps.iter().map(Vec::as_slice).collect();
    let k = t.key(t.lookup(ROOT, &refs).unwrap()).unwrap();
    let get = |n: &str| k.value(&u(n)).map(|v| (v.ty, v.data.clone()));
    assert_eq!(get("CurrentBuild"), Some((REG_SZ, seed::sz("26100"))), "level 1's seed is replaced");
    assert_eq!(get("CurrentBuildNumber"), Some((REG_SZ, seed::sz("a program's own"))));
    assert_eq!(get("DisplayVersion"), Some((REG_SZ, seed::sz("24H2"))));
    assert_eq!(get("ReleaseId"), Some((REG_SZ, seed::sz("2009"))));
    assert_eq!(get("BuildBranch"), Some((REG_SZ, seed::sz("ge_release"))));
    assert_eq!(get("BuildLab"), Some((REG_SZ, seed::sz("26100.ge_release.240331-1435"))));
    assert_eq!(get("BuildLabEx"), Some((REG_SZ, seed::sz("26100.1.amd64fre.ge_release.240331-1435"))));
    assert_eq!(get("ProductName"), Some((REG_SZ, seed::sz("Windows 10 Pro"))), "a client value: unchanged (D594)");
    assert_eq!(get("UBR"), Some((REG_DWORD, seed::dword(8037))), "level 9's update revision (D604)");
}

/// Level 9 (M9 Task 51, D604): a store seeded at level 8 gains the client
/// run's values: the update revision 8037, the client edition's values and
/// `ProductOptions`; a value a program set is kept, and the build stays
/// 24H2's 26100 (the client's 26200 is its enablement package's).
#[test]
fn a_level_8_store_gains_the_client_values_and_keeps_a_programs_value() {
    let ctx = seed::Context { sid: "S-1-5-21-1-2-3-1001", user: "u" };
    let comps: Vec<Vec<u16>> = seed::CURRENT_VERSION.split('\\').map(u).collect();
    let mut t = Tree::new(1);
    {
        let mut txn = crate::Txn::new(&mut t, 1, BOOT_A);
        let mut id = ROOT;
        for c in &comps {
            id = txn.create_key(id, c, None, 0).unwrap().0;
        }
        txn.set_value(id, &u("CurrentBuild"), REG_SZ, &seed::sz("26100")).unwrap();
        txn.set_value(id, &u("SoftwareType"), REG_SZ, &seed::sz("a program's own")).unwrap();
        txn.set_seed_level(8).unwrap();
        seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
    }
    assert_eq!(t.seed_level(), seed::LEVEL);
    let refs: Vec<&[u16]> = comps.iter().map(Vec::as_slice).collect();
    let k = t.key(t.lookup(ROOT, &refs).unwrap()).unwrap();
    let get = |n: &str| k.value(&u(n)).map(|v| (v.ty, v.data.clone()));
    assert_eq!(get("UBR"), Some((REG_DWORD, seed::dword(8037))));
    assert_eq!(get("BaseBuildRevisionNumber"), Some((REG_DWORD, seed::dword(1))));
    assert_eq!(get("LCUVer"), Some((REG_SZ, seed::sz("10.0.26100.8037"))));
    assert_eq!(get("CompositionEditionID"), Some((REG_SZ, seed::sz("Enterprise"))));
    assert_eq!(get("CurrentType"), Some((REG_SZ, seed::sz("Multiprocessor Free"))));
    assert_eq!(get("SoftwareType"), Some((REG_SZ, seed::sz("a program's own"))));
    assert_eq!(get("CurrentBuild"), Some((REG_SZ, seed::sz("26100"))));
    assert_eq!(get("DisplayVersion"), None, "level 8's value; this store skipped it");
    for private in ["ProductId", "DigitalProductId", "InstallDate", "RegisteredOwner", "BuildGUID"] {
        assert_eq!(get(private), None, "{private} is the machine's own");
    }
    let po_comps: Vec<Vec<u16>> = seed::PRODUCT_OPTIONS.split('\\').map(u).collect();
    let po_refs: Vec<&[u16]> = po_comps.iter().map(Vec::as_slice).collect();
    let po = t.key(t.lookup(ROOT, &po_refs).unwrap()).unwrap();
    assert_eq!(po.value(&u("ProductType")).map(|v| (v.ty, v.data.clone())), Some((REG_SZ, seed::sz("WinNT"))));
    let suite = po.value(&u("ProductSuite")).unwrap();
    assert_eq!((suite.ty, suite.data.len()), (seed::REG_MULTI_SZ, 34), "registry-product-options ProductSuite size=34");
    assert_eq!(suite.data, seed::multi_sz(&["Terminal Server"]));
}

#[test]
fn every_value_type_and_unicode_name_round_trips_through_reopen_and_checkpoint() {
    let p = scratch("roundtrip");
    let s = open(&p, BOOT_A);
    let names: Vec<Vec<u16>> = vec![
        vec![], // the default value
        u("plain"),
        u("ÄÖÜ ß and 日本語"),
        u("😀 pair"),
        vec![0xDC00, 0x41], // a lone low surrogate
        vec![b'x' as u16; limits::VALUE_NAME],
        u(r"back\slash ok in a value"),
    ];
    let mut expect = Vec::new();
    let key = s
        .hive(HiveKind::User)
        .write(|t| {
            let (k, created) = t.create_key(ROOT, &u("Ünïcödé 😀"), Some(&u("MyClass")), 0)?;
            assert!(created);
            t.set_security(k, Some(&[1, 0, 4, 0x80]))?;
            t.set_user_flags(k, 5)?;
            for (i, n) in names.iter().enumerate() {
                for ty in [0u32, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 0x1234_5678] {
                    let name: Vec<u16> = if n.is_empty() && ty != 0 {
                        continue;
                    } else if ty == 0 {
                        n.clone()
                    } else {
                        let mut m = n.clone();
                        m.truncate(limits::VALUE_NAME - 12);
                        m.extend(utf16(&format!("#{ty}")));
                        m
                    };
                    let data: Vec<u8> = (0..(i * 37 + ty as usize % 50)).map(|b| (b * 7) as u8).collect();
                    t.set_value(k, &name, ty, &data)?;
                    expect.push((name, ty, data));
                }
            }
            t.set_value(k, &u("big"), 3, &vec![0x5A; 1 << 20])?;
            t.set_value(k, &u("nuls"), 1, &[0, 0, 0, 0, 65, 0, 0, 0])?;
            Ok(k)
        })
        .unwrap();
    expect.push((u("big"), 3, vec![0x5A; 1 << 20]));
    expect.push((u("nuls"), 1, vec![0, 0, 0, 0, 65, 0, 0, 0]));
    let check = |s: &Store| {
        s.hive(HiveKind::User)
            .read(|t| {
                let k = t.key(key).expect("the key");
                assert_eq!(k.name(), u("Ünïcödé 😀"));
                assert_eq!(k.class(), Some(&u("MyClass")[..]));
                assert_eq!(k.security(), Some(&[1u8, 0, 4, 0x80][..]));
                assert_eq!(k.user_flags(), 5);
                let got: Vec<(Vec<u16>, u32, Vec<u8>)> =
                    k.values().iter().map(|v| (v.name.clone(), v.ty, v.data.clone())).collect();
                assert_eq!(got, expect, "every value, in creation order");
            })
            .unwrap();
    };
    check(&s);
    // Another description of the store reads it from the journal...
    check(&open(&p, BOOT_A));
    // ...and from a checkpoint.
    s.hive(HiveKind::User).write_checkpoint().unwrap();
    let log_len = std::fs::metadata(log_path(&p, HiveKind::User)).unwrap().len();
    assert_eq!(log_len, LOG_HEADER, "a checkpoint starts an empty journal");
    check(&open(&p, BOOT_A));
    let _ = std::fs::remove_dir_all(p);
}

#[test]
fn commits_are_seen_by_another_store_and_nothing_is_lost_between_two_writers() {
    let p = scratch("two-writers");
    let a = open(&p, BOOT_A);
    let b = open(&p, BOOT_A);
    set(&a, HiveKind::Machine, r"SOFTWARE\T", "v", REG_SZ, &seed::sz("from a"));
    assert_eq!(value(&b, HiveKind::Machine, r"SOFTWARE\T", "v"), Some((REG_SZ, seed::sz("from a"))));
    let counter = |s: &Store| {
        s.hive(HiveKind::Machine)
            .write(|t| {
                let (k, _) = t.create_key(ROOT, &u("Counter"), None, 0)?;
                let n = t
                    .tree()
                    .key(k)
                    .and_then(|k| k.value(&u("n")))
                    .map_or(0, |v| u32::from_le_bytes(v.data[..4].try_into().unwrap()));
                t.set_value(k, &u("n"), REG_DWORD, &(n + 1).to_le_bytes())
            })
            .unwrap();
    };
    std::thread::scope(|sc| {
        sc.spawn(|| (0..200).for_each(|_| counter(&a)));
        sc.spawn(|| (0..200).for_each(|_| counter(&b)));
    });
    assert_eq!(value(&a, HiveKind::Machine, "Counter", "n"), Some((REG_DWORD, 400u32.to_le_bytes().to_vec())));
    assert_eq!(value(&b, HiveKind::Machine, "Counter", "n"), Some((REG_DWORD, 400u32.to_le_bytes().to_vec())));
    assert_eq!(a.hive(HiveKind::Machine).sequence().unwrap(), b.hive(HiveKind::Machine).sequence().unwrap());
    let _ = std::fs::remove_dir_all(p);
}

#[test]
fn a_failed_commit_changes_nothing_and_an_empty_one_writes_nothing() {
    let p = scratch("rollback");
    let s = open(&p, BOOT_A);
    let other = open(&p, BOOT_A);
    let len = || std::fs::metadata(log_path(&p, HiveKind::Machine)).unwrap().len();
    let before = len();
    let r = s.hive(HiveKind::Machine).write(|t| {
        let (k, _) = t.create_key(ROOT, &u("Half"), None, 0)?;
        t.set_value(k, &u("v"), 1, &[1])?;
        t.delete_value(k, &u("absent"))
    });
    assert_eq!(r, Err(Error::NotFound));
    assert_eq!(len(), before);
    assert_eq!(lookup(&s, HiveKind::Machine, "Half"), None, "rolled back in this store's cache");
    assert_eq!(lookup(&other, HiveKind::Machine, "Half"), None);
    let r = s.hive(HiveKind::Machine).write(|t| t.create_key(ROOT, &u("SOFTWARE"), None, 0));
    assert!(!r.unwrap().1, "opening an existing key commits nothing");
    assert_eq!(len(), before);
    assert_eq!(s.hive(HiveKind::Machine).sequence().unwrap(), 0);
    let r = s.hive(HiveKind::Machine).write(|t| t.set_value(ROOT, &u("big"), 3, &vec![0; limits::VALUE_DATA + 1]));
    assert_eq!(r, Err(Error::TooLarge));
    assert_eq!(len(), before);
    let _ = std::fs::remove_dir_all(p);
}

#[test]
fn volatile_keys_live_until_the_boot_changes() {
    let p = scratch("volatile");
    let a = open(&p, BOOT_A);
    let vol = a
        .hive(HiveKind::Machine)
        .write(|t| {
            let (v, _) = t.create_key(ROOT, &u("Vol"), None, flags::VOLATILE)?;
            t.set_value(v, &u("x"), 1, &[1])?;
            assert_eq!(t.create_key(v, &u("persistent"), None, 0), Err(Error::ChildMustBeVolatile));
            t.create_key(v, &u("child"), None, flags::VOLATILE)?;
            Ok(v)
        })
        .unwrap();
    // Same boot, another store: there.
    let a2 = open(&p, BOOT_A);
    assert!(lookup(&a2, HiveKind::Machine, r"Vol\child").is_some());
    // A checkpoint in boot A keeps them.
    a.hive(HiveKind::Machine).write_checkpoint().unwrap();
    assert!(lookup(&open(&p, BOOT_A), HiveKind::Machine, "Vol").is_some());
    drop((a, a2));
    // After a "reboot": gone, and the name can be taken by a persistent key.
    let b = open(&p, BOOT_B);
    assert_eq!(lookup(&b, HiveKind::Machine, "Vol"), None);
    assert!(b.hive(HiveKind::Machine).read(|t| t.key(vol).is_none()).unwrap());
    set(&b, HiveKind::Machine, "Vol", "p", 1, &[2]);
    // The journal now holds boot A's volatile key and boot B's persistent
    // one of the same name: replay prunes at the change of boot.
    let b2 = open(&p, BOOT_B);
    assert_eq!(value(&b2, HiveKind::Machine, "Vol", "p"), Some((1, vec![2])));
    assert_eq!(value(&b2, HiveKind::Machine, "Vol", "x"), None);
    let _ = std::fs::remove_dir_all(p);
}

#[test]
fn a_torn_tail_is_cut_and_the_store_goes_on() {
    let p = scratch("torn");
    let s = open(&p, BOOT_A);
    set(&s, HiveKind::User, "K", "a", 1, &[1]);
    s.hive(HiveKind::User).flush().unwrap();
    set(&s, HiveKind::User, "K", "b", 1, &[2]);
    drop(s);
    let log = log_path(&p, HiveKind::User);
    // Half a record past the durable length, a tail of zeros, a whole
    // record with a bad checksum.
    let r = Record { seq: 9, boot: BOOT_A, time: 1, ops: vec![Op::SeedLevel { level: 1 }] }.encode().unwrap();
    let mut flipped = r.clone();
    flipped[20] ^= 0xFF;
    for (round, tail) in [r[..r.len() / 2].to_vec(), vec![0u8; 4096], flipped].into_iter().enumerate() {
        let good = std::fs::metadata(&log).unwrap().len();
        let f = std::fs::OpenOptions::new().write(true).open(&log).unwrap();
        f.write_all_at(&tail, good).unwrap();
        drop(f);
        let s = open(&p, BOOT_A);
        assert_eq!(std::fs::metadata(&log).unwrap().len(), good, "cut back to the last whole record");
        assert_eq!(value(&s, HiveKind::User, "K", "a"), Some((1, vec![1])));
        assert_eq!(value(&s, HiveKind::User, "K", "b"), Some((1, vec![2])));
        let name = format!("c{round}");
        set(&s, HiveKind::User, "K", &name, 1, &[3]);
        assert_eq!(value(&open(&p, BOOT_A), HiveKind::User, "K", &name), Some((1, vec![3])));
    }
    let _ = std::fs::remove_dir_all(p);
}

#[test]
fn records_lost_after_the_last_flush_are_dropped_from_the_first_bad_one() {
    let p = scratch("lost-after-flush");
    let s = open(&p, BOOT_A);
    for v in 0..3u8 {
        set(&s, HiveKind::User, "K", &format!("v{v}"), 1, &[v]);
    }
    s.hive(HiveKind::User).flush().unwrap();
    let durable = std::fs::metadata(log_path(&p, HiveKind::User)).unwrap().len();
    let log = log_path(&p, HiveKind::User);
    let flushed_header = std::fs::read(&log).unwrap()[..LOG_HEADER as usize].to_vec();
    set(&s, HiveKind::User, "K", "v3", 1, &[3]);
    set(&s, HiveKind::User, "K", "v4", 1, &[4]);
    drop(s);
    // "Power loss" before the exit flush reached the disk: the header as it
    // was flushed, record 4's pages lost, record 5's written back.
    let f = std::fs::OpenOptions::new().write(true).open(&log).unwrap();
    f.write_all_at(&flushed_header, 0).unwrap();
    f.write_all_at(&[0u8; 30], durable + 10).unwrap();
    drop(f);
    let s = open(&p, BOOT_A);
    for v in 0..3u8 {
        assert_eq!(value(&s, HiveKind::User, "K", &format!("v{v}")), Some((1, vec![v])));
    }
    assert_eq!(value(&s, HiveKind::User, "K", "v3"), None);
    assert_eq!(value(&s, HiveKind::User, "K", "v4"), None, "nothing after the first bad record");
    assert_eq!(std::fs::metadata(&log).unwrap().len(), durable);
    let _ = std::fs::remove_dir_all(p);
}

fn hashes(p: &Path) -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<(String, Vec<u8>)> = std::fs::read_dir(Store::dir(p))
        .unwrap()
        .map(|e| e.unwrap())
        .filter(|e| e.file_name() != "shared")
        .map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap()))
        .collect();
    v.sort();
    v
}

#[test]
fn corruption_is_refused_and_the_files_are_left_alone() {
    let p = scratch("corrupt");
    let s = open(&p, BOOT_A);
    set(&s, HiveKind::User, "K", "a", 1, &[1]);
    set(&s, HiveKind::User, "K", "b", 1, &[2]);
    s.hive(HiveKind::User).flush().unwrap();
    drop(s);
    let log = log_path(&p, HiveKind::User);
    let hive = hive_path(&p, HiveKind::User);
    let pristine_log = std::fs::read(&log).unwrap();
    let pristine_hive = std::fs::read(&hive).unwrap();
    type Damage<'a> = (&'a str, Box<dyn Fn()>);
    let damage: Vec<Damage<'_>> = vec![
        ("a bad record before the durable length", {
            let log = log.clone();
            Box::new(move || {
                let f = std::fs::OpenOptions::new().write(true).open(&log).unwrap();
                f.write_all_at(&[0xEE], LOG_HEADER + 50).unwrap();
            })
        }),
        ("a bad checkpoint", {
            let hive = hive.clone();
            Box::new(move || {
                let f = std::fs::OpenOptions::new().write(true).open(&hive).unwrap();
                f.write_all_at(&[0xEE], 40).unwrap();
            })
        }),
        ("a missing journal", {
            let log = log.clone();
            Box::new(move || std::fs::remove_file(&log).unwrap())
        }),
        ("another hive's journal", {
            let (log, other) = (log.clone(), log_path(&p, HiveKind::Classes));
            Box::new(move || std::fs::copy(&other, &log).map(|_| ()).unwrap())
        }),
        ("a journal shorter than its durable length", {
            let log = log.clone();
            Box::new(move || {
                let f = std::fs::OpenOptions::new().write(true).open(&log).unwrap();
                let len = f.metadata().unwrap().len();
                f.set_len(len - 1).unwrap();
            })
        }),
    ];
    for (what, hurt) in damage {
        std::fs::write(&log, &pristine_log).unwrap();
        std::fs::write(&hive, &pristine_hive).unwrap();
        hurt();
        let before = hashes(&p);
        match Store::open_at_boot(&p, "tester", BOOT_A) {
            Err(Error::Corrupt(_)) => {}
            other => panic!("{what}: {other:?}"),
        }
        assert_eq!(hashes(&p), before, "{what}: nothing rewritten, nothing replaced");
    }
    std::fs::write(&log, &pristine_log).unwrap();
    std::fs::write(&hive, &pristine_hive).unwrap();
    let s = open(&p, BOOT_A);
    assert_eq!(value(&s, HiveKind::User, "K", "b"), Some((1, vec![2])));
    let _ = std::fs::remove_dir_all(p);
}

#[test]
fn a_hive_found_corrupt_while_open_stays_refused() {
    let p = scratch("corrupt-live");
    let s = open(&p, BOOT_A);
    let other = open(&p, BOOT_A);
    set(&s, HiveKind::Machine, "K", "a", 1, &[1]);
    s.hive(HiveKind::Machine).flush().unwrap();
    let f = std::fs::OpenOptions::new().write(true).open(log_path(&p, HiveKind::Machine)).unwrap();
    f.write_all_at(&[0xEE], LOG_HEADER + 50).unwrap();
    set(&s, HiveKind::Machine, "K", "b", 1, &[2]);
    // `other` has not read record 1 yet: it meets the damage.
    assert!(matches!(other.hive(HiveKind::Machine).read(|_| ()), Err(Error::Corrupt(_))));
    assert!(matches!(other.hive(HiveKind::Machine).write(|_| Ok(())), Err(Error::Corrupt(_))));
    assert!(matches!(other.hive(HiveKind::Machine).flush(), Err(Error::Corrupt(_))));
    assert!(other.hive(HiveKind::User).read(|_| ()).is_ok(), "the other hives go on");
    let _ = std::fs::remove_dir_all(p);
}

#[test]
fn an_interrupted_checkpoint_and_leftovers_are_repaired() {
    let p = scratch("interrupted");
    let s = open(&p, BOOT_A);
    set(&s, HiveKind::User, "K", "a", 1, &[1]);
    let old_log = std::fs::read(log_path(&p, HiveKind::User)).unwrap();
    s.hive(HiveKind::User).write_checkpoint().unwrap();
    drop(s);
    // As if the checkpoint stopped after its first rename: the new
    // checkpoint with the old journal, and stray temporary files.
    std::fs::write(log_path(&p, HiveKind::User), &old_log).unwrap();
    let dir = Store::dir(&p);
    std::fs::write(dir.join("user.hive.tmp"), b"half").unwrap();
    std::fs::write(dir.join("user.log.tmp"), b"half").unwrap();
    let s = open(&p, BOOT_A);
    assert_eq!(value(&s, HiveKind::User, "K", "a"), Some((1, vec![1])));
    assert!(!dir.join("user.hive.tmp").exists() && !dir.join("user.log.tmp").exists());
    let hdr = LogHeader::decode(&std::fs::read(log_path(&p, HiveKind::User)).unwrap()).unwrap();
    assert_eq!(hdr.base_seq, 1, "the old journal was replaced by one after the checkpoint");
    set(&s, HiveKind::User, "K", "b", 1, &[2]);
    let again = open(&p, BOOT_A);
    assert_eq!(value(&again, HiveKind::User, "K", "a"), Some((1, vec![1])));
    assert_eq!(value(&again, HiveKind::User, "K", "b"), Some((1, vec![2])));
    let _ = std::fs::remove_dir_all(p);
}

#[test]
fn the_system_uuid_is_random_version_4_and_kept_with_the_store() {
    let p = scratch("system-uuid");
    let s = open(&p, BOOT_A);
    let u = s.system_uuid();
    assert_eq!(u[6] >> 4, 4, "version 4");
    assert_eq!(u[8] >> 6, 0b10, "the RFC 4122 variant");
    assert_ne!(u, [0; 16]);
    drop(s);
    assert_eq!(open(&p, BOOT_A).system_uuid(), u, "persisted");
    // An older prefix without one gets one, once.
    std::fs::remove_file(Store::dir(&p).join("system.uuid")).unwrap();
    let v = open(&p, BOOT_A).system_uuid();
    assert_ne!(v, u);
    assert_eq!(open(&p, BOOT_A).system_uuid(), v);
    let other = scratch("system-uuid-other");
    assert_ne!(open(&other, BOOT_A).system_uuid(), v, "each prefix its own");
    // A store created again is a new machine.
    std::fs::remove_file(hive_path(&p, HiveKind::Machine)).unwrap();
    assert_ne!(open(&p, BOOT_A).system_uuid(), v);
    let _ = std::fs::remove_dir_all(p);
    let _ = std::fs::remove_dir_all(other);
}

#[test]
fn a_store_whose_creation_never_finished_is_created_again() {
    let p = scratch("half-created");
    let s = open(&p, BOOT_A);
    let first = s.sid().to_string();
    drop(s);
    std::fs::remove_file(hive_path(&p, HiveKind::Machine)).unwrap();
    let s = open(&p, BOOT_A);
    assert_ne!(s.sid(), first, "started over");
    assert!(value(&s, HiveKind::Machine, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuild").is_some());
    drop(s);
    // Any other missing file is corruption.
    std::fs::remove_file(hive_path(&p, HiveKind::User)).unwrap();
    assert!(matches!(Store::open_at_boot(&p, "tester", BOOT_A), Err(Error::Corrupt(_))));
    let _ = std::fs::remove_dir_all(p);
}

#[test]
fn a_checkpoint_by_one_store_is_followed_by_the_other() {
    let p = scratch("checkout");
    let a = open(&p, BOOT_A);
    let b = open(&p, BOOT_A);
    set(&a, HiveKind::Machine, "K", "1", 1, &[1]);
    assert_eq!(value(&b, HiveKind::Machine, "K", "1"), Some((1, vec![1])));
    a.hive(HiveKind::Machine).write_checkpoint().unwrap();
    set(&a, HiveKind::Machine, "K", "2", 1, &[2]);
    // b still has the old journal open: it must notice the new files.
    assert_eq!(value(&b, HiveKind::Machine, "K", "2"), Some((1, vec![2])));
    set(&b, HiveKind::Machine, "K", "3", 1, &[3]);
    assert_eq!(value(&a, HiveKind::Machine, "K", "3"), Some((1, vec![3])));
    assert_eq!(value(&open(&p, BOOT_A), HiveKind::Machine, "K", "3"), Some((1, vec![3])));
    let _ = std::fs::remove_dir_all(p);
}

#[test]
fn changes_are_reported_and_waiters_wake() {
    let p = scratch("changes");
    let a = open(&p, BOOT_A);
    let b = open(&p, BOOT_A);
    let hb = b.hive(HiveKind::User);
    let seq = hb.sequence().unwrap();
    let seen = hb.change_counter();
    assert!(!hb.wait_change(seen, Duration::from_millis(10)));
    std::thread::scope(|sc| {
        let w = sc.spawn(|| hb.wait_change(seen, Duration::from_secs(10)));
        std::thread::sleep(Duration::from_millis(20));
        set(&a, HiveKind::User, "Watched", "v", 1, &[1]);
        assert!(w.join().unwrap());
    });
    let ch = hb.changes_since(seq).unwrap().unwrap();
    let id = lookup(&b, HiveKind::User, "Watched").unwrap();
    assert!(ch.contains(&crate::Change { key: ROOT, kind: ChangeKind::Name }));
    assert!(ch.contains(&crate::Change { key: id, kind: ChangeKind::LastSet }));
    assert_eq!(hb.changes_since(hb.sequence().unwrap()).unwrap().unwrap(), vec![]);
    let _ = std::fs::remove_dir_all(p);
}

#[test]
fn a_flush_records_the_durable_length() {
    let p = scratch("flush");
    let s = open(&p, BOOT_A);
    set(&s, HiveKind::Classes, ".txt", "", 1, &seed::sz("txtfile"));
    let log = log_path(&p, HiveKind::Classes);
    let hdr = |l: &Path| LogHeader::decode(&std::fs::read(l).unwrap()).unwrap();
    assert_eq!(hdr(&log).durable_len, LOG_HEADER);
    s.hive(HiveKind::Classes).flush().unwrap();
    assert_eq!(hdr(&log).durable_len, std::fs::metadata(&log).unwrap().len());
    set(&s, HiveKind::Classes, ".txt", "x", 1, &[]);
    let before = hdr(&log).durable_len;
    drop(s); // a store that wrote flushes when it goes
    assert!(hdr(&log).durable_len > before);
    assert_eq!(hdr(&log).durable_len, std::fs::metadata(&log).unwrap().len());
    let _ = std::fs::remove_dir_all(p);
}

#[test]
fn a_new_boot_resets_the_shared_sequences() {
    let p = scratch("shared-boot");
    let a = open(&p, BOOT_A);
    set(&a, HiveKind::User, "K", "a", 1, &[1]);
    drop(a);
    let map = std::fs::read(Store::dir(&p).join("shared")).unwrap();
    let slot = |m: &[u8], k: HiveKind| u64::from_le_bytes(m[64 + 64 * k as usize..][..8].try_into().unwrap());
    assert_eq!(slot(&map, HiveKind::User), 1);
    // The page says boot A; a store at boot B resets it, then catches up.
    let b = open(&p, BOOT_B);
    let map = std::fs::read(Store::dir(&p).join("shared")).unwrap();
    assert_eq!(slot(&map, HiveKind::User), 1, "raised again by the load");
    assert_eq!(&map[16..32], &BOOT_B);
    assert_eq!(value(&b, HiveKind::User, "K", "a"), Some((1, vec![1])));
    let _ = std::fs::remove_dir_all(p);
}

// ------------------------------------------------------- D305 and D306

#[test]
fn volatile_subkeys_enumerate_after_the_persistent_ones() {
    let p = scratch("volatile-order");
    let s = open(&p, BOOT_A);
    let t = s
        .hive(HiveKind::User)
        .write(|t| {
            let (k, _) = t.create_key(ROOT, &u("order"), None, 0)?;
            for (n, f) in
                [("b", flags::VOLATILE), ("a", 0), ("c", 0), ("a2", flags::VOLATILE), ("B1", 0), ("0", flags::VOLATILE)]
            {
                t.create_key(k, &u(n), None, f)?;
            }
            Ok(k)
        })
        .unwrap();
    let names = |s: &Store| {
        s.hive(HiveKind::User)
            .read(|tr| {
                tr.key(t)
                    .unwrap()
                    .subkeys()
                    .map(|id| String::from_utf16_lossy(tr.key(id).unwrap().name()))
                    .collect::<Vec<_>>()
            })
            .unwrap()
    };
    // As native run r4 printed it (`order-mixed-volatile`).
    assert_eq!(names(&s), ["a", "B1", "c", "0", "a2", "b"]);
    s.hive(HiveKind::User).write_checkpoint().unwrap();
    assert_eq!(names(&open(&p, BOOT_A)), ["a", "B1", "c", "0", "a2", "b"]);
    assert!(s.hive(HiveKind::User).read(|tr| tr.key(t).unwrap().child(&u("A2")).is_some()).unwrap());
    let _ = std::fs::remove_dir_all(p);
}

#[test]
fn an_identical_set_is_no_change_and_times_move_as_windows_moves_them() {
    let p = scratch("times");
    let s = open(&p, BOOT_A);
    let h = s.hive(HiveKind::User);
    let (k, c) = h
        .write(|t| {
            let (k, _) = t.create_key(ROOT, &u("k"), None, 0)?;
            let (c, _) = t.create_key(k, &u("child"), None, 0)?;
            t.set_value(c, &u("v"), REG_DWORD, &[1, 0, 0, 0])?;
            t.set_last_write(k, 100)?;
            t.set_last_write(c, 200)?;
            Ok((k, c))
        })
        .unwrap();
    let seq = h.sequence().unwrap();
    let len = || std::fs::metadata(log_path(&p, HiveKind::User)).unwrap().len();
    let before = len();
    h.write(|t| t.set_value(c, &u("V"), REG_DWORD, &[1, 0, 0, 0])).unwrap();
    assert_eq!((h.sequence().unwrap(), len()), (seq, before), "no record for an identical set");
    assert_eq!(h.changes_since(seq).unwrap().unwrap(), vec![]);
    assert_eq!(h.read(|t| t.key(c).unwrap().last_write()).unwrap(), 200);
    // Another type with the same bytes is a change.
    h.write(|t| t.set_value(c, &u("v"), REG_BINARY, &[1, 0, 0, 0])).unwrap();
    assert_ne!(h.read(|t| t.key(c).unwrap().last_write()).unwrap(), 200);
    // A rename moves the parent's time, not the key's own.
    h.write(|t| {
        t.set_last_write(k, 100)?;
        t.set_last_write(c, 200)
    })
    .unwrap();
    let seq = h.sequence().unwrap();
    h.write(|t| t.rename_key(c, &u("renamed"))).unwrap();
    let (kt, ct) = h.read(|t| (t.key(k).unwrap().last_write(), t.key(c).unwrap().last_write())).unwrap();
    assert!(kt != 100 && ct == 200, "{kt} {ct}");
    let ch = h.changes_since(seq).unwrap().unwrap();
    assert_eq!(
        ch,
        vec![crate::Change { key: c, kind: ChangeKind::Renamed }, crate::Change { key: k, kind: ChangeKind::Name }]
    );
    // Another spelling of its own name collides (r3: STATUS_CANNOT_DELETE).
    assert_eq!(h.write(|t| t.rename_key(c, &u("RENAMED"))), Err(Error::Exists));
    // User flags move the time and notify nothing; control flags neither.
    let seq = h.sequence().unwrap();
    h.write(|t| t.set_last_write(c, 300)).unwrap();
    h.write(|t| t.set_user_flags(c, 3)).unwrap();
    let after_user = h.read(|t| t.key(c).unwrap().last_write()).unwrap();
    assert_ne!(after_user, 300);
    h.write(|t| t.set_control_flags(c, 5)).unwrap();
    assert_eq!(
        h.read(|t| (t.key(c).unwrap().last_write(), t.key(c).unwrap().control_flags())).unwrap(),
        (after_user, 5)
    );
    assert_eq!(h.changes_since(seq).unwrap().unwrap(), vec![]);
    let _ = std::fs::remove_dir_all(p);
}

#[test]
fn high_water_marks_never_drop_and_survive_a_checkpoint() {
    let p = scratch("marks");
    let s = open(&p, BOOT_A);
    let h = s.hive(HiveKind::User);
    let k = h
        .write(|t| {
            let (k, _) = t.create_key(ROOT, &u("m"), None, 0)?;
            t.create_key(k, &u("LongerSubkeyName12345"), Some(&u("cls")), 0)?;
            t.set_value(k, &[b'L' as u16; 40], REG_DWORD, &[0; 4])?;
            t.set_value(k, &u("data"), REG_BINARY, &[0; 99])?;
            Ok(k)
        })
        .unwrap();
    h.write(|t| {
        let sub = t.tree().key(k).unwrap().child(&u("LongerSubkeyName12345")).unwrap();
        t.delete_key(sub)?;
        t.delete_value(k, &[b'L' as u16; 40])?;
        t.delete_value(k, &u("data"))
    })
    .unwrap();
    let want = crate::Marks { subkey_name: 21, subkey_class: 3, value_name: 40, value_data: 99 };
    assert_eq!(h.read(|t| t.key(k).unwrap().marks()).unwrap(), want);
    h.write_checkpoint().unwrap();
    assert_eq!(open(&p, BOOT_A).hive(HiveKind::User).read(|t| t.key(k).unwrap().marks()).unwrap(), want);
    let _ = std::fs::remove_dir_all(p);
}

#[test]
fn a_version_1_checkpoint_is_read_and_its_marks_computed() {
    // A version-1 checkpoint of one key with one value, from the format of
    // Task 18 (no control flags, no marks), as docs/registry.md had it.
    fn s16(o: &mut Vec<u8>, s: &[u16]) {
        o.extend((s.len() as u16).to_le_bytes());
        s.iter().for_each(|c| o.extend(c.to_le_bytes()));
    }
    let mut o = Vec::new();
    o.extend(b"MWREGHIV");
    o.extend(1u32.to_le_bytes());
    o.extend((HiveKind::User as u32).to_le_bytes());
    o.extend([7u8; 16]);
    o.extend(0u64.to_le_bytes()); // seq
    o.extend(3u64.to_le_bytes()); // next id
    o.extend(BOOT_A);
    o.extend(1u32.to_le_bytes()); // seed level
    o.extend(2u32.to_le_bytes()); // keys
    s16(&mut o, &u(r"\REGISTRY\USER\S-1-5-21-1-2-3-1001"));
    for (id, parent, name, values) in
        [(1u64, 0u64, u(""), vec![]), (2, 1, u("k"), vec![(u("value"), 3u32, vec![9u8; 5])])]
    {
        o.extend(id.to_le_bytes());
        o.extend(parent.to_le_bytes());
        o.extend(0u32.to_le_bytes()); // flags
        o.extend([0u8; 16]);
        o.extend(42u64.to_le_bytes());
        o.extend(0u32.to_le_bytes()); // user flags
        s16(&mut o, &name);
        o.push(0); // no class
        o.push(0); // no security
        o.extend((values.len() as u32).to_le_bytes());
        for (n, ty, d) in values {
            s16(&mut o, &n);
            o.extend(ty.to_le_bytes());
            o.extend((d.len() as u32).to_le_bytes());
            o.extend(d);
        }
    }
    let crc = crate::crc::crc32c(&o);
    o.extend(crc.to_le_bytes());
    let (ck, tree) = format::decode_checkpoint(&o).unwrap();
    assert_eq!(ck.seq, 0);
    assert_eq!(tree.root().marks(), crate::Marks { subkey_name: 1, ..Default::default() });
    let k = tree.root().child(&u("k")).unwrap();
    assert_eq!(tree.key(k).unwrap().marks(), crate::Marks { value_name: 5, value_data: 5, ..Default::default() });
    assert_eq!(tree.key(k).unwrap().last_write(), 42);
    // And it is written back as version 2.
    let again = format::encode_checkpoint(&ck, &tree);
    assert_eq!(u32::from_le_bytes(again[8..12].try_into().unwrap()), 2);
    assert_eq!(format::decode_checkpoint(&again).unwrap().1, tree);
}

#[test]
fn a_store_change_counter_moves_with_every_hive() {
    let p = scratch("store-counter");
    let a = open(&p, BOOT_A);
    let b = open(&p, BOOT_A);
    for k in HiveKind::ALL {
        let seen = b.change_counter();
        set(&a, k, "K", "v", 1, &[k as u8]);
        assert!(b.wait_change(seen, Duration::from_secs(5)), "{k:?}");
    }
    let seen = b.change_counter();
    assert!(!b.wait_change(seen, Duration::from_millis(20)));
    let _ = std::fs::remove_dir_all(p);
}

/// D631 item 2, D635 item 2: the CNG configuration seed is the generator's
/// output from native run r1 of `m9_bcrypt_config_probe`, unchanged.
#[test]
fn the_cng_configuration_seed_regenerates_from_run_r1() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let out = std::process::Command::new("awk")
        .current_dir(root)
        .args(["-f", "docs/m9-cng-config-seed.awk"])
        .arg(
            "docs/m9-evidence/task39-bcrypt-config-r1-windows/m9_bcrypt_config_probe/m9_bcrypt_config_probe-stdout.txt",
        )
        .output()
        .expect("awk runs");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(
        out.stdout == seed::CNG_CONFIGURATION.as_bytes(),
        "docs/m9-cng-config-seed.tsv differs from the generator's output"
    );
}

/// A value: name, type, data.
type SeedValue = (String, u32, Vec<u8>);

/// D639 item 2: the seed is r1's two trees whole but for the Azure
/// Integrated HSM key storage provider, a registration of the runner's
/// virtual-machine image (D607): its key with its subkey and values, and
/// its name in `Default`'s KEY_STORAGE provider list. Exactly those records
/// differ from the generator's output with `-v keep_azure=1`.
#[test]
fn the_cng_seed_leaves_out_only_the_azure_hsm_registration() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let out = std::process::Command::new("awk")
        .current_dir(root)
        .args(["-v", "keep_azure=1", "-f", "docs/m9-cng-config-seed.awk"])
        .arg(
            "docs/m9-evidence/task39-bcrypt-config-r1-windows/m9_bcrypt_config_probe/m9_bcrypt_config_probe-stdout.txt",
        )
        .output()
        .expect("awk runs");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let full = String::from_utf8(out.stdout).unwrap();
    let seed: std::collections::BTreeSet<&str> = seed::CNG_CONFIGURATION.lines().skip(1).collect();
    let whole: std::collections::BTreeSet<&str> = full.lines().skip(1).collect();
    let azure = r"Providers\Microsoft Azure Integrated HSM Key Storage Provider";
    let only_whole: Vec<&str> = whole.difference(&seed).copied().collect();
    let only_seed: Vec<&str> = seed.difference(&whole).copied().collect();
    let list = r"Local\Default\00010001\KEY_STORAGE	Providers";
    assert_eq!(only_whole.iter().filter(|l| l.contains(azure)).count(), 6, "3 keys and 3 values: {only_whole:?}");
    assert_eq!(only_whole.iter().filter(|l| l.contains(list)).count(), 1);
    assert_eq!(only_whole.len(), 7);
    assert_eq!(only_seed.len(), 1);
    let names = |l: &str| -> Vec<String> {
        let hex = l.rsplit('\t').next().unwrap();
        let b: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
        let u: Vec<u16> = b.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16(&u).unwrap().split('\0').filter(|s| !s.is_empty()).map(String::from).collect()
    };
    let before = names(only_whole.iter().find(|l| l.contains(list)).unwrap());
    let after = names(only_seed[0]);
    assert_eq!(
        before,
        ["Microsoft Software Key Storage Provider", "Microsoft Azure Integrated HSM Key Storage Provider"]
    );
    assert_eq!(after, ["Microsoft Software Key Storage Provider"]);
}

/// The TSV's keys and values, as (path, values).
fn cng_seed_records() -> Vec<(String, Vec<SeedValue>)> {
    let mut out: Vec<(String, Vec<SeedValue>)> = Vec::new();
    for l in seed::CNG_CONFIGURATION.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = l.split('\t').collect();
        match f[0] {
            "key" => out.push((f[1].to_string(), Vec::new())),
            _ => {
                let data =
                    (0..f[4].len()).step_by(2).map(|i| u8::from_str_radix(&f[4][i..i + 2], 16).unwrap()).collect();
                out.last_mut().unwrap().1.push((f[2].to_string(), f[3].parse().unwrap(), data));
            }
        }
    }
    out
}

/// Level 10 (M9 Task 39, D631 item 2): a new store holds every key and
/// value of the seed, values in the run's order, below the control set
/// `CurrentControlSet` links to; nothing else is below `Configuration` and
/// `Providers`.
#[test]
fn a_new_store_holds_the_cng_configuration_of_run_r1() {
    let p = scratch("cng-seed");
    let s = open(&p, BOOT_A);
    let records = cng_seed_records();
    assert_eq!(
        records.len(),
        193,
        "148 configuration and 45 provider keys (r1 registry-cfg-key, registry-prov-key, less the Azure HSM provider's 3, D639 item 2)"
    );
    assert_eq!(records.iter().map(|r| r.1.len()).sum::<usize>(), 360, "271 and 89 values");
    for (path, values) in &records {
        let id = lookup(&s, HiveKind::Machine, path).unwrap_or_else(|| panic!("{path}"));
        let got: Vec<SeedValue> = s
            .hive(HiveKind::Machine)
            .read(|t| {
                t.key(id)
                    .unwrap()
                    .values()
                    .iter()
                    .map(|v| (String::from_utf16_lossy(&v.name), v.ty, v.data.clone()))
                    .collect()
            })
            .unwrap();
        assert_eq!(&got, values, "{path}");
    }
    let count = |path: &str| -> usize {
        let id = lookup(&s, HiveKind::Machine, path).unwrap();
        s.hive(HiveKind::Machine)
            .read(|t| {
                let mut n = 0;
                let mut stack = vec![id];
                while let Some(k) = stack.pop() {
                    n += 1;
                    stack.extend(t.key(k).unwrap().subkeys());
                }
                n
            })
            .unwrap()
    };
    assert_eq!(count(r"SYSTEM\ControlSet001\Control\Cryptography\Configuration"), 148);
    assert_eq!(count(r"SYSTEM\ControlSet001\Control\Cryptography\Providers"), 45);
    assert_eq!(
        value(&s, HiveKind::Machine, r"SYSTEM\ControlSet001\Control\Cryptography\Configuration\Local\Default", "Flags"),
        Some((REG_DWORD, seed::dword(0)))
    );
    drop(s);
    let _ = std::fs::remove_dir_all(p);
}

/// Level 10: a store seeded at level 9 gains the configuration when it is
/// next opened; a value a program set (a context's flags) is kept.
#[test]
fn a_level_9_store_gains_the_cng_configuration_and_keeps_a_programs_value() {
    let ctx = seed::Context { sid: "S-1-5-21-1-2-3-1001", user: "u" };
    let default = r"SYSTEM\ControlSet001\Control\Cryptography\Configuration\Local\Default";
    let comps: Vec<Vec<u16>> = default.split('\\').map(u).collect();
    let mut t = Tree::new(1);
    {
        let mut txn = crate::Txn::new(&mut t, 1, BOOT_A);
        let mut id = ROOT;
        for c in &comps {
            id = txn.create_key(id, c, None, 0).unwrap().0;
        }
        txn.set_value(id, &u("Flags"), REG_DWORD, &seed::dword(1)).unwrap();
        txn.set_seed_level(9).unwrap();
        seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
    }
    assert_eq!(t.seed_level(), seed::LEVEL);
    let refs: Vec<&[u16]> = comps.iter().map(Vec::as_slice).collect();
    let k = t.key(t.lookup(ROOT, &refs).unwrap()).unwrap();
    assert_eq!(k.value(&u("Flags")).map(|v| v.data.clone()), Some(seed::dword(1)));
    assert_eq!(k.subkey_count(), 11, "r1 registry-cfg-key Local/Default subkeys=11");
}

#[test]
fn an_older_store_gains_the_file_dialog_classes() {
    let mut t = Tree::new(1);
    let ctx = seed::Context { sid: "S-1-5-21-1-2-3-1001", user: "u" };
    let find = |t: &Tree, p: &str| {
        let comps: Vec<Vec<u16>> = p.split('\\').map(u).collect();
        let refs: Vec<&[u16]> = comps.iter().map(Vec::as_slice).collect();
        t.lookup(ROOT, &refs)
    };
    {
        let mut txn = crate::Txn::new(&mut t, 1, BOOT_A);
        txn.set_seed_level(11).unwrap();
        seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
    }
    assert_eq!(t.seed_level(), seed::LEVEL);
    for (class, server, name) in seed::FILE_DIALOG_CLASSES {
        let c = t.key(find(&t, class).unwrap()).unwrap();
        assert_eq!(c.value(&u("")).map(|v| (v.ty, v.data.clone())), Some((REG_SZ, seed::sz(name))));
        let s = t.key(find(&t, server).unwrap()).unwrap();
        assert_eq!(
            s.value(&u("")).map(|v| (v.ty, v.data.clone())),
            Some((seed::REG_EXPAND_SZ, seed::sz(seed::COMDLG32_SERVER)))
        );
        assert_eq!(
            s.value(&u("ThreadingModel")).map(|v| (v.ty, v.data.clone())),
            Some((REG_SZ, seed::sz("Apartment")))
        );
    }
}

/// Level 14 (D781): a store seeded at level 13 has its lower-case KnownDLLs
/// data replaced by Windows' spelling; a value a program changed is kept.
#[test]
fn a_level_13_store_takes_windows_spelling_of_the_known_dlls() {
    let mut t = Tree::new(1);
    let ctx = seed::Context { sid: "S-1-5-21-1-2-3-1001", user: "u" };
    let find = |t: &Tree, p: &str| {
        let comps: Vec<Vec<u16>> = p.split('\\').map(u).collect();
        let refs: Vec<&[u16]> = comps.iter().map(Vec::as_slice).collect();
        t.lookup(ROOT, &refs)
    };
    {
        let mut txn = crate::Txn::new(&mut t, 1, BOOT_A);
        txn.set_seed_level(12).unwrap();
        seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
        // As level 13 left it: lower case; and one value a program set.
        let k = find(txn.tree(), seed::KNOWN_DLLS_KEY).unwrap();
        txn.set_value(k, &u("PSAPI"), REG_SZ, &seed::sz("psapi.dll")).unwrap();
        txn.set_value(k, &u("SHELL32"), REG_SZ, &seed::sz("mine.dll")).unwrap();
        txn.set_seed_level(13).unwrap();
        seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
    }
    let k = t.key(find(&t, seed::KNOWN_DLLS_KEY).unwrap()).unwrap();
    assert_eq!(k.value(&u("PSAPI")).unwrap().data, seed::sz("PSAPI.DLL"));
    assert_eq!(k.value(&u("SHELL32")).unwrap().data, seed::sz("mine.dll"));
}

/// Level 15 (D855): a new store, and a store seeded at level 14, hold the
/// Visual C++ runtime's x64 key, in both views, with the redistributable's
/// six values in its tables' order, at the version the runtime DLLs report;
/// a value a program set there is kept. No x86 runtime key.
#[test]
fn stores_hold_the_vc_runtime_key_at_the_dlls_version() {
    let want = [
        ("Version", REG_SZ, seed::sz("v14.52.37025.00")),
        ("Installed", REG_DWORD, seed::dword(1)),
        ("Major", REG_DWORD, seed::dword(14)),
        ("Minor", REG_DWORD, seed::dword(52)),
        ("Bld", REG_DWORD, seed::dword(37025)),
        ("Rbld", REG_DWORD, seed::dword(0)),
    ];
    assert_eq!(nt_types::redist::VC_RUNTIME, [14, 52, 37025, 0]);
    assert_eq!(seed::vc_runtime_version_string([14, 40, 33816, 5]), "v14.40.33816.05");
    // A new store.
    let p = scratch("vc-runtime-seed");
    let s = open(&p, BOOT_A);
    let want_values: Vec<SeedValue> = want.iter().map(|(n, t, d)| (n.to_string(), *t, d.clone())).collect();
    for path in [seed::VC_RUNTIMES_X64, seed::VC_RUNTIMES_X64_WOW64] {
        let id = lookup(&s, HiveKind::Machine, path).unwrap();
        let got: Vec<SeedValue> = s
            .hive(HiveKind::Machine)
            .read(|t| {
                t.key(id)
                    .unwrap()
                    .values()
                    .iter()
                    .map(|v| (String::from_utf16_lossy(&v.name), v.ty, v.data.clone()))
                    .collect()
            })
            .unwrap();
        assert_eq!(got, want_values, "{path}");
    }
    // The bootstrap opens it as `...\Runtimes\x64` (names are case-blind).
    assert!(lookup(&s, HiveKind::Machine, r"SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64").is_some());
    assert!(lookup(&s, HiveKind::Machine, r"SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\X86").is_none());
    drop(s);
    let _ = std::fs::remove_dir_all(p);
    // A level 14 store, with a value a program set.
    let mut t = Tree::new(1);
    let ctx = seed::Context { sid: "S-1-5-21-1-2-3-1001", user: "u" };
    let comps: Vec<Vec<u16>> = seed::VC_RUNTIMES_X64.split('\\').map(u).collect();
    {
        let mut txn = crate::Txn::new(&mut t, 1, BOOT_A);
        let mut id = ROOT;
        for c in &comps {
            id = txn.create_key(id, c, None, 0).unwrap().0;
        }
        txn.set_value(id, &u("Rbld"), REG_DWORD, &seed::dword(9)).unwrap();
        txn.set_seed_level(14).unwrap();
        seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
    }
    assert_eq!(t.seed_level(), seed::LEVEL);
    let refs: Vec<&[u16]> = comps.iter().map(Vec::as_slice).collect();
    let k = t.key(t.lookup(ROOT, &refs).unwrap()).unwrap();
    assert_eq!(k.value(&u("Rbld")).unwrap().data, seed::dword(9), "the program's value");
    assert_eq!(k.value(&u("Bld")).unwrap().data, seed::dword(37025));
    assert_eq!(k.value(&u("Installed")).unwrap().data, seed::dword(1));
}

/// Level 16 (D929): the system environment's `PROCESSOR_ARCHITECTURE`, in a
/// new store and added to an older one without replacing a program's value.
#[test]
fn stores_hold_the_system_processor_architecture() {
    let p = scratch("environment-seed");
    let s = open(&p, BOOT_A);
    let id = lookup(&s, HiveKind::Machine, seed::SESSION_ENVIRONMENT).unwrap();
    let value = s
        .hive(HiveKind::Machine)
        .read(|t| t.key(id).unwrap().value(&u("PROCESSOR_ARCHITECTURE")).map(|v| (v.ty, v.data.clone())))
        .unwrap();
    assert_eq!(value, Some((REG_SZ, seed::sz("AMD64"))));
    drop(s);
    let _ = std::fs::remove_dir_all(p);
    // A level 15 store whose key a program filled.
    let mut t = Tree::new(1);
    let ctx = seed::Context { sid: "S-1-5-21-1-2-3-1001", user: "u" };
    let comps: Vec<Vec<u16>> = seed::SESSION_ENVIRONMENT.split('\\').map(u).collect();
    {
        let mut txn = crate::Txn::new(&mut t, 1, BOOT_A);
        let mut id = ROOT;
        for c in &comps {
            id = txn.create_key(id, c, None, 0).unwrap().0;
        }
        txn.set_value(id, &u("PROCESSOR_ARCHITECTURE"), REG_SZ, &seed::sz("ARM64")).unwrap();
        txn.set_seed_level(15).unwrap();
        seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
    }
    assert_eq!(t.seed_level(), seed::LEVEL);
    let refs: Vec<&[u16]> = comps.iter().map(Vec::as_slice).collect();
    let k = t.key(t.lookup(ROOT, &refs).unwrap()).unwrap();
    assert_eq!(k.value(&u("PROCESSOR_ARCHITECTURE")).unwrap().data, seed::sz("ARM64"), "the program's value");
}

/// Level 17 (D958): each store has its own `MachineGuid`, a lower-case
/// version 4 GUID without braces; a second store's differs, reopening
/// keeps it, and a value a program set stays.
#[test]
fn stores_hold_a_machine_guid_of_their_own() {
    let guid = |s: &Store| {
        let id = lookup(s, HiveKind::Machine, seed::CRYPTOGRAPHY).unwrap();
        s.hive(HiveKind::Machine)
            .read(|t| t.key(id).unwrap().value(&u("MachineGuid")).map(|v| (v.ty, v.data.clone())))
            .unwrap()
            .unwrap()
    };
    let p = scratch("machine-guid-a");
    let q = scratch("machine-guid-b");
    let (a, b) = (open(&p, BOOT_A), open(&q, BOOT_A));
    let (ga, gb) = (guid(&a), guid(&b));
    assert_eq!(ga.0, REG_SZ);
    assert_ne!(ga.1, gb.1, "each store is a machine of its own");
    let text: String = String::from_utf16(
        &ga.1.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect::<Vec<_>>(),
    )
    .unwrap();
    assert_eq!(text.len(), 36, "{text}");
    for (i, c) in text.chars().enumerate() {
        if matches!(i, 8 | 13 | 18 | 23) {
            assert_eq!(c, '-', "{text}");
        } else {
            assert!(c.is_ascii_digit() || ('a'..='f').contains(&c), "{text}");
        }
    }
    assert_eq!(text.as_bytes()[14], b'4', "version 4: {text}");
    assert!(matches!(text.as_bytes()[19], b'8' | b'9' | b'a' | b'b'), "RFC 4122 variant: {text}");
    drop(a);
    let a = open(&p, BOOT_A);
    assert_eq!(guid(&a), ga, "reopening keeps it");
    drop((a, b));
    let _ = std::fs::remove_dir_all(p);
    let _ = std::fs::remove_dir_all(q);
    // A level 16 store whose value a program set.
    let mut t = Tree::new(1);
    let ctx = seed::Context { sid: "S-1-5-21-1-2-3-1001", user: "u" };
    let comps: Vec<Vec<u16>> = seed::CRYPTOGRAPHY.split('\\').map(u).collect();
    {
        let mut txn = crate::Txn::new(&mut t, 1, BOOT_A);
        let mut id = ROOT;
        for c in &comps {
            id = txn.create_key(id, c, None, 0).unwrap().0;
        }
        txn.set_value(id, &u("MachineGuid"), REG_SZ, &seed::sz("set-by-a-program")).unwrap();
        txn.set_seed_level(16).unwrap();
        seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
    }
    let refs: Vec<&[u16]> = comps.iter().map(Vec::as_slice).collect();
    let k = t.key(t.lookup(ROOT, &refs).unwrap()).unwrap();
    assert_eq!(k.value(&u("MachineGuid")).unwrap().data, seed::sz("set-by-a-program"));
}

/// D1061: a store's identity without opening it: kept by a checkpoint,
/// new with a new store.
#[test]
fn the_machine_hive_id_tells_a_store_from_the_next() {
    let dir = scratch("machine-id");
    assert_eq!(Store::machine_hive_id(&dir), None, "no store");
    let store = Store::open(&dir, "u").unwrap();
    let id = Store::machine_hive_id(&dir).expect("a store");
    store.hive(HiveKind::Machine).write_checkpoint().unwrap();
    assert_eq!(Store::machine_hive_id(&dir), Some(id));
    drop(store);
    let hive = Store::dir(&dir).join("machine.hive");
    let good = std::fs::read(&hive).unwrap();
    for bad in [&good[..31], &b"junk junk junk junk junk junk junk junk"[..]] {
        std::fs::write(&hive, bad).unwrap();
        assert_eq!(Store::machine_hive_id(&dir), None);
    }
    std::fs::copy(Store::dir(&dir).join("user.hive"), &hive).unwrap();
    assert_eq!(Store::machine_hive_id(&dir), None, "another hive's file");
    std::fs::remove_file(&hive).unwrap();
    drop(Store::open(&dir, "u").unwrap());
    assert!(Store::machine_hive_id(&dir).is_some_and(|new| new != id));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_level_17_store_gains_the_32_bit_views_current_version_keys() {
    let ctx = seed::Context { sid: "S-1-5-21-1-2-3-1001", user: "u" };
    let value = |t: &Tree, p: &str, n: &str| {
        let comps: Vec<Vec<u16>> = p.split('\\').map(u).collect();
        let refs: Vec<&[u16]> = comps.iter().map(Vec::as_slice).collect();
        let k = t.key(t.lookup(ROOT, &refs).unwrap()).unwrap();
        k.value(&u(n)).map(|v| (v.ty, v.data.clone()))
    };
    let store = |level: u32| {
        let mut m = Tree::new(1);
        {
            let mut txn = crate::Txn::new(&mut m, 1, BOOT_A);
            txn.set_seed_level(level).unwrap();
            seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
        }
        m
    };
    let m = store(17);
    let w = seed::WOW64_WINDOWS_CURRENT_VERSION;
    assert_eq!(value(&m, w, "ProgramFilesDir"), Some((REG_SZ, seed::sz(r"C:\Program Files (x86)"))));
    assert_eq!(value(&m, w, "ProgramW6432Dir"), Some((REG_SZ, seed::sz(r"C:\Program Files"))));
    assert_eq!(value(&m, w, "CommonFilesDir"), Some((REG_SZ, seed::sz(r"C:\Program Files (x86)\Common Files"))));
    // The version values match the 64-bit key's, the newest level's.
    let m = store(0);
    for n in ["CurrentBuild", "UBR", "ProductName", "CurrentMajorVersionNumber"] {
        let native = value(&m, seed::CURRENT_VERSION, n);
        assert!(native.is_some(), "{n}");
        assert_eq!(value(&m, seed::WOW64_CURRENT_VERSION, n), native, "{n}");
    }
    assert_eq!(value(&m, seed::WOW64_CURRENT_VERSION, "CurrentBuild"), Some((REG_SZ, seed::sz("26100"))));
}

/// Level 19 (D1139): the shell link's class in both views and the file
/// dialogs' in the 32-bit one, each view naming its own DLL.
#[test]
fn a_store_has_the_shell_link_class_in_both_views() {
    let mut t = Tree::new(1);
    let ctx = seed::Context { sid: "S-1-5-21-1-2-3-1001", user: "u" };
    let mut txn = crate::Txn::new(&mut t, 1, BOOT_A);
    txn.set_seed_level(18).unwrap();
    seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
    drop(txn);
    for (class, server, name, dll) in seed::SHELL_CLASSES {
        let default = |p: &str| {
            let comps: Vec<Vec<u16>> = p.split('\\').map(u).collect();
            let refs: Vec<&[u16]> = comps.iter().map(Vec::as_slice).collect();
            let k = t.key(t.lookup(ROOT, &refs)?)?;
            k.value(&u("")).map(|v| (v.ty, v.data.clone()))
        };
        assert_eq!(server, format!(r"{class}\InprocServer32"));
        assert_eq!(default(class), Some((REG_SZ, seed::sz(name))));
        assert_eq!(default(server), Some((seed::REG_EXPAND_SZ, seed::sz(dll))));
        assert_eq!(class.contains("Wow6432Node"), dll.contains("SysWOW64"));
    }
}

/// Level 20 (D1147): the audio device enumerator's class for 32-bit
/// programs, served by SysWOW64's mmdevapi.dll.
#[test]
fn a_store_has_the_device_enumerator_in_the_32_bit_view() {
    let mut t = Tree::new(1);
    let ctx = seed::Context { sid: "S-1-5-21-1-2-3-1001", user: "u" };
    let mut txn = crate::Txn::new(&mut t, 1, BOOT_A);
    txn.set_seed_level(19).unwrap();
    seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
    drop(txn);
    let value = |p: &str, name: &str| {
        let comps: Vec<Vec<u16>> = p.split('\\').map(u).collect();
        let refs: Vec<&[u16]> = comps.iter().map(Vec::as_slice).collect();
        let k = t.key(t.lookup(ROOT, &refs)?)?;
        k.value(&u(name)).map(|v| (v.ty, v.data.clone()))
    };
    let (class, server) = seed::WOW64_MMDEVICE_CLASS;
    assert_eq!(value(class, ""), Some((REG_SZ, seed::sz(seed::MMDEVICE_CLASS_NAME))));
    let dll = seed::sz(r"%SystemRoot%\SysWOW64\MMDevApi.dll");
    assert_eq!(value(server, ""), Some((seed::REG_EXPAND_SZ, dll)));
    assert_eq!(value(server, "ThreadingModel"), Some((REG_SZ, seed::sz("Both"))));
}

/// Level 21 (D1151): DirectInput's classes for 32-bit programs, those of the
/// 64-bit view with SysWOW64's servers.
#[test]
fn a_store_has_directinputs_classes_in_the_32_bit_view() {
    let mut t = Tree::new(1);
    let ctx = seed::Context { sid: "S-1-5-21-1-2-3-1001", user: "u" };
    let mut txn = crate::Txn::new(&mut t, 1, BOOT_A);
    txn.set_seed_level(20).unwrap();
    seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
    drop(txn);
    let value = |p: &str, name: &str| {
        let comps: Vec<Vec<u16>> = p.split('\\').map(u).collect();
        let refs: Vec<&[u16]> = comps.iter().map(Vec::as_slice).collect();
        let k = t.key(t.lookup(ROOT, &refs)?)?;
        k.value(&u(name)).map(|v| (v.ty, v.data.clone()))
    };
    for ((class, server), (class64, server64, name, dll)) in
        seed::WOW64_DIRECTINPUT_CLASSES.into_iter().zip(seed::DIRECTINPUT_CLASSES)
    {
        assert_eq!(class.replace(r"Wow6432Node\", ""), class64);
        assert_eq!(server.replace(r"Wow6432Node\", ""), server64);
        assert_eq!(value(class, ""), Some((REG_SZ, seed::sz(name))));
        assert_eq!(value(server, ""), Some((REG_SZ, seed::sz(&format!(r"C:\Windows\SysWOW64\{dll}")))));
        assert_eq!(value(server, "ThreadingModel"), Some((REG_SZ, seed::sz("Both"))));
    }
}

/// Level 22 (D1188): an older store gains DirectSound's classes in both views,
/// each served by its own width's DLL.
#[test]
fn an_older_store_gains_directsounds_the_games_explorers_and_the_media_engines_classes_in_both_views() {
    let mut t = Tree::new(1);
    let ctx = seed::Context { sid: "S-1-5-21-1-2-3-1001", user: "u" };
    let mut txn = crate::Txn::new(&mut t, 1, BOOT_A);
    txn.set_seed_level(21).unwrap();
    seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
    drop(txn);
    let value = |p: &str, name: &str| {
        let comps: Vec<Vec<u16>> = p.split('\\').map(u).collect();
        let refs: Vec<&[u16]> = comps.iter().map(Vec::as_slice).collect();
        let k = t.key(t.lookup(ROOT, &refs)?)?;
        k.value(&u(name)).map(|v| (v.ty, v.data.clone()))
    };
    let classes = seed::DIRECTSOUND_CLASSES.map(|c| (c, "dsound"));
    let games = seed::GAME_EXPLORER_CLASSES.map(|c| (c, "gameux"));
    let engines = seed::MEDIA_ENGINE_CLASSES.map(|c| (c, "mfmediaengine"));
    for ((class, server, name, dll), file) in classes.into_iter().chain(games).chain(engines) {
        let view = if class.contains("Wow6432Node") { "SysWOW64" } else { "System32" };
        assert_eq!(dll, format!(r"%SystemRoot%\{view}\{file}.dll"));
        assert_eq!(value(class, ""), Some((REG_SZ, seed::sz(name))));
        assert_eq!(value(server, ""), Some((seed::REG_EXPAND_SZ, seed::sz(dll))));
        assert_eq!(value(server, "ThreadingModel"), Some((REG_SZ, seed::sz("Both"))));
    }
}

/// Level 24 (D1626): an older store gains the .NET Framework versions Wine Mono
/// stands in for, in both views, and keeps what a program wrote.
#[test]
fn an_older_store_gains_the_dotnet_versions_in_both_views() {
    let mut t = Tree::new(1);
    let ctx = seed::Context { sid: "S-1-5-21-1-2-3-1001", user: "u" };
    let mut txn = crate::Txn::new(&mut t, 1, BOOT_A);
    txn.set_seed_level(23).unwrap();
    let mut id = ROOT;
    for c in seed::DOTNET[1].v35[0].split('\\') {
        id = txn.create_key(id, &u(c), None, 0).unwrap().0;
    }
    txn.set_value(id, &u("Version"), REG_SZ, &seed::sz("3.5.30729.01")).unwrap();
    seed::apply(&mut txn, HiveKind::Machine, &ctx).unwrap();
    drop(txn);
    let value = |p: &str, name: &str| {
        let comps: Vec<Vec<u16>> = p.split('\\').map(u).collect();
        let refs: Vec<&[u16]> = comps.iter().map(Vec::as_slice).collect();
        let k = t.key(t.lookup(ROOT, &refs)?)?;
        k.value(&u(name)).map(|v| (v.ty, v.data.clone()))
    };
    let text = |s: &str| Some((REG_SZ, seed::sz(s)));
    let number = |v: u32| Some((seed::REG_DWORD, seed::dword(v)));
    for (k, view, folder) in
        [(&seed::DOTNET[0], r"SOFTWARE\", "Framework64"), (&seed::DOTNET[1], r"SOFTWARE\Wow6432Node\", "Framework")]
    {
        let root = format!(r"C:\Windows\Microsoft.NET\{folder}\");
        assert_eq!(value(&format!(r"{view}Microsoft\.NETFramework"), "InstallRoot"), text(&root));
        let ndp = |tail: &str, name| value(&format!(r"{view}Microsoft\NET Framework Setup\NDP\{tail}"), name);
        assert_eq!((ndp("v2.0.50727", "Install"), ndp("v2.0.50727", "SP")), (number(1), number(2)));
        assert_eq!(ndp("v2.0.50727", "Version"), text("2.0.50727.4927"));
        assert_eq!(ndp(r"v3.0\Setup", "InstallSuccess"), number(1));
        assert_eq!(ndp("v3.5", "InstallPath"), text(&format!(r"{root}v3.5\")));
        assert_eq!((ndp(r"v4\Client", "Install"), ndp(r"v4\Full", "Install")), (number(1), number(1)));
        assert_eq!(ndp(r"v4\Full", "Release"), number(seed::DOTNET_RELEASE));
        assert_eq!(ndp(r"v4\Full\1033", "InstallPath"), None);
        assert_eq!(k.framework, format!(r"{view}Microsoft\.NETFramework"));
        // No version that Mono does not stand in for.
        assert_eq!((ndp("v1.1.4322", "Install"), ndp("v1.0", "Install")), (None, None));
    }
    for key in seed::DIRECTX {
        assert_eq!(value(key, "Version"), text("4.09.00.0904"));
    }
    assert_eq!(value(seed::DOTNET[0].v35[0], "Version"), text("3.5.30729.4926"));
    assert_eq!(value(seed::DOTNET[1].v35[0], "Version"), text("3.5.30729.01"), "a program's value stays");
}
