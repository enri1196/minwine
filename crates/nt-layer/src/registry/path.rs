//! Resolving a key name (D305): absolute from `\REGISTRY`, or relative to a
//! key handle; case-insensitive; empty components skipped; links followed
//! (at most 16), a user hive's link into the machine hive refused; the
//! 32-bit view's redirection (`wow64`); loaded hives found at their mount
//! points (D308).

use nt_types::NtStatus;
use registry::{HiveKind, KeyId, ROOT, tree::eq_fold};

use super::{HiveRef, KeyObject, MountParent, Node, Registry, wow64};

/// The most links one open follows (D305: Windows' bound is not measured).
const MAX_LINKS: u32 = 16;

/// Where a name led.
#[derive(Debug)]
pub(crate) enum Found {
    /// An existing key (or virtual node), with its logical path when the
    /// 32-bit view mapped it.
    Node { node: Node, logical: Option<Vec<Vec<u16>>> },
    /// Everything but the last component exists: `parent` would hold it,
    /// under `name` (the physical name in the 32-bit view).
    Missing { parent: Node, name: Vec<u16>, logical: Option<Vec<Vec<u16>>> },
}

/// A name's components: `\` separates, empty ones are skipped (D305).
pub(crate) fn components(name: &[u16]) -> Vec<Vec<u16>> {
    name.split(|&c| c == b'\\' as u16).filter(|c| !c.is_empty()).map(<[u16]>::to_vec).collect()
}

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn is(c: &[u16], s: &str) -> bool {
    eq_fold(c, &utf16(s))
}

/// Is the hive a user's (user or classes, or loaded below `USER`)?
fn user_trust(r: &Registry, hive: HiveRef) -> bool {
    match hive {
        HiveRef::Store(HiveKind::Machine) => false,
        HiveRef::Store(_) => true,
        HiveRef::Mount(i) => r.mount(i).map(|m| m.parent != MountParent::Machine).unwrap_or(false),
    }
}

impl Registry {
    /// A loaded hive mounted at `parent` under `name`.
    fn mounted(&self, parent: MountParent, name: &[u16]) -> Option<u32> {
        self.mounts
            .iter()
            .enumerate()
            .find_map(|(i, m)| m.as_ref().filter(|m| m.parent == parent && eq_fold(&m.name, name)).map(|_| i as u32))
    }

    /// The child `c` of a virtual node or a hive root's mount point.
    fn virtual_child(&mut self, node: Node, c: &[u16]) -> Result<Option<Node>, NtStatus> {
        Ok(match node {
            Node::Registry => {
                if is(c, "MACHINE") {
                    Some(Node::Key(HiveRef::Store(HiveKind::Machine), ROOT))
                } else if is(c, "USER") {
                    Some(Node::Users)
                } else if is(c, "A") {
                    Some(Node::Apps)
                } else {
                    None
                }
            }
            Node::Users => {
                let sid = self.sid()?;
                let classes = format!("{sid}_Classes");
                if is(c, &sid) {
                    Some(Node::Key(HiveRef::Store(HiveKind::User), ROOT))
                } else if is(c, &classes) {
                    Some(Node::Key(HiveRef::Store(HiveKind::Classes), ROOT))
                } else {
                    self.mounted(MountParent::User, c).map(|i| Node::Key(HiveRef::Mount(i), ROOT))
                }
            }
            Node::Apps => self.mounted(MountParent::Apps, c).map(|i| Node::Key(HiveRef::Mount(i), ROOT)),
            Node::Key(HiveRef::Store(HiveKind::Machine), ROOT) => {
                self.mounted(MountParent::Machine, c).map(|i| Node::Key(HiveRef::Mount(i), ROOT))
            }
            Node::Key(..) | Node::Device(_) => None,
        })
    }

    /// A link key's target: its `SymbolicLinkValue` of type `REG_LINK`.
    fn link_target(&mut self, hive: HiveRef, id: KeyId) -> Result<Option<Vec<u16>>, NtStatus> {
        let name = utf16("SymbolicLinkValue");
        self.read(hive, |t| {
            let k = t.key(id)?;
            if !k.is_link() {
                return None;
            }
            let v = k.value(&name).filter(|v| v.ty == nt_types::registry::value_type::LINK)?;
            Some(v.data.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect())
        })
    }

    /// Resolve `name` (absolute when `root` is `None`).
    pub(crate) fn resolve(
        &mut self,
        root: Option<&KeyObject>,
        name: &[u16],
        open_link: bool,
        view32: bool,
        view64: bool,
    ) -> Result<Found, NtStatus> {
        let absolute = name.first() == Some(&(b'\\' as u16));
        let comps = components(name);
        match root {
            None => {
                if !absolute {
                    return Err(NtStatus::OBJECT_PATH_SYNTAX_BAD);
                }
                self.walk_absolute(&comps, open_link, view32, 0, false)
            }
            Some(r) => {
                if absolute {
                    return Err(NtStatus::OBJECT_PATH_SYNTAX_BAD);
                }
                // An explicit `KEY_WOW64_64KEY` leaves the root's view (D1110).
                let view32 = view32 || (r.view32 && !view64);
                let logical = match (view32, r.node) {
                    (true, Node::Key(h, id)) => match &r.logical {
                        Some(l) => Some(l.clone()),
                        None => Some(self.physical_path(h, id)?),
                    },
                    _ => None,
                };
                self.walk(r.node, logical, &comps, open_link, view32, 0, false)
            }
        }
    }

    fn physical_path(&mut self, hive: HiveRef, id: KeyId) -> Result<Vec<Vec<u16>>, NtStatus> {
        self.read(hive, |t| t.path(id).map(|p| p.into_iter().map(<[u16]>::to_vec).collect()))?
            .ok_or(NtStatus::KEY_DELETED)
    }

    fn walk_absolute(
        &mut self,
        comps: &[Vec<u16>],
        open_link: bool,
        view32: bool,
        links: u32,
        from_user: bool,
    ) -> Result<Found, NtStatus> {
        let Some((first, rest)) = comps.split_first() else { return Err(NtStatus::OBJECT_NAME_INVALID) };
        if !is(first, "REGISTRY") {
            return Err(NtStatus::OBJECT_NAME_NOT_FOUND);
        }
        self.walk(Node::Registry, None, rest, open_link, view32, links, from_user)
    }

    /// Walk `comps` from `node`. `logical` is the 64-bit path within the
    /// node's hive when the 32-bit view applies. `from_user`: reached
    /// through a user hive's link, so the machine hive is refused (D305).
    #[allow(clippy::too_many_arguments)]
    fn walk(
        &mut self,
        mut node: Node,
        mut logical: Option<Vec<Vec<u16>>>,
        comps: &[Vec<u16>],
        open_link: bool,
        view32: bool,
        links: u32,
        from_user: bool,
    ) -> Result<Found, NtStatus> {
        if from_user
            && let Node::Key(h, _) = node
            && !user_trust(self, h)
        {
            return Err(NtStatus::ACCESS_DENIED);
        }
        for (i, c) in comps.iter().enumerate() {
            let last = i + 1 == comps.len();
            if let Some(n) = self.virtual_child(node, c)? {
                if from_user
                    && let Node::Key(h, _) = n
                    && !user_trust(self, h)
                {
                    return Err(NtStatus::ACCESS_DENIED);
                }
                node = n;
                logical = view32.then(Vec::new);
                continue;
            }
            let Node::Key(h, id) = node else {
                return if last {
                    Ok(Found::Missing { parent: node, name: c.clone(), logical: None })
                } else {
                    Err(NtStatus::OBJECT_NAME_NOT_FOUND)
                };
            };
            let mapped = view32 && matches!(h, HiveRef::Store(HiveKind::Machine | HiveKind::Classes));
            let (found, missing_parent, missing_name) = if mapped {
                let mut l = logical.clone().unwrap_or_default();
                l.push(c.clone());
                let phys = wow64::map(h, &l);
                let refs: Vec<&[u16]> = phys.iter().map(Vec::as_slice).collect();
                let (found, parent) =
                    self.read(h, |t| (t.lookup(ROOT, &refs), t.lookup(ROOT, &refs[..refs.len() - 1])))?;
                logical = Some(l);
                (found, parent, phys.last().cloned().unwrap_or_default())
            } else {
                let found = self.read(h, |t| t.key(id).map(|k| k.child(c)))?.ok_or(NtStatus::KEY_DELETED)?;
                (found, Some(id), c.clone())
            };
            match found {
                Some(child) => {
                    if !(last && open_link)
                        && let Some(target) = self.link_target(h, child)?
                    {
                        if links >= MAX_LINKS {
                            return Err(NtStatus::NAME_TOO_LONG);
                        }
                        let mut t = components(&target);
                        t.extend(comps[i + 1..].iter().cloned());
                        let user = from_user || user_trust(self, h);
                        return self.walk_absolute(&t, open_link, view32, links + 1, user);
                    }
                    node = Node::Key(h, child);
                }
                None if last => {
                    let parent = missing_parent.ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)?;
                    return Ok(Found::Missing { parent: Node::Key(h, parent), name: missing_name, logical });
                }
                None => return Err(NtStatus::OBJECT_NAME_NOT_FOUND),
            }
        }
        Ok(Found::Node { node, logical })
    }
}
