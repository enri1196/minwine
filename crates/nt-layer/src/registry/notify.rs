//! Registry change notification (D306): a notify block per key object, the
//! requests armed on it, the changes that complete them, and the queue of
//! completions the gateway publishes.

use std::sync::{Arc, Weak};

use nt_types::NtStatus;
use nt_types::registry::notify as filt;
use registry::{Change, ChangeKind, HiveKind, KeyId};

use super::{HiveRef, KeyObject, Node, Registry};
use crate::pending::RequestId;

/// A key object's notify block (D306).
#[derive(Debug, Default)]
pub struct Block {
    /// The request armed on it.
    pub armed: Option<RequestId>,
    /// A change came while none was armed: the next request completes at once.
    pub queued: bool,
    /// The last request's filter and tree: what queues a change.
    pub filter: u32,
    pub tree: bool,
    /// `NtNotifyChangeMultipleKeys`' subordinate key.
    pub subordinate: Option<Node>,
    /// The block has had a request: changes may queue.
    pub active: bool,
}

/// The filter bits a change raises on the key it names.
fn bits(kind: ChangeKind) -> u32 {
    match kind {
        ChangeKind::Name => filt::NAME,
        ChangeKind::Renamed => filt::NAME | filt::LAST_SET,
        ChangeKind::LastSet => filt::LAST_SET,
        ChangeKind::Security => filt::SECURITY,
        ChangeKind::Deleted => 0,
    }
}

/// Does `change` in `hive` match a watch on `node`? `under` tells whether
/// key `k` is below the watched key.
fn matches(block: &Block, watched: Node, hive: HiveRef, change: Change, under: impl Fn(KeyId, KeyId) -> bool) -> bool {
    let check = |node: Node| {
        let Node::Key(h, w) = node else { return false };
        if h != hive {
            return false;
        }
        if change.kind == ChangeKind::Deleted {
            return change.key == w;
        }
        if bits(change.kind) & block.filter == 0 {
            return false;
        }
        change.key == w || (block.tree && change.kind != ChangeKind::Renamed && under(w, change.key))
    };
    check(watched) || block.subordinate.is_some_and(check)
}

impl Registry {
    /// Remember a key object whose block is in use.
    pub(crate) fn watch(&mut self, k: &Arc<KeyObject>) {
        self.watched.retain(|w| w.strong_count() > 0);
        if !self.watched.iter().any(|w| std::ptr::eq(w.as_ptr(), Arc::as_ptr(k))) {
            self.watched.push(Arc::downgrade(k));
        }
        self.watcher_wanted = true;
    }

    /// Complete or queue the blocks a change matches.
    fn deliver(&mut self, hive: HiveRef, changes: &[Change], all: bool) {
        if changes.is_empty() && !all {
            return;
        }
        let watched: Vec<Arc<KeyObject>> = self.watched.iter().filter_map(Weak::upgrade).collect();
        // Ancestry is read once per change set, from the tree as it is now.
        let mut ancestors: Vec<(KeyId, Vec<KeyId>)> = Vec::new();
        for c in changes {
            let chain = self
                .read(hive, |t| {
                    let mut out = Vec::new();
                    let mut k = c.key;
                    while let Some(key) = t.key(k) {
                        out.push(k);
                        if key.parent() == 0 {
                            break;
                        }
                        k = key.parent();
                    }
                    out
                })
                .unwrap_or_default();
            ancestors.push((c.key, chain));
        }
        let under = |w: KeyId, k: KeyId| ancestors.iter().any(|(key, chain)| *key == k && chain.contains(&w));
        for k in watched {
            let mut b = k.notify.lock().unwrap_or_else(|e| e.into_inner());
            if !b.active {
                continue;
            }
            let hit = all && matches!(k.node, Node::Key(h, _) if h == hive)
                || changes.iter().any(|c| matches(&b, k.node, hive, *c, under));
            if !hit {
                continue;
            }
            match b.armed.take() {
                Some(id) => self.ready.push((id, NtStatus::NOTIFY_ENUM_DIR)),
                None => b.queued = true,
            }
        }
    }

    /// The changes a loaded hive's commit made (D308): delivered at once.
    pub(crate) fn mount_changes(&mut self, i: u32, changes: &[Change]) {
        self.deliver(HiveRef::Mount(i), changes, false);
    }

    /// Catch the store's hives up and deliver what changed since the last
    /// look: after this process's own commits, and when the watcher thread
    /// wakes for another process's (D306). The sequence each hive was
    /// delivered up to, `None` for a hive whose sequence could not be read
    /// (left behind, D873).
    pub(crate) fn check(&mut self) -> [Option<u64>; 3] {
        let mut reached = [None; 3];
        let Some(store) = self.opened_store().cloned() else { return reached };
        if self.watched.iter().all(|w| w.strong_count() == 0) {
            // Nobody watches: just follow the sequence.
            for k in HiveKind::ALL {
                reached[k as usize] = store.hive(k).sequence().ok();
                self.seen[k as usize] = reached[k as usize].unwrap_or(self.seen[k as usize]);
            }
            return reached;
        }
        for k in HiveKind::ALL {
            let h = store.hive(k);
            let since = self.seen[k as usize];
            let Ok(now) = h.sequence() else { continue };
            reached[k as usize] = Some(now);
            if now == since {
                continue;
            }
            match h.changes_since(since) {
                Ok(Some(changes)) => self.deliver(HiveRef::Store(k), &changes, false),
                // Too far behind: every watch in the hive completes (D306).
                Ok(None) => self.deliver(HiveRef::Store(k), &[], true),
                Err(_) => {}
            }
            self.seen[k as usize] = now;
        }
        reached
    }

    /// The last handle of `k` closed: its armed request completes with
    /// `STATUS_NOTIFY_CLEANUP` (D306).
    pub(crate) fn closing(&mut self, k: &Arc<KeyObject>) {
        let mut b = k.notify.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(id) = b.armed.take() {
            self.ready.push((id, NtStatus::NOTIFY_CLEANUP));
        }
        b.active = false;
    }

    /// Take the completions to publish.
    pub(crate) fn take_ready(&mut self) -> Vec<(RequestId, NtStatus)> {
        std::mem::take(&mut self.ready)
    }
}
