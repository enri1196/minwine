//! The key calls (D305 to D308): checks in the order Windows makes them,
//! as native runs r3 to r6 of M9 Task 19 measured.

use std::mem::offset_of;
use std::sync::Arc;

use guest_mem::{GuestPtr, field};
use nt_abi::registry::KeyRequest;
use nt_abi::{NtReply, ObjectAttributes, Output};
use nt_types::abi::{KeyValueEntry, Plain};
use nt_types::registry::{access as acc, disposition, options as opt, set_class};
use nt_types::{Handle, NtStatus};
use registry::{HiveKind, KeyId, ROOT};

use super::path::Found;
use super::{HiveRef, KeyObject, Node, Registry, info, security};
use crate::handles::{Access, Object};
use crate::{CallCtx, NtLayer, pending};

/// `OBJ_*` attribute bits a key call takes (anything else is
/// `STATUS_INVALID_PARAMETER`, r3).
const OBJ_VALID: u32 = 0x1FF2;
const OBJ_INHERIT: u32 = 0x02;

/// The key object behind `h`, with `needed` access granted (D305).
pub(crate) fn key_of(b: &NtLayer, h: Handle, needed: u32) -> Result<(Arc<KeyObject>, u32), NtStatus> {
    if h.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let e = b.handles.get(h)?;
    let Object::Key(k) = &e.object else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    if e.access.0 & needed != needed {
        return Err(NtStatus::ACCESS_DENIED);
    }
    Ok((k.clone(), e.access.0))
}

/// The hive key of a key object; a virtual node is `STATUS_ACCESS_DENIED`
/// for a change.
fn hive_key(k: &KeyObject) -> Result<(HiveRef, KeyId), NtStatus> {
    match k.node {
        Node::Key(h, id) => Ok((h, id)),
        _ => Err(NtStatus::ACCESS_DENIED),
    }
}

/// Is the key still there?
fn alive(r: &mut Registry, h: HiveRef, id: KeyId) -> Result<(), NtStatus> {
    if r.read(h, |t| t.key(id).is_some())? { Ok(()) } else { Err(NtStatus::KEY_DELETED) }
}

/// What a key's information classes report.
pub(crate) fn view(r: &mut Registry, k: &KeyObject) -> Result<info::KeyView, NtStatus> {
    let full: Vec<u16> = r.key_name(k)?.encode_utf16().collect();
    let name = full.rsplit(|&c| c == b'\\' as u16).next().unwrap_or(&[]).to_vec();
    let tags = k.tags();
    let mut v = match k.node {
        Node::Key(h, id) => {
            let mounts = mounts_below(r, k.node);
            let v = r.read(h, |t| {
                let key = t.key(id)?;
                let m = key.marks();
                Some(info::KeyView {
                    class: key.class().map(<[u16]>::to_vec),
                    last_write: key.last_write(),
                    subkeys: key.subkey_count() as u32,
                    values: key.values().len() as u32,
                    max_name: m.subkey_name,
                    max_class: m.subkey_class,
                    max_value_name: m.value_name,
                    max_value_data: m.value_data,
                    volatile: key.is_volatile(),
                    link: key.is_link(),
                    user_flags: key.user_flags(),
                    control_flags: key.control_flags(),
                    ..Default::default()
                })
            })?;
            let mut v = v.ok_or(NtStatus::KEY_DELETED)?;
            v.subkeys += mounts.len() as u32;
            for n in &mounts {
                v.max_name = v.max_name.max(n.len() as u32);
            }
            v
        }
        Node::Device(i) => {
            let d = r.devices.get(i as usize).ok_or(NtStatus::KEY_DELETED)?;
            info::KeyView {
                values: d.values.len() as u32,
                max_value_name: d.values.iter().map(|(n, ..)| 2 * n.encode_utf16().count() as u32).max().unwrap_or(0),
                max_value_data: d.values.iter().map(|(_, _, v)| v.len() as u32).max().unwrap_or(0),
                volatile: true,
                ..Default::default()
            }
        }
        _ => {
            let children = virtual_children(r, k.node)?;
            info::KeyView {
                subkeys: children.len() as u32,
                max_name: children.iter().map(|c| c.len() as u32).max().unwrap_or(0),
                ..Default::default()
            }
        }
    };
    v.name = name;
    v.full_name = full;
    v.tags = tags;
    Ok(v)
}

/// The mounted hives' names below a node (D308), sorted.
fn mounts_below(r: &Registry, node: Node) -> Vec<Vec<u16>> {
    use super::MountParent as P;
    let parent = match node {
        Node::Key(HiveRef::Store(HiveKind::Machine), ROOT) => P::Machine,
        Node::Users => P::User,
        Node::Apps => P::Apps,
        _ => return Vec::new(),
    };
    let mut out: Vec<Vec<u16>> =
        r.mounts.iter().flatten().filter(|m| m.parent == parent).map(|m| m.name.clone()).collect();
    out.sort_by_key(|n| registry::tree::fold(n));
    out
}

/// A virtual node's children, in enumeration order.
fn virtual_children(r: &mut Registry, node: Node) -> Result<Vec<Vec<u16>>, NtStatus> {
    let u = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
    Ok(match node {
        Node::Registry => vec![u("A"), u("MACHINE"), u("USER")],
        Node::Users => {
            let sid = r.sid()?;
            let mut v = vec![u(&sid), u(&format!("{sid}_Classes"))];
            v.extend(mounts_below(r, node));
            v
        }
        Node::Apps => mounts_below(r, node),
        Node::Key(..) | Node::Device(_) => Vec::new(),
    })
}

/// A key query's reply: the bytes that fit, the result length, the status.
fn info_reply(i: &info::Info, buffer: GuestPtr<u8>, length: u32, result_length: GuestPtr<u32>) -> NtReply {
    let (status, data) = i.fit(length);
    let mut outputs = Vec::new();
    if !data.is_empty() {
        outputs.push(Output::new(buffer.addr(), data.to_vec()));
    }
    outputs.push(Output::u32(result_length, i.data.len() as u32));
    NtReply::Out { status, outputs }
}

fn root_of(b: &NtLayer, oa: &ObjectAttributes) -> Result<Option<Arc<KeyObject>>, NtStatus> {
    if oa.attributes & !OBJ_VALID != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if oa.root == Handle::NULL {
        return Ok(None);
    }
    key_of(b, oa.root, 0).map(|(k, _)| Some(k))
}

/// The view and options of an open's access mask (D305).
fn view_of(access: u32) -> Result<bool, NtStatus> {
    if access & acc::WOW64_RES == acc::WOW64_RES {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    Ok(access & acc::WOW64_32KEY != 0)
}

/// Insert a handle to a new key object.
fn insert(b: &mut NtLayer, k: Arc<KeyObject>, granted: u32, attributes: u32) -> Result<Handle, NtStatus> {
    let mut e = crate::waits::new_entry(Object::Key(k), granted, 0);
    e.inherit = attributes & OBJ_INHERIT != 0;
    b.handles.insert_entry(e)
}

#[allow(clippy::too_many_arguments)]
fn create(
    b: &mut NtLayer,
    handle_out: GuestPtr<Handle>,
    access: u32,
    object: ObjectAttributes,
    class: Option<Vec<u16>>,
    options: u32,
    disp_out: Option<GuestPtr<u32>>,
    transaction: Option<Handle>,
) -> Result<NtReply, NtStatus> {
    // No transaction can exist (D307).
    match transaction {
        Some(Handle::NULL) => return Err(NtStatus::INVALID_TRANSACTION),
        Some(_) => return Err(NtStatus::INVALID_HANDLE),
        None => {}
    }
    if options & !opt::CREATE_VALID != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let view32 = view_of(access)?;
    let view64 = access & acc::WOW64_64KEY != 0;
    let granted = nt_types::registry::grant(access)?;
    let root = root_of(b, &object)?;
    let name = object.name.unwrap_or_default();
    let open_link = options & opt::OPEN_LINK != 0;
    let found = match b.registry.device_at(root.as_deref(), &name) {
        // A device key exists already (D825).
        Some(i) => Found::Node { node: Node::Device(i), logical: None },
        None => b.registry.resolve(root.as_deref(), &name, open_link, view32, view64)?,
    };
    let (node, logical, disp) = match found {
        Found::Node { node, logical } => {
            if let Node::Key(h, id) = node {
                alive(&mut b.registry, h, id)?;
            }
            (node, logical, disposition::OPENED_EXISTING_KEY)
        }
        Found::Missing { parent, name, logical } => {
            let Node::Key(h, pid) = parent else { return Err(NtStatus::ACCESS_DENIED) };
            // The full path is at most 512 components (D305).
            let depth = b.registry.read(h, |t| t.key(pid).map(|k| k.depth()))?.ok_or(NtStatus::KEY_DELETED)?;
            if b.registry.hive_depth(h) + depth + 1 > 512 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let mut f = 0;
            if options & opt::VOLATILE != 0 {
                f |= registry::flags::VOLATILE;
            }
            if options & opt::CREATE_LINK != 0 {
                f |= registry::flags::LINK;
            }
            let (id, created) = b.registry.write(h, |t| t.create_key(pid, &name, class.as_deref(), f))?;
            let d = if created { disposition::CREATED_NEW_KEY } else { disposition::OPENED_EXISTING_KEY };
            if created {
                b.registry.check();
            }
            (Node::Key(h, id), logical, d)
        }
    };
    let k = KeyObject::new(node, view32 || (!view64 && root.as_ref().is_some_and(|r| r.view32)), logical);
    let handle = insert(b, k, granted, object.attributes)?;
    let extra = disp_out.map(|p| vec![Output::u32(p, disp)]).unwrap_or_default();
    Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra })
}

fn open(
    b: &mut NtLayer,
    handle_out: GuestPtr<Handle>,
    access: u32,
    object: ObjectAttributes,
    options: u32,
) -> Result<NtReply, NtStatus> {
    if options & !opt::OPEN_VALID != 0 {
        return Err(NtStatus::INVALID_PARAMETER_4);
    }
    let view32 = view_of(access)?;
    let view64 = access & acc::WOW64_64KEY != 0;
    let granted = nt_types::registry::grant(access)?;
    let root = root_of(b, &object)?;
    let name = object.name.unwrap_or_default();
    let (node, logical) = match b.registry.device_at(root.as_deref(), &name) {
        Some(i) => (Node::Device(i), None),
        None => {
            let found = b.registry.resolve(root.as_deref(), &name, options & opt::OPEN_LINK != 0, view32, view64)?;
            let Found::Node { node, logical } = found else { return Err(NtStatus::OBJECT_NAME_NOT_FOUND) };
            (node, logical)
        }
    };
    if let Node::Key(h, id) = node {
        alive(&mut b.registry, h, id)?;
    }
    let k = KeyObject::new(node, view32 || (!view64 && root.as_ref().is_some_and(|r| r.view32)), logical);
    let handle = insert(b, k, granted, object.attributes)?;
    Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra: Vec::new() })
}

/// The `index`th subkey of a key: its view for `KeyBasic`/`Node`/`Full`.
fn subkey_view(r: &mut Registry, k: &KeyObject, index: u32) -> Result<info::KeyView, NtStatus> {
    match k.node {
        Node::Key(h, id) => {
            let n = r.read(h, |t| t.key(id).map(|key| key.subkey_count()))?.ok_or(NtStatus::KEY_DELETED)?;
            let i = index as usize;
            if i < n {
                let child =
                    r.read(h, |t| t.key(id).and_then(|key| key.subkey_at(i)))?.ok_or(NtStatus::NO_MORE_ENTRIES)?;
                let ck = KeyObject::new(Node::Key(h, child), false, None);
                return view(r, &ck);
            }
            let mounts = mounts_below(r, k.node);
            let name = mounts.get(i - n).ok_or(NtStatus::NO_MORE_ENTRIES)?.clone();
            let node = r.resolve(Some(k), &name, false, false, false)?;
            let Found::Node { node, .. } = node else { return Err(NtStatus::NO_MORE_ENTRIES) };
            view(r, &KeyObject::new(node, false, None))
        }
        _ => {
            let children = virtual_children(r, k.node)?;
            let name = children.get(index as usize).ok_or(NtStatus::NO_MORE_ENTRIES)?.clone();
            let Found::Node { node, .. } = r.resolve(Some(k), &name, false, false, false)? else {
                return Err(NtStatus::NO_MORE_ENTRIES);
            };
            view(r, &KeyObject::new(node, false, None))
        }
    }
}

/// A value's (name, type, data), by name or by index.
fn value_of(r: &mut Registry, k: &KeyObject, by: Result<&[u16], u32>) -> Result<(Vec<u16>, u32, Vec<u8>), NtStatus> {
    if let Node::Device(i) = k.node {
        let d = r.devices.get(i as usize).ok_or(NtStatus::KEY_DELETED)?;
        let found = match by {
            Ok(name) => {
                d.values.iter().find(|(n, ..)| registry::tree::eq_fold(&n.encode_utf16().collect::<Vec<u16>>(), name))
            }
            Err(i) => d.values.get(i as usize),
        };
        return found.map(|(n, t, v)| (n.encode_utf16().collect(), *t, v.clone())).ok_or(match by {
            Ok(_) => NtStatus::OBJECT_NAME_NOT_FOUND,
            Err(_) => NtStatus::NO_MORE_ENTRIES,
        });
    }
    let Node::Key(h, id) = k.node else {
        return Err(match by {
            Ok(_) => NtStatus::OBJECT_NAME_NOT_FOUND,
            Err(_) => NtStatus::NO_MORE_ENTRIES,
        });
    };
    let found = r.read(h, |t| {
        let key = t.key(id)?;
        let v = match by {
            Ok(name) => key.value(name),
            Err(i) => key.values().get(i as usize),
        };
        Some(v.map(|v| (v.name.clone(), v.ty, v.data.clone())))
    })?;
    match found {
        None => Err(NtStatus::KEY_DELETED),
        Some(None) => Err(match by {
            Ok(_) => NtStatus::OBJECT_NAME_NOT_FOUND,
            Err(_) => NtStatus::NO_MORE_ENTRIES,
        }),
        Some(Some(v)) => Ok(v),
    }
}

/// `NtSetValueKey`'s checks of a link key (D305): only `SymbolicLinkValue`
/// of type `REG_LINK`.
fn link_value_ok(r: &mut Registry, h: HiveRef, id: KeyId, name: &[u16], ty: u32) -> Result<(), NtStatus> {
    let link = r.read(h, |t| t.key(id).map(|k| k.is_link()))?.ok_or(NtStatus::KEY_DELETED)?;
    if !link {
        return Ok(());
    }
    let target: Vec<u16> = "SymbolicLinkValue".encode_utf16().collect();
    if !registry::tree::eq_fold(name, &target) || ty != nt_types::registry::value_type::LINK {
        return Err(NtStatus::ACCESS_DENIED);
    }
    Ok(())
}

pub(crate) fn security_of(r: &mut Registry, k: &KeyObject) -> Result<Vec<u8>, NtStatus> {
    let Node::Key(h, id) = k.node else {
        return Ok(security::root(security::Kind::Machine, &r.sid()?));
    };
    // The key's own descriptor, else inherited down from the nearest
    // ancestor that has one, else from the hive root's (D307).
    let chain = r.read(h, |t| {
        let mut out = Vec::new();
        let mut cur = id;
        loop {
            let key = t.key(cur)?;
            out.push(key.security().map(<[u8]>::to_vec));
            if key.parent() == 0 {
                break;
            }
            cur = key.parent();
        }
        Some(out)
    })?;
    let chain = chain.ok_or(NtStatus::KEY_DELETED)?;
    let kind = match h {
        HiveRef::Store(HiveKind::Machine) => security::Kind::Machine,
        _ => security::Kind::User,
    };
    let mut depth = chain.len();
    let mut sd = security::root(kind, &r.sid()?);
    for (i, s) in chain.iter().enumerate() {
        if let Some(s) = s {
            sd = s.clone();
            depth = i;
            break;
        }
    }
    // The root's own descriptor is the root's; each level below inherits.
    let levels = if depth == chain.len() { chain.len() - 1 } else { depth };
    for _ in 0..levels {
        sd = security::inherit(&sd);
    }
    Ok(sd)
}

/// One of the registry calls.
pub(crate) fn dispatch(b: &mut NtLayer, ctx: &CallCtx, r: KeyRequest) -> Result<NtReply, NtStatus> {
    use KeyRequest as K;
    match r {
        K::Create { handle_out, access, object, class, options, disposition, transaction, .. } => {
            create(b, handle_out, access, object, class, options, disposition, transaction)
        }
        K::Open { handle_out, access, object, options } => open(b, handle_out, access, object, options),
        K::Query { key, class, buffer, length, result_length } => {
            // Name and flags-like classes need no access (r3).
            let needed = match class {
                nt_types::registry::key_class::NAME
                | nt_types::registry::key_class::FLAGS
                | nt_types::registry::key_class::HANDLE_TAGS
                | nt_types::registry::key_class::VIRTUALIZATION
                | nt_types::registry::key_class::TRUST => 0,
                _ => acc::QUERY_VALUE,
            };
            let (k, _) = key_of(b, key, needed)?;
            if class == nt_types::registry::key_class::HANDLE_TAGS {
                // kernelbase asks before most calls: the handle's tags, and
                // the view's one failure (the key deleted), without the view.
                if let Node::Key(h, id) = k.node {
                    alive(&mut b.registry, h, id)?;
                }
                let v = info::KeyView { tags: k.tags(), ..Default::default() };
                return Ok(info_reply(&info::key(&v, class)?, buffer, length, result_length));
            }
            let v = view(&mut b.registry, &k)?;
            let i = info::key(&v, class)?;
            Ok(info_reply(&i, buffer, length, result_length))
        }
        K::Enumerate { key, index, class, buffer, length, result_length } => {
            if class > nt_types::registry::key_class::FULL {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let (k, _) = key_of(b, key, acc::ENUMERATE_SUB_KEYS)?;
            if let Node::Key(h, id) = k.node {
                alive(&mut b.registry, h, id)?;
            }
            let v = subkey_view(&mut b.registry, &k, index)?;
            let i = info::key(&v, class)?;
            Ok(info_reply(&i, buffer, length, result_length))
        }
        K::QueryValue { key, name, class, buffer, length, result_length } => {
            let (k, _) = key_of(b, key, acc::QUERY_VALUE)?;
            let (n, ty, data) = value_of(&mut b.registry, &k, Ok(&name))?;
            let i = info::value(&n, ty, &data, class)?;
            Ok(info_reply(&i, buffer, length, result_length))
        }
        K::EnumerateValue { key, index, class, buffer, length, result_length } => {
            let (k, _) = key_of(b, key, acc::QUERY_VALUE)?;
            let (n, ty, data) = value_of(&mut b.registry, &k, Err(index))?;
            let i = info::value(&n, ty, &data, class)?;
            Ok(info_reply(&i, buffer, length, result_length))
        }
        K::SetValue { key, name, ty, data } => {
            if name.len() > registry::limits::VALUE_NAME {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let (k, _) = key_of(b, key, acc::SET_VALUE)?;
            let (h, id) = hive_key(&k)?;
            link_value_ok(&mut b.registry, h, id, &name, ty)?;
            b.registry.write(h, |t| t.set_value(id, &name, ty, &data))?;
            b.registry.check();
            Ok(NtReply::Status(NtStatus::SUCCESS))
        }
        K::Delete { key } => {
            let (k, _) = key_of(b, key, acc::DELETE)?;
            let (h, id) = hive_key(&k)?;
            if id == ROOT {
                return Err(NtStatus::ACCESS_DENIED);
            }
            // A second delete of a deleted key succeeds (D305).
            if !b.registry.read(h, |t| t.key(id).is_some())? {
                return Ok(NtReply::Status(NtStatus::SUCCESS));
            }
            b.registry.write(h, |t| t.delete_key(id))?;
            b.registry.check();
            Ok(NtReply::Status(NtStatus::SUCCESS))
        }
        K::DeleteValue { key, name } => {
            let (k, _) = key_of(b, key, acc::SET_VALUE)?;
            let (h, id) = hive_key(&k)?;
            b.registry.write(h, |t| t.delete_value(id, &name))?;
            b.registry.check();
            Ok(NtReply::Status(NtStatus::SUCCESS))
        }
        K::Flush { key } => {
            let (k, _) = key_of(b, key, 0)?;
            if let Node::Key(h, id) = k.node {
                alive(&mut b.registry, h, id)?;
                b.registry.flush(h)?;
            }
            Ok(NtReply::Status(NtStatus::SUCCESS))
        }
        K::Rename { key, name } => {
            let (k, _) = key_of(b, key, acc::SET_VALUE)?;
            let (h, id) = hive_key(&k)?;
            alive(&mut b.registry, h, id)?;
            if name.is_empty() || name.contains(&(b'\\' as u16)) || name.len() > registry::limits::KEY_NAME {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            if id == ROOT {
                return Err(NtStatus::ACCESS_DENIED);
            }
            match b.registry.write(h, |t| t.rename_key(id, &name)) {
                // A collision, even with another spelling of its own name (r3).
                Err(NtStatus::OBJECT_NAME_COLLISION) => return Err(NtStatus::CANNOT_DELETE),
                r => r?,
            }
            b.registry.check();
            Ok(NtReply::Status(NtStatus::SUCCESS))
        }
        K::SetInformation { key, class, length, data } => {
            let want = match class {
                set_class::WRITE_TIME => 8,
                set_class::WOW64_FLAGS
                | set_class::CONTROL_FLAGS
                | set_class::SET_VIRTUALIZATION
                | set_class::SET_DEBUG
                | set_class::SET_HANDLE_TAGS => 4,
                _ => return Err(NtStatus::INVALID_INFO_CLASS),
            };
            if length != want {
                return Err(NtStatus::INFO_LENGTH_MISMATCH);
            }
            let (k, _) = key_of(b, key, acc::SET_VALUE)?;
            // Each class is one value at 0: KEY_WRITE_TIME_INFORMATION's
            // LARGE_INTEGER, or a ULONG (`want` bytes, checked above).
            let v32 = u32::read_from(&data).expect("4");
            match class {
                set_class::SET_HANDLE_TAGS => {
                    k.tags.store(v32, std::sync::atomic::Ordering::Relaxed);
                }
                set_class::SET_VIRTUALIZATION | set_class::SET_DEBUG => {}
                _ => {
                    let (h, id) = hive_key(&k)?;
                    b.registry.write(h, |t| match class {
                        set_class::WRITE_TIME => t.set_last_write(id, u64::read_from(&data).expect("8")),
                        set_class::WOW64_FLAGS => t.set_user_flags(id, v32),
                        _ => t.set_control_flags(id, v32),
                    })?;
                }
            }
            Ok(NtReply::Status(NtStatus::SUCCESS))
        }
        K::QueryMultipleValues { key, entries, buffer, length_ptr, length, required } => {
            let (k, _) = key_of(b, key, acc::QUERY_VALUE)?;
            let mut packed = Vec::new();
            let mut outputs = Vec::new();
            for (name, at) in &entries {
                let (_, ty, data) = value_of(&mut b.registry, &k, Ok(name))?;
                let off = packed.len() as u32;
                packed.extend(&data);
                // The entry's DataLength, DataOffset and Type: its 12 bytes
                // from 8, not the caller's name or the hole after Type.
                let e =
                    KeyValueEntry { data_length: data.len() as u32, data_offset: off, type_: ty, ..Default::default() };
                let (from, to) = (offset_of!(KeyValueEntry, data_length), offset_of!(KeyValueEntry, _pad0));
                let p = field!(GuestPtr::<KeyValueEntry>::new(*at), KeyValueEntry.data_length);
                outputs.push(Output::new(p.addr(), guest_mem::to_bytes(&e)[from..to].to_vec()));
            }
            let total = packed.len() as u32;
            if let Some(req) = required {
                outputs.push(Output::u32(req, total));
            }
            if total > length {
                return Ok(NtReply::Out {
                    status: NtStatus::BUFFER_OVERFLOW,
                    outputs: required.map(|r| vec![Output::u32(r, total)]).unwrap_or_default(),
                });
            }
            outputs.push(Output::u32(length_ptr, total));
            if !packed.is_empty() {
                outputs.insert(0, Output::new(buffer.addr(), packed));
            }
            Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
        }
        K::Notify { key, notify, io_status, filter, watch_tree, count, subordinate, .. } => {
            arm(b, ctx, key, notify, io_status, filter, watch_tree, count, subordinate)
        }
        K::QuerySecurity { key, info, buffer, length, needed } => {
            // A file's or a directory's (NtQuerySecurityObject, D844).
            if crate::filesec::is_file(b, key) {
                return crate::filesec::query(b, key, info, buffer, length, needed);
            }
            if info & security::SACL != 0 {
                return Err(NtStatus::ACCESS_DENIED);
            }
            let (k, _) = key_of(b, key, acc::READ_CONTROL)?;
            let sd = security::select(&security_of(&mut b.registry, &k)?, info);
            let mut outputs = vec![Output::u32(needed, sd.len() as u32)];
            if (length as usize) < sd.len() {
                return Ok(NtReply::Out { status: NtStatus::BUFFER_TOO_SMALL, outputs });
            }
            outputs.insert(0, Output::new(buffer.addr(), sd));
            Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
        }
        K::SetSecurity { key, info, descriptor } => {
            if crate::filesec::is_file(b, key) {
                return crate::filesec::set(b, key, info, &descriptor);
            }
            if info & security::SACL != 0 {
                return Err(NtStatus::ACCESS_DENIED);
            }
            let mut needed = 0;
            if info & security::DACL != 0 {
                needed |= acc::WRITE_DAC;
            }
            if info & (security::OWNER | security::GROUP) != 0 {
                needed |= acc::WRITE_OWNER;
            }
            let (k, _) = key_of(b, key, needed)?;
            if info == 0 {
                return Ok(NtReply::Status(NtStatus::SUCCESS));
            }
            let (h, id) = hive_key(&k)?;
            let current = security_of(&mut b.registry, &k)?;
            let new = security::merge(&current, info, &descriptor).ok_or(NtStatus::INVALID_PARAMETER)?;
            let new = security::dacl_control(new, info, &descriptor);
            b.registry.write(h, |t| t.set_security(id, Some(&new)))?;
            b.registry.check();
            Ok(NtReply::Status(NtStatus::SUCCESS))
        }
        K::Load { .. }
        | K::Unload { .. }
        | K::Save { .. }
        | K::Restore { .. }
        | K::Replace { .. }
        | K::Compact { .. }
        | K::Compress { .. }
        | K::QueryOpenSubKeys { .. } => super::hivefile::dispatch(b, ctx, r),
    }
}

/// `NtNotifyChangeKey` and `NtNotifyChangeMultipleKeys` (D306).
#[allow(clippy::too_many_arguments)]
fn arm(
    b: &mut NtLayer,
    ctx: &CallCtx,
    key: Handle,
    notify: nt_abi::IoNotify,
    io_status: GuestPtr<nt_abi::IoStatusBlock>,
    filter: u32,
    watch_tree: bool,
    count: u32,
    subordinate: Option<ObjectAttributes>,
) -> Result<NtReply, NtStatus> {
    if filter & !nt_types::registry::notify::VALID != 0 || count > 1 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let (k, granted) = key_of(b, key, acc::NOTIFY)?;
    if let Node::Key(h, id) = k.node {
        alive(&mut b.registry, h, id)?;
    }
    let sub = match subordinate {
        Some(oa) => {
            let root = root_of(b, &oa)?;
            let Found::Node { node, .. } =
                b.registry.resolve(root.as_deref(), &oa.name.unwrap_or_default(), false, false, false)?
            else {
                return Err(NtStatus::OBJECT_NAME_NOT_FOUND);
            };
            // The subordinate must be in another hive than the master (r4).
            let hive = |n: Node| match n {
                Node::Key(h, _) => Some(h),
                _ => None,
            };
            if hive(node) == hive(k.node) {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            Some(node)
        }
        None => None,
    };
    let event = crate::files::event_of(b, notify)?;
    let apc = (notify.apc_routine != 0)
        .then_some(pending::ApcDescriptor { routine: notify.apc_routine, context: notify.apc_context });
    // The store must be open for its changes to be followed.
    if matches!(k.node, Node::Key(HiveRef::Store(_), _)) {
        b.registry.store()?;
        b.registry.check();
    }
    let queued = {
        let mut blk = k.notify.lock().unwrap_or_else(|e| e.into_inner());
        if blk.armed.is_some() {
            // One request at a time per block.
            return Err(NtStatus::INVALID_PARAMETER);
        }
        blk.filter = filter;
        blk.tree = watch_tree;
        blk.subordinate = sub;
        blk.active = true;
        std::mem::take(&mut blk.queued)
    };
    let id = b.pending.prepare(pending::Prepare {
        initiator: *ctx,
        file: Object::Key(k.clone()),
        access: Access(granted),
        mode: pending::Mode::Asynchronous,
        operation: pending::Operation::KeyNotify,
        io_status: io_status.addr(),
        buffer: 0,
        event,
        apc,
        port: None,
        cancellable: true,
    })?;
    let _ = b.submit_request(id);
    b.registry.watch(&k);
    if queued {
        // A change already queued completes the request at once (r4).
        b.registry.ready.push((id, NtStatus::NOTIFY_ENUM_DIR));
        return Ok(NtReply::Status(NtStatus::SUCCESS));
    }
    b.pending.pend(id).map_err(|_| NtStatus::INVALID_PARAMETER)?;
    k.notify.lock().unwrap_or_else(|e| e.into_inner()).armed = Some(id);
    Ok(NtReply::Out { status: NtStatus::PENDING, outputs: vec![Output::io_status(io_status, NtStatus::PENDING, 0)] })
}

/// Write a loaded hive back to its file (D308).
pub(crate) fn write_back(r: &mut Registry, i: u32) -> Result<(), NtStatus> {
    super::hivefile::write_back(r, i)
}
