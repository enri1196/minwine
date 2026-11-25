//! The host's power supplies, as Linux lists them under
//! `/sys/class/power_supply` (D436): each supply's attribute files, read
//! and nothing else. `nt_layer::power` turns them into Windows' answer.

use std::fs;
use std::path::Path;

/// Where Linux lists the power supplies.
pub const POWER_SUPPLY: &str = "/sys/class/power_supply";

/// The attributes `nt_layer::power` reads; other files are not opened.
const ATTRIBUTES: [&str; 14] = [
    "type",
    "scope",
    "online",
    "present",
    "status",
    "capacity",
    "energy_now",
    "energy_full",
    "power_now",
    "charge_now",
    "charge_full",
    "current_now",
    "time_to_empty_now",
    "time_to_empty_avg",
];

/// One supply's attributes: (name, value without its line ending), for the
/// files of [`ATTRIBUTES`] that exist and read.
pub type Supply = Vec<(&'static str, String)>;

/// The supplies under `root` (sorted by directory name, so the answer does
/// not depend on directory order), or `None` when `root` cannot be listed.
pub fn supplies(root: &Path) -> Option<Vec<Supply>> {
    let mut dirs: Vec<_> = fs::read_dir(root).ok()?.filter_map(|e| e.ok().map(|e| e.path())).collect();
    dirs.sort();
    Some(
        dirs.iter()
            .map(|d| {
                ATTRIBUTES
                    .iter()
                    .filter_map(|&a| fs::read_to_string(d.join(a)).ok().map(|v| (a, v.trim_end().to_owned())))
                    .collect()
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_listed_attributes_of_each_supply() {
        let root = std::env::temp_dir().join(format!("minwine-power-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("BAT0")).unwrap();
        fs::create_dir_all(root.join("AC")).unwrap();
        fs::write(root.join("BAT0/type"), "Battery\n").unwrap();
        fs::write(root.join("BAT0/capacity"), "57\n").unwrap();
        fs::write(root.join("BAT0/serial_number"), "x\n").unwrap();
        fs::write(root.join("AC/type"), "Mains\n").unwrap();
        fs::write(root.join("AC/online"), "1\n").unwrap();
        let s = supplies(&root).unwrap();
        assert_eq!(
            s,
            vec![
                vec![("type", "Mains".to_owned()), ("online", "1".to_owned())],
                vec![("type", "Battery".to_owned()), ("capacity", "57".to_owned())],
            ]
        );
        assert!(supplies(&root.join("missing")).is_none());
        fs::remove_dir_all(&root).unwrap();
    }
}
