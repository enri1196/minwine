//! The host's monitors and graphics cards behind the compositor's outputs
//! (D825): which DRM connector shows each output, the monitor's EDID, and
//! which card is the display adapter.
//!
//! Windows knows each monitor as a Plug and Play device with its EDID, on
//! the adapter that drives it, and gives every adapter a LUID that its
//! Vulkan driver reports too. A Wayland client sees outputs only; the
//! kernel's DRM devices (`/sys/class/drm`, read-only) have the rest. An
//! output is matched to a connected connector by the connector's name in
//! the output's name (`DP-1` in smithay's "Contoso - Contoso 4K -
//! DP-1" or wlroots' "... (DP-1)"), else by the monitor name in its EDID;
//! an output nothing matches (a nested or headless compositor's) has no
//! EDID.
//!
//! `MINWINE_OUTPUT_CONNECTORS=OUTPUT=CONNECTOR,...` (a diagnostic for
//! headless runs) names the connector of an output whose name contains
//! OUTPUT, so a headless layout can stand for the host's.
//!
//! EDIDs can carry a serial number: they stay in memory, are never logged,
//! and only answer the guest's own read of its monitor's `EDID` value.

use display::edid::Edid;
use display::topology::Output;

/// The diagnostic's host variable.
pub const CONNECTORS_VAR: &str = "MINWINE_OUTPUT_CONNECTORS";

const DRM: &str = "/sys/class/drm";

/// A connected connector with a readable EDID.
#[derive(Clone, Debug)]
struct Connector {
    /// The card's DRM minor (`card1` is 1).
    card: u32,
    /// The connector's name without the card (`DP-1`).
    name: String,
    edid: Edid,
}

/// The connected connectors, by card then name.
fn connectors() -> Vec<Connector> {
    let Ok(dir) = std::fs::read_dir(DRM) else { return Vec::new() };
    let mut v: Vec<Connector> = dir
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().into_string().ok()?;
            let (card, name) = file.strip_prefix("card")?.split_once('-')?;
            let card: u32 = card.parse().ok()?;
            let path = e.path();
            let status = std::fs::read_to_string(path.join("status")).ok()?;
            if status.trim() != "connected" {
                return None;
            }
            let edid = Edid::parse(&std::fs::read(path.join("edid")).ok()?)?;
            Some(Connector { card, name: name.to_string(), edid })
        })
        .collect();
    v.sort_by(|a, b| (a.card, &a.name).cmp(&(b.card, &b.name)));
    v
}

/// A monitor device (D825): the connector it is on and its device
/// instance id, `DISPLAY\<model>\<instance>`.
///
/// Windows' instance part is the bus driver's (`5&2a4f1e6&0&UID4352` is a
/// typical one, inferred from published device listings, not observed in
/// a native run here): this one is `4&<card's PCI vendor and device
/// ids>&0&UID<4352 + the connector's index on its card>`, stable across
/// runs and free of anything private.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Monitor {
    pub connector: String,
    pub instance: String,
    pub edid: Edid,
}

/// The host's monitor devices, read once per process.
pub(crate) fn monitors() -> &'static [Monitor] {
    static MONITORS: std::sync::OnceLock<Vec<Monitor>> = std::sync::OnceLock::new();
    MONITORS.get_or_init(|| monitors_of(&connectors(), &cards()))
}

fn monitors_of(conns: &[Connector], cards: &[Card]) -> Vec<Monitor> {
    let mut out = Vec::new();
    for c in conns {
        let index = conns.iter().filter(|o| o.card == c.card && o.name < c.name).count() as u32;
        let ids =
            cards.iter().find(|k| k.minor == c.card).map_or(0, |k| u32::from(k.vendor) << 16 | u32::from(k.device));
        let instance = format!("DISPLAY\\{}\\4&{ids:x}&0&UID{}", c.edid.model_id(), 4352 + index);
        out.push(Monitor { connector: c.name.clone(), instance, edid: c.edid.clone() });
    }
    out
}

/// The monitors' in-memory `Device Parameters` keys, each with its `EDID`
/// (`REG_BINARY`).
pub(crate) fn registry_keys() -> Vec<nt_layer::registry::DeviceKey> {
    monitors()
        .iter()
        .map(|m| nt_layer::registry::DeviceKey {
            path: format!(r"Enum\{}\Device Parameters", m.instance),
            values: vec![("EDID".into(), nt_types::registry::value_type::BINARY, m.edid.bytes().to_vec())],
        })
        .collect()
}

/// The host's graphics cards as `platform` reads them, once per process,
/// with the NVIDIA driver's version (D845, D847); a test file's under
/// `MINWINE_TEST_GPUS`.
fn host_cards() -> &'static (Vec<platform::gpu::Card>, Option<String>) {
    static CARDS: std::sync::OnceLock<(Vec<platform::gpu::Card>, Option<String>)> = std::sync::OnceLock::new();
    CARDS.get_or_init(platform::gpu::host)
}

/// `card` as `gpu_driver` describes it.
fn driver_card<'a>(card: &'a platform::gpu::Card, nvidia_version: Option<&'a str>) -> gpu_driver::Card<'a> {
    gpu_driver::Card {
        vendor: card.vendor,
        device: card.device,
        subsys_vendor: card.subsys_vendor,
        subsys_device: card.subsys_device,
        revision: card.revision,
        class: card.class,
        bus: card.bus,
        slot: card.slot,
        function: card.function,
        kernel_driver: &card.driver,
        vram: card.vram,
        name: card.name.as_deref(),
        nvidia_version: (card.vendor == gpu_driver::NVIDIA).then_some(nvidia_version).flatten(),
    }
}

/// The display class keys (D845) of `cards`: one per card a driver of
/// minwine's describes, numbered from `0000` in adapter LUID order (D825,
/// the boot VGA card first: the compositor's primary output is not known
/// yet), each value of the prefix's override key for its vendor (D846)
/// replacing the one of its name. `overrides` gives a vendor's override
/// values.
pub(crate) fn class_keys(
    cards: &[platform::gpu::Card],
    nvidia_version: Option<&str>,
    mut overrides: impl FnMut(u16) -> Vec<(String, u32, Vec<u8>)>,
) -> Vec<nt_layer::registry::DeviceKey> {
    let luids: Vec<Card> = cards
        .iter()
        .map(|c| Card { minor: c.minor, vendor: c.vendor, device: c.device, boot_vga: c.boot_vga })
        .collect();
    let mut ordered: Vec<&platform::gpu::Card> = cards.iter().collect();
    ordered.sort_by_key(|c| luid_of(&luids, None, c.minor).unwrap_or(u64::MAX));
    let mut keys = Vec::new();
    for card in ordered {
        let values = gpu_driver::class_values(&driver_card(card, nvidia_version));
        if values.is_empty() {
            continue;
        }
        let mut values: Vec<(String, u32, Vec<u8>)> =
            values.into_iter().map(|(n, d)| (n.to_string(), d.reg_type(), d.bytes())).collect();
        for (name, ty, data) in overrides(card.vendor) {
            match values.iter_mut().find(|(n, ..)| n.eq_ignore_ascii_case(&name)) {
                Some(v) => *v = (v.0.clone(), ty, data),
                None => values.push((name, ty, data)),
            }
        }
        let mut path = String::new();
        let _ = gpu_driver::class_key(keys.len() as u32, &mut path);
        keys.push(nt_layer::registry::DeviceKey { path, values });
    }
    keys
}

/// NVIDIA's in-memory `Services\nvlddmkm\NGXCore` key (D1269): present only when an
/// NVIDIA card runs under NVIDIA's own driver, pointing NGX and Streamline
/// loaders at `C:\Windows\System32` where `_nvngx.dll` and `nvngx.dll` live.
/// None when `switch`, [`DLSS_VAR`]'s value, turns DLSS off.
pub(crate) fn ngx_keys(
    cards: &[platform::gpu::Card],
    nvidia_version: Option<&str>,
    switch: Option<&str>,
) -> Vec<nt_layer::registry::DeviceKey> {
    let has_nvidia =
        cards.iter().any(|c| c.vendor == gpu_driver::NVIDIA && driver_card(c, nvidia_version).has_driver());
    if !has_nvidia || turned_off(switch) {
        return Vec::new();
    }
    let sys32: Vec<u8> = r"C:\Windows\System32".encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    vec![nt_layer::registry::DeviceKey {
        path: gpu_driver::NVIDIA_NGX_KEY.to_string(),
        values: vec![
            ("FullPath".into(), nt_types::registry::value_type::SZ, sys32.clone()),
            ("NGXPath".into(), nt_types::registry::value_type::SZ, sys32),
        ],
    }]
}

/// The display adapters in adapter LUID order (D825, D849): each host card
/// with its LUID, `display` being the card that drives the primary
/// monitor (else the boot VGA card). The cards are `platform`'s, a test
/// file's under `MINWINE_TEST_GPUS`, as the class keys' are.
pub(crate) fn adapters(display: Option<u32>) -> Vec<(u64, &'static platform::gpu::Card)> {
    adapters_of(&host_cards().0, display)
}

fn adapters_of(cards: &[platform::gpu::Card], display: Option<u32>) -> Vec<(u64, &platform::gpu::Card)> {
    let luids: Vec<Card> = cards
        .iter()
        .map(|c| Card { minor: c.minor, vendor: c.vendor, device: c.device, boot_vga: c.boot_vga })
        .collect();
    let mut v: Vec<(u64, &platform::gpu::Card)> =
        cards.iter().filter_map(|c| luid_of(&luids, display, c.minor).map(|l| (l, c))).collect();
    v.sort_by_key(|(l, _)| *l);
    v
}

/// The vendor driver DLLs `cards` do not have, hidden from `System32`
/// (D848).
pub(crate) fn hidden_driver_files(cards: &[platform::gpu::Card], nvidia_version: Option<&str>) -> Vec<String> {
    let cards: Vec<gpu_driver::Card<'_>> = cards.iter().map(|c| driver_card(c, nvidia_version)).collect();
    gpu_driver::hidden_files(cards.iter()).map(str::to_string).collect()
}

/// The host variable that turns the FSR upgrade off for a run (D1021):
/// `0` or `off` hides AMD's FSR 4 provider from `System32`, so
/// `amdxc64.dll` answers no `IAmdExtFfxApi` and each game keeps its own FSR.
pub const FSR_UPGRADE_VAR: &str = "MINWINE_FSR_UPGRADE";

/// The provider's name when [`FSR_UPGRADE_VAR`]'s `value` turns the
/// upgrade off.
pub(crate) fn fsr_hidden(value: Option<&str>) -> Option<String> {
    turned_off(value).then(|| gpu_driver::AMD_FSR_PROVIDER.to_string())
}

/// Does a switch's `value` turn it off: `0` or `off`?
fn turned_off(value: Option<&str>) -> bool {
    matches!(value.map(str::trim), Some("0" | "off"))
}

/// The host variable that turns DLSS off for a run (D1269): `0` or `off`
/// hides NVIDIA's NGX and optical flow DLLs from `System32` and leaves out
/// the `NGXCore` key, so a game finds no DLSS. `nvapi64.dll` stays.
pub const DLSS_VAR: &str = "MINWINE_DLSS";

/// The DLLs hidden when [`DLSS_VAR`]'s `value` turns DLSS off.
pub(crate) fn dlss_hidden(value: Option<&str>) -> Vec<String> {
    if !turned_off(value) {
        return Vec::new();
    }
    let [ngx, ngx_client] = gpu_driver::NVIDIA_NGX_FILES;
    [gpu_driver::NVIDIA_OPTICAL_FLOW, ngx, ngx_client].map(str::to_string).to_vec()
}

/// The variable that tells DXVK NVAPI is there (`DXVK_ENABLE_NVAPI`, D856):
/// DXVK 3.2.1 then reports an NVIDIA card under NVIDIA's own driver with
/// its own vendor id instead of AMD's, as Windows does.
pub const DXVK_ENABLE_NVAPI: &str = "DXVK_ENABLE_NVAPI";

/// The guest environment variables `cards` call for (D856): DXVK's NVAPI
/// switch, `1` exactly when `nvapi64.dll` is present (D848's rule). The
/// program's own variables come after these and replace them.
pub(crate) fn driver_environment(cards: &[platform::gpu::Card], nvidia_version: Option<&str>) -> Vec<(String, String)> {
    let cards: Vec<gpu_driver::Card<'_>> = cards.iter().map(|c| driver_card(c, nvidia_version)).collect();
    let nvapi = gpu_driver::driver_files(cards.iter()).any(|f| f == "nvapi64.dll");
    if nvapi { vec![(DXVK_ENABLE_NVAPI.to_string(), "1".to_string())] } else { Vec::new() }
}

/// [`driver_environment`] of the host's cards (a test file's under
/// `MINWINE_TEST_GPUS`). `nvapi64.dll` needs an NVIDIA driver with a
/// version (D847), so without one the cards are not read (D1062).
pub(crate) fn host_driver_environment() -> Vec<(String, String)> {
    let test_file = std::env::var_os(platform::gpu::TEST_GPUS_VAR).is_some();
    if !test_file && platform::gpu::nvidia_version(std::path::Path::new("/")).is_none() {
        return Vec::new();
    }
    let (cards, nvidia_version) = host_cards();
    driver_environment(cards, nvidia_version.as_deref())
}

/// A process's view of the host's display devices: the monitors' and the
/// display adapters' in-memory keys (D825, D845) and the vendor driver
/// DLLs its cards make present (D848). Neither the host's devices nor the
/// prefix is read here, but at the first open that needs them (D1062).
pub(crate) fn set_up(nt: &mut nt_layer::NtLayer) {
    set_up_from(nt, host_cards);
}

fn set_up_from(nt: &mut nt_layer::NtLayer, host: fn() -> &'static (Vec<platform::gpu::Card>, Option<String>)) {
    nt.set_device_keys(move |registry| {
        let (cards, nvidia_version) = host();
        let mut keys = registry_keys();
        keys.extend(class_keys(cards, nvidia_version.as_deref(), |vendor| {
            let mut name = String::new();
            let _ = gpu_driver::override_name(vendor, &mut name);
            let mut path: Vec<&str> = gpu_driver::OVERRIDE_PARENT.to_vec();
            path.push(&name);
            registry.machine_values(&path)
        }));
        keys.extend(ngx_keys(cards, nvidia_version.as_deref(), std::env::var(DLSS_VAR).ok().as_deref()));
        keys
    });
    let candidates = gpu_driver::DRIVER_FILES.iter().map(|(_, f)| f.to_string()).collect();
    nt.hide_system32_files(candidates, move || {
        let (cards, nvidia_version) = host();
        let mut hidden = hidden_driver_files(cards, nvidia_version.as_deref());
        hidden.extend(fsr_hidden(std::env::var(FSR_UPGRADE_VAR).ok().as_deref()));
        hidden.extend(dlss_hidden(std::env::var(DLSS_VAR).ok().as_deref()));
        hidden
    });
}

/// The device instance id of a monitor without an EDID (a headless or
/// nested compositor's output): Windows names a monitor it cannot identify
/// `Default_Monitor` (inferred).
pub(crate) fn default_instance(device: u32) -> String {
    format!("DISPLAY\\Default_Monitor\\4&0&0&UID{}", 256 + device)
}

/// `DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY` of a DRM connector name; `OTHER`
/// (-1) when it tells nothing.
pub(crate) fn technology(connector: &str) -> u32 {
    let kind = connector.rsplit_once('-').map_or(connector, |(k, _)| k);
    match kind {
        "eDP" => 11,
        "DP" | "USB-C" => 10,
        "HDMI-A" | "HDMI-B" | "HDMI" => 5,
        "DVI-I" | "DVI-D" | "DVI-A" | "DVI" => 4,
        "VGA" => 0,
        "LVDS" => 6,
        _ => 0xFFFF_FFFF,
    }
}

/// The words of an output's name: separated by spaces and parentheses.
fn words(name: &str) -> impl Iterator<Item = &str> {
    name.split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == ',').filter(|w| !w.is_empty())
}

/// `MINWINE_OUTPUT_CONNECTORS`' pairs.
fn forced() -> Vec<(String, String)> {
    std::env::var(CONNECTORS_VAR)
        .unwrap_or_default()
        .split(',')
        .filter_map(|p| p.split_once('=').map(|(a, b)| (a.trim().to_string(), b.trim().to_string())))
        .filter(|(a, b)| !a.is_empty() && !b.is_empty())
        .collect()
}

/// Match `outs` to `conns`: each connector at most once.
fn matched(outs: &[Output], conns: &[Connector], forced: &[(String, String)]) -> Vec<Option<usize>> {
    let mut used = vec![false; conns.len()];
    let mut found = vec![None; outs.len()];
    let take = |found: &mut Vec<Option<usize>>, used: &mut Vec<bool>, test: &dyn Fn(&Output, &Connector) -> bool| {
        for (i, o) in outs.iter().enumerate() {
            if found[i].is_some() {
                continue;
            }
            let hits: Vec<usize> = (0..conns.len()).filter(|&j| !used[j] && test(o, &conns[j])).collect();
            if let [j] = hits[..] {
                found[i] = Some(j);
                used[j] = true;
            }
        }
    };
    take(&mut found, &mut used, &|o, c| {
        forced.iter().any(|(out, con)| o.name.contains(out.as_str()) && *con == c.name)
    });
    take(&mut found, &mut used, &|o, c| words(&o.name).any(|w| w == c.name));
    take(&mut found, &mut used, &|o, c| c.edid.name.as_ref().is_some_and(|n| o.name.contains(n.as_str())));
    found
}

/// Give each output its connector and EDID, when the host has them.
pub(crate) fn attach(outs: &mut [Output]) {
    let conns = connectors();
    if conns.is_empty() {
        return;
    }
    let found = matched(outs, &conns, &forced());
    for (o, m) in outs.iter_mut().zip(found) {
        if let Some(j) = m {
            o.connector = Some(conns[j].name.clone());
            o.edid = Some(conns[j].edid.clone());
        }
    }
}

/// A graphics card: its DRM minor and PCI ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Card {
    pub minor: u32,
    pub vendor: u16,
    pub device: u16,
    pub boot_vga: bool,
}

/// The host's cards, by minor.
pub(crate) fn cards() -> Vec<Card> {
    let Ok(dir) = std::fs::read_dir(DRM) else { return Vec::new() };
    let hex = |p: std::path::PathBuf| {
        std::fs::read_to_string(p).ok().and_then(|s| u16::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok())
    };
    let mut v: Vec<Card> = dir
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().into_string().ok()?;
            let minor: u32 = file.strip_prefix("card")?.parse().ok()?;
            let dev = e.path().join("device");
            Some(Card {
                minor,
                vendor: hex(dev.join("vendor"))?,
                device: hex(dev.join("device"))?,
                boot_vga: std::fs::read_to_string(dev.join("boot_vga")).is_ok_and(|s| s.trim() == "1"),
            })
        })
        .collect();
    v.sort_by_key(|c| c.minor);
    v
}

/// The card of the connector `name` (`DP-1`), among the connected ones.
pub(crate) fn card_of(connector: &str) -> Option<u32> {
    let Ok(dir) = std::fs::read_dir(DRM) else { return None };
    dir.flatten().find_map(|e| {
        let file = e.file_name().into_string().ok()?;
        let (card, name) = file.strip_prefix("card")?.split_once('-')?;
        (name == connector && std::fs::read_to_string(e.path().join("status")).ok()?.trim() == "connected")
            .then(|| card.parse().ok())
            .flatten()
    })
}

/// The adapter LUIDs (D825): the display adapter (`display`, the card that
/// drives the primary monitor, else the boot VGA card, else the first) has
/// `ADAPTER_LUID`, the other cards the next ones in minor order. The value
/// is the LUID of card `minor`, `None` for a card the host does not have.
pub(crate) fn luid_of(cards: &[Card], display: Option<u32>, minor: u32) -> Option<u64> {
    use nt_types::window::{ADAPTER_LUID, ADAPTER_LUIDS};
    let display = display
        .filter(|d| cards.iter().any(|c| c.minor == *d))
        .or_else(|| cards.iter().find(|c| c.boot_vga).map(|c| c.minor))
        .or_else(|| cards.first().map(|c| c.minor))?;
    if minor == display {
        return Some(ADAPTER_LUID);
    }
    let rest = cards.iter().filter(|c| c.minor != display).position(|c| c.minor == minor)?;
    (rest as u64 + 1 < ADAPTER_LUIDS).then_some(ADAPTER_LUID + rest as u64 + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use display::Rect;

    fn out(name: &str) -> Output {
        Output {
            key: 1,
            name: name.into(),
            logical: Rect::sized(0, 0, 10, 10),
            usable: Rect::sized(0, 0, 10, 10),
            pixels: (10, 10),
            scale_milli: 1000,
            refresh_mhz: 60_000,
            primary: false,
            compositor_primary: false,
            connector: None,
            edid: None,
        }
    }

    /// A minimal valid EDID named `name`.
    fn edid(name: &str) -> Edid {
        let mut b = vec![0u8; 128];
        b[..8].copy_from_slice(&[0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0]);
        b[8] = 0x04;
        b[9] = 0x21;
        b[72..77].copy_from_slice(&[0, 0, 0, 0xFC, 0]);
        for (i, c) in name.bytes().take(13).enumerate() {
            b[77 + i] = c;
        }
        let sum = b[..127].iter().fold(0u8, |a, &x| a.wrapping_add(x));
        b[127] = 0u8.wrapping_sub(sum);
        Edid::parse(&b).unwrap()
    }

    #[test]
    fn outputs_match_connectors_by_name_then_monitor_name() {
        let conns = vec![
            Connector { card: 1, name: "DP-1".into(), edid: edid("Contoso 4K") },
            Connector { card: 1, name: "DP-2".into(), edid: edid("UW34") },
            Connector { card: 0, name: "eDP-1".into(), edid: edid("Panel") },
        ];
        let outs = [
            out("Fabrikam UW34 (unnamed)"),
            out("Contoso - Contoso 4K - DP-1"),
            out("Headless output 1"),
            out("BOE 0x0BCA (eDP-1)"),
        ];
        assert_eq!(matched(&outs, &conns, &[]), [Some(1), Some(0), None, Some(2)]);
        // The diagnostic stands a headless output for a connector.
        let f = [("Headless output 1".to_string(), "DP-2".to_string())];
        let outs = [out("Headless output 1"), out("Headless output 2")];
        assert_eq!(matched(&outs, &conns, &f), [Some(1), None]);
    }

    #[test]
    fn monitor_instances_and_technologies() {
        let conns = vec![
            Connector { card: 1, name: "DP-2".into(), edid: edid("B") },
            Connector { card: 1, name: "DP-1".into(), edid: edid("A") },
        ];
        let cards = [Card { minor: 1, vendor: 0x1002, device: 0x7A11, boot_vga: true }];
        let m = monitors_of(&conns, &cards);
        assert_eq!(m[0].instance, r"DISPLAY\AAA0000\4&10027a11&0&UID4353");
        assert_eq!(m[1].instance, r"DISPLAY\AAA0000\4&10027a11&0&UID4352");
        assert_eq!(technology("DP-1"), 10);
        assert_eq!(technology("eDP-1"), 11);
        assert_eq!(technology("HDMI-A-1"), 5);
        assert_eq!(technology("HEADLESS-1"), 0xFFFF_FFFF);
    }

    fn gpu(minor: u32, vendor: u16, device: u16, boot_vga: bool, driver: &str) -> platform::gpu::Card {
        platform::gpu::Card {
            minor,
            vendor,
            device,
            revision: 0xC1,
            class: 0x03_0000,
            bus: minor as u8 + 3,
            driver: driver.into(),
            boot_vga,
            ..Default::default()
        }
    }

    #[test]
    fn class_keys_follow_the_adapter_luids_and_take_overrides() {
        let igpu = gpu(0, 0x1002, 0x16A5, false, "amdgpu");
        let dgpu = gpu(1, 0x1002, 0x7A11, true, "amdgpu");
        let intel = gpu(2, 0x8086, 0x56A0, false, "i915");
        let sz = |s: &str| s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        let keys = class_keys(&[igpu.clone(), dgpu, intel.clone()], None, |v| {
            assert_eq!(v, 0x1002);
            vec![("radeonsoftwareversion".into(), 1, sz("26.12.1")), ("Extra".into(), 4, vec![1, 0, 0, 0])]
        });
        let class = r"Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
        assert_eq!(keys.len(), 2, "the Intel card has no driver of minwine's");
        assert_eq!(keys[0].path, format!(r"{class}\0000"));
        assert_eq!(keys[1].path, format!(r"{class}\0001"));
        let value = |k: &nt_layer::registry::DeviceKey, n: &str| k.values.iter().find(|v| v.0 == n).cloned();
        let location = value(&keys[0], "LocationInformation").unwrap();
        assert_eq!(location.2, sz("PCI bus 4, device 0, function 0"), "the boot VGA card first");
        assert_eq!(value(&keys[0], "RadeonSoftwareVersion").unwrap().2, sz("26.12.1"), "overridden, its name kept");
        assert_eq!(value(&keys[1], "Extra").unwrap().1, 4, "added");
        assert_eq!(value(&keys[1], "DriverVersion").unwrap().2, sz("32.0.32029.2010"));
        assert_eq!(
            hidden_driver_files(&[igpu.clone(), intel.clone()], None),
            ["nvapi64.dll", "nvapi.dll", "nvofapi64.dll", "_nvngx.dll", "nvngx.dll"]
        );
        let nouveau = gpu(0, 0x10DE, 0x2704, true, "nouveau");
        assert_eq!(
            hidden_driver_files(std::slice::from_ref(&nouveau), Some("565.77")),
            [
                "atiadlxx.dll",
                "amdxc64.dll",
                "amdxcffx64.dll",
                "nvapi64.dll",
                "nvapi.dll",
                "nvofapi64.dll",
                "_nvngx.dll",
                "nvngx.dll"
            ]
        );
        let nvidia = gpu(0, 0x10DE, 0x2704, true, "nvidia");
        assert_eq!(
            hidden_driver_files(std::slice::from_ref(&nvidia), Some("565.77")),
            ["atiadlxx.dll", "amdxc64.dll", "amdxcffx64.dll"]
        );
        assert!(ngx_keys(std::slice::from_ref(&nouveau), Some("565.77"), None).is_empty());
        assert!(ngx_keys(&[igpu, intel], None, None).is_empty());
        // D1269: DLSS turned off for the run.
        for (value, off) in [(None, false), (Some("1"), false), (Some("0"), true), (Some(" off "), true)] {
            assert_eq!(ngx_keys(std::slice::from_ref(&nvidia), Some("565.77"), value).is_empty(), off, "{value:?}");
            let hidden: &[&str] = if off { &["nvofapi64.dll", "_nvngx.dll", "nvngx.dll"] } else { &[] };
            assert_eq!(dlss_hidden(value), hidden, "{value:?}");
        }
        let ngx = ngx_keys(std::slice::from_ref(&nvidia), Some("565.77"), None);
        assert_eq!(ngx.len(), 1);
        assert_eq!(ngx[0].path, gpu_driver::NVIDIA_NGX_KEY);
        assert_eq!(value(&ngx[0], "FullPath").unwrap().2, sz(r"C:\Windows\System32"));
        assert_eq!(value(&ngx[0], "NGXPath").unwrap().2, sz(r"C:\Windows\System32"));
        assert!(class_keys(&[nouveau], Some("565.77"), |_| Vec::new()).is_empty());
        let k = class_keys(&[nvidia], Some("565.77"), |_| Vec::new());
        assert_eq!(value(&k[0], "DriverVersion").unwrap().2, sz("32.0.15.6577"));
        // The NT layer computes the keys only for names it takes for one
        // (D1062): each key's own must be.
        for key in keys.iter().chain(&k).chain(&ngx) {
            assert!(nt_layer::registry::DeviceKey::may_name(&key.path), "{}", key.path);
        }
    }

    /// D1062: a monitor's key too, and every hidden file is a candidate.
    #[test]
    fn device_names_and_candidates_cover_what_is_served() {
        let conns = [Connector { card: 1, name: "DP-1".into(), edid: edid("A") }];
        let path = format!(r"Enum\{}\Device Parameters", monitors_of(&conns, &[])[0].instance);
        assert!(nt_layer::registry::DeviceKey::may_name(&path), "{path}");
        let candidate = |f: &String| gpu_driver::DRIVER_FILES.iter().any(|(_, c)| c == f);
        assert!(hidden_driver_files(&[], None).iter().all(candidate));
        assert!(fsr_hidden(Some("0")).iter().all(candidate));
    }

    /// D1062: setting a process up reads neither the cards nor the prefix.
    #[test]
    fn set_up_reads_no_card() {
        fn never() -> &'static (Vec<platform::gpu::Card>, Option<String>) {
            panic!("the cards were read at set-up")
        }
        let dir = std::env::temp_dir().join(format!("minwine-display-set-up-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let vfs = nt_layer::Vfs::new(&nt_layer::Roots { drive_c: &dir, system32: None, work: None }).unwrap();
        let system = nt_layer::SystemInfo {
            number_of_processors: 1,
            physical_pages: nt_layer::SystemInfo::DEFAULT_PHYSICAL_PAGES,
        };
        let mut nt = nt_layer::NtLayer::new(nt_layer::Streams::host(), vfs, system);
        set_up_from(&mut nt, never);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// D856: DXVK's NVAPI switch is set exactly when nvapi64.dll is present
    /// (D848): an NVIDIA card under NVIDIA's driver with a version, alone or
    /// beside an AMD card; not for AMD or Intel cards alone, nouveau, or
    /// NVIDIA's driver without a readable version.
    #[test]
    fn dxvk_learns_of_nvapi_only_where_nvapi64_is_present() {
        let amd = gpu(1, 0x1002, 0x7A11, true, "amdgpu");
        let intel = gpu(0, 0x8086, 0x56A0, true, "i915");
        let nvidia = gpu(2, 0x10DE, 0x2704, false, "nvidia");
        let nouveau = gpu(2, 0x10DE, 0x2704, false, "nouveau");
        let set = vec![(DXVK_ENABLE_NVAPI.to_string(), "1".to_string())];
        assert_eq!(driver_environment(std::slice::from_ref(&nvidia), Some("565.77")), set);
        assert_eq!(driver_environment(&[amd.clone(), nvidia.clone()], Some("565.77")), set);
        assert!(driver_environment(std::slice::from_ref(&amd), None).is_empty());
        assert!(driver_environment(&[intel.clone(), nouveau], Some("565.77")).is_empty());
        assert!(driver_environment(std::slice::from_ref(&nvidia), None).is_empty(), "no driver version");
        assert!(driver_environment(&[intel], None).is_empty());
        assert!(driver_environment(&[], None).is_empty());
        // The same rule as the hidden files.
        for (cards, v) in [(vec![amd.clone()], None), (vec![amd, nvidia], Some("565.77"))] {
            let hidden = hidden_driver_files(&cards, v).contains(&"nvapi64.dll".to_string());
            assert_eq!(driver_environment(&cards, v).is_empty(), hidden);
        }
    }

    /// D1021, D1022: the FSR provider is hidden on a host without an AMD
    /// card, and on any host when the run turns the upgrade off.
    #[test]
    fn the_fsr_provider_follows_the_card_and_the_switch() {
        let amd = [gpu(0, 0x1002, 0x7550, true, "amdgpu")];
        let nv = [gpu(0, 0x10DE, 0x2704, true, "nouveau")];
        let fsr = gpu_driver::AMD_FSR_PROVIDER;
        assert!(!hidden_driver_files(&amd, None).iter().any(|f| f == fsr));
        assert!(hidden_driver_files(&nv, None).iter().any(|f| f == fsr));
        for off in ["0", "off", " 0 "] {
            assert_eq!(fsr_hidden(Some(off)).as_deref(), Some(fsr), "{off:?}");
        }
        for on in [None, Some("1"), Some(""), Some("on"), Some("OFF")] {
            assert_eq!(fsr_hidden(on), None, "{on:?}");
        }
    }

    #[test]
    fn the_display_card_has_the_adapter_luid() {
        use nt_types::window::ADAPTER_LUID;
        let igpu = Card { minor: 0, vendor: 0x1002, device: 0x16A5, boot_vga: false };
        let dgpu = Card { minor: 1, vendor: 0x1002, device: 0x7A11, boot_vga: true };
        let cards = [igpu, dgpu];
        assert_eq!(luid_of(&cards, Some(1), 1), Some(ADAPTER_LUID));
        assert_eq!(luid_of(&cards, Some(1), 0), Some(ADAPTER_LUID + 1));
        // No monitor matched: the boot VGA card.
        assert_eq!(luid_of(&cards, None, 1), Some(ADAPTER_LUID));
        assert_eq!(luid_of(&cards, Some(0), 1), Some(ADAPTER_LUID + 1));
        assert_eq!(luid_of(&cards, None, 7), None);
    }

    #[test]
    fn adapters_are_listed_in_luid_order() {
        use nt_types::window::ADAPTER_LUID;
        let cards = [gpu(0, 0x1002, 0x16A5, false, "amdgpu"), gpu(1, 0x1002, 0x7A11, true, "amdgpu")];
        let order = |display| adapters_of(&cards, display).iter().map(|(l, c)| (*l, c.minor)).collect::<Vec<_>>();
        assert_eq!(order(None), [(ADAPTER_LUID, 1), (ADAPTER_LUID + 1, 0)], "the boot VGA card first");
        assert_eq!(order(Some(0)), [(ADAPTER_LUID, 0), (ADAPTER_LUID + 1, 1)], "the primary monitor's card first");
        assert!(adapters_of(&[], None).is_empty());
    }
}
