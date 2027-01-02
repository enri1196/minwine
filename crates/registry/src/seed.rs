//! The seeds: the original data a new store starts with (D304 "Seeds"),
//! each entry with its source. A level names each batch; a store at an
//! older level gets the newer entries when it is next opened, added only
//! where missing. Fixtures and test data never go here.
//!
//! Level 1 (M9 Task 18): the root skeleton, the emulated version and the
//! prefix user's identity. Later tasks raise [`LEVEL`] for what they need
//! (COM, known folders, audio) and add their entries with that level:
//! level 2 (Task 19) the hardware profile and the 32-bit view, level 3
//! (Task 22) the known folders, level 4 (Task 30) DirectInput's classes,
//! level 5 (Task 32) MMDeviceEnumerator's class, level 6 (D507) its name,
//! level 7 (Task 35) the FIPS policy, level 8 (Task 51, D595) the build
//! values of 10.0.26100, which also replace level 1's 19045 where a store
//! still holds it ([`superseded`]), level 9 (Task 51, D604) the client
//! edition's values and the update revision 8037 from the client run,
//! level 10 (Task 39, D631 item 2, D635 item 2) the CNG configuration and
//! provider registrations from native run r1 ([`cng_entries`]), level 11
//! (Task 41, D667 item 2) the UI-language values ([`uilang_entries`]),
//! level 12 (Task 46, D753 §4) the common file dialogs' classes
//! ([`dialog_entries`]), level 13 (M10, D778) the KnownDLLs key and the
//! MMCSS task keys ([`m10_entries`]), level 14 (D781) the KnownDLLs data
//! as Windows spells it and the Games task's values, level 15 (D855) the
//! Visual C++ runtime's key ([`vc_runtime_entries`]), level 16 (D929) the
//! processor architecture, level 17 (D958) the machine's `MachineGuid`
//! ([`machine_guid`]), level 18 (M11, D1128) the 32-bit view's own
//! `CurrentVersion` keys ([`wow64_entries`]), level 19 (D1139) the shell
//! classes of both views, level 20 (D1147) the 32-bit view's device
//! enumerator, level 21 (D1151) DirectInput's classes there, level 22 (D1188)
//! DirectSound's classes in both views, level 23 (D1209) the Games Explorer's,
//! level 24 (D1626) the .NET Framework's ([`dotnet_entries`]), level 25 (D1660)
//! the Media Engine's class in both views.

use crate::hive::Txn;
use crate::tree::{ROOT, flags};
use crate::{Error, HiveKind, utf16};

/// The newest seed level.
pub const LEVEL: u32 = 25;

pub const REG_SZ: u32 = 1;
pub const REG_EXPAND_SZ: u32 = 2;
pub const REG_BINARY: u32 = 3;
pub const REG_DWORD: u32 = 4;
pub const REG_LINK: u32 = 6;
pub const REG_MULTI_SZ: u32 = 7;

/// What the seeds depend on: the prefix user's SID and name.
#[derive(Clone, Copy, Debug)]
pub struct Context<'a> {
    pub sid: &'a str,
    pub user: &'a str,
}

/// One seeded key: its path below the hive's root, its flags if it is
/// created, and the values it gets if they are missing.
#[derive(Debug)]
struct Entry {
    level: u32,
    hive: HiveKind,
    path: &'static str,
    /// A component `{SID}` is the user's SID.
    flags: u32,
    values: Vec<(&'static str, u32, Vec<u8>)>,
}

/// A `REG_SZ`/`REG_EXPAND_SZ` payload: UTF-16LE with its terminating NUL,
/// as `RegSetValueExW` stores a counted string that includes it.
pub fn sz(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

/// A `REG_LINK` payload: the target's UTF-16LE, without a NUL.
pub fn link(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// A `REG_MULTI_SZ` payload: each string with its NUL, then one more NUL.
pub fn multi_sz(items: &[&str]) -> Vec<u8> {
    items.iter().flat_map(|s| s.encode_utf16().chain([0])).chain([0]).flat_map(u16::to_le_bytes).collect()
}

pub fn dword(v: u32) -> Vec<u8> {
    v.to_le_bytes().to_vec()
}

/// The binary form of a SID `S-1-<authority>-<sub>...` (revision 1).
pub fn sid_bytes(sid: &str) -> Option<Vec<u8>> {
    let mut parts = sid.strip_prefix("S-1-")?.split('-');
    let authority: u64 = parts.next()?.parse().ok()?;
    let subs: Vec<u32> = parts.map(|p| p.parse().ok()).collect::<Option<_>>()?;
    if subs.is_empty() || subs.len() > 15 || authority >= 1 << 48 {
        return None;
    }
    let mut b = vec![1, subs.len() as u8];
    b.extend_from_slice(&authority.to_be_bytes()[2..]);
    for s in subs {
        b.extend_from_slice(&s.to_le_bytes());
    }
    Some(b)
}

fn entries(ctx: &Context<'_>) -> Vec<Entry> {
    use HiveKind::{Machine, User};
    let key = |hive, path| Entry { level: 1, hive, path, flags: 0, values: Vec::new() };
    vec![
        // The roots of HKEY_LOCAL_MACHINE that programs open directly
        // (Microsoft Learn, "Registry Hives": SOFTWARE, SYSTEM).
        key(Machine, "SOFTWARE"),
        // HKEY_CLASSES_ROOT's machine half (Microsoft Learn, "HKEY_CLASSES_ROOT
        // Key": HKLM\Software\Classes merged with HKCU\Software\Classes).
        key(Machine, r"SOFTWARE\Classes"),
        // The emulated version (plan §4.4, D59); the value names and types
        // Windows keeps there. Task 19's native fixture compares them. Level
        // 1 seeded `CurrentBuild` and `CurrentBuildNumber` "19045" here
        // until D595 moved them to level 8 ([`version_entries`]). The
        // edition values (`ProductName`, `EditionID`, `InstallationType`)
        // are the client's, as the client run shows them (D604); its other
        // values are level 9's ([`client_entries`]).
        Entry {
            values: vec![
                ("CurrentMajorVersionNumber", REG_DWORD, dword(10)),
                ("CurrentMinorVersionNumber", REG_DWORD, dword(0)),
                ("CurrentVersion", REG_SZ, sz("6.3")),
                ("ProductName", REG_SZ, sz("Windows 10 Pro")),
                ("EditionID", REG_SZ, sz("Professional")),
                ("InstallationType", REG_SZ, sz("Client")),
                ("SystemRoot", REG_SZ, sz(r"C:\Windows")),
            ],
            ..key(Machine, CURRENT_VERSION)
        },
        // The user profile list and the prefix user's profile (Microsoft
        // Learn, Windows Client troubleshooting, "Renaming user account
        // doesn't change profile path": ProfileList\<SID>\ProfileImagePath),
        // at C:\Users\<user> as the prefix lays it out (D97).
        Entry {
            values: vec![("ProfilesDirectory", REG_EXPAND_SZ, sz(r"%SystemDrive%\Users"))],
            ..key(Machine, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList")
        },
        Entry {
            values: vec![
                ("ProfileImagePath", REG_EXPAND_SZ, sz(&format!(r"C:\Users\{}", ctx.user))),
                ("Sid", REG_BINARY, sid_bytes(ctx.sid).unwrap_or_default()),
            ],
            ..key(Machine, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\{SID}")
        },
        key(Machine, "SYSTEM"),
        // The control set and its selection, with CurrentControlSet a link
        // to it (Microsoft Learn, "HKLM\SYSTEM\CurrentControlSet\Control
        // Registry Tree" for the key, [MS-RRP] "Symbolic Links" for link
        // keys); Select's values are compared natively by Task 19.
        key(Machine, r"SYSTEM\ControlSet001"),
        Entry {
            values: vec![("Current", REG_DWORD, dword(1)), ("Default", REG_DWORD, dword(1))],
            ..key(Machine, r"SYSTEM\Select")
        },
        Entry {
            flags: flags::LINK,
            values: vec![("SymbolicLinkValue", REG_LINK, link(r"\Registry\Machine\SYSTEM\ControlSet001"))],
            ..key(Machine, r"SYSTEM\CurrentControlSet")
        },
        // Level 2 (M9 Task 19, D307): the hardware profile behind
        // HKEY_CURRENT_CONFIG, `Hardware Profiles\Current` a link to
        // `0001`, as Windows lays it out (Microsoft Learn,
        // "HKEY_CURRENT_CONFIG": a link to the current hardware profile).
        Entry { level: 2, ..key(Machine, r"SYSTEM\ControlSet001\Hardware Profiles\0001") },
        Entry { level: 2, ..key(Machine, r"SYSTEM\ControlSet001\Hardware Profiles\0001\Software") },
        Entry { level: 2, ..key(Machine, r"SYSTEM\ControlSet001\Hardware Profiles\0001\System") },
        Entry {
            level: 2,
            flags: flags::LINK,
            values: vec![(
                "SymbolicLinkValue",
                REG_LINK,
                link(r"\Registry\Machine\SYSTEM\ControlSet001\Hardware Profiles\0001"),
            )],
            ..key(Machine, r"SYSTEM\ControlSet001\Hardware Profiles\Current")
        },
        // Level 2: the 32-bit view's nodes (D305; Microsoft Learn, "Registry
        // Keys Affected by WOW64": SOFTWARE\Wow6432Node, the Classes nodes,
        // and the link Wow6432Node\Classes to Classes\Wow6432Node).
        Entry { level: 2, ..key(Machine, r"SOFTWARE\Wow6432Node") },
        Entry { level: 2, ..key(Machine, r"SOFTWARE\Classes\Wow6432Node") },
        Entry {
            level: 2,
            flags: flags::LINK,
            values: vec![("SymbolicLinkValue", REG_LINK, link(r"\REGISTRY\MACHINE\SOFTWARE\Classes\Wow6432Node"))],
            ..key(Machine, r"SOFTWARE\Wow6432Node\Classes")
        },
        Entry { level: 2, ..key(HiveKind::Classes, "Wow6432Node") },
        // The user's Software key, and its Classes key: the classes hive
        // (Microsoft Learn, "HKEY_CLASSES_ROOT Key"; mounted at
        // \REGISTRY\USER\<SID>_Classes, D304).
        key(User, "Software"),
        Entry {
            flags: flags::LINK,
            values: vec![("SymbolicLinkValue", REG_LINK, link(&format!(r"\REGISTRY\USER\{}_Classes", ctx.sid)))],
            ..key(User, r"Software\Classes")
        },
    ]
}

/// HKCU's User Shell Folders values, as native run r2 of the M9 Task 22
/// probe dumped them (D326): name and path below the profile.
pub const USER_SHELL_FOLDERS: [(&str, &str); 20] = [
    ("AppData", "AppData\\Roaming"),
    ("Cache", "AppData\\Local\\Microsoft\\Windows\\INetCache"),
    ("Cookies", "AppData\\Local\\Microsoft\\Windows\\INetCookies"),
    ("Desktop", "Desktop"),
    ("Favorites", "Favorites"),
    ("History", "AppData\\Local\\Microsoft\\Windows\\History"),
    ("Local AppData", "AppData\\Local"),
    ("My Music", "Music"),
    ("My Pictures", "Pictures"),
    ("My Video", "Videos"),
    ("NetHood", "AppData\\Roaming\\Microsoft\\Windows\\Network Shortcuts"),
    ("Personal", "Documents"),
    ("PrintHood", "AppData\\Roaming\\Microsoft\\Windows\\Printer Shortcuts"),
    ("Programs", "AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs"),
    ("Recent", "AppData\\Roaming\\Microsoft\\Windows\\Recent"),
    ("SendTo", "AppData\\Roaming\\Microsoft\\Windows\\SendTo"),
    ("Start Menu", "AppData\\Roaming\\Microsoft\\Windows\\Start Menu"),
    ("Startup", "AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Startup"),
    ("Templates", "AppData\\Roaming\\Microsoft\\Windows\\Templates"),
    ("{374DE290-123F-4565-9164-39C4925E467B}", "Downloads"),
];

/// HKLM's User Shell Folders values (run r2): name, variable, path below
/// it.
pub const COMMON_SHELL_FOLDERS: [(&str, &str, &str); 11] = [
    ("Common AppData", "ProgramData", ""),
    ("Common Desktop", "PUBLIC", "Desktop"),
    ("Common Documents", "PUBLIC", "Documents"),
    ("Common Programs", "ProgramData", "Microsoft\\Windows\\Start Menu\\Programs"),
    ("Common Start Menu", "ProgramData", "Microsoft\\Windows\\Start Menu"),
    ("Common Startup", "ProgramData", "Microsoft\\Windows\\Start Menu\\Programs\\Startup"),
    ("Common Templates", "ProgramData", "Microsoft\\Windows\\Templates"),
    ("CommonMusic", "PUBLIC", "Music"),
    ("CommonPictures", "PUBLIC", "Pictures"),
    ("CommonVideo", "PUBLIC", "Videos"),
    ("{3D644C9B-1FB8-4f30-9B45-F670235F79C0}", "PUBLIC", "Downloads"),
];

/// `var`'s value in a new prefix (the fallback environment, D326).
fn common_base(var: &str) -> &'static str {
    if var == "PUBLIC" { "C:\\Users\\Public" } else { "C:\\ProgramData" }
}

fn joined(a: &str, b: &str) -> String {
    if b.is_empty() { a.to_string() } else { format!("{a}\\{b}") }
}

/// Level 3 (M9 Task 22, D326): the known folders' registry values.
fn known_folder_entries(ctx: &Context<'_>) -> Vec<Entry> {
    use HiveKind::{Machine, User};
    let key = |hive, path| Entry { level: 3, hive, path, flags: 0, values: Vec::new() };
    let profile = format!("C:\\Users\\{}", ctx.user);
    let usf =
        USER_SHELL_FOLDERS.iter().map(|(n, rel)| (*n, REG_EXPAND_SZ, sz(&joined("%USERPROFILE%", rel)))).collect();
    let mut sf: Vec<(&'static str, u32, Vec<u8>)> = vec![(
        "!Do not use this registry key",
        REG_SZ,
        sz("Use the SHGetFolderPath or SHGetKnownFolderPath function instead"),
    )];
    sf.extend(USER_SHELL_FOLDERS.iter().map(|(n, rel)| (*n, REG_SZ, sz(&joined(&profile, rel)))));
    let common_usf = COMMON_SHELL_FOLDERS
        .iter()
        .map(|(n, var, rel)| (*n, REG_EXPAND_SZ, sz(&joined(&format!("%{var}%"), rel))))
        .collect();
    let common_sf =
        COMMON_SHELL_FOLDERS.iter().map(|(n, var, rel)| (*n, REG_SZ, sz(&joined(common_base(var), rel)))).collect();
    let pf = |s: &str| (REG_SZ, sz(s));
    vec![
        Entry { values: usf, ..key(User, r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders") },
        Entry { values: sf, ..key(User, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders") },
        Entry {
            values: common_usf,
            ..key(Machine, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders")
        },
        Entry {
            values: common_sf,
            ..key(Machine, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders")
        },
        // ProfileList's machine-wide profiles (run r2's registry family).
        Entry {
            values: vec![
                ("Default", REG_EXPAND_SZ, sz(r"%SystemDrive%\Users\Default")),
                ("ProgramData", REG_EXPAND_SZ, sz(r"%SystemDrive%\ProgramData")),
                ("Public", REG_EXPAND_SZ, sz(r"%SystemDrive%\Users\Public")),
            ],
            ..key(Machine, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList")
        },
        // Program Files, where Windows keeps it for programs and the shell.
        Entry {
            values: [
                ("ProgramFilesDir", pf(r"C:\Program Files")),
                ("ProgramFilesDir (x86)", pf(r"C:\Program Files (x86)")),
                ("ProgramW6432Dir", pf(r"C:\Program Files")),
                ("CommonFilesDir", pf(r"C:\Program Files\Common Files")),
                ("CommonFilesDir (x86)", pf(r"C:\Program Files (x86)\Common Files")),
                ("CommonW6432Dir", pf(r"C:\Program Files\Common Files")),
            ]
            .into_iter()
            .map(|(n, (t, v))| (n, t, v))
            .collect(),
            ..key(Machine, r"SOFTWARE\Microsoft\Windows\CurrentVersion")
        },
    ]
}

/// DirectInput's four classes (D460; native run r2 of the M9 Task 30
/// probe, `reg-*`): the class key below the machine hive, its one subkey
/// (spelled `InProcServer32`, as Windows enumerates it), the class's
/// name and the server DLL.
pub const DIRECTINPUT_CLASSES: [(&str, &str, &str, &str); 4] = [
    (
        r"SOFTWARE\Classes\CLSID\{25E609E4-B259-11CF-BFC7-444553540000}",
        r"SOFTWARE\Classes\CLSID\{25E609E4-B259-11CF-BFC7-444553540000}\InProcServer32",
        "Microsoft DirectInput8",
        "dinput8.dll",
    ),
    (
        r"SOFTWARE\Classes\CLSID\{25E609E5-B259-11CF-BFC7-444553540000}",
        r"SOFTWARE\Classes\CLSID\{25E609E5-B259-11CF-BFC7-444553540000}\InProcServer32",
        "Microsoft DirectInput8",
        "dinput8.dll",
    ),
    (
        r"SOFTWARE\Classes\CLSID\{25E609E0-B259-11CF-BFC7-444553540000}",
        r"SOFTWARE\Classes\CLSID\{25E609E0-B259-11CF-BFC7-444553540000}\InProcServer32",
        "Microsoft DirectInput",
        "dinput.dll",
    ),
    (
        r"SOFTWARE\Classes\CLSID\{25E609E1-B259-11CF-BFC7-444553540000}",
        r"SOFTWARE\Classes\CLSID\{25E609E1-B259-11CF-BFC7-444553540000}\InProcServer32",
        "Microsoft DirectInputDevice",
        "dinput.dll",
    ),
];

/// Level 4 (M9 Task 30, D460): DirectInput's class registrations, in
/// Windows' shape: the class key's default value is its name; its one
/// subkey has the REG_SZ full path of the server and `ThreadingModel`
/// `Both` (D319's lookup then finds minwine's dinput8 and dinput).
fn com_entries() -> Vec<Entry> {
    let key = |path| Entry { level: 4, hive: HiveKind::Machine, path, flags: 0, values: Vec::new() };
    let mut out = Vec::new();
    for (class, server, name, dll) in DIRECTINPUT_CLASSES {
        out.push(Entry { values: vec![("", REG_SZ, sz(name))], ..key(class) });
        out.push(Entry {
            values: vec![
                ("", REG_SZ, sz(&format!(r"C:\Windows\System32\{dll}"))),
                ("ThreadingModel", REG_SZ, sz("Both")),
            ],
            ..key(server)
        });
    }
    out
}

/// The common file dialogs' classes (D753 §4): the class key, its
/// server key and the class's name (inferred).
pub const FILE_DIALOG_CLASSES: [(&str, &str, &str); 2] = [
    (
        r"SOFTWARE\Classes\CLSID\{DC1C5A9C-E88A-4DDE-A5A1-60F82A20AEF7}",
        r"SOFTWARE\Classes\CLSID\{DC1C5A9C-E88A-4DDE-A5A1-60F82A20AEF7}\InprocServer32",
        "File Open Dialog",
    ),
    (
        r"SOFTWARE\Classes\CLSID\{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}",
        r"SOFTWARE\Classes\CLSID\{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}\InprocServer32",
        "File Save Dialog",
    ),
];

/// comdlg32's server path, REG_EXPAND_SZ as D512 found Windows spelling
/// mmdevapi's (D753 §4, inferred for comdlg32).
pub const COMDLG32_SERVER: &str = r"%SystemRoot%\System32\comdlg32.dll";

/// Level 12 (M9 Task 46, D753 §4): `CLSID_FileOpenDialog` and
/// `CLSID_FileSaveDialog`, served by minwine's comdlg32.dll, in D460's
/// shape with `ThreadingModel` `Apartment` (inferred).
fn dialog_entries() -> Vec<Entry> {
    let key = |path| Entry { level: 12, hive: HiveKind::Machine, path, flags: 0, values: Vec::new() };
    let mut out = Vec::new();
    for (class, server, name) in FILE_DIALOG_CLASSES {
        out.push(Entry { values: vec![("", REG_SZ, sz(name))], ..key(class) });
        out.push(Entry {
            values: vec![("", REG_EXPAND_SZ, sz(COMDLG32_SERVER)), ("ThreadingModel", REG_SZ, sz("Apartment"))],
            ..key(server)
        });
    }
    out
}

/// `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\KnownDLLs`
/// below the control set (D778).
pub const KNOWN_DLLS_KEY: &str = r"SYSTEM\ControlSet001\Control\Session Manager\KnownDLLs";

/// The KnownDLLs key's values (D778): (value name, DLL file name), the
/// names spelled and ordered as native run 48516471360 lists them, and
/// exactly the DLLs `docs/known-dlls.txt` flags `knowndll`, the rule the
/// loader applies. The run's WOW64 and x86-on-ARM64 emulation entries
/// (`_wow64cpu`, `_wowarmhw`, `_xtajit`, `_xtajitf`, `_xtajitse`,
/// `wow64`, `wow64base`, `wow64con`, `wow64win`, `xtajit64`,
/// `xtajit64se`) are left out: minwine has neither layer, and no DLL of
/// theirs. Each value's data is the DLL's file name as native run
/// 48535403403 shows it (D781: `COMDLG32.dll`, `PSAPI.DLL`, `difxapi.dll`;
/// level 13 had seeded every name in lower case, [`superseded`]).
pub const KNOWN_DLLS: [(&str, &str); 27] = [
    ("*kernel32", "kernel32.dll"),
    ("advapi32", "advapi32.dll"),
    ("clbcatq", "clbcatq.dll"),
    ("combase", "combase.dll"),
    ("COMDLG32", "COMDLG32.dll"),
    ("coml2", "coml2.dll"),
    ("DifxApi", "difxapi.dll"),
    ("gdi32", "gdi32.dll"),
    ("gdiplus", "gdiplus.dll"),
    ("IMAGEHLP", "IMAGEHLP.dll"),
    ("IMM32", "IMM32.dll"),
    ("MSCTF", "MSCTF.dll"),
    ("MSVCRT", "MSVCRT.dll"),
    ("NORMALIZ", "NORMALIZ.dll"),
    ("NSI", "NSI.dll"),
    ("ole32", "ole32.dll"),
    ("OLEAUT32", "OLEAUT32.dll"),
    ("PSAPI", "PSAPI.DLL"),
    ("rpcrt4", "rpcrt4.dll"),
    ("sechost", "sechost.dll"),
    ("Setupapi", "Setupapi.dll"),
    ("SHCORE", "SHCORE.dll"),
    ("SHELL32", "SHELL32.dll"),
    ("SHLWAPI", "SHLWAPI.dll"),
    ("user32", "user32.dll"),
    ("WLDAP32", "WLDAP32.dll"),
    ("WS2_32", "WS2_32.dll"),
];

/// Level 13 (M10, D778) and 14 (D781): the KnownDLLs key ([`KNOWN_DLLS`]) and the
/// Multimedia Class Scheduler Service's task keys, as native run
/// 48516471360 lists them (avrt.dll's task names are the same). The task
/// keys have no values in minwine: avrt reads none, and Windows' are
/// observed by m10_witcher_imports for `Games`.
fn m10_entries() -> Vec<Entry> {
    const TASKS: [&str; 8] = [
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Audio",
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Capture",
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\DisplayPostProcessing",
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Distribution",
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Games",
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Playback",
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Pro Audio",
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Window Manager",
    ];
    let key = |path| Entry { level: 13, hive: HiveKind::Machine, path, flags: 0, values: Vec::new() };
    let mut out = vec![Entry {
        level: 14,
        values: KNOWN_DLLS.iter().map(|&(name, file)| (name, REG_SZ, sz(file))).collect(),
        ..key(KNOWN_DLLS_KEY)
    }];
    out.extend(TASKS.iter().map(|&t| key(t)));
    // Level 14 (D781): the Games task's values, Windows' defaults as
    // native run 48535403403 lists them. The other tasks' values were not
    // recorded and stay unseeded.
    out.push(Entry {
        level: 14,
        values: vec![
            ("Affinity", REG_DWORD, dword(0)),
            ("Background Only", REG_SZ, sz("False")),
            ("Clock Rate", REG_DWORD, dword(10000)),
            ("GPU Priority", REG_DWORD, dword(8)),
            ("Priority", REG_DWORD, dword(2)),
            ("Scheduling Category", REG_SZ, sz("Medium")),
            ("SFIO Priority", REG_SZ, sz("Normal")),
        ],
        ..key(TASKS[4])
    });
    out
}

/// MMDeviceEnumerator's class key and its server key (D479): the class
/// `CLSID_MMDeviceEnumerator` of `<mmdeviceapi.h>`, served by minwine's
/// mmdevapi.dll.
pub const MMDEVICE_CLASS: (&str, &str) = (
    r"SOFTWARE\Classes\CLSID\{BCDE0395-E52F-467C-8E3D-C4579291692E}",
    r"SOFTWARE\Classes\CLSID\{BCDE0395-E52F-467C-8E3D-C4579291692E}\InprocServer32",
);

/// MMDeviceEnumerator's class name, the class key's default value
/// (REG_SZ; native runs r1 and r2 `reg-enumerator-default 0 1
/// mmdeviceenumerator class`, D507; run r3 `reg-enumerator-default-exact 0
/// 1 MMDeviceEnumerator class` gives this case, D512).
pub const MMDEVICE_CLASS_NAME: &str = "MMDeviceEnumerator class";
/// The server, as REG_EXPAND_SZ, as Windows spells it (run r3
/// `reg-enumerator-inproc-raw 0 2 %SystemRoot%\System32\MMDevApi.dll`,
/// D512; runs r1 and r2 printed the type and the file name only, D507);
/// combase expands it (D319). A store seeded before D512 keeps
/// `mmdevapi.dll`: seeds never overwrite, and the file name's case does not
/// change what loads.
pub const MMDEVICE_SERVER: &str = r"%SystemRoot%\System32\MMDevApi.dll";

/// Level 5 (M9 Task 32, D479, as D507 corrected the server's value type):
/// MMDeviceEnumerator's registration, the server's REG_EXPAND_SZ path with
/// `ThreadingModel` `Both` (r1 and r2 `reg-enumerator-threading 0 1
/// both`). A store seeded at level 5 before D507 keeps its REG_SZ path:
/// seeds never overwrite, and combase reads either type. Level 6 (D507):
/// the class key's name.
fn audio_entries() -> Vec<Entry> {
    let key = |level, path| Entry { level, hive: HiveKind::Machine, path, flags: 0, values: Vec::new() };
    let (class, server) = MMDEVICE_CLASS;
    vec![
        key(5, class),
        Entry {
            values: vec![("", REG_EXPAND_SZ, sz(MMDEVICE_SERVER)), ("ThreadingModel", REG_SZ, sz("Both"))],
            ..key(5, server)
        },
        Entry { values: vec![("", REG_SZ, sz(MMDEVICE_CLASS_NAME))], ..key(6, class) },
    ]
}

/// The FIPS policy's key (D572 item 3, D574 item 9, D576 item 6), below the
/// control set `CurrentControlSet` links to: native runs r1 and r2 of
/// `m9_bcrypt_probe` (`fips-policy-value name=Enabled type=4 len=4
/// dword=0`) show it holding only `Enabled`, REG_DWORD 0, which
/// BCryptGetFipsAlgorithmMode reads.
pub const FIPS_POLICY: &str = r"SYSTEM\ControlSet001\Control\Lsa\FipsAlgorithmPolicy";

/// `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion`.
pub const CURRENT_VERSION: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

/// Level 8 (M9 Task 51, D595): the `CurrentVersion` values 10.0.26100's
/// client and server builds share, as native run r1 of `m9_version_probe`
/// shows them (`registry-cv <name> r=0 type=1 ...`, Windows Server 2025,
/// 10.0.26100.33828). The release strings (`BuildLab`, `BuildLabEx`,
/// `BuildBranch`) name 24H2's release build, 26100.1, not the update
/// revision; `UBR`, `BaseBuildRevisionNumber` and `LCUVer` carry the update
/// revision and are level 9's, from the client run ([`client_entries`]).
fn version_entries() -> Vec<Entry> {
    vec![Entry {
        level: 8,
        hive: HiveKind::Machine,
        path: CURRENT_VERSION,
        flags: 0,
        values: vec![
            ("CurrentBuild", REG_SZ, sz("26100")),
            ("CurrentBuildNumber", REG_SZ, sz("26100")),
            ("DisplayVersion", REG_SZ, sz("24H2")),
            ("ReleaseId", REG_SZ, sz("2009")),
            ("BuildBranch", REG_SZ, sz("ge_release")),
            ("BuildLab", REG_SZ, sz("26100.ge_release.240331-1435")),
            ("BuildLabEx", REG_SZ, sz("26100.1.amd64fre.ge_release.240331-1435")),
        ],
    }]
}

/// Level 9 (M9 Task 51, D604): the client run of `m9_version_probe`
/// (`docs/m9-evidence/task51-version-r2-win11-client/`, Windows 11 Pro,
/// LCUVer 10.0.26100.8037). The update revision the API set schema comes
/// from: `UBR` 8037 and `LCUVer` (`registry-cv UBR r=0 type=4 size=4
/// data=8037/0x1f65`, `registry-cv LCUVer ... data=10.0.26100.8037`),
/// `BaseBuildRevisionNumber` 1 as the client has it; the client edition's
/// `CompositionEditionID`, `CurrentType` and `SoftwareType`; and
/// `ProductOptions` (`registry-product-options ProductType ... WinNT`,
/// `ProductSuite ... Terminal Server`), which `VER_SUITE_SINGLEUSERTS`
/// mirrors. The client's build 26200 and `DisplayVersion` "25H2" are its
/// enablement package's and are not taken (level 8 keeps 24H2's); nor is
/// anything private to the machine (`ProductId`, `DigitalProductId*`,
/// `InstallDate`, `InstallTime`, `RegisteredOwner`, `BuildGUID`).
fn client_entries() -> Vec<Entry> {
    vec![
        Entry {
            level: 9,
            hive: HiveKind::Machine,
            path: CURRENT_VERSION,
            flags: 0,
            values: vec![
                ("UBR", REG_DWORD, dword(8037)),
                ("BaseBuildRevisionNumber", REG_DWORD, dword(1)),
                ("LCUVer", REG_SZ, sz("10.0.26100.8037")),
                ("CompositionEditionID", REG_SZ, sz("Enterprise")),
                ("CurrentType", REG_SZ, sz("Multiprocessor Free")),
                ("SoftwareType", REG_SZ, sz("System")),
            ],
        },
        Entry {
            level: 9,
            hive: HiveKind::Machine,
            path: PRODUCT_OPTIONS,
            flags: 0,
            values: vec![
                ("ProductType", REG_SZ, sz("WinNT")),
                ("ProductSuite", REG_MULTI_SZ, multi_sz(&["Terminal Server"])),
            ],
        },
    ]
}

/// `HKLM\SYSTEM\ControlSet001\Control\ProductOptions` (reached through
/// `CurrentControlSet`).
pub const PRODUCT_OPTIONS: &str = r"SYSTEM\ControlSet001\Control\ProductOptions";

/// Values an earlier level seeded that a later level changes (D595): a
/// value that still holds exactly its old seed (type and bytes) is the
/// seed's, so the newer entry replaces it; any other value is kept, as a
/// program may have set it. Path, name, and the old type and data.
fn superseded() -> Vec<(&'static str, &'static str, u32, Vec<u8>)> {
    let mut out = vec![
        (CURRENT_VERSION, "CurrentBuild", REG_SZ, sz("19045")),
        (CURRENT_VERSION, "CurrentBuildNumber", REG_SZ, sz("19045")),
    ];
    // Level 13's lower-case KnownDLLs data (D778), replaced at level 14
    // by Windows' spelling (D781).
    for (name, file) in KNOWN_DLLS {
        let lower = file.to_ascii_lowercase();
        if lower != file {
            out.push((KNOWN_DLLS_KEY, name, REG_SZ, sz(&lower)));
        }
    }
    out
}

/// Level 7 (M9 Task 35): the FIPS policy, off.
fn crypto_entries() -> Vec<Entry> {
    vec![Entry {
        level: 7,
        hive: HiveKind::Machine,
        path: FIPS_POLICY,
        flags: 0,
        values: vec![("Enabled", REG_DWORD, dword(0))],
    }]
}

/// The CNG configuration's keys and values (`docs/m9-cng-config-seed.tsv`):
/// `Control\Cryptography\Configuration` and `...\Providers` as native run
/// r1 of `m9_bcrypt_config_probe` dumps them first (Windows Server 2025,
/// 10.0.26100; D635 item 2), generated from the filed run by
/// `docs/m9-cng-config-seed.awk` and never edited by hand (the registry's
/// tests regenerate it). No security descriptor: the registry has no ACLs
/// (D305).
pub const CNG_CONFIGURATION: &str = include_str!("../../../docs/m9-cng-config-seed.tsv");

/// Hex digits to bytes (the TSV's data field).
fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

/// Level 10 (M9 Task 39, D631 item 2): [`CNG_CONFIGURATION`]'s records, a
/// `key` line for every key and a `value` line for each of its values, in
/// the run's order.
fn cng_entries() -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for line in CNG_CONFIGURATION.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&'static str> = line.split('\t').collect();
        match f[..] {
            ["key", path] => out.push(Entry { level: 10, hive: HiveKind::Machine, path, flags: 0, values: Vec::new() }),
            ["value", path, name, ty, data] => {
                let e = out.last_mut().filter(|e| e.path == path).expect("a value follows its key");
                let ty = ty.parse().expect("a value type");
                e.values.push((name, ty, unhex(data).expect("hex data")));
            }
            _ => panic!("m9-cng-config-seed.tsv: {line}"),
        }
    }
    out
}

/// Level 11 (M9 Task 41, D667 item 2): the values native run r1 of
/// `m9_uilang_probe` shows that describe the UI language, English (United
/// States), and nothing about the machine
/// (`docs/m9-evidence/task41-uilang-r1-windows/`, `registry` family):
/// - `Control\MUI\UILanguages\en-US`, the installed language, with `LCID`
///   0x409 and `Type` 0x111 (`registry-hklm-mui-uilanguages-sub`);
/// - `Control\Nls\Language`, `Default` and `InstallLanguage` "0409"
///   (`registry-hklm-nls-language`);
/// - HKCU `Control Panel\Desktop\MuiCached`, `MachinePreferredUILanguages`:
///   type 7 with r1's twelve bytes, "en-US" and one NUL
///   (`registry-hkcu-desktop-muicached`);
/// - HKCU `Control Panel\International`: D107's locale, English (United
///   States), as r1 holds it (`LocaleName`, `Locale`, `sLanguage`,
///   `iCountry`; minwine's registry had none of them);
/// - HKCU `Control Panel\International\User Profile`, `Languages` "en-US",
///   and its `en-US` subkey's `0409:00000409` 1
///   (`registry-hkcu-international-userprofile`).
fn uilang_entries() -> Vec<Entry> {
    use HiveKind::{Machine, User};
    let key = |hive, path| Entry { level: 11, hive, path, flags: 0, values: Vec::new() };
    vec![
        Entry {
            values: vec![("LCID", REG_DWORD, dword(0x409)), ("Type", REG_DWORD, dword(0x111))],
            ..key(Machine, r"SYSTEM\ControlSet001\Control\MUI\UILanguages\en-US")
        },
        Entry {
            values: vec![("Default", REG_SZ, sz("0409")), ("InstallLanguage", REG_SZ, sz("0409"))],
            ..key(Machine, r"SYSTEM\ControlSet001\Control\Nls\Language")
        },
        Entry {
            values: vec![("MachinePreferredUILanguages", REG_MULTI_SZ, sz("en-US"))],
            ..key(User, r"Control Panel\Desktop\MuiCached")
        },
        Entry {
            values: vec![
                ("LocaleName", REG_SZ, sz("en-US")),
                ("Locale", REG_SZ, sz("00000409")),
                ("sLanguage", REG_SZ, sz("ENU")),
                ("iCountry", REG_SZ, sz("1")),
            ],
            ..key(User, r"Control Panel\International")
        },
        Entry {
            values: vec![("Languages", REG_MULTI_SZ, multi_sz(&["en-US"]))],
            ..key(User, r"Control Panel\International\User Profile")
        },
        Entry {
            values: vec![("0409:00000409", REG_DWORD, dword(1))],
            ..key(User, r"Control Panel\International\User Profile\en-US")
        },
    ]
}

/// `HKLM\SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\X64`, spelled as
/// the x64 redistributable's MSIs write it (D855).
pub const VC_RUNTIMES_X64: &str = r"SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\X64";
/// The same key in the 32-bit view, which the x64 redistributable writes
/// too (D855).
pub const VC_RUNTIMES_X64_WOW64: &str = r"SOFTWARE\Wow6432Node\Microsoft\VisualStudio\14.0\VC\Runtimes\X64";

/// The Visual C++ v14 runtime's `Version` value: `v` and the version, its
/// revision in two digits (`v14.52.37025.00`), as the redistributable
/// writes it.
pub fn vc_runtime_version_string(v: [u16; 4]) -> String {
    format!("v{}.{}.{}.{:02}", v[0], v[1], v[2], v[3])
}

/// Level 15 (D855): the key the Visual C++ v14 x64 redistributable writes,
/// for the runtime minwine's own msvcp140, vcruntime140 and vcruntime140_1
/// are, in both registry views as its two detection components write it.
/// The values are those of the Registry tables of
/// `vc_runtimeMinimum_x64.msi` and `vc_runtimeAdditional_x64.msi` of
/// redistributable 14.52.37025.0, in the tables' row order
/// (`docs/m11-evidence/vc-redist/observation.txt`); the version is
/// `nt_types::redist::VC_RUNTIME`, which the DLLs' version resources carry
/// too. No `Runtimes\X86` key: that is the x86 redistributable's, and
/// minwine has no 32-bit runtime (plan §1).
fn vc_runtime_entries() -> Vec<Entry> {
    let v = nt_types::redist::VC_RUNTIME;
    let values = || {
        vec![
            ("Version", REG_SZ, sz(&vc_runtime_version_string(v))),
            ("Installed", REG_DWORD, dword(1)),
            ("Major", REG_DWORD, dword(u32::from(v[0]))),
            ("Minor", REG_DWORD, dword(u32::from(v[1]))),
            ("Bld", REG_DWORD, dword(u32::from(v[2]))),
            ("Rbld", REG_DWORD, dword(u32::from(v[3]))),
        ]
    };
    [VC_RUNTIMES_X64, VC_RUNTIMES_X64_WOW64]
        .into_iter()
        .map(|path| Entry { level: 15, hive: HiveKind::Machine, path, flags: 0, values: values() })
        .collect()
}

/// The system environment's key, under the control set
/// `CurrentControlSet` links to.
pub const SESSION_ENVIRONMENT: &str = r"SYSTEM\ControlSet001\Control\Session Manager\Environment";

/// Level 16 (D929): the system environment's `PROCESSOR_ARCHITECTURE`,
/// `AMD64` on every x64 Windows. An installer's AppSearch reads it with a
/// `RegLocator` row: the Visual C++ runtime's `ARM64CHECK` and the
/// `m11_msi_install` fixture's `ARCH`, which native run 49606840429 shows
/// as `AMD64` (`docs/m11-evidence/msi-install/`). The key's other values
/// (`NUMBER_OF_PROCESSORS`, `PROCESSOR_IDENTIFIER`, ...) describe the host
/// and are not seeded.
fn environment_entries() -> Vec<Entry> {
    vec![Entry {
        level: 16,
        hive: HiveKind::Machine,
        path: SESSION_ENVIRONMENT,
        flags: 0,
        values: vec![("PROCESSOR_ARCHITECTURE", REG_SZ, sz("AMD64"))],
    }]
}

/// The 32-bit view's `Windows\CurrentVersion` (D1128).
pub const WOW64_WINDOWS_CURRENT_VERSION: &str = r"SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion";

/// The 32-bit view's `Windows NT\CurrentVersion` (D1128).
pub const WOW64_CURRENT_VERSION: &str = r"SOFTWARE\Wow6432Node\Microsoft\Windows NT\CurrentVersion";

/// Level 18 (M11, D1128): what a 32-bit program reads through the 32-bit
/// view, which redirects both `CurrentVersion` keys (D305). Its
/// `Windows\CurrentVersion` names `Program Files (x86)` as the program
/// folder, as Windows' does, the `(x86)` and `W6432` values as the 64-bit
/// key has them; its `Windows NT\CurrentVersion` holds the same version
/// values as the 64-bit key, the newest level's where two levels seed one.
fn wow64_entries(ctx: &Context<'_>) -> Vec<Entry> {
    let x86 = r"C:\Program Files (x86)";
    let common = r"C:\Program Files (x86)\Common Files";
    let folders = vec![
        ("ProgramFilesDir", REG_SZ, sz(x86)),
        ("ProgramFilesDir (x86)", REG_SZ, sz(x86)),
        ("ProgramW6432Dir", REG_SZ, sz(r"C:\Program Files")),
        ("CommonFilesDir", REG_SZ, sz(common)),
        ("CommonFilesDir (x86)", REG_SZ, sz(common)),
        ("CommonW6432Dir", REG_SZ, sz(r"C:\Program Files\Common Files")),
    ];
    let mut version: Vec<(&'static str, u32, Vec<u8>)> = Vec::new();
    let sources = entries(ctx).into_iter().chain(version_entries()).chain(client_entries());
    for e in sources.filter(|e| e.hive == HiveKind::Machine && e.path == CURRENT_VERSION) {
        for v in e.values {
            version.retain(|(n, _, _)| *n != v.0);
            version.push(v);
        }
    }
    vec![
        Entry { level: 18, hive: HiveKind::Machine, path: WOW64_WINDOWS_CURRENT_VERSION, flags: 0, values: folders },
        Entry { level: 18, hive: HiveKind::Machine, path: WOW64_CURRENT_VERSION, flags: 0, values: version },
    ]
}

/// `CLSID_ShellLink` in both views and the file dialogs in the 32-bit one
/// (D1139): the class key, its server key, the class's name and its
/// server, which in the 32-bit view is the DLL in SysWOW64.
pub const SHELL_CLASSES: [(&str, &str, &str, &str); 4] = [
    (
        r"SOFTWARE\Classes\CLSID\{00021401-0000-0000-C000-000000000046}",
        r"SOFTWARE\Classes\CLSID\{00021401-0000-0000-C000-000000000046}\InprocServer32",
        "Shortcut",
        r"%SystemRoot%\System32\shell32.dll",
    ),
    (
        r"SOFTWARE\Classes\Wow6432Node\CLSID\{00021401-0000-0000-C000-000000000046}",
        r"SOFTWARE\Classes\Wow6432Node\CLSID\{00021401-0000-0000-C000-000000000046}\InprocServer32",
        "Shortcut",
        r"%SystemRoot%\SysWOW64\shell32.dll",
    ),
    (
        r"SOFTWARE\Classes\Wow6432Node\CLSID\{DC1C5A9C-E88A-4DDE-A5A1-60F82A20AEF7}",
        r"SOFTWARE\Classes\Wow6432Node\CLSID\{DC1C5A9C-E88A-4DDE-A5A1-60F82A20AEF7}\InprocServer32",
        "File Open Dialog",
        r"%SystemRoot%\SysWOW64\comdlg32.dll",
    ),
    (
        r"SOFTWARE\Classes\Wow6432Node\CLSID\{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}",
        r"SOFTWARE\Classes\Wow6432Node\CLSID\{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}\InprocServer32",
        "File Save Dialog",
        r"%SystemRoot%\SysWOW64\comdlg32.dll",
    ),
];

/// Level 19 (M11, D1139): [`SHELL_CLASSES`], in [`dialog_entries`]' shape.
fn shell_class_entries() -> Vec<Entry> {
    let key = |path| Entry { level: 19, hive: HiveKind::Machine, path, flags: 0, values: Vec::new() };
    let mut out = Vec::new();
    for (class, server, name, dll) in SHELL_CLASSES {
        out.push(Entry { values: vec![("", REG_SZ, sz(name))], ..key(class) });
        out.push(Entry {
            values: vec![("", REG_EXPAND_SZ, sz(dll)), ("ThreadingModel", REG_SZ, sz("Apartment"))],
            ..key(server)
        });
    }
    out
}

/// [`MMDEVICE_CLASS`] in the 32-bit view (D1147).
pub const WOW64_MMDEVICE_CLASS: (&str, &str) = (
    r"SOFTWARE\Classes\Wow6432Node\CLSID\{BCDE0395-E52F-467C-8E3D-C4579291692E}",
    r"SOFTWARE\Classes\Wow6432Node\CLSID\{BCDE0395-E52F-467C-8E3D-C4579291692E}\InprocServer32",
);

/// Level 20 (M11, D1147): MMDeviceEnumerator for 32-bit programs, as
/// [`audio_entries`] has it with the server of SysWOW64.
fn wow64_audio_entries() -> Vec<Entry> {
    let key = |path| Entry { level: 20, hive: HiveKind::Machine, path, flags: 0, values: Vec::new() };
    let (class, server) = WOW64_MMDEVICE_CLASS;
    vec![
        Entry { values: vec![("", REG_SZ, sz(MMDEVICE_CLASS_NAME))], ..key(class) },
        Entry {
            values: vec![
                ("", REG_EXPAND_SZ, sz(r"%SystemRoot%\SysWOW64\MMDevApi.dll")),
                ("ThreadingModel", REG_SZ, sz("Both")),
            ],
            ..key(server)
        },
    ]
}

/// Level 21 (M11, D1151): [`DIRECTINPUT_CLASSES`] for 32-bit programs, as
/// [`com_entries`] has them with the servers of SysWOW64 (inferred).
fn wow64_directinput_entries() -> Vec<Entry> {
    let key = |path| Entry { level: 21, hive: HiveKind::Machine, path, flags: 0, values: Vec::new() };
    let mut out = Vec::new();
    for ((class, server), (_, _, name, dll)) in WOW64_DIRECTINPUT_CLASSES.into_iter().zip(DIRECTINPUT_CLASSES) {
        out.push(Entry { values: vec![("", REG_SZ, sz(name))], ..key(class) });
        out.push(Entry {
            values: vec![
                ("", REG_SZ, sz(&format!(r"C:\Windows\SysWOW64\{dll}"))),
                ("ThreadingModel", REG_SZ, sz("Both")),
            ],
            ..key(server)
        });
    }
    out
}

/// The class and server keys of [`DIRECTINPUT_CLASSES`], in its order, in
/// the 32-bit view.
pub const WOW64_DIRECTINPUT_CLASSES: [(&str, &str); 4] = [
    (
        r"SOFTWARE\Classes\Wow6432Node\CLSID\{25E609E4-B259-11CF-BFC7-444553540000}",
        r"SOFTWARE\Classes\Wow6432Node\CLSID\{25E609E4-B259-11CF-BFC7-444553540000}\InProcServer32",
    ),
    (
        r"SOFTWARE\Classes\Wow6432Node\CLSID\{25E609E5-B259-11CF-BFC7-444553540000}",
        r"SOFTWARE\Classes\Wow6432Node\CLSID\{25E609E5-B259-11CF-BFC7-444553540000}\InProcServer32",
    ),
    (
        r"SOFTWARE\Classes\Wow6432Node\CLSID\{25E609E0-B259-11CF-BFC7-444553540000}",
        r"SOFTWARE\Classes\Wow6432Node\CLSID\{25E609E0-B259-11CF-BFC7-444553540000}\InProcServer32",
    ),
    (
        r"SOFTWARE\Classes\Wow6432Node\CLSID\{25E609E1-B259-11CF-BFC7-444553540000}",
        r"SOFTWARE\Classes\Wow6432Node\CLSID\{25E609E1-B259-11CF-BFC7-444553540000}\InProcServer32",
    ),
];

/// DirectSound's two playback classes (`dsound.h`) in both views (D1188): the
/// class key, its server key, the class's name and its server. The names, the
/// server's spelling and the values' types are inferred: no native run
/// lists them.
pub const DIRECTSOUND_CLASSES: [(&str, &str, &str, &str); 4] = [
    (
        r"SOFTWARE\Classes\CLSID\{47D4D946-62E8-11CF-93BC-444553540000}",
        r"SOFTWARE\Classes\CLSID\{47D4D946-62E8-11CF-93BC-444553540000}\InprocServer32",
        "DirectSound Object",
        r"%SystemRoot%\System32\dsound.dll",
    ),
    (
        r"SOFTWARE\Classes\CLSID\{3901CC3F-84B5-4FA4-BA35-AA8172B8A09B}",
        r"SOFTWARE\Classes\CLSID\{3901CC3F-84B5-4FA4-BA35-AA8172B8A09B}\InprocServer32",
        "DirectSound 8.0 Object",
        r"%SystemRoot%\System32\dsound.dll",
    ),
    (
        r"SOFTWARE\Classes\Wow6432Node\CLSID\{47D4D946-62E8-11CF-93BC-444553540000}",
        r"SOFTWARE\Classes\Wow6432Node\CLSID\{47D4D946-62E8-11CF-93BC-444553540000}\InprocServer32",
        "DirectSound Object",
        r"%SystemRoot%\SysWOW64\dsound.dll",
    ),
    (
        r"SOFTWARE\Classes\Wow6432Node\CLSID\{3901CC3F-84B5-4FA4-BA35-AA8172B8A09B}",
        r"SOFTWARE\Classes\Wow6432Node\CLSID\{3901CC3F-84B5-4FA4-BA35-AA8172B8A09B}\InprocServer32",
        "DirectSound 8.0 Object",
        r"%SystemRoot%\SysWOW64\dsound.dll",
    ),
];

/// Level 22 (M11, D1188): [`DIRECTSOUND_CLASSES`], `ThreadingModel` `Both`.
fn directsound_entries() -> Vec<Entry> {
    let key = |path| Entry { level: 22, hive: HiveKind::Machine, path, flags: 0, values: Vec::new() };
    let mut out = Vec::new();
    for (class, server, name, dll) in DIRECTSOUND_CLASSES {
        out.push(Entry { values: vec![("", REG_SZ, sz(name))], ..key(class) });
        out.push(Entry {
            values: vec![("", REG_EXPAND_SZ, sz(dll)), ("ThreadingModel", REG_SZ, sz("Both"))],
            ..key(server)
        });
    }
    out
}

/// `CLSID_GameExplorer` (`gameux.h`) in both views (D1209), in the shape of
/// [`DIRECTSOUND_CLASSES`] and inferred as they are.
pub const GAME_EXPLORER_CLASSES: [(&str, &str, &str, &str); 2] = [
    (
        r"SOFTWARE\Classes\CLSID\{9A5EA990-3034-4D6F-9128-01F3C61022BC}",
        r"SOFTWARE\Classes\CLSID\{9A5EA990-3034-4D6F-9128-01F3C61022BC}\InprocServer32",
        "GameExplorer Class",
        r"%SystemRoot%\System32\gameux.dll",
    ),
    (
        r"SOFTWARE\Classes\Wow6432Node\CLSID\{9A5EA990-3034-4D6F-9128-01F3C61022BC}",
        r"SOFTWARE\Classes\Wow6432Node\CLSID\{9A5EA990-3034-4D6F-9128-01F3C61022BC}\InprocServer32",
        "GameExplorer Class",
        r"%SystemRoot%\SysWOW64\gameux.dll",
    ),
];

/// Level 23 (M11, D1209): [`GAME_EXPLORER_CLASSES`], `ThreadingModel` `Both`.
fn game_explorer_entries() -> Vec<Entry> {
    both_threads(23, &GAME_EXPLORER_CLASSES)
}

/// The Media Engine's class factory in both views: the class's key, its
/// `InprocServer32`, its name and its DLL. The name and the threading model are
/// inferred (D1660).
pub const MEDIA_ENGINE_CLASSES: [(&str, &str, &str, &str); 2] = [
    (
        r"SOFTWARE\Classes\CLSID\{B44392DA-499B-446B-A4CB-005FEAD0E6D5}",
        r"SOFTWARE\Classes\CLSID\{B44392DA-499B-446B-A4CB-005FEAD0E6D5}\InprocServer32",
        "MFMediaEngineClassFactory",
        r"%SystemRoot%\System32\mfmediaengine.dll",
    ),
    (
        r"SOFTWARE\Classes\Wow6432Node\CLSID\{B44392DA-499B-446B-A4CB-005FEAD0E6D5}",
        r"SOFTWARE\Classes\Wow6432Node\CLSID\{B44392DA-499B-446B-A4CB-005FEAD0E6D5}\InprocServer32",
        "MFMediaEngineClassFactory",
        r"%SystemRoot%\SysWOW64\mfmediaengine.dll",
    ),
];

/// Level 25 (M11, D1660): [`MEDIA_ENGINE_CLASSES`].
fn media_engine_entries() -> Vec<Entry> {
    both_threads(25, &MEDIA_ENGINE_CLASSES)
}

/// Classes of `ThreadingModel` `Both`.
fn both_threads(level: u32, classes: &[(&'static str, &'static str, &'static str, &'static str)]) -> Vec<Entry> {
    let key = |path| Entry { level, hive: HiveKind::Machine, path, flags: 0, values: Vec::new() };
    let mut out = Vec::new();
    for &(class, server, name, dll) in classes {
        out.push(Entry { values: vec![("", REG_SZ, sz(name))], ..key(class) });
        out.push(Entry {
            values: vec![("", REG_EXPAND_SZ, sz(dll)), ("ThreadingModel", REG_SZ, sz("Both"))],
            ..key(server)
        });
    }
    out
}

/// Where the .NET Framework says what it has in one registry view (D1626).
#[derive(Debug)]
pub struct DotnetKeys {
    /// `InstallRoot`'s key.
    pub framework: &'static str,
    /// The versions of the runtime (`policy\v2.0`, `policy\\v4.0`).
    pub policy: [&'static str; 2],
    pub v2: [&'static str; 2],
    pub v3: &'static str,
    pub v3_setup: &'static str,
    pub v35: [&'static str; 2],
    /// `v4\\Client`, `v4\\Full` and the English part of each.
    pub v4: [&'static str; 4],
    pub v40: &'static str,
    pub v40_client: &'static str,
    /// `InstallRoot`, with its backslash.
    pub root: &'static str,
}

macro_rules! dotnet_keys {
    ($software:literal, $root:literal) => {
        DotnetKeys {
            framework: concat!($software, r"\Microsoft\.NETFramework"),
            policy: [
                concat!($software, r"\Microsoft\.NETFramework\policy\v2.0"),
                concat!($software, r"\Microsoft\.NETFramework\policy\v4.0"),
            ],
            v2: [
                concat!($software, r"\Microsoft\NET Framework Setup\NDP\v2.0.50727"),
                concat!($software, r"\Microsoft\NET Framework Setup\NDP\v2.0.50727\1033"),
            ],
            v3: concat!($software, r"\Microsoft\NET Framework Setup\NDP\v3.0"),
            v3_setup: concat!($software, r"\Microsoft\NET Framework Setup\NDP\v3.0\Setup"),
            v35: [
                concat!($software, r"\Microsoft\NET Framework Setup\NDP\v3.5"),
                concat!($software, r"\Microsoft\NET Framework Setup\NDP\v3.5\1033"),
            ],
            v4: [
                concat!($software, r"\Microsoft\NET Framework Setup\NDP\v4\Client"),
                concat!($software, r"\Microsoft\NET Framework Setup\NDP\v4\Client\1033"),
                concat!($software, r"\Microsoft\NET Framework Setup\NDP\v4\Full"),
                concat!($software, r"\Microsoft\NET Framework Setup\NDP\v4\Full\1033"),
            ],
            v40: concat!($software, r"\Microsoft\NET Framework Setup\NDP\v4.0"),
            v40_client: concat!($software, r"\Microsoft\NET Framework Setup\NDP\v4.0\Client"),
            root: $root,
        }
    };
}

/// The two views (D1626).
pub const DOTNET: [DotnetKeys; 2] = [
    dotnet_keys!("SOFTWARE", r"C:\Windows\Microsoft.NET\Framework64\"),
    dotnet_keys!(r"SOFTWARE\Wow6432Node", r"C:\Windows\Microsoft.NET\Framework\"),
];

/// The folders of the .NET Framework's versions below each `InstallRoot`
/// (D1626).
pub const DOTNET_FOLDERS: [&str; 4] = ["v2.0.50727", "v3.0", "v3.5", "v4.0.30319"];

/// `Release` of the .NET Framework 4.8 on Windows 11 (Learn, "Determine which
/// .NET Framework versions are installed").
pub const DOTNET_RELEASE: u32 = 528_449;

/// Level 24 (M11, D1626): the .NET Framework versions Wine Mono stands in for,
/// 2.0 SP2, 3.0 SP2, 3.5 SP1 and 4.8, as setup programs look them up (Learn,
/// the same page): `Install`, `SP`, `Version`, 3.0's `InstallSuccess`, 4.x's
/// `Release`, in both views. The version numbers of 2.0 to 3.5 are that page's
/// example, a Windows with the 3.5 feature on. The rest, 4.8's build number,
/// `CBS`, `Increment`, `OCM`, `Servicing`, `TargetVersion` and the `policy`
/// keys, is inferred: no native run lists the keys.
fn dotnet_entries() -> Vec<Entry> {
    const ON: u32 = 1;
    let key = |path| Entry { level: 24, hive: HiveKind::Machine, path, flags: 0, values: Vec::new() };
    let number = |name: &'static str, v: u32| (name, REG_DWORD, dword(v));
    let text = |name: &'static str, v: &str| (name, REG_SZ, sz(v));
    let mut out = Vec::new();
    for k in DOTNET {
        out.push(Entry { values: vec![text("InstallRoot", k.root)], ..key(k.framework) });
        out.push(Entry { values: vec![text("50727", "50727-50727")], ..key(k.policy[0]) });
        out.push(Entry { values: vec![text("30319", "30319-30319")], ..key(k.policy[1]) });
        for path in k.v2 {
            let values = vec![
                number("CBS", ON),
                text("Increment", "4927"),
                number("Install", ON),
                number("OCM", ON),
                number("SP", 2),
                text("Version", "2.0.50727.4927"),
            ];
            out.push(Entry { values, ..key(path) });
        }
        let v3 = "3.0.30729.4926";
        let values = vec![
            number("CBS", ON),
            text("Increment", "4926"),
            number("Install", ON),
            number("SP", 2),
            text("Version", v3),
        ];
        out.push(Entry { values, ..key(k.v3) });
        out.push(Entry { values: vec![number("InstallSuccess", ON), text("Version", v3)], ..key(k.v3_setup) });
        for (path, folder) in k.v35.into_iter().zip([Some(format!(r"{}v3.5\", k.root)), None]) {
            let mut values =
                vec![number("CBS", ON), number("Install", ON), number("SP", 1), text("Version", "3.5.30729.4926")];
            values.extend(folder.map(|f| text("InstallPath", &f)));
            out.push(Entry { values, ..key(path) });
        }
        for (i, path) in k.v4.into_iter().enumerate() {
            let mut values = vec![
                number("Install", ON),
                number("Release", DOTNET_RELEASE),
                number("Servicing", 0),
                text("TargetVersion", "4.0.0"),
                text("Version", "4.8.04161"),
            ];
            // The English part names no folder.
            if i % 2 == 0 {
                values.push(number("CBS", ON));
                values.push(text("InstallPath", &format!(r"{}v4.0.30319\", k.root)));
            }
            out.push(Entry { values, ..key(path) });
        }
        out.push(Entry { values: vec![text("", "deprecated")], ..key(k.v40) });
        out.push(Entry { values: vec![number("Install", ON), text("Version", "4.0.0.0")], ..key(k.v40_client) });
    }
    out
}

/// DirectX's key in both views (M11, D1634).
pub const DIRECTX: [&str; 2] = [r"SOFTWARE\Microsoft\DirectX", r"SOFTWARE\Wow6432Node\Microsoft\DirectX"];

/// Level 24 (M11, D1634): the version of DirectX's core components, 9.0c,
/// which setup programs read before they install the optional ones. Those
/// components have not changed since (Learn, "DirectX Installation for Game
/// Developers"). The value's text is the one Microsoft's DXSETUP compares it
/// with, `4.09.00.0904`; that Windows 11 still has it is inferred: no native
/// run lists the key.
fn directx_entries() -> Vec<Entry> {
    let entry = |path| Entry {
        level: 24,
        hive: HiveKind::Machine,
        path,
        flags: 0,
        values: vec![("Version", REG_SZ, sz("4.09.00.0904"))],
    };
    DIRECTX.map(entry).into()
}

/// Add the entries of `hive` newer than the tree's seed level, where
/// missing, and raise the level to [`LEVEL`].
pub(crate) fn apply(txn: &mut Txn<'_>, hive: HiveKind, ctx: &Context<'_>) -> Result<(), Error> {
    let from = txn.tree().seed_level();
    let all = entries(ctx)
        .into_iter()
        .chain(known_folder_entries(ctx))
        .chain(com_entries())
        .chain(audio_entries())
        .chain(crypto_entries())
        .chain(version_entries())
        .chain(client_entries())
        .chain(cng_entries())
        .chain(uilang_entries())
        .chain(dialog_entries())
        .chain(m10_entries())
        .chain(vc_runtime_entries())
        .chain(environment_entries())
        .chain(wow64_entries(ctx))
        .chain(shell_class_entries())
        .chain(wow64_audio_entries())
        .chain(wow64_directinput_entries())
        .chain(directsound_entries())
        .chain(game_explorer_entries())
        .chain(dotnet_entries())
        .chain(directx_entries())
        .chain(media_engine_entries());
    let old = superseded();
    for e in all.filter(|e| e.hive == hive && e.level > from) {
        let comps: Vec<&str> = e.path.split('\\').collect();
        let mut id = ROOT;
        for (i, c) in comps.iter().enumerate() {
            let name = if *c == "{SID}" { utf16(ctx.sid) } else { utf16(c) };
            let f = if i + 1 == comps.len() { e.flags } else { 0 };
            id = txn.create_key(id, &name, None, f)?.0;
        }
        for (name, ty, data) in &e.values {
            let n = utf16(name);
            let keep = txn.tree().key(id).and_then(|k| k.value(&n)).is_some_and(|v| {
                !old.iter().any(|(p, o, ty, data)| *p == e.path && o == name && v.ty == *ty && v.data == *data)
            });
            if !keep {
                txn.set_value(id, &n, *ty, data)?;
            }
        }
    }
    if hive == HiveKind::Machine && from < 17 {
        machine_guid(txn)?;
    }
    txn.set_seed_level(LEVEL)
}

/// `HKLM\SOFTWARE\Microsoft\Cryptography`.
pub const CRYPTOGRAPHY: &str = r"SOFTWARE\Microsoft\Cryptography";

/// Level 17 (D958): `CRYPTOGRAPHY`'s `MachineGuid`, the GUID Windows gives
/// a machine when it is installed, which programs read to tell machines
/// apart (God of War Ragnarök's PS PC SDK fails to start without it). Each
/// store gets its own, random, version 4, as `REG_SZ` in lower case without
/// braces (inferred from published registry listings: no native run of
/// ours shows the key). Unlike the other seeds it is no constant: it is
/// set only where the value is missing, so a store keeps the one it has.
fn machine_guid(txn: &mut Txn<'_>) -> Result<(), Error> {
    let mut id = ROOT;
    for c in CRYPTOGRAPHY.split('\\') {
        id = txn.create_key(id, &utf16(c), None, 0)?.0;
    }
    let name = utf16("MachineGuid");
    if txn.tree().key(id).and_then(|k| k.value(&name)).is_some() {
        return Ok(());
    }
    let mut b: [u8; 16] = crate::store::random()?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    txn.set_value(id, &name, REG_SZ, &sz(&guid_text(&b)))
}

/// `b` as `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`, lower case, its bytes in
/// order.
pub fn guid_text(b: &[u8; 16]) -> String {
    let mut t = String::with_capacity(36);
    for (i, x) in b.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            t.push('-');
        }
        t.push_str(&format!("{x:02x}"));
    }
    t
}
