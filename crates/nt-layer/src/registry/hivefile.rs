//! The hive-file calls (D308): save, load, unload, restore, replace,
//! compress, compact and the open-subkey count, over regf files
//! (`registry::regf`), with the rules native runs r4 to r6 measured.

use std::os::unix::fs::{FileExt, MetadataExt};
use std::sync::Arc;

use guest_mem::GuestPtr;
use nt_abi::registry::KeyRequest;
use nt_abi::{NtReply, ObjectAttributes, Output};
use nt_types::abi::{BuffPtr, KeyOpenSubkeysInformation, KeyPidArray, Plain, UnicodeString};
use nt_types::registry::access as acc;
use nt_types::{Handle, NtStatus};
use registry::{KeyId, ROOT, Tree, regf};

use super::calls::key_of;
use super::path::Found;
use super::{HiveRef, KeyObject, Mount, MountParent, Node, Registry, security};
use crate::handles::Object;
use crate::{CallCtx, NtLayer, vfs};

/// `NtLoadKeyEx` flags (`wdm.h`).
const REG_APP_HIVE: u32 = 0x10;
const REG_PROCESS_PRIVATE: u32 = 0x20;
/// `NtRestoreKey` flags.
const REG_WHOLE_HIVE_VOLATILE: u32 = 0x1;
/// `NtSaveKeyEx` formats.
const REG_STANDARD_FORMAT: u32 = 1;
const REG_LATEST_FORMAT: u32 = 2;

fn u(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// The host file behind a file handle.
fn file_of(b: &NtLayer, h: Handle) -> Result<Arc<crate::FileObject>, NtStatus> {
    if h.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    match &b.handles.get(h)?.object {
        Object::File(f) => Ok(f.clone()),
        _ => Err(NtStatus::OBJECT_TYPE_MISMATCH),
    }
}

/// Read a whole host file.
fn read_all(f: &std::fs::File) -> Result<Vec<u8>, NtStatus> {
    let len = f.metadata().map_err(|_| NtStatus::REGISTRY_IO_FAILED)?.len() as usize;
    let mut buf = vec![0u8; len];
    f.read_exact_at(&mut buf, 0).map_err(|_| NtStatus::REGISTRY_IO_FAILED)?;
    Ok(buf)
}

/// Replace a host file's contents.
fn rewrite(f: &std::fs::File, bytes: &[u8]) -> Result<(), NtStatus> {
    f.set_len(0).map_err(|_| NtStatus::REGISTRY_IO_FAILED)?;
    f.write_all_at(bytes, 0).map_err(|_| NtStatus::REGISTRY_IO_FAILED)?;
    f.sync_data().map_err(|_| NtStatus::REGISTRY_IO_FAILED)
}

/// Parse a hive file: not one at all is `STATUS_REGISTRY_IO_FAILED`
/// (r4: `RegLoadAppKey` of `win.ini`), a malformed one corrupt (D308).
fn parse(bytes: &[u8]) -> Result<regf::Hive, NtStatus> {
    if !regf::is_hive(bytes) {
        return Err(NtStatus::REGISTRY_IO_FAILED);
    }
    regf::read(bytes).map_err(|_| NtStatus::REGISTRY_CORRUPT)
}

/// The descriptors a hive file gets: each key's own, or inherited down
/// from `top_sd` (D307).
fn descriptors(tree: &Tree, top: KeyId, top_sd: &[u8]) -> impl Fn(KeyId) -> Vec<u8> {
    let own: std::collections::HashMap<KeyId, Vec<u8>> =
        tree.preorder().iter().filter_map(|k| k.security().map(|s| (k.id(), s.to_vec()))).collect();
    let top_sd = top_sd.to_vec();
    let inherited = security::inherit(&top_sd);
    move |id| {
        if let Some(s) = own.get(&id) {
            s.clone()
        } else if id == top {
            top_sd.clone()
        } else {
            inherited.clone()
        }
    }
}

impl Registry {
    /// Write a loaded hive back to its file, in the version it was read in.
    pub(crate) fn write_mount(&mut self, i: u32) -> Result<(), NtStatus> {
        let sid = self.sid().unwrap_or_default();
        let m = self.mount(i)?;
        if !m.dirty {
            return Ok(());
        }
        let root_sd =
            m.tree.root().security().map(<[u8]>::to_vec).unwrap_or_else(|| security::root(security::Kind::User, &sid));
        let w = regf::Write {
            minor: m.minor,
            root_name: &m.root_name,
            file_name: &m.file_name,
            time: registry::filetime_now(),
        };
        let bytes = regf::write(&m.tree, ROOT, &w, &descriptors(&m.tree, ROOT, &root_sd)).map_err(super::status)?;
        rewrite(&m.file, &bytes)?;
        self.mount_mut(i)?.dirty = false;
        Ok(())
    }

    /// Unload a hive: written back, its replacement swapped in (D308).
    fn unload(&mut self, i: u32, vfs: &vfs::Vfs) -> Result<(), NtStatus> {
        self.write_mount(i)?;
        let m = self.mounts.get_mut(i as usize).and_then(Option::take).ok_or(NtStatus::INVALID_PARAMETER)?;
        if let Some((new, old)) = &m.replace {
            let current = read_all(&m.file)?;
            let fresh = read_all(new)?;
            let mode = vfs::OpenMode {
                disposition: nt_types::file::disposition::FILE_OVERWRITE_IF,
                directory: false,
                non_directory: true,
                read: false,
                write: true,
                keep_name: false,
            };
            let o = vfs.open(old, &mode)?;
            rewrite(&o.file, &current)?;
            rewrite(&m.file, &fresh)?;
        }
        Ok(())
    }
}

/// How many handles are open to keys of a hive.
fn handles_in(b: &NtLayer, hive: HiveRef) -> usize {
    b.handles.keys().filter(|k| matches!(k.node, Node::Key(h, _) if h == hive)).count()
}

/// The mount a target names, which must be a loaded hive's root.
fn mount_of(b: &mut NtLayer, target: &ObjectAttributes) -> Result<u32, NtStatus> {
    let root = if target.root == Handle::NULL { None } else { Some(key_of(b, target.root, 0)?.0) };
    match b.registry.resolve(root.as_deref(), target.name.as_deref().unwrap_or(&[]), true, false, false) {
        Ok(Found::Node { node: Node::Key(HiveRef::Mount(i), ROOT), .. }) => Ok(i),
        // A store hive, or a key that is not a hive's root (r6: SOFTWARE).
        Ok(Found::Node { .. }) => Err(NtStatus::ACCESS_DENIED),
        Ok(Found::Missing { .. }) | Err(NtStatus::OBJECT_NAME_NOT_FOUND) => Err(NtStatus::INVALID_PARAMETER),
        Err(s) => Err(s),
    }
}

fn save(b: &mut NtLayer, key: Handle, file: Handle, format: u32) -> Result<NtReply, NtStatus> {
    let minor = match format {
        REG_STANDARD_FORMAT => 3,
        REG_LATEST_FORMAT => 5,
        _ => return Err(NtStatus::INVALID_PARAMETER),
    };
    let (k, _) = key_of(b, key, 0)?;
    let f = file_of(b, file)?;
    let Node::Key(h, id) = k.node else { return Err(NtStatus::ACCESS_DENIED) };
    let top_sd = super::calls::security_of(&mut b.registry, &k)?;
    let name: Vec<u16> = b.registry.key_name(&k)?.rsplit('\\').next().unwrap_or("").encode_utf16().collect();
    let bytes = b.registry.read(h, |t| {
        let w = regf::Write { minor, root_name: &name, file_name: &[], time: registry::filetime_now() };
        regf::write(t, id, &w, &descriptors(t, id, &top_sd))
    })?;
    let bytes = bytes.map_err(super::status)?;
    rewrite(&f.file, &bytes)?;
    Ok(NtReply::Status(NtStatus::SUCCESS))
}

#[allow(clippy::too_many_arguments)]
fn load(
    b: &mut NtLayer,
    target: ObjectAttributes,
    file: ObjectAttributes,
    flags: u32,
    access: u32,
    root_out: Option<GuestPtr<Handle>>,
) -> Result<NtReply, NtStatus> {
    let app = flags & REG_APP_HIVE != 0;
    // The target: one name below MACHINE or USER, or A for an application hive.
    let comps = super::path::components(target.name.as_deref().unwrap_or(&[]));
    let is = |c: &[u16], s: &str| registry::tree::eq_fold(c, &u(s));
    if target.root != Handle::NULL || comps.len() != 3 || !is(&comps[0], "REGISTRY") {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let parent = if app && is(&comps[1], "A") {
        MountParent::Apps
    } else if !app && is(&comps[1], "MACHINE") {
        MountParent::Machine
    } else if !app && is(&comps[1], "USER") {
        MountParent::User
    } else {
        return Err(NtStatus::ACCESS_DENIED);
    };
    let name = comps[2].clone();
    let path = b.normalize(&file)?;
    let mode = vfs::OpenMode {
        disposition: if app {
            nt_types::file::disposition::FILE_OPEN_IF
        } else {
            nt_types::file::disposition::FILE_OPEN
        },
        directory: false,
        non_directory: true,
        read: true,
        write: true,
        keep_name: false,
    };
    let opened = b.vfs.open(&path, &mode)?;
    let meta = opened.file.metadata().map_err(|_| NtStatus::REGISTRY_IO_FAILED)?;
    let id = (meta.dev(), meta.ino());
    // A second load of an application hive shares it (r4), unless either
    // load is process-private.
    if app && let Some(i) = b.registry.mounts.iter().position(|m| m.as_ref().is_some_and(|m| m.id == id)) {
        let m = b.registry.mount(i as u32)?;
        if m.exclusive || flags & REG_PROCESS_PRIVATE != 0 {
            return Err(NtStatus::SHARING_VIOLATION);
        }
        return root_handle(b, i as u32, access, root_out);
    }
    if !app
        && b.registry
            .resolve(None, target.name.as_deref().unwrap_or(&[]), true, false, false)
            .is_ok_and(|f| matches!(f, Found::Node { .. }))
    {
        return Err(NtStatus::OBJECT_NAME_COLLISION);
    }
    let mut bytes = read_all(&opened.file)?;
    if app && bytes.is_empty() {
        // A missing file is created as an empty hive (r4).
        let sd = security::root(security::Kind::User, &b.registry.sid().unwrap_or_default());
        let file_name: Vec<u16> = path.to_string().encode_utf16().collect();
        bytes = regf::empty(&name, &file_name, registry::filetime_now(), &sd);
        rewrite(&opened.file, &bytes)?;
    }
    let hive = parse(&bytes)?;
    let m = Mount {
        parent,
        name,
        root_name: hive.root_name,
        file_name: hive.file_name,
        tree: hive.tree,
        file: opened.file,
        id,
        minor: hive.minor,
        dirty: false,
        exclusive: app && flags & REG_PROCESS_PRIVATE != 0,
        unload_when_idle: app,
        unload_event: None,
        replace: None,
    };
    let i = match b.registry.mounts.iter().position(Option::is_none) {
        Some(i) => {
            b.registry.mounts[i] = Some(m);
            i
        }
        None => {
            b.registry.mounts.push(Some(m));
            b.registry.mounts.len() - 1
        }
    } as u32;
    if root_out.is_some() {
        return root_handle(b, i, access, root_out);
    }
    Ok(NtReply::Status(NtStatus::SUCCESS))
}

/// A handle to a loaded hive's root, written to `root_out`.
fn root_handle(b: &mut NtLayer, i: u32, access: u32, root_out: Option<GuestPtr<Handle>>) -> Result<NtReply, NtStatus> {
    let Some(out) = root_out else { return Ok(NtReply::Status(NtStatus::SUCCESS)) };
    let granted = nt_types::registry::grant(access)?;
    let k = KeyObject::new(Node::Key(HiveRef::Mount(i), ROOT), false, None);
    let handle = b.handles.insert_entry(crate::waits::new_entry(Object::Key(k), granted, 0))?;
    Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out: out, extra: Vec::new() })
}

fn unload(b: &mut NtLayer, target: ObjectAttributes, event: Handle) -> Result<NtReply, NtStatus> {
    let i = mount_of(b, &target)?;
    if handles_in(b, HiveRef::Mount(i)) > 0 {
        if event == Handle::NULL {
            // A handle open in the hive (r6: Win32 5; r7: the status).
            return Err(NtStatus::CANNOT_DELETE);
        }
        let e =
            crate::waits::sync_of(b, event, nt_abi::SyncKind::Event, nt_types::sync::event::MODIFY_STATE)?.obj.clone();
        let m = b.registry.mount_mut(i)?;
        m.unload_when_idle = true;
        m.unload_event = Some(e);
        return Ok(NtReply::Status(NtStatus::PENDING));
    }
    let NtLayer { registry, vfs, .. } = b;
    registry.unload(i, vfs)?;
    Ok(NtReply::Status(NtStatus::SUCCESS))
}

fn restore(b: &mut NtLayer, key: Handle, file: Handle, flags: u32) -> Result<NtReply, NtStatus> {
    let (k, _) = key_of(b, key, acc::SET_VALUE)?;
    let Node::Key(h, id) = k.node else { return Err(NtStatus::ACCESS_DENIED) };
    if flags & REG_WHOLE_HIVE_VOLATILE != 0 && id != ROOT {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let f = file_of(b, file)?;
    let source = parse(&read_all(&f.file)?)?;
    b.registry.write(h, |t| {
        // Clear the key: subkeys bottom-up, then values.
        let mut stack = vec![id];
        let mut order = Vec::new();
        while let Some(k) = stack.pop() {
            let key = t.tree().key(k).ok_or(registry::Error::KeyDeleted)?;
            stack.extend(key.subkeys());
            if k != id {
                order.push(k);
            }
        }
        for k in order.into_iter().rev() {
            t.delete_key(k)?;
        }
        let names: Vec<Vec<u16>> =
            t.tree().key(id).ok_or(registry::Error::KeyDeleted)?.values().iter().map(|v| v.name.clone()).collect();
        for n in names {
            t.delete_value(id, &n)?;
        }
        copy(t, &source.tree, ROOT, id)
    })?;
    b.registry.check();
    Ok(NtReply::Status(NtStatus::SUCCESS))
}

/// Copy `from`'s values and subtree below `src` into `dst` of `t`.
fn copy(t: &mut registry::Txn<'_>, from: &Tree, src: KeyId, dst: KeyId) -> Result<(), registry::Error> {
    let k = from.key(src).ok_or(registry::Error::KeyDeleted)?;
    for v in k.values() {
        t.set_value(dst, &v.name, v.ty, &v.data)?;
    }
    if let Some(sd) = k.security() {
        t.set_security(dst, Some(sd))?;
    }
    for s in k.subkeys() {
        let c = from.key(s).ok_or(registry::Error::KeyDeleted)?;
        let f = if c.is_link() { registry::flags::LINK } else { 0 };
        let (id, _) = t.create_key(dst, c.name(), c.class(), f)?;
        copy(t, from, s, id)?;
        t.set_last_write(id, c.last_write())?;
    }
    Ok(())
}

fn replace(
    b: &mut NtLayer,
    new_file: ObjectAttributes,
    key: Handle,
    old_file: ObjectAttributes,
) -> Result<NtReply, NtStatus> {
    let (k, _) = key_of(b, key, 0)?;
    let i = match k.node {
        Node::Key(HiveRef::Mount(i), ROOT) => i,
        // The prefix's hives are not regf files (D308).
        Node::Key(HiveRef::Store(_), ROOT) => return Err(NtStatus::ACCESS_DENIED),
        _ => return Err(NtStatus::INVALID_PARAMETER),
    };
    let path = b.normalize(&new_file)?;
    let mode = vfs::OpenMode {
        disposition: nt_types::file::disposition::FILE_OPEN,
        directory: false,
        non_directory: true,
        read: true,
        write: false,
        keep_name: false,
    };
    let opened = b.vfs.open(&path, &mode)?;
    parse(&read_all(&opened.file)?)?;
    let old = b.normalize(&old_file)?;
    b.registry.mount_mut(i)?.replace = Some((opened.file, old));
    Ok(NtReply::Status(NtStatus::SUCCESS))
}

fn compress(b: &mut NtLayer, key: Handle) -> Result<NtReply, NtStatus> {
    let (k, _) = key_of(b, key, 0)?;
    match k.node {
        Node::Key(_, ROOT) => Ok(NtReply::Status(NtStatus::SUCCESS)),
        _ => Err(NtStatus::INVALID_PARAMETER),
    }
}

fn open_subkeys(
    b: &mut NtLayer,
    ctx: &CallCtx,
    target: ObjectAttributes,
    count_out: Option<GuestPtr<u32>>,
    buffer: Option<(GuestPtr<u8>, u32)>,
    required: Option<GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    let root = if target.root == Handle::NULL { None } else { Some(key_of(b, target.root, 0)?.0) };
    let found = b.registry.resolve(root.as_deref(), target.name.as_deref().unwrap_or(&[]), true, false, false)?;
    let hive = match found {
        Found::Node { node: Node::Key(h, ROOT), .. } => h,
        _ => return Err(NtStatus::INVALID_PARAMETER),
    };
    let keys: Vec<Arc<KeyObject>> =
        b.handles.keys().filter(|k| matches!(k.node, Node::Key(h, _) if h == hive)).cloned().collect();
    // One more for the hive's own root reference (r6: one handle, 2).
    let count = keys.len() as u32 + 1;
    if let Some(out) = count_out {
        return Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![Output::u32(out, count)] });
    }
    let (buf, length) = buffer.expect("the Ex call has a buffer");
    // KEY_OPEN_SUBKEYS_INFORMATION: Count, then { ProcessId, KeyName }, then
    // the names.
    let names: Vec<Vec<u16>> =
        keys.iter().filter_map(|k| b.registry.key_name(k).ok()).map(|n| n.encode_utf16().collect()).collect();
    let head = KeyOpenSubkeysInformation::SIZE + KeyPidArray::SIZE * names.len();
    let total = head + names.iter().map(|n| n.len() * 2).sum::<usize>();
    let mut outputs = Vec::new();
    if let Some(r) = required {
        outputs.push(Output::u32(r, total as u32));
    }
    if (length as usize) < total {
        return Ok(NtReply::Out { status: NtStatus::BUFFER_TOO_SMALL, outputs });
    }
    let mut d = vec![0u8; total];
    KeyOpenSubkeysInformation { count: names.len() as u32, _pad0: 0 }.write_to(&mut d);
    let mut text = head;
    for (i, n) in names.iter().enumerate() {
        // The name's bytes, no NUL: both lengths the same.
        let bytes = (n.len() * 2) as u16;
        let entry = KeyPidArray {
            process_id: u64::from(ctx.pid),
            key_name: UnicodeString {
                length: bytes,
                maximum_length: bytes,
                buffer: BuffPtr::new(buf.addr() + text as u64),
            },
        };
        entry.write_to(&mut d[KeyOpenSubkeysInformation::SIZE + KeyPidArray::SIZE * i..]);
        for (j, c) in n.iter().enumerate() {
            d[text + 2 * j..text + 2 * j + 2].copy_from_slice(&c.to_le_bytes());
        }
        text += n.len() * 2;
    }
    outputs.insert(0, Output::new(buf.addr(), d));
    Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
}

/// One of the hive-file calls.
pub(crate) fn dispatch(b: &mut NtLayer, ctx: &CallCtx, r: KeyRequest) -> Result<NtReply, NtStatus> {
    use KeyRequest as K;
    match r {
        K::Save { key, file, format } => save(b, key, file, format),
        K::Load { target, file, flags, access, root_out, .. } => load(b, target, file, flags, access, root_out),
        K::Unload { target, event } => unload(b, target, event),
        K::Restore { key, file, flags } => restore(b, key, file, flags),
        K::Replace { new_file, key, old_file } => replace(b, new_file, key, old_file),
        K::Compact { keys } => {
            for k in keys {
                key_of(b, k, 0)?;
            }
            Ok(NtReply::Status(NtStatus::SUCCESS))
        }
        K::Compress { key } => compress(b, key),
        K::QueryOpenSubKeys { target, count_out, buffer, required } => {
            open_subkeys(b, ctx, target, count_out, buffer, required)
        }
        _ => unreachable!("the key calls are in calls.rs"),
    }
}

/// Write a loaded hive back to its file (`NtFlushKey`).
pub(crate) fn write_back(r: &mut Registry, i: u32) -> Result<(), NtStatus> {
    r.write_mount(i)
}

/// The last handle of a key object closed: a loaded hive waiting to be
/// unloaded (an application hive, or `NtUnloadKeyEx`) with no handle left
/// is written back and unloaded, and its event set (D308).
pub(crate) fn closed(b: &mut NtLayer, k: &Arc<KeyObject>) {
    let Node::Key(HiveRef::Mount(i), _) = k.node else { return };
    if handles_in(b, HiveRef::Mount(i)) > 0 {
        return;
    }
    let (idle, event) = match b.registry.mount(i) {
        Ok(m) => (m.unload_when_idle, m.unload_event.clone()),
        Err(_) => return,
    };
    if !idle {
        return;
    }
    let NtLayer { registry, vfs, engine, .. } = b;
    let _ = registry.unload(i, vfs);
    if let Some(e) = event {
        let _ = crate::sync::SyncBackend::set_event(engine, &e);
    }
}

/// Write every loaded hive back (process exit).
pub(crate) fn flush_all(r: &mut Registry) {
    for i in 0..r.mounts.len() as u32 {
        let _ = r.write_mount(i);
    }
}
