//! Whether the host can have a hardware Vulkan driver, from files alone
//! (D1087): OpenGL's default driver depends on it. Read-only (D226), and no
//! Vulkan instance or library is involved, so it costs a start nothing to
//! speak of. It says no only when the files say so; a driver that is installed
//! but does not work is not seen here.
//!
//! The manifests are searched as the Khronos loader searches them
//! (`loader.c`, 1.4.370), which minwine's Vulkan uses in this process's
//! environment. Not followed: the loader's settings file, its
//! `VK_LOADER_DRIVERS_SELECT` and `_DISABLE` filters, and a loader built with
//! other folders than the usual `/etc` and `/usr/share`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Libraries of Vulkan drivers that draw on the processor, as a manifest's
/// `library_path` has them: Mesa's lavapipe and SwiftShader.
const SOFTWARE: [&str; 2] = ["vulkan_lvp", "vk_swiftshader"];

/// Why this host has no hardware Vulkan driver, or `None` when it may have one.
pub fn software_only() -> Option<&'static str> {
    without_hardware(Path::new("/"), &|name| std::env::var_os(name))
}

/// [`software_only`] of the host tree `root` in the environment `env`.
fn without_hardware(root: &Path, env: &dyn Fn(&str) -> Option<OsString>) -> Option<&'static str> {
    if !has_gpu_node(root) {
        return Some("no graphics card in /dev/dri");
    }
    let manifests = manifests(root, env);
    let software = |text: &String| SOFTWARE.iter().any(|name| text.contains(name));
    if manifests.is_empty() {
        Some("no Vulkan driver is installed")
    } else if manifests.iter().all(software) {
        Some("its only Vulkan driver is a software one")
    } else {
        None
    }
}

/// A DRM render node, or the NVIDIA driver's control node: its Vulkan driver
/// opens that one, and the render node is another module's (`nvidia-drm`).
fn has_gpu_node(root: &Path) -> bool {
    let dri = std::fs::read_dir(root.join("dev/dri"));
    dri.is_ok_and(|d| d.flatten().any(|e| e.file_name().to_string_lossy().starts_with("renderD")))
        || root.join("dev/nvidiactl").exists()
}

/// The texts of the driver manifests the Khronos loader would read. A file
/// that cannot be read is no driver to the loader either.
fn manifests(root: &Path, env: &dyn Fn(&str) -> Option<OsString>) -> Vec<String> {
    let mut texts = Vec::new();
    for path in search(env) {
        let path = path.strip_prefix("/").map(|p| root.join(p)).unwrap_or(path);
        if path.extension().is_some_and(|e| e == "json") {
            texts.extend(std::fs::read_to_string(&path));
        } else if let Ok(dir) = std::fs::read_dir(&path) {
            let files = dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json"));
            texts.extend(files.filter_map(|p| std::fs::read_to_string(p).ok()));
        }
    }
    texts
}

/// The manifests and folders of manifests the loader looks at: those of
/// `VK_DRIVER_FILES`, or of its older name, alone when it is set, even to
/// nothing; else the additional ones and the standard folders.
fn search(env: &dyn Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let split =
        |v: OsString| -> Vec<PathBuf> { std::env::split_paths(&v).filter(|p| !p.as_os_str().is_empty()).collect() };
    if let Some(only) = env("VK_DRIVER_FILES").or_else(|| env("VK_ICD_FILENAMES")) {
        return split(only);
    }
    let set = |name: &str| env(name).filter(|v| !v.is_empty());
    let home = |xdg: &str, below: &str| {
        set(xdg).map(PathBuf::from).or_else(|| set("HOME").map(|h| PathBuf::from(h).join(below)))
    };
    let mut roots = Vec::new();
    roots.extend(home("XDG_CONFIG_HOME", ".config"));
    roots.extend(split(set("XDG_CONFIG_DIRS").unwrap_or_else(|| "/etc/xdg".into())));
    roots.push("/etc".into());
    roots.extend(home("XDG_DATA_HOME", ".local/share"));
    roots.extend(split(set("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into())));
    let mut out = env("VK_ADD_DRIVER_FILES").map(split).unwrap_or_default();
    out.extend(roots.iter().map(|r| r.join("vulkan/icd.d")));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A faked host tree, removed at the end.
    struct Host(PathBuf);

    impl Host {
        fn new(tag: &str) -> Host {
            let root = std::env::temp_dir().join(format!("minwine-vulkan-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            Host(root)
        }

        fn file(&self, path: &str, text: &str) {
            let path = self.0.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        fn driver(&self, path: &str, library: &str) {
            self.file(path, &format!(r#"{{"ICD": {{"library_path": "{library}"}}, "file_format_version": "1.0.1"}}"#));
        }

        fn why(&self, env: &[(&str, &str)]) -> Option<&'static str> {
            without_hardware(&self.0, &|name| env.iter().find(|(n, _)| *n == name).map(|(_, v)| v.into()))
        }
    }

    impl Drop for Host {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const NONE: Option<&str> = Some("no Vulkan driver is installed");
    const SOFT: Option<&str> = Some("its only Vulkan driver is a software one");

    #[test]
    fn a_host_without_a_card_or_a_hardware_driver_is_software_only() {
        let h = Host::new("host");
        h.driver("usr/share/vulkan/icd.d/radeon_icd.json", "libvulkan_radeon.so");
        assert_eq!(h.why(&[]), Some("no graphics card in /dev/dri"));
        h.file("dev/dri/card0", "");
        assert_eq!(h.why(&[]), Some("no graphics card in /dev/dri"), "a display controller alone");
        h.file("dev/dri/renderD128", "");
        assert_eq!(h.why(&[]), None);
        // Beside a software driver, whatever its manifest is called.
        h.driver("usr/share/vulkan/icd.d/a.json", "/usr/lib/libvulkan_lvp.so");
        assert_eq!(h.why(&[]), None);
        std::fs::remove_file(h.0.join("usr/share/vulkan/icd.d/radeon_icd.json")).unwrap();
        assert_eq!(h.why(&[]), SOFT);
        std::fs::remove_file(h.0.join("usr/share/vulkan/icd.d/a.json")).unwrap();
        h.file("usr/share/vulkan/icd.d/readme.txt", "libvulkan_radeon.so");
        assert_eq!(h.why(&[]), NONE);
    }

    #[test]
    fn the_nvidia_driver_s_own_node_is_a_card() {
        let h = Host::new("nvidia");
        h.file("dev/nvidiactl", "");
        h.driver("etc/vulkan/icd.d/nvidia_icd.json", "libGLX_nvidia.so.0");
        assert_eq!(h.why(&[]), None);
    }

    /// The loader's search: `VK_DRIVER_FILES` alone when set, its older name
    /// after it, and the XDG folders otherwise.
    #[test]
    fn the_loader_s_variables_decide_which_manifests_count() {
        let h = Host::new("env");
        h.file("dev/dri/renderD128", "");
        h.driver("usr/share/vulkan/icd.d/radeon_icd.json", "libvulkan_radeon.so");
        h.driver("usr/share/vulkan/icd.d/lvp_icd.json", "libvulkan_lvp.so");
        h.driver("opt/x/vulkan/icd.d/intel_icd.json", "libvulkan_intel.so");
        let (radeon, lvp) = ("/usr/share/vulkan/icd.d/radeon_icd.json", "/usr/share/vulkan/icd.d/lvp_icd.json");
        for name in ["VK_DRIVER_FILES", "VK_ICD_FILENAMES"] {
            assert_eq!(h.why(&[(name, lvp)]), SOFT, "{name}");
            assert_eq!(h.why(&[(name, radeon)]), None, "{name}");
            assert_eq!(h.why(&[(name, &format!("{lvp}:{radeon}"))]), None, "{name}");
            assert_eq!(h.why(&[(name, "/usr/share/vulkan/icd.d")]), None, "{name}: a folder");
            assert_eq!(h.why(&[(name, "/nowhere.json")]), NONE, "{name}");
            assert_eq!(h.why(&[(name, "")]), NONE, "{name}: set to nothing");
        }
        assert_eq!(h.why(&[("VK_DRIVER_FILES", lvp), ("VK_ICD_FILENAMES", radeon)]), SOFT);
        // The additional files do not add to an override.
        assert_eq!(h.why(&[("VK_DRIVER_FILES", lvp), ("VK_ADD_DRIVER_FILES", radeon)]), SOFT);
        // Without an override: the XDG folders, an empty value as none.
        assert_eq!(h.why(&[("XDG_DATA_DIRS", "/nowhere")]), NONE);
        assert_eq!(h.why(&[("XDG_DATA_DIRS", "/nowhere:/opt/x")]), None);
        assert_eq!(h.why(&[("XDG_DATA_DIRS", "")]), None);
        assert_eq!(h.why(&[("XDG_DATA_DIRS", "/nowhere"), ("VK_ADD_DRIVER_FILES", lvp)]), SOFT);
        h.driver("home/u/.local/share/vulkan/icd.d/own.json", "libvulkan_radeon.so");
        assert_eq!(h.why(&[("XDG_DATA_DIRS", "/nowhere"), ("HOME", "/home/u")]), None);
        assert_eq!(h.why(&[("XDG_DATA_DIRS", "/nowhere"), ("HOME", "/home/u"), ("XDG_DATA_HOME", "/n")]), NONE);
    }
}
