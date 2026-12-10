use super::*;
use sys::cpu::{Cpu, Host};

fn a(pairs: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
    pairs.iter().map(|&(n, v)| (n, v.to_owned())).collect()
}

/// An 8-core, 16-thread host numbered as Linux does: siblings `i` and
/// `i + 8`, per-core L1d/L1i/L2 and one L3.
fn smt_host() -> Host {
    let cpus = (0..16)
        .map(|id| {
            let core = (id % 8).to_string();
            let pair = format!("{},{}", id % 8, id % 8 + 8);
            Cpu {
                id,
                attributes: a(&[
                    ("topology/physical_package_id", "0"),
                    ("topology/die_id", "0"),
                    ("topology/core_id", &core),
                    ("topology/cluster_id", "65535"),
                    ("node", "0"),
                ]),
                caches: vec![
                    a(&[
                        ("level", "1"),
                        ("type", "Data"),
                        ("size", "48K"),
                        ("ways_of_associativity", "12"),
                        ("coherency_line_size", "64"),
                        ("shared_cpu_list", &pair),
                    ]),
                    a(&[
                        ("level", "1"),
                        ("type", "Instruction"),
                        ("size", "32K"),
                        ("ways_of_associativity", "8"),
                        ("coherency_line_size", "64"),
                        ("shared_cpu_list", &pair),
                    ]),
                    a(&[
                        ("level", "2"),
                        ("type", "Unified"),
                        ("size", "1024K"),
                        ("ways_of_associativity", "16"),
                        ("coherency_line_size", "64"),
                        ("shared_cpu_list", &pair),
                    ]),
                    a(&[
                        ("level", "3"),
                        ("type", "Unified"),
                        ("size", "96M"),
                        ("ways_of_associativity", "16"),
                        ("coherency_line_size", "64"),
                        ("shared_cpu_list", "0-15"),
                    ]),
                ],
            }
        })
        .collect();
    Host { cpus, core_types: Vec::new(), cpuinfo_mhz: Vec::new() }
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

/// (relationship, size, mask) of each record.
fn walk(b: &[u8]) -> Vec<(u32, u32, u64)> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < b.len() {
        let (rel, size) = (u32_at(b, at), u32_at(b, at + 4));
        let mask = match rel {
            relation::CACHE => u64_at(b, at + 40),
            relation::GROUP => u64_at(b, at + 72),
            _ => u64_at(b, at + 32),
        };
        out.push((rel, size, mask));
        at += size as usize;
    }
    out
}

#[test]
fn lists_and_sizes_parse() {
    assert_eq!(parse_list("0-3,8,10-11\n"), vec![0, 1, 2, 3, 8, 10, 11]);
    assert_eq!(parse_list(""), Vec::<u32>::new());
    assert_eq!(parse_size("48K"), Some(48 << 10));
    assert_eq!(parse_size("96M"), Some(96 << 20));
    assert_eq!(parse_size("x"), None);
}

#[test]
fn siblings_are_adjacent_and_the_records_agree_with_the_count() {
    let t = Topology::from_host(Some(&smt_host()), 16);
    assert!(t.from_host);
    assert_eq!(t.count(), 16);
    // Windows' numbering: core 0 is processors 0 and 1 (Linux's 0 and 8).
    assert_eq!(t.lps[0].host, Some(0));
    assert_eq!(t.lps[1].host, Some(8));
    assert_eq!(t.lps[2].host, Some(1));
    let cores = walk(&t.records(relation::PROCESSOR_CORE).unwrap());
    assert_eq!(cores.len(), 8);
    assert!(cores.iter().enumerate().all(|(i, &(r, s, m))| r == 0 && s == 48 && m == 0b11 << (2 * i)));
    let core = t.records(relation::PROCESSOR_CORE).unwrap();
    assert_eq!(core[8], LTP_PC_SMT);
    assert_eq!(u32::from(u16::from_le_bytes([core[30], core[31]])), 1);
    let caches = walk(&t.records(relation::CACHE).unwrap());
    assert_eq!(caches.len(), 8 * 3 + 1);
    // Level first (D781): the sixteen L1s, the eight L2s, then the L3.
    assert!(caches.iter().all(|c| c.0 == 2 && c.1 == 56));
    assert_eq!(caches[24], (2, 56, 0xFFFF));
    let c = t.records(relation::CACHE).unwrap();
    assert_eq!((c[8], c[9], u32_at(&c, 12), u32_at(&c, 16)), (1, 12, 48 << 10, 2));
    assert_eq!(walk(&t.records(relation::PROCESSOR_PACKAGE).unwrap()), vec![(3, 48, 0xFFFF)]);
    assert_eq!(walk(&t.records(relation::NUMA_NODE).unwrap()), vec![(1, 48, 0xFFFF)]);
    let g = t.records(relation::GROUP).unwrap();
    assert_eq!(walk(&g), vec![(4, 80, 0xFFFF)]);
    assert_eq!((g[32], g[33]), (16, 16));
    // RelationAll (D781): packages, cores, modules, caches, nodes, the
    // group, each relationship's records together.
    let all = walk(&t.records(relation::ALL).unwrap());
    let kinds: Vec<u32> = all.iter().map(|r| r.0).collect();
    assert_eq!(kinds.len(), 1 + 8 + 8 + 25 + 1 + 1);
    let mut runs = kinds.clone();
    runs.dedup();
    assert_eq!(runs, RELATION_ALL_ORDER.to_vec());
    assert_eq!(t.records(8), None);
}

#[test]
fn a_smaller_count_takes_whole_cores_first() {
    let t = Topology::from_host(Some(&smt_host()), 5);
    assert_eq!(t.count(), 5);
    let cores = walk(&t.records(relation::PROCESSOR_CORE).unwrap());
    assert_eq!(cores.iter().map(|c| c.2).collect::<Vec<_>>(), vec![0b11, 0b1100, 0b10000]);
    let c = t.records(relation::PROCESSOR_CORE).unwrap();
    assert_eq!(c[2 * 48 + 8], 0, "a core with one processor left is not SMT");
    assert!(walk(&t.records(relation::CACHE).unwrap()).iter().all(|c| c.2 & !0b11111 == 0));
}

#[test]
fn cpu_sets_follow_the_processors() {
    let t = Topology::from_host(Some(&smt_host()), 16);
    let s = t.cpu_sets();
    assert_eq!(s.len(), 16 * 32);
    for i in 0..16 {
        let r = &s[i * 32..];
        assert_eq!((u32_at(r, 0), u32_at(r, 4), u32_at(r, 8)), (32, 0, 0x100 + i as u32));
        assert_eq!((r[14], r[15], r[16], r[17]), (i as u8, (i & !1) as u8, 0, 0));
    }
}

#[test]
fn hybrid_cores_get_efficiency_classes() {
    let mut h = smt_host();
    h.core_types = a(&[("cpu_core", "0-3,8-11"), ("cpu_atom", "4-7,12-15")]);
    let t = Topology::from_host(Some(&h), 16);
    let c = t.records(relation::PROCESSOR_CORE).unwrap();
    assert_eq!((c[9], c[4 * 48 + 9]), (1, 0));
    let p = t.records(relation::PROCESSOR_PACKAGE).unwrap();
    assert_eq!(p[9], 0, "a package's class is 0 (Learn)");
}

#[test]
fn without_sysfs_the_count_alone() {
    for t in [Topology::from_host(None, 4), Topology::from_host(Some(&Host::default()), 4)] {
        assert!(!t.from_host);
        assert_eq!(walk(&t.records(relation::PROCESSOR_CORE).unwrap()).len(), 4);
        assert!(t.records(relation::CACHE).unwrap().is_empty());
        assert_eq!(walk(&t.records(relation::GROUP).unwrap()), vec![(4, 80, 0xF)]);
    }
    assert_eq!(Topology::flat(200).count(), 64);
}

#[test]
fn power_information_per_processor_from_the_host_rates() {
    let mut h = smt_host();
    for c in &mut h.cpus {
        c.attributes.push(("acpi_cppc/nominal_freq", "4700".to_owned()));
        c.attributes.push(("cpufreq/cpuinfo_max_freq", "5271622".to_owned()));
        c.attributes.push(("cpufreq/scaling_max_freq", "4000000".to_owned()));
        c.attributes.push(("idle_states", "3".to_owned()));
    }
    let t = Topology::from_host(Some(&h), 4);
    let b = t.power_information();
    assert_eq!(b.len(), 4 * 24);
    let rec = |i: usize| (0..6).map(|k| u32_at(&b, i * 24 + k * 4)).collect::<Vec<_>>();
    assert_eq!(rec(0), vec![0, 4700, 4000, 4000, 3, 0]);
    assert_eq!(rec(1), vec![1, 4700, 4000, 4000, 3, 0]);
    // Without cpufreq, /proc/cpuinfo's rate; the count-only layout has none.
    let mut h = smt_host();
    h.cpuinfo_mhz = h.cpus.iter().map(|c| (c.id, 3000)).collect();
    let t = Topology::from_host(Some(&h), 2);
    assert_eq!(u32_at(&t.power_information(), 4), 3000);
    assert_eq!(u32_at(&Topology::flat(2).power_information(), 4), 0);
}
