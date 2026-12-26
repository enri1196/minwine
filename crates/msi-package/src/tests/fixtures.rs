//! The package of the conformance case `m11_msi_database` (D924), built
//! here with the `msi` crate's writer and committed in the case's folder.
//! `MSI_WRITE_FIXTURES=1 cargo test -p msi-package fixtures` writes it; a
//! plain run fails when the committed file differs from what this builds.
//! The queries the guest program runs are run here too, through the
//! `MinwineMsi` service, so the program's expectations and the host agree.

use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use msi::{Column, Insert, LanguageId, PackageType, Value};

use crate::query::{self, Kind};

/// Binary.Blob: longer than one 64 KiB stream read of the guest's.
pub(crate) fn blob() -> Vec<u8> {
    (0..70_000u32).map(|i| (i * 7 % 251) as u8).collect()
}

/// The package, its bytes the same on every run.
pub(crate) fn package() -> Vec<u8> {
    let mut db = msi::Package::create(PackageType::Installer, Cursor::new(Vec::new())).unwrap();
    {
        let info = db.summary_info_mut();
        info.set_title("Installation Database");
        info.set_subject("minwine fixture");
        info.set_author("minwine");
        info.set_arch("x64");
        info.set_languages(&[LanguageId::from(1033)]);
        info.set_page_count(500);
        info.set_word_count(2);
        info.set_creating_application("msi-package fixtures");
        info.set_creation_time(UNIX_EPOCH + Duration::from_secs(1_700_000_000));
    }
    db.create_table(
        "Property",
        vec![
            Column::build("Property").primary_key().id_string(72),
            Column::build("Value").localizable().text_string(0),
        ],
    )
    .unwrap();
    db.create_table(
        "Feature",
        vec![
            Column::build("Feature").primary_key().id_string(38),
            Column::build("Feature_Parent").nullable().id_string(38),
            Column::build("Title").nullable().localizable().text_string(64),
            Column::build("Display").nullable().int16(),
            Column::build("Level").int16(),
            Column::build("Attributes").int16(),
        ],
    )
    .unwrap();
    db.create_table(
        "Component",
        vec![
            Column::build("Component").primary_key().id_string(72),
            Column::build("ComponentId").nullable().string(38),
            Column::build("Directory_").id_string(72),
            Column::build("Attributes").int16(),
            Column::build("Condition").nullable().string(255),
        ],
    )
    .unwrap();
    db.create_table(
        "FeatureComponents",
        vec![
            Column::build("Feature_").primary_key().id_string(38),
            Column::build("Component_").primary_key().id_string(72),
        ],
    )
    .unwrap();
    db.create_table("Binary", vec![Column::build("Name").primary_key().id_string(72), Column::build("Data").binary()])
        .unwrap();
    let s = |v: &str| Value::from(v);
    let mut q = Insert::into("Property");
    for (name, value) in [
        ("ProductName", "Fixture App"),
        ("ProductVersion", "1.0.0"),
        ("Manufacturer", "minwine"),
        ("Accent", "Caf\u{e9}"),
        ("ALLUSERS", "1"),
    ] {
        q = q.row(vec![s(name), s(value)]);
    }
    db.insert_rows(q).unwrap();
    db.insert_rows(
        Insert::into("Feature")
            .row(vec![s("Main"), Value::Null, s("Main Feature"), Value::Int(2), Value::Int(1), Value::Int(0)])
            .row(vec![s("Docs"), s("Main"), s("Documentation"), Value::Int(4), Value::Int(3), Value::Int(0)])
            .row(vec![s("Tools"), s("Main"), Value::Null, Value::Null, Value::Int(200), Value::Int(0)]),
    )
    .unwrap();
    db.insert_rows(
        Insert::into("Component")
            .row(vec![
                s("Core"),
                s("{11111111-2222-3333-4444-555555555555}"),
                s("INSTALLDIR"),
                Value::Int(0),
                Value::Null,
            ])
            .row(vec![s("Help"), Value::Null, s("DOCDIR"), Value::Int(4), s("VersionNT")])
            .row(vec![
                s("Cli"),
                s("{66666666-7777-8888-9999-AAAAAAAAAAAA}"),
                s("INSTALLDIR"),
                Value::Int(256),
                Value::Null,
            ]),
    )
    .unwrap();
    let mut q = Insert::into("FeatureComponents");
    for (f, c) in [("Main", "Core"), ("Docs", "Help"), ("Tools", "Cli"), ("Tools", "Core")] {
        q = q.row(vec![s(f), s(c)]);
    }
    db.insert_rows(q).unwrap();
    db.insert_rows(Insert::into("Binary").row(vec![s("Blob"), Value::Binary]).row(vec![s("Tiny"), Value::Binary]))
        .unwrap();
    db.write_stream("Binary.Blob").unwrap().write_all(&blob()).unwrap();
    db.write_stream("Binary.Tiny").unwrap().write_all(b"abc").unwrap();
    let mut bytes = db.into_inner().unwrap().into_inner();
    zero_root_times(&mut bytes);
    bytes
}

/// Zero the compound file's root entry creation and modification times,
/// which `cfb` sets to now (MS-CFB 2.6.3: the root's times may be 0).
fn zero_root_times(bytes: &mut [u8]) {
    let shift = u16::from_le_bytes([bytes[30], bytes[31]]);
    let sector = 1usize << shift;
    let first_dir = u32::from_le_bytes(bytes[48..52].try_into().unwrap()) as usize;
    let root = (first_dir + 1) * sector;
    assert_eq!(&bytes[root..root + 20], "Root Entry".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>());
    bytes[root + 100..root + 116].fill(0);
}

/// The conformance cases that read [`package`] as their package.msi.
fn paths() -> [PathBuf; 4] {
    ["m11_msi_database", "m11_wow64_msi_database", "m11_msi_threads", "m11_wow64_msi_threads"].map(|case| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../tests/conformance/{case}/package.msi"))
    })
}

#[test]
fn guest_case_fixtures() {
    let built = package();
    assert_eq!(built, package(), "the package must be the same on every build");
    for path in paths() {
        if std::env::var_os("MSI_WRITE_FIXTURES").is_some() {
            std::fs::write(path, &built).unwrap();
            continue;
        }
        let have = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(have == built, "{} differs: MSI_WRITE_FIXTURES=1 cargo test -p msi-package fixtures", path.display());
    }
}

/// The queries m11_msi_database.c runs, and what it expects of them.
#[test]
fn guest_case_queries() {
    let mut p = crate::Package::open(package()).unwrap();
    let mut tables = std::collections::BTreeMap::new();
    for name in ["Property", "Feature", "Component", "FeatureComponents", "Binary"] {
        tables.insert(name, p.table(name).unwrap().unwrap());
    }
    let kinds = |t: &str| -> Option<Vec<query::Column>> {
        let kind = |c: &str| match c {
            "Display" | "Level" | "Attributes" => Kind::Int,
            "Data" => Kind::Stream,
            _ => Kind::Str,
        };
        let table = tables.get(t)?;
        Some(table.columns.iter().map(|c| query::Column { name: c.clone(), kind: kind(c) }).collect())
    };
    let run = |sql: &str, params: &[Value]| -> Vec<Vec<Value>> {
        let plan = query::prepare(sql, &kinds).unwrap();
        let data: Vec<&[Vec<Value>]> = plan.tables.iter().map(|t| tables[t.as_str()].rows.as_slice()).collect();
        let rows = plan.execute(&data, params).unwrap();
        (0..rows.len())
            .map(|i| {
                plan.output.iter().map(|r| data[r.table][rows.get(i)[r.table] as usize][r.column].clone()).collect()
            })
            .collect()
    };
    let s = |v: &str| Value::from(v);
    assert_eq!(run("SELECT `Value` FROM `Property` WHERE `Property` = 'ProductName'", &[]), [[s("Fixture App")]]);
    assert_eq!(run("select Value from Property where Property = ?", &[s("Accent")]), [[s("Caf\u{e9}")]]);
    assert_eq!(
        run("SELECT `Feature`, `Level` FROM `Feature` WHERE `Level` > ? ORDER BY `Level`", &[Value::Int(1)]),
        [vec![s("Docs"), Value::Int(3)], vec![s("Tools"), Value::Int(200)]]
    );
    // Without ORDER BY the rows come in the table's stored order, which
    // the program does not rely on.
    let mut joined = run(
        "SELECT `FeatureComponents`.`Component_`, `Directory_` FROM `FeatureComponents`, `Component` \
         WHERE `FeatureComponents`.`Component_` = `Component`.`Component` AND `Feature_` = 'Tools'",
        &[],
    );
    joined.sort();
    assert_eq!(joined, [vec![s("Cli"), s("INSTALLDIR")], vec![s("Core"), s("INSTALLDIR")]]);
    assert_eq!(run("SELECT DISTINCT `Feature_` FROM `FeatureComponents`", &[]).len(), 3);
    assert_eq!(run("SELECT `Feature` FROM `Feature` WHERE `Title` IS NULL", &[]), [[s("Tools")]]);
    assert_eq!(run("SELECT `Name`, `Data` FROM `Binary` ORDER BY `Name`", &[]).len(), 2);
    assert_eq!(p.stream("Binary.Blob").unwrap(), blob());
}

/// The files of the install fixture's cabinet: (File key, bytes). The
/// File table names `broken.txt` too, which the cabinet leaves out, so an
/// install that takes its component (`FAIL=1`) fails while running the
/// script and rolls back.
pub(crate) fn install_files() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("app.txt", b"minwine fixture app\r\n".to_vec()),
        ("readme.txt", b"Read me.\r\n".to_vec()),
        ("data.bin", (0..5000u32).map(|i| (i * 13 % 256) as u8).collect()),
        ("legacy.txt", b"32-bit component\r\n".to_vec()),
        ("extra.txt", b"extra feature\r\n".to_vec()),
    ]
}

/// The GUIDs of the install fixture: `{4D696E77-696E-4500-8000-0000000000xx}`.
pub(crate) fn fixture_guid(last: u8) -> String {
    format!("{{4D696E77-696E-4500-8000-0000000000{last:02X}}}")
}

/// The install fixture (D925): a per-machine x64 package that installs
/// files from an embedded cabinet, registry values of every Registry
/// table form in the 64-bit and 32-bit views, and runs the engine's own
/// custom action types (19, 35, 51), AppSearch's raw registry search, a
/// launch condition and an Upgrade row. Native Windows installs it in the
/// observation probe `m11_msi_install_probe.c`; minwine's engine installs
/// it in 3e. Its bytes are the same on every run.
pub(crate) fn install_package() -> Vec<u8> {
    let mut db = msi::Package::create(PackageType::Installer, Cursor::new(Vec::new())).unwrap();
    {
        let info = db.summary_info_mut();
        info.set_title("Installation Database");
        info.set_subject("Minwine Fixture");
        info.set_author("minwine");
        info.set_arch("x64");
        info.set_languages(&[LanguageId::from(1033)]);
        info.set_page_count(500);
        info.set_word_count(2);
        info.set_creating_application("msi-package fixtures");
        info.set_creation_time(UNIX_EPOCH + Duration::from_secs(1_700_000_000));
        info.set_uuid(uuid::Uuid::parse_str(&fixture_guid(0xAA)).unwrap());
    }
    let s = |v: &str| Value::from(v);
    let n = || Value::Null;
    let i = |v: i32| Value::Int(v);
    let id = |name: &str, len| Column::build(name).primary_key().id_string(len);
    let table = |db: &mut msi::Package<Cursor<Vec<u8>>>, name: &str, columns: Vec<Column>, rows: Vec<Vec<Value>>| {
        db.create_table(name, columns).unwrap();
        if !rows.is_empty() {
            db.insert_rows(rows.into_iter().fold(Insert::into(name), Insert::row)).unwrap();
        }
    };
    let sequence = || {
        vec![
            id("Action", 72),
            Column::build("Condition").nullable().string(255),
            Column::build("Sequence").nullable().int16(),
        ]
    };
    let props = [
        ("ProductCode", fixture_guid(0x01)),
        ("UpgradeCode", fixture_guid(0xFF)),
        ("ProductName", "Minwine Fixture".into()),
        ("ProductVersion", "1.2.3".into()),
        ("ProductLanguage", "1033".into()),
        ("Manufacturer", "minwine".into()),
        ("ALLUSERS", "1".into()),
        ("SecureCustomProperties", "RELATED".into()),
    ];
    table(
        &mut db,
        "Property",
        vec![id("Property", 72), Column::build("Value").localizable().text_string(0)],
        props.iter().map(|(k, v)| vec![s(k), s(v)]).collect(),
    );
    table(
        &mut db,
        "Directory",
        vec![
            id("Directory", 72),
            Column::build("Directory_Parent").nullable().id_string(72),
            Column::build("DefaultDir").localizable().string(255),
        ],
        vec![
            vec![s("TARGETDIR"), n(), s("SourceDir")],
            vec![s("ProgramFiles64Folder"), s("TARGETDIR"), s(".")],
            vec![s("INSTALLDIR"), s("ProgramFiles64Folder"), s("MinFix|Minwine Fixture")],
            vec![s("DATADIR"), s("INSTALLDIR"), s("data")],
        ],
    );
    table(
        &mut db,
        "Feature",
        vec![
            id("Feature", 38),
            Column::build("Feature_Parent").nullable().id_string(38),
            Column::build("Title").nullable().localizable().text_string(64),
            Column::build("Description").nullable().localizable().text_string(255),
            Column::build("Display").nullable().int16(),
            Column::build("Level").int16(),
            Column::build("Directory_").nullable().id_string(72),
            Column::build("Attributes").int16(),
        ],
        vec![
            vec![s("Main"), n(), s("Main"), s("Installed by default"), i(1), i(1), s("INSTALLDIR"), i(0)],
            vec![s("Extra"), n(), s("Extra"), s("Above INSTALLLEVEL"), i(2), i(3), n(), i(0)],
        ],
    );
    // 256 is msidbComponentAttributes64bit, 4 msidbComponentAttributesRegistryKeyPath.
    let comp = |name: &str, guid: u8, dir: &str, attrs: i32, cond: Option<&str>, key: &str| {
        vec![s(name), s(&fixture_guid(guid)), s(dir), i(attrs), cond.map_or(Value::Null, s), s(key)]
    };
    table(
        &mut db,
        "Component",
        vec![
            id("Component", 72),
            Column::build("ComponentId").nullable().string(38),
            Column::build("Directory_").id_string(72),
            Column::build("Attributes").int16(),
            Column::build("Condition").nullable().string(255),
            Column::build("KeyPath").nullable().id_string(72),
        ],
        vec![
            comp("Core", 0xC1, "INSTALLDIR", 256, None, "app.txt"),
            comp("Legacy", 0xC2, "INSTALLDIR", 4, None, "LegacyView"),
            comp("Data", 0xC3, "DATADIR", 256, None, "data.bin"),
            comp("Broken", 0xC4, "INSTALLDIR", 256, Some("FAIL"), "broken.txt"),
            comp("Extra", 0xC5, "INSTALLDIR", 256, None, "extra.txt"),
            comp("LegacyFile", 0xC6, "INSTALLDIR", 0, None, "legacy.txt"),
        ],
    );
    table(
        &mut db,
        "FeatureComponents",
        vec![id("Feature_", 38), id("Component_", 72)],
        [
            ("Main", "Core"),
            ("Main", "Legacy"),
            ("Main", "Data"),
            ("Main", "Broken"),
            ("Main", "LegacyFile"),
            ("Extra", "Extra"),
        ]
        .iter()
        .map(|(f, c)| vec![s(f), s(c)])
        .collect(),
    );
    let sizes: std::collections::BTreeMap<&str, usize> = install_files().iter().map(|(k, b)| (*k, b.len())).collect();
    let file = |key: &str, comp: &str, name: &str, seq: i32| {
        let size = sizes.get(key).copied().unwrap_or(10) as i32;
        vec![s(key), s(comp), s(name), i(size), n(), n(), i(0), i(seq)]
    };
    table(
        &mut db,
        "File",
        vec![
            id("File", 72),
            Column::build("Component_").id_string(72),
            Column::build("FileName").localizable().string(255),
            Column::build("FileSize").int32(),
            Column::build("Version").nullable().string(72),
            Column::build("Language").nullable().string(20),
            Column::build("Attributes").nullable().int16(),
            Column::build("Sequence").int32(),
        ],
        vec![
            file("app.txt", "Core", "app.txt", 1),
            file("readme.txt", "Core", "readme.txt|Read Me.txt", 2),
            file("data.bin", "Data", "data.bin", 3),
            file("legacy.txt", "LegacyFile", "legacy.txt", 4),
            file("broken.txt", "Broken", "broken.txt", 5),
            file("extra.txt", "Extra", "extra.txt", 6),
        ],
    );
    table(
        &mut db,
        "Media",
        vec![
            Column::build("DiskId").primary_key().int16(),
            Column::build("LastSequence").int32(),
            Column::build("DiskPrompt").nullable().localizable().text_string(64),
            Column::build("Cabinet").nullable().string(255),
            Column::build("VolumeLabel").nullable().text_string(32),
            Column::build("Source").nullable().string(72),
        ],
        vec![vec![i(1), i(6), n(), s("#fixture.cab"), n(), n()]],
    );
    let reg = |key: &str, root: i32, path: &str, name: Option<&str>, value: Option<&str>, comp: &str| {
        vec![s(key), i(root), s(path), name.map_or(Value::Null, s), value.map_or(Value::Null, s), s(comp)]
    };
    let k = r"SOFTWARE\MinwineFixture";
    table(
        &mut db,
        "Registry",
        vec![
            id("Registry", 72),
            Column::build("Root").int16(),
            Column::build("Key").localizable().string(255),
            Column::build("Name").nullable().localizable().string(255),
            Column::build("Value").nullable().localizable().text_string(0),
            Column::build("Component_").id_string(72),
        ],
        vec![
            reg("RegDefault", 2, k, None, Some("default"), "Core"),
            reg("RegVersion", 2, k, Some("Version"), Some("[ProductVersion]"), "Core"),
            reg("RegCount", 2, k, Some("Count"), Some("#42"), "Core"),
            reg("RegBinary", 2, k, Some("Binary"), Some("#x0102FF"), "Core"),
            reg("RegExpand", 2, k, Some("Expand"), Some("#%[ProgramFiles64Folder]x"), "Core"),
            reg("RegMulti", 2, k, Some("Multi"), Some("one[~]two[~]three"), "Core"),
            reg("RegHash", 2, k, Some("Hash"), Some("##literal"), "Core"),
            reg("RegArch", 2, k, Some("Arch"), Some("[ARCH]"), "Core"),
            reg("RegMajor", 2, k, Some("Major"), Some("[MAJOR]"), "Core"),
            reg("RegGreeting", 2, k, Some("Greeting"), Some("[GREETING]"), "Core"),
            reg("RegDataDir", 2, k, Some("DataDir"), Some("[DATADIR]"), "Core"),
            reg("RegAppPath", 2, k, Some("AppPath"), Some("[#app.txt]"), "Core"),
            reg("RegCompDir", 2, k, Some("CoreDir"), Some("[$Core]"), "Core"),
            reg("RegRelated", 2, k, Some("Related"), Some("[RELATED]"), "Core"),
            reg("RegAllUsers", -1, r"Software\MinwineFixture\Auto", Some("Where"), Some("[ALLUSERS]"), "Core"),
            reg("RegOwned", 2, r"SOFTWARE\MinwineFixture\Owned", Some("-"), None, "Core"),
            reg("RegPlus", 2, r"SOFTWARE\MinwineFixture\Plus", Some("+"), None, "Core"),
            reg("LegacyView", 2, k, Some("View"), Some("32"), "Legacy"),
            reg("ExtraReg", 2, k, Some("Extra"), Some("1"), "Extra"),
        ],
    );
    table(
        &mut db,
        "CustomAction",
        vec![
            id("Action", 72),
            Column::build("Type").int16(),
            Column::build("Source").nullable().id_string(72),
            Column::build("Target").nullable().string(255),
        ],
        vec![
            vec![s("SetGreeting"), i(51), s("GREETING"), s("Hello from [ProductName]")],
            vec![s("SetDataDir"), i(35), s("DATADIR"), s("[INSTALLDIR]Data Set")],
            vec![s("StopIt"), i(19), n(), s("Stopped by STOP: [ProductName].")],
        ],
    );
    table(
        &mut db,
        "LaunchCondition",
        vec![
            Column::build("Condition").primary_key().string(255),
            Column::build("Description").localizable().text_string(255),
        ],
        vec![vec![s("NOT BLOCK"), s("Blocked: [ProductName].")]],
    );
    table(
        &mut db,
        "Upgrade",
        vec![
            Column::build("UpgradeCode").primary_key().string(38),
            Column::build("VersionMin").primary_key().nullable().string(20),
            Column::build("VersionMax").primary_key().nullable().string(20),
            Column::build("Language").primary_key().nullable().string(255),
            Column::build("Attributes").primary_key().int32(),
            Column::build("Remove").nullable().string(255),
            Column::build("ActionProperty").id_string(72),
        ],
        // 2 msidbUpgradeAttributesOnlyDetect, 256 VersionMinInclusive.
        vec![vec![s(&fixture_guid(0xFF)), s("0.0.1"), n(), n(), i(258), n(), s("RELATED")]],
    );
    table(
        &mut db,
        "AppSearch",
        vec![id("Property", 72), id("Signature_", 72)],
        vec![vec![s("ARCH"), s("ArchSig")], vec![s("MAJOR"), s("MajorSig")]],
    );
    // Type 2 is msidbLocatorTypeRawValue, 16 msidbLocatorType64bit.
    table(
        &mut db,
        "RegLocator",
        vec![
            id("Signature_", 72),
            Column::build("Root").int16(),
            Column::build("Key").string(255),
            Column::build("Name").nullable().string(255),
            Column::build("Type").nullable().int16(),
        ],
        vec![
            vec![
                s("ArchSig"),
                i(2),
                s(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment"),
                s("PROCESSOR_ARCHITECTURE"),
                i(2),
            ],
            vec![
                s("MajorSig"),
                i(2),
                s(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
                s("CurrentMajorVersionNumber"),
                i(18),
            ],
        ],
    );
    table(
        &mut db,
        "Signature",
        vec![
            id("Signature", 72),
            Column::build("FileName").string(255),
            Column::build("MinVersion").nullable().string(20),
            Column::build("MaxVersion").nullable().string(20),
            Column::build("MinSize").nullable().int32(),
            Column::build("MaxSize").nullable().int32(),
            Column::build("MinDate").nullable().int32(),
            Column::build("MaxDate").nullable().int32(),
            Column::build("Languages").nullable().string(255),
        ],
        Vec::new(),
    );
    let seq = |rows: &[(&str, Option<&str>, i32)]| -> Vec<Vec<Value>> {
        rows.iter().map(|(a, c, q)| vec![s(a), c.map_or(Value::Null, s), i(*q)]).collect()
    };
    table(
        &mut db,
        "InstallUISequence",
        sequence(),
        seq(&[
            ("FindRelatedProducts", None, 25),
            ("AppSearch", None, 50),
            ("LaunchConditions", None, 100),
            ("CostInitialize", None, 800),
            ("FileCost", None, 900),
            ("CostFinalize", None, 1000),
            ("ExecuteAction", None, 1300),
        ]),
    );
    table(
        &mut db,
        "InstallExecuteSequence",
        sequence(),
        seq(&[
            ("FindRelatedProducts", None, 25),
            ("AppSearch", None, 50),
            ("LaunchConditions", None, 100),
            ("ValidateProductID", None, 700),
            ("CostInitialize", None, 800),
            ("FileCost", None, 900),
            ("SetGreeting", None, 950),
            ("CostFinalize", None, 1000),
            ("SetDataDir", Some("NOT Installed"), 1001),
            ("InstallValidate", None, 1400),
            ("InstallInitialize", None, 1500),
            ("RemoveExistingProducts", None, 1501),
            ("ProcessComponents", None, 1600),
            ("UnpublishFeatures", None, 1800),
            ("RemoveRegistryValues", None, 2600),
            ("RemoveFiles", None, 3500),
            ("InstallFiles", None, 4000),
            ("StopIt", Some("STOP"), 4500),
            ("WriteRegistryValues", None, 5000),
            ("RegisterUser", None, 6000),
            ("RegisterProduct", None, 6100),
            ("PublishFeatures", None, 6300),
            ("PublishProduct", None, 6400),
            ("InstallFinalize", None, 6600),
        ]),
    );
    let files = install_files();
    let entries: Vec<(&str, &[u8])> = files.iter().map(|(k, b)| (*k, b.as_slice())).collect();
    db.write_stream("fixture.cab").unwrap().write_all(&redist::fixture::stored(&entries)).unwrap();
    let mut bytes = db.into_inner().unwrap().into_inner();
    zero_root_times(&mut bytes);
    bytes
}

fn install_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/msi/install.msi")
}

/// The copy the m11_msi_install conformance case runs (D927).
fn install_case_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/conformance/m11_msi_install/install.msi")
}

#[test]
fn install_fixture() {
    let built = install_package();
    assert_eq!(built, install_package(), "the package must be the same on every build");
    for path in [install_path(), install_case_path()] {
        if std::env::var_os("MSI_WRITE_FIXTURES").is_some() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &built).unwrap();
            continue;
        }
        let have = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(
            have == built,
            "{} differs from what the test makes: MSI_WRITE_FIXTURES=1 cargo test -p msi-package fixtures",
            path.display()
        );
    }
}

/// The reader sees what the install fixture says: every file but
/// `broken.txt` in the embedded cabinet, and the directories resolved.
#[test]
fn install_fixture_reads_back() {
    let mut p = crate::Package::open(install_package()).unwrap();
    let dirs = p.directories(&|_| None).unwrap();
    let rows = p.files(&dirs).unwrap();
    let data = rows.iter().find(|f| f.key == "data.bin").unwrap();
    assert_eq!(data.target, ["SourceDir", "Minwine Fixture", "data", "data.bin"]);
    let present: Vec<crate::File> = rows.iter().filter(|f| f.key != "broken.txt").cloned().collect();
    let mut got = p.extract(&present).unwrap();
    got.sort();
    let mut want: Vec<(String, Vec<u8>)> = install_files().into_iter().map(|(k, b)| (k.to_string(), b)).collect();
    want.sort();
    assert_eq!(got, want);
    let broken: Vec<crate::File> = rows.into_iter().filter(|f| f.key == "broken.txt").collect();
    assert!(p.extract(&broken).is_err());
}

/// The custom action package (installer slice 4a, D930, D931): a per-machine
/// x64 package with no files, whose Binary row `CA` is `dll`, our own custom
/// action DLL (`tests/fixtures/msi/ca64.dll`, built from
/// `tests/guest-progs/m11_msi_ca.c`, or `ca32.dll`). Its execute sequence runs `Record`
/// then `Report` (type 1), with `Skip` before them when SKIPCA is set and
/// `Fail` between them when FAILCA is set. It registers no product. Its
/// bytes are the same on every run.
pub(crate) fn ca_package(dll: &[u8]) -> Vec<u8> {
    let mut db = msi::Package::create(PackageType::Installer, Cursor::new(Vec::new())).unwrap();
    {
        let info = db.summary_info_mut();
        info.set_title("Installation Database");
        info.set_subject("Minwine Custom Action Fixture");
        info.set_author("minwine");
        info.set_arch("x64");
        info.set_languages(&[LanguageId::from(1033)]);
        info.set_page_count(500);
        info.set_word_count(2);
        info.set_creating_application("msi-package fixtures");
        info.set_creation_time(UNIX_EPOCH + Duration::from_secs(1_700_000_000));
        info.set_uuid(uuid::Uuid::parse_str(&fixture_guid(0xC0)).unwrap());
    }
    let s = |v: &str| Value::from(v);
    let n = || Value::Null;
    let i = |v: i32| Value::Int(v);
    let id = |name: &str, len| Column::build(name).primary_key().id_string(len);
    let table = |db: &mut msi::Package<Cursor<Vec<u8>>>, name: &str, columns: Vec<Column>, rows: Vec<Vec<Value>>| {
        db.create_table(name, columns).unwrap();
        if !rows.is_empty() {
            db.insert_rows(rows.into_iter().fold(Insert::into(name), Insert::row)).unwrap();
        }
    };
    table(
        &mut db,
        "Property",
        vec![id("Property", 72), Column::build("Value").localizable().text_string(0)],
        [
            ("ProductCode", fixture_guid(0xC1)),
            ("ProductName", "Minwine CA Fixture".into()),
            ("ProductVersion", "1.0.0".into()),
            ("ProductLanguage", "1033".into()),
            ("Manufacturer", "minwine".into()),
            ("ALLUSERS", "1".into()),
        ]
        .iter()
        .map(|(k, v)| vec![s(k), s(v)])
        .collect(),
    );
    table(
        &mut db,
        "Directory",
        vec![
            id("Directory", 72),
            Column::build("Directory_Parent").nullable().id_string(72),
            Column::build("DefaultDir").string(255),
        ],
        vec![vec![s("TARGETDIR"), n(), s("SourceDir")]],
    );
    table(
        &mut db,
        "Feature",
        vec![
            id("Feature", 38),
            Column::build("Feature_Parent").nullable().id_string(38),
            Column::build("Title").nullable().localizable().text_string(64),
            Column::build("Description").nullable().localizable().text_string(255),
            Column::build("Display").nullable().int16(),
            Column::build("Level").int16(),
            Column::build("Directory_").nullable().id_string(72),
            Column::build("Attributes").int16(),
        ],
        // Windows needs the standard columns (error 2728, run 49778615815).
        vec![vec![s("Main"), n(), s("Main"), n(), i(1), i(1), n(), i(0)]],
    );
    table(
        &mut db,
        "Component",
        vec![
            id("Component", 72),
            Column::build("ComponentId").nullable().string(38),
            Column::build("Directory_").id_string(72),
            Column::build("Attributes").int16(),
            Column::build("Condition").nullable().string(255),
            Column::build("KeyPath").nullable().id_string(72),
        ],
        vec![],
    );
    table(&mut db, "FeatureComponents", vec![id("Feature_", 38), id("Component_", 72)], vec![]);
    table(
        &mut db,
        "Binary",
        vec![id("Name", 72), Column::build("Data").binary()],
        vec![vec![s("CA"), Value::Binary], vec![s("EXE"), Value::Binary]],
    );
    db.write_stream("Binary.CA").unwrap().write_all(dll).unwrap();
    db.write_stream("Binary.EXE").unwrap().write_all(CA_EXE).unwrap();
    table(
        &mut db,
        "CustomAction",
        vec![
            id("Action", 72),
            Column::build("Type").int16(),
            Column::build("Source").nullable().string(72),
            Column::build("Target").nullable().string(255),
        ],
        ["Record", "Report", "Fail", "Skip"]
            .iter()
            .map(|e| vec![s(&format!("Ca{e}")), i(1), s("CA"), s(e)])
            .chain(
                // EXE actions (D932): types 2 (Binary), 50 (property), 34
                // (directory), with the Continue (0x40) and Async (0x80)
                // options.
                [
                    ("ExeRun", 2, "EXE", "mark Run"),
                    ("ExeFail", 2, "EXE", "exit 3"),
                    ("ExeContinue", 2 | 0x40, "EXE", "mark Continue exit 3"),
                    ("ExeAsync", 2 | 0x80, "EXE", "wait 8000 mark Async"),
                    ("ExeNoWait", 2 | 0xC0, "EXE", "wait 30000 mark NoWait exit 7"),
                    ("ExeProperty", 50, "CAEXE", "mark Property"),
                    ("ExeDirectory", 34, "TARGETDIR", "\"[CAEXE]\" mark Directory"),
                    ("ExeAsyncFail", 2 | 0x80, "EXE", "wait 500 exit 9"),
                    ("ExeAfter", 2, "EXE", "mark After"),
                    // In-script actions (D934): 0x400 deferred, 0x100
                    // rollback, 0x200 commit, 0x800 NoImpersonate, 0x2000
                    // HideTarget, 0x4000 TSAware. The DLL entries record
                    // under their CustomActionData, which a type 51 action
                    // sets from the property named after each.
                    ("RbOne", 1 | 0xD00, "CA", "Deferred"),
                    ("DefOne", 1 | 0xC00, "CA", "Deferred"),
                    ("CmOne", 1 | 0xE00, "CA", "Deferred"),
                    ("RbTwo", 1 | 0xD00, "CA", "Deferred"),
                    ("DefTwo", 1 | 0x2C00, "CA", "Deferred"),
                    ("DefImp", 1 | 0x400, "CA", "Deferred"),
                    ("DefTs", 1 | 0x4400, "CA", "Deferred"),
                    ("DefFail", 1 | 0xC00, "CA", "DeferredFail"),
                    ("RbLate", 1 | 0xD00, "CA", "Deferred"),
                    ("CmFail", 1 | 0xE00, "CA", "DeferredFail"),
                    ("DefSkip", 1 | 0xC00, "CA", "DeferredSkip"),
                    ("DefAfterSkip", 1 | 0xC00, "CA", "Deferred"),
                    ("DefOut", 1 | 0xC00, "CA", "Deferred"),
                    ("Immediate", 1, "CA", "Deferred"),
                    ("DefExe", 34 | 0xC00, "TARGETDIR", "\"[CAEXE]\" mark DefExe"),
                    ("DefProp", 50 | 0xC00, "CAEXE", "mark DefProp"),
                    ("DefAsync", 2 | 0xC80, "EXE", "wait 3000 mark DefAsync"),
                ]
                .iter()
                .map(|(a, t, src, tgt)| vec![s(a), i(*t), s(src), s(tgt)]),
            )
            .chain(
                [
                    "RbOne",
                    "DefOne",
                    "CmOne",
                    "RbTwo",
                    "DefTwo",
                    "DefImp",
                    "DefTs",
                    "DefFail",
                    "RbLate",
                    "CmFail",
                    "DefSkip",
                    "DefAfterSkip",
                    "DefOut",
                ]
                .iter()
                .map(|a| vec![s(&format!("Set{a}")), i(51), s(a), s(a)]),
            )
            // Changes DefOne's property after DefOne is scheduled.
            .chain([vec![s("SetDefOneLate"), i(51), s("DefOne"), s("Changed")]])
            .collect(),
    );
    table(
        &mut db,
        "InstallExecuteSequence",
        vec![
            id("Action", 72),
            Column::build("Condition").nullable().string(255),
            Column::build("Sequence").nullable().int16(),
        ],
        [
            ("CostInitialize", None, 800),
            ("CostFinalize", None, 1000),
            ("InstallValidate", None, 1400),
            ("InstallInitialize", None, 1500),
            ("CaSkip", Some("SKIPCA"), 1550),
            ("CaRecord", None, 1600),
            ("CaFail", Some("FAILCA"), 1650),
            ("CaReport", None, 1700),
            ("ExeRun", Some("EXE"), 1710),
            ("ExeFail", Some("EXEFAIL"), 1720),
            ("ExeContinue", Some("EXE"), 1730),
            ("ExeAsync", Some("EXE"), 1740),
            ("ExeNoWait", Some("EXE"), 1750),
            ("ExeProperty", Some("EXE"), 1760),
            ("ExeDirectory", Some("EXE"), 1770),
            ("ExeAsyncFail", Some("ASYNCFAIL"), 1780),
            ("ExeAfter", Some("ASYNCFAIL"), 1790),
            // In-script actions (D934), each after the type 51 action that
            // sets its CustomActionData.
            ("SetRbOne", Some("DEFER"), 1800),
            ("RbOne", Some("DEFER"), 1801),
            ("SetDefOne", Some("DEFER"), 1802),
            ("DefOne", Some("DEFER"), 1803),
            ("SetDefOneLate", Some("DEFER"), 1804),
            ("SetCmOne", Some("DEFER"), 1805),
            ("CmOne", Some("DEFER"), 1806),
            ("SetRbTwo", Some("DEFER"), 1807),
            ("RbTwo", Some("DEFER"), 1808),
            ("SetDefTwo", Some("DEFER"), 1809),
            ("DefTwo", Some("DEFER"), 1810),
            ("SetDefImp", Some("DEFER"), 1811),
            ("DefImp", Some("DEFER"), 1812),
            ("SetDefTs", Some("DEFER"), 1813),
            ("DefTs", Some("DEFER"), 1814),
            ("SetDefFail", Some("DEFERFAIL"), 1815),
            ("DefFail", Some("DEFERFAIL"), 1816),
            ("SetRbLate", Some("DEFER"), 1817),
            ("RbLate", Some("DEFER"), 1818),
            ("SetCmFail", Some("COMMITFAIL"), 1819),
            ("CmFail", Some("COMMITFAIL"), 1820),
            ("SetDefSkip", Some("DEFERSKIP"), 1821),
            ("DefSkip", Some("DEFERSKIP"), 1822),
            ("SetDefAfterSkip", Some("DEFERSKIP"), 1823),
            ("DefAfterSkip", Some("DEFERSKIP"), 1824),
            ("Immediate", Some("DEFER"), 1830),
            ("DefExe", Some("DEFEREXE"), 1840),
            ("DefProp", Some("DEFERPROP"), 1841),
            ("DefAsync", Some("DEFERASYNC"), 1842),
            ("InstallFinalize", None, 6600),
            ("SetDefOut", Some("DEFEROUT"), 6650),
            ("DefOut", Some("DEFEROUT"), 6700),
        ]
        .iter()
        .map(|(a, c, q)| vec![s(a), c.map_or_else(n, s), i(*q)])
        .collect(),
    );
    let mut bytes = db.into_inner().unwrap().into_inner();
    zero_root_times(&mut bytes);
    bytes
}

/// The custom action DLL of `ca.msi`.
const CA_DLL: &[u8] = include_bytes!("../../../../tests/fixtures/msi/ca64.dll");
/// The same DLL built for i686, for the twin of the case in a 32-bit
/// process (D1151), from tests/guest-progs/m11_wow64_msi_ca.c.
const CA_DLL32: &[u8] = include_bytes!("../../../../tests/fixtures/msi/ca32.dll");
/// The custom action EXE `ca_package` embeds (D932), built from
/// tests/guest-progs/m11_msi_ca_exe.c.
const CA_EXE: &[u8] = include_bytes!("../../../../tests/fixtures/msi/caexe64.exe");

/// The package conformance case `case` runs (D931).
fn ca_case_path(case: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../tests/conformance/{case}/ca.msi"))
}

#[test]
fn ca_fixture() {
    // The program's width in the case's name, then the DLL's: `_dll32` and
    // `_dll64` run it in the msiexec.exe of its own width (D1151).
    for (case, dll) in [
        ("m11_msi_custom_action", CA_DLL),
        ("m11_wow64_msi_custom_action", CA_DLL32),
        ("m11_msi_custom_action_dll32", CA_DLL32),
        ("m11_wow64_msi_custom_action_dll64", CA_DLL),
        ("m11_msi_threads", CA_DLL),
        ("m11_wow64_msi_threads", CA_DLL32),
    ] {
        let built = ca_package(dll);
        assert_eq!(built, ca_package(dll), "the package must be the same on every build");
        let path = ca_case_path(case);
        if std::env::var_os("MSI_WRITE_FIXTURES").is_some() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &built).unwrap();
            continue;
        }
        let have = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(have == built, "{} differs: MSI_WRITE_FIXTURES=1 cargo test -p msi-package fixtures", path.display());
    }
}
