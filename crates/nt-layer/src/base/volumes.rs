//! The prefix's volumes (M11, D1304): the DOS device names programs define,
//! the folders where a volume is mounted, and the volumes' labels.
//!
//! - All of it is in the prefix's registry, below `HKLM\SECURITY\minwine`,
//!   so every process of the prefix sees it and the host's own names, mounts
//!   and labels are never touched.
//! - A definition (`DefineDosDevice`) is in a volatile key: it lasts until
//!   the host restarts, where Windows keeps it until the user logs off. The
//!   value of a name holds its mappings, the newest first.
//! - A defined name is looked up only when a name is not one of minwine's
//!   own, so the names of files on `C:` and `Z:` cost nothing more. It then
//!   stands for its newest mapping, which can lead to another defined name.
//! - A mounted folder is a reparse point ([`crate::reparse`]); the key
//!   `MountPoints` remembers where they are, for a list of them. A folder
//!   that is no mounted folder any more is left out of the list.

use guest_mem::GuestPtr;
use nt_abi::base::DosDevices;
use nt_abi::{IoStatusBlock, NtReply, Output};
use nt_types::file::access::FILE_WRITE_DATA;
use nt_types::file::fs_class;
use nt_types::volume::{MAX_LABEL, MAX_MAPPINGS, MAX_NAME, op};
use nt_types::{Handle, NtStatus};
use registry::HiveKind;

use crate::registry::{HiveRef, Registry};
use crate::vfs::{self, NtPath, Root};
use crate::{NtLayer, Object};

/// The keys below `HKLM\SECURITY\minwine`.
const DEVICES: &str = "DosDevices";
const FOLDERS: &str = "MountPoints";
const LABELS: &str = "VolumeLabels";
const PARENTS: [&str; 2] = ["SECURITY", "minwine"];

const REG_SZ: u32 = 1;
const REG_MULTI_SZ: u32 = 7;

/// The most mappings followed in one name, as of symbolic links (D1300).
const MAX_FOLLOWED: usize = 32;
/// The most names defined, and folders remembered, at a time.
const MAX_ENTRIES: usize = 1024;
/// The most bytes one of the keys holds: the hive is one file, which every
/// process of the prefix reads.
const MAX_BYTES: usize = 4 << 20;

const MACHINE: HiveRef = HiveRef::Store(HiveKind::Machine);

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// The strings of `REG_MULTI_SZ` or `REG_SZ` data.
fn strings(data: &[u8]) -> Vec<Vec<u16>> {
    let u: Vec<u16> = data.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
    u.split(|&c| c == 0).take_while(|s| !s.is_empty()).map(<[u16]>::to_vec).collect()
}

/// `list` as units: each string with its NUL, then one more.
fn multi(list: &[Vec<u16>]) -> Vec<u16> {
    let mut out: Vec<u16> = list.iter().flat_map(|s| s.iter().copied().chain([0])).collect();
    if out.is_empty() {
        out.push(0);
    }
    out.push(0);
    out
}

fn to_bytes(u: &[u16]) -> Vec<u8> {
    u.iter().flat_map(|c| c.to_le_bytes()).collect()
}

/// The values of one of the keys: name and strings.
fn values(r: &mut Registry, key: &str) -> Vec<(Vec<u16>, Vec<Vec<u16>>)> {
    let path: Vec<Vec<u16>> = PARENTS.iter().chain([&key]).map(|s| units(s)).collect();
    let path: Vec<&[u16]> = path.iter().map(Vec::as_slice).collect();
    r.read(MACHINE, |t| {
        let key = t.key(t.lookup(::registry::ROOT, &path)?)?;
        Some(key.values().iter().map(|v| (v.name.clone(), strings(&v.data))).collect())
    })
    .ok()
    .flatten()
    .unwrap_or_default()
}

/// The strings of the value `name` of one of the keys.
fn value(r: &mut Registry, key: &str, name: &[u16]) -> Vec<Vec<u16>> {
    let path: Vec<Vec<u16>> = PARENTS.iter().chain([&key]).map(|s| units(s)).collect();
    let path: Vec<&[u16]> = path.iter().map(Vec::as_slice).collect();
    r.read(MACHINE, |t| Some(strings(&t.key(t.lookup(::registry::ROOT, &path)?)?.value(name)?.data)))
        .ok()
        .flatten()
        .unwrap_or_default()
}

/// `key` below [`PARENTS`], made if it is not there.
fn key_id(t: &mut ::registry::Txn<'_>, key: &str) -> Result<::registry::KeyId, ::registry::Error> {
    let volatile = if key == DEVICES { ::registry::flags::VOLATILE } else { 0 };
    let mut id = ::registry::ROOT;
    for (part, flags) in PARENTS.iter().map(|p| (*p, 0)).chain([(key, volatile)]) {
        id = t.create_key(id, &units(part), None, flags)?.0;
    }
    Ok(id)
}

/// Change the value `name` of one of the keys in one commit: `f` turns its
/// strings into the new ones, none of them to delete the value. What makes
/// nothing larger is never refused for want of room.
fn change(
    r: &mut Registry,
    key: &str,
    name: &[u16],
    ty: u32,
    f: impl FnOnce(Vec<Vec<u16>>) -> Result<Vec<Vec<u16>>, NtStatus>,
) -> Result<(), NtStatus> {
    let mut refused = None;
    let done = r.write(MACHINE, |t| {
        let id = key_id(t, key)?;
        let k = t.tree().key(id).ok_or(::registry::Error::KeyDeleted)?;
        let old = k.value(name);
        let known = old.is_some();
        let new = f(old.map(|v| strings(&v.data)).unwrap_or_default()).and_then(|new| {
            let size = |name: &[u16], data: usize| 2 * name.len() + data;
            let used: usize = k.values().iter().map(|v| size(&v.name, v.data.len())).sum();
            let before = old.map_or(0, |v| size(&v.name, v.data.len()));
            let after = size(name, 2 * multi(&new).len());
            let full =
                (!known && k.values().len() >= MAX_ENTRIES) || (after > before && used - before + after > MAX_BYTES);
            if full && !new.is_empty() { Err(NtStatus::INSUFFICIENT_RESOURCES) } else { Ok(new) }
        });
        match new {
            Ok(new) if new.is_empty() && !known => Ok(()),
            Ok(new) if new.is_empty() => t.delete_value(id, name),
            Ok(new) => {
                let text = if ty == REG_SZ { [new[0].as_slice(), &[0]].concat() } else { multi(&new) };
                t.set_value(id, name, ty, &to_bytes(&text))
            }
            Err(s) => {
                refused = Some(s);
                Ok(())
            }
        }
    });
    match refused {
        Some(s) => Err(s),
        None => done,
    }
}

/// `\??\NAME` or `\??\NAME\rest`: the name, and the rest with its separator.
fn split(name: &str) -> Option<(&str, &str)> {
    let dos = [r"\??\", r"\DosDevices\"]
        .iter()
        .find_map(|p| name.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p)).then(|| &name[p.len()..]))?;
    let at = dos.find('\\').unwrap_or(dos.len());
    (at > 0).then(|| dos.split_at(at))
}

impl NtLayer {
    /// The name the absolute name `name` stands for through the DOS device
    /// names programs defined; `None` when it begins with none of them, or
    /// they lead in a circle.
    pub(crate) fn defined_name(&mut self, name: &str) -> Option<String> {
        let mut now: Option<String> = None;
        for _ in 0..=MAX_FOLLOWED {
            let mut current = now.as_deref().unwrap_or(name);
            while let Some(rest) = vfs::after_global_root(current) {
                current = rest;
            }
            let Some((device, rest)) = split(current) else { return now };
            let mappings = value(&mut self.registry, DEVICES, &units(device));
            let Some(target) = mappings.first() else { return now };
            let target = String::from_utf16(target).ok()?;
            let target = if rest.is_empty() { target.as_str() } else { target.trim_end_matches('\\') };
            now = Some(format!("{target}{rest}"));
        }
        None
    }

    /// [`vfs::normalize_absolute`], with the names programs defined.
    pub fn normalize_name(&mut self, name: &str) -> Result<NtPath, NtStatus> {
        match vfs::normalize_absolute(name) {
            Err(s @ (NtStatus::OBJECT_PATH_NOT_FOUND | NtStatus::OBJECT_NAME_NOT_FOUND)) => {
                self.defined_name(name).map_or(Err(s), |n| vfs::normalize_absolute(&n))
            }
            r => r,
        }
    }
}

/// Is `name` one that minwine has itself, which no program takes over? On
/// Windows the names made at system start are protected (Learn,
/// `DefineDosDevice`), but for an administrator; that they are for one too is
/// minwine's.
fn is_system_name(name: &str) -> bool {
    const NAMES: [&str; 8] = ["CON", "CONIN$", "CONOUT$", "GLOBALROOT", "MAILSLOT", "NUL", "PIPE", "GLOBAL"];
    NAMES.iter().any(|n| n.eq_ignore_ascii_case(name)) || vfs::normalize_absolute(&format!(r"\??\{name}")).is_ok()
}

/// `MinwineDosDevices`.
pub(super) fn call(b: &mut NtLayer, d: &DosDevices) -> Result<NtReply, NtStatus> {
    let changes = matches!(d.op, op::DEFINE | op::REMOVE | op::REMOVE_EXACT);
    if changes || d.op == op::QUERY {
        let bad = |c: &u16| *c < 0x20 || *c == u16::from(b'\\') || *c == u16::from(b'/');
        if d.name.is_empty() || d.name.len() > MAX_NAME || d.name.iter().any(bad) || d.target.contains(&0) {
            return Err(NtStatus::OBJECT_NAME_INVALID);
        }
    }
    if changes && is_system_name(&vfs::utf16_name(&d.name)?) {
        // What is no mapping of the name is not there to be taken away (native
        // run 52106714478, D1416).
        let own = rtl::volume::own_device(&d.name).map(units);
        let end = if d.op == op::REMOVE_EXACT { usize::MAX } else { d.target.len() };
        let none = |own: Vec<u16>| !::registry::tree::eq_fold(&own[..own.len().min(end)], &d.target);
        let missing = d.op != op::DEFINE && !d.target.is_empty() && own.is_some_and(none);
        return Err(if missing { NtStatus::OBJECT_NAME_NOT_FOUND } else { NtStatus::ACCESS_DENIED });
    }
    let list = match d.op {
        op::DEFINE => {
            if d.target.is_empty() {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            change(&mut b.registry, DEVICES, &d.name, REG_MULTI_SZ, |mut all| {
                all.insert(0, d.target.clone());
                let taken: usize = all.iter().map(|s| s.len() + 1).sum();
                if taken < MAX_MAPPINGS { Ok(all) } else { Err(NtStatus::INSUFFICIENT_RESOURCES) }
            })?;
            return Ok(NtReply::Status(NtStatus::SUCCESS));
        }
        op::REMOVE | op::REMOVE_EXACT => {
            let exact = d.op == op::REMOVE_EXACT;
            change(&mut b.registry, DEVICES, &d.name, REG_MULTI_SZ, |mut all| {
                // Without a target there need not be one (run 52106714478).
                if all.is_empty() && d.target.is_empty() {
                    return Ok(all);
                }
                let is = |m: &Vec<u16>| {
                    let same = |n: usize| m.get(..n).is_some_and(|m| ::registry::tree::eq_fold(m, &d.target));
                    if exact { same(m.len()) } else { same(d.target.len()) }
                };
                let at = all.iter().position(is).ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)?;
                all.remove(at);
                Ok(all)
            })?;
            return Ok(NtReply::Status(NtStatus::SUCCESS));
        }
        op::QUERY => {
            let all = value(&mut b.registry, DEVICES, &d.name);
            if all.is_empty() {
                return Err(NtStatus::OBJECT_NAME_NOT_FOUND);
            }
            all
        }
        op::NAMES => values(&mut b.registry, DEVICES).into_iter().map(|(name, _)| name).collect(),
        op::MOUNTS => values(&mut b.registry, FOLDERS)
            .into_iter()
            .filter_map(|(mut name, _)| {
                let root = mounted(b, &name)?;
                name.push(b'\\'.into());
                Some([name, vec![root.letter().into()]])
            })
            .flatten()
            .collect(),
        _ => return Err(NtStatus::INVALID_PARAMETER),
    };
    let bytes = to_bytes(&multi(&list));
    let mut outputs = Vec::new();
    if let Some(p) = d.return_length {
        outputs.push(Output::new(p.addr(), (bytes.len() as u32).to_le_bytes().to_vec()));
    }
    let status = if bytes.len() > d.length as usize {
        NtStatus::BUFFER_TOO_SMALL
    } else {
        outputs.push(Output::new(d.buffer.addr(), bytes));
        NtStatus::SUCCESS
    };
    Ok(NtReply::Out { status, outputs })
}

/// The volume mounted in the folder `name` of the list, if one still is.
fn mounted(b: &NtLayer, name: &[u16]) -> Option<Root> {
    let path = vfs::normalize_absolute(&format!(r"\??\{}", String::from_utf16(name).ok()?)).ok()?;
    crate::reparse::mounted_at(&b.vfs, &path)
}

/// The folder `path` became a mounted folder of `root`'s volume, or with
/// none is one no more. When the list is full, the folders that are none any
/// more (deleted or moved) are taken out of it.
pub(crate) fn remember_folder(b: &mut NtLayer, path: &NtPath, root: Option<Root>) -> Result<(), NtStatus> {
    let name = path.to_string();
    let name = units(name.strip_prefix(r"\??\").ok_or(NtStatus::OBJECT_TYPE_MISMATCH)?);
    let put = |b: &mut NtLayer| {
        let new = root.map(|r| vec![r.letter().into()]).into_iter().collect();
        change(&mut b.registry, FOLDERS, &name, REG_SZ, |_| Ok(new))
    };
    match put(b) {
        Err(NtStatus::INSUFFICIENT_RESOURCES) => {}
        done => return done,
    }
    let mut gone = values(&mut b.registry, FOLDERS);
    gone.retain(|(name, _)| mounted(b, name).is_none());
    b.registry.write(MACHINE, |t| {
        let id = key_id(t, FOLDERS)?;
        for (name, _) in &gone {
            // Another process may have taken it out.
            if t.tree().key(id).is_some_and(|k| k.value(name).is_some()) {
                t.delete_value(id, name)?;
            }
        }
        Ok(())
    })?;
    put(b)
}

/// The label of `root`'s volume.
pub(crate) fn label(b: &mut NtLayer, root: Root) -> Vec<u16> {
    value(&mut b.registry, LABELS, &[root.letter().into()]).into_iter().next().unwrap_or_default()
}

/// `NtSetVolumeInformationFile`: the label (`FileFsLabelInformation`), kept in
/// the prefix. The handle needs `FILE_WRITE_DATA`, as the documentation of
/// `ZwSetVolumeInformationFile` says.
pub(super) fn set(
    b: &mut NtLayer,
    h: Handle,
    io_status: GuestPtr<IoStatusBlock>,
    class: u32,
    data: &[u8],
) -> Result<NtReply, NtStatus> {
    match class {
        fs_class::LABEL => {}
        // Quotas and object ids are not kept here.
        fs_class::CONTROL | fs_class::OBJECT_ID => return Err(NtStatus::NOT_IMPLEMENTED),
        _ => return Err(NtStatus::INVALID_INFO_CLASS),
    }
    let Some((length, text)) = data.split_first_chunk::<4>() else { return Err(NtStatus::INFO_LENGTH_MISMATCH) };
    let length = u32::from_le_bytes(*length) as usize;
    let text = text.get(..length).ok_or(NtStatus::INVALID_PARAMETER)?;
    if !length.is_multiple_of(2) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let text: Vec<u16> = text.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
    if h.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let e = b.handles.get(h)?;
    let Object::File(f) = &e.object else { return Err(NtStatus::INVALID_DEVICE_REQUEST) };
    let NtPath::File { root, .. } = f.nt_path() else { return Err(NtStatus::INVALID_DEVICE_REQUEST) };
    if f.pipe.is_some() || f.mailslot.is_some() {
        return Err(NtStatus::INVALID_DEVICE_REQUEST);
    }
    if e.access.0 & FILE_WRITE_DATA == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    // A NUL would end the label where it is stored (inferred to be refused).
    if text.len() > MAX_LABEL || text.contains(&0) {
        return Err(NtStatus::INVALID_VOLUME_LABEL);
    }
    let new = if text.is_empty() { Vec::new() } else { vec![text] };
    change(&mut b.registry, LABELS, &[root.letter().into()], REG_SZ, |_| Ok(new))?;
    Ok(NtReply::io(NtStatus::SUCCESS, 0, io_status))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_and_names() {
        assert_eq!(multi(&[]), [0, 0]);
        let list = vec![units("ab"), units("c")];
        assert_eq!(multi(&list), [97, 98, 0, 99, 0, 0]);
        assert_eq!(strings(&to_bytes(&multi(&list))), list);
        assert_eq!(split(r"\??\D:\x\y"), Some(("D:", r"\x\y")));
        assert_eq!(split(r"\dosdevices\COM7"), Some(("COM7", "")));
        assert_eq!(split(r"\GLOBAL??\D:"), None, "what a program defines is in its own names");
        assert_eq!(split(r"\??\"), None);
        assert_eq!(split(r"\??\\x"), None);
        for own in ["C:", "z:", "nul", "PIPE", "Mailslot", "con", "GLOBALROOT"] {
            assert!(is_system_name(own), "{own}");
        }
        for free in ["D:", "COM1", "thing"] {
            assert!(!is_system_name(free), "{free}");
        }
    }
}
