//! A hive's keys and values in memory, and the operations a journal record
//! carries (D304). Every operation is checked before it changes anything.

use std::collections::{BTreeMap, HashMap};

use crate::{Error, limits};

/// A key's id: stable, never reused within its hive (D304).
pub type KeyId = u64;

/// The hive's root key.
pub const ROOT: KeyId = 1;

/// Key flags kept by the storage.
pub mod flags {
    /// `REG_OPTION_VOLATILE`: lives until the host reboots (D304).
    pub const VOLATILE: u32 = 1;
    /// `REG_OPTION_CREATE_LINK`: a symbolic link key; its target is its
    /// `SymbolicLinkValue` value, which the storage does not interpret.
    pub const LINK: u32 = 2;
    /// Every flag the format knows.
    pub const ALL: u32 = VOLATILE | LINK;
}

/// A boot id: 16 bytes of `/proc/sys/kernel/random/boot_id`.
pub type BootId = [u8; 16];

/// A value: name (empty for the default value), type and raw data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Value {
    pub name: Vec<u16>,
    pub ty: u32,
    pub data: Vec<u8>,
}

/// A key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    id: KeyId,
    parent: KeyId,
    name: Vec<u16>,
    class: Option<Vec<u16>>,
    flags: u32,
    /// The boot a volatile key belongs to; zero for a persistent key.
    boot: BootId,
    last_write: u64,
    user_flags: u32,
    security: Option<Vec<u8>>,
    /// Subkeys by upcased name.
    subkeys: BTreeMap<Vec<u16>, KeyId>,
    /// Values in creation order.
    values: Vec<Value>,
    /// Keys between this one and the root (the root is 0).
    depth: u32,
}

impl Key {
    pub fn id(&self) -> KeyId {
        self.id
    }
    /// The parent's id; 0 for the root.
    pub fn parent(&self) -> KeyId {
        self.parent
    }
    /// The name as it was spelled when created or renamed (empty for the root).
    pub fn name(&self) -> &[u16] {
        &self.name
    }
    pub fn class(&self) -> Option<&[u16]> {
        self.class.as_deref()
    }
    pub fn flags(&self) -> u32 {
        self.flags
    }
    pub fn is_volatile(&self) -> bool {
        self.flags & flags::VOLATILE != 0
    }
    pub fn is_link(&self) -> bool {
        self.flags & flags::LINK != 0
    }
    /// The boot a volatile key belongs to (zero for a persistent key).
    pub fn boot(&self) -> BootId {
        self.boot
    }
    /// FILETIME of its last change.
    pub fn last_write(&self) -> u64 {
        self.last_write
    }
    pub fn user_flags(&self) -> u32 {
        self.user_flags
    }
    pub fn security(&self) -> Option<&[u8]> {
        self.security.as_deref()
    }
    pub fn depth(&self) -> u32 {
        self.depth
    }
    pub fn subkey_count(&self) -> usize {
        self.subkeys.len()
    }
    /// Subkey ids, ordered by upcased name.
    pub fn subkeys(&self) -> impl Iterator<Item = KeyId> + '_ {
        self.subkeys.values().copied()
    }
    /// The `index`th subkey in that order.
    pub fn subkey_at(&self, index: usize) -> Option<KeyId> {
        self.subkeys.values().nth(index).copied()
    }
    /// The subkey named `name`, compared case-insensitively.
    pub fn child(&self, name: &[u16]) -> Option<KeyId> {
        self.subkeys.get(&fold(name)).copied()
    }
    /// Values in creation order.
    pub fn values(&self) -> &[Value] {
        &self.values
    }
    /// The value named `name`, compared case-insensitively.
    pub fn value(&self, name: &[u16]) -> Option<&Value> {
        self.values.iter().find(|v| eq_fold(&v.name, name))
    }
}

/// `name` upcased unit by unit through `RtlUpcaseUnicodeChar`'s table.
pub fn fold(name: &[u16]) -> Vec<u16> {
    name.iter().map(|&c| rtl::case::upcase(c)).collect()
}

/// Case-insensitive equality of two names.
pub fn eq_fold(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| x == y || rtl::case::upcase(x) == rtl::case::upcase(y))
}

/// One change of a journal record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    CreateKey { id: KeyId, parent: KeyId, name: Vec<u16>, class: Option<Vec<u16>>, flags: u32 },
    DeleteKey { id: KeyId },
    RenameKey { id: KeyId, name: Vec<u16> },
    SetValue { key: KeyId, name: Vec<u16>, ty: u32, data: Vec<u8> },
    DeleteValue { key: KeyId, name: Vec<u16> },
    SetLastWrite { key: KeyId, time: u64 },
    SetUserFlags { key: KeyId, flags: u32 },
    SetSecurity { key: KeyId, security: Option<Vec<u8>> },
    SeedLevel { level: u32 },
}

/// What a change did, for change notification (Task 19).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    /// A subkey was added, removed or renamed (`REG_NOTIFY_CHANGE_NAME`).
    Name,
    /// User flags (`REG_NOTIFY_CHANGE_ATTRIBUTES`).
    Attributes,
    /// A value was set or deleted, or the last write time set
    /// (`REG_NOTIFY_CHANGE_LAST_SET`).
    LastSet,
    /// The security descriptor (`REG_NOTIFY_CHANGE_SECURITY`).
    Security,
    /// The key itself was deleted (its parent gets a `Name` change).
    Deleted,
}

/// A change to one key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    pub key: KeyId,
    pub kind: ChangeKind,
}

/// A hive's tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tree {
    keys: HashMap<KeyId, Key>,
    next_id: KeyId,
    seed_level: u32,
}

impl Tree {
    /// A tree with only its root.
    pub fn new(time: u64) -> Tree {
        let root = Key {
            id: ROOT,
            parent: 0,
            name: Vec::new(),
            class: None,
            flags: 0,
            boot: [0; 16],
            last_write: time,
            user_flags: 0,
            security: None,
            subkeys: BTreeMap::new(),
            values: Vec::new(),
            depth: 0,
        };
        Tree { keys: HashMap::from([(ROOT, root)]), next_id: ROOT + 1, seed_level: 0 }
    }

    pub fn root(&self) -> &Key {
        &self.keys[&ROOT]
    }

    /// The key `id`; `None` once it is deleted (or if it never was).
    pub fn key(&self, id: KeyId) -> Option<&Key> {
        self.keys.get(&id)
    }

    pub fn key_count(&self) -> usize {
        self.keys.len()
    }

    /// The id the next created key gets.
    pub fn next_id(&self) -> KeyId {
        self.next_id
    }

    pub fn seed_level(&self) -> u32 {
        self.seed_level
    }

    /// The key at `path` below `from` (each component one name).
    pub fn lookup(&self, from: KeyId, path: &[&[u16]]) -> Option<KeyId> {
        let mut id = from;
        for c in path {
            id = self.key(id)?.child(c)?;
        }
        Some(id)
    }

    /// Is `a` `b` or one of its ancestors?
    pub fn is_ancestor_or_self(&self, a: KeyId, b: KeyId) -> bool {
        let mut k = b;
        loop {
            if k == a {
                return true;
            }
            match self.keys.get(&k) {
                Some(key) if key.parent != 0 => k = key.parent,
                _ => return false,
            }
        }
    }

    fn get(&self, id: KeyId) -> Result<&Key, Error> {
        self.keys.get(&id).ok_or(Error::KeyDeleted)
    }

    /// Check `op` against this tree without changing it.
    pub fn check(&self, op: &Op) -> Result<(), Error> {
        match op {
            Op::CreateKey { id, parent, name, class, flags } => {
                let p = self.get(*parent)?;
                key_name(name)?;
                if let Some(c) = class
                    && c.len() > limits::CLASS_NAME
                {
                    return Err(Error::NameInvalid);
                }
                if flags & !flags::ALL != 0 {
                    return Err(Error::NameInvalid);
                }
                if *id < self.next_id || self.keys.contains_key(id) {
                    return Err(Error::Corrupt(format!("key id {id} reused")));
                }
                if p.subkeys.contains_key(&fold(name)) {
                    return Err(Error::Exists);
                }
                if p.depth + 1 > limits::DEPTH {
                    return Err(Error::TooDeep);
                }
                if p.is_volatile() && flags & flags::VOLATILE == 0 {
                    return Err(Error::ChildMustBeVolatile);
                }
                Ok(())
            }
            Op::DeleteKey { id } => {
                let k = self.get(*id)?;
                if *id == ROOT {
                    Err(Error::CannotDelete)
                } else if !k.subkeys.is_empty() {
                    Err(Error::HasSubkeys)
                } else {
                    Ok(())
                }
            }
            Op::RenameKey { id, name } => {
                let k = self.get(*id)?;
                key_name(name)?;
                if *id == ROOT {
                    return Err(Error::CannotDelete);
                }
                let p = self.get(k.parent)?;
                match p.subkeys.get(&fold(name)) {
                    Some(other) if other != id => Err(Error::Exists),
                    _ => Ok(()),
                }
            }
            Op::SetValue { key, name, data, .. } => {
                self.get(*key)?;
                if name.len() > limits::VALUE_NAME {
                    return Err(Error::NameInvalid);
                }
                if data.len() > limits::VALUE_DATA {
                    return Err(Error::TooLarge);
                }
                Ok(())
            }
            Op::DeleteValue { key, name } => {
                if self.get(*key)?.value(name).is_none() {
                    Err(Error::NotFound)
                } else {
                    Ok(())
                }
            }
            Op::SetLastWrite { key, .. } | Op::SetUserFlags { key, .. } => self.get(*key).map(|_| ()),
            Op::SetSecurity { key, security } => {
                self.get(*key)?;
                if security.as_ref().is_some_and(|s| s.len() > limits::SECURITY) {
                    return Err(Error::TooLarge);
                }
                Ok(())
            }
            Op::SeedLevel { .. } => Ok(()),
        }
    }

    /// Apply `op`, committed at `time` in boot `boot`, after [`check`](Self::check).
    pub fn apply(&mut self, op: &Op, time: u64, boot: &BootId, changes: &mut Vec<Change>) -> Result<(), Error> {
        self.check(op)?;
        match op {
            Op::CreateKey { id, parent, name, class, flags } => {
                let p = self.keys.get_mut(parent).expect("checked");
                p.subkeys.insert(fold(name), *id);
                p.last_write = time;
                let depth = p.depth + 1;
                let key = Key {
                    id: *id,
                    parent: *parent,
                    name: name.clone(),
                    class: class.clone(),
                    flags: *flags,
                    boot: if flags & flags::VOLATILE != 0 { *boot } else { [0; 16] },
                    last_write: time,
                    user_flags: 0,
                    security: None,
                    subkeys: BTreeMap::new(),
                    values: Vec::new(),
                    depth,
                };
                self.keys.insert(*id, key);
                self.next_id = id + 1;
                changes.push(Change { key: *parent, kind: ChangeKind::Name });
            }
            Op::DeleteKey { id } => {
                let k = self.keys.remove(id).expect("checked");
                let p = self.keys.get_mut(&k.parent).expect("a key's parent exists");
                p.subkeys.remove(&fold(&k.name));
                p.last_write = time;
                changes.push(Change { key: *id, kind: ChangeKind::Deleted });
                changes.push(Change { key: k.parent, kind: ChangeKind::Name });
            }
            Op::RenameKey { id, name } => {
                let k = self.keys.get_mut(id).expect("checked");
                let old = fold(&k.name);
                k.name = name.clone();
                k.last_write = time;
                let parent = k.parent;
                let p = self.keys.get_mut(&parent).expect("a key's parent exists");
                p.subkeys.remove(&old);
                p.subkeys.insert(fold(name), *id);
                p.last_write = time;
                changes.push(Change { key: *id, kind: ChangeKind::Name });
                changes.push(Change { key: parent, kind: ChangeKind::Name });
            }
            Op::SetValue { key, name, ty, data } => {
                let k = self.keys.get_mut(key).expect("checked");
                match k.values.iter_mut().find(|v| eq_fold(&v.name, name)) {
                    Some(v) => {
                        v.ty = *ty;
                        v.data = data.clone();
                    }
                    None => k.values.push(Value { name: name.clone(), ty: *ty, data: data.clone() }),
                }
                k.last_write = time;
                changes.push(Change { key: *key, kind: ChangeKind::LastSet });
            }
            Op::DeleteValue { key, name } => {
                let k = self.keys.get_mut(key).expect("checked");
                k.values.retain(|v| !eq_fold(&v.name, name));
                k.last_write = time;
                changes.push(Change { key: *key, kind: ChangeKind::LastSet });
            }
            Op::SetLastWrite { key, time: t } => {
                self.keys.get_mut(key).expect("checked").last_write = *t;
                changes.push(Change { key: *key, kind: ChangeKind::LastSet });
            }
            Op::SetUserFlags { key, flags } => {
                self.keys.get_mut(key).expect("checked").user_flags = *flags;
                changes.push(Change { key: *key, kind: ChangeKind::Attributes });
            }
            Op::SetSecurity { key, security } => {
                self.keys.get_mut(key).expect("checked").security = security.clone();
                changes.push(Change { key: *key, kind: ChangeKind::Security });
            }
            Op::SeedLevel { level } => self.seed_level = *level,
        }
        Ok(())
    }

    /// Remove every volatile key that does not belong to `boot`, with its
    /// subtree (whose keys are volatile too). The parents' last write times
    /// do not change: nothing was written.
    pub fn prune_volatile(&mut self, boot: &BootId) -> Vec<Change> {
        let stale: Vec<KeyId> = self
            .keys
            .values()
            .filter(|k| k.is_volatile() && k.boot != *boot && !self.keys[&k.parent].is_volatile_of_other(boot))
            .map(|k| k.id)
            .collect();
        let mut changes = Vec::new();
        for top in stale {
            let parent = self.keys[&top].parent;
            let name = fold(&self.keys[&top].name);
            self.keys.get_mut(&parent).expect("a key's parent exists").subkeys.remove(&name);
            let mut stack = vec![top];
            while let Some(id) = stack.pop() {
                let k = self.keys.remove(&id).expect("in the tree");
                stack.extend(k.subkeys.values().copied());
                changes.push(Change { key: id, kind: ChangeKind::Deleted });
            }
            changes.push(Change { key: parent, kind: ChangeKind::Name });
        }
        changes
    }

    /// Keys in preorder (a parent before its subkeys, subkeys by upcased
    /// name): the order of a checkpoint.
    pub fn preorder(&self) -> Vec<&Key> {
        let mut out = Vec::with_capacity(self.keys.len());
        let mut stack = vec![ROOT];
        while let Some(id) = stack.pop() {
            let k = &self.keys[&id];
            out.push(k);
            stack.extend(k.subkeys.values().rev().copied());
        }
        out
    }

    /// Rebuild a tree from a checkpoint's keys in preorder (the root first).
    pub(crate) fn from_keys(keys: Vec<KeyParts>, next_id: KeyId, seed_level: u32) -> Result<Tree, Error> {
        let bad = |m: &str| Error::Corrupt(format!("checkpoint: {m}"));
        let mut it = keys.into_iter();
        let root = it.next().ok_or_else(|| bad("no root"))?;
        if root.id != ROOT || root.parent != 0 || !root.name.is_empty() || root.flags & flags::VOLATILE != 0 {
            return Err(bad("bad root"));
        }
        let mut tree = Tree { keys: HashMap::new(), next_id, seed_level };
        tree.keys.insert(ROOT, root.into_key(0));
        for parts in it {
            if parts.id <= ROOT || parts.id >= next_id || tree.keys.contains_key(&parts.id) {
                return Err(bad("bad key id"));
            }
            key_name(&parts.name).map_err(|_| bad("bad key name"))?;
            if parts.flags & !flags::ALL != 0 {
                return Err(bad("bad key flags"));
            }
            let p = tree.keys.get_mut(&parts.parent).ok_or_else(|| bad("a key before its parent"))?;
            if p.subkeys.insert(fold(&parts.name), parts.id).is_some() {
                return Err(bad("two keys of one name"));
            }
            let depth = p.depth + 1;
            let volatile_parent = p.is_volatile();
            if depth > limits::DEPTH || (volatile_parent && parts.flags & flags::VOLATILE == 0) {
                return Err(bad("bad depth or volatility"));
            }
            let mut names: Vec<Vec<u16>> = Vec::with_capacity(parts.values.len());
            for v in &parts.values {
                if names.iter().any(|n| eq_fold(n, &v.name)) || v.name.len() > limits::VALUE_NAME {
                    return Err(bad("bad value name"));
                }
                names.push(v.name.clone());
            }
            let id = parts.id;
            tree.keys.insert(id, parts.into_key(depth));
        }
        Ok(tree)
    }
}

impl Key {
    fn is_volatile_of_other(&self, boot: &BootId) -> bool {
        self.is_volatile() && self.boot != *boot
    }
}

/// A key as a checkpoint stores it.
#[derive(Debug)]
pub(crate) struct KeyParts {
    pub id: KeyId,
    pub parent: KeyId,
    pub name: Vec<u16>,
    pub class: Option<Vec<u16>>,
    pub flags: u32,
    pub boot: BootId,
    pub last_write: u64,
    pub user_flags: u32,
    pub security: Option<Vec<u8>>,
    pub values: Vec<Value>,
}

impl KeyParts {
    fn into_key(self, depth: u32) -> Key {
        Key {
            id: self.id,
            parent: self.parent,
            name: self.name,
            class: self.class,
            flags: self.flags,
            boot: if self.flags & flags::VOLATILE != 0 { self.boot } else { [0; 16] },
            last_write: self.last_write,
            user_flags: self.user_flags,
            security: self.security,
            subkeys: BTreeMap::new(),
            values: self.values,
            depth,
        }
    }
}

/// A key name component: 1 to 255 units, no `\`.
fn key_name(name: &[u16]) -> Result<(), Error> {
    if name.is_empty() || name.len() > limits::KEY_NAME || name.contains(&(b'\\' as u16)) {
        Err(Error::NameInvalid)
    } else {
        Ok(())
    }
}
