//! Persistent prefix initialization and host/DOS path translation (D97).
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use shell::known::{self, Fixed};
use steam_abi::{CLIENTS, HELPER_EXE, STEAM_DLL};

pub struct Prefix {
    pub drive_c: PathBuf,
    pub user: String,
    system32: PathBuf,
}

/// What [`Prefix::install_steam_client`] put in place.
#[derive(Debug)]
pub struct SteamClient {
    /// Whether the 64-bit and the 32-bit client are Valve's copies.
    pub signed: [bool; 2],
    /// Why there is no 32-bit client.
    pub no_32_bit: Option<io::Error>,
}

/// The DLLs an ordinary run needs at least: what [`Prefix::install`] copies,
/// and what makes a folder a guest DLL set.
const CORE_DLLS: [&str; 6] =
    ["ntdll.dll", "kernelbase.dll", "kernel32.dll", "user32.dll", "ucrtbase.dll", "msvcrt.dll"];

/// Whether `dir` holds a guest DLL set, which an ordinary run then has as its
/// System32 (D1084): every one of [`CORE_DLLS`]. An absent, empty or partial
/// folder is none, and [`Prefix::install`] takes what it has.
pub fn is_guest_set(dir: &Path) -> bool {
    CORE_DLLS.iter().all(|name| dir.join(name).is_file())
}

pub fn default_path(home: Option<PathBuf>) -> io::Result<PathBuf> {
    let home =
        home.filter(|p| p.is_absolute()).ok_or_else(|| io::Error::other("cannot resolve HOME; pass --prefix DIR"))?;
    Ok(home.join(".local/share/minwine/prefix"))
}

pub fn valid_component(name: &str) -> bool {
    let device = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    let numbered =
        |p: &str| device.len() == 4 && device.starts_with(p) && (b'1'..=b'9').contains(&device.as_bytes()[3]);
    !name.is_empty()
        && !matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        && !numbered("COM")
        && !numbered("LPT")
        && name != "."
        && name != ".."
        && !name.ends_with(['.', ' '])
        && name.encode_utf16().count() <= 255
        && !name.chars().any(|c| c < ' ' || r#"<>:"/\|?*"#.contains(c))
}

/// Reuse existing Windows-spelled directories, including case variants.
fn ensure_dir(base: &Path, relative: &str) -> io::Result<PathBuf> {
    // The exact names win below, so a directory that is there under them is
    // the answer: one look instead of a listing per component (D1068).
    let exact = base.join(relative);
    if exact.is_dir() {
        return Ok(exact);
    }
    let mut dir = base.to_path_buf();
    for part in relative.split('/') {
        let mut names = fs::read_dir(&dir)?.map(|e| e.map(|e| e.file_name())).collect::<io::Result<Vec<_>>>()?;
        names.sort();
        let name = names
            .iter()
            .find(|n| n.to_str() == Some(part))
            .or_else(|| names.iter().find(|n| n.to_str().is_some_and(|n| n.eq_ignore_ascii_case(part))));
        dir.push(name.map_or_else(|| part.into(), |n| n.clone()));
        fs::create_dir_all(&dir)?;
    }
    Ok(dir)
}

/// Is there a file `name` in `dir`, in any case?
fn present(dir: &Path, name: &str) -> io::Result<bool> {
    Ok(fs::read_dir(dir)?
        .any(|e| e.is_ok_and(|e| e.file_name().to_str().is_some_and(|n| n.eq_ignore_ascii_case(name)))))
}

/// Publish `bytes` as `dir/name` completely or not at all: a temporary
/// file linked into place, so concurrent launchers never see a partial
/// file and an existing one stays.
fn publish(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let stamp =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(io::Error::other)?.as_nanos();
    let temp =
        dir.join(format!(".minwine-install-{}-{stamp}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&temp)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        match fs::hard_link(&temp, dir.join(name)) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            other => other,
        }
    })();
    let _ = fs::remove_file(&temp);
    result
}

/// The built-in assembly store's manifests (D316), where missing, and
/// where a file still holds an older minwine's text (D605). A failure does
/// not stop the run: the resolver falls back to the same built-in text.
fn write_store(drive_c: &Path) -> io::Result<()> {
    let dir = ensure_dir(drive_c, "Windows/WinSxS/Manifests")?;
    for (name, text) in manifest::store::FILES {
        let path = dir.join(name);
        let Ok(found) = fs::metadata(&path) else {
            if !present(&dir, name)? {
                publish(&dir, name, text.as_bytes())?;
            }
            continue;
        };
        // Read only when its size is an older text's (D1068).
        let mut older = manifest::store::SUPERSEDED.iter().filter(|(n, t)| n == name && t.len() as u64 == found.len());
        if older.any(|(_, t)| fs::read(&path).is_ok_and(|old| old == t.as_bytes())) {
            replace(&dir, name, text.as_bytes())?;
        }
    }
    Ok(())
}

/// Replace `dir/name` with `bytes` completely or not at all: a temporary
/// file renamed over it.
/// `dir/name` (any case) holding exactly `bytes`: published where missing,
/// replaced when it differs.
fn keep_equal(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let existing = fs::read_dir(dir)?
        .flatten()
        .find(|e| e.file_name().to_str().is_some_and(|n| n.eq_ignore_ascii_case(name)))
        .map(|e| e.file_name());
    match existing {
        None => publish(dir, name, bytes),
        Some(n) if fs::read(dir.join(&n))? == bytes => Ok(()),
        Some(n) => replace(dir, n.to_str().unwrap_or(name), bytes),
    }
}

/// Remove `dir/name` (any case), a file an earlier run installed; a link goes
/// itself, never what it names.
fn remove_ours(dir: &Path, name: &str) -> io::Result<()> {
    for e in fs::read_dir(dir)?.flatten() {
        if e.file_name().to_str().is_some_and(|n| n.eq_ignore_ascii_case(name)) && !e.file_type()?.is_dir() {
            fs::remove_file(e.path())?;
        }
    }
    Ok(())
}

/// Whether `bytes` are a PE32+ x64 DLL, the user's Valve client library as
/// the loader will map it (D790).
pub fn is_pe32plus_dll(bytes: &[u8]) -> bool {
    pe::parse(bytes).is_ok_and(|image| image.is_dll && image.pe32plus && image.machine == pe::MACHINE_AMD64)
}

/// The same for a 32-bit process: a PE32 i386 DLL (D1181).
pub fn is_pe32_dll(bytes: &[u8]) -> bool {
    pe::parse_x86(bytes).is_ok_and(|image| image.is_dll)
}

/// Whether the file at `path` is a 32-bit program or DLL.
pub fn is_32_bit(path: &Path) -> bool {
    fs::read(path).is_ok_and(|bytes| pe::parse_x86(&bytes).is_ok())
}

fn replace(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let temp = dir.join(format!(".minwine-replace-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let result = (|| {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temp, dir.join(name))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// [`replace`] of the file at `path`.
fn replace_at(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str())) else {
        return Err(io::Error::other(format!("{}: not a file path", path.display())));
    };
    replace(dir, name, bytes)
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// The marker of the DLLs taken from a Visual C++ redistributable (D859),
/// beside `drive_c`.
const REDIST_MARKER: &str = ".redist-vc-x64";

/// A DLL the marker records: the name it was installed under, its file
/// version (`none` without one) and the SHA-256 of the bundle's copy.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct RedistDll {
    name: String,
    version: String,
    sha256: String,
}

/// The marker: `key = value` lines for the bundle, a `dll = name version
/// sha256` line per DLL.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct RedistMarker {
    source: String,
    size: String,
    mtime: String,
    sha256: String,
    dlls: Vec<RedistDll>,
}

impl RedistMarker {
    fn parse(text: &str) -> Self {
        let mut m = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once(" = ") else { continue };
            match key {
                "source" => m.source = value.into(),
                "size" => m.size = value.into(),
                "mtime" => m.mtime = value.into(),
                "sha256" => m.sha256 = value.into(),
                "dll" => {
                    if let [name, version, sha256] = value.split(' ').collect::<Vec<_>>()[..] {
                        m.dlls.push(RedistDll { name: name.into(), version: version.into(), sha256: sha256.into() });
                    }
                }
                _ => {}
            }
        }
        m
    }

    fn text(&self) -> String {
        let mut t = String::from(
            "# The DLLs minwine took from a Visual C++ redistributable the user's Steam downloaded (D859).\n",
        );
        for (k, v) in [("source", &self.source), ("size", &self.size), ("mtime", &self.mtime), ("sha256", &self.sha256)]
        {
            t.push_str(&format!("{k} = {v}\n"));
        }
        for d in &self.dlls {
            t.push_str(&format!("dll = {} {} {}\n", d.name, d.version, d.sha256));
        }
        t
    }
}

/// The system catalog folder every Windows has (D953). It holds no
/// catalog here; the PlayStation PC SDK's packer opens and lists it.
const SYSTEM_CATALOGS: &str = "Windows/System32/CatRoot/{F750E6C3-38EE-11D1-85E5-00C04FC295EE}";

/// Where a fixed known folder lives below `drive_c`, for `user` (D326).
fn fixed_dir(f: Fixed, user: &str) -> Option<String> {
    Some(match f {
        Fixed::Profile => format!("Users/{user}"),
        Fixed::Public => "Users/Public".into(),
        Fixed::ProgramData => "ProgramData".into(),
        Fixed::UserProfiles => "Users".into(),
        Fixed::Windows => "Windows".into(),
        Fixed::System => "Windows/System32".into(),
        Fixed::SystemX86 => "Windows/SysWOW64".into(),
        Fixed::Fonts => "Windows/Fonts".into(),
        Fixed::Resources => "Windows/resources".into(),
        Fixed::LocalizedResources => "Windows/resources/0409".into(),
        Fixed::ProgramFiles => "Program Files".into(),
        Fixed::ProgramFilesX86 => "Program Files (x86)".into(),
        Fixed::CommonFiles => "Program Files/Common Files".into(),
        Fixed::CommonFilesX86 => "Program Files (x86)/Common Files".into(),
        Fixed::None => return None,
    })
}

/// The known folders a new Windows profile has (D326: the folders native
/// run r2's profile had), for `user` and the default user, made where
/// missing. Done once per prefix and user, then remembered by a marker
/// beside `drive_c`, so an existing prefix gains them on its next start.
fn known_folders(path: &Path, drive_c: &Path, user: &str) -> io::Result<()> {
    let marker = path.join(format!(".known-folders-1-{user}"));
    if marker.exists() {
        return Ok(());
    }
    // A profile the prefix links to (Proton's, D816) was made by its own
    // installation: it keeps the folders it has, and only the default
    // user's are made here.
    let linked = ensure_dir(drive_c, "Users")?
        .read_dir()?
        .filter_map(Result::ok)
        .find(|e| e.file_name().to_str().is_some_and(|n| n.eq_ignore_ascii_case(user)))
        .is_some_and(|e| e.file_type().is_ok_and(|t| t.is_symlink()));
    let profiles: &[&str] = if linked { &["Default"] } else { &[user, "Default"] };
    // The User Shell Folders paths first, in their spelling (`Startup`,
    // where the folder table's default says `StartUp`); the table's
    // folders then reuse them, whatever their case.
    for (_, rel) in registry::seed::USER_SHELL_FOLDERS {
        for u in profiles {
            ensure_dir(drive_c, &format!("Users/{u}/{}", rel.replace('\\', "/")))?;
        }
    }
    for (_, var, rel) in registry::seed::COMMON_SHELL_FOLDERS {
        let base = if var == "PUBLIC" { "Users/Public" } else { "ProgramData" };
        let rel = rel.replace('\\', "/");
        ensure_dir(drive_c, &if rel.is_empty() { base.to_string() } else { format!("{base}/{rel}") })?;
    }
    for i in known::new_profile_folders() {
        let mut parts: Vec<&str> = Vec::new();
        let base = known::default_rel(i, |r| parts.push(r));
        // Only a profile folder depends on the user.
        let users: &[&str] = if base == Fixed::Profile { profiles } else { &[user] };
        for u in users {
            let Some(mut rel) = fixed_dir(base, u) else { continue };
            for p in &parts {
                rel.push('/');
                rel.push_str(&p.replace('\\', "/"));
            }
            ensure_dir(drive_c, &rel)?;
        }
    }
    fs::write(marker, b"")
}

impl Prefix {
    pub fn new(path: &Path, user: Option<&str>) -> io::Result<Self> {
        let user = user.filter(|u| valid_component(u)).unwrap_or("minwine").to_string();
        let drive_c = path.join("drive_c");
        fs::create_dir_all(&drive_c)?;
        let system32 = ensure_dir(&drive_c, "Windows/System32")?;
        // Where a --system32 run finds the prefix's own 32-bit files (D1140).
        ensure_dir(&drive_c, "Windows/SysWOW64")?;
        for dir in ["Windows/Temp", "ProgramData", "Program Files", "work", SYSTEM_CATALOGS] {
            ensure_dir(&drive_c, dir)?;
        }
        // Where the registry says the .NET Framework is (D1626).
        for keys in &registry::seed::DOTNET {
            let root = keys.root.trim_start_matches(r"C:\").replace('\\', "/");
            for version in registry::seed::DOTNET_FOLDERS {
                ensure_dir(&drive_c, &format!("{root}{version}"))?;
            }
        }
        ensure_dir(&drive_c, &format!("Users/{user}/AppData/Local/Temp"))?;
        known_folders(path, &drive_c, &user)?;
        // The registry store with its user identity (D304). A failure here
        // does not stop the run: the first registry access opens the store
        // again and reports the error to the program.
        let _ = registry::Store::create_if_missing(path, &user);
        let _ = write_store(&drive_c);
        Ok(Self { drive_c: drive_c.canonicalize()?, user, system32 })
    }

    /// The prefix's own `C:\Windows\System32`.
    pub fn system32(&self) -> &Path {
        &self.system32
    }

    /// Install complete copies only when the name is absent. Atomic link
    /// publication tolerates concurrent launchers; existing DLLs stay intact.
    /// Returns a line for each DLL the run will lack (in neither place) and
    /// each kept DLL that differs from `source`'s copy, for the user.
    pub fn install(&self, source: &Path) -> io::Result<Vec<String>> {
        let (mut missing, mut differ) = (Vec::new(), Vec::new());
        for name in CORE_DLLS {
            let bytes = match fs::read(source.join(name)) {
                Ok(b) => Some(b),
                Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                Err(e) => return Err(e),
            };
            let kept = fs::read_dir(&self.system32)?
                .flatten()
                .find(|e| e.file_name().to_str().is_some_and(|n| n.eq_ignore_ascii_case(name)))
                .map(|e| e.path());
            match (kept, bytes) {
                (Some(path), Some(bytes)) => {
                    if fs::read(&path)? != bytes {
                        differ.push(name);
                    }
                }
                (Some(_), None) => {}
                (None, Some(bytes)) => publish(&self.system32, name, &bytes)?,
                (None, None) => missing.push(name),
            }
        }
        let mut notes = Vec::new();
        if !missing.is_empty() {
            notes.push(format!(
                "{} in neither {} nor the prefix's System32 ({}); build the guest DLLs with `cargo xtask guest-dlls` \
                 or pass --system32 DIR",
                missing.join(", "),
                source.display(),
                self.system32.display()
            ));
        }
        if !differ.is_empty() {
            notes.push(format!(
                "the prefix's copies of {} differ from the build in {} and are kept; pass --system32 {} to run the \
                 built DLLs",
                differ.join(", "),
                source.display(),
                source.display()
            ));
        }
        Ok(notes)
    }

    /// D1130: the 32-bit guest DLLs and programs of `source`
    /// (`target/guest/syswow64`, D1129, D1139) in the prefix's
    /// `C:\Windows\SysWOW64`, where a process whose exe is i386 finds them
    /// (D1126). Each file follows the build: written where missing,
    /// replaced when it differs. Other files there stay. Returns the names
    /// written. Under `--system32` the build overlays the folder instead
    /// (D1140).
    pub fn install_syswow64(&self, source: &Path) -> io::Result<Vec<String>> {
        let dir = ensure_dir(&self.drive_c, "Windows/SysWOW64")?;
        let mut names: Vec<String> = fs::read_dir(source)?
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| [".dll", ".drv", ".exe"].iter().any(|e| n.to_ascii_lowercase().ends_with(e)))
            .collect();
        names.sort();
        let mut written = Vec::new();
        for name in names {
            let bytes = fs::read(source.join(&name))?;
            if fs::read(dir.join(&name)).ok().as_deref() != Some(&bytes[..]) {
                keep_equal(&dir, &name, &bytes)?;
                written.push(name);
            }
        }
        Ok(written)
    }

    /// The Steam client bridge's DLLs and the `steam.exe` helper (D837) in
    /// `C:\Program Files (x86)\Steam`, Steam's default Windows folder
    /// (D787, D790). With `valve[0]`, the
    /// bytes of the user's own Valve-signed `steamclient64.dll` (a PE32+
    /// x64 DLL), the folder gets a copy of it as `steamclient64.dll` and
    /// the bridge as `minwine_steamclient64.dll`: the loader maps Valve's
    /// image without running it and points its exports at the bridge.
    /// Without, the bridge is `steamclient64.dll` (D787). `valve[1]` is the
    /// same for the 32-bit `steamclient.dll` (D1181), whose bridge is in the
    /// `syswow64` folder beside `source`; a set without that folder has none.
    /// Each file is written where missing and replaced when it differs, so a
    /// Steam update or a new build is taken at the next launch. Returns, for
    /// each, whether Valve's copy is in place.
    ///
    /// A build without the 32-bit bridge is `no_32_bit`: only a 32-bit program
    /// needs it. What an earlier run left of the 32-bit client then goes, for
    /// Valve's DLL without its bridge would run (D1183).
    pub fn install_steam_client(&self, source: &Path, valve: [Option<&[u8]>; 2]) -> io::Result<SteamClient> {
        let build = |dir: &Path, name: &str| {
            fs::read(dir.join(name)).map_err(|e| {
                io::Error::other(format!("{}: {e} (run `cargo xtask guest-dlls`)", dir.join(name).display()))
            })
        };
        let (bridge_32, no_32_bit) = match build(&source.with_file_name("syswow64"), CLIENTS[1].0) {
            Ok(bridge) => (Some(bridge), None),
            Err(e) => (None, Some(e)),
        };
        let bridges = [Some(build(source, CLIENTS[0].0)?), bridge_32];
        let helper = build(source, HELPER_EXE)?;
        let dir = ensure_dir(&self.drive_c, "Program Files (x86)/Steam")?;
        keep_equal(&dir, HELPER_EXE, &helper)?;
        let mut signed = [false; 2];
        for (i, (client, beside)) in CLIENTS.into_iter().enumerate() {
            let Some(bridge) = &bridges[i] else {
                for name in [client, beside] {
                    remove_ours(&dir, name)?;
                }
                continue;
            };
            if let Some(valve) = valve[i] {
                keep_equal(&dir, client, valve)?;
                keep_equal(&dir, beside, bridge)?;
                signed[i] = true;
            } else {
                keep_equal(&dir, client, bridge)?;
            }
        }
        Ok(SteamClient { signed, no_32_bit })
    }

    /// D1184: the user's own `Steam.dll` beside the client, unchanged, when `genuine`
    /// says it is Valve's: whether it is there. A copy that is the same already was
    /// checked when it was made.
    pub fn install_steam_dll(&self, theirs: &[u8], genuine: impl Fn(&[u8]) -> bool) -> io::Result<bool> {
        let dir = ensure_dir(&self.drive_c, "Program Files (x86)/Steam")?;
        if fs::read(dir.join(STEAM_DLL)).is_ok_and(|ours| ours == theirs) {
            return Ok(true);
        }
        if !genuine(theirs) {
            return Ok(false);
        }
        keep_equal(&dir, STEAM_DLL, theirs)?;
        Ok(true)
    }

    /// D859: the DLLs `redist::vc::MFC` names, Microsoft's own, taken from
    /// the Visual C++ redistributable `bundle` the user's Steam downloaded,
    /// into the prefix's `C:\Windows\System32`, where Microsoft's installer
    /// puts them. A marker beside `drive_c` records the bundle (path, size,
    /// modification time, SHA-256) and each DLL taken: while the bundle is
    /// unchanged and the DLLs are there, nothing is read. A DLL is written
    /// where missing, and replaced only when it holds what an earlier
    /// bundle gave; another file of that name stays. The bundle is only
    /// read. Returns what to report: nothing when the prefix is current.
    pub fn install_vc_redist(&self, bundle: &Path) -> io::Result<Vec<String>> {
        let meta = fs::metadata(bundle)?;
        let stamp = |m: &fs::Metadata| {
            use std::os::unix::fs::MetadataExt;
            format!("{}.{:09}", m.mtime(), m.mtime_nsec())
        };
        let marker_path = self.drive_c.parent().unwrap_or(&self.drive_c).join(REDIST_MARKER);
        let marker = fs::read_to_string(&marker_path).map(|t| RedistMarker::parse(&t)).unwrap_or_default();
        let source = bundle.to_string_lossy().into_owned();
        let all_present = || -> io::Result<bool> {
            for name in redist::vc::MFC {
                if !present(&self.system32, name)? || !marker.dlls.iter().any(|d| d.name.eq_ignore_ascii_case(name)) {
                    return Ok(false);
                }
            }
            Ok(true)
        };
        if marker.source == source
            && marker.size == meta.len().to_string()
            && marker.mtime == stamp(&meta)
            && all_present()?
        {
            return Ok(Vec::new());
        }
        let bytes = fs::read(bundle)?;
        let sha = sha256_hex(&bytes);
        let mut next = RedistMarker {
            source,
            size: bytes.len().to_string(),
            mtime: stamp(&meta),
            sha256: sha.clone(),
            dlls: Vec::new(),
        };
        if marker.sha256 == sha && all_present()? {
            next.dlls = marker.dlls;
            replace_at(&marker_path, next.text().as_bytes())?;
            return Ok(Vec::new());
        }
        let taken = redist::vc::take(&bytes, redist::vc::MFC)
            .map_err(|e| io::Error::other(format!("{}: {e}", bundle.display())))?;
        let mut report = Vec::new();
        for t in taken {
            let version = t.version.map_or_else(|| "none".to_string(), redist::vc::version_text);
            let dll_sha = sha256_hex(&t.bytes);
            let existing = fs::read_dir(&self.system32)?
                .flatten()
                .find(|e| e.file_name().to_str().is_some_and(|n| n.eq_ignore_ascii_case(&t.name)))
                .map(|e| e.file_name());
            let ours = |old: &[u8]| {
                marker.dlls.iter().any(|d| d.name.eq_ignore_ascii_case(&t.name) && d.sha256 == sha256_hex(old))
            };
            let line = match existing {
                None => {
                    publish(&self.system32, &t.name, &t.bytes)?;
                    format!("redist: {} {version} from {} (D859)", t.name, bundle.display())
                }
                Some(n) => {
                    let old = fs::read(self.system32.join(&n))?;
                    if old == t.bytes || ours(&old) {
                        if old != t.bytes {
                            replace(&self.system32, n.to_str().unwrap_or(&t.name), &t.bytes)?;
                        }
                        format!("redist: {} {version} from {} (D859)", t.name, bundle.display())
                    } else {
                        format!(
                            "redist: kept the prefix's own System32\\{} (not from a Steam redistributable, D859)",
                            n.to_string_lossy()
                        )
                    }
                }
            };
            report.push(line);
            next.dlls.push(RedistDll { name: t.name, version, sha256: dll_sha });
        }
        replace_at(&marker_path, next.text().as_bytes())?;
        Ok(report)
    }

    pub fn dos_path(&self, path: &Path) -> io::Result<String> {
        let path = path.canonicalize()?;
        let (drive, rest) = match path.strip_prefix(&self.drive_c) {
            Ok(rest) => ("C:", rest),
            Err(_) => ("Z:", path.strip_prefix("/").map_err(io::Error::other)?),
        };
        let mut out = drive.to_string();
        out.push('\\');
        let mut first = true;
        for part in rest {
            let name = part
                .to_str()
                .filter(|s| valid_component(s))
                .ok_or_else(|| io::Error::other("host path cannot be represented as a Windows path"))?;
            if !first {
                out.push('\\');
            }
            first = false;
            out.push_str(name);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_prefix_has_the_assembly_store_and_keeps_edited_files() {
        let base = std::env::temp_dir().join(format!("minwine-prefix-store-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let p = Prefix::new(&base, Some("tester")).unwrap();
        let dir = p.drive_c.join("Windows/WinSxS/Manifests");
        for (name, text) in manifest::store::FILES {
            assert_eq!(fs::read_to_string(dir.join(name)).unwrap(), *text);
        }
        let first = dir.join(manifest::store::FILES[0].0);
        fs::write(&first, "edited").unwrap();
        Prefix::new(&base, Some("tester")).unwrap();
        assert_eq!(fs::read_to_string(&first).unwrap(), "edited", "an existing file stays");
        // A file still holding an older minwine's text is rewritten (D605).
        let (old_name, old_text) = manifest::store::SUPERSEDED[0];
        fs::write(dir.join(old_name), old_text).unwrap();
        Prefix::new(&base, Some("tester")).unwrap();
        let now = manifest::store::FILES.iter().find(|(n, _)| *n == old_name).unwrap().1;
        assert_eq!(fs::read_to_string(dir.join(old_name)).unwrap(), now);
        assert!(now.contains("version=\"6.0.26100.8037\"") && old_text.contains("version=\"6.0.19041.1\""));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_new_prefix_has_the_known_folders_of_a_new_profile() {
        let base = std::env::temp_dir().join(format!("minwine-prefix-known-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        // An existing prefix made before them: no known folders yet.
        fs::create_dir_all(base.join("drive_c/Users/tester/Documents")).unwrap();
        Prefix::new(&base, Some("tester")).unwrap();
        let c = base.join("drive_c");
        for d in [
            "Users/tester/AppData/Roaming/Microsoft/Windows/SendTo",
            "Users/tester/AppData/LocalLow",
            "Users/tester/Downloads",
            "Users/tester/Saved Games",
            "Users/Default/Desktop",
            "Users/Public/Music",
            "ProgramData/Microsoft/Windows/Start Menu/Programs/Startup",
            "Program Files (x86)/Common Files",
            "Windows/Fonts",
            "Windows/Microsoft.NET/Framework/v2.0.50727",
            "Windows/Microsoft.NET/Framework64/v4.0.30319",
            SYSTEM_CATALOGS,
        ] {
            assert!(c.join(d).is_dir(), "{d}");
        }
        // Not made: library files, the localized resources, Sample Music.
        assert!(!c.join("Users/tester/AppData/Roaming/Microsoft/Windows/Libraries/Documents.library-ms").exists());
        assert!(!c.join("Windows/resources/0409").exists());
        // A folder the user removed stays removed.
        fs::remove_dir(c.join("Users/tester/Downloads")).unwrap();
        Prefix::new(&base, Some("tester")).unwrap();
        assert!(!c.join("Users/tester/Downloads").exists());
        fs::remove_dir_all(&base).unwrap();
        // A profile the prefix links to (D816) gains only its Temp folder;
        // the default user's folders and the common ones are made.
        let other = base.with_extension("linked-profile");
        let _ = fs::remove_dir_all(&other);
        fs::create_dir_all(other.join("steamuser")).unwrap();
        fs::create_dir_all(base.join("drive_c/Users")).unwrap();
        std::os::unix::fs::symlink(other.join("steamuser"), base.join("drive_c/Users/steamuser")).unwrap();
        Prefix::new(&base, Some("steamuser")).unwrap();
        let mut made: Vec<_> = walk(&other.join("steamuser"));
        made.sort();
        assert_eq!(made, ["AppData", "AppData/Local", "AppData/Local/Temp"]);
        assert!(c.join("Users/Default/Saved Games").is_dir() && c.join("Users/Public/Documents").is_dir());
        assert!(c.join("ProgramData/Microsoft/Windows/Start Menu/Programs/Startup").is_dir());
        let _ = [&base, &other].map(fs::remove_dir_all);
    }

    fn walk(d: &Path) -> Vec<String> {
        let mut out = Vec::new();
        for e in fs::read_dir(d).unwrap().map(Result::unwrap) {
            out.push(e.file_name().to_string_lossy().into_owned());
            if e.file_type().unwrap().is_dir() {
                let sub = e.file_name().to_string_lossy().into_owned();
                out.extend(walk(&e.path()).into_iter().map(|n| format!("{sub}/{n}")));
            }
        }
        out
    }

    #[test]
    fn the_steam_client_dll_follows_the_build() {
        let base = std::env::temp_dir().join(format!("minwine-prefix-steam-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let p = Prefix::new(&base, Some("tester")).unwrap();
        let source = base.join("build");
        fs::create_dir_all(&source).unwrap();
        let none = [None; 2];
        assert!(p.install_steam_client(&source, none).is_err(), "a missing build is an error");
        fs::write(source.join("steamclient64.dll"), b"one").unwrap();
        assert!(p.install_steam_client(&source, none).is_err(), "so is a build without the helper");
        fs::write(source.join("steam.exe"), b"helper").unwrap();
        let installed = p.install_steam_client(&source, none).unwrap();
        assert_eq!(installed.signed, [false; 2]);
        assert!(installed.no_32_bit.is_some_and(|e| e.to_string().contains("steamclient.dll")));
        let dir = p.drive_c.join("Program Files (x86)/Steam");
        let dll = dir.join("steamclient64.dll");
        assert_eq!(fs::read(&dll).unwrap(), b"one");
        assert_eq!(fs::read(dir.join("steam.exe")).unwrap(), b"helper", "D837: the helper beside the client");
        fs::write(source.join("steamclient64.dll"), b"two").unwrap();
        p.install_steam_client(&source, none).unwrap();
        assert_eq!(fs::read(&dll).unwrap(), b"two", "a newer build replaces it");
        // D790: Valve's copy at the client path, the bridge beside it.
        assert_eq!(p.install_steam_client(&source, [Some(b"valve"), Some(b"v32")]).unwrap().signed, [true, false]);
        assert_eq!(fs::read(&dll).unwrap(), b"valve");
        assert_eq!(fs::read(dir.join("minwine_steamclient64.dll")).unwrap(), b"two");
        assert_eq!(p.install_steam_client(&source, [Some(b"valve 2"), None]).unwrap().signed, [true, false]);
        assert_eq!(fs::read(&dll).unwrap(), b"valve 2", "a Steam update is taken at the next launch");
        assert!(!is_pe32plus_dll(b"valve") && !is_pe32_dll(b"valve"));
        // D1181: the 32-bit client, where the set has 32-bit DLLs.
        let dll = dir.join("steamclient.dll");
        assert!(!dll.exists(), "none without a 32-bit set");
        let syswow64 = base.join("syswow64");
        fs::create_dir_all(&syswow64).unwrap();
        let without = p.install_steam_client(&source, none).unwrap();
        assert!(without.no_32_bit.is_some() && !dll.exists(), "a 32-bit set without it is no error of a 64-bit run");
        fs::write(syswow64.join("steamclient.dll"), b"three").unwrap();
        let both = p.install_steam_client(&source, none).unwrap();
        assert!(both.no_32_bit.is_none() && both.signed == [false; 2]);
        assert_eq!(fs::read(&dll).unwrap(), b"three");
        assert_eq!(p.install_steam_client(&source, [None, Some(b"v32")]).unwrap().signed, [false, true]);
        assert_eq!(fs::read(&dll).unwrap(), b"v32");
        assert_eq!(fs::read(dir.join("minwine_steamclient.dll")).unwrap(), b"three");
        // D1184: Steam.dll as the user has it, checked once for each copy.
        assert!(!p.install_steam_dll(b"another's", |_| false).unwrap() && !present(&dir, "steam.dll").unwrap());
        assert!(p.install_steam_dll(b"old", |b| b == b"old").unwrap());
        assert!(p.install_steam_dll(b"old", |_| panic!("checked again")).unwrap());
        assert_eq!(fs::read(dir.join("Steam.dll")).unwrap(), b"old");
        assert!(p.install_steam_dll(b"new", |_| true).unwrap(), "a Steam update");
        assert!(!p.install_steam_dll(b"changed", |_| false).unwrap());
        assert_eq!(fs::read(dir.join("Steam.dll")).unwrap(), b"new", "the last good one stays");
        // D1183: a later build without the bridge leaves no Valve DLL behind, whose
        // code would run; a link goes, not the file it names.
        fs::remove_file(syswow64.join("steamclient.dll")).unwrap();
        let theirs = base.join("theirs.dll");
        fs::write(&theirs, b"v32").unwrap();
        fs::remove_file(&dll).unwrap();
        std::os::unix::fs::symlink(&theirs, dir.join("SteamClient.dll")).unwrap();
        assert_eq!(p.install_steam_client(&source, [Some(b"valve"), Some(b"v32")]).unwrap().signed, [true, false]);
        assert!(!present(&dir, "steamclient.dll").unwrap() && !present(&dir, "minwine_steamclient.dll").unwrap());
        assert_eq!(fs::read(&theirs).unwrap(), b"v32");
        assert_eq!(fs::read(dir.join("steamclient64.dll")).unwrap(), b"valve");
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn the_32_bit_dlls_follow_the_build_into_syswow64() {
        let base = std::env::temp_dir().join(format!("minwine-prefix-wow64-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let p = Prefix::new(&base, Some("tester")).unwrap();
        let source = base.join("syswow64-build");
        fs::create_dir_all(&source).unwrap();
        assert!(p.install_syswow64(&base.join("absent")).is_err());
        fs::write(source.join("ntdll.dll"), b"one").unwrap();
        fs::write(source.join("kernel32.dll"), b"k").unwrap();
        fs::write(source.join("notes.txt"), b"not a dll").unwrap();
        assert_eq!(p.install_syswow64(&source).unwrap(), ["kernel32.dll", "ntdll.dll"]);
        let dir = p.drive_c.join("Windows/SysWOW64");
        assert_eq!(fs::read(dir.join("ntdll.dll")).unwrap(), b"one");
        assert!(!dir.join("notes.txt").exists());
        assert!(p.install_syswow64(&source).unwrap().is_empty(), "nothing to do when current");
        fs::write(source.join("ntdll.dll"), b"two").unwrap();
        fs::write(dir.join("other.dll"), b"the user's").unwrap();
        assert_eq!(p.install_syswow64(&source).unwrap(), ["ntdll.dll"]);
        assert_eq!(fs::read(dir.join("ntdll.dll")).unwrap(), b"two", "a newer build replaces it");
        assert_eq!(fs::read(dir.join("other.dll")).unwrap(), b"the user's");
        fs::remove_dir_all(base).unwrap();
    }

    /// The guest DLLs: installed where missing, kept when present, and a
    /// note for each one the run will lack or that differs from the build.
    #[test]
    fn the_guest_dlls_are_installed_where_missing_and_differences_are_noted() {
        let base = std::env::temp_dir().join(format!("minwine-prefix-install-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let p = Prefix::new(&base, Some("tester")).unwrap();
        let source = base.join("build");
        fs::create_dir_all(&source).unwrap();
        let notes = p.install(&source).unwrap();
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(
            notes[0].starts_with(
                "ntdll.dll, kernelbase.dll, kernel32.dll, user32.dll, ucrtbase.dll, msvcrt.dll in neither "
            ),
            "{notes:?}"
        );
        for name in CORE_DLLS {
            assert!(!is_guest_set(&source), "no set without {name}");
            fs::write(source.join(name), b"one").unwrap();
        }
        assert!(is_guest_set(&source) && !is_guest_set(&base.join("absent")));
        assert_eq!(p.install(&source).unwrap(), Vec::<String>::new());
        assert_eq!(fs::read(p.drive_c.join("Windows/System32/ntdll.dll")).unwrap(), b"one");
        fs::write(source.join("ntdll.dll"), b"two").unwrap();
        let notes = p.install(&source).unwrap();
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(
            notes[0].starts_with("the prefix's copies of ntdll.dll differ from ")
                && notes[0].ends_with("the built DLLs")
        );
        assert_eq!(fs::read(p.drive_c.join("Windows/System32/ntdll.dll")).unwrap(), b"one", "existing names are kept");
        fs::remove_file(source.join("kernel32.dll")).unwrap();
        assert_eq!(p.install(&source).unwrap().len(), 1, "a kept DLL the build lacks is no note");
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn mfc_comes_from_the_steam_redistributable_once_and_follows_it() {
        use redist::fixture::{vc_bundle, x64_dll};
        let base = std::env::temp_dir().join(format!("minwine-prefix-redist-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let p = Prefix::new(&base.join("prefix"), Some("tester")).unwrap();
        let steam = base.join("steam");
        fs::create_dir_all(&steam).unwrap();
        let bundle = steam.join("VC_redist.x64.exe");
        let first = x64_dll(b"mfc one");
        fs::write(&bundle, vc_bundle(&[("mfc140u.dll_amd64", &first)])).unwrap();
        let dll = p.drive_c.join("Windows/System32/mfc140u.dll");
        let report = p.install_vc_redist(&bundle).unwrap();
        assert_eq!(report.len(), 2, "one line per DLL taken (D878)");
        assert!(report[0].starts_with("redist: mfc140u.dll none from "), "{report:?}");
        assert!(report[1].starts_with("redist: msvcp140_1.dll none from "), "{report:?}");
        assert_eq!(fs::read(&dll).unwrap(), first);
        let marker = fs::read_to_string(base.join("prefix/.redist-vc-x64")).unwrap();
        assert!(marker.contains(&format!("sha256 = {}\n", sha256_hex(&fs::read(&bundle).unwrap()))), "{marker}");
        assert!(marker.contains(&format!("dll = mfc140u.dll none {}\n", sha256_hex(&first))), "{marker}");
        // Unchanged: nothing read, nothing said.
        assert!(p.install_vc_redist(&bundle).unwrap().is_empty());
        // A removed DLL comes back.
        fs::remove_file(&dll).unwrap();
        assert_eq!(p.install_vc_redist(&bundle).unwrap().len(), 2);
        assert_eq!(fs::read(&dll).unwrap(), first);
        // A Steam update replaces the DLL an earlier bundle gave.
        let second = x64_dll(b"mfc two");
        fs::write(&bundle, vc_bundle(&[("mfc140u.dll_amd64", &second)])).unwrap();
        assert_eq!(p.install_vc_redist(&bundle).unwrap().len(), 2);
        assert_eq!(fs::read(&dll).unwrap(), second);
        // A file of that name that no bundle gave stays, and is said so.
        fs::write(&dll, b"the program's own").unwrap();
        let third = x64_dll(b"mfc three");
        fs::write(&bundle, vc_bundle(&[("mfc140u.dll_amd64", &third)])).unwrap();
        let report = p.install_vc_redist(&bundle).unwrap();
        assert!(report[0].starts_with("redist: kept the prefix's own System32\\mfc140u.dll"), "{report:?}");
        assert_eq!(fs::read(&dll).unwrap(), b"the program's own");
        assert!(p.install_vc_redist(&bundle).unwrap().is_empty(), "and the prefix is current");
        // A bundle without MFC is an error that changes nothing.
        fs::write(&bundle, vc_bundle(&[("other.dll_amd64", &third)])).unwrap();
        assert!(p.install_vc_redist(&bundle).is_err());
        assert_eq!(fs::read(&dll).unwrap(), b"the program's own");
        assert!(p.install_vc_redist(&base.join("absent.exe")).is_err());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn the_redist_marker_round_trips() {
        let m = RedistMarker {
            source: "/s/a = b/VC_redist.x64.exe".into(),
            size: "18863152".into(),
            mtime: "1765000000.000000001".into(),
            sha256: "ab".into(),
            dlls: vec![RedistDll { name: "mfc140u.dll".into(), version: "14.52.37025.0".into(), sha256: "cd".into() }],
        };
        assert_eq!(RedistMarker::parse(&m.text()), m);
        assert_eq!(RedistMarker::parse("garbage\ndll = too few\n"), RedistMarker::default());
    }

    #[test]
    fn home_contract() {
        assert!(default_path(None).is_err());
        assert!(default_path(Some("".into())).is_err());
        assert!(default_path(Some("relative".into())).is_err());
        assert_eq!(
            default_path(Some("/home/test".into())).unwrap(),
            Path::new("/home/test/.local/share/minwine/prefix")
        );
    }

    #[test]
    fn existing_case_variants_and_unrepresentable_paths() {
        use std::os::unix::ffi::OsStringExt;
        let base = std::env::temp_dir().join(format!("minwine-prefix-case-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let system = base.join("drive_c/windows/system32");
        fs::create_dir_all(&system).unwrap();
        fs::write(system.join("NTDLL.DLL"), b"user version").unwrap();
        let p = Prefix::new(&base, Some("CON")).unwrap();
        p.install(&base.join("absent-source")).unwrap();
        assert_eq!(p.user, "minwine");
        assert!(!base.join("drive_c/Windows").exists());
        assert_eq!(fs::read(system.join("NTDLL.DLL")).unwrap(), b"user version");
        for name in [std::ffi::OsString::from("bad:name"), std::ffi::OsString::from_vec(vec![0xff])] {
            let path = base.join(name);
            fs::create_dir(&path).unwrap();
            assert!(p.dos_path(&path).is_err());
        }
        fs::remove_dir_all(base).unwrap();
    }

    /// A complete prefix is recognised, and one that lost a directory or has
    /// one in another case is repaired as a new one is (D1068).
    #[test]
    fn a_later_start_makes_what_is_missing_and_reuses_other_cases() {
        let base = std::env::temp_dir().join(format!("minwine-prefix-repair-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let c = Prefix::new(&base, Some("tester")).unwrap().drive_c;
        fs::remove_dir(c.join("Windows/Temp")).unwrap();
        fs::remove_dir_all(c.join("Users/tester/AppData/Local")).unwrap();
        let store = c.join("Windows/WinSxS/Manifests");
        fs::remove_file(store.join(manifest::store::FILES[0].0)).unwrap();
        fs::rename(c.join("ProgramData"), c.join("PROGRAMDATA")).unwrap();
        fs::rename(c.join("Windows/System32"), c.join("Windows/system32")).unwrap();
        let p = Prefix::new(&base, Some("tester")).unwrap();
        assert!(c.join("Windows/Temp").is_dir() && c.join("Users/tester/AppData/Local/Temp").is_dir());
        assert_eq!(fs::read_to_string(store.join(manifest::store::FILES[0].0)).unwrap(), manifest::store::FILES[0].1);
        assert!(!c.join("ProgramData").exists() && !c.join("Windows/System32").exists());
        assert_eq!(p.system32(), c.join("Windows/system32"));
        // A file where a directory belongs is still an error.
        fs::remove_dir(c.join("work")).unwrap();
        fs::write(c.join("work"), b"").unwrap();
        assert!(Prefix::new(&base, Some("tester")).is_err());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn concurrent_initialization_preserves_files_and_installs_complete_dlls() {
        let base = std::env::temp_dir().join(format!("minwine-prefix-unit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let source = base.join("source");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("ntdll.dll"), vec![0x42; 65536]).unwrap();
        let prefix = base.join("prefix");
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    let p = Prefix::new(&prefix, Some("test")).unwrap();
                    p.install(&source).unwrap();
                    assert_eq!(fs::read(p.drive_c.join("Windows/System32/ntdll.dll")).unwrap(), vec![0x42; 65536]);
                });
            }
        });
        let p = Prefix::new(&prefix, Some("test")).unwrap();
        fs::write(p.drive_c.join("Windows/System32/USER32.DLL"), b"user").unwrap();
        fs::write(source.join("ntdll.dll"), b"new build").unwrap();
        fs::write(source.join("user32.dll"), b"build").unwrap();
        p.install(&source).unwrap();
        assert_eq!(fs::read(p.drive_c.join("Windows/System32/ntdll.dll")).unwrap(), vec![0x42; 65536]);
        assert!(!p.drive_c.join("Windows/System32/user32.dll").exists());
        assert_eq!(p.dos_path(&p.drive_c.join("Users/test")).unwrap(), r"C:\Users\test");
        assert!(p.dos_path(&source).unwrap().starts_with(r"Z:\"));
        assert_eq!(p.dos_path(Path::new("/")).unwrap(), r"Z:\");
        assert_eq!(Prefix::new(&prefix, Some("../invalid")).unwrap().user, "minwine");
        // One registry store, made once by the concurrent set-ups.
        let store = registry::Store::open(&prefix, "ignored").unwrap();
        assert!(store.sid().starts_with("S-1-5-21-"));
        let profile = format!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\{}", store.sid());
        let comps: Vec<Vec<u16>> = profile.split('\\').map(registry::utf16).collect();
        let refs: Vec<&[u16]> = comps.iter().map(Vec::as_slice).collect();
        let image = store
            .hive(registry::HiveKind::Machine)
            .read(|t| {
                let id = t.lookup(registry::ROOT, &refs)?;
                t.key(id)?.value(&registry::utf16("ProfileImagePath")).map(|v| v.data.clone())
            })
            .unwrap();
        assert_eq!(image, Some(registry::seed::sz(r"C:\Users\test")));
        drop(store);
        fs::remove_dir_all(base).unwrap();
    }
}
