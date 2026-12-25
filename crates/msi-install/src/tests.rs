//! The install against a model of the machine: an in-memory registry with
//! the 32-bit view of `HKLM\Software` under `WOW6432Node`, and an
//! in-memory file system. The package is `tests/fixtures/msi/install.msi`
//! (D925), read through msi-package.

use std::alloc::System;
use std::collections::{BTreeMap, BTreeSet};
use std::string::{String, ToString};
use std::vec::Vec as StdVec;
use std::{format, vec};

use alloc::vec::Vec;

use crate::actions::{self, Stop};
use crate::session::{Init, Session};
use crate::{
    ERROR_INSTALL_FAILURE, ERROR_INVALID_COMMAND_LINE, Field, FileInfo, FileSource, Key, Machine, Package, Root, Table,
    Text, value_type,
};

/// `ERROR_FILE_NOT_FOUND`, `ERROR_PATH_NOT_FOUND`, `ERROR_ACCESS_DENIED`.
pub(crate) const FILE_NOT_FOUND: u32 = 2;
const PATH_NOT_FOUND: u32 = 3;
const ACCESS_DENIED: u32 = 5;

pub(crate) fn utf16(s: &str) -> StdVec<u8> {
    let mut out: StdVec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
    out.extend_from_slice(&[0, 0]);
    out
}

/// A key as the model stores it: root, then the path in lower case, with
/// the 32-bit view of `HKLM\Software` moved under `WOW6432Node`.
type KeyId = (Root, String);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Fake {
    /// Key → value name (lower case) → (type, data).
    pub keys: BTreeMap<KeyId, BTreeMap<String, (u32, StdVec<u8>)>>,
    /// Lower-case path → (path as written, bytes, information).
    pub files: BTreeMap<String, (String, StdVec<u8>, FileInfo)>,
    pub dirs: BTreeSet<String>,
    /// Writes to a path containing this text fail with access denied.
    pub fail_writes: Option<String>,
    pub log: StdVec<String>,
    /// What a DLL custom action does (D930); `None` fails it.
    pub dll: Option<Dll>,
    /// Whether EXE custom actions start (D932); false fails them.
    pub exe: bool,
    /// The processes started, in order.
    pub processes: StdVec<Process>,
}

/// A process an EXE custom action started (D932). Its exit code is the
/// number after `exit ` in its command line, else 0.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Process {
    pub command: String,
    pub directory: Option<String>,
    /// Whether the program's file was on the machine when it started.
    pub file_present: bool,
    pub waited: bool,
    pub released: bool,
}

/// A DLL custom action's model: the machine, the DLL's path, its entry
/// point and the session's state; the entry's return. Not part of the
/// machine's state: any two compare equal.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Dll(pub fn(&mut Fake, &str, &str, &mut crate::session::State<System>) -> Result<u32, u32>);

impl PartialEq for Dll {
    fn eq(&self, _: &Dll) -> bool {
        true
    }
}

impl Eq for Dll {}

fn id(key: Key<'_>) -> KeyId {
    let path = key.path.trim_matches('\\').to_lowercase();
    let path =
        if key.wow64_32 && key.root == Root::LocalMachine && (path == "software" || path.starts_with("software\\")) {
            format!("software\\wow6432node{}", &path["software".len()..])
        } else {
            path
        };
    (key.root, path)
}

fn parent_of(path: &str) -> Option<&str> {
    path.rfind('\\').map(|i| &path[..i])
}

impl Fake {
    pub fn new() -> Fake {
        let mut f = Fake::default();
        f.dirs.insert("c:".into());
        f
    }

    /// The machine's own values the fixture's searches read.
    pub fn windows() -> Fake {
        let mut f = Fake::new();
        f.set(
            Root::LocalMachine,
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
            "PROCESSOR_ARCHITECTURE",
            value_type::SZ,
            &utf16("AMD64"),
        );
        f.set(
            Root::LocalMachine,
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            "CurrentMajorVersionNumber",
            value_type::DWORD,
            &10u32.to_le_bytes(),
        );
        for d in [r"C:\Program Files", r"C:\Windows", r"C:\Windows\Installer"] {
            f.dirs.insert(d.to_lowercase());
        }
        // The keys every Windows has, so that an uninstall's comparison
        // sees only what the install added.
        use crate::register::{CLASSES, INSTALLER, UNINSTALL, USER_DATA};
        for k in [
            UNINSTALL,
            &format!("{USER_DATA}\\Components"),
            &format!("{USER_DATA}\\Products"),
            &format!("{CLASSES}\\Products"),
            &format!("{CLASSES}\\Features"),
            &format!("{CLASSES}\\UpgradeCodes"),
            &format!("{INSTALLER}\\UpgradeCodes"),
        ] {
            f.create_key(Key { root: Root::LocalMachine, path: k, wow64_32: false }).unwrap();
        }
        f.create_key(Key { root: Root::LocalMachine, path: "SOFTWARE\\WOW6432Node", wow64_32: false }).unwrap();
        f.set(Root::LocalMachine, &format!("{INSTALLER}\\Folders"), "C:\\Windows\\", value_type::SZ, &[0, 0]);
        f.put_file(PACKAGE_PATH, PACKAGE, FileInfo { size: PACKAGE.len() as u64, ..FileInfo::default() });
        f
    }

    pub fn set(&mut self, root: Root, path: &str, name: &str, ty: u32, data: &[u8]) {
        let key = Key { root, path, wow64_32: false };
        self.create_key(key).unwrap();
        self.keys.get_mut(&id(key)).unwrap().insert(name.to_lowercase(), (ty, data.to_vec()));
    }

    /// Value `name` of a key, `wow64_32` for the 32-bit view.
    pub fn value(&self, root: Root, path: &str, wow64_32: bool, name: &str) -> Option<(u32, StdVec<u8>)> {
        self.keys.get(&id(Key { root, path, wow64_32 }))?.get(&name.to_lowercase()).cloned()
    }

    pub fn has_key(&self, root: Root, path: &str, wow64_32: bool) -> bool {
        self.keys.contains_key(&id(Key { root, path, wow64_32 }))
    }

    pub fn file(&self, path: &str) -> Option<&[u8]> {
        self.files.get(&path.to_lowercase()).map(|f| f.1.as_slice())
    }

    pub fn put_file(&mut self, path: &str, data: &[u8], info: FileInfo) {
        let mut d = parent_of(path);
        while let Some(p) = d {
            self.dirs.insert(p.to_lowercase());
            d = parent_of(p);
        }
        self.files.insert(path.to_lowercase(), (path.to_string(), data.to_vec(), info));
    }

    pub fn logged(&self, text: &str) -> bool {
        self.log.iter().any(|l| l.contains(text))
    }

    /// The model without its log, to compare states.
    pub fn state(&self) -> Fake {
        Fake { log: StdVec::new(), fail_writes: None, ..self.clone() }
    }
}

impl Machine<System> for Fake {
    fn read_value(&mut self, key: Key<'_>, name: &str, out: &mut Text<System>) -> Option<u32> {
        let (ty, data) = self.keys.get(&id(key))?.get(&name.to_lowercase())?;
        out.extend_from_slice(data);
        Some(*ty)
    }

    fn write_value(&mut self, key: Key<'_>, name: &str, ty: u32, data: &[u8]) -> Result<(), u32> {
        if self.fail_writes.as_deref().is_some_and(|f| key.path.contains(f)) {
            return Err(ACCESS_DENIED);
        }
        let values = self.keys.get_mut(&id(key)).ok_or(FILE_NOT_FOUND)?;
        values.insert(name.to_lowercase(), (ty, data.to_vec()));
        Ok(())
    }

    fn delete_value(&mut self, key: Key<'_>, name: &str) -> Result<(), u32> {
        let values = self.keys.get_mut(&id(key)).ok_or(FILE_NOT_FOUND)?;
        values.remove(&name.to_lowercase()).map(|_| ()).ok_or(FILE_NOT_FOUND)
    }

    fn key_exists(&mut self, key: Key<'_>) -> bool {
        self.keys.contains_key(&id(key))
    }

    fn create_key(&mut self, key: Key<'_>) -> Result<(), u32> {
        let (root, path) = id(key);
        let mut at = 0;
        loop {
            let end = path[at..].find('\\').map_or(path.len(), |i| at + i);
            self.keys.entry((root, path[..end].to_string())).or_default();
            if end == path.len() {
                return Ok(());
            }
            at = end + 1;
        }
    }

    fn delete_key(&mut self, key: Key<'_>) -> Result<(), u32> {
        let (root, path) = id(key);
        if !self.keys.contains_key(&(root, path.clone())) {
            return Err(FILE_NOT_FOUND);
        }
        let below = format!("{path}\\");
        self.keys.retain(|(r, p), _| *r != root || (*p != path && !p.starts_with(&below)));
        Ok(())
    }

    fn names(&mut self, key: Key<'_>, subkeys: bool, out: &mut Vec<Text<System>, System>) -> bool {
        let (root, path) = id(key);
        let Some(values) = self.keys.get(&(root, path.clone())) else { return false };
        if !subkeys {
            for n in values.keys() {
                out.push(crate::text(&System, n));
            }
            return true;
        }
        let below = format!("{path}\\");
        for (r, p) in self.keys.keys() {
            if *r == root
                && let Some(rest) = p.strip_prefix(&below)
                && !rest.contains('\\')
            {
                out.push(crate::text(&System, rest));
            }
        }
        true
    }

    fn file_info(&mut self, path: &str) -> Option<FileInfo> {
        self.files.get(&path.to_lowercase()).map(|f| f.2)
    }

    fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), u32> {
        if self.fail_writes.as_deref().is_some_and(|f| path.contains(f)) {
            return Err(ACCESS_DENIED);
        }
        if !self.dirs.contains(&parent_of(path).ok_or(PATH_NOT_FOUND)?.to_lowercase()) {
            return Err(PATH_NOT_FOUND);
        }
        let info = FileInfo { size: data.len() as u64, ..FileInfo::default() };
        self.files.insert(path.to_lowercase(), (path.to_string(), data.to_vec(), info));
        Ok(())
    }

    fn move_file(&mut self, from: &str, to: &str) -> Result<(), u32> {
        if !self.dirs.contains(&parent_of(to).ok_or(PATH_NOT_FOUND)?.to_lowercase()) {
            return Err(PATH_NOT_FOUND);
        }
        let (_, data, info) = self.files.remove(&from.to_lowercase()).ok_or(FILE_NOT_FOUND)?;
        self.files.insert(to.to_lowercase(), (to.to_string(), data, info));
        Ok(())
    }

    fn copy_file(&mut self, from: &str, to: &str) -> Result<(), u32> {
        let data = self.files.get(&from.to_lowercase()).ok_or(FILE_NOT_FOUND)?.1.clone();
        if self.files.contains_key(&to.to_lowercase()) {
            return Err(80); // ERROR_FILE_EXISTS
        }
        self.write_file(to, &data)
    }

    fn delete_file(&mut self, path: &str) -> Result<(), u32> {
        self.files.remove(&path.to_lowercase()).map(|_| ()).ok_or(FILE_NOT_FOUND)
    }

    fn dir_exists(&mut self, path: &str) -> bool {
        self.dirs.contains(&path.to_lowercase())
    }

    fn create_dir(&mut self, path: &str) -> Result<(), u32> {
        if !self.dirs.contains(&parent_of(path).ok_or(PATH_NOT_FOUND)?.to_lowercase()) {
            return Err(PATH_NOT_FOUND);
        }
        self.dirs.insert(path.to_lowercase());
        Ok(())
    }

    fn remove_dir(&mut self, path: &str) -> Result<(), u32> {
        if !self.dir_is_empty(path) {
            return Err(145); // ERROR_DIR_NOT_EMPTY
        }
        self.dirs.remove(&path.to_lowercase()).then_some(()).ok_or(FILE_NOT_FOUND)
    }

    fn dir_is_empty(&mut self, path: &str) -> bool {
        let below = format!("{}\\", path.to_lowercase());
        !self.files.keys().any(|f| f.starts_with(&below)) && !self.dirs.iter().any(|d| d.starts_with(&below))
    }

    fn today(&mut self) -> u32 {
        20261215
    }

    fn log(&mut self, line: &str) {
        self.log.push(line.to_string());
    }

    fn run_dll(&mut self, path: &str, entry: &str, state: &mut crate::session::State<System>) -> Result<u32, u32> {
        let dll = self.dll.ok_or(FILE_NOT_FOUND)?;
        (dll.0)(self, path, entry, state)
    }

    fn start_process(&mut self, command_line: &str, directory: Option<&str>) -> Result<u64, u32> {
        if !self.exe {
            return Err(FILE_NOT_FOUND);
        }
        let program = command_line.strip_prefix('"').and_then(|c| c.split('"').next()).unwrap_or(command_line);
        let file_present = self.file(program).is_some();
        self.processes.push(Process {
            command: command_line.to_string(),
            directory: directory.map(str::to_string),
            file_present,
            ..Process::default()
        });
        Ok(self.processes.len() as u64)
    }

    fn wait_process(&mut self, process: u64) -> Result<u32, u32> {
        let p = &mut self.processes[process as usize - 1];
        assert!(!p.waited && !p.released, "a process is waited for or released once");
        p.waited = true;
        Ok(p.command.split("exit ").nth(1).and_then(|n| n.trim().parse().ok()).unwrap_or(0))
    }

    fn release_process(&mut self, process: u64) {
        let p = &mut self.processes[process as usize - 1];
        assert!(!p.waited && !p.released, "a process is waited for or released once");
        p.released = true;
    }
}

/// The fixture package, its cabinet's files extracted up front.
pub(crate) struct Fixture {
    package: msi_package::Package,
    files: BTreeMap<String, StdVec<u8>>,
}

pub(crate) const PACKAGE: &[u8] = include_bytes!("../../../tests/fixtures/msi/install.msi");

impl Fixture {
    pub fn open() -> Fixture {
        let mut package = msi_package::Package::open(PACKAGE.to_vec()).expect("the fixture opens");
        let dirs = package.directories(&|_| None).expect("directories");
        let mut files = BTreeMap::new();
        for f in package.files(&dirs).expect("files") {
            // broken.txt is not in the cabinet (D925).
            if let Ok(mut got) = package.extract(core::slice::from_ref(&f)) {
                let (k, b) = got.remove(0);
                files.insert(k, b);
            }
        }
        Fixture { package, files }
    }
}

impl Package<System> for Fixture {
    fn table(&mut self, name: &str) -> Result<Option<Table<System>>, u32> {
        let Some(t) = self.package.table(name).map_err(|_| ERROR_INSTALL_FAILURE)? else { return Ok(None) };
        let mut columns = Vec::new_in(System);
        for c in &t.columns {
            columns.push(crate::text(&System, c));
        }
        let mut rows = Vec::new_in(System);
        for r in &t.rows {
            let mut row = Vec::new_in(System);
            for v in r {
                row.push(match v {
                    msi_package::Value::Null => Field::Null,
                    msi_package::Value::Int(i) => Field::Int(*i),
                    msi_package::Value::Str(s) => Field::Str(crate::text(&System, s)),
                    // A stream column: the install reads none.
                    msi_package::Value::Binary => Field::Null,
                });
            }
            rows.push(row);
        }
        Ok(Some(Table { columns, rows }))
    }

    fn file(&mut self, source: FileSource<'_>, out: &mut Text<System>) -> Result<(), u32> {
        match source {
            FileSource::Cabinet { cabinet: "#fixture.cab", key } => {
                // 1334: the file is not in the cabinet.
                out.extend_from_slice(self.files.get(key).ok_or(1334u32)?);
                Ok(())
            }
            _ => Err(FILE_NOT_FOUND),
        }
    }

    fn word_count(&mut self) -> i32 {
        2
    }

    fn package_code(&mut self, out: &mut Text<System>) {
        out.extend_from_slice(b"{4D696E77-696E-4500-8000-0000000000AA}");
    }
}

pub(crate) const SYSTEM_PROPERTIES: &[(&str, &str)] = &[
    ("ProgramFiles64Folder", "C:\\Program Files\\"),
    ("ProgramFilesFolder", "C:\\Program Files (x86)\\"),
    ("WindowsFolder", "C:\\Windows\\"),
    ("ROOTDRIVE", "C:\\"),
    ("VersionNT", "603"),
    ("VersionNT64", "603"),
    ("INSTALLLEVEL", "1"),
];

const PACKAGE_PATH: &str = "C:\\packages\\install.msi";

pub(crate) fn init(command_line: &str) -> Init<'_> {
    Init { system: SYSTEM_PROPERTIES, environment: &[], command_line, package_path: PACKAGE_PATH }
}

const INSTALL: &str = "C:\\Program Files\\Minwine Fixture";
const KEY: &str = "SOFTWARE\\MinwineFixture";

/// The fixture's execute sequence up to `InstallFinalize`, without the
/// registration actions, run one by one.
const ACTIONS: &[&str] = &[
    "AppSearch",
    "LaunchConditions",
    "ValidateProductID",
    "CostInitialize",
    "FileCost",
    "SetGreeting",
    "CostFinalize",
    "SetDataDir",
    "InstallValidate",
    "InstallInitialize",
    "RemoveRegistryValues",
    "RemoveFiles",
    "InstallFiles",
    "WriteRegistryValues",
    "InstallFinalize",
];

/// Run `ACTIONS` with `command_line`: the first failure.
fn run(machine: &mut Fake, command_line: &str) -> Result<(), (&'static str, Stop)> {
    let mut package = Fixture::open();
    let mut s = Session::new(System, &mut package, machine);
    actions::prepare(&mut s, &init(command_line)).map_err(|e| ("prepare", e))?;
    for a in ACTIONS {
        actions::action(&mut s, a).map_err(|e| (*a, e))?;
    }
    Ok(())
}

fn sz(machine: &Fake, path: &str, name: &str) -> Option<String> {
    let (ty, data) = machine.value(Root::LocalMachine, path, false, name)?;
    assert!(ty == value_type::SZ || ty == value_type::EXPAND_SZ, "{name}: type {ty}");
    let units: StdVec<u16> = data.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    Some(String::from_utf16(&units).unwrap().trim_end_matches('\0').to_string())
}

#[test]
fn the_fixture_installs_its_files() {
    let mut m = Fake::windows();
    run(&mut m, "").unwrap();
    let files = crate_files();
    assert_eq!(m.file(&format!("{INSTALL}\\app.txt")), Some(&files["app.txt"][..]));
    // The long name of `readme.txt|Read Me.txt`.
    assert_eq!(m.file(&format!("{INSTALL}\\Read Me.txt")), Some(&files["readme.txt"][..]));
    // SetDataDir (type 35) moved DATADIR after CostFinalize.
    assert_eq!(m.file(&format!("{INSTALL}\\Data Set\\data.bin")), Some(&files["data.bin"][..]));
    assert_eq!(m.file(&format!("{INSTALL}\\data\\data.bin")), None);
    assert_eq!(m.file(&format!("{INSTALL}\\legacy.txt")), Some(&files["legacy.txt"][..]));
    // Extra's level is above INSTALLLEVEL; Broken's condition is false.
    assert_eq!(m.file(&format!("{INSTALL}\\extra.txt")), None);
    assert_eq!(m.file(&format!("{INSTALL}\\broken.txt")), None);
    // No backup folder is left.
    assert!(!m.dirs.contains("c:\\config.msi"));
}

fn crate_files() -> BTreeMap<String, StdVec<u8>> {
    Fixture::open().files
}

#[test]
fn the_fixture_writes_its_registry_values() {
    let mut m = Fake::windows();
    run(&mut m, "").unwrap();
    let get = |name: &str| sz(&m, KEY, name);
    assert_eq!(get("").as_deref(), Some("default"));
    assert_eq!(get("Version").as_deref(), Some("1.2.3"));
    assert_eq!(
        m.value(Root::LocalMachine, KEY, false, "Count"),
        Some((value_type::DWORD, 42u32.to_le_bytes().to_vec()))
    );
    assert_eq!(m.value(Root::LocalMachine, KEY, false, "Binary"), Some((value_type::BINARY, vec![1, 2, 0xFF])));
    assert_eq!(m.value(Root::LocalMachine, KEY, false, "Expand").unwrap().0, value_type::EXPAND_SZ);
    assert_eq!(get("Expand").as_deref(), Some("C:\\Program Files\\x"));
    let mut multi = utf16("one");
    multi.extend(utf16("two"));
    multi.extend(utf16("three"));
    multi.extend_from_slice(&[0, 0]);
    assert_eq!(m.value(Root::LocalMachine, KEY, false, "Multi"), Some((value_type::MULTI_SZ, multi)));
    assert_eq!(get("Hash").as_deref(), Some("#literal"));
    // AppSearch's raw values.
    assert_eq!(get("Arch").as_deref(), Some("AMD64"));
    // "#10" written back is a REG_DWORD, as any "#integer" value is.
    assert_eq!(
        m.value(Root::LocalMachine, KEY, false, "Major"),
        Some((value_type::DWORD, 10u32.to_le_bytes().to_vec()))
    );
    // Type 51 and type 35.
    assert_eq!(get("Greeting").as_deref(), Some("Hello from Minwine Fixture"));
    assert_eq!(get("DataDir").as_deref(), Some("C:\\Program Files\\Minwine Fixture\\Data Set\\"));
    // [#file] and [$component] in short form, as the registry gets them.
    assert_eq!(get("AppPath").as_deref(), Some("C:\\Program Files\\Minwine Fixture\\app.txt"));
    assert_eq!(get("CoreDir").as_deref(), Some("C:\\Program Files\\Minwine Fixture\\"));
    assert_eq!(get("Related").as_deref(), Some(""));
    // Root -1 under ALLUSERS=1 is HKLM.
    assert_eq!(sz(&m, "Software\\MinwineFixture\\Auto", "Where").as_deref(), Some("1"));
    // The "+" row creates its key; the "-" row creates nothing (D926).
    assert!(!m.has_key(Root::LocalMachine, "SOFTWARE\\MinwineFixture\\Owned", false));
    assert!(m.has_key(Root::LocalMachine, "SOFTWARE\\MinwineFixture\\Plus", false));
    // A component without msidbComponentAttributes64bit writes the
    // 32-bit view.
    assert_eq!(get("View"), None);
    assert!(m.value(Root::LocalMachine, KEY, true, "View").is_some());
    assert!(m.has_key(Root::LocalMachine, "SOFTWARE\\WOW6432Node\\MinwineFixture", false));
    assert_eq!(get("Extra"), None);
}

#[test]
fn addlocal_all_installs_the_extra_feature() {
    let mut m = Fake::windows();
    run(&mut m, "ADDLOCAL=ALL").unwrap();
    assert!(m.file(&format!("{INSTALL}\\extra.txt")).is_some());
    assert_eq!(sz(&m, KEY, "Extra").as_deref(), Some("1"));
}

#[test]
fn a_per_user_install_writes_root_minus_one_to_hkcu() {
    let mut m = Fake::windows();
    run(&mut m, "ALLUSERS=\"\"").unwrap();
    assert!(m.value(Root::CurrentUser, "Software\\MinwineFixture\\Auto", false, "Where").is_some());
    assert!(!m.has_key(Root::LocalMachine, "Software\\MinwineFixture\\Auto", false));
}

#[test]
fn a_failed_write_rolls_the_whole_script_back() {
    let mut m = Fake::windows();
    // An older copy of app.txt, which the install replaces.
    m.put_file(&format!("{INSTALL}\\app.txt"), b"old", FileInfo::default());
    m.set(Root::LocalMachine, KEY, "Version", value_type::SZ, &utf16("0.9"));
    let before = m.state();
    m.fail_writes = Some("MinwineFixture\\Auto".into());
    let err = run(&mut m, "").unwrap_err();
    assert_eq!(err, ("InstallFinalize", Stop(ERROR_INSTALL_FAILURE)));
    assert_eq!(m.state(), before);
    assert!(m.logged("rolling back"));
}

#[test]
fn a_file_missing_from_the_cabinet_rolls_back() {
    let mut m = Fake::windows();
    let before = m.state();
    // FAIL=1 selects Broken, whose broken.txt is not in the cabinet.
    let err = run(&mut m, "FAIL=1").unwrap_err();
    assert_eq!(err, ("InstallFinalize", Stop(ERROR_INSTALL_FAILURE)));
    assert_eq!(m.state(), before);
}

#[test]
fn a_launch_condition_stops_the_install() {
    let mut m = Fake::windows();
    let err = run(&mut m, "BLOCK=1").unwrap_err();
    assert_eq!(err, ("LaunchConditions", Stop(ERROR_INSTALL_FAILURE)));
    assert!(m.logged("Blocked: Minwine Fixture."));
}

#[test]
fn a_type_19_action_fails_with_its_message() {
    let mut m = Fake::windows();
    let mut package = Fixture::open();
    let mut s = Session::new(System, &mut package, &mut m);
    actions::prepare(&mut s, &init("")).unwrap();
    assert_eq!(actions::action(&mut s, "StopIt"), Err(Stop(ERROR_INSTALL_FAILURE)));
    assert!(m.logged("Stopped by STOP: Minwine Fixture."));
}

#[test]
fn unknown_actions_fail_visibly() {
    let mut m = Fake::windows();
    let mut package = Fixture::open();
    let mut s = Session::new(System, &mut package, &mut m);
    actions::prepare(&mut s, &init("")).unwrap();
    assert_eq!(actions::action(&mut s, "NoSuchAction"), Err(Stop(ERROR_INSTALL_FAILURE)));
    // A table-driven action whose table the package lacks does nothing.
    assert_eq!(actions::action(&mut s, "CreateShortcuts"), Ok(()));
    assert_eq!(actions::action(&mut s, "ScheduleReboot"), Err(Stop(ERROR_INSTALL_FAILURE)));
    // Writing outside InstallInitialize..InstallFinalize is an error.
    actions::action(&mut s, "CostInitialize").unwrap();
    actions::action(&mut s, "CostFinalize").unwrap();
    assert_eq!(actions::action(&mut s, "InstallFiles"), Err(Stop(ERROR_INSTALL_FAILURE)));
}

#[test]
fn the_command_line_sets_properties() {
    let mut m = Fake::windows();
    let mut package = Fixture::open();
    let mut s = Session::new(System, &mut package, &mut m);
    actions::prepare(&mut s, &init("GREETING=\"two words\" INSTALLDIR=D:\\x\\")).unwrap();
    assert_eq!(s.state.get("GREETING"), "two words");
    assert_eq!(s.state.get("INSTALLDIR"), "D:\\x\\");
    assert_eq!(s.state.get("SourceDir"), "C:\\packages\\");
    assert_eq!(s.state.get("OriginalDatabase"), PACKAGE_PATH);
    assert_eq!(s.state.get("ProductCode"), "{4D696E77-696E-4500-8000-000000000001}");
}

#[test]
fn a_bad_command_line_is_refused() {
    let mut m = Fake::windows();
    let mut package = Fixture::open();
    for line in ["A=\"open", "/qn"] {
        let mut s = Session::new(System, &mut package, &mut m);
        assert_eq!(actions::prepare(&mut s, &init(line)), Err(Stop(ERROR_INVALID_COMMAND_LINE)), "{line}");
    }
}

/// `install` with `command_line`: its result.
fn install(m: &mut Fake, command_line: &str) -> u32 {
    let mut package = Fixture::open();
    let r = crate::actions::install(System, &mut package, m, &init(command_line));
    if r != 0 {
        std::eprintln!("{command_line}: {r}: {:#?}", m.log);
    }
    r
}

/// Install the fixture into `m`, which must succeed.
pub(crate) fn install_fixture(m: &mut Fake) {
    assert_eq!(install(m, ""), 0);
}

const PACKED: &str = "77E696D4E69600540800000000000010";

fn hklm(m: &Fake, path: &str, name: &str) -> Option<String> {
    let (ty, data) = m.value(Root::LocalMachine, path, false, name)?;
    Some(match ty {
        value_type::DWORD => u32::from_le_bytes(data[..4].try_into().unwrap()).to_string(),
        value_type::MULTI_SZ => format!("multi:{:?}", data),
        _ => {
            let units: StdVec<u16> = data.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            format!(
                "{}{}",
                if ty == value_type::EXPAND_SZ { "expand:" } else { "" },
                String::from_utf16(&units).unwrap().trim_end_matches('\0')
            )
        }
    })
}

#[test]
fn install_registers_the_product_as_run_49606840429_shows() {
    let mut m = Fake::windows();
    assert_eq!(install(&mut m, ""), 0);
    let uninstall = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{4D696E77-696E-4500-8000-000000000001}";
    let get = |name: &str| hklm(&m, uninstall, name);
    assert_eq!(get("DisplayName").as_deref(), Some("Minwine Fixture"));
    assert_eq!(get("DisplayVersion").as_deref(), Some("1.2.3"));
    assert_eq!(get("Publisher").as_deref(), Some("minwine"));
    assert_eq!(get("InstallDate").as_deref(), Some("20261215"));
    assert_eq!(get("InstallSource").as_deref(), Some("C:\\packages\\"));
    assert_eq!(get("InstallLocation").as_deref(), Some(""));
    assert_eq!(get("UninstallString").as_deref(), Some("expand:MsiExec.exe /I{4D696E77-696E-4500-8000-000000000001}"));
    assert_eq!(get("Version").as_deref(), Some("16908291"));
    assert_eq!(get("VersionMajor").as_deref(), Some("1"));
    assert_eq!(get("VersionMinor").as_deref(), Some("2"));
    assert_eq!(get("WindowsInstaller").as_deref(), Some("1"));
    assert_eq!(get("Language").as_deref(), Some("1033"));
    assert_eq!(get("EstimatedSize").as_deref(), Some("5"));
    assert_eq!(get("LocalPackage"), None);
    let props = format!("{}\\Products\\{PACKED}\\InstallProperties", crate::register::USER_DATA);
    let cached = hklm(&m, &props, "LocalPackage").unwrap();
    assert!(cached.starts_with("C:\\Windows\\Installer\\") && cached.ends_with(".msi"), "{cached}");
    assert_eq!(m.file(&cached), Some(PACKAGE));
    let products = format!("{}\\Products\\{PACKED}", crate::register::CLASSES);
    assert_eq!(hklm(&m, &products, "PackageCode").as_deref(), Some("77E696D4E696005408000000000000AA"));
    assert_eq!(hklm(&m, &products, "AdvertiseFlags").as_deref(), Some("388"));
    assert_eq!(hklm(&m, &format!("{products}\\SourceList"), "PackageName").as_deref(), Some("install.msi"));
    assert_eq!(
        hklm(&m, &format!("{products}\\SourceList"), "LastUsedSource").as_deref(),
        Some("expand:n;1;C:\\packages\\")
    );
    assert_eq!(hklm(&m, &format!("{products}\\SourceList\\Net"), "1").as_deref(), Some("expand:C:\\packages\\"));
    let features = format!("{}\\Features\\{PACKED}", crate::register::CLASSES);
    assert_eq!(hklm(&m, &features, "Main").as_deref(), Some(""));
    assert_eq!(hklm(&m, &features, "Extra").as_deref(), Some(""));
    let upgrade = format!("{}\\UpgradeCodes\\77E696D4E696005408000000000000FF", crate::register::CLASSES);
    assert_eq!(hklm(&m, &upgrade, PACKED).as_deref(), Some(""));
    // Components: a file, a 32-bit registry value, a disabled one; not the
    // absent feature's.
    let component = |c: &str| hklm(&m, &format!("{}\\Components\\{c}", crate::register::USER_DATA), PACKED);
    assert_eq!(
        component("77E696D4E6960054080000000000001C").as_deref(),
        Some("C:\\Program Files\\Minwine Fixture\\app.txt")
    );
    assert_eq!(component("77E696D4E6960054080000000000002C").as_deref(), Some("02:\\SOFTWARE\\MinwineFixture\\View"));
    assert_eq!(
        component("77E696D4E6960054080000000000003C").as_deref(),
        Some("C:\\Program Files\\Minwine Fixture\\Data Set\\data.bin")
    );
    assert_eq!(component("77E696D4E6960054080000000000004C").as_deref(), Some(""));
    assert_eq!(component("77E696D4E6960054080000000000005C"), None);
    let folders = format!("{}\\Folders", crate::register::INSTALLER);
    assert!(hklm(&m, &folders, "C:\\Program Files\\Minwine Fixture\\").is_some());
    assert!(hklm(&m, &folders, "C:\\Program Files\\Minwine Fixture\\Data Set\\").is_some());
    assert!(hklm(&m, &folders, "C:\\Windows\\Installer\\").is_none());
    // A `-` row creates nothing at install time.
    assert!(!m.has_key(Root::LocalMachine, "SOFTWARE\\MinwineFixture\\Owned", false));
}

#[test]
fn installing_again_changes_nothing() {
    let mut m = Fake::windows();
    assert_eq!(install(&mut m, ""), 0);
    let once = m.state();
    assert_eq!(install(&mut m, ""), 0);
    assert_eq!(m.state(), once);
}

#[test]
fn remove_all_leaves_what_run_49606840429_leaves() {
    let mut m = Fake::windows();
    let before = m.state();
    assert_eq!(install(&mut m, ""), 0);
    assert_eq!(install(&mut m, "REMOVE=ALL"), 0);
    // The `+` key and the key that holds it stay.
    let mut expected = before;
    for k in ["SOFTWARE\\MinwineFixture", "SOFTWARE\\MinwineFixture\\Plus"] {
        expected.keys.insert((Root::LocalMachine, k.to_lowercase()), BTreeMap::new());
    }
    let left = m.state();
    let only = |a: &Fake, b: &Fake| -> StdVec<String> {
        a.keys.keys().filter(|k| !b.keys.contains_key(*k)).map(|k| format!("{k:?}")).collect()
    };
    assert_eq!(only(&left, &expected), StdVec::<String>::new(), "keys left over");
    assert_eq!(only(&expected, &left), StdVec::<String>::new(), "keys missing");
    assert_eq!(left.files.keys().collect::<StdVec<_>>(), expected.files.keys().collect::<StdVec<_>>());
    assert_eq!(left.dirs, expected.dirs);
    assert_eq!(left, expected);
}

#[test]
fn find_related_products_finds_another_product_of_the_upgrade_code() {
    let mut m = Fake::windows();
    assert_eq!(install(&mut m, ""), 0);
    let mut package = Fixture::open();
    let mut s = Session::new(System, &mut package, &mut m);
    actions::prepare(&mut s, &init("")).unwrap();
    // Another product of the same upgrade code (the command line upper-cases
    // property names, so it cannot set ProductCode).
    s.state.set("ProductCode", "{4D696E77-696E-4500-8000-000000000002}");
    actions::action(&mut s, "FindRelatedProducts").unwrap();
    assert_eq!(s.state.get("RELATED"), "{4D696E77-696E-4500-8000-000000000001}");
    // The product itself is not related to itself.
    let mut s = Session::new(System, &mut package, &mut m);
    actions::prepare(&mut s, &init("")).unwrap();
    assert_eq!(s.state.get("ProductState"), "5");
    assert_eq!(s.state.get("Installed"), "20261215");
    actions::action(&mut s, "FindRelatedProducts").unwrap();
    assert_eq!(s.state.get("RELATED"), "");
}

#[test]
fn a_per_user_install_fails_at_registration() {
    let mut m = Fake::windows();
    let before = m.state();
    assert_eq!(install(&mut m, "ALLUSERS=\"\""), ERROR_INSTALL_FAILURE);
    assert!(m.logged("a per-user install is not registered"));
    assert_eq!(m.state(), before);
}

#[test]
fn failed_installs_leave_nothing() {
    for line in ["FAIL=1", "STOP=1", "BLOCK=1"] {
        let mut m = Fake::windows();
        let before = m.state();
        assert_eq!(install(&mut m, line), ERROR_INSTALL_FAILURE, "{line}");
        assert_eq!(m.state(), before, "{line}");
    }
}

/// The fixture with `Core` (`app.txt`, `Read Me.txt`) made an assembly:
/// `app.txt` is its manifest, and `.1` its MsiAssembly Attributes (D1195).
struct WithAssembly(Fixture, i32);

impl Package<System> for WithAssembly {
    fn table(&mut self, name: &str) -> Result<Option<Table<System>>, u32> {
        let str = |s: &str| Field::Str(crate::text(&System, s));
        let make = |columns: &[&str], rows: StdVec<StdVec<Field<System>>>| {
            let mut t = Table { columns: Vec::new_in(System), rows: Vec::new_in(System) };
            t.columns.extend(columns.iter().map(|c| crate::text(&System, c)));
            for r in rows {
                let mut row = Vec::new_in(System);
                row.extend(r);
                t.rows.push(row);
            }
            Ok(Some(t))
        };
        match name {
            "MsiAssembly" => make(
                &["Component_", "Feature_", "File_Manifest", "File_Application", "Attributes"],
                vec![vec![str("Core"), str("Main"), str("app.txt"), Field::Null, Field::Int(self.1)]],
            ),
            "MsiAssemblyName" => {
                let rows = [
                    ("name", "Vendor.CRT"),
                    ("version", "9.0.300.1"),
                    ("publicKeyToken", "0123456789abcdef"),
                    ("processorArchitecture", "x86"),
                    ("type", "win32"),
                ];
                make(
                    &["Component_", "Name", "Value"],
                    rows.iter().map(|(n, v)| vec![str("Core"), str(n), str(v)]).collect(),
                )
            }
            "InstallExecuteSequence" => {
                let mut t = self.0.table(name)?.unwrap();
                for (action, at) in [("MsiUnpublishAssemblies", 1700), ("MsiPublishAssemblies", 6150)] {
                    let mut row = Vec::new_in(System);
                    for c in &t.columns {
                        row.push(match c.as_slice() {
                            b"Action" => str(action),
                            b"Sequence" => Field::Int(at),
                            _ => Field::Null,
                        });
                    }
                    t.rows.push(row);
                }
                Ok(Some(t))
            }
            _ => self.0.table(name),
        }
    }
    fn file(&mut self, source: FileSource<'_>, out: &mut Text<System>) -> Result<(), u32> {
        self.0.file(source, out)
    }
    fn word_count(&mut self) -> i32 {
        self.0.word_count()
    }
    fn package_code(&mut self, out: &mut Text<System>) {
        self.0.package_code(out);
    }
}

/// D1195: a shared Win32 assembly goes into the side-by-side store and
/// out of it again.
#[test]
fn a_shared_assembly_goes_into_the_store() {
    let mut m = Fake::windows();
    let before = m.state();
    let run = |m: &mut Fake, line: &str| {
        crate::actions::install(System, &mut WithAssembly(Fixture::open(), 1), m, &init(line))
    };
    assert_eq!(run(&mut m, ""), 0, "{:#?}", m.log);
    let files = crate_files();
    let entry = manifest::installed::entry_name("x86", "Vendor.CRT", "0123456789abcdef", [9, 0, 300, 1]).unwrap();
    let entry = entry.as_str();
    let stored = format!("C:\\Windows\\WinSxS\\Manifests\\{entry}.manifest");
    assert_eq!(m.file(&stored), Some(&files["app.txt"][..]));
    assert_eq!(m.file(&format!("C:\\Windows\\WinSxS\\{entry}\\Read Me.txt")), Some(&files["readme.txt"][..]));
    assert_eq!(m.file(&format!("{INSTALL}\\app.txt")), None, "not in the component's directory");
    // Where the assembly is does not move the component's directory.
    assert!(m.file(&format!("{INSTALL}\\legacy.txt")).is_some());
    let component = format!("{}\\Components\\77E696D4E6960054080000000000001C", crate::register::USER_DATA);
    assert_eq!(hklm(&m, &component, PACKED).as_deref(), Some(&*stored));
    assert_eq!(sz(&m, KEY, "AppPath").as_deref(), Some(&*stored), "[!app.txt]");

    // Another product with the component keeps its files.
    let mut two = m.clone();
    two.set(Root::LocalMachine, &component, "00000000000000000000000000000000", value_type::SZ, &utf16(&stored));
    assert_eq!(run(&mut two, "REMOVE=ALL"), 0, "{:#?}", two.log);
    assert!(two.file(&stored).is_some());
    assert_eq!(hklm(&two, &component, PACKED), None);

    assert_eq!(run(&mut m, "REMOVE=ALL"), 0, "{:#?}", m.log);
    assert!(m.files.keys().eq(before.files.keys()), "{:?}", m.files.keys());
    assert_eq!(m.dirs, before.dirs, "nothing of it is left");
}

/// An assembly minwine does not install stops the install (D1195).
#[test]
fn a_dotnet_assembly_fails_the_install() {
    let mut m = Fake::windows();
    let before = m.state();
    let mut package = WithAssembly(Fixture::open(), 0);
    assert_eq!(crate::actions::install(System, &mut package, &mut m, &init("")), ERROR_INSTALL_FAILURE);
    assert!(m.logged("MsiPublishAssemblies: component Core is a .NET or a private assembly"));
    assert_eq!(m.state(), before);
}

/// The crate is `no_std` and generic over its allocator: the guest DLLs
/// fail on any use of `Global` (`explicit_allocators_only!`, D682). The
/// type system does not catch a `collect` or a `vec!` into `Global`, so
/// the sources are checked for the forms that reach it.
#[test]
fn no_source_reaches_the_global_allocator() {
    let sources = [
        ("lib.rs", include_str!("lib.rs")),
        ("actions.rs", include_str!("actions.rs")),
        ("query.rs", include_str!("query.rs")),
        ("register.rs", include_str!("register.rs")),
        ("registry.rs", include_str!("registry.rs")),
        ("script.rs", include_str!("script.rs")),
        ("session.rs", include_str!("session.rs")),
        ("version.rs", include_str!("version.rs")),
    ];
    for (name, source) in sources {
        for (n, line) in source.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            for bad in [
                "Vec::new()",
                "Vec::with_capacity(",
                "vec!",
                ".collect",
                "Box::new(",
                "String::",
                ".to_vec()",
                "format!",
                "to_owned",
            ] {
                assert!(!code.contains(bad), "{name}:{}: {bad}", n + 1);
            }
        }
    }
}
