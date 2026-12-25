//! The base API's object calls (M11, D1300): object directories and symbolic
//! links a program makes ([`names`]), private namespaces ([`private`]), and
//! whether two handles are one object's.

use std::sync::Arc;

use guest_mem::GuestPtr;
use nt_abi::base::BaseRequest;
use nt_abi::{NtReply, Output};
use nt_types::file::OBJ_VALID_ATTRIBUTES;
use nt_types::file::access::DELETE;
use nt_types::sync::{
    Mapping, activity_reference, directory, memory_reserve, session as sn, state_change, symbolic_link,
};
use nt_types::{Handle, NtStatus};

use crate::debug::DebugObject;
use crate::debug::link::RemoteThread;
use crate::waits::new_entry;
use crate::{CallCtx, NtLayer, Object};

pub(crate) mod ea;
pub(crate) mod mailslot;
pub(crate) mod names;
mod private;
pub(crate) mod reserve;
mod session;
pub(crate) mod suspend;

pub(crate) use names::{Directory, Link};
use reserve::{Backs, Reserve};
use suspend::StateChange;

use crate::threads::control::Done;

/// An object of this module.
#[derive(Debug)]
pub enum BaseObject {
    Directory(Directory),
    Link(Link),
    StateChange(StateChange),
    Reserve(Reserve),
    /// The session.
    Session,
    /// A process activity reference.
    Activity,
    /// A debug object, and a thread of a debuggee (D1326).
    Debug(Arc<DebugObject>),
    RemoteThread(Arc<RemoteThread>),
}

impl BaseObject {
    /// `NtQueryObject`'s type name.
    pub fn type_name(&self) -> &'static str {
        match self {
            BaseObject::Directory(_) => "Directory",
            BaseObject::Link(_) => "SymbolicLink",
            BaseObject::StateChange(s) if s.process => "ProcessStateChange",
            BaseObject::StateChange(_) => "ThreadStateChange",
            BaseObject::Reserve(Reserve(Backs::Apc(_))) => "UserApcReserve",
            BaseObject::Reserve(_) => "IoCompletionReserve",
            BaseObject::Session => "Session",
            BaseObject::Activity => "ActivityReference",
            BaseObject::Debug(_) => "DebugObject",
            BaseObject::RemoteThread(_) => "Thread",
        }
    }

    /// The full name this process knows a directory or link by.
    pub(crate) fn path(&self) -> Option<&str> {
        match self {
            BaseObject::Directory(d) => Some(&d.path),
            BaseObject::Link(l) => l.path.as_deref(),
            _ => None,
        }
    }

    /// The full NT name, empty for an unnamed object.
    pub fn name(&self) -> &str {
        match self {
            BaseObject::Directory(d) if !d.named() => "",
            BaseObject::Directory(_) | BaseObject::Link(_) => self.path().unwrap_or_default(),
            BaseObject::Session => session::NAME,
            BaseObject::StateChange(_)
            | BaseObject::Reserve(_)
            | BaseObject::Activity
            | BaseObject::Debug(_)
            | BaseObject::RemoteThread(_) => "",
        }
    }

    /// Is it the object `other` is, though each was made by an open of its own?
    fn same_as(&self, other: &BaseObject) -> bool {
        match (self, other) {
            (BaseObject::Directory(x), BaseObject::Directory(y)) => x.path == y.path && x.instance == y.instance,
            // One that is always there.
            (BaseObject::Link(x), BaseObject::Link(y)) => {
                x.path.is_some() && x.path == y.path && x.marker.is_none() && y.marker.is_none()
            }
            (BaseObject::Session, BaseObject::Session) => true,
            (BaseObject::RemoteThread(x), BaseObject::RemoteThread(y)) => (x.pid, x.tid) == (y.pid, y.tid),
            _ => false,
        }
    }

    /// The generic mapping of its type.
    pub fn mapping(&self) -> &'static Mapping {
        match self {
            BaseObject::Directory(_) => &directory::MAPPING,
            BaseObject::Link(_) => &symbolic_link::MAPPING,
            BaseObject::StateChange(_) => &state_change::MAPPING,
            BaseObject::Reserve(_) => &memory_reserve::MAPPING,
            BaseObject::Session => &sn::MAPPING,
            BaseObject::Activity => &activity_reference::MAPPING,
            BaseObject::Debug(_) => &nt_types::debug::MAPPING,
            BaseObject::RemoteThread(_) => &nt_types::sync::thread::MAPPING,
        }
    }
}

/// A new handle to `object`, as a call's reply.
pub(crate) fn reply(
    b: &mut NtLayer,
    status: NtStatus,
    object: Arc<BaseObject>,
    access: u32,
    attributes: u32,
    handle_out: GuestPtr<Handle>,
) -> Result<NtReply, NtStatus> {
    let handle = b.handles.insert_entry(new_entry(Object::Base(object), access, attributes))?;
    Ok(NtReply::Handle { status, handle, handle_out, extra: Vec::new() })
}

/// Handle attributes a create or an open takes.
pub(crate) fn check_attributes(attributes: u32) -> Result<(), NtStatus> {
    if attributes & !OBJ_VALID_ATTRIBUTES != 0 { Err(NtStatus::INVALID_PARAMETER) } else { Ok(()) }
}

/// The object calls of D1300.
pub(crate) fn dispatch(b: &mut NtLayer, ctx: &CallCtx, r: BaseRequest) -> Result<Done, NtStatus> {
    let reply = match r {
        BaseRequest::QueryEa(q) => ea::query(b, &q),
        BaseRequest::CreateMailslot(m) => mailslot::create(b, &m),
        BaseRequest::CreateReserve { handle_out, object, kind } => {
            reserve::create(b, handle_out, object.as_ref(), kind)
        }
        BaseRequest::ExtendSection { section, size_out, size } => {
            crate::sections::extend(b, section, size).map(|now| NtReply::Out {
                status: NtStatus::SUCCESS,
                outputs: vec![Output::new(size_out.addr(), now.to_le_bytes().to_vec())],
            })
        }
        BaseRequest::OpenSession { handle_out, access, object } => session::open(b, handle_out, access, &object),
        BaseRequest::NotifySession { session, payload } => session::notify(b, session, payload),
        BaseRequest::AcquireActivity { handle_out, process, kind } => session::activity(b, handle_out, process, kind),
        BaseRequest::SetEa { file, io_status, list } => ea::set(b, file, io_status, &list),
        BaseRequest::SuspendProcess { process, resume } => return suspend::process(b, ctx, process, resume),
        BaseRequest::ChangeState { process, state_change, target, action } => {
            return suspend::change(b, ctx, process, state_change, target, action);
        }
        BaseRequest::CreateStateChange { process, handle_out, access, object, target } => {
            suspend::create(b, ctx, process, handle_out, access, object.as_ref(), target)
        }
        BaseRequest::CreateDirectory { handle_out, access, object, shadow, flags } => {
            names::create_directory(b, handle_out, access, object.as_ref(), shadow, flags)
        }
        BaseRequest::CreateLink { handle_out, access, object, target } => {
            names::create_link(b, handle_out, access, object.as_ref(), &target)
        }
        BaseRequest::SetLink { link, class, length } => names::set_link(b, link, class, length),
        BaseRequest::MakeTemporary { object } => {
            // Every object here lives as long as its handles do, so there is
            // nothing to undo: the handle needs DELETE (wdm.h's
            // ZwMakeTemporaryObject).
            let (_, access) = object_of(b, ctx, object)?;
            if access & DELETE == 0 {
                return Err(NtStatus::ACCESS_DENIED);
            }
            Ok(NtReply::Status(NtStatus::SUCCESS))
        }
        // SeCreatePermanentPrivilege is asked for before the handle is looked
        // at (inferred), and no program here has it.
        BaseRequest::MakePermanent { .. } => Err(NtStatus::PRIVILEGE_NOT_HELD),
        BaseRequest::PrivateNamespace { create, handle_out, access, attributes, boundary } => {
            private::open(b, ctx, create, handle_out, access, attributes, &boundary)
        }
        BaseRequest::DeletePrivateNamespace { namespace } => private::delete(b, namespace),
        BaseRequest::Compare { first, second } => {
            let (first, second) = (object_of(b, ctx, first)?.0, object_of(b, ctx, second)?.0);
            Ok(NtReply::Status(if same(b, &first, &second) { NtStatus::SUCCESS } else { NtStatus::NOT_SAME_OBJECT }))
        }
    };
    reply.map(Done::Reply)
}

/// The last handle of `o` went.
pub(crate) fn closing(b: &NtLayer, o: &BaseObject) {
    match o {
        BaseObject::StateChange(s) => suspend::closing(b, s),
        BaseObject::Debug(d) => d.closing(),
        _ => {}
    }
}

/// The object behind `h`, a pseudo-handle's included, and the handle's
/// rights.
fn object_of(b: &NtLayer, ctx: &CallCtx, h: Handle) -> Result<(Object, u32), NtStatus> {
    let (object, access, ..) = crate::objects::lookup(b, ctx, h)?;
    Ok((object, access))
}

/// Are the two the same object? One object of the family can have an object
/// here for each way it came: inherited, and opened by its name.
fn same(b: &NtLayer, x: &Object, y: &Object) -> bool {
    match (x, y) {
        (Object::StdStream(x), Object::StdStream(y)) => x == y,
        (Object::File(x), Object::File(y)) => Arc::ptr_eq(x, y),
        // Each open of a device makes a file object of its own.
        (Object::NullDevice(x), Object::NullDevice(y)) => x == y,
        (Object::NamedPipeRoot(x), Object::NamedPipeRoot(y)) => x == y,
        (Object::CngDevice(x), Object::CngDevice(y)) => x.file == y.file,
        (Object::Console(c), other) => c.same_object(other),
        (Object::Socket(x), Object::Socket(y)) => Arc::ptr_eq(x, y),
        (Object::Process, Object::Process) => true,
        (Object::Process, Object::Child(c)) | (Object::Child(c), Object::Process) => u64::from(c.pid) == b.process_id,
        (Object::Thread(x), Object::Thread(y)) => Arc::ptr_eq(x, y),
        (Object::Sync(x), Object::Sync(y)) => x.obj == y.obj,
        (Object::Section(x), Object::Section(y)) => {
            // One of the pagefile's is its host file; two of one file are two.
            let pagefile = |s: &crate::sections::SectionObject| {
                (!s.core.file && s.core.image.is_none())
                    .then(|| s.core.backing.stat().ok())
                    .flatten()
                    .map(|(device, node, _)| (device, node))
            };
            Arc::ptr_eq(&x.core, &y.core) || pagefile(x).is_some_and(|i| pagefile(y) == Some(i))
        }
        (Object::IoCompletion(x), Object::IoCompletion(y)) => x.obj == y.obj,
        // A handle to a child's thread is to its first one.
        (Object::Child(x), Object::Child(y)) | (Object::ChildThread(x), Object::ChildThread(y)) => {
            Arc::ptr_eq(x, y) || x.pid == y.pid
        }
        (Object::Key(x), Object::Key(y)) => Arc::ptr_eq(x, y),
        (Object::Token(x), Object::Token(y)) => Arc::ptr_eq(x, y),
        (Object::Job(x), Object::Job(y)) => Arc::ptr_eq(x, y),
        (Object::GpuShared(x), Object::GpuShared(y)) => Arc::ptr_eq(x, y),
        (Object::KeyedEvent(x), Object::KeyedEvent(y)) => Arc::ptr_eq(x, y),
        (Object::Namespace(x), Object::Namespace(y)) => x == y,
        (Object::Base(x), Object::Base(y)) => Arc::ptr_eq(x, y) || x.same_as(y),
        // A debuggee's first thread, from its creation and from an event.
        (Object::Base(o), Object::ChildThread(c)) | (Object::ChildThread(c), Object::Base(o)) => {
            matches!(&**o, BaseObject::RemoteThread(t) if (t.pid, t.tid) == (c.pid, c.tid))
        }
        _ => false,
    }
}
