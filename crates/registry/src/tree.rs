//! A hive's keys and values in memory, and the operations a journal record
//! carries (D304, D305, D306). Every operation is checked before it changes
//! anything.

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

/// The high-water marks of a key (D305): they grow with what is added and
/// are never lowered by a delete. Names in UTF-16 units, data in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    pub subkey_name: u32,
    pub subkey_class: u32,
    pub value_name: u32,
    pub value_data: u32,
}

/// A subkey's place in its parent: persistent keys first, then volatile
/// ones, each by upcased name (D305).
type Slot = (bool, Vec<u16>);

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
    control_flags: u32,
    security: Option<Vec<u8>>,
    marks: Marks,
    subkeys: BTreeMap<Slot, KeyId>,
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
    pub fn control_flags(&self) -> u32 {
        self.control_flags
    }
    pub fn security(&self) -> Option<&[u8]> {
        self.security.as_deref()
    }
    /// Its high-water marks (D305).
    pub fn marks(&self) -> Marks {
        self.marks
    }
    pub fn depth(&self) -> u32 {
        self.depth
    }
    pub fn subkey_count(&self) -> usize {
        self.subkeys.len()
    }
    /// Subkey ids, persistent then volatile, each by upcased name (D305).
    pub fn subkeys(&self) -> impl DoubleEndedIterator<Item = KeyId> + '_ {
        self.subkeys.values().copied()
    }
    /// The `index`th subkey in that order.
    pub fn subkey_at(&self, index: usize) -> Option<KeyId> {
        self.subkeys.values().nth(index).copied()
    }
    /// The subkey named `name`, compared case-insensitively.
    pub fn child(&self, name: &[u16]) -> Option<KeyId> {
        let f = fold(name);
        self.subkeys.get(&(false, f.clone())).or_else(|| self.subkeys.get(&(true, f))).copied()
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

/// `name` upcased unit by unit through `RtlUpcaseUnicodeChar`'s table (D309).
pub fn fold(name: &[u16]) -> Vec<u16> {
    name.iter().map(|&c| rtl::case::upcase(c)).collect()
}

/// Case-insensitive equality of two names.
pub fn eq_fold(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| x == y || rtl::case::upcase(x) == rtl::case::upcase(y))
}

fn len32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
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
    SetControlFlags { key: KeyId, flags: u32 },
}

/// What a change did, for change notification (D306).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    /// A subkey of this key was created, deleted or renamed.
    Name,
    /// This key itself was renamed (a name and a last-set change, D306).
    Renamed,
    /// A value was set to new data or type, or deleted.
    LastSet,
    /// The security descriptor.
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
            control_flags: 0,
            security: None,
            marks: Marks::default(),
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

    /// The names from the root (excluded) down to `id`.
    pub fn path(&self, id: KeyId) -> Option<Vec<&[u16]>> {
        let mut out = Vec::new();
        let mut k = self.key(id)?;
        while k.parent != 0 {
            out.push(&k.name[..]);
            k = self.key(k.parent)?;
        }
        out.reverse();
        Some(out)
    }

    fn get(&self, id: KeyId) -> Result<&Key, Error> {
        self.keys.get(&id).ok_or(Error::KeyDeleted)
    }

    /// Is `op` a change at all? Setting a value to the type and bytes it
    /// already has is not (D305): it is not recorded.
    pub fn changes(&self, op: &Op) -> bool {
        match op {
            Op::SetValue { key, name, ty, data } => {
                self.key(*key).and_then(|k| k.value(name)).is_none_or(|v| v.ty != *ty || v.data != *data)
            }
            _ => true,
        }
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
                if p.child(name).is_some() {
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
                // Even another spelling of its own name collides (D305).
                if self.get(k.parent)?.child(name).is_some() { Err(Error::Exists) } else { Ok(()) }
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
            Op::SetLastWrite { key, .. } | Op::SetUserFlags { key, .. } | Op::SetControlFlags { key, .. } => {
                self.get(*key).map(|_| ())
            }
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
        if !self.changes(op) {
            return Ok(());
        }
        match op {
            Op::CreateKey { id, parent, name, class, flags } => {
                let volatile = flags & flags::VOLATILE != 0;
                let p = self.keys.get_mut(parent).expect("checked");
                p.subkeys.insert((volatile, fold(name)), *id);
                p.last_write = time;
                p.marks.subkey_name = p.marks.subkey_name.max(len32(name.len()));
                p.marks.subkey_class = p.marks.subkey_class.max(len32(class.as_ref().map_or(0, Vec::len)));
                let depth = p.depth + 1;
                let key = Key {
                    id: *id,
                    parent: *parent,
                    name: name.clone(),
                    class: class.clone(),
                    flags: *flags,
                    boot: if volatile { *boot } else { [0; 16] },
                    last_write: time,
                    user_flags: 0,
                    control_flags: 0,
                    security: None,
                    marks: Marks::default(),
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
                p.subkeys.remove(&(k.is_volatile(), fold(&k.name)));
                p.last_write = time;
                changes.push(Change { key: *id, kind: ChangeKind::Deleted });
                changes.push(Change { key: k.parent, kind: ChangeKind::Name });
            }
            Op::RenameKey { id, name } => {
                // The parent's time moves, the key's own does not (D305).
                let k = self.keys.get_mut(id).expect("checked");
                let old = (k.is_volatile(), fold(&k.name));
                let new = (k.is_volatile(), fold(name));
                k.name = name.clone();
                let parent = k.parent;
                let p = self.keys.get_mut(&parent).expect("a key's parent exists");
                p.subkeys.remove(&old);
                p.subkeys.insert(new, *id);
                p.last_write = time;
                p.marks.subkey_name = p.marks.subkey_name.max(len32(name.len()));
                changes.push(Change { key: *id, kind: ChangeKind::Renamed });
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
                k.marks.value_name = k.marks.value_name.max(len32(name.len()));
                k.marks.value_data = k.marks.value_data.max(len32(data.len()));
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
            }
            Op::SetUserFlags { key, flags } => {
                let k = self.keys.get_mut(key).expect("checked");
                k.user_flags = *flags;
                k.last_write = time;
            }
            Op::SetControlFlags { key, flags } => {
                self.keys.get_mut(key).expect("checked").control_flags = *flags;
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
            let slot = (true, fold(&self.keys[&top].name));
            self.keys.get_mut(&parent).expect("a key's parent exists").subkeys.remove(&slot);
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

    /// Keys in preorder (a parent before its subkeys, in enumeration
    /// order): the order of a checkpoint.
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
    /// A version-1 checkpoint has no marks (`None`): they are computed from
    /// the keys' contents.
    pub(crate) fn from_keys(keys: Vec<KeyParts>, next_id: KeyId, seed_level: u32) -> Result<Tree, Error> {
        let bad = |m: &str| Error::Corrupt(format!("checkpoint: {m}"));
        let mut it = keys.into_iter();
        let root = it.next().ok_or_else(|| bad("no root"))?;
        if root.id != ROOT || root.parent != 0 || !root.name.is_empty() || root.flags & flags::VOLATILE != 0 {
            return Err(bad("bad root"));
        }
        let mut tree = Tree { keys: HashMap::new(), next_id, seed_level };
        let mut computed: Vec<KeyId> = Vec::new();
        if root.marks.is_none() {
            computed.push(ROOT);
        }
        tree.keys.insert(ROOT, root.into_key(0));
        for parts in it {
            if parts.id <= ROOT || parts.id >= next_id || tree.keys.contains_key(&parts.id) {
                return Err(bad("bad key id"));
            }
            key_name(&parts.name).map_err(|_| bad("bad key name"))?;
            if parts.flags & !flags::ALL != 0 {
                return Err(bad("bad key flags"));
            }
            let volatile = parts.flags & flags::VOLATILE != 0;
            let p = tree.keys.get_mut(&parts.parent).ok_or_else(|| bad("a key before its parent"))?;
            if p.child(&parts.name).is_some() {
                return Err(bad("two keys of one name"));
            }
            p.subkeys.insert((volatile, fold(&parts.name)), parts.id);
            let depth = p.depth + 1;
            if depth > limits::DEPTH || (p.is_volatile() && !volatile) {
                return Err(bad("bad depth or volatility"));
            }
            let mut names: Vec<Vec<u16>> = Vec::with_capacity(parts.values.len());
            for v in &parts.values {
                if names.iter().any(|n| eq_fold(n, &v.name)) || v.name.len() > limits::VALUE_NAME {
                    return Err(bad("bad value name"));
                }
                names.push(v.name.clone());
            }
            if parts.marks.is_none() {
                computed.push(parts.id);
            }
            let id = parts.id;
            tree.keys.insert(id, parts.into_key(depth));
        }
        for id in computed {
            let mut m = Marks::default();
            let k = &tree.keys[&id];
            for c in k.subkeys.values() {
                let c = &tree.keys[c];
                m.subkey_name = m.subkey_name.max(len32(c.name.len()));
                m.subkey_class = m.subkey_class.max(len32(c.class.as_ref().map_or(0, Vec::len)));
            }
            for v in &k.values {
                m.value_name = m.value_name.max(len32(v.name.len()));
                m.value_data = m.value_data.max(len32(v.data.len()));
            }
            tree.keys.get_mut(&id).expect("in the tree").marks = m;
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
    pub control_flags: u32,
    pub security: Option<Vec<u8>>,
    /// `None` in a version-1 checkpoint.
    pub marks: Option<Marks>,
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
            control_flags: self.control_flags,
            security: self.security,
            marks: self.marks.unwrap_or_default(),
            subkeys: BTreeMap::new(),
            values: self.values,
            depth,
        }
    }
}

/// A key name component: 1 to 256 units, no `\` (D305).
fn key_name(name: &[u16]) -> Result<(), Error> {
    if name.is_empty() || name.len() > limits::KEY_NAME || name.contains(&(b'\\' as u16)) {
        Err(Error::NameInvalid)
    } else {
        Ok(())
    }
}
