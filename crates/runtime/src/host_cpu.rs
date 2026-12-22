//! The host's processor layout for a process (D777) and for each child
//! process, read at the first query (D1060).

use std::sync::Arc;

use nt_layer::topology::{Source, Topology};
use sys::cpu::Host;

/// The host's layout. Call it at the process's start: the CPUs the process
/// may run on are the calling thread's now, as
/// [`crate::number_of_processors`] counts them, while the first query may
/// come from a thread with another affinity.
pub(crate) fn topology(log: Arc<dyn Fn(&str) + Send + Sync>) -> Source {
    source(sys::cpu::allowed(), sys::cpu::read, log)
}

/// The layout of `allowed`, which `read` (sysfs) describes at the first
/// query. A layout the host does not describe is logged; the line goes to
/// the diagnostics, as a query holds the NT-layer lock.
fn source(
    allowed: Option<Vec<u32>>,
    read: impl Fn(&[u32]) -> Host + Send + Sync + 'static,
    log: Arc<dyn Fn(&str) + Send + Sync>,
) -> Source {
    Source::new(move |n| {
        let host = allowed.as_deref().map(&read);
        let topology = Topology::from_host(host.as_ref(), n);
        if !topology.from_host {
            log(&format!(
                "restriction cpu-layout-count-only: sysfs does not describe the {n} processors; one core each, no \
                 caches"
            ));
        }
        topology
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use sys::cpu::Cpu;

    type Reads = Arc<Mutex<Vec<Vec<u32>>>>;
    type Lines = Arc<Mutex<Vec<String>>>;

    /// An NT layer of two processors with `allowed`, whose reads and log
    /// lines are recorded; `described`: sysfs has each CPU's core.
    fn layer(allowed: Option<Vec<u32>>, described: bool) -> (nt_layer::NtLayer, Reads, Lines) {
        let (reads, lines) = (Reads::default(), Lines::default());
        let (r, l) = (reads.clone(), lines.clone());
        let read = move |ids: &[u32]| {
            r.lock().unwrap().push(ids.to_vec());
            let attributes = |id: u32| match described {
                true => {
                    vec![("topology/physical_package_id", "0".to_owned()), ("topology/core_id", (id / 2).to_string())]
                }
                false => Vec::new(),
            };
            let cpus = ids.iter().map(|&id| Cpu { id, attributes: attributes(id), caches: Vec::new() }).collect();
            Host { cpus, ..Host::default() }
        };
        let log = Arc::new(move |m: &str| l.lock().unwrap().push(m.to_owned()));
        let sink = || Box::new(std::io::sink());
        let streams = nt_layer::Streams::new(Box::new(std::io::empty()), sink(), sink());
        let system = nt_layer::SystemInfo { number_of_processors: 2, physical_pages: 1 };
        let dir = std::env::temp_dir();
        let vfs = nt_layer::Vfs::new(&nt_layer::Roots { drive_c: &dir, system32: Some(&dir), work: Some(&dir) });
        let mut nt = nt_layer::NtLayer::new(streams, vfs.unwrap(), system);
        nt.set_topology_source(source(allowed, read, log));
        (nt, reads, lines)
    }

    #[test]
    fn sysfs_is_read_once_at_the_first_query_for_the_start_up_processors() {
        let (nt, reads, lines) = layer(Some(vec![4, 5]), true);
        assert!(reads.lock().unwrap().is_empty(), "nothing is read at start-up");
        assert!(nt.topology().from_host);
        assert_eq!(
            nt.topology().lps.iter().map(|l| (l.core, l.host)).collect::<Vec<_>>(),
            [(0, Some(4)), (0, Some(5))]
        );
        assert_eq!(*reads.lock().unwrap(), [vec![4, 5]]);
        assert!(lines.lock().unwrap().is_empty());
    }

    #[test]
    fn the_count_alone_is_logged_once_when_it_is_used() {
        for (allowed, described) in [(None, true), (Some(vec![0, 1]), false), (Some(vec![0]), true)] {
            let (nt, _, lines) = layer(allowed.clone(), described);
            assert!(lines.lock().unwrap().is_empty());
            for _ in 0..2 {
                assert!(!nt.topology().from_host);
                assert_eq!(nt.topology().count(), 2);
            }
            let lines = lines.lock().unwrap();
            assert_eq!(lines.len(), 1, "{allowed:?}");
            assert!(lines[0].starts_with("restriction cpu-layout-count-only: "), "{}", lines[0]);
        }
    }
}
