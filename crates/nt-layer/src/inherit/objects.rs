//! The inherited objects that cross as bytes of their own module's
//! ([`Inherited::Packed`], D1301): tokens, object directories, links and
//! private namespaces, the session, activity references, mailslots and shared
//! GPU objects.
//!
//! What a directory, a link or a mailslot is lives in the family's catalog or
//! the mailslot's file, which both processes use. A token is copied as it is at
//! the creation: what either process changes on it afterwards the other does
//! not see (`limit token-inherit`). State changes and reserves stay: what they
//! hold is the process's that made them (`limit inherit-process-state`).

use std::collections::HashMap;
use std::fs::File;
use std::os::fd::{AsFd, OwnedFd};
use std::sync::Arc;

use nt_types::NtStatus;

use super::{Fds, HandleRecord, Inherited, kind};
use crate::base::{BaseObject, mailslot, names};
use crate::gpushare::SharedGpuObject;
use crate::handles::FileObject;
use crate::objdir::{Dir, NsObject};
use crate::tokens::TokenObject;
use crate::vfs::NtPath;
use crate::{NtLayer, Object};

/// Little-endian fields one after the other.
#[derive(Default)]
pub(crate) struct Pack(pub Vec<u8>);

impl Pack {
    pub(crate) fn u32(&mut self, n: u32) {
        self.0.extend(n.to_le_bytes());
    }

    pub(crate) fn u64(&mut self, n: u64) {
        self.0.extend(n.to_le_bytes());
    }

    /// The length, then the bytes.
    pub(crate) fn bytes(&mut self, b: &[u8]) {
        self.u32(b.len() as u32);
        self.0.extend(b);
    }

    fn units(&mut self, s: &[u16]) {
        self.bytes(&s.iter().flat_map(|u| u.to_le_bytes()).collect::<Vec<u8>>());
    }
}

/// [`Pack`]'s reader: `None` past the end.
pub(crate) struct Unpack<'a>(pub &'a [u8]);

impl Unpack<'_> {
    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }

    pub(crate) fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    pub(crate) fn u64(&mut self) -> Option<u64> {
        self.array().map(u64::from_le_bytes)
    }

    pub(crate) fn flag(&mut self) -> Option<bool> {
        match self.u32()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    pub(crate) fn bytes(&mut self) -> Option<Vec<u8>> {
        let n = self.u32()? as usize;
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head.to_vec())
    }

    fn units(&mut self) -> Option<Vec<u16>> {
        let b = self.bytes()?;
        let (pairs, odd) = b.as_chunks::<2>();
        odd.is_empty().then(|| pairs.iter().map(|&p| u16::from_le_bytes(p)).collect())
    }

    fn text(&mut self) -> Option<String> {
        String::from_utf16(&self.units()?).ok()
    }
}

/// Can a child inherit the object?
pub(super) fn crosses(o: &BaseObject) -> bool {
    !matches!(
        o,
        BaseObject::StateChange(_) | BaseObject::Reserve(_) | BaseObject::Debug(_) | BaseObject::RemoteThread(_)
    )
}

fn packed(object: u32, kind: u16, data: Pack) -> Inherited {
    Inherited::Packed { object, kind, id: None, fds: Vec::new(), data: data.0 }
}

pub(super) fn export_token(t: &Arc<TokenObject>, fds: &mut Fds) -> Inherited {
    packed(fds.object(Arc::as_ptr(t) as usize), kind::TOKEN, Pack(t.pack()))
}

pub(super) fn export_known(o: NsObject, fds: &mut Fds) -> Inherited {
    let mut p = Pack::default();
    p.u32(match o {
        NsObject::Directory(Dir::KnownDlls) => 0,
        NsObject::Directory(Dir::KnownDlls32) => 1,
        NsObject::Link => 2,
    });
    packed(fds.next_object(), kind::KNOWN_DLLS, p)
}

pub(super) fn export_base(b: &NtLayer, o: &Arc<BaseObject>, fds: &mut Fds) -> Result<Inherited, NtStatus> {
    let object = fds.object(Arc::as_ptr(o) as usize);
    let mut p = Pack::default();
    let (kind, marker) = match &**o {
        BaseObject::Directory(d) => {
            p.units(&units(&d.path));
            p.u64(d.instance);
            (kind::DIRECTORY, &d.marker)
        }
        BaseObject::Link(l) => {
            p.u32(l.path.is_some().into());
            p.units(&units(l.path.as_deref().unwrap_or_default()));
            p.units(&l.target);
            (kind::LINK, &l.marker)
        }
        BaseObject::Session => (kind::SESSION, &None),
        BaseObject::StateChange(_) | BaseObject::Reserve(_) | BaseObject::Debug(_) | BaseObject::RemoteThread(_) => {
            return Err(super::unsupported());
        }
    };
    let id = marker.as_ref().map(|m| b.engine.promote(m)).transpose()?;
    Ok(Inherited::Packed { object, kind, id, fds: Vec::new(), data: p.0 })
}

/// A mailslot's end. The new process has its own file object for it, with the
/// same socket and the same mailslot behind.
pub(super) fn export_mailslot(b: &NtLayer, f: &Arc<FileObject>, fds: &mut Fds) -> Result<Inherited, NtStatus> {
    let end = f.mailslot.as_ref().and_then(mailslot::export);
    let (file, name, server) = end.ok_or(NtStatus::INVALID_HANDLE)?;
    let key = Arc::as_ptr(f) as usize;
    let mut p = Pack::default();
    for n in [f.opened_access, f.share_access, f.mode, server.into()] {
        p.u32(n);
    }
    p.units(&name);
    let id = f.signal.as_ref().map(|s| b.engine.promote(s)).transpose()?;
    let object = fds.object(key);
    let fds = vec![fds.index(key, f.file.as_fd())?, fds.index(key + 1, file.as_fd())?];
    Ok(Inherited::Packed { object, kind: kind::MAILSLOT, id, fds, data: p.0 })
}

/// A shared GPU object (D1661): both processes' objects are over one payload of the host
/// driver's. What its description says from then on, and its name, each has for itself. A
/// keyed mutex's state is the process's, so neither it nor a resource shared with one
/// crosses.
pub(super) fn export_gpu(o: &Arc<SharedGpuObject>, fds: &mut Fds) -> Result<Inherited, NtStatus> {
    let key = Arc::as_ptr(o) as usize;
    let (fd, kind, info) = o.parts().ok_or_else(super::unsupported)?;
    let mut p = Pack::default();
    p.u32(kind);
    p.units(&units(o.name().unwrap_or_default()));
    p.bytes(&info);
    let object = fds.object(key);
    let fds = vec![fds.index(key, fd)?];
    Ok(Inherited::Packed { object, kind: kind::GPU_SHARED, id: None, fds, data: p.0 })
}

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// The objects of the packed records, by their number: one for the records
/// that have the same.
pub(super) fn import(
    b: &mut NtLayer,
    records: &[HandleRecord],
    fds: &mut [Option<OwnedFd>],
) -> Result<HashMap<u32, Object>, NtStatus> {
    let bad = NtStatus::INVALID_PARAMETER;
    let mut all: HashMap<u32, Object> = HashMap::new();
    for r in records {
        let Inherited::Packed { object, kind, id, fds: own, data } = &r.object else { continue };
        if all.contains_key(object) {
            continue;
        }
        let marker = id.map(|id| b.engine.import(id)).transpose().map_err(|_| NtStatus::INVALID_HANDLE)?;
        let mut p = Unpack(data);
        let o = match *kind {
            kind::TOKEN => Object::Token(Arc::new(TokenObject::unpack(data).ok_or(bad)?)),
            kind::KNOWN_DLLS => Object::Namespace(match p.u32() {
                Some(0) => NsObject::Directory(Dir::KnownDlls),
                Some(1) => NsObject::Directory(Dir::KnownDlls32),
                Some(2) => NsObject::Link,
                _ => return Err(bad),
            }),
            kind::DIRECTORY => {
                let (path, instance) = (p.text().ok_or(bad)?, p.u64().ok_or(bad)?);
                let d = names::Directory { path, instance, marker };
                Object::Base(names::inherited(b, BaseObject::Directory(d), *id)?)
            }
            kind::LINK => {
                let (named, path) = (p.flag().ok_or(bad)?, p.text().ok_or(bad)?);
                let link = names::Link { path: named.then_some(path), target: p.units().ok_or(bad)?, marker };
                Object::Base(names::inherited(b, BaseObject::Link(link), *id)?)
            }
            kind::SESSION => Object::Base(Arc::new(BaseObject::Session)),
            kind::MAILSLOT => {
                let &[socket, file] = own.as_slice() else { return Err(bad) };
                let mut take = |i: u32| fds.get_mut(i as usize).and_then(Option::take).map(File::from).ok_or(bad);
                let (socket, file) = (take(socket)?, take(file)?);
                let mut word = || p.u32().ok_or(bad);
                let (opened, share, mode) = (word()?, word()?, word()?);
                let (server, name) = (p.flag().ok_or(bad)?, p.units().ok_or(bad)?);
                let mut f = FileObject::new(socket, NtPath::NamedPipeRoot, false, mode, None);
                (f.opened_access, f.share_access, f.signal) = (opened, share, marker);
                f.mailslot = Some(mailslot::import(file, name, server).ok_or(bad)?);
                Object::File(Arc::new(f))
            }
            kind::GPU_SHARED => {
                let &[fd] = own.as_slice() else { return Err(bad) };
                let (kind, name) = (p.u32().ok_or(bad)?, p.text().ok_or(bad)?);
                let info = p.bytes().ok_or(bad)?;
                let fd = fds.get_mut(fd as usize).and_then(Option::take).ok_or(bad)?;
                let o = SharedGpuObject::from_parts(fd, kind, name, info).ok_or(bad)?;
                Object::GpuShared(Arc::new(o))
            }
            _ => return Err(bad),
        };
        all.insert(*object, o);
    }
    Ok(all)
}
