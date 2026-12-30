//! The wait of a registry notification that the caller waits for (D306, D1432).
//!
//! An APC or an alert ends the wait, and an APC's exception leaves it. Windows takes the
//! request back then: nothing of the caller's is written later (native run A51), and a
//! change that comes meanwhile completes the key's next request at once (native run A52). The
//! NT layer cannot take one back. So a request has a status block and an event of ntdll's,
//! and one that was left waits here for the next call on its key, which goes on with it.

use guest_common::field;
use guest_common::handle::Handle;
use guest_common::sync::SpinLock;
use nt_types::abi::IoStatusBlock;
use nt_types::{NtStatus, Ptr, pick, wide};

use crate::heap::HeapBlock;
use crate::ownhandle::OwnedHandle;
use crate::ptr::{self, GuestPtr};
use crate::stubs;

/// What a request watches.
#[derive(Clone, Copy)]
pub(crate) struct Watch {
    pub key: Handle,
    /// It watches a second key too: no other call goes on with it while it waits.
    pub second: bool,
}

nt_types::abi_struct! {
    #[layout(size = 48, x86 = 32, no_padding)]
    /// A request's memory, a block of the process heap.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct Block {
        /// The NT layer writes it when the request completes, before it signals the event.
        io_status: IoStatusBlock = 0 | 0,
        /// The next one that was left.
        next: GuestPtr<Block> = 16 | 8,
        event: Handle = 24 | 12,
        key: Handle = 32 | 16,
        second: u32 = 40 | 20,
        _pad: [u32; pick(1, 2)] = 44 | 24,
    }
}

type BlockPtr = GuestPtr<Block>;

type Status = Ptr; // raw-address: a status, as wide as a pointer

/// The status that the NT layer has written, `STATUS_PENDING` before it has.
fn status_of(at: BlockPtr) -> NtStatus {
    code(field!(field!(at, Block.io_status), IoStatusBlock.status).read_once())
}

/// The status in the first word of an `IO_STATUS_BLOCK`.
fn code(status: Status) -> NtStatus {
    NtStatus(wide(status) as u32) // raw-address: a status, as wide as a pointer
}

/// The requests that nobody waits for, by the first one.
static LEFT: SpinLock<BlockPtr> = SpinLock::new(GuestPtr::null());

/// Take the first request out of the list that `is` it.
fn take(is: impl Fn(BlockPtr) -> bool) -> Option<Request> {
    LEFT.with(|first| {
        let mut before = BlockPtr::null();
        let mut at = *first;
        while !at.is_null() {
            let next = field!(at, Block.next).read();
            if is(at) {
                if before.is_null() {
                    *first = next;
                } else {
                    field!(before, Block.next).write(next);
                }
                return Request::of(at);
            }
            (before, at) = (at, next);
        }
        None
    })
}

/// A request. The NT layer writes to it until it is over: until then it is not freed but
/// left in the list.
struct Request {
    block: Option<HeapBlock>,
    over: bool,
}

impl Request {
    fn of(at: BlockPtr) -> Option<Request> {
        HeapBlock::from_ptr(at).map(|block| Request { block: Some(block), over: false })
    }

    /// The memory and the event of a new one, which is over as long as nobody arms it.
    fn new(w: Watch) -> Option<Request> {
        let block = HeapBlock::new(size_of::<Block>() as u64)?;
        // NotificationEvent, not signalled.
        let event = OwnedHandle::made(|out| stubs::NtCreateEvent(out, 0x1F_0003, GuestPtr::null(), 0, 0)).ok()?;
        block.start::<Block>().write(Block {
            io_status: IoStatusBlock { status: NtStatus::PENDING.to_raw() as Ptr, information: 0 }, // raw-address: a status, as wide as a pointer
            next: GuestPtr::null(),
            event: event.into_raw(),
            key: w.key,
            second: w.second.into(),
            _pad: Default::default(),
        });
        Some(Request { block: Some(block), over: true })
    }

    fn at(&self) -> BlockPtr {
        self.block.as_ref().map_or(GuestPtr::null(), HeapBlock::start)
    }

    fn event(&self) -> Handle {
        field!(self.at(), Block.event).read()
    }

    /// What the NT layer wrote, once the event is signalled.
    fn result(&mut self) -> IoStatusBlock {
        self.over = true;
        field!(self.at(), Block.io_status).read()
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        let Some(block) = self.block.take() else { return };
        if self.over {
            stubs::NtClose(field!(block.start::<Block>(), Block.event).read());
        } else {
            let at: BlockPtr = block.into_ptr();
            LEFT.with(|first| {
                field!(at, Block.next).write(*first);
                *first = at;
            });
        }
    }
}

/// Free the requests whose key is gone.
fn forget_closed() {
    while let Some(mut gone) = take(|at| status_of(at) == NtStatus::NOTIFY_CLEANUP) {
        // The event comes right after the status.
        stubs::NtWaitForSingleObject(gone.event(), 0, GuestPtr::null());
        gone.result();
    }
}

/// A request on the watched key: one that was left, or a new one that `arm` arms with an
/// event and a status block.
fn request(w: Watch, arm: impl FnOnce(Handle, GuestPtr<IoStatusBlock>) -> NtStatus) -> Result<Request, NtStatus> {
    forget_closed();
    // Its filter stays, as a key's first filter and tree do on Windows (native runs A52 and A53). One that
    // has completed says that there was a change.
    let one_key = |at| !w.second && field!(at, Block.second).read() == 0;
    if let Some(left) =
        take(|at| field!(at, Block.key).read() == w.key && (status_of(at) != NtStatus::PENDING || one_key(at)))
    {
        return Ok(left);
    }
    let mut new = Request::new(w).ok_or(NtStatus::INSUFFICIENT_RESOURCES)?;
    let status = arm(new.event(), field!(new.at(), Block.io_status));
    // Success is a change that came before: the request completes at once.
    if status != NtStatus::PENDING && status != NtStatus::SUCCESS {
        return Err(status);
    }
    new.over = false;
    Ok(new)
}

/// Wait for a change on the watched key. `io_status` is the caller's. An event that the
/// caller gives is not looked at (native run A53).
pub(crate) fn wait(
    w: Watch,
    io_status: GuestPtr<IoStatusBlock>,
    arm: impl FnOnce(Handle, GuestPtr<IoStatusBlock>) -> NtStatus,
) -> Result<NtStatus, NtStatus> {
    let set = |mut v: IoStatusBlock| ptr::try_write(io_status, &mut v).then_some(()).ok_or(NtStatus::ACCESS_VIOLATION);
    // It can be written.
    set(ptr::try_read(io_status).ok_or(NtStatus::ACCESS_VIOLATION)?)?;
    let request = request(w, arm)?;
    set(IoStatusBlock { status: NtStatus::PENDING.to_raw() as Ptr, information: 0 })?; // raw-address: a status, as wide as a pointer
    let (mut request, status) = ptr::keeping(request, |r| {
        // An alert or an APC that is there already comes before a change that is (native run
        // A52); a wait for what is signalled looks at the APC only.
        if status_of(r.at()) != NtStatus::PENDING {
            let status = stubs::NtDelayExecution(1, GuestPtr::of(&mut 0));
            if status != NtStatus::SUCCESS {
                return status;
            }
        }
        // An APC runs in the wait.
        stubs::NtWaitForSingleObject(r.event(), 1, GuestPtr::null())
    });
    if status != NtStatus::SUCCESS {
        return Ok(status);
    }
    let result = request.result();
    drop(request);
    set(result)?;
    Ok(code(result.status))
}
