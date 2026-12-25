//! The host's graphics cards, read-only (M11, D845, D847): what a Windows
//! display driver's identity is built from. Every read is of sysfs or
//! procfs below `root` (`/` on the host, a faked tree in the tests); a
//! file that is absent or unreadable leaves its field empty. Nothing is
//! written (D226).

use std::path::{Path, PathBuf};

/// A graphics card: a DRM `cardN` with a PCI device.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Card {
    /// The DRM minor (`card1` is 1).
    pub minor: u32,
    pub vendor: u16,
    pub device: u16,
    pub subsys_vendor: u16,
    pub subsys_device: u16,
    pub revision: u8,
    /// The PCI class code (`0x030000`).
    pub class: u32,
    pub bus: u8,
    pub slot: u8,
    pub function: u8,
    /// The kernel driver bound to it (`amdgpu`, `nvidia`).
    pub driver: String,
    pub boot_vga: bool,
    /// Its dedicated memory in bytes: amdgpu's `mem_info_vram_total`.
    pub vram: Option<u64>,
    /// Its marketing name: libdrm's `amdgpu.ids` for AMD, the NVIDIA
    /// driver's `information` `Model` for NVIDIA.
    pub name: Option<String>,
    /// An AMD card's GPU family and external revision, as amdgpu reports
    /// them on its render node (`AMDGPU_INFO_DEV_INFO`, D1021).
    pub amdgpu: Option<(u32, u32)>,
}

fn read(p: &Path) -> Option<String> {
    std::fs::read_to_string(p).ok()
}

fn hex(p: &Path) -> Option<u32> {
    u32::from_str_radix(read(p)?.trim().trim_start_matches("0x"), 16).ok()
}

/// `0000:03:00.0` as (bus, slot, function).
fn pci_address(name: &str) -> Option<(u8, u8, u8)> {
    let (_domain, rest) = name.split_once(':')?;
    let (bus, rest) = rest.split_once(':')?;
    let (slot, function) = rest.split_once('.')?;
    Some((
        u8::from_str_radix(bus, 16).ok()?,
        u8::from_str_radix(slot, 16).ok()?,
        u8::from_str_radix(function, 16).ok()?,
    ))
}

/// The cards below `root`, by minor.
pub fn cards(root: &Path) -> Vec<Card> {
    let drm = root.join("sys/class/drm");
    let Ok(dir) = std::fs::read_dir(&drm) else { return Vec::new() };
    let mut v: Vec<Card> = dir
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().into_string().ok()?;
            let minor: u32 = file.strip_prefix("card")?.parse().ok()?;
            card(root, minor, &e.path().join("device"))
        })
        .collect();
    v.sort_by_key(|c| c.minor);
    v
}

fn card(root: &Path, minor: u32, dev: &Path) -> Option<Card> {
    let target = std::fs::canonicalize(dev).ok().or_else(|| std::fs::read_link(dev).ok())?;
    let address = target.file_name()?.to_str()?.to_string();
    let (bus, slot, function) = pci_address(&address)?;
    let link_name = |p: PathBuf| std::fs::read_link(p).ok()?.file_name()?.to_str().map(str::to_string);
    let mut c = Card {
        minor,
        vendor: hex(&dev.join("vendor"))? as u16,
        device: hex(&dev.join("device"))? as u16,
        subsys_vendor: hex(&dev.join("subsystem_vendor")).unwrap_or(0) as u16,
        subsys_device: hex(&dev.join("subsystem_device")).unwrap_or(0) as u16,
        revision: hex(&dev.join("revision")).unwrap_or(0) as u8,
        class: hex(&dev.join("class")).unwrap_or(0x03_0000),
        bus,
        slot,
        function,
        driver: link_name(dev.join("driver")).unwrap_or_default(),
        boot_vga: read(&dev.join("boot_vga")).is_some_and(|s| s.trim() == "1"),
        vram: read(&dev.join("mem_info_vram_total")).and_then(|s| s.trim().parse().ok()),
        name: None,
        amdgpu: None,
    };
    c.name = match c.vendor {
        0x1002 => amdgpu_name(root, c.device, c.revision),
        0x10DE => nvidia_model(root, &address),
        _ => None,
    };
    if c.driver == "amdgpu" {
        c.amdgpu =
            render_node(root, dev).and_then(|n| sys::amdgpu::dev_info(&n).ok()).map(|i| (i.family, i.external_rev));
    }
    Some(c)
}

/// The render node of the card at `dev`: `/dev/dri/renderDN` for the
/// `renderDN` its sysfs `drm` folder lists.
fn render_node(root: &Path, dev: &Path) -> Option<PathBuf> {
    let name =
        std::fs::read_dir(dev.join("drm")).ok()?.flatten().filter_map(|e| e.file_name().into_string().ok()).find(
            |n| n.strip_prefix("renderD").is_some_and(|m| !m.is_empty() && m.bytes().all(|b| b.is_ascii_digit())),
        )?;
    Some(root.join("dev/dri").join(name))
}

/// libdrm's name for an AMD card: `amdgpu.ids`' line `DEVICE,\tREV,\tNAME`.
fn amdgpu_name(root: &Path, device: u16, revision: u8) -> Option<String> {
    let text = read(&root.join("usr/share/libdrm/amdgpu.ids"))?;
    text.lines().find_map(|l| {
        let mut f = l.splitn(3, ',').map(str::trim);
        let (d, r, name) = (f.next()?, f.next()?, f.next()?);
        (u16::from_str_radix(d, 16).ok()? == device && u8::from_str_radix(r, 16).ok()? == revision && !name.is_empty())
            .then(|| name.to_string())
    })
}

/// The NVIDIA driver's `Model:` line for the GPU at `address`.
fn nvidia_model(root: &Path, address: &str) -> Option<String> {
    let text = read(&root.join("proc/driver/nvidia/gpus").join(address).join("information"))?;
    text.lines().find_map(|l| l.strip_prefix("Model:").map(|m| m.trim().to_string())).filter(|m| !m.is_empty())
}

/// The NVIDIA kernel driver's version (`565.77`): `/sys/module/nvidia/version`,
/// else the `Kernel Module` field of `/proc/driver/nvidia/version`.
pub fn nvidia_version(root: &Path) -> Option<String> {
    if let Some(v) = read(&root.join("sys/module/nvidia/version")).map(|s| s.trim().to_string())
        && !v.is_empty()
    {
        return Some(v);
    }
    let text = read(&root.join("proc/driver/nvidia/version"))?;
    let line = text.lines().find(|l| l.starts_with("NVRM version:"))?;
    // `... x86_64 Kernel Module  565.77  Wed Nov ...` (the proprietary
    // module) or `... Open Kernel Module for x86_64  565.77  Release ...`.
    let words: Vec<&str> = line.split_whitespace().collect();
    let at = words.windows(2).position(|w| w == ["Kernel", "Module"])?;
    words[at + 2..]
        .iter()
        .find(|w| w.contains('.') && w.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
        .map(|v| v.to_string())
}

/// Candidate directories below `root` where NVIDIA's Linux driver installs
/// its Windows PE NGX libraries (`_nvngx.dll`, `nvngx.dll`).
const NVIDIA_NGX_DIRS: [&str; 4] = [
    "usr/lib/nvidia/wine",
    "usr/lib64/nvidia/wine",
    "usr/lib/x86_64-linux-gnu/nvidia/wine",
    "run/opengl-driver/lib/nvidia/wine",
];

/// Directory holding the host NVIDIA driver's Windows PE NGX libraries
/// (`_nvngx.dll`), below `root` (`/` on the host, a faked tree in tests).
pub fn nvidia_ngx_dir(root: &Path) -> Option<PathBuf> {
    NVIDIA_NGX_DIRS.into_iter().map(|rel| root.join(rel)).find(|dir| dir.join("_nvngx.dll").is_file())
}

/// The test variable naming a file that stands for the host's cards
/// (tests only, as `MINWINE_TEST_GAMEPADS`): conformance cases describe an
/// AMD or NVIDIA host on any machine with it.
pub const TEST_GPUS_VAR: &str = "MINWINE_TEST_GPUS";

/// The host's cards and NVIDIA driver version: [`TEST_GPUS_VAR`]'s file
/// when the variable is set (no cards if it cannot be read or parsed),
/// else sysfs and procfs.
pub fn host() -> (Vec<Card>, Option<String>) {
    match std::env::var_os(TEST_GPUS_VAR) {
        Some(path) => std::fs::read_to_string(path).ok().and_then(|t| parse_test_file(&t).ok()).unwrap_or_default(),
        None => (cards(Path::new("/")), nvidia_version(Path::new("/"))),
    }
}

/// A test file: `#` comments, `nvidia-version 565.77`, and one line per
/// card, `card MINOR VENDOR DEVICE SUBSYS_VENDOR SUBSYS_DEVICE REVISION
/// CLASS BUS SLOT FUNCTION DRIVER BOOT_VGA VRAM NAME...`, the ids, class
/// and PCI address in hex, `BOOT_VGA` 0 or 1, `VRAM` in bytes or `-`, and
/// `NAME` the rest of the line (`-` for none). `amdgpu-info MINOR FAMILY
/// EXTERNAL_REV` (hex) gives the card of that minor amdgpu's family and
/// revision (D1021); it follows the card's line.
pub fn parse_test_file(text: &str) -> Result<(Vec<Card>, Option<String>), String> {
    let mut cards = Vec::new();
    let mut version = None;
    for (n, line) in text.lines().enumerate().map(|(i, l)| (i + 1, l.trim())) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let bad = |what: &str| format!("line {n}: {what}");
        let mut w = line.split_whitespace();
        match w.next() {
            Some("nvidia-version") => version = Some(w.next().ok_or_else(|| bad("no version"))?.to_string()),
            Some("card") => {
                let f: Vec<&str> = w.by_ref().take(13).collect();
                if f.len() != 13 {
                    return Err(bad("a card needs 14 fields"));
                }
                let hex = |i: usize| u32::from_str_radix(f[i], 16).map_err(|_| bad(f[i]));
                let name = line.splitn(15, char::is_whitespace).nth(14).map(str::trim).unwrap_or("-");
                cards.push(Card {
                    minor: f[0].parse().map_err(|_| bad(f[0]))?,
                    vendor: hex(1)? as u16,
                    device: hex(2)? as u16,
                    subsys_vendor: hex(3)? as u16,
                    subsys_device: hex(4)? as u16,
                    revision: hex(5)? as u8,
                    class: hex(6)?,
                    bus: hex(7)? as u8,
                    slot: hex(8)? as u8,
                    function: hex(9)? as u8,
                    driver: f[10].to_string(),
                    boot_vga: f[11] == "1",
                    vram: if f[12] == "-" { None } else { Some(f[12].parse().map_err(|_| bad(f[12]))?) },
                    name: (name != "-").then(|| name.to_string()),
                    amdgpu: None,
                });
            }
            Some("amdgpu-info") => {
                let f: Vec<&str> = w.collect();
                let [minor, family, rev] = f[..] else {
                    return Err(bad("amdgpu-info needs MINOR FAMILY EXTERNAL_REV"));
                };
                let minor: u32 = minor.parse().map_err(|_| bad(minor))?;
                let hex = |v: &str| u32::from_str_radix(v, 16).map_err(|_| bad(v));
                let (family, rev) = (hex(family)?, hex(rev)?);
                let card =
                    cards.iter_mut().find(|c: &&mut Card| c.minor == minor).ok_or_else(|| bad("no such card"))?;
                card.amdgpu = Some((family, rev));
            }
            Some(other) => return Err(bad(other)),
            None => {}
        }
    }
    cards.sort_by_key(|c| c.minor);
    Ok((cards, version))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_test_file_stands_for_the_host() {
        let text = "# an AMD and an NVIDIA card\n\
                    card 1 1002 7a11 1002 0b36 c1 30000 a 0 0 amdgpu 1 12868124672 AMD Radeon Test GPU\n\
                    card 0 10de 2704 10de 1234 a1 30000 1 0 0 nvidia 0 - -\n\
                    nvidia-version 565.77\n";
        let (c, v) = parse_test_file(text).unwrap();
        assert_eq!(v.as_deref(), Some("565.77"));
        assert_eq!((c[0].minor, c[0].vendor, c[0].name.as_deref(), c[0].vram), (0, 0x10DE, None, None));
        assert_eq!(
            (c[1].subsys_vendor, c[1].subsys_device, c[1].revision, c[1].class),
            (0x1002, 0x0B36, 0xC1, 0x03_0000)
        );
        assert_eq!((c[1].bus, c[1].driver.as_str(), c[1].boot_vga), (0x0A, "amdgpu", true));
        assert_eq!(c[1].name.as_deref(), Some("AMD Radeon Test GPU"));
        assert_eq!(c[1].vram, Some(12_868_124_672));
        for bad in [
            "card 1 1002",
            "card x 1002 7a11 0 0 0 0 0 0 0 a 0 - -",
            "gpu 1",
            "nvidia-version",
            "card 1 zz 7a11 0 0 0 0 0 0 0 a 0 - -",
        ] {
            assert!(parse_test_file(bad).is_err(), "{bad}");
        }
        assert_eq!(parse_test_file("").unwrap(), (Vec::new(), None));
        // D1021: amdgpu's family and revision of a card listed before.
        let (c, _) = parse_test_file(&format!("{text}amdgpu-info 1 98 51\n")).unwrap();
        assert_eq!((c[0].amdgpu, c[1].amdgpu), (None, Some((0x98, 0x51))));
        for bad in [
            "amdgpu-info 1 98 51",
            "card 1 1002 7a11 0 0 0 0 0 0 0 a 0 - -\namdgpu-info 1 98",
            "card 1 1002 7a11 0 0 0 0 0 0 0 a 0 - -\namdgpu-info 1 zz 51",
        ] {
            assert!(parse_test_file(bad).is_err(), "{bad}");
        }
    }

    /// A faked host tree with one card at `address`.
    fn fake(root: &Path, minor: u32, address: &str, files: &[(&str, &str)], driver: &str) {
        let dev = root.join("sys/devices/pci0000:00").join(address);
        fs::create_dir_all(&dev).unwrap();
        for (n, v) in files {
            fs::write(dev.join(n), v).unwrap();
        }
        let drivers = root.join("sys/bus/pci/drivers").join(driver);
        fs::create_dir_all(&drivers).unwrap();
        std::os::unix::fs::symlink(&drivers, dev.join("driver")).unwrap();
        let card = root.join("sys/class/drm").join(format!("card{minor}"));
        fs::create_dir_all(&card).unwrap();
        std::os::unix::fs::symlink(&dev, card.join("device")).unwrap();
    }

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("minwine-gpu-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn amd_cards_are_read_with_their_names() {
        let root = tmp("amd");
        let amd = [
            ("vendor", "0x1002\n"),
            ("device", "0x7a11\n"),
            ("subsystem_vendor", "0x1002\n"),
            ("subsystem_device", "0x0b36\n"),
            ("revision", "0xc1\n"),
            ("class", "0x030000\n"),
            ("boot_vga", "1\n"),
            ("mem_info_vram_total", "12868124672\n"),
        ];
        fake(&root, 1, "0000:0a:00.0", &amd, "amdgpu");
        let igpu = [("vendor", "0x1002"), ("device", "0x16a5"), ("revision", "0xd4"), ("boot_vga", "0")];
        fake(&root, 0, "0000:31:00.0", &igpu, "amdgpu");
        fs::create_dir_all(root.join("usr/share/libdrm")).unwrap();
        fs::write(
            root.join("usr/share/libdrm/amdgpu.ids"),
            "# list\n1.0.0\n7A11,\tC1,\tAMD Radeon Test GPU\n7A11,\tC3,\tAMD Radeon Test GPU Lite\n",
        )
        .unwrap();
        let c = cards(&root);
        assert_eq!(c.len(), 2);
        assert_eq!((c[0].minor, c[0].device, c[0].bus, c[0].name.as_deref()), (0, 0x16A5, 0x31, None));
        assert_eq!(c[0].vram, None);
        let d = &c[1];
        assert_eq!(
            (d.vendor, d.device, d.subsys_vendor, d.subsys_device, d.revision),
            (0x1002, 0x7A11, 0x1002, 0x0B36, 0xC1)
        );
        assert_eq!((d.bus, d.slot, d.function, d.class), (0x0A, 0, 0, 0x03_0000));
        assert_eq!((d.driver.as_str(), d.boot_vga, d.vram), ("amdgpu", true, Some(12_868_124_672)));
        assert_eq!(d.name.as_deref(), Some("AMD Radeon Test GPU"));
        assert_eq!(nvidia_version(&root), None);
        let _ = fs::remove_dir_all(&root);
    }

    /// D1021: an amdgpu card's render node is the `renderDN` its sysfs
    /// `drm` folder lists; a faked node answers no family.
    #[test]
    fn an_amd_card_s_render_node() {
        let root = tmp("render");
        fake(&root, 1, "0000:0a:00.0", &[("vendor", "0x1002"), ("device", "0x7550")], "amdgpu");
        let dev = root.join("sys/devices/pci0000:00/0000:0a:00.0");
        fs::create_dir_all(dev.join("drm/card1")).unwrap();
        assert_eq!(render_node(&root, &dev), None);
        fs::create_dir_all(dev.join("drm/renderD129")).unwrap();
        assert_eq!(render_node(&root, &dev), Some(root.join("dev/dri/renderD129")));
        assert_eq!(cards(&root)[0].amdgpu, None, "no amdgpu behind a faked node");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn nvidia_cards_and_the_driver_version() {
        let root = tmp("nvidia");
        fake(&root, 0, "0000:01:00.0", &[("vendor", "0x10de"), ("device", "0x2704")], "nvidia");
        let info = root.join("proc/driver/nvidia/gpus/0000:01:00.0");
        fs::create_dir_all(&info).unwrap();
        fs::write(info.join("information"), "Model: \t\t NVIDIA GeForce RTX 4080\nIRQ:   \t\t 140\n").unwrap();
        fs::write(
            root.join("proc/driver/nvidia/version"),
            "NVRM version: NVIDIA UNIX Open Kernel Module for x86_64  565.77  Release Build  (dvs-builder@U16-I3-B03-4-3)  Wed Nov 27 23:33:08 UTC 2024\nGCC version:  gcc version 14.2.1\n",
        )
        .unwrap();
        let c = cards(&root);
        assert_eq!((c[0].vendor, c[0].driver.as_str()), (0x10DE, "nvidia"));
        assert_eq!(c[0].name.as_deref(), Some("NVIDIA GeForce RTX 4080"));
        assert_eq!(nvidia_version(&root).as_deref(), Some("565.77"), "from procfs");
        fs::create_dir_all(root.join("sys/module/nvidia")).unwrap();
        fs::write(root.join("sys/module/nvidia/version"), "570.124.04\n").unwrap();
        assert_eq!(nvidia_version(&root).as_deref(), Some("570.124.04"), "sysfs first");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn nvidia_ngx_dir_finds_driver_wine_folder() {
        let root = tmp("ngx");
        assert_eq!(nvidia_ngx_dir(&root), None);
        let dir = root.join("usr/lib/nvidia/wine");
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(nvidia_ngx_dir(&root), None, "directory without _nvngx.dll is skipped");
        fs::write(dir.join("_nvngx.dll"), b"MZ").unwrap();
        assert_eq!(nvidia_ngx_dir(&root), Some(dir));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_card_without_ids_or_address_is_left_out() {
        let root = tmp("bad");
        fake(&root, 0, "not-an-address", &[("vendor", "0x1002"), ("device", "0x7a11")], "amdgpu");
        fake(&root, 1, "0000:05:00.0", &[("vendor", "zz")], "amdgpu");
        fs::create_dir_all(root.join("sys/class/drm/card1-DP-1")).unwrap();
        fs::create_dir_all(root.join("sys/class/drm/renderD128")).unwrap();
        assert!(cards(&root).is_empty());
        assert!(cards(&root.join("absent")).is_empty());
        assert_eq!(pci_address("0000:0e:1f.7"), Some((0x0E, 0x1F, 7)));
        let _ = fs::remove_dir_all(&root);
    }
}
