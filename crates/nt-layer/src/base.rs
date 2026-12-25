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
}

impl BaseObject {
    /// `NtQueryObject`'s type name.
    pub fn type_name(&self) -> &'static str {
        match self {
            BaseObject::Directory(_) => "Directory",
            BaseObject::Link(_) => "SymbolicLink",
            BaseObject::StateChange(s) if s.process => "ProcessStateChange",
            BaseObject::StateChange(_) => "ThreadStateChange",
            BaseObject::Reserve(Reserve { backs: Backs::Apc(_), .. }) => "UserApcReserve",
            BaseObject::Reserve(_) => "IoCompletionReserve",
            BaseObject::Session => "Session",
            BaseObject::Activity => "ActivityReference",
        }
    }

    /// The full NT name, empty for an unnamed object.
    pub fn name(&self) -> &str {
        match self {
            BaseObject::Directory(d) if d.named() => &d.path,
            BaseObject::Directory(_) => "",
            BaseObject::Link(l) => l.path.as_deref().unwrap_or_default(),
            BaseObject::Reserve(r) => r.name.as_deref().unwrap_or_default(),
            BaseObject::Session => session::NAME,
            BaseObject::StateChange(_) | BaseObject::Activity => "",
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
        }
    }
}

/// A new handle to `object`, as a call's reply.
fn reply(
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
fn check_attributes(attributes: u32) -> Result<(), NtStatus> {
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
            Ok(NtReply::Status(if same(&first, &second) { NtStatus::SUCCESS } else { NtStatus::NOT_SAME_OBJECT }))
        }
    };
    reply.map(Done::Reply)
}

/// The last handle of `o` went.
pub(crate) fn closing(b: &NtLayer, o: &BaseObject) {
    if let BaseObject::StateChange(s) = o {
        suspend::closing(b, s);
    }
}

/// The object behind `h`, a pseudo-handle's included, and the handle's
/// rights.
fn object_of(b: &NtLayer, ctx: &CallCtx, h: Handle) -> Result<(Object, u32), NtStatus> {
    let (object, access, ..) = crate::objects::lookup(b, ctx, h)?;
    Ok((object, access))
}

/// Are the two the same object?
fn same(a: &Object, b: &Object) -> bool {
    match (a, b) {
        (Object::StdStream(a), Object::StdStream(b)) => a == b,
        (Object::File(a), Object::File(b)) => Arc::ptr_eq(a, b),
        (Object::Console(c), other) => c.same_object(other),
        (Object::Socket(a), Object::Socket(b)) => Arc::ptr_eq(a, b),
        (Object::Process, Object::Process) => true,
        (Object::Thread(a), Object::Thread(b)) => Arc::ptr_eq(a, b),
        (Object::Sync(a), Object::Sync(b)) => Arc::ptr_eq(a, b),
        (Object::Section(a), Object::Section(b)) => Arc::ptr_eq(a, b),
        (Object::IoCompletion(a), Object::IoCompletion(b)) => Arc::ptr_eq(a, b),
        (Object::Child(a), Object::Child(b)) | (Object::ChildThread(a), Object::ChildThread(b)) => {
            Arc::ptr_eq(a, b) || a.pid == b.pid
        }
        (Object::Key(a), Object::Key(b)) => Arc::ptr_eq(a, b),
        (Object::Token(a), Object::Token(b)) => Arc::ptr_eq(a, b),
        (Object::Job(a), Object::Job(b)) => Arc::ptr_eq(a, b),
        (Object::GpuShared(a), Object::GpuShared(b)) => Arc::ptr_eq(a, b),
        (Object::KeyedEvent(a), Object::KeyedEvent(b)) => Arc::ptr_eq(a, b),
        (Object::Namespace(a), Object::Namespace(b)) => a == b,
        (Object::Base(a), Object::Base(b)) => {
            Arc::ptr_eq(a, b)
                || matches!((&**a, &**b), (BaseObject::Directory(a), BaseObject::Directory(b)) if a.path == b.path)
        }
        // Each open of a device makes a file object of its own, which these
        // do not keep.
        _ => false,
    }
}
