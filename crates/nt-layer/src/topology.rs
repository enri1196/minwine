//! The processors' layout (M10, D777): `GetLogicalProcessorInformationEx`'s
//! records and `GetSystemCpuSetInformation`'s CPU sets, through
//! `NtQuerySystemInformationEx`.
//!
//! The layout is the host's (D607: the values bare-metal Windows on this
//! machine would report), read once from sysfs (`sys::cpu`), at the first
//! query (D1072, through the runtime's [`Source`]), and limited to
//! the `n` processors minwine reports everywhere else (SystemBasicInformation,
//! the affinity masks, `GetActiveProcessorCount`). The logical processors
//! are numbered as Windows numbers them: core by core in package, die and
//! core order, a core's SMT siblings adjacent (Linux numbers siblings
//! apart). Whole cores come first when `n` is smaller than the CPUs the
//! process may run on. When sysfs does not describe `n` CPUs, the layout
//! is the processor count alone: one package, die and NUMA node, one core
//! per logical processor and no caches (a restriction, logged once by the
//! source).
//!
//! minwine reports at most 64 processors, all in group 0, so every record
//! has one `GROUP_AFFINITY`. What Learn does not say is inferred, and
//! observed by m10_witcher_imports' native runs. Run 48535403403 showed
//! (D781) `RelationAll`'s order, packages, cores, modules, caches, NUMA
//! nodes, the group ([`RELATION_ALL_ORDER`]), and the caches ordered by
//! level first; then by first processor and data, instruction, unified is
//! inferred;
//! a NUMA record's `GroupCount` is 1; a CPU set's id is 0x100 plus its
//! processor's index, and its core and last-level-cache indices are the
//! first processor of that core or cache.
//!
//! D778 adds each processor's `PROCESSOR_POWER_INFORMATION`
//! (`NtPowerInformation`'s `ProcessorInformation`), from the same host
//! CPUs (see [`Power`]).

use nt_types::abi::{
    CacheRelationship, GroupRelationship, LogicalProcessorCacheInformation, LogicalProcessorCoreInformation,
    LogicalProcessorNumaInformation, NumaNodeRelationship, Plain, ProcessorPowerInformation, ProcessorRelationship,
    SystemCpuSetInformation,
};
use std::collections::BTreeMap;

/// `LOGICAL_PROCESSOR_RELATIONSHIP`.
pub mod relation {
    pub const PROCESSOR_CORE: u32 = 0;
    pub const NUMA_NODE: u32 = 1;
    pub const CACHE: u32 = 2;
    pub const PROCESSOR_PACKAGE: u32 = 3;
    pub const GROUP: u32 = 4;
    pub const PROCESSOR_DIE: u32 = 5;
    pub const NUMA_NODE_EX: u32 = 6;
    pub const PROCESSOR_MODULE: u32 = 7;
    pub const ALL: u32 = 0xFFFF;
}

/// The most processors minwine reports: one group.
pub const MAX_PROCESSORS: u32 = 64;
/// `LTP_PC_SMT`.
const LTP_PC_SMT: u8 = 1;
/// `CACHE_FULLY_ASSOCIATIVE`.
const FULLY_ASSOCIATIVE: u8 = 0xFF;
/// `RelationAll`'s relationships, each one's records together, in the order
/// native run 48535403403 first met them (D781): packages, cores, modules,
/// caches, NUMA nodes, the group. Dies and `RelationNumaNodeEx` are not in
/// it. That each relationship's records come together is inferred
/// (m10_witcher_imports observes it).
pub const RELATION_ALL_ORDER: [u32; 6] = [
    relation::PROCESSOR_PACKAGE,
    relation::PROCESSOR_CORE,
    relation::PROCESSOR_MODULE,
    relation::CACHE,
    relation::NUMA_NODE,
    relation::GROUP,
];
/// The first CPU set id (inferred).
pub const FIRST_CPU_SET_ID: u32 = 0x100;

/// One logical processor, by Windows' number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lp {
    /// Dense indices, in Windows' order.
    pub core: u32,
    pub package: u32,
    pub die: u32,
    pub module: u32,
    /// The NUMA node's number (Linux's, which is Windows' on bare metal).
    pub node: u32,
    /// `EfficiencyClass`: 0 unless the host's cores differ.
    pub efficiency: u8,
    /// Linux's CPU number, for the frequencies (D778); `None` in the
    /// count-only layout.
    pub host: Option<u32>,
    /// The clock rates and idle states, read with the layout (D778).
    pub power: Power,
}

/// A processor's clock rates in MHz and its idle states (D778), all
/// inferred from what Linux exposes; m10_witcher_imports observes
/// relations between Windows' values:
///
/// - `max_mhz`, Windows' `MaxMhz`: the nominal (base) rate, ACPI CPPC's
///   `nominal_freq` or intel_pstate's `base_frequency`, else
///   `cpuinfo_max_freq` (which includes boost), else `/proc/cpuinfo`'s
///   `cpu MHz`, else 0;
/// - `limit_mhz`, `MhzLimit`: `max_mhz`, lowered to `scaling_max_freq`
///   when that is lower;
/// - `max_idle`, `MaxIdleState`: the host's idle states less Linux's
///   `POLL`.
///
/// `CurrentMhz` is `MhzLimit`: native run 48535403403 answered `CurrentMhz`
/// equal to `MaxMhz` on every processor (D781), so the host's momentary
/// rate is not read. `CurrentIdleState` is 0: the processor answering is
/// running.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Power {
    pub max_mhz: u32,
    pub limit_mhz: u32,
    pub max_idle: u32,
}

impl Power {
    fn of(c: &sys::cpu::Cpu, cpuinfo_mhz: &[(u32, u32)]) -> Power {
        let a = &c.attributes;
        let khz = |name| num(a, name).map(|k| k / 1000);
        let max_mhz = num(a, "acpi_cppc/nominal_freq")
            .or_else(|| khz("cpufreq/base_frequency"))
            .or_else(|| khz("cpufreq/cpuinfo_max_freq"))
            .or_else(|| cpuinfo_mhz.iter().find(|(p, _)| *p == c.id).map(|&(_, m)| m))
            .unwrap_or(0);
        let limit_mhz = khz("cpufreq/scaling_max_freq").map_or(max_mhz, |l| l.min(max_mhz));
        Power { max_mhz, limit_mhz, max_idle: num(a, "idle_states").unwrap_or(0) }
    }
}

/// One cache, by the logical processors that share it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cache {
    pub level: u8,
    /// `PROCESSOR_CACHE_TYPE`.
    pub kind: u32,
    pub size: u32,
    pub associativity: u8,
    pub line_size: u16,
    pub mask: u64,
}

/// The processors' layout.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Topology {
    pub lps: Vec<Lp>,
    pub caches: Vec<Cache>,
    /// Whether sysfs described the processors (false: the count alone).
    pub from_host: bool,
}

/// Where a process's layout comes from (D1072): given the processor count,
/// called once, at the first query. The runtime installs the host's in
/// every process; without one the layout is [`Topology::flat`], as in the
/// NT layer's tests.
#[derive(Clone)]
pub struct Source(std::sync::Arc<dyn Fn(u32) -> Topology + Send + Sync>);

impl Source {
    pub fn new(read: impl Fn(u32) -> Topology + Send + Sync + 'static) -> Source {
        Source(std::sync::Arc::new(read))
    }
}

impl Default for Source {
    fn default() -> Self {
        Source::new(Topology::flat)
    }
}

impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Source")
    }
}

/// The processors' layout behind [`Source`], read at the first query and
/// kept for the process.
#[derive(Debug, Default)]
pub(crate) struct Layout {
    pub source: Source,
    read: std::sync::OnceLock<Topology>,
}

impl Layout {
    pub fn get(&self, processors: u32) -> &Topology {
        self.read.get_or_init(|| (self.source.0)(processors))
    }
}

/// A sysfs CPU list ("0-3,8,10-11").
pub fn parse_list(s: &str) -> Vec<u32> {
    let mut out = Vec::new();
    for part in s.trim().split(',').filter(|p| !p.is_empty()) {
        match part.split_once('-') {
            Some((a, b)) => {
                if let (Ok(a), Ok(b)) = (a.trim().parse::<u32>(), b.trim().parse::<u32>()) {
                    out.extend(a..=b.min(a.saturating_add(4096)));
                }
            }
            None => out.extend(part.trim().parse::<u32>().ok()),
        }
    }
    out
}

/// A sysfs cache size ("48K", "96M", "512").
fn parse_size(s: &str) -> Option<u32> {
    let s = s.trim();
    let (digits, unit) = match s.strip_suffix('K') {
        Some(d) => (d, 1u64 << 10),
        None => match s.strip_suffix('M') {
            Some(d) => (d, 1 << 20),
            None => (s, 1),
        },
    };
    u32::try_from(digits.parse::<u64>().ok()?.checked_mul(unit)?).ok()
}

fn attr<'a>(a: &'a [(&'static str, String)], name: &str) -> Option<&'a str> {
    a.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str())
}

fn num(a: &[(&'static str, String)], name: &str) -> Option<u32> {
    attr(a, name)?.trim().parse().ok()
}

fn mask_of(lps: impl IntoIterator<Item = usize>) -> u64 {
    lps.into_iter().fold(0, |m, i| m | 1u64 << i)
}

impl Topology {
    /// The count-only layout of `n` processors.
    pub fn flat(n: u32) -> Topology {
        let n = n.clamp(1, MAX_PROCESSORS);
        let lps = (0..n).map(|i| Lp { core: i, module: i, ..Lp::default() }).collect();
        Topology { lps, caches: Vec::new(), from_host: false }
    }

    /// The host's layout limited to `n` processors, or [`Topology::flat`]
    /// when `host` does not describe `n` CPUs with a package and a core
    /// each.
    pub fn from_host(host: Option<&sys::cpu::Host>, n: u32) -> Topology {
        let n = n.clamp(1, MAX_PROCESSORS) as usize;
        let Some(host) = host else { return Topology::flat(n as u32) };
        // Each CPU's core: (package, die, core), with its node, cluster
        // and capacity.
        let mut cores: BTreeMap<(u32, u32, u32), Vec<&sys::cpu::Cpu>> = BTreeMap::new();
        for c in &host.cpus {
            let (Some(p), Some(k)) =
                (num(&c.attributes, "topology/physical_package_id"), num(&c.attributes, "topology/core_id"))
            else {
                return Topology::flat(n as u32);
            };
            let d = num(&c.attributes, "topology/die_id").unwrap_or(0);
            cores.entry((p, d, k)).or_default().push(c);
        }
        if host.cpus.len() < n {
            return Topology::flat(n as u32);
        }
        // Efficiency: the hybrid core types' lists, else distinct
        // capacities ranked, else 0.
        let performant: Option<Vec<u32>> =
            attr(&host.core_types, "cpu_core").filter(|_| attr(&host.core_types, "cpu_atom").is_some()).map(parse_list);
        let mut capacities: Vec<u32> = host.cpus.iter().filter_map(|c| num(&c.attributes, "cpu_capacity")).collect();
        capacities.sort_unstable();
        capacities.dedup();
        let efficiency = |c: &sys::cpu::Cpu| -> u8 {
            if let Some(p) = &performant {
                return u8::from(p.contains(&c.id));
            }
            if capacities.len() > 1 {
                let cap = num(&c.attributes, "cpu_capacity").unwrap_or(0);
                return capacities.iter().position(|&x| x == cap).unwrap_or(0) as u8;
            }
            0
        };
        // Number the processors core by core, siblings adjacent.
        let mut chosen: Vec<&sys::cpu::Cpu> = Vec::new();
        let mut lps = Vec::new();
        let (mut packages, mut dies, mut modules) = (Vec::new(), Vec::new(), Vec::new());
        let index = |v: &mut Vec<(u32, u32)>, key: (u32, u32)| -> u32 {
            match v.iter().position(|&k| k == key) {
                Some(i) => i as u32,
                None => {
                    v.push(key);
                    v.len() as u32 - 1
                }
            }
        };
        'cores: for (core, ((p, d, _), cpus)) in cores.iter().enumerate() {
            let mut cpus = cpus.clone();
            cpus.sort_by_key(|c| c.id);
            for c in cpus {
                if lps.len() == n {
                    break 'cores;
                }
                let cluster = num(&c.attributes, "topology/cluster_id").filter(|&x| x != u32::from(u16::MAX));
                let module = match cluster {
                    Some(cl) => index(&mut modules, (*p, cl)),
                    None => index(&mut modules, (u32::MAX, core as u32)),
                };
                lps.push(Lp {
                    core: core as u32,
                    package: index(&mut packages, (*p, 0)),
                    die: index(&mut dies, (*p, *d)),
                    module,
                    node: num(&c.attributes, "node").unwrap_or(0),
                    efficiency: efficiency(c),
                    host: Some(c.id),
                    power: Power::of(c, &host.cpuinfo_mhz),
                });
                chosen.push(c);
            }
        }
        // Renumber the cores densely over the chosen processors.
        let mut seen = Vec::new();
        for lp in &mut lps {
            lp.core = index(&mut seen, (lp.core, 0));
        }
        let caches = caches(&chosen);
        Topology { lps, caches, from_host: true }
    }

    pub fn count(&self) -> u32 {
        self.lps.len() as u32
    }

    /// `PROCESSOR_POWER_INFORMATION` per processor (D778, D781).
    pub fn power_information(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for (i, lp) in self.lps.iter().enumerate() {
            let p = lp.power;
            let current = p.limit_mhz;
            push(
                &mut out,
                &ProcessorPowerInformation {
                    number: i as u32,
                    max_mhz: p.max_mhz,
                    current_mhz: current,
                    mhz_limit: p.limit_mhz,
                    max_idle_state: p.max_idle,
                    current_idle_state: 0,
                },
            );
        }
        out
    }

    /// The mask of the logical processors `f` selects.
    pub(crate) fn mask(&self, f: impl Fn(&Lp) -> bool) -> u64 {
        mask_of(self.lps.iter().enumerate().filter(|(_, l)| f(l)).map(|(i, _)| i))
    }

    /// The distinct values of `key`, in processor order.
    fn distinct(&self, key: impl Fn(&Lp) -> u32) -> Vec<u32> {
        let mut v = Vec::new();
        for l in &self.lps {
            if !v.contains(&key(l)) {
                v.push(key(l));
            }
        }
        v
    }

    fn processors(&self, relationship: u32, key: impl Fn(&Lp) -> u32, out: &mut Vec<u8>) {
        for k in self.distinct(&key) {
            let mask = self.mask(|l| key(l) == k);
            let first = &self.lps[mask.trailing_zeros() as usize];
            let core = relationship == relation::PROCESSOR_CORE;
            let r = ProcessorRelationship {
                relationship,
                size: ProcessorRelationship::SIZE as u32,
                flags: if core && mask.count_ones() > 1 { LTP_PC_SMT } else { 0 },
                efficiency_class: if core { first.efficiency } else { 0 },
                group_count: 1,
                mask,
                ..Default::default()
            };
            push(out, &r);
        }
    }

    fn nodes(&self, relationship: u32, out: &mut Vec<u8>) {
        let mut nodes = self.distinct(|l| l.node);
        nodes.sort_unstable();
        for node in nodes {
            let r = NumaNodeRelationship {
                relationship,
                size: NumaNodeRelationship::SIZE as u32,
                node_number: node,
                group_count: 1,
                mask: self.mask(|l| l.node == node),
                ..Default::default()
            };
            push(out, &r);
        }
    }

    /// The records of `relationship`, or `None` for a value that is not a
    /// `LOGICAL_PROCESSOR_RELATIONSHIP`.
    pub fn records(&self, relationship: u32) -> Option<Vec<u8>> {
        use relation as r;
        let mut out = Vec::new();
        match relationship {
            r::PROCESSOR_CORE => self.processors(r::PROCESSOR_CORE, |l| l.core, &mut out),
            r::NUMA_NODE | r::NUMA_NODE_EX => self.nodes(relationship, &mut out),
            r::CACHE => {
                for c in &self.caches {
                    let rec = CacheRelationship {
                        relationship: r::CACHE,
                        size: CacheRelationship::SIZE as u32,
                        level: c.level,
                        associativity: c.associativity,
                        line_size: c.line_size,
                        cache_size: c.size,
                        cache_type: c.kind,
                        group_count: 1,
                        mask: c.mask,
                        ..Default::default()
                    };
                    push(&mut out, &rec);
                }
            }
            r::PROCESSOR_PACKAGE => self.processors(r::PROCESSOR_PACKAGE, |l| l.package, &mut out),
            r::GROUP => {
                let rec = GroupRelationship {
                    relationship: r::GROUP,
                    size: GroupRelationship::SIZE as u32,
                    maximum_group_count: 1,
                    active_group_count: 1,
                    maximum_processor_count: self.count() as u8,
                    active_processor_count: self.count() as u8,
                    active_processor_mask: self.mask(|_| true),
                    ..Default::default()
                };
                push(&mut out, &rec);
            }
            r::PROCESSOR_DIE => self.processors(r::PROCESSOR_DIE, |l| l.die, &mut out),
            r::PROCESSOR_MODULE => self.processors(r::PROCESSOR_MODULE, |l| l.module, &mut out),
            r::ALL => {
                for k in RELATION_ALL_ORDER {
                    out.extend(self.records(k)?);
                }
            }
            _ => return None,
        }
        Some(out)
    }

    /// `SystemLogicalProcessorInformation`'s records (D1645), which
    /// `GetLogicalProcessorInformation` gives too (D832): the packages,
    /// cores, caches and nodes of [`Topology::records`], in its order.
    pub fn legacy(&self) -> Vec<u8> {
        use relation as r;
        let mut out = Vec::new();
        for relationship in [r::PROCESSOR_PACKAGE, r::PROCESSOR_CORE, r::CACHE, r::NUMA_NODE] {
            let records = self.records(relationship).unwrap_or_default();
            match relationship {
                r::CACHE => {
                    for c in records
                        .as_chunks::<{ CacheRelationship::SIZE }>()
                        .0
                        .iter()
                        .filter_map(|r| CacheRelationship::read_from(r))
                    {
                        push(
                            &mut out,
                            &LogicalProcessorCacheInformation {
                                processor_mask: c.mask,
                                relationship,
                                level: c.level,
                                associativity: c.associativity,
                                line_size: c.line_size,
                                cache_size: c.cache_size,
                                cache_type: c.cache_type,
                                ..Default::default()
                            },
                        );
                    }
                }
                r::NUMA_NODE => {
                    let nodes = records.as_chunks::<{ NumaNodeRelationship::SIZE }>().0.iter();
                    for n in nodes.filter_map(|r| NumaNodeRelationship::read_from(r)) {
                        push(
                            &mut out,
                            &LogicalProcessorNumaInformation {
                                processor_mask: n.mask,
                                relationship,
                                node_number: n.node_number,
                                ..Default::default()
                            },
                        );
                    }
                }
                _ => {
                    let processors = records.as_chunks::<{ ProcessorRelationship::SIZE }>().0.iter();
                    for p in processors.filter_map(|r| ProcessorRelationship::read_from(r)) {
                        push(
                            &mut out,
                            &LogicalProcessorCoreInformation {
                                processor_mask: p.mask,
                                relationship,
                                flags: p.flags,
                                ..Default::default()
                            },
                        );
                    }
                }
            }
        }
        out
    }

    /// `SYSTEM_CPU_SET_INFORMATION` for each processor.
    pub fn cpu_sets(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for (i, l) in self.lps.iter().enumerate() {
            let core = self.mask(|x| x.core == l.core).trailing_zeros() as u8;
            // The highest-level cache holding the processor, else its core.
            let llc = self
                .caches
                .iter()
                .filter(|c| c.mask & 1 << i != 0)
                .max_by_key(|c| c.level)
                .map_or(core, |c| c.mask.trailing_zeros() as u8);
            let s = SystemCpuSetInformation {
                size: SystemCpuSetInformation::SIZE as u32,
                kind: 0,
                id: FIRST_CPU_SET_ID + i as u32,
                group: 0,
                logical_processor_index: i as u8,
                core_index: core,
                last_level_cache_index: llc,
                numa_node_index: l.node as u8,
                efficiency_class: l.efficiency,
                ..Default::default()
            };
            push(&mut out, &s);
        }
        out
    }
}

fn push<T: Plain>(out: &mut Vec<u8>, v: &T) {
    let at = out.len();
    out.resize(at + T::SIZE, 0);
    v.write_to(&mut out[at..]);
}

/// The caches of the chosen CPUs (by Windows' number), each once.
fn caches(chosen: &[&sys::cpu::Cpu]) -> Vec<Cache> {
    let lp_of = |id: u32| chosen.iter().position(|c| c.id == id);
    let mut out: Vec<Cache> = Vec::new();
    for c in chosen {
        for a in &c.caches {
            let (Some(level), Some(kind), Some(size), Some(shared)) =
                (num(a, "level"), attr(a, "type"), attr(a, "size").and_then(parse_size), attr(a, "shared_cpu_list"))
            else {
                continue;
            };
            let kind = match kind {
                "Unified" => 0,
                "Instruction" => 1,
                "Data" => 2,
                _ => 3,
            };
            let mask = mask_of(parse_list(shared).into_iter().filter_map(lp_of));
            let ways = num(a, "ways_of_associativity").unwrap_or(0);
            let cache = Cache {
                level: level.min(255) as u8,
                kind,
                size,
                associativity: if ways == 0 || ways > 254 { FULLY_ASSOCIATIVE } else { ways as u8 },
                line_size: num(a, "coherency_line_size").unwrap_or(64).min(u32::from(u16::MAX)) as u16,
                mask,
            };
            if mask != 0 && !out.iter().any(|o| o.level == cache.level && o.kind == cache.kind && o.mask == mask) {
                out.push(cache);
            }
        }
    }
    // Level first (observed, run 48535403403, D781), then first processor,
    // then data, instruction, unified, trace (inferred).
    let order = |k: u32| match k {
        2 => 0,
        1 => 1,
        0 => 2,
        _ => 3,
    };
    out.sort_by_key(|c| (c.level, c.mask.trailing_zeros(), order(c.kind)));
    out
}

#[cfg(test)]
mod tests;
