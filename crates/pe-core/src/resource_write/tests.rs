//! The writer on the images of `m9_resupdate_probe` (a port of
//! `tests/fixtures/task41/pe_writer.h`, checked against r2's `before`
//! hashes), with r2's answers; goblin and `resource_file` parse the
//! results independently.

use super::*;
use crate::resource_file;
use goblin::pe::PE;
use goblin::pe::options::ParseOptions;

/// goblin without the certificate table, which a rebuilt signed file
/// points past its end for (D667 item 5); its resource parse stays on.
fn parse(out: &[u8]) -> PE<'_> {
    let mut opts = ParseOptions::default();
    opts.parse_attribute_certificates = false;
    PE::parse_with_opts(out, &opts).expect("goblin parses the rebuilt image")
}

const NO_RSRC: u32 = 1;
const DATA_AFTER: u32 = 2;
const CERT: u32 = 4;
const CHECKSUM: u32 = 8;

fn fnv(b: &[u8]) -> u32 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &x in b {
        h ^= x as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h as u32
}

fn w16(b: &mut [u8], p: usize, v: u32) {
    b[p..p + 2].copy_from_slice(&(v as u16).to_le_bytes());
}
fn w32(b: &mut [u8], p: usize, v: u32) {
    b[p..p + 4].copy_from_slice(&v.to_le_bytes());
}
fn r32(b: &[u8], p: usize) -> u32 {
    u32::from_le_bytes(b[p..p + 4].try_into().unwrap())
}
fn al(v: usize, a: usize) -> usize {
    v.div_ceil(a) * a
}

#[derive(Clone)]
enum K {
    Id(u16),
    S(&'static str),
}

fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect()
}

fn base_res() -> Vec<(K, K, u16, Vec<u8>)> {
    let mut block = vec![0u8, 0];
    let s = "base string";
    block.extend((s.len() as u16).to_le_bytes());
    block.extend(utf16(s));
    block.extend([0u8; 28]);
    vec![
        (K::Id(10), K::Id(1), 0x409, b"rc1-0409".to_vec()),
        (K::Id(10), K::Id(1), 0x410, b"rc1-0410".to_vec()),
        (K::Id(10), K::Id(2), 0x409, b"rc2-0409".to_vec()),
        (K::Id(10), K::S("NAMED"), 0x409, b"named-0409".to_vec()),
        (K::S("ZETA"), K::S("ALPHA"), 0x409, b"zeta-alpha".to_vec()),
        (K::S("ZETA"), K::Id(7), 0x409, b"zeta-7".to_vec()),
        (K::Id(6), K::Id(1), 0x409, block),
    ]
}

fn key(k: &K) -> (u8, Vec<u16>, u16) {
    match k {
        K::S(s) => (0, s.encode_utf16().collect(), 0),
        K::Id(i) => (1, vec![], *i),
    }
}

/// pe_writer.h's pw_tree: strings aligned to 4, data to 8, code page 0.
fn pw_tree(rva: u32) -> Vec<u8> {
    let mut r = base_res();
    r.sort_by_key(|(t, n, l, _)| (key(t), key(n), *l));
    let (mut types, mut names, mut strbytes) = (vec![], vec![], 0);
    for (i, (t, n, _, _)) in r.iter().enumerate() {
        let newt = i == 0 || key(&r[i - 1].0) != key(t);
        let newn = newt || key(&r[i - 1].1) != key(n);
        if newt {
            types.push((0u32, 0u32));
            if let K::S(s) = t {
                strbytes += al(2 + 2 * s.len(), 4);
            }
        }
        if newn {
            let last = types.last_mut().unwrap();
            if let K::S(s) = n {
                last.0 += 1;
                strbytes += al(2 + 2 * s.len(), 4);
            } else {
                last.1 += 1;
            }
            names.push(0u32);
        }
        *names.last_mut().unwrap() += 1;
    }
    let n = r.len();
    let dirbytes = 16 * (1 + types.len() + names.len()) + 8 * (types.len() + names.len() + n);
    let (mut tpos, mut npos) = (16 + 8 * types.len(), 16 * (1 + types.len()) + 8 * (types.len() + names.len()));
    let (mut dpos, mut spos) = (dirbytes, dirbytes + 16 * n);
    let mut end = al(spos + strbytes, 8);
    let mut total = end;
    for x in &r {
        total = al(total + x.3.len(), 8);
    }
    let mut o = vec![0u8; total];
    let tnamed = r
        .iter()
        .enumerate()
        .filter(|(i, x)| matches!(x.0, K::S(_)) && (*i == 0 || key(&r[i - 1].0) != key(&x.0)))
        .count();
    w16(&mut o, 12, tnamed as u32);
    w16(&mut o, 14, (types.len() - tnamed) as u32);
    let (mut ti, mut ni, mut te, mut ne, mut le, mut tdir, mut ndir) = (0, 0, 0, 0, 0, 0, 0);
    for k in 0..n {
        let (t, nm, lang, data) = &r[k];
        let newt = k == 0 || key(&r[k - 1].0) != key(t);
        let newn = newt || key(&r[k - 1].1) != key(nm);
        let mut put = |o: &mut Vec<u8>, s: &str| {
            w16(o, spos, s.len() as u32);
            o[spos + 2..spos + 2 + 2 * s.len()].copy_from_slice(&utf16(s));
            let k = 0x8000_0000 | spos as u32;
            spos += al(2 + 2 * s.len(), 4);
            k
        };
        if newt {
            tdir = tpos;
            tpos += 16 + 8 * (types[ti].0 + types[ti].1) as usize;
            w16(&mut o, tdir + 12, types[ti].0);
            w16(&mut o, tdir + 14, types[ti].1);
            let kv = match t {
                K::S(s) => put(&mut o, s),
                K::Id(i) => *i as u32,
            };
            w32(&mut o, 16 + 8 * te, kv);
            w32(&mut o, 20 + 8 * te, 0x8000_0000 | tdir as u32);
            te += 1;
            ti += 1;
            ne = 0;
        }
        if newn {
            ndir = npos;
            npos += 16 + 8 * names[ni] as usize;
            w16(&mut o, ndir + 14, names[ni]);
            let kv = match nm {
                K::S(s) => put(&mut o, s),
                K::Id(i) => *i as u32,
            };
            w32(&mut o, tdir + 16 + 8 * ne, kv);
            w32(&mut o, tdir + 20 + 8 * ne, 0x8000_0000 | ndir as u32);
            ne += 1;
            ni += 1;
            le = 0;
        }
        w32(&mut o, ndir + 16 + 8 * le, *lang as u32);
        w32(&mut o, ndir + 20 + 8 * le, dpos as u32);
        le += 1;
        w32(&mut o, dpos, rva + end as u32);
        w32(&mut o, dpos + 4, data.len() as u32);
        dpos += 16;
        o[end..end + data.len()].copy_from_slice(data);
        end = al(end + data.len(), 8);
    }
    o
}

fn checksum(f: &[u8], at: usize) -> u32 {
    let mut sum = 0u64;
    let mut i = 0;
    while i + 1 < f.len() {
        if i != at && i != at + 2 {
            sum += u16::from_le_bytes([f[i], f[i + 1]]) as u64;
            sum = (sum & 0xffff) + (sum >> 16);
        }
        i += 2;
    }
    if f.len() & 1 != 0 {
        sum += f[f.len() - 1] as u64;
    }
    sum = (sum & 0xffff) + (sum >> 16);
    sum = (sum & 0xffff) + (sum >> 16);
    sum as u32 + f.len() as u32
}

const OPT: usize = 0x98;

/// pe_writer.h's pw_build for r2's headers.
fn pw_build(flags: u32) -> Vec<u8> {
    let mut f = vec![0u8; 0x8000];
    w16(&mut f, 0, 0x5a4d);
    w32(&mut f, 0x3c, 0x80);
    w32(&mut f, 0x80, 0x4550);
    let nsec = 1 + (flags & NO_RSRC == 0) as u32 + (flags & DATA_AFTER != 0) as u32;
    w16(&mut f, 0x84, 0x8664);
    w16(&mut f, 0x86, nsec);
    w16(&mut f, 0x94, 240);
    w16(&mut f, 0x96, 0x2022);
    let o = OPT;
    for (p, v, wide) in [
        (0, 0x20b, false),
        (20, 0x1000, true),
        (24, 0x8000_0000, true),
        (28, 1, true),
        (32, 0x1000, true),
        (36, 0x200, true),
        (40, 6, false),
        (48, 6, false),
        (60, 0x400, true),
        (68, 2, false),
        (70, 0x160, false),
        (72, 0x100000, true),
        (80, 0x1000, true),
        (88, 0x100000, true),
        (96, 0x1000, true),
        (108, 16, true),
    ] {
        if wide { w32(&mut f, o + p, v) } else { w16(&mut f, o + p, v) }
    }
    let marker = b"minwine task41 probe image .rdata\0";
    f[0x400..0x400 + marker.len()].copy_from_slice(marker);
    w32(&mut f, 0x440, 0x1000);
    w32(&mut f, 0x444, 12);
    w32(&mut f, o + 152, 0x1040);
    w32(&mut f, o + 156, 12);
    let sec = |f: &mut Vec<u8>, i: usize, name: &[u8], v: u32, rva: u32, rs: u32, raw: u32, ch: u32| {
        let s = OPT + 240 + 40 * i;
        f[s..s + name.len()].copy_from_slice(name);
        w32(f, s + 8, v);
        w32(f, s + 12, rva);
        w32(f, s + 16, rs);
        w32(f, s + 20, raw);
        w32(f, s + 36, ch);
    };
    sec(&mut f, 0, b".rdata", 0x4c, 0x1000, 0x200, 0x400, 0x4000_0040);
    let (mut raw, mut rva, mut idx, mut init) = (0x600usize, 0x2000u32, 1, 0x200u32);
    if flags & NO_RSRC == 0 {
        let t = pw_tree(rva);
        f[raw..raw + t.len()].copy_from_slice(&t);
        let rs = al(t.len(), 0x200);
        sec(&mut f, idx, b".rsrc", t.len() as u32, rva, rs as u32, raw as u32, 0x4000_0040);
        idx += 1;
        w32(&mut f, o + 128, rva);
        w32(&mut f, o + 132, t.len() as u32);
        raw += rs;
        rva += al(t.len(), 0x1000) as u32;
        init += rs as u32;
    }
    if flags & DATA_AFTER != 0 {
        let d = b"minwine task41 probe image .data\0";
        f[raw..raw + d.len()].copy_from_slice(d);
        sec(&mut f, idx, b".data", d.len() as u32, rva, 0x200, raw as u32, 0xC000_0040);
        raw += 0x200;
        rva += 0x1000;
        init += 0x200;
    }
    w32(&mut f, o + 8, init);
    w32(&mut f, o + 56, rva);
    let mut len = raw;
    if flags & CERT != 0 {
        let cert = b"m9 probe cert..\0";
        let clen = 8 + cert.len();
        w32(&mut f, len, clen as u32);
        w16(&mut f, len + 4, 0x200);
        w16(&mut f, len + 6, 2);
        f[len + 8..len + 8 + cert.len()].copy_from_slice(cert);
        w32(&mut f, o + 144, len as u32);
        w32(&mut f, o + 148, clen as u32);
        len += al(clen, 8);
    }
    f.truncate(len);
    if flags & CHECKSUM != 0 {
        let c = checksum(&f, o + 64);
        w32(&mut f, o + 64, c);
    }
    f
}

/// kernel32's flow on vectors: the table, UpdateResource's rules and
/// EndUpdateResource's commit.
struct Update {
    view: Vec<u8>,
    table: Vec<u8>,
}

fn k(k: &K) -> Vec<u8> {
    match k {
        K::S(s) => utf16(&s.to_uppercase()),
        K::Id(_) => vec![],
    }
}

impl Update {
    fn begin(file: &[u8], delete_existing: bool) -> Update {
        let mut view = file.to_vec();
        view.resize(al(file.len().max(1), 0x1000), 0);
        check_image(&view).unwrap();
        let mut u = Update { view, table: vec![] };
        if !delete_existing {
            let mut table = vec![];
            existing(file, |t, n, l, d| {
                let at = table.len();
                table.resize(at + record_len(&t, &n, d.len()).unwrap(), 0);
                put_record(&mut table[at..], &t, &n, l, d);
            })
            .unwrap();
            u.table = table;
        }
        u
    }

    fn update(&mut self, t: K, n: K, lang: u16, data: Option<&[u8]>) -> bool {
        let (ts, ns) = (k(&t), k(&n));
        let tk = match &t {
            K::Id(i) => Key::Id(*i),
            K::S(_) => Key::Name(&ts),
        };
        let nk = match &n {
            K::Id(i) => Key::Id(*i),
            K::S(_) => Key::Name(&ns),
        };
        let killed = kill(&mut self.table, &tk, &nk, lang);
        match data {
            None => killed != 0,
            Some(d) => {
                let at = self.table.len();
                self.table.resize(at + record_len(&tk, &nk, d.len()).unwrap(), 0);
                put_record(&mut self.table[at..], &tk, &nk, lang, d);
                true
            }
        }
    }

    fn end(&self) -> Result<Vec<u8>, u32> {
        if emptied_name(&self.table) {
            return Err(1359);
        }
        let mut order = vec![0u32; live_count(&self.table)];
        sort(&self.table, &mut order);
        let n = tree_len(&self.table, &order).unwrap();
        let p = plan(&self.view, n).map_err(|_| 1359u32)?;
        let mut out = vec![0u8; p.out_len()];
        write_image(&self.view, &p, &mut out).unwrap();
        write_tree(&self.table, &order, p.rva, &mut out[p.raw as usize..]).unwrap();
        Ok(out)
    }
}

/// What r2's `-file`, `-sec-` and `-dirs` lines say of a rebuilt file.
struct Want {
    size: usize,
    sizeofimage: u32,
    initdata: u32,
    checksum: u32,
    rsrc: (u32, u32, u32, u32),
    data: Option<(u32, u32)>,
    secdir: (u32, u32),
}

fn check(out: &[u8], w: &Want) {
    assert_eq!(out.len(), w.size, "size");
    let pe = parse(out);
    let oh = pe.header.optional_header.unwrap();
    assert_eq!(oh.windows_fields.size_of_image, w.sizeofimage, "SizeOfImage");
    assert_eq!(oh.standard_fields.size_of_initialized_data as u32, w.initdata, "SizeOfInitializedData");
    assert_eq!(oh.windows_fields.check_sum, w.checksum, "CheckSum unchanged");
    let rs = pe.sections.iter().find(|s| &s.name == b".rsrc\0\0\0").expect(".rsrc");
    assert_eq!(
        (rs.virtual_size, rs.virtual_address, rs.size_of_raw_data, rs.pointer_to_raw_data),
        w.rsrc,
        ".rsrc vsize, rva, rawsize, raw"
    );
    let rdata = &pe.sections[0];
    let raw = rdata.pointer_to_raw_data as usize;
    assert_eq!(fnv(&out[raw..raw + 0x200]), 0x7c55_2dc3, ".rdata as r2");
    if let Some((rva, raw)) = w.data {
        let d = pe.sections.iter().find(|s| &s.name == b".data\0\0\0").expect(".data");
        assert_eq!((d.virtual_address, d.pointer_to_raw_data), (rva, raw), ".data moved");
        assert_eq!(fnv(&out[raw as usize..raw as usize + 0x200]), 0x0da4_8ead, ".data as r2");
    }
    let dd = oh.data_directories;
    let res = dd.get_resource_table().unwrap();
    assert_eq!((res.virtual_address, res.size), (w.rsrc.1, w.rsrc.0), "resource directory");
    let sec = dd.get_certificate_table().map_or((0, 0), |c| (c.virtual_address, c.size));
    assert_eq!(sec, w.secdir, "security directory kept");
    assert_eq!(r32(out, OPT + 64), w.checksum);
}

/// r2's `entry=`, `dataent=` and `data=` of each leaf, in walk order.
fn leaves(out: &[u8]) -> Vec<(usize, usize, u32, u32, u32)> {
    let pe = parse(out);
    let rs = pe.sections.iter().find(|s| &s.name == b".rsrc\0\0\0").unwrap();
    let t = &out[rs.pointer_to_raw_data as usize..][..rs.virtual_size as usize];
    let rva = rs.virtual_address;
    let mut v = vec![];
    let n =
        |d: usize| (u16::from_le_bytes([t[d + 12], t[d + 13]]) + u16::from_le_bytes([t[d + 14], t[d + 15]])) as usize;
    for i in 0..n(0) {
        let d1 = (r32(t, 16 + 8 * i + 4) & 0x7fff_ffff) as usize;
        for j in 0..n(d1) {
            let d2 = (r32(t, d1 + 16 + 8 * j + 4) & 0x7fff_ffff) as usize;
            for l in 0..n(d2) {
                let e = d2 + 16 + 8 * l;
                let de = r32(t, e + 4) as usize;
                v.push((e, de, r32(t, de) - rva, r32(t, de + 4), r32(t, de + 8)));
            }
        }
    }
    v
}

#[test]
fn the_port_writes_r2s_inputs() {
    for (flags, size, hash) in [
        (0, 2560, 0xdf1d_0e76u32),
        (NO_RSRC, 1536, 0x650e_64cd),
        (DATA_AFTER, 3072, 0x0ca2_a432),
        (CERT | CHECKSUM, 2584, 0xdf19_8e4e),
        (CHECKSUM, 2560, 0xc0c9_351b),
    ] {
        let f = pw_build(flags);
        assert_eq!((f.len(), fnv(&f)), (size, hash), "flags {flags}");
    }
}

#[test]
fn add_matches_r2() {
    let mut u = Update::begin(&pw_build(0), false);
    assert!(u.update(K::S("NEWTYPE"), K::Id(1), 0x409, Some(b"new-type")));
    assert!(u.update(K::Id(10), K::Id(3), 0x409, Some(b"new-name")));
    assert!(u.update(K::Id(10), K::Id(1), 0x407, Some(b"new-lang")));
    assert!(u.update(K::Id(10), K::Id(9), 0, Some(b"neutral")));
    let out = u.end().unwrap();
    check(
        &out,
        &Want {
            size: 2560,
            sizeofimage: 0x3000,
            initdata: 1536,
            checksum: 0,
            rsrc: (788, 0x2000, 1024, 0x600),
            data: None,
            secdir: (0, 0),
        },
    );
    let l = leaves(&out);
    assert_eq!(l.len(), 11);
    // r2 resupdate-add-res-0, -res-3, -res-10.
    assert_eq!(l[0], (0xc8, 0x1a0, 0x284, 8, 1252));
    assert_eq!(l[3], (0x110, 0x1d0, 0x2a0, 54, 1252));
    assert_eq!(l[10], (0x198, 0x240, 0x30c, 7, 1252));
    assert_eq!(resource_file::resource(&out, 10, 3).unwrap(), Some(&b"new-name"[..]));
    assert_eq!(resource_file::named_resource(&out, "NEWTYPE", 1).unwrap(), Some(&b"new-type"[..]));
}

#[test]
fn replace_names_and_deletions_match_r2() {
    let mut u = Update::begin(&pw_build(0), false);
    u.update(K::Id(10), K::Id(1), 0x409, Some(b"replaced-with-longer-data-0123456789"));
    u.update(K::Id(10), K::Id(2), 0x409, Some(b"r"));
    u.update(K::S("ZETA"), K::S("ALPHA"), 0x409, Some(b"first"));
    u.update(K::S("ZETA"), K::S("ALPHA"), 0x409, Some(b"second"));
    let out = u.end().unwrap();
    assert_eq!(leaves(&out)[0], (0x98, 0x120, 0x1b4, 6, 1252), "r2 replace-res-0");
    assert_eq!(leaves(&out)[6], (0x118, 0x180, 0x234, 1, 1252), "r2 replace-res-6");
    assert_eq!(parse(&out).sections[1].virtual_size, 568);

    // r2 names: "#77", lower case and mixed case names are upper-cased
    // strings; "named" replaces "NAMED".
    let mut u = Update::begin(&pw_build(0), false);
    u.update(K::S("MiXed"), K::S("NaMe"), 0x409, Some(b"mixed-case"));
    u.update(K::Id(10), K::S("#123"), 0x409, Some(b"hash-123"));
    u.update(K::S("#77"), K::S("#5"), 0x409, Some(b"hash-77-5"));
    u.update(K::Id(10), K::S("lower"), 0x409, Some(b"lower-name"));
    u.update(K::Id(10), K::S("named"), 0x409, Some(b"named-lower"));
    let out = u.end().unwrap();
    let l = leaves(&out);
    assert_eq!(l.len(), 11);
    assert_eq!(l[0], (0xe8, 0x1d0, 0x2dc, 9, 1252), "r2 names-res-0");
    assert_eq!(l[10], (0x1c8, 0x270, 0x370, 8, 1252), "r2 names-res-10");
    assert_eq!(parse(&out).sections[1].virtual_size, 888);

    // r2 delete: deleting every name of a type fails at the end (1359);
    // an absent key is refused at once.
    let mut u = Update::begin(&pw_build(0), false);
    assert!(u.update(K::Id(10), K::Id(1), 0x410, None));
    assert!(u.update(K::S("ZETA"), K::S("ALPHA"), 0x409, None));
    assert!(u.update(K::S("ZETA"), K::Id(7), 0x409, None));
    assert!(!u.update(K::Id(10), K::Id(99), 0x409, None));
    assert_eq!(u.end(), Err(1359));

    // Deleting one language of a name that keeps another commits.
    let mut u = Update::begin(&pw_build(0), false);
    assert!(u.update(K::Id(10), K::Id(1), 0x410, None));
    assert_eq!(leaves(&u.end().unwrap()).len(), 6);
}

#[test]
fn delete_existing_and_empty_trees_match_r2() {
    let mut u = Update::begin(&pw_build(0), true);
    u.update(K::Id(10), K::Id(1), 0x409, Some(b"only"));
    let out = u.end().unwrap();
    assert_eq!(out.len(), 2048);
    assert_eq!(leaves(&out), vec![(0x40, 0x48, 0x58, 4, 1252)]);
    let out = Update::begin(&pw_build(0), true).end().unwrap();
    let pe = parse(&out);
    assert_eq!((out.len(), pe.sections[1].virtual_size, pe.sections[1].size_of_raw_data), (2048, 16, 512));
    assert_eq!(pe.header.optional_header.unwrap().standard_fields.size_of_initialized_data, 1024);
}

#[test]
fn layouts_match_r2() {
    // norsrc: a new .rsrc after .rdata.
    let mut u = Update::begin(&pw_build(NO_RSRC), false);
    u.update(K::Id(10), K::Id(9), 0x409, Some(b"added"));
    let norsrc = u.end().unwrap();
    let w = Want {
        size: 2048,
        sizeofimage: 0x3000,
        initdata: 1024,
        checksum: 0,
        rsrc: (96, 0x2000, 512, 0x600),
        data: None,
        secdir: (0, 0),
    };
    check(&norsrc, &w);
    // truncated (0x700 bytes): the same file as norsrc (r2's hashes agree).
    let mut u = Update::begin(&pw_build(0)[..0x700], false);
    u.update(K::Id(10), K::Id(9), 0x409, Some(b"added"));
    assert_eq!(u.end().unwrap(), norsrc);
    // mid: .rsrc before .data, mid-big: .data moves up.
    let mut u = Update::begin(&pw_build(DATA_AFTER), false);
    u.update(K::Id(10), K::Id(9), 0x409, Some(b"added"));
    let w = Want {
        size: 3072,
        sizeofimage: 0x4000,
        initdata: 2048,
        checksum: 0,
        rsrc: (604, 0x2000, 1024, 0x600),
        data: Some((0x3000, 0xa00)),
        secdir: (0, 0),
    };
    check(&u.end().unwrap(), &w);
    let mut u = Update::begin(&pw_build(DATA_AFTER), false);
    let blob: Vec<u8> = (0..6000).map(|i| b'a' + (i % 26) as u8).collect();
    u.update(K::Id(10), K::Id(9), 0x409, Some(&blob));
    let w = Want {
        size: 8704,
        sizeofimage: 0x5000,
        initdata: 7680,
        checksum: 0,
        rsrc: (6596, 0x2000, 6656, 0x600),
        data: Some((0x4000, 0x2000)),
        secdir: (0, 0),
    };
    check(&u.end().unwrap(), &w);
    // cert: the table dropped, the directory kept; checksum: unchanged.
    for (flags, ck, secdir) in [(CERT | CHECKSUM, 0x5ade, (0xa00, 24)), (CHECKSUM, 0xcc09, (0, 0))] {
        let mut u = Update::begin(&pw_build(flags), false);
        u.update(K::Id(10), K::Id(9), 0x409, Some(b"added"));
        let out = u.end().unwrap();
        let w = Want {
            size: 2560,
            sizeofimage: 0x3000,
            initdata: 1536,
            checksum: ck,
            rsrc: (604, 0x2000, 1024, 0x600),
            data: None,
            secdir,
        };
        check(&out, &w);
        assert_ne!(checksum(&out, OPT + 64), ck, "the checksum no longer holds");
        if secdir.1 != 0 {
            assert!(PE::parse(&out).is_err(), "the security directory points past the end");
        }
    }
}

/// `f` as a PE32 image: magic 0x10B, `NumberOfRvaAndSizes` at 92 and the
/// data directories at 96 (`IMAGE_OPTIONAL_HEADER32`), the 16 bytes after
/// them zero; `SizeOfOptionalHeader` stays 240, so the sections do not move.
fn to_pe32(f: &[u8]) -> Vec<u8> {
    let mut g = f.to_vec();
    w16(&mut g, OPT, 0x10b);
    let count = r32(f, OPT + 108);
    g.copy_within(OPT + 112..OPT + 240, OPT + 96);
    w32(&mut g, OPT + 92, count);
    g[OPT + 224..OPT + 240].fill(0);
    g
}

#[test]
fn pe32_images_keep_their_directories_at_96() {
    for flags in [0, NO_RSRC, DATA_AFTER, CERT | CHECKSUM] {
        let f = pw_build(flags);
        let g = to_pe32(&f);
        let mut want = vec![];
        existing(&f, |t, n, l, d| want.push((t, n, l, d))).unwrap();
        let mut got = vec![];
        existing(&g, |t, n, l, d| got.push((t, n, l, d))).unwrap();
        assert_eq!(got, want, "flags {flags}: the resources read through the PE32 directories");
        let end = |file: &[u8]| {
            let mut u = Update::begin(file, false);
            u.update(K::Id(10), K::Id(9), 0x409, Some(b"added"));
            u.end().unwrap()
        };
        let out = end(&g);
        assert_eq!(out, to_pe32(&end(&f)), "flags {flags}: the same update, the PE32 directories written");
        // DataDirectory[2] at 96 + 16 is .rsrc's (the second section's) RVA
        // and VirtualSize.
        let rsrc = OPT + 240 + 40;
        assert_eq!((r32(&out, OPT + 112), r32(&out, OPT + 116)), (r32(&out, rsrc + 12), r32(&out, rsrc + 8)));
    }
}

#[test]
fn begin_refuses_what_r2_refuses() {
    assert_eq!(check_image(b"this is not a PE file\r\n"), Err(ImageError::NotPe));
    let mut hdr = pw_build(0)[..0x100].to_vec();
    hdr.resize(0x1000, 0);
    assert_eq!(check_image(&hdr), Ok(()), "r2 truncated-hdr begins");
}

#[test]
fn malformed_input_never_panics() {
    let f = pw_build(DATA_AFTER);
    for cut in [0usize, 2, 0x3c, 0x84, 0x98, 0x100, 0x188, 0x200, 0x400, 0x600, 0x650, 0xa00] {
        for flip in [0usize, 0x86, 0xbc, 0xb8, 0xd4, 0x110, 0x1b0, 0x1b4, 0x1c4, 0x600, 0x60e, 0x610, 0x614] {
            let mut g = f[..cut.min(f.len())].to_vec();
            if flip < g.len() {
                g[flip] ^= 0xff;
            }
            let mut view = g.clone();
            view.resize(al(g.len().max(1), 0x1000), 0);
            let mut n = 0;
            let _ = existing(&g, |_, _, _, _| n += 1);
            if let Ok(p) = plan(&view, 0x1234) {
                let mut out = vec![0u8; p.out_len()];
                let _ = write_image(&view, &p, &mut out);
            }
        }
    }
}
