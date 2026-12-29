//! `xtask/deps.toml` (D1083): the pins of the archives xtask downloads, and
//! the hashes of the DLLs and licences taken from them.

use std::path::{Component, Path, PathBuf};

use serde::Deserialize;

use crate::util::{self, Result};

/// The pins file, from the repository's root.
const DEPS: &str = "xtask/deps.toml";

/// Every pinned dependency. Each is a field, so a file without one does not
/// parse.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Deps {
    pub cmake: Prebuilt,
    pub sdl3: Built,
    pub faudio: Built,
    pub dxvk: Dxvk,
    pub vkd3d_proton: Vkd3dProton,
    pub dxvk_nvapi: DxvkNvapi,
    pub mesa: Mesa,
    pub wine_mono: WineMono,
    pub ffmpeg: Built,
    pub nasm: Built,
    pub win32_messages: Texts,
    pub unicode_text: Texts,
}

/// A pinned archive: where it comes from, its hash, and where it is unpacked.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    pub name: String,
    pub version: String,
    pub url: String,
    pub sha256: String,
    /// The file's name in `target/downloads`.
    pub file: String,
    pub unpack_dir: String,
    /// Path inside `unpack_dir` that must exist after extraction.
    pub check_path: String,
}

/// A dependency used as its archive has it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prebuilt {
    pub archive: Pin,
}

/// A dependency xtask builds and installs into `prefix`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Built {
    pub archive: Pin,
    pub prefix: String,
}

/// A file and its SHA-256.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinnedFile {
    pub name: String,
    pub sha256: String,
}

/// DXVK: the DLLs staged from `dll_dir`, and the vendored licence files.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dxvk {
    pub archive: Pin,
    /// The archive's folder of 64-bit DLLs, under its `unpack_dir`.
    pub dll_dir: String,
    pub dlls: Vec<PinnedFile>,
    /// The archive's folder of 32-bit DLLs, and those staged (D1170).
    pub dll32_dir: String,
    pub dlls32: Vec<PinnedFile>,
    pub licenses: Vec<PinnedFile>,
}

/// vkd3d-proton: the 64-bit DLLs alone (D1155), with the commit of its tag.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vkd3dProton {
    pub archive: Pin,
    pub commit: String,
    pub dll_dir: String,
    pub dlls: Vec<PinnedFile>,
    pub licenses: Vec<PinnedFile>,
}

/// DXVK-NVAPI: as [`Dxvk`], with upstream's test program in `dll_dir`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DxvkNvapi {
    pub archive: Pin,
    pub dll_dir: String,
    pub dlls: Vec<PinnedFile>,
    pub dll32_dir: String,
    pub dlls32: Vec<PinnedFile>,
    pub licenses: Vec<PinnedFile>,
    pub tests: PinnedFile,
}

/// Mesa's OpenGL DLLs, 64-bit and 32-bit (D1149): as [`Dxvk`].
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mesa {
    pub archive: Pin,
    pub dll_dir: String,
    pub dlls: Vec<PinnedFile>,
    pub dll32_dir: String,
    pub dlls32: Vec<PinnedFile>,
    pub licenses: Vec<PinnedFile>,
}

/// Wine Mono (D1620): the archive's files but `exclude`, all of them pinned by
/// one hash (`mono::unlike`), with the commit of its tag.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WineMono {
    pub archive: Pin,
    pub commit: String,
    /// Paths from the archive's top folder.
    pub exclude: Vec<String>,
    pub tree_sha256: String,
    pub licenses: Vec<PinnedFile>,
}

/// Published texts that a table in the repository is generated from (D1115,
/// D1116): each file is `base` and its `name`, a path. The vendored licence
/// files are in `docs/third-party/<entry>/`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Texts {
    pub base: String,
    pub files: Vec<PinnedFile>,
    pub licenses: Vec<PinnedFile>,
}

impl Pin {
    /// The name and version, `DXVK 3.2.1`.
    pub fn label(&self) -> String {
        format!("{} {}", self.name, self.version)
    }

    /// The top folder of a source archive, under `unpack_dir`: where its
    /// `check_path` file is.
    pub fn source_dir(&self) -> &Path {
        Path::new(&self.check_path).parent().unwrap_or(Path::new(""))
    }

    /// The unpacked source tree in the checkout `root`.
    pub fn source(&self, root: &Path) -> PathBuf {
        root.join(&self.unpack_dir).join(self.source_dir())
    }
}

/// Read and check the pins of the checkout `root`.
pub fn load(root: &Path) -> Result<Deps> {
    parse(&util::read(&root.join(DEPS))?)
}

fn parse(text: &str) -> Result<Deps> {
    let deps: Deps = toml::from_str(text).map_err(|e| format!("{DEPS}: {e}"))?;
    deps.check().map_err(|e| format!("{DEPS}: {e}"))?;
    Ok(deps)
}

impl Deps {
    /// Every archive, under its table's name.
    fn archives(&self) -> [(&'static str, &Pin); 10] {
        [
            ("cmake", &self.cmake.archive),
            ("sdl3", &self.sdl3.archive),
            ("faudio", &self.faudio.archive),
            ("dxvk", &self.dxvk.archive),
            ("vkd3d-proton", &self.vkd3d_proton.archive),
            ("dxvk-nvapi", &self.dxvk_nvapi.archive),
            ("mesa", &self.mesa.archive),
            ("wine-mono", &self.wine_mono.archive),
            ("ffmpeg", &self.ffmpeg.archive),
            ("nasm", &self.nasm.archive),
        ]
    }

    /// What the types do not say: the form of each URL, hash, path and name.
    fn check(&self) -> Result<()> {
        for (entry, a) in self.archives() {
            let at = |key: &str| format!("[{entry}.archive] {key}");
            for (key, value) in [("name", &a.name), ("version", &a.version)] {
                if value.trim().is_empty() {
                    return Err(format!("{}: is empty", at(key)));
                }
            }
            if !a.url.starts_with("https://") || a.url.contains(char::is_whitespace) {
                return Err(format!("{}: {:?} is not an https URL", at("url"), a.url));
            }
            hash(&at("sha256"), &a.sha256, 64)?;
            file_name(&at("file"), &a.file)?;
            relative(&at("unpack_dir"), &a.unpack_dir)?;
            relative(&at("check_path"), &a.check_path)?;
        }
        for (entry, built) in
            [("sdl3", &self.sdl3), ("faudio", &self.faudio), ("ffmpeg", &self.ffmpeg), ("nasm", &self.nasm)]
        {
            relative(&format!("[{entry}] prefix"), &built.prefix)?;
        }
        let (d, v, n, m) = (&self.dxvk, &self.vkd3d_proton, &self.dxvk_nvapi, &self.mesa);
        for (entry, dll_dir, dlls, licenses) in [
            ("dxvk", &d.dll_dir, &d.dlls, &d.licenses),
            ("dxvk", &d.dll32_dir, &d.dlls32, &d.licenses),
            ("vkd3d-proton", &v.dll_dir, &v.dlls, &v.licenses),
            ("dxvk-nvapi", &n.dll_dir, &n.dlls, &n.licenses),
            ("dxvk-nvapi", &n.dll32_dir, &n.dlls32, &n.licenses),
            ("mesa", &m.dll_dir, &m.dlls, &m.licenses),
            ("mesa", &m.dll32_dir, &m.dlls32, &m.licenses),
        ] {
            relative(&format!("[{entry}] dll_dir"), dll_dir)?;
            for (key, files) in [("dlls", dlls), ("licenses", licenses)] {
                if files.is_empty() {
                    return Err(format!("[{entry}] {key}: is empty"));
                }
                files.iter().try_for_each(|f| pinned_file(&format!("[{entry}] {key}"), f))?;
            }
        }
        for (entry, t) in [("win32-messages", &self.win32_messages), ("unicode-text", &self.unicode_text)] {
            if !t.base.starts_with("https://") || !t.base.ends_with('/') || t.base.contains(char::is_whitespace) {
                return Err(format!("[{entry}] base: {:?} is not an https URL that ends in `/`", t.base));
            }
            if t.files.is_empty() || t.licenses.is_empty() {
                return Err(format!("[{entry}]: has no files or no licenses"));
            }
            for f in &t.files {
                relative(&format!("[{entry}] files"), &f.name)?;
                hash(&format!("[{entry}] files: {}", f.name), &f.sha256, 64)?;
            }
            t.licenses.iter().try_for_each(|f| pinned_file(&format!("[{entry}] licenses"), f))?;
        }
        let w = &self.wine_mono;
        if w.licenses.is_empty() {
            return Err("[wine-mono] licenses: is empty".into());
        }
        w.licenses.iter().try_for_each(|f| pinned_file("[wine-mono] licenses", f))?;
        w.exclude.iter().try_for_each(|p| relative("[wine-mono] exclude", p))?;
        hash("[wine-mono] tree_sha256", &w.tree_sha256, 64)?;
        hash("[wine-mono] commit", &w.commit, 40)?;
        hash("[vkd3d-proton] commit", &v.commit, 40)?;
        pinned_file("[dxvk-nvapi] tests", &n.tests)
    }
}

fn pinned_file(at: &str, f: &PinnedFile) -> Result<()> {
    file_name(at, &f.name)?;
    hash(&format!("{at}: {}", f.name), &f.sha256, 64)
}

fn hash(at: &str, value: &str, digits: usize) -> Result<()> {
    if value.len() == digits && value.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        Ok(())
    } else {
        Err(format!("{at}: {value:?} is not {digits} lowercase hexadecimal digits"))
    }
}

fn relative(at: &str, value: &str) -> Result<()> {
    let mut parts = Path::new(value).components().peekable();
    if parts.peek().is_some() && parts.all(|c| matches!(c, Component::Normal(_))) {
        Ok(())
    } else {
        Err(format!("{at}: {value:?} is not a relative path without `..`"))
    }
}

fn file_name(at: &str, value: &str) -> Result<()> {
    if relative(at, value).is_ok() && !value.contains(['/', '\\']) {
        Ok(())
    } else {
        Err(format!("{at}: {value:?} is not a plain file name"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text() -> String {
        util::read(&util::root().join(DEPS)).unwrap()
    }

    /// The error of the real file with its first `from` replaced by `to`.
    fn refused(from: &str, to: &str) -> String {
        let text = text();
        assert!(text.contains(from), "{from}");
        let e = parse(&text.replacen(from, to, 1)).unwrap_err();
        assert!(e.starts_with("xtask/deps.toml: "), "{e}");
        e
    }

    #[test]
    fn the_file_loads_and_each_version_is_in_its_url_file_and_paths() {
        let deps = load(&util::root()).unwrap();
        for (entry, a) in deps.archives() {
            let unpacked = format!("{}/{}", a.unpack_dir, a.check_path);
            for s in [&a.url, &a.file, &unpacked] {
                assert!(s.contains(&a.version), "{entry}: {s} does not name version {}", a.version);
            }
        }
        for built in [&deps.sdl3, &deps.faudio, &deps.ffmpeg, &deps.nasm] {
            assert!(built.prefix.contains(&built.archive.version), "{}", built.prefix);
        }
    }

    #[test]
    fn a_wrong_file_is_refused_with_its_entry() {
        assert!(refused("[nasm]\n", "[nasm]\nmirror = \"x\"\n").contains("unknown field `mirror`"));
        assert!(refused("[nasm]\n", "[yasm.archive]\n\n[nasm]\n").contains("unknown field `yasm`"));
        let text = text();
        let nasm = text.find("[nasm]").unwrap();
        assert!(parse(&text[..nasm]).unwrap_err().contains("missing field `nasm`"));

        let e = refused("url = \"https://www.nasm.us", "url = \"http://www.nasm.us");
        assert!(e.contains("[nasm.archive] url") && e.contains("not an https URL"), "{e}");
        // A hash one digit short, and one in capitals.
        let e = refused("sha256 = \"f504227b", "sha256 = \"504227b");
        assert!(e.contains("[nasm.archive] sha256") && e.contains("not 64 lowercase"), "{e}");
        let e = refused("sha256 = \"b22c6acd", "sha256 = \"B22C6ACD");
        assert!(e.contains("[dxvk-nvapi] dlls: nvapi64.dll"), "{e}");
        let e = refused("tree_sha256 = \"", "tree_sha256 = \"0");
        assert!(e.contains("[wine-mono] tree_sha256") && e.contains("not 64 lowercase"), "{e}");
        let e = refused("[wine-mono]\ncommit = \"", "[wine-mono]\ncommit = \"v");
        assert!(e.contains("[wine-mono] commit") && e.contains("not 40 lowercase"), "{e}");
        for (from, to, entry) in [
            ("prefix = \"target/deps/nasm", "prefix = \"../deps/nasm", "[nasm] prefix"),
            ("prefix = \"target/deps/nasm", "prefix = \"/opt/nasm", "[nasm] prefix"),
            ("check_path = \"nasm-3.02/", "check_path = \"nasm-3.02/../", "[nasm.archive] check_path"),
            ("dll_dir = \"x64\"", "dll_dir = \"\"", "[dxvk-nvapi] dll_dir"),
            ("    \"lib/mono/", "    \"../lib/mono/", "[wine-mono] exclude"),
        ] {
            let e = refused(from, to);
            assert!(e.contains(entry) && e.contains("not a relative path"), "{e}");
        }
        for (from, to, entry) in [
            ("file = \"nasm", "file = \"../nasm", "[nasm.archive] file"),
            ("name = \"d3d12.dll\"", "name = \"x/d3d12.dll\"", "[vkd3d-proton] dlls"),
            ("name = \"wine-LICENSE\"", "name = \"wine/LICENSE\"", "[wine-mono] licenses"),
        ] {
            let e = refused(from, to);
            assert!(e.contains(entry) && e.contains("not a plain file name"), "{e}");
        }
    }

    /// The places a new version must also change, so a partial one fails:
    /// `.cargo/config.toml`, which cargo reads without this file, the
    /// dependency record, and the source pointers of the staged DLLs.
    #[test]
    fn the_cargo_configuration_and_the_records_name_the_same_pins() {
        let root = util::root();
        let deps = load(&root).unwrap();
        let config = util::read(&root.join(".cargo/config.toml")).unwrap();
        for value in [
            format!("\"{}/lib/pkgconfig\"", deps.sdl3.prefix),
            format!("\"{}\"", deps.faudio.prefix),
            format!("\"{}\"", deps.ffmpeg.prefix),
        ] {
            assert!(config.contains(&value), ".cargo/config.toml does not name {value}");
        }
        // FFmpeg's folder is also in the RUNPATH of the build tree's binaries.
        let rpath = config.lines().find(|l| l.starts_with("rustflags")).unwrap();
        let lib = format!("{}/lib", deps.ffmpeg.prefix.strip_prefix("target/").unwrap());
        assert_eq!(rpath.matches("/deps/").count(), rpath.matches(&lib).count(), "{rpath}");
        assert!(rpath.contains(&lib), "{rpath}");

        let record = util::read(&root.join("docs/dependencies.md")).unwrap();
        for (entry, a) in deps.archives() {
            assert!(record.contains(&a.sha256), "docs/dependencies.md does not have {entry}'s SHA-256");
        }
        for (name, a) in [
            ("dxvk", &deps.dxvk.archive),
            ("vkd3d-proton", &deps.vkd3d_proton.archive),
            ("dxvk-nvapi", &deps.dxvk_nvapi.archive),
            ("mesa", &deps.mesa.archive),
            ("wine-mono", &deps.wine_mono.archive),
        ] {
            let source = util::read(&root.join("docs/third-party").join(name).join("SOURCE.txt")).unwrap();
            assert!(source.contains(&a.sha256), "{name}/SOURCE.txt does not have the archive's SHA-256");
        }
    }

    /// No source of xtask repeats a hash, URL, file name or folder of the file.
    #[test]
    fn the_code_repeats_no_pin() {
        let root = util::root();
        let deps = load(&root).unwrap();
        let mut pins: Vec<&str> = Vec::new();
        for (_, a) in deps.archives() {
            pins.extend([a.url.as_str(), &a.sha256, &a.file]);
        }
        pins.extend([&deps.sdl3, &deps.faudio, &deps.ffmpeg, &deps.nasm].map(|b| b.prefix.as_str()));
        pins.extend([&deps.cmake.archive, &deps.sdl3.archive, &deps.faudio.archive].map(|a| a.check_path.as_str()));
        for files in [
            &deps.dxvk.dlls,
            &deps.dxvk.dlls32,
            &deps.vkd3d_proton.dlls,
            &deps.dxvk_nvapi.dlls,
            &deps.dxvk_nvapi.dlls32,
            &deps.mesa.dlls,
            &deps.mesa.dlls32,
        ] {
            pins.extend(files.iter().map(|f| f.sha256.as_str()));
        }
        pins.extend([&deps.wine_mono.tree_sha256, &deps.wine_mono.commit].map(String::as_str));
        for t in [&deps.win32_messages, &deps.unicode_text] {
            pins.push(&t.base);
            pins.extend(t.files.iter().map(|f| f.sha256.as_str()));
        }
        for path in util::walk(&root.join("xtask/src")).iter().filter(|p| p.extension().is_some_and(|e| e == "rs")) {
            let code = util::read(path).unwrap();
            for pin in &pins {
                assert!(!code.contains(pin), "{} repeats {pin}", path.display());
            }
        }
    }
}
