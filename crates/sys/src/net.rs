//! The host's network interfaces, as Linux lists them under
//! `/sys/class/net` (D737): each interface's `flags` and `type` files,
//! read and nothing else. `nt_layer::network` turns them into sensapi's
//! answer. No socket is opened and nothing is sent.

use std::fs;
use std::path::Path;

/// Where Linux lists the network interfaces.
pub const NET: &str = "/sys/class/net";

/// One interface: its `IFF_*` flags and its `ARPHRD_*` type, each `None`
/// when its file is missing or unreadable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Interface {
    pub name: String,
    pub flags: Option<u32>,
    pub kind: Option<u32>,
}

/// A `flags` file: `0x1003`.
fn hex(s: &str) -> Option<u32> {
    u32::from_str_radix(s.trim().strip_prefix("0x")?, 16).ok()
}

/// The interfaces under `root`, sorted by name, or `None` when `root`
/// cannot be listed.
pub fn interfaces(root: &Path) -> Option<Vec<Interface>> {
    let mut dirs: Vec<_> = fs::read_dir(root).ok()?.filter_map(|e| e.ok().map(|e| e.path())).collect();
    dirs.sort();
    Some(
        dirs.iter()
            .map(|d| Interface {
                name: d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                flags: fs::read_to_string(d.join("flags")).ok().as_deref().and_then(hex),
                kind: fs::read_to_string(d.join("type")).ok().and_then(|t| t.trim().parse().ok()),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_each_interfaces_flags_and_type() {
        let root = std::env::temp_dir().join(format!("minwine-net-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for d in ["lo", "eth0", "odd"] {
            fs::create_dir_all(root.join(d)).unwrap();
        }
        fs::write(root.join("lo/flags"), "0x9\n").unwrap();
        fs::write(root.join("lo/type"), "772\n").unwrap();
        fs::write(root.join("eth0/flags"), "0x1043\n").unwrap();
        fs::write(root.join("eth0/type"), "1\n").unwrap();
        fs::write(root.join("odd/flags"), "garbage\n").unwrap();
        let got = interfaces(&root).unwrap();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(
            got,
            vec![
                Interface { name: "eth0".into(), flags: Some(0x1043), kind: Some(1) },
                Interface { name: "lo".into(), flags: Some(0x9), kind: Some(772) },
                Interface { name: "odd".into(), flags: None, kind: None },
            ]
        );
        assert_eq!(interfaces(&root.join("missing")), None);
    }
}
