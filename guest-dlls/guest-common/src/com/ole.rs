//! The interfaces of combase.dll and ole32.dll (D1480): `objidl.h`,
//! `objidlbase.h` and `ctxtcall.h`. The order of the methods, their arguments
//! and the IIDs are those of Microsoft's `windows` crate 0.62.2.

use nt_types::abi::{CallInterfaceInfo, StatStg};

use super::{Guid, IUnknown, iid, interface};
use crate::ptr::{GuestFn, GuestPtr};

crate::handle_types! {
    /// An `HTASK`: in a message filter's calls, the thread at the other end.
    HTask;
}

/// `ComCallData` (`ctxtcall.h`), as an argument: only the program's function
/// looks into it.
pub enum ComCallData {}

/// `PFNCONTEXTCALL` (`ctxtcall.h`), returning an `HRESULT`.
pub type ContextCall = extern "system" fn(GuestPtr<ComCallData>) -> u32;

/// `STREAM_SEEK` (`objidlbase.h`).
pub mod stream_seek {
    pub const SET: u32 = 0;
    pub const CUR: u32 = 1;
    pub const END: u32 = 2;
}

interface! {
    /// `ISequentialStream` (`objidlbase.h`): `Read` and `Write`. Those two
    /// names are a pointer's own, whatever it points to.
    ISequentialStream(ISequentialStreamVtbl): IUnknown = iid::IID_ISEQUENTIALSTREAM {
        3 => read_bytes(data: GuestPtr<u8>, len: u32, read: GuestPtr<u32>);
        4 => write_bytes(data: GuestPtr<u8>, len: u32, written: GuestPtr<u32>);
    }

    /// `IStream` (`objidlbase.h`).
    IStream(IStreamVtbl): ISequentialStream = iid::IID_ISTREAM {
        // `origin` is one of `stream_seek`.
        5 => seek(distance: i64, origin: u32, position: GuestPtr<u64>);
        6 => set_size(size: u64);
        7 => copy_to(to: GuestPtr<IStream>, len: u64, read: GuestPtr<u64>, written: GuestPtr<u64>);
        8 => commit(flags: u32);
        9 => revert();
        10 => lock_region(at: u64, len: u64, kind: u32);
        11 => unlock_region(at: u64, len: u64, kind: u32);
        12 => stat(out: GuestPtr<StatStg>, flag: u32);
        13 => clone(out: GuestPtr<GuestPtr<IStream>>);
    }

    /// `IComThreadingInfo` (`objidlbase.h`).
    IComThreadingInfo(IComThreadingInfoVtbl): IUnknown = iid::IID_ICOMTHREADINGINFO {
        3 => get_current_apartment_type(out: GuestPtr<u32>);
        4 => get_current_thread_type(out: GuestPtr<u32>);
        5 => get_current_logical_thread_id(out: GuestPtr<Guid>);
        6 => set_current_logical_thread_id(id: GuestPtr<Guid>);
    }

    /// `IContextCallback` (`ctxtcall.h`).
    IContextCallback(IContextCallbackVtbl): IUnknown = iid::IID_ICONTEXTCALLBACK {
        3 => context_callback(
            f: GuestFn<ContextCall>, data: GuestPtr<ComCallData>, iid: GuestPtr<Guid>, method: i32,
            object: GuestPtr<IUnknown>,
        );
    }

    /// `IServerSecurity` (`objidlbase.h`).
    IServerSecurity(IServerSecurityVtbl): IUnknown = iid::IID_ISERVERSECURITY {
        // `privileges` receives an `RPC_AUTHZ_HANDLE`, a pointer.
        3 => query_blanket(
            authn: GuestPtr<u32>, authz: GuestPtr<u32>, name: GuestPtr<GuestPtr<u16>>, level: GuestPtr<u32>,
            imp: GuestPtr<u32>, privileges: GuestPtr<GuestPtr<u8>>, caps: GuestPtr<u32>,
        );
        4 => impersonate_client();
        5 => revert_to_self();
        6 => is_impersonating() -> u32;
    }

    /// `ICancelMethodCalls` (`objidlbase.h`).
    ICancelMethodCalls(ICancelMethodCallsVtbl): IUnknown = iid::IID_ICANCELMETHODCALLS {
        3 => cancel(seconds: u32);
        4 => test_cancel();
    }

    /// `IMessageFilter` (`objidl.h`). Its methods return a `SERVERCALL`, a
    /// number of milliseconds and a `PENDINGMSG`.
    IMessageFilter(IMessageFilterVtbl): IUnknown = iid::IID_IMESSAGEFILTER {
        3 => handle_in_coming_call(
            kind: u32, caller: HTask, ticks: u32, info: GuestPtr<CallInterfaceInfo>,
        ) -> u32;
        4 => retry_rejected_call(callee: HTask, ticks: u32, why: u32) -> u32;
        5 => message_pending(callee: HTask, ticks: u32, kind: u32) -> u32;
    }

    /// `IMarshal` (`objidlbase.h`). `object` is an interface that `iid` names,
    /// and `dest` belongs to the kind of destination.
    IMarshal(IMarshalVtbl): IUnknown = iid::IID_IMARSHAL {
        3 => get_unmarshal_class(
            iid: GuestPtr<Guid>, object: GuestPtr<IUnknown>, context: u32, dest: GuestPtr<u8>, flags: u32,
            out: GuestPtr<Guid>,
        );
        4 => get_marshal_size_max(
            iid: GuestPtr<Guid>, object: GuestPtr<IUnknown>, context: u32, dest: GuestPtr<u8>, flags: u32,
            out: GuestPtr<u32>,
        );
        5 => marshal_interface(
            stream: GuestPtr<IStream>, iid: GuestPtr<Guid>, object: GuestPtr<IUnknown>, context: u32,
            dest: GuestPtr<u8>, flags: u32,
        );
        6 => unmarshal_interface(
            stream: GuestPtr<IStream>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>,
        );
        7 => release_marshal_data(stream: GuestPtr<IStream>);
        8 => disconnect_object(reserved: u32);
    }
}
