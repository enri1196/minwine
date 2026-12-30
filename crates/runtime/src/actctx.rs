//! The process's activation contexts at startup (D314, D316): the exe's
//! manifest compiled with its dependencies, and the system default
//! context, both placed before ntdll's initialization and named by the PEB.

use manifest::blob::{ASM_PRIVATE, ASM_STORE};
use manifest::compile::{self, Ident, Source};
use manifest::{Error, installed, schema, store, text};
use nt_types::NtStatus;

/// One manifest the context is built from.
struct Item {
    text: String,
    dir: String,
    manifest: String,
    flags: u32,
}

/// The files a context is built from, by NT path: [`crate::Runtime`]'s, over
/// NT file requests, or a test's function that reads.
pub trait Files {
    fn read(&self, path: &str) -> Result<Vec<u8>, NtStatus>;
    /// The names in a directory; none when it cannot be read.
    fn list(&self, _directory: &str) -> Vec<String> {
        Vec::new()
    }
}

impl<F: Fn(&str) -> Result<Vec<u8>, NtStatus>> Files for F {
    fn read(&self, path: &str) -> Result<Vec<u8>, NtStatus> {
        self(path)
    }
}

/// [`installed::resolve`]'s view of the store.
struct Installed<'r>(&'r dyn Files);

impl installed::Store for Installed<'_> {
    fn list(&mut self, _prefix: &str, f: &mut dyn FnMut(&str)) {
        for name in self.0.list(&format!(r"\??\{}", store::DIR)) {
            f(&name);
        }
    }
    fn text(&mut self, name: &str, f: &mut dyn FnMut(&str) -> Result<(), Error>) -> Result<(), Error> {
        let bytes = self.0.read(&format!(r"\??\{}\{name}", store::DIR)).map_err(|_| Error::MissingDependency)?;
        f(&decode(&bytes)?)
    }
}

/// Manifests read through NT file requests.
struct HostSource<'r> {
    files: &'r dyn Files,
    /// The application directory, without a trailing backslash.
    app_dir: String,
    /// The process's architecture in the store (D1153).
    arch: &'static str,
    items: Vec<Item>,
}

fn decode(bytes: &[u8]) -> Result<String, Error> {
    let mut scratch = vec![0u8; text::scratch_len(bytes)];
    Ok(text::decode(bytes, &mut scratch)?.to_string())
}

/// The identity a manifest declares for itself.
struct OwnIdentity(Option<Ident>);

impl<'a> schema::Visitor<'a> for OwnIdentity {
    fn identity(&mut self, id: &schema::Identity<'a>) -> Result<(), Error> {
        self.0 = Some(Ident::of(id, false)?);
        Ok(())
    }
}

impl HostSource<'_> {
    fn add(&mut self, text: String, dir: String, manifest: String, flags: u32) -> usize {
        if let Some(i) = self.items.iter().position(|it| it.manifest.eq_ignore_ascii_case(&manifest)) {
            return i;
        }
        self.items.push(Item { text, dir, manifest, flags });
        self.items.len() - 1
    }

    /// A private assembly at `path` (D316): its own identity must name the
    /// same assembly and, when one was asked for, the same version.
    fn private(&mut self, path: &str, id: &Ident) -> Result<Option<usize>, Error> {
        let Ok(bytes) = self.files.read(&format!(r"\??\{path}")) else { return Ok(None) };
        let text = decode(&bytes)?;
        let mut own = OwnIdentity(None);
        schema::parse(&text, &mut own)?;
        let Some(own) = own.0 else { return Ok(None) };
        if !own.name.as_str().eq_ignore_ascii_case(id.name.as_str())
            || (id.version.is_some() && own.version != id.version)
        {
            return Ok(None);
        }
        let dir = path.rsplit_once('\\').map_or(String::new(), |(d, _)| d.to_string());
        Ok(Some(self.add(text, dir, path.to_string(), ASM_PRIVATE)))
    }
}

impl Source for HostSource<'_> {
    fn text(&self, i: usize) -> &str {
        &self.items[i].text
    }
    fn dir(&self, i: usize) -> &str {
        &self.items[i].dir
    }
    fn manifest_path(&self, i: usize) -> &str {
        &self.items[i].manifest
    }
    fn flags(&self, i: usize) -> u32 {
        self.items[i].flags
    }

    fn load(&mut self, _from: usize, id: &Ident) -> Result<Option<usize>, Error> {
        // The store: the prefix's file, or the same built-in text when an
        // older prefix lacks it.
        let mut buf = [0u8; 512];
        if let Some(name) = store::file_name(id, self.arch, &mut buf) {
            let path = format!(r"{}\{name}", store::DIR);
            let text = match self.files.read(&format!(r"\??\{path}")) {
                Ok(bytes) => Some(decode(&bytes)?),
                Err(_) => store::FILES.iter().find(|(n, _)| *n == name).map(|(_, t)| t.to_string()),
            };
            if let Some(text) = text {
                return Ok(Some(self.add(text, store::FILES_DIR.to_string(), path, ASM_STORE)));
            }
        }
        // An assembly an installer put into the store (D1195).
        if let Some(file) = installed::resolve(&mut Installed(self.files), id, self.arch)? {
            let file = file.as_str();
            let path = format!(r"{}\{file}", store::DIR);
            let bytes = self.files.read(&format!(r"\??\{path}")).map_err(|_| Error::MissingDependency)?;
            let dir = format!(r"{}\{}", installed::ROOT, installed::entry_of(file));
            return Ok(Some(self.add(decode(&bytes)?, dir, path, ASM_STORE)));
        }
        // Private assemblies, in Microsoft's documented probing order for
        // manifest files.
        let name = id.name.as_str();
        if name.is_empty() || name.contains(['\\', '/', ':']) || name == "." || name == ".." {
            return Ok(None);
        }
        let app = self.app_dir.clone();
        if let Some(i) = self.private(&format!(r"{app}\{name}.manifest"), id)? {
            return Ok(Some(i));
        }
        if let Some(i) = self.private(&format!(r"{app}\{name}\{name}.manifest"), id)? {
            return Ok(Some(i));
        }
        // One that minwine has built in (D1637).
        Ok(store::fallback(id, self.arch).map(|(file, text)| {
            self.add(text.to_string(), store::FILES_DIR.to_string(), format!(r"{}\{file}", store::DIR), ASM_STORE)
        }))
    }
}

fn build(src: &mut HostSource<'_>) -> Result<Vec<u8>, Error> {
    let r = compile::roster(src)?;
    let n = compile::compile(src, &r, &mut [])?;
    let mut out = vec![0u8; n];
    compile::compile(src, &r, &mut out)?;
    Ok(out)
}

/// The exe's compiled context, `None` without a manifest: its
/// `RT_MANIFEST` ID 1 resource in any language, otherwise
/// `<exe>.manifest` (D314, run r1). A 32-bit (`wow64`) process has the
/// store's x86 assemblies (D1153).
pub fn process_context(files: &dyn Files, image_path: &str, exe: &[u8], wow64: bool) -> Result<Option<Vec<u8>>, Error> {
    let (bytes, manifest_path) = match pe::resource_file::resource(exe, RT_MANIFEST, 1) {
        Ok(Some(b)) => (b.to_vec(), image_path.to_string()),
        _ => {
            let path = format!("{image_path}.manifest");
            match files.read(&format!(r"\??\{path}")) {
                Ok(b) => (b, path),
                Err(_) => return Ok(None),
            }
        }
    };
    context(files, image_path, manifest_path, &bytes, wow64).map(Some)
}

/// The compiled context of a DLL's own `manifest`, its `RT_MANIFEST` ID
/// [`DLL_MANIFEST`] resource, for its static imports and its entry point
/// (D1625). Private assemblies are looked for beside the DLL.
pub fn dll_context(files: &dyn Files, path: &str, manifest: &[u8], wow64: bool) -> Result<Vec<u8>, Error> {
    context(files, path, path.to_string(), manifest, wow64)
}

/// `RT_MANIFEST` and `ISOLATIONAWARE_MANIFEST_RESOURCE_ID`.
pub const RT_MANIFEST: u32 = 24;
pub const DLL_MANIFEST: u32 = 2;

fn context(
    files: &dyn Files,
    image_path: &str,
    manifest_path: String,
    manifest: &[u8],
    wow64: bool,
) -> Result<Vec<u8>, Error> {
    let text = decode(manifest)?;
    let app_dir = image_path.rsplit_once('\\').map_or(String::new(), |(d, _)| d.to_string());
    let arch = if wow64 { store::X86 } else { store::AMD64 };
    let mut src = HostSource { files, app_dir: app_dir.clone(), arch, items: Vec::new() };
    src.items.push(Item { text, dir: app_dir, manifest: manifest_path, flags: 0 });
    build(&mut src)
}

/// The path a compiled context gives the DLL `name` (D1198): that of an
/// assembly's `<file>`, as `RtlDosApplyFileIsolationRedirection_Ustr` and
/// Windows' loader look it up; `None` when no assembly has such a file.
pub fn dll_path(blob: &[u8], name: &str) -> Option<String> {
    let b = manifest::blob::Blob::new(blob).ok()?;
    let found = b.find(manifest::blob::S_DLL, name.encode_utf16())?;
    String::from_utf16(&b.units(b.dll_path(&found)).collect::<Vec<u16>>()).ok()
}

/// Whether a compiled context asks for `requireAdministrator` (D1138).
pub fn requires_administrator(blob: &[u8]) -> bool {
    const REQUIRE_ADMINISTRATOR: u32 = 3;
    manifest::blob::Blob::new(blob).is_ok_and(|b| b.run_level().0 == REQUIRE_ADMINISTRATOR)
}

/// A setting of a compiled context (`namespace`, `name`), as text.
pub fn setting(blob: &[u8], namespace: &str, name: &str) -> Option<String> {
    let b = manifest::blob::Blob::new(blob).ok()?;
    let ns: Vec<u16> = namespace.encode_utf16().collect();
    let n: Vec<u16> = name.encode_utf16().collect();
    let v = b.setting(&ns, &n)?;
    Some(String::from_utf16_lossy(&b.units(v).collect::<Vec<u16>>()))
}

/// The system default context: Common-Controls 5.82 (D316), compiled by the
/// build script (D1066).
pub const SYSTEM_DEFAULT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/system_default.actctx"));
/// The same for a 32-bit process (D1153).
pub const SYSTEM_DEFAULT_X86: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/system_default_x86.actctx"));

#[cfg(test)]
mod tests {
    use super::*;
    use manifest::blob::{self, Blob};

    const ROOT: &str = concat!(
        "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">",
        "<dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" ",
        "version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/>",
        "</dependentAssembly></dependency>",
        "<dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Vendor.Lib\" version=\"1.2.0.0\" ",
        "processorArchitecture=\"amd64\"/></dependentAssembly></dependency></assembly>"
    );
    const LIB: &str = concat!(
        "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">",
        "<assemblyIdentity type=\"win32\" name=\"Vendor.Lib\" version=\"1.2.0.0\" processorArchitecture=\"amd64\"/>",
        "<file name=\"vlib.dll\"/></assembly>"
    );

    fn files(path: &str) -> Result<Vec<u8>, NtStatus> {
        match path {
            r"\??\C:\app\a.exe.manifest" => Ok(ROOT.as_bytes().to_vec()),
            r"\??\C:\app\Vendor.Lib\Vendor.Lib.manifest" => Ok(LIB.as_bytes().to_vec()),
            _ => Err(NtStatus::OBJECT_NAME_NOT_FOUND),
        }
    }

    #[test]
    fn an_external_manifest_with_store_and_private_dependencies() {
        let b = process_context(&files, r"C:\app\a.exe", b"not a PE", false).unwrap().unwrap();
        let blob = Blob::new(&b).unwrap();
        assert_eq!(blob.count(blob::S_ASSEMBLY), 3);
        assert_eq!(blob.assembly(1).flags, ASM_STORE, "the store's built-in text when the prefix lacks the file");
        assert_eq!(blob.assembly(2).flags, ASM_PRIVATE, "the subdirectory probe");
        let f = blob.find(blob::S_DLL, "vlib.dll".encode_utf16()).unwrap();
        let path: String = char::decode_utf16(blob.units(blob.dll_path(&f))).map(|c| c.unwrap()).collect();
        assert_eq!(path, r"C:\app\Vendor.Lib\vlib.dll");
    }

    #[test]
    fn no_manifest_a_wrong_private_version_and_a_bad_manifest() {
        assert_eq!(process_context(&files, r"C:\app\b.exe", b"x", false).unwrap(), None);
        let wrong = |p: &str| -> Result<Vec<u8>, NtStatus> {
            match p {
                r"\??\C:\app\a.exe.manifest" => Ok(ROOT.as_bytes().to_vec()),
                r"\??\C:\app\Vendor.Lib.manifest" => Ok(LIB.replace("1.2.0.0", "1.3.0.0").into_bytes()),
                _ => Err(NtStatus::OBJECT_NAME_NOT_FOUND),
            }
        };
        assert_eq!(process_context(&wrong, r"C:\app\a.exe", b"x", false), Err(Error::MissingDependency));
        let empty = |_: &str| -> Result<Vec<u8>, NtStatus> { Ok(Vec::new()) };
        assert_eq!(process_context(&empty, r"C:\app\a.exe", b"x", false), Err(Error::Empty));
    }

    /// An installed assembly is found through its publisher policy, its
    /// files in its own directory; without the policy only the exact version
    /// is (D1195).
    #[test]
    fn an_installed_assembly_through_its_publisher_policy() {
        struct Disk(Vec<(String, String)>);
        impl Files for Disk {
            fn read(&self, path: &str) -> Result<Vec<u8>, NtStatus> {
                let found = self.0.iter().find(|(p, _)| p.eq_ignore_ascii_case(path));
                found.map(|(_, t)| t.clone().into_bytes()).ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)
            }
            fn list(&self, directory: &str) -> Vec<String> {
                let dir = format!("{directory}\\");
                self.0.iter().filter_map(|(p, _)| p.strip_prefix(&dir).map(str::to_string)).collect()
            }
        }
        let open = "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">";
        let id = |name: &str, version: &str| {
            format!(
                "<assemblyIdentity type=\"win32\" name=\"{name}\" version=\"{version}\" \
                 processorArchitecture=\"x86\" publicKeyToken=\"0123456789abcdef\"/>"
            )
        };
        let entry = |name: &str, v: [u16; 4]| {
            installed::entry_name("x86", name, "0123456789abcdef", v).unwrap().as_str().to_string()
        };
        let lib = entry("Vendor.CRT", [9, 0, 300, 1]);
        let policy = entry("policy.9.0.Vendor.CRT", [9, 0, 300, 1]);
        let file = |e: &str| format!(r"\??\{}\{e}.manifest", store::DIR);
        let mut disk = Disk(vec![
            (
                r"\??\C:\app\a.exe.manifest".into(),
                format!(
                    "{open}<dependency><dependentAssembly>{}</dependentAssembly></dependency></assembly>",
                    id("Vendor.CRT", "9.0.200.8")
                ),
            ),
            (file(&lib), format!("{open}{}<file name=\"vcrt.dll\"/></assembly>", id("Vendor.CRT", "9.0.300.1"))),
            (
                file(&policy),
                format!(
                    "{open}{}<dependency><dependentAssembly>{}<bindingRedirect oldVersion=\"9.0.0.0-9.0.200.8\" \
                     newVersion=\"9.0.300.1\"/></dependentAssembly></dependency></assembly>",
                    id("policy.9.0.Vendor.CRT", "9.0.300.1"),
                    id("Vendor.CRT", "0.0.0.0")
                ),
            ),
        ]);
        let b = process_context(&disk, r"C:\app\a.exe", b"x", true).unwrap().unwrap();
        let blob = Blob::new(&b).unwrap();
        assert_eq!((blob.assembly(1).version, blob.assembly(1).flags), ([9, 0, 300, 1], ASM_STORE));
        assert_eq!(dll_path(&b, "VCRT.dll"), Some(format!(r"C:\Windows\WinSxS\{lib}\vcrt.dll")));
        assert_eq!(dll_path(&b, "other.dll"), None);
        let none = Err(Error::MissingDependency);
        assert_eq!(process_context(&disk, r"C:\app\a.exe", b"x", false), none, "another width's");
        disk.0.pop();
        assert_eq!(process_context(&disk, r"C:\app\a.exe", b"x", true), none, "no policy, another version");
    }

    /// The built-in Visual C++ 2005 runtime serves a program when neither the store
    /// nor its folder has the assembly (D1637).
    #[test]
    fn the_built_in_visual_cxx_2005_runtime_comes_last() {
        const TOKEN: &str = "1fc8b3b9a1e18e3b";
        let open = "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">";
        let id = |version: &str, arch: &str| {
            format!(
                "<assemblyIdentity type=\"win32\" name=\"Microsoft.VC80.CRT\" version=\"{version}\" \
                 processorArchitecture=\"{arch}\" publicKeyToken=\"{TOKEN}\"/>"
            )
        };
        let genuine = format!("{open}{}<file name=\"msvcr80.dll\"/></assembly>", id("8.0.50727.762", "x86"));
        let entry = installed::entry_name("x86", "Microsoft.VC80.CRT", TOKEN, [8, 0, 50727, 762]).unwrap();
        struct Disk(Vec<(String, String)>);
        impl Files for Disk {
            fn read(&self, path: &str) -> Result<Vec<u8>, NtStatus> {
                let found = self.0.iter().find(|(p, _)| p.eq_ignore_ascii_case(path));
                found.map(|(_, t)| t.clone().into_bytes()).ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)
            }
            fn list(&self, directory: &str) -> Vec<String> {
                let dir = format!("{directory}\\");
                self.0.iter().filter_map(|(p, _)| p.strip_prefix(&dir).map(str::to_string)).collect()
            }
        }
        let run = |version: &str, arch: &str, more: Option<&str>| {
            let mut disk = Disk(vec![(
                r"\??\C:\app\a.exe.manifest".into(),
                format!(
                    "{open}<dependency><dependentAssembly>{}</dependentAssembly></dependency></assembly>",
                    id(version, arch)
                ),
            )]);
            disk.0.extend(more.map(|path| (path.to_string(), genuine.clone())));
            process_context(&disk, r"C:\app\a.exe", b"x", arch == "x86").map(|b| dll_path(&b.unwrap(), "MSVCR80.dll"))
        };
        let built_in = Ok(Some(format!(r"{}\msvcr80.dll", store::FILES_DIR)));
        for version in ["8.0.50608.0", "8.0.50727.42", "8.0.50727.762", "8.0.50727.6195"] {
            assert_eq!(run(version, "x86", None), built_in, "{version}");
        }
        for (version, arch) in [("8.0.60000.0", "x86"), ("8.0.50727.762", "amd64")] {
            assert_eq!(run(version, arch, None), Err(Error::MissingDependency), "{version} {arch}");
        }
        let store = format!(r"\??\{}\{}.manifest", store::DIR, entry.as_str());
        let in_store = format!(r"{}\{}\msvcr80.dll", installed::ROOT, entry.as_str());
        assert_eq!(run("8.0.50727.762", "x86", Some(&store)), Ok(Some(in_store)), "an installed one");
        let private = r"\??\C:\app\Microsoft.VC80.CRT.manifest";
        assert_eq!(run("8.0.50727.762", "x86", Some(private)), Ok(Some(r"C:\app\msvcr80.dll".into())), "a private one");
    }

    /// Visual Studio's own dependency line names the program's architecture
    /// (D1153): each width finds its own, and not the other's.
    #[test]
    fn a_process_finds_the_common_controls_of_its_width() {
        let run = |arch: &str, wow64: bool| {
            let m = format!(
                "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\"><dependency>\
                 <dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" \
                 version=\"6.0.0.0\" processorArchitecture=\"{arch}\" publicKeyToken=\"6595b64144ccf1df\" \
                 language=\"*\"/></dependentAssembly></dependency></assembly>"
            );
            let files = |p: &str| match p {
                r"\??\C:\app\a.exe.manifest" => Ok(m.clone().into_bytes()),
                _ => Err(NtStatus::OBJECT_NAME_NOT_FOUND),
            };
            process_context(&files, r"C:\app\a.exe", b"x", wow64).map(|b| {
                let b = b.unwrap();
                Blob::new(&b).unwrap().assembly(1).version
            })
        };
        for (arch, wow64) in [("amd64", false), ("*", false), ("x86", true), ("X86", true), ("*", true)] {
            assert_eq!(run(arch, wow64), Ok([6, 0, 26100, 8037]), "{arch} {wow64}");
        }
        assert_eq!(run("x86", false), Err(Error::MissingDependency));
        assert_eq!(run("amd64", true), Err(Error::MissingDependency));
    }

    #[test]
    fn the_system_default_redirects_comctl32_to_5_82() {
        let blob = Blob::new(SYSTEM_DEFAULT).unwrap();
        assert_eq!(blob.assembly(0).version, [5, 82, 19041, 1]);
        assert!(blob.find(blob::S_DLL, "comctl32.dll".encode_utf16()).is_some());
        assert!(blob.find(blob::S_CLASS, "Button".encode_utf16()).is_some());
    }

    /// D1066: the built context is the one the store's manifest compiles to
    /// here.
    #[test]
    fn the_built_system_default_is_the_compiled_one() {
        let none = |_: &str| -> Result<Vec<u8>, NtStatus> { Err(NtStatus::OBJECT_NAME_NOT_FOUND) };
        for (i, built) in [(1, SYSTEM_DEFAULT), (3, SYSTEM_DEFAULT_X86)] {
            let mut src = HostSource { files: &none, app_dir: String::new(), arch: store::AMD64, items: Vec::new() };
            src.items.push(Item {
                text: store::FILES[i].1.to_string(),
                dir: store::FILES_DIR.to_string(),
                manifest: format!(r"{}\{}", store::DIR, store::FILES[i].0),
                flags: ASM_STORE,
            });
            assert!(build(&mut src).unwrap() == built);
        }
    }
}
