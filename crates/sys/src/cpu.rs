//! The host's processors as Linux lists them under
//! `/sys/devices/system/cpu` (M10, D777): the CPUs the process may
//! run on, and each one's topology, NUMA node, capacity and cache
//! attribute files, read and nothing else. `nt_layer::topology` turns them
//! into Windows' processor records.
//!
//! D778 adds each CPU's clock rates for `CallNtPowerInformation`: its
//! nominal frequency (`acpi_cppc/nominal_freq`, else
//! `cpufreq/base_frequency`), its `cpufreq` limits and how many idle
//! states it has (`cpuidle/state<n>`), read once; and, when there is no
//! `cpufreq`, `/proc/cpuinfo`'s `cpu MHz` lines.

use std::fs;
use std::path::Path;

/// Where Linux lists the processors.
pub const CPU: &str = "/sys/devices/system/cpu";
/// Where a hybrid CPU's core types list their CPUs (`cpu_core/cpus`,
/// `cpu_atom/cpus`).
pub const DEVICES: &str = "/sys/devices";

/// The attributes of a CPU's directory that are read; other files are not
/// opened.
const ATTRIBUTES: [&str; 9] = [
    "topology/physical_package_id",
    "topology/die_id",
    "topology/core_id",
    "topology/cluster_id",
    "cpu_capacity",
    "acpi_cppc/nominal_freq",
    "cpufreq/base_frequency",
    "cpufreq/cpuinfo_max_freq",
    "cpufreq/scaling_max_freq",
];

/// Where Linux lists each processor's `cpu MHz`, the fallback when there
/// is no `cpufreq` (D778).
pub const CPUINFO: &str = "/proc/cpuinfo";

/// The attributes of a cache's directory (`cache/index<n>`) that are read.
const CACHE_ATTRIBUTES: [&str; 6] =
    ["level", "type", "size", "ways_of_associativity", "coherency_line_size", "shared_cpu_list"];

/// The core types a hybrid CPU lists, the more performant first.
const CORE_TYPES: [&str; 2] = ["cpu_core", "cpu_atom"];

/// (name, value without its line ending) for the files that exist and read.
pub type Attributes = Vec<(&'static str, String)>;

/// One CPU's files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cpu {
    /// Linux's CPU number.
    pub id: u32,
    /// The files of [`ATTRIBUTES`]; `node` with the number of the CPU's
    /// `node<n>` link; `idle_states` with the number of its
    /// `cpuidle/state<n>` directories that are not `POLL`.
    pub attributes: Attributes,
    /// Each `cache/index<n>`'s files of [`CACHE_ATTRIBUTES`], in index
    /// order.
    pub caches: Vec<Attributes>,
}

/// What [`read`] found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Host {
    /// The CPUs asked for, in the caller's order.
    pub cpus: Vec<Cpu>,
    /// The hybrid core types' CPU lists that exist: ("cpu_core", "0-7").
    pub core_types: Attributes,
    /// `/proc/cpuinfo`'s (processor, `cpu MHz` rounded), read only when
    /// a CPU has no `cpufreq` directory.
    pub cpuinfo_mhz: Vec<(u32, u32)>,
}

fn attributes(dir: &Path, names: &[&'static str]) -> Attributes {
    names.iter().filter_map(|&a| fs::read_to_string(dir.join(a)).ok().map(|v| (a, v.trim_end().to_owned()))).collect()
}

/// The number of the CPU directory's `node<n>` link, if any.
fn node(dir: &Path) -> Option<String> {
    fs::read_dir(dir).ok()?.filter_map(Result::ok).find_map(|e| {
        let name = e.file_name().into_string().ok()?;
        let n = name.strip_prefix("node")?;
        n.parse::<u32>().is_ok().then(|| n.to_owned())
    })
}

/// The CPU directory's `cpuidle/state<n>` directories, less a `POLL`
/// state (Linux's busy loop, not an idle state Windows lists).
fn idle_states(dir: &Path) -> Option<u32> {
    let idle = dir.join("cpuidle");
    let mut k = 0;
    for i in 0.. {
        let state = idle.join(format!("state{i}"));
        if !state.is_dir() {
            break;
        }
        let name = fs::read_to_string(state.join("name")).unwrap_or_default();
        k += u32::from(name.trim_end() != "POLL");
    }
    idle.is_dir().then_some(k)
}

/// `cpu MHz` per `processor` in a `/proc/cpuinfo` text, rounded.
pub fn parse_cpuinfo_mhz(text: &str) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut processor = None;
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else { continue };
        match key.trim() {
            "processor" => processor = value.trim().parse::<u32>().ok(),
            "cpu MHz" => {
                if let (Some(p), Ok(mhz)) = (processor, value.trim().parse::<f64>()) {
                    out.push((p, mhz.round() as u32));
                }
            }
            _ => {}
        }
    }
    out
}

/// One CPU's files under `root`.
pub fn cpu(root: &Path, id: u32) -> Cpu {
    let dir = root.join(format!("cpu{id}"));
    let mut attrs = attributes(&dir, &ATTRIBUTES);
    if let Some(n) = node(&dir) {
        attrs.push(("node", n));
    }
    if let Some(k) = idle_states(&dir) {
        attrs.push(("idle_states", k.to_string()));
    }
    let mut caches = Vec::new();
    for i in 0.. {
        let c = dir.join(format!("cache/index{i}"));
        if !c.is_dir() {
            break;
        }
        caches.push(attributes(&c, &CACHE_ATTRIBUTES));
    }
    Cpu { id, attributes: attrs, caches }
}

/// The CPUs `allowed` (Linux numbers) under `root`, and the core type
/// lists under `devices`.
pub fn read_at(root: &Path, devices: &Path, allowed: &[u32]) -> Host {
    let cpus: Vec<Cpu> = allowed.iter().map(|&id| cpu(root, id)).collect();
    let core_types = CORE_TYPES
        .iter()
        .filter_map(|&t| fs::read_to_string(devices.join(t).join("cpus")).ok().map(|v| (t, v.trim_end().to_owned())))
        .collect();
    Host { cpus, core_types, cpuinfo_mhz: Vec::new() }
}

/// The CPUs the calling thread may run on (`sched_getaffinity`), in
/// Linux's order; `None` when the call fails.
pub fn allowed() -> Option<Vec<u32>> {
    let set = rustix::thread::sched_getaffinity(None).ok()?;
    Some((0..rustix::thread::CpuSet::MAX_CPU).filter(|&i| set.is_set(i)).map(|i| i as u32).collect())
}

/// The host's processors `allowed` (from [`allowed`], which the caller
/// takes while its thread still has the process's affinity: this may run
/// much later, on any thread, D1072), read from [`CPU`] and [`DEVICES`].
pub fn read(allowed: &[u32]) -> Host {
    let mut host = read_at(Path::new(CPU), Path::new(DEVICES), allowed);
    if host.cpus.iter().any(|c| !c.attributes.iter().any(|(n, _)| n.starts_with("cpufreq/"))) {
        host.cpuinfo_mhz = parse_cpuinfo_mhz(&fs::read_to_string(CPUINFO).unwrap_or_default());
    }
    host
}

/// The processor's brand string (`cpuid` leaves 0x80000002 to 0x80000004),
/// zeros after it; all zeros for a processor without one.
pub fn brand() -> [u8; 48] {
    use core::arch::x86_64::__cpuid;
    let mut out = [0; 48];
    if __cpuid(0x8000_0000).eax < 0x8000_0004 {
        return out;
    }
    let words = (0x8000_0002u32..=0x8000_0004).map(__cpuid).flat_map(|r| [r.eax, r.ebx, r.ecx, r.edx]);
    for (to, word) in out.as_chunks_mut().0.iter_mut().zip(words) {
        *to = word.to_le_bytes();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_listed_attributes_caches_and_node_of_each_allowed_cpu() {
        let root = std::env::temp_dir().join(format!("minwine-cpu-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let cpu1 = root.join("cpu/cpu1");
        fs::create_dir_all(cpu1.join("topology")).unwrap();
        fs::create_dir_all(cpu1.join("cache/index0")).unwrap();
        fs::create_dir_all(cpu1.join("cache/index1")).unwrap();
        fs::create_dir_all(cpu1.join("node0")).unwrap();
        fs::create_dir_all(root.join("devices/cpu_core")).unwrap();
        fs::write(cpu1.join("topology/core_id"), "3\n").unwrap();
        fs::write(cpu1.join("topology/thread_siblings_list"), "1,9\n").unwrap();
        fs::write(cpu1.join("cache/index0/level"), "1\n").unwrap();
        fs::write(cpu1.join("cache/index0/size"), "48K\n").unwrap();
        fs::write(cpu1.join("cache/index1/level"), "2\n").unwrap();
        fs::write(root.join("devices/cpu_core/cpus"), "0-7\n").unwrap();
        let h = read_at(&root.join("cpu"), &root.join("devices"), &[1]);
        assert_eq!(
            h,
            Host {
                cpus: vec![Cpu {
                    id: 1,
                    attributes: vec![("topology/core_id", "3".to_owned()), ("node", "0".to_owned())],
                    caches: vec![
                        vec![("level", "1".to_owned()), ("size", "48K".to_owned())],
                        vec![("level", "2".to_owned())],
                    ],
                }],
                core_types: vec![("cpu_core", "0-7".to_owned())],
                cpuinfo_mhz: Vec::new(),
            }
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn reads_the_clock_rates_and_idle_states() {
        let root = std::env::temp_dir().join(format!("minwine-cpufreq-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let cpu0 = root.join("cpu0");
        fs::create_dir_all(cpu0.join("cpufreq")).unwrap();
        fs::create_dir_all(cpu0.join("acpi_cppc")).unwrap();
        for (i, name) in ["POLL", "C1", "C2"].iter().enumerate() {
            fs::create_dir_all(cpu0.join(format!("cpuidle/state{i}"))).unwrap();
            fs::write(cpu0.join(format!("cpuidle/state{i}/name")), format!("{name}\n")).unwrap();
        }
        fs::write(cpu0.join("acpi_cppc/nominal_freq"), "4700\n").unwrap();
        fs::write(cpu0.join("cpufreq/cpuinfo_max_freq"), "5271622\n").unwrap();
        let c = cpu(&root, 0);
        assert_eq!(
            c.attributes,
            vec![
                ("acpi_cppc/nominal_freq", "4700".to_owned()),
                ("cpufreq/cpuinfo_max_freq", "5271622".to_owned()),
                ("idle_states", "2".to_owned()),
            ]
        );
        fs::remove_dir_all(&root).unwrap();
        let text = "processor\t: 0\ncpu MHz\t\t: 2999.6\n\nprocessor\t: 1\ncpu MHz\t\t: 3000.4\n";
        assert_eq!(parse_cpuinfo_mhz(text), vec![(0, 3000), (1, 3000)]);
    }

    #[test]
    fn the_calling_thread_may_run_somewhere() {
        assert!(!allowed().unwrap().is_empty());
    }

    /// The CPUs read are the ones given, whichever the reading thread may
    /// run on (D1072).
    #[test]
    fn a_later_affinity_of_the_reading_thread_does_not_change_the_processors() {
        let all = allowed().unwrap();
        let ids = std::thread::scope(|s| {
            s.spawn(|| {
                let mut one = rustix::thread::CpuSet::new();
                one.set(all[0] as usize);
                rustix::thread::sched_setaffinity(None, &one).unwrap();
                assert_eq!(allowed().unwrap(), [all[0]]);
                read(&all).cpus.iter().map(|c| c.id).collect::<Vec<_>>()
            })
            .join()
            .unwrap()
        });
        assert_eq!(ids, all);
    }
}
