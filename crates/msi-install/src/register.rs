//! Product registration (D926): the per-machine layout native run
//! 49606840429 shows, written and removed as script operations so that a
//! failed install leaves none of it behind.

use alloc::vec::Vec;

use msi_engine::State as InstallState;

use crate::actions::Stop;
use crate::registry::{self, Combine, Value};
use crate::script::{Op, RegKey};
use crate::session::{COMPONENT_64BIT, COMPONENT_REGISTRY_KEY_PATH, Session, int_at, str_at};
use crate::{Alloc, ERROR_INSTALL_FAILURE, Machine, Root, Text, as_str, text, value_type};

/// `HKLM` keys of the layout, in the 64-bit view.
pub const CLASSES: &str = "SOFTWARE\\Classes\\Installer";
pub const INSTALLER: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Installer";
pub const USER_DATA: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Installer\\UserData\\S-1-5-18";
pub const UNINSTALL: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall";

/// The hex digit positions of a braced GUID, `{8-4-4-4-12}`.
const GROUPS: [(usize, usize); 5] = [(1, 8), (10, 4), (15, 4), (20, 4), (25, 12)];

/// Whether `s` is a braced GUID.
pub fn is_guid(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 38
        && b[0] == b'{'
        && b[37] == b'}'
        && [9, 14, 19, 24].iter().all(|&i| b[i] == b'-')
        && GROUPS.iter().all(|&(at, n)| b[at..at + n].iter().all(u8::is_ascii_hexdigit))
}

/// The packed form of braced GUID `guid`: the first three groups reversed,
/// then each byte of the rest with its two digits swapped. Upper case.
pub fn pack<A: Alloc>(guid: &str, out: &mut Text<A>) -> bool {
    if !is_guid(guid) {
        return false;
    }
    let b = guid.as_bytes();
    for &(at, n) in &GROUPS[..3] {
        out.extend(b[at..at + n].iter().rev().map(u8::to_ascii_uppercase));
    }
    for &(at, n) in &GROUPS[3..] {
        for pair in b[at..at + n].chunks(2) {
            out.push(pair[1].to_ascii_uppercase());
            out.push(pair[0].to_ascii_uppercase());
        }
    }
    true
}

/// The braced GUID of packed form `packed`.
pub fn unpack<A: Alloc>(packed: &str, out: &mut Text<A>) -> bool {
    let b = packed.as_bytes();
    if b.len() != 32 || !b.iter().all(u8::is_ascii_hexdigit) {
        return false;
    }
    out.push(b'{');
    let mut at = 0;
    for (i, &(_, n)) in GROUPS.iter().enumerate() {
        if i > 0 {
            out.push(b'-');
        }
        if i < 3 {
            out.extend(b[at..at + n].iter().rev().map(u8::to_ascii_uppercase));
        } else {
            for pair in b[at..at + n].chunks(2) {
                out.push(pair[1].to_ascii_uppercase());
                out.push(pair[0].to_ascii_uppercase());
            }
        }
        at += n;
    }
    out.push(b'}');
    true
}

/// A `ProductVersion` as the registry's DWORD: `major << 24 | minor << 16
/// | build`.
pub fn version_dword(text: &str) -> Option<u32> {
    let mut parts = text.split('.');
    let mut next = |max: u32| -> Option<u32> {
        match parts.next() {
            None | Some("") => Some(0),
            Some(p) => p.parse::<u32>().ok().filter(|v| *v <= max),
        }
    };
    let (major, minor, build) = (next(255)?, next(255)?, next(65_535)?);
    Some(major << 24 | minor << 16 | build)
}

/// An `HKLM` key in the 64-bit view, from parts joined with `\`.
pub fn key<A: Alloc>(a: &A, parts: &[&str]) -> RegKey<A> {
    let mut path = Vec::new_in(a.clone());
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            path.push(b'\\');
        }
        path.extend_from_slice(p.as_bytes());
    }
    RegKey { root: Root::LocalMachine, path, wow64_32: false }
}

/// Whether the product with packed code `packed` is registered: its
/// `InstallProperties` key exists.
pub fn registered<A: Alloc>(a: &A, machine: &mut dyn Machine<A>, packed: &str) -> bool {
    let k = key(a, &[USER_DATA, "Products", packed, "InstallProperties"]);
    machine.key_exists(k.key())
}

/// Value `name` of `key` as text: a string's text, a DWORD in decimal.
pub fn read_text<A: Alloc>(a: &A, machine: &mut dyn Machine<A>, k: &RegKey<A>, name: &str) -> Option<Text<A>> {
    let mut data = Vec::new_in(a.clone());
    let ty = machine.read_value(k.key(), name, &mut data)?;
    Some(match ty {
        value_type::DWORD if data.len() >= 4 => {
            let mut t = Vec::new_in(a.clone());
            registry::push_decimal(&mut t, u64::from(u32::from_le_bytes([data[0], data[1], data[2], data[3]])));
            t
        }
        value_type::SZ | value_type::EXPAND_SZ => registry::string_of(a, &data),
        _ => return None,
    })
}

fn sz<A: Alloc>(a: &A, v: &str) -> Value<A> {
    // A string with no NUL and no `#` prefix encodes as REG_SZ.
    let mut data = Vec::new_in(a.clone());
    for u in v.encode_utf16() {
        data.extend_from_slice(&u.to_le_bytes());
    }
    data.extend_from_slice(&[0, 0]);
    Value { ty: value_type::SZ, data, combine: Combine::Replace }
}

fn typed<A: Alloc>(a: &A, ty: u32, v: &str) -> Value<A> {
    Value { ty, ..sz(a, v) }
}

fn dword<A: Alloc>(a: &A, v: u32) -> Value<A> {
    let mut data = Vec::new_in(a.clone());
    data.extend_from_slice(&v.to_le_bytes());
    Value { ty: value_type::DWORD, data, combine: Combine::Replace }
}

fn multi<A: Alloc>(a: &A, strings: &[&str]) -> Value<A> {
    let mut data = Vec::new_in(a.clone());
    for s in strings {
        for u in s.encode_utf16() {
            data.extend_from_slice(&u.to_le_bytes());
        }
        data.extend_from_slice(&[0, 0]);
    }
    data.extend_from_slice(&[0, 0]);
    Value { ty: value_type::MULTI_SZ, data, combine: Combine::Replace }
}

/// The product's codes for one registration action.
pub(crate) struct Product<A: Alloc> {
    pub code: Text<A>,
    pub packed: Text<A>,
}

/// The product's codes, or a stop when the install is not per-machine
/// (D926: the run observed no per-user layout).
pub(crate) fn product<A: Alloc>(s: &mut Session<'_, A>, action: &str) -> Result<Product<A>, Stop> {
    if !matches!(s.state.get("ALLUSERS"), "1" | "2") {
        s.log(&[action, ": a per-user install is not registered in minwine yet; the install fails (D926)"]);
        return Err(Stop(ERROR_INSTALL_FAILURE));
    }
    let a = s.state.a.clone();
    let code = text(&a, s.state.get("ProductCode"));
    let mut packed = Vec::new_in(a.clone());
    if !pack(as_str(&code), &mut packed) {
        s.log(&[action, ": the ProductCode is not a GUID"]);
        return Err(Stop(ERROR_INSTALL_FAILURE));
    }
    Ok(Product { code, packed })
}

/// A component's registered key path for the product, if it is
/// registered: `Some(empty)` for one registered while disabled.
pub fn component_value<A: Alloc>(
    a: &A,
    machine: &mut dyn Machine<A>,
    guid: &str,
    packed_product: &str,
) -> Option<Text<A>> {
    let mut c = Vec::new_in(a.clone());
    if !pack(guid, &mut c) {
        return None;
    }
    let k = key(a, &[USER_DATA, "Components", as_str(&c)]);
    read_text(a, machine, &k, packed_product)
}

/// Whether another registered product has the component `guid`: its files
/// and registry values then stay when this product goes (Microsoft's
/// "Organizing Applications into Components"; D1195).
pub(crate) fn shared<A: Alloc>(a: &A, machine: &mut dyn Machine<A>, guid: &str, packed_product: &str) -> bool {
    let mut c = Vec::new_in(a.clone());
    if !pack(guid, &mut c) {
        return false;
    }
    let mut products = Vec::new_in(a.clone());
    machine.names(key(a, &[USER_DATA, "Components", as_str(&c)]).key(), false, &mut products);
    products.iter().any(|p: &Text<A>| !p.eq_ignore_ascii_case(packed_product.as_bytes()))
}

/// The state a feature or component ends in: its action, or its installed
/// state when costing changes nothing.
pub(crate) fn final_state(sel: &msi_engine::cost::Selection) -> InstallState {
    if sel.action != InstallState::Unknown { sel.action } else { sel.installed }
}

/// Whether the session removes the whole product: no feature ends
/// present.
pub(crate) fn removing_product<A: Alloc>(s: &Session<'_, A>) -> bool {
    s.state.costed.as_ref().is_some_and(|c| !c.features.iter().any(|f| final_state(&f.selection).present()))
}

fn queue<A: Alloc>(s: &mut Session<'_, A>, op: Op<A>) -> Result<(), Stop> {
    crate::actions::queue(s, op)
}

fn write<A: Alloc>(s: &mut Session<'_, A>, k: &RegKey<A>, name: &str, value: Value<A>) -> Result<(), Stop> {
    let name = text(&s.state.a, name);
    queue(s, Op::WriteValue { key: k.clone(), name, value })
}

/// `ProcessComponents`: each component of a locally installed feature is
/// registered with its key path (empty while its condition is false);
/// the others the product held are unregistered.
pub fn process_components<A: Alloc>(s: &mut Session<'_, A>) -> Result<(), Stop> {
    let p = product(s, "ProcessComponents")?;
    let a = s.state.a.clone();
    let removing = removing_product(s);
    let count = s.state.costed.as_ref().map_or(0, |c| c.components.len());
    for i in 0..count {
        let Some(guid) = s.state.costed.as_ref().expect("costed").components[i].guid.clone() else { continue };
        let mut packed = Vec::new_in(a.clone());
        if !pack(as_str(&guid), &mut packed) {
            continue;
        }
        let k = key(&a, &[USER_DATA, "Components", as_str(&packed)]);
        let in_local_feature = !removing && in_local_feature(s, i);
        if in_local_feature {
            let sel = s.state.costed.as_ref().expect("costed").components[i].selection;
            let value = if final_state(&sel) == InstallState::Local { key_path(s, i)? } else { Vec::new_in(a.clone()) };
            let value = sz(&a, as_str(&value));
            write(s, &k, as_str(&p.packed), value)?;
        } else {
            let name = p.packed.clone();
            queue(s, Op::RemoveValue { key: k, name, multi: None })?;
        }
    }
    Ok(())
}

fn in_local_feature<A: Alloc>(s: &Session<'_, A>, component: usize) -> bool {
    let costed = s.state.costed.as_ref().expect("costed");
    let ckey = as_str(&costed.components[component].key);
    let Some(t) = s.state.table("FeatureComponents") else { return false };
    let (fc, cc) = (t.column("Feature_"), t.column("Component_"));
    t.rows.iter().filter(|r| str_at(r, cc) == Some(ckey)).any(|r| {
        costed
            .features
            .iter()
            .any(|f| Some(as_str(&f.key)) == str_at(r, fc) && final_state(&f.selection) == InstallState::Local)
    })
}

/// Component `i`'s key path value (D926 "Forms").
fn key_path<A: Alloc>(s: &mut Session<'_, A>, i: usize) -> Result<Text<A>, Stop> {
    let a = s.state.a.clone();
    let (key_path, directory, attributes) = {
        let c = &s.state.costed.as_ref().expect("costed").components[i];
        (c.key_path.clone(), c.directory.clone(), c.attributes)
    };
    let Some(key_path) = key_path else {
        return directory_of(s, as_str(&directory));
    };
    if attributes & COMPONENT_REGISTRY_KEY_PATH != 0 {
        s.table("Registry").map_err(Stop)?;
        let row = s.state.table("Registry").and_then(|t| {
            let (kc, rc, pc, nc) = (t.column("Registry"), t.column("Root"), t.column("Key"), t.column("Name"));
            t.rows.iter().find(|r| str_at(r, kc) == Some(as_str(&key_path))).map(|r| {
                (int_at(r, rc).unwrap_or(-2), text(&a, str_at(r, pc).unwrap_or("")), str_at(r, nc).map(|n| text(&a, n)))
            })
        });
        let Some((root, path, name)) = row else {
            s.log(&["ProcessComponents: a component's registry key path names no Registry row"]);
            return Err(Stop(ERROR_INSTALL_FAILURE));
        };
        let root = match root {
            -1 => 2,
            r @ 0..=3 => r,
            _ => {
                s.log(&["ProcessComponents: a Registry key path has an unknown Root"]);
                return Err(Stop(ERROR_INSTALL_FAILURE));
            }
        };
        let root = if attributes & COMPONENT_64BIT != 0 { root + 20 } else { root };
        let mut out = Vec::new_in(a.clone());
        out.push(b'0' + (root / 10) as u8);
        out.push(b'0' + (root % 10) as u8);
        out.extend_from_slice(b":\\");
        out.extend_from_slice(s.state.format(as_str(&path)).as_slice());
        out.push(b'\\');
        if let Some(n) = name {
            out.extend_from_slice(s.state.format(as_str(&n)).as_slice());
        }
        return Ok(out);
    }
    if attributes & 0x20 != 0 {
        s.log(&["ProcessComponents: an ODBC data source key path is not implemented in minwine; the install fails"]);
        return Err(Stop(ERROR_INSTALL_FAILURE));
    }
    match s.state.file(as_str(&key_path)) {
        Some(f) => {
            if let Some(path) = s.state.target_path(f, s.state.file_name(f)) {
                return Ok(path);
            }
            s.log(&["ProcessComponents: a component's key path file has no target path"]);
            Err(Stop(ERROR_INSTALL_FAILURE))
        }
        None => {
            s.log(&["ProcessComponents: a component's KeyPath names no File row"]);
            Err(Stop(ERROR_INSTALL_FAILURE))
        }
    }
}

fn directory_of<A: Alloc>(s: &mut Session<'_, A>, key: &str) -> Result<Text<A>, Stop> {
    match s.state.directory_path(key) {
        Some(p) => Ok(p),
        None => {
            s.log(&["ProcessComponents: directory ", key, " has no target path"]);
            Err(Stop(ERROR_INSTALL_FAILURE))
        }
    }
}

/// `RegisterProduct`: the `Uninstall` entry, `InstallProperties` and the
/// cached package; or their removal when the product goes.
pub fn register_product<A: Alloc>(s: &mut Session<'_, A>) -> Result<(), Stop> {
    let p = product(s, "RegisterProduct")?;
    let a = s.state.a.clone();
    let uninstall = key(&a, &[UNINSTALL, as_str(&p.code)]);
    let products = key(&a, &[USER_DATA, "Products", as_str(&p.packed)]);
    if removing_product(s) {
        let props = key(&a, &[USER_DATA, "Products", as_str(&p.packed), "InstallProperties"]);
        if let Some(cached) = read_text(&a, s.machine, &props, "LocalPackage").filter(|c| !c.is_empty()) {
            queue(s, Op::RemoveFile { path: cached })?;
        }
        queue(s, Op::RemoveKey { key: uninstall })?;
        return queue(s, Op::RemoveKey { key: products });
    }
    if registered(&a, s.machine, as_str(&p.packed)) {
        s.log(&["RegisterProduct: the product is registered already"]);
        return Ok(());
    }
    let cached = cache_name(s, as_str(&p.code));
    let version = version_dword(s.state.get("ProductVersion")).unwrap_or(0);
    let language = s.state.get("ProductLanguage").parse::<u32>().unwrap_or(0);
    let mut date = Vec::new_in(a.clone());
    registry::push_decimal(&mut date, u64::from(s.machine.today()));
    let size = estimated_size(s);
    let mut command = text(&a, "MsiExec.exe /I");
    command.extend_from_slice(&p.code);
    let source = text(&a, s.state.get("SourceDir"));
    for (k, local) in [(&uninstall, false), (&key(&a, &[as_str(&products.path), "InstallProperties"]), true)] {
        queue(s, Op::CreateKey { key: k.clone() })?;
        for (name, property) in [
            ("AuthorizedCDFPrefix", "ARPAUTHORIZEDCDFPREFIX"),
            ("Comments", "ARPCOMMENTS"),
            ("Contact", "ARPCONTACT"),
            ("DisplayName", "ProductName"),
            ("DisplayVersion", "ProductVersion"),
            ("HelpLink", "ARPHELPLINK"),
            ("HelpTelephone", "ARPHELPTELEPHONE"),
            ("InstallLocation", "ARPINSTALLLOCATION"),
            ("Publisher", "Manufacturer"),
            ("Readme", "ARPREADME"),
            ("Size", "ARPSIZE"),
            ("URLInfoAbout", "ARPURLINFOABOUT"),
            ("URLUpdateInfo", "ARPURLUPDATEINFO"),
        ] {
            let v = sz(&a, s.state.get(property));
            write(s, k, name, v)?;
        }
        write(s, k, "InstallDate", sz(&a, as_str(&date)))?;
        write(s, k, "InstallSource", sz(&a, as_str(&source)))?;
        write(s, k, "ModifyPath", typed(&a, value_type::EXPAND_SZ, as_str(&command)))?;
        write(s, k, "UninstallString", typed(&a, value_type::EXPAND_SZ, as_str(&command)))?;
        write(s, k, "EstimatedSize", dword(&a, size))?;
        write(s, k, "Language", dword(&a, language))?;
        write(s, k, "Version", dword(&a, version))?;
        write(s, k, "VersionMajor", dword(&a, version >> 24))?;
        write(s, k, "VersionMinor", dword(&a, version >> 16 & 0xFF))?;
        write(s, k, "WindowsInstaller", dword(&a, 1))?;
        if local {
            write(s, k, "LocalPackage", sz(&a, as_str(&cached)))?;
        }
    }
    for property in ["ARPNOMODIFY", "ARPNOREMOVE", "ARPNOREPAIR", "ARPSYSTEMCOMPONENT", "ARPPRODUCTICON"] {
        if !s.state.get(property).is_empty() {
            s.log(&["RegisterProduct: ", property, " is set; minwine writes no value for it (D926)"]);
        }
    }
    let patches = key(&a, &[as_str(&products.path), "Patches"]);
    queue(s, Op::CreateKey { key: patches.clone() })?;
    write(s, &patches, "AllPatches", sz(&a, ""))?;
    queue(s, Op::CreateKey { key: key(&a, &[as_str(&products.path), "Usage"]) })?;
    let from = text(&a, s.state.get("OriginalDatabase"));
    queue(s, Op::CopyFile { from, to: cached })
}

/// The cached package's path: `%WINDIR%\Installer\` and eight hex digits
/// of the product code's FNV-1a hash, the next free one if taken (D926).
fn cache_name<A: Alloc>(s: &mut Session<'_, A>, code: &str) -> Text<A> {
    let mut hash = code.bytes().fold(0x811C_9DC5u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
    let windows = text(&s.state.a, s.state.get("WindowsFolder"));
    loop {
        let mut path = windows.clone();
        if path.last() != Some(&b'\\') {
            path.push(b'\\');
        }
        path.extend_from_slice(b"Installer\\");
        for i in (0..8).rev() {
            path.push(b"0123456789abcdef"[(hash >> (4 * i) & 15) as usize]);
        }
        path.extend_from_slice(b".msi");
        if s.machine.file_info(as_str(&path)).is_none() {
            return path;
        }
        hash = hash.wrapping_add(1);
    }
}

/// The installed files' size in KiB, rounded up (D926).
fn estimated_size<A: Alloc>(s: &Session<'_, A>) -> u32 {
    let Some(c) = s.state.costed.as_ref() else { return 0 };
    let bytes: u64 = c
        .files
        .iter()
        .filter(|f| final_state(&c.components[f.component].selection) == InstallState::Local)
        .map(|f| u64::try_from(f.size).unwrap_or(0))
        .sum();
    u32::try_from(bytes.div_ceil(1024)).unwrap_or(u32::MAX)
}

/// `PublishFeatures`: one empty value per feature under the product's
/// `Features` keys.
pub fn publish_features<A: Alloc>(s: &mut Session<'_, A>) -> Result<(), Stop> {
    let p = product(s, "PublishFeatures")?;
    if removing_product(s) {
        return Ok(());
    }
    let a = s.state.a.clone();
    let keys = [
        key(&a, &[CLASSES, "Features", as_str(&p.packed)]),
        key(&a, &[USER_DATA, "Products", as_str(&p.packed), "Features"]),
    ];
    let mut names: Vec<Text<A>, A> = Vec::new_in(a.clone());
    for f in &s.state.costed.as_ref().expect("costed").features {
        names.push(f.key.clone());
    }
    for k in &keys {
        queue(s, Op::CreateKey { key: k.clone() })?;
        for n in &names {
            write(s, k, as_str(n), sz(&a, ""))?;
        }
    }
    Ok(())
}

/// `UnpublishFeatures`: the `Features` key goes with the product.
pub fn unpublish_features<A: Alloc>(s: &mut Session<'_, A>) -> Result<(), Stop> {
    if !removing_product(s) {
        return Ok(());
    }
    let p = product(s, "UnpublishFeatures")?;
    let k = key(&s.state.a, &[CLASSES, "Features", as_str(&p.packed)]);
    queue(s, Op::RemoveKey { key: k })
}

/// `PublishProduct`: `Classes\Installer\Products` with its source list,
/// and the upgrade code's two keys; or their removal.
pub fn publish_product<A: Alloc>(s: &mut Session<'_, A>) -> Result<(), Stop> {
    let p = product(s, "PublishProduct")?;
    let a = s.state.a.clone();
    let products = key(&a, &[CLASSES, "Products", as_str(&p.packed)]);
    let mut upgrade = Vec::new_in(a.clone());
    let upgrade_keys = if pack(s.state.get("UpgradeCode"), &mut upgrade) {
        Some([
            key(&a, &[CLASSES, "UpgradeCodes", as_str(&upgrade)]),
            key(&a, &[INSTALLER, "UpgradeCodes", as_str(&upgrade)]),
        ])
    } else {
        None
    };
    if removing_product(s) {
        queue(s, Op::RemoveKey { key: products })?;
        for k in upgrade_keys.into_iter().flatten() {
            queue(s, Op::RemoveValue { key: k, name: p.packed.clone(), multi: None })?;
        }
        return Ok(());
    }
    let mut package_code = Vec::new_in(a.clone());
    let pc = text(&a, s.state.get("PackageCode"));
    pack(as_str(&pc), &mut package_code);
    let version = version_dword(s.state.get("ProductVersion")).unwrap_or(0);
    let language = s.state.get("ProductLanguage").parse::<u32>().unwrap_or(0);
    queue(s, Op::CreateKey { key: products.clone() })?;
    let name = text(&a, s.state.get("ProductName"));
    write(s, &products, "ProductName", sz(&a, as_str(&name)))?;
    write(s, &products, "PackageCode", sz(&a, as_str(&package_code)))?;
    write(s, &products, "Language", dword(&a, language))?;
    write(s, &products, "Version", dword(&a, version))?;
    for (n, v) in [
        ("Assignment", 1),
        ("AdvertiseFlags", 388),
        ("DeploymentFlags", 3),
        ("InstanceType", 0),
        ("AuthorizedLUAApp", 0),
    ] {
        write(s, &products, n, dword(&a, v))?;
    }
    write(s, &products, "Clients", multi(&a, &[":"]))?;
    let database = text(&a, s.state.get("OriginalDatabase"));
    let split = as_str(&database).rfind('\\').map_or(0, |i| i + 1);
    let (folder, file) = as_str(&database).split_at(split);
    let list = key(&a, &[as_str(&products.path), "SourceList"]);
    queue(s, Op::CreateKey { key: list.clone() })?;
    write(s, &list, "PackageName", sz(&a, file))?;
    let mut last = text(&a, "n;1;");
    last.extend_from_slice(folder.as_bytes());
    write(s, &list, "LastUsedSource", typed(&a, value_type::EXPAND_SZ, as_str(&last)))?;
    let media = key(&a, &[as_str(&list.path), "Media"]);
    queue(s, Op::CreateKey { key: media.clone() })?;
    write(s, &media, "1", sz(&a, ";"))?;
    let net = key(&a, &[as_str(&list.path), "Net"]);
    queue(s, Op::CreateKey { key: net.clone() })?;
    write(s, &net, "1", typed(&a, value_type::EXPAND_SZ, folder))?;
    for k in upgrade_keys.into_iter().flatten() {
        queue(s, Op::CreateKey { key: k.clone() })?;
        write(s, &k, as_str(&p.packed), sz(&a, ""))?;
    }
    Ok(())
}

/// `Installer\Folders`.
pub fn folders_key<A: Alloc>(a: &A) -> RegKey<A> {
    key(a, &[INSTALLER, "Folders"])
}

/// `FindRelatedProducts`: each `Upgrade` row's registered products of its
/// upgrade code, within its versions, go into its `ActionProperty`.
pub fn find_related_products<A: Alloc>(s: &mut Session<'_, A>) -> Result<(), Stop> {
    /// `msidbUpgradeAttributes*`.
    const MIN_INCLUSIVE: i32 = 0x100;
    const MAX_INCLUSIVE: i32 = 0x200;
    const LANGUAGES_EXCLUSIVE: i32 = 0x400;
    let a = s.state.a.clone();
    let rows = {
        let mut rows = Vec::new_in(a.clone());
        if let Some(t) = s.table("Upgrade").map_err(Stop)? {
            let c = |n| t.column(n);
            let (uc, vmin, vmax, lang, attr, prop) = (
                c("UpgradeCode"),
                c("VersionMin"),
                c("VersionMax"),
                c("Language"),
                c("Attributes"),
                c("ActionProperty"),
            );
            for r in &t.rows {
                let owned = |col| str_at(r, col).map(|v| text(&a, v));
                rows.push((
                    owned(uc),
                    owned(vmin),
                    owned(vmax),
                    owned(lang),
                    int_at(r, attr).unwrap_or(0),
                    owned(prop),
                ));
            }
        }
        rows
    };
    let this = text(&a, s.state.get("ProductCode"));
    for (code, min, max, languages, attributes, property) in rows {
        let (Some(code), Some(property)) = (code, property) else { continue };
        let mut upgrade = Vec::new_in(a.clone());
        if !pack(as_str(&code), &mut upgrade) {
            continue;
        }
        let k = key(&a, &[CLASSES, "UpgradeCodes", as_str(&upgrade)]);
        let mut products = Vec::new_in(a.clone());
        s.machine.names(k.key(), false, &mut products);
        let mut found = text(&a, s.state.get(as_str(&property)));
        for packed in &products {
            let mut product = Vec::new_in(a.clone());
            if !unpack(as_str(packed), &mut product) || product.eq_ignore_ascii_case(&this) {
                continue;
            }
            let props = key(&a, &[USER_DATA, "Products", as_str(packed), "InstallProperties"]);
            let Some(version) =
                read_text(&a, s.machine, &props, "Version").and_then(|v| as_str(&v).parse::<u32>().ok())
            else {
                continue;
            };
            let bound = |v: &Option<Text<A>>| v.as_ref().and_then(|v| version_dword(as_str(v)));
            if let Some(min) = bound(&min)
                && (version < min || (version == min && attributes & MIN_INCLUSIVE == 0))
            {
                continue;
            }
            if let Some(max) = bound(&max)
                && (version > max || (version == max && attributes & MAX_INCLUSIVE == 0))
            {
                continue;
            }
            if let Some(list) = languages.as_ref().filter(|l| !l.is_empty()) {
                let language = read_text(&a, s.machine, &props, "Language");
                let listed = as_str(list).split(',').any(|l| Some(l.trim().as_bytes()) == language.as_deref());
                if listed == (attributes & LANGUAGES_EXCLUSIVE != 0) {
                    continue;
                }
            }
            if !found.is_empty() {
                found.push(b';');
            }
            found.extend_from_slice(&product);
        }
        s.state.set(as_str(&property), as_str(&found));
    }
    Ok(())
}

/// Whether the text of an `ActionProperty` names a product.
fn names_a_product(value: &str) -> bool {
    value.split(';').any(|code| is_guid(code.trim()))
}

/// `RemoveExistingProducts`: removing another product from inside this
/// install is not implemented; with none to remove it does nothing. What
/// is not a product code in an `ActionProperty` names no product: Visual
/// C++ 2005's redistributable sets its own to `0` in the `Property` table
/// and installs on Windows (that the action skips such text is inferred).
pub fn remove_existing_products<A: Alloc>(s: &mut Session<'_, A>) -> Result<(), Stop> {
    let a = s.state.a.clone();
    let mut properties = Vec::new_in(a.clone());
    s.table("Upgrade").map_err(Stop)?;
    if let Some(t) = s.state.table("Upgrade") {
        let (attr, prop) = (t.column("Attributes"), t.column("ActionProperty"));
        for r in &t.rows {
            // msidbUpgradeAttributesOnlyDetect.
            if int_at(r, attr).unwrap_or(0) & 2 == 0
                && let Some(p) = str_at(r, prop)
            {
                properties.push(text(&a, p));
            }
        }
    }
    for p in &properties {
        if names_a_product(s.state.get(as_str(p))) {
            s.log(&[
                "RemoveExistingProducts: ",
                as_str(p),
                " names a product to remove, which minwine does not do yet; the install fails (D925)",
            ]);
            return Err(Stop(ERROR_INSTALL_FAILURE));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
