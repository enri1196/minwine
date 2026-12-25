use std::alloc::System;
use std::collections::BTreeMap;
use std::string::String;
use std::vec::Vec;
use std::{format, vec};

use com::hr;
use msi_package::Package;

use super::{Mem, Rng, new_file, pattern, w};
use crate::cfb::{File, Kind, Meta};
use crate::names::Name;

fn meta(name: &str, kind: Kind) -> Meta {
    Meta::new(Name::raw(&w(name)).unwrap(), kind, 7)
}

fn content(f: &mut File<Mem, System>, id: u32) -> Vec<u8> {
    let mut v = vec![0xEE; f.size(id) as usize + 9];
    let n = f.read(id, 0, &mut v).unwrap();
    assert_eq!(n as u64, f.size(id));
    v.truncate(n);
    v
}

pub type Tree = BTreeMap<String, Option<Vec<u8>>>;

/// Everything below `id`: names to contents (`None` for a storage).
fn tree(f: &mut File<Mem, System>, id: u32, at: &str, out: &mut Tree) {
    for c in f.children(id).to_vec() {
        let m = f.meta(c);
        let path = format!("{at}/{}", String::from_utf16_lossy(m.name.units()));
        if m.kind == Kind::Storage {
            out.insert(path.clone(), None);
            tree(f, c, &path, out);
        } else {
            let v = content(f, c);
            out.insert(path, Some(v));
        }
    }
}

pub fn whole(f: &mut File<Mem, System>) -> Tree {
    f.audit();
    let mut m = BTreeMap::new();
    tree(f, 0, "", &mut m);
    m
}

#[test]
fn a_new_file_is_a_header_a_table_and_a_directory() {
    let (m, _) = new_file(false);
    let b = m.bytes();
    assert_eq!(b.len(), 3 * 512);
    assert_eq!(&b[..8], &crate::cfb::SIGNATURE);
    // The table: itself, the directory's one sector, then free.
    assert_eq!(&b[512..524], &[0xFD, 0xFF, 0xFF, 0xFF, 0xFE, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
    assert_eq!(b[1024], b'R');
    assert_eq!((b[1024 + 66], b[1024 + 64]), (5, 22));
    let (m, _) = new_file(true);
    assert_eq!(m.bytes().len(), 3 * 4096);
    assert!(File::open(m, System).is_ok());
}

/// Every size around where a stream moves between the mini stream and
/// sectors of its own, reached from every other.
#[test]
fn streams_keep_their_data_as_they_grow_and_shrink() {
    for big in [false, true] {
        let sizes = [0usize, 1, 63, 64, 65, 511, 512, 513, 4095, 4096, 4097, 20_000];
        for from in sizes {
            for to in sizes {
                let (m, mut f) = new_file(big);
                let other = f.add(0, meta("other", Kind::Stream)).unwrap();
                f.write(other, 0, &pattern(300, 9)).unwrap();
                let s = f.add(0, meta("s", Kind::Stream)).unwrap();
                let data = pattern(from, 3);
                f.write(s, 0, &data).unwrap();
                f.set_size(s, to as u64).unwrap();
                f.flush(false).unwrap();
                let mut want = data.clone();
                want.resize(to, 0);
                let mut g = File::open(m, System).unwrap();
                let id = g.children(0).to_vec();
                assert_eq!(content(&mut g, id[0]), want, "{from} to {to}");
                assert_eq!(content(&mut g, id[1]), pattern(300, 9));
            }
        }
    }
}

#[test]
fn a_write_past_the_end_leaves_zeros_even_in_used_sectors() {
    let (_, mut f) = new_file(false);
    let a = f.add(0, meta("a", Kind::Stream)).unwrap();
    f.write(a, 0, &[0xFF; 9000]).unwrap();
    f.remove(0, a).unwrap();
    let b = f.add(0, meta("b", Kind::Stream)).unwrap();
    f.write(b, 8000, b"end").unwrap();
    let c = content(&mut f, b);
    assert!(c[..8000].iter().all(|&x| x == 0));
    assert_eq!(&c[8000..], b"end");
}

/// Random changes against a model, the file closed and opened again now
/// and then.
#[test]
fn random_changes_match_a_model() {
    for seed in 1..=12u64 {
        let mut rng = Rng(seed * 0x9E37_79B9);
        let (m, mut f) = new_file(seed % 3 == 0);
        let mut model: BTreeMap<String, Option<Vec<u8>>> = BTreeMap::new();
        let mut storages: Vec<(String, u32)> = vec![(String::new(), 0)];
        for step in 0..250 {
            let (path, parent) = storages[rng.below(storages.len())].clone();
            let children = f.children(parent).to_vec();
            match rng.below(6) {
                0 | 1 => {
                    let kind = if rng.below(4) == 0 { Kind::Storage } else { Kind::Stream };
                    let name = format!("n{step}");
                    let id = f.add(parent, meta(&name, kind)).unwrap();
                    let p = format!("{path}/{name}");
                    if kind == Kind::Storage {
                        storages.push((p.clone(), id));
                        model.insert(p, None);
                    } else {
                        let data = pattern(rng.below(9000), step);
                        f.write(id, 0, &data).unwrap();
                        model.insert(p, Some(data));
                    }
                }
                2 if !children.is_empty() => {
                    let c = children[rng.below(children.len())];
                    let p = format!("{path}/{}", String::from_utf16_lossy(f.meta(c).name.units()));
                    f.remove(parent, c).unwrap();
                    let below = format!("{p}/");
                    model.retain(|k, _| *k != p && !k.starts_with(&below));
                    storages.retain(|(k, _)| *k != p && !k.starts_with(&below));
                }
                3 | 4 if !children.is_empty() => {
                    let c = children[rng.below(children.len())];
                    let p = format!("{path}/{}", String::from_utf16_lossy(f.meta(c).name.units()));
                    if let Some(Some(v)) = model.get_mut(&p) {
                        let (at, n) = (rng.below(12_000), rng.below(3000));
                        let data = pattern(n, step + 1);
                        f.write(c, at as u64, &data).unwrap();
                        if n > 0 {
                            if v.len() < at + n {
                                v.resize(at + n, 0);
                            }
                            v[at..at + n].copy_from_slice(&data);
                        }
                    }
                }
                _ => {
                    f.flush(false).unwrap();
                    if rng.below(3) == 0 {
                        f = File::open(m.clone(), System).unwrap();
                        // Entries keep their places in the directory.
                    }
                }
            }
        }
        assert_eq!(whole(&mut f), model);
        f.flush(false).unwrap();
        assert_eq!(whole(&mut File::open(m, System).unwrap()), model, "seed {seed}");
    }
}

/// The header lists 109 sectors of the table; past 6.8 MB there are more.
#[test]
fn a_file_past_the_headers_list_of_table_sectors() {
    let (m, mut f) = new_file(false);
    let s = f.add(0, meta("large", Kind::Stream)).unwrap();
    let data = pattern(16 << 20, 5);
    for (i, c) in data.chunks(1 << 20).enumerate() {
        f.write(s, (i as u64) << 20, c).unwrap();
    }
    f.flush(false).unwrap();
    let mut g = File::open(m.clone(), System).unwrap();
    assert!(content(&mut g, 1) == data);
    g.set_size(1, 10).unwrap();
    g.flush(false).unwrap();
    assert!(content(&mut File::open(m, System).unwrap(), 1) == data[..10]);
}

#[test]
fn many_elements_are_found_by_name_in_the_order_of_the_format() {
    let (m, mut f) = new_file(false);
    for i in 0..500 {
        f.add(0, meta(&format!("Element {}", i * 7919 % 500), Kind::Storage)).unwrap();
    }
    f.flush(false).unwrap();
    let f = File::open(m, System).unwrap();
    let names: Vec<Name> = f.children(0).iter().map(|&c| f.meta(c).name).collect();
    assert_eq!(names.len(), 500);
    assert!(names.windows(2).all(|p| p[0] < p[1]));
}

const PACKAGE: &[u8] = include_bytes!("../../../../tests/conformance/m11_msi_database/package.msi");

/// A file another program wrote (the `cfb` crate, through `msi`) reads as
/// it does there, and our copy of it reads there as the original.
#[test]
fn files_go_both_ways_between_us_and_the_cfb_crate() {
    let mut f = File::open(Mem::of(PACKAGE.to_vec()), System).unwrap();
    let old = whole(&mut f);
    assert!(old.len() > 5);
    let (m, mut g) = new_file(false);
    g.set_meta(0, f.meta(0));
    for c in f.children(0).to_vec() {
        let id = g.add(0, f.meta(c)).unwrap();
        let data = content(&mut f, c);
        g.write(id, 0, &data).unwrap();
    }
    g.flush(false).unwrap();
    let mut a = Package::open(PACKAGE.to_vec()).unwrap();
    let mut b = Package::open(m.bytes()).unwrap();
    let names = a.table_names();
    assert_eq!(names, b.table_names());
    for n in names {
        assert_eq!(format!("{:?}", a.table(&n).unwrap()), format!("{:?}", b.table(&n).unwrap()));
    }
    assert_eq!(a.properties().unwrap(), b.properties().unwrap());
}

#[test]
fn what_is_no_compound_file_says_so() {
    let open = |v: Vec<u8>| File::open(Mem::of(v), System).map(|_| ()).unwrap_err();
    assert_eq!(open(vec![]), hr::STG_E_FILEALREADYEXISTS);
    assert_eq!(open(vec![b'x'; 4000]), hr::STG_E_FILEALREADYEXISTS);
    let (m, _) = new_file(false);
    let with = |at: usize, v: &[u8]| {
        let mut b = m.bytes();
        b[at..at + v.len()].copy_from_slice(v);
        open(b)
    };
    assert_eq!(with(26, &[9, 0]), hr::STG_E_OLDDLL);
    assert_eq!(with(26, &[4, 0]), hr::STG_E_INVALIDHEADER);
    assert_eq!(with(28, &[0, 0]), hr::STG_E_INVALIDHEADER);
    assert_eq!(with(44, &[0xFF; 4]), hr::STG_E_DOCFILECORRUPT);
    assert_eq!(with(48, &[9, 0, 0, 0]), hr::STG_E_DOCFILECORRUPT);
    // The directory's chain leads to itself.
    assert_eq!(with(512 + 4, &[1, 0, 0, 0]), hr::STG_E_DOCFILECORRUPT);
    // The root is its own child.
    assert_eq!(with(1024 + 76, &[0, 0, 0, 0]), hr::STG_E_DOCFILECORRUPT);
    assert_eq!(with(1024 + 64, &[3, 1]), hr::STG_E_DOCFILECORRUPT);
    assert_eq!(open(m.bytes()[..600].to_vec()), hr::STG_E_DOCFILECORRUPT);
    let mut old = vec![0; 512];
    old[..8].copy_from_slice(&[0x0E, 0x11, 0xFC, 0x0D, 0xD0, 0xCF, 0x11, 0xE0]);
    assert_eq!(open(old), hr::STG_E_OLDFORMAT);
}

/// Damaged files open or fail, and whatever opens can be read, changed and
/// saved: no panic, no endless walk.
#[test]
fn damaged_files_never_panic() {
    let (m, mut f) = new_file(false);
    for i in 0..6 {
        let d = f.add(0, meta(&format!("d{i}"), Kind::Storage)).unwrap();
        for k in 0..3 {
            let s = f.add(d, meta(&format!("s{k}"), Kind::Stream)).unwrap();
            f.write(s, 0, &pattern(k * 2500 + 40, i)).unwrap();
        }
    }
    f.flush(false).unwrap();
    let good = m.bytes();
    let mut rng = Rng(77);
    let mut opened = 0;
    for _ in 0..6000 {
        let mut b = good.clone();
        for _ in 0..1 + rng.below(4) {
            // The header, the tables and the directory are what matters.
            let at = if rng.below(2) == 0 { rng.below(1536) } else { rng.below(b.len()) };
            b[at] = [0, 1, 2, 0xFE, 0xFF, rng.below(256) as u8][rng.below(6)];
        }
        if rng.below(8) == 0 {
            b.truncate(rng.below(b.len()));
        }
        let Ok(mut f) = File::open(Mem::of(b), System) else { continue };
        opened += 1;
        let mut buf = vec![0; 6000];
        let mut ids = vec![0];
        while let Some(id) = ids.pop() {
            if f.meta(id).kind == Kind::Storage {
                ids.extend(f.children(id));
            } else {
                let _ = f.read(id, 0, &mut buf);
                let _ = f.write(id, 100, &buf[..5000]);
                let _ = f.set_size(id, 10);
            }
        }
        if let Some(&c) = f.children(0).first() {
            let _ = f.remove(0, c);
        }
        if let Ok(id) = f.add(0, meta("new", Kind::Stream)) {
            let _ = f.write(id, 0, &buf);
        }
        let _ = f.flush(false);
    }
    assert!(opened > 100, "{opened}");
}
