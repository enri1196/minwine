//! `RpcServerInqCallAttributes`.

use guest_common::field;
use rpc::status::*;

use crate::binding::{BINDINGS, Call, this_call_or};
use crate::handle::BindingHandle;
use crate::pipe::client_pid;
use crate::ptr::GuestPtr;
use crate::status;
use crate::stub::RpcCallAttributesV3;

/// `RPC_QUERY_*` flags.
const QUERY_SERVER_PRINCIPAL_NAME: u32 = 0x2;
const QUERY_CLIENT_PRINCIPAL_NAME: u32 = 0x4;
const QUERY_CALL_LOCAL_ADDRESS: u32 = 0x8;
const QUERY_CLIENT_PID: u32 = 0x10;
const QUERY_NO_AUTH_REQUIRED: u32 = 0x40;
const QUERY_CLIENT_ID: u32 = 0x80;

/// `RPC_STATUS RpcServerInqCallAttributesW(RPC_BINDING_HANDLE ClientBinding, void *RpcCallAttributes)`:
/// `RPC_CALL_ATTRIBUTES_V1` to `_V3` (Learn). The principal names, the
/// local address and the client identifier are not implemented
/// (`RPC_S_CANNOT_SUPPORT`, D966); an unauthenticated call is
/// `RPC_S_BINDING_HAS_NO_AUTH` unless `RPC_QUERY_NO_AUTH_REQUIRED`.
#[unsafe(no_mangle)]
pub extern "system" fn RpcServerInqCallAttributesW(h: BindingHandle, attrs: GuestPtr<RpcCallAttributesV3>) -> u32 {
    status(inq_call_attributes(h, attrs))
}

/// `RPC_STATUS RpcServerInqCallAttributesA(RPC_BINDING_HANDLE ClientBinding, void *RpcCallAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcServerInqCallAttributesA(h: BindingHandle, attrs: GuestPtr<RpcCallAttributesV3>) -> u32 {
    status(inq_call_attributes(h, attrs))
}

fn inq_call_attributes(h: BindingHandle, a: GuestPtr<RpcCallAttributesV3>) -> Result<(), u32> {
    if a.is_null() {
        return Err(RPC_S_INVALID_ARG);
    }
    let h = this_call_or(h)?;
    let Call { serial, pipe, auth, opnum, iface, .. } = BINDINGS.lock().call(h)?;
    let version = field!(a, RpcCallAttributesV3.version).read();
    if !(1..=3).contains(&version) {
        return Err(RPC_S_INVALID_ARG);
    }
    let flags = field!(a, RpcCallAttributesV3.flags).read();
    if flags & (QUERY_CLIENT_PRINCIPAL_NAME | QUERY_SERVER_PRINCIPAL_NAME | QUERY_CALL_LOCAL_ADDRESS | QUERY_CLIENT_ID)
        != 0
    {
        return Err(RPC_S_CANNOT_SUPPORT);
    }
    if auth.is_none() && flags & QUERY_NO_AUTH_REQUIRED == 0 {
        return Err(RPC_S_BINDING_HAS_NO_AUTH);
    }
    let pid = if flags & QUERY_CLIENT_PID != 0 { client_pid(pipe) } else { 0 };
    // Another thread can ask as the call ends. The pipe was still its own if
    // the call goes on now.
    if BINDINGS.lock().call(h)?.serial != serial {
        return Err(RPC_S_INVALID_BINDING);
    }
    let (level, svc) = auth.map_or((1, 0), |a| (u32::from(a.level), u32::from(a.service)));
    // Only the fields of the caller's version are written: a V1 or V2
    // structure is shorter.
    field!(a, RpcCallAttributesV3.server_principal_name_buffer_length).write(0);
    field!(a, RpcCallAttributesV3.server_principal_name).write(GuestPtr::null());
    field!(a, RpcCallAttributesV3.client_principal_name_buffer_length).write(0);
    field!(a, RpcCallAttributesV3.client_principal_name).write(GuestPtr::null());
    field!(a, RpcCallAttributesV3.authentication_level).write(level);
    field!(a, RpcCallAttributesV3.authentication_service).write(svc);
    field!(a, RpcCallAttributesV3.null_session).write(0);
    if version >= 2 {
        field!(a, RpcCallAttributesV3.kernel_mode_caller).write(0);
        // rpcpsLrpc (inferred).
        field!(a, RpcCallAttributesV3.protocol_sequence).write(3);
        // rcclLocal.
        field!(a, RpcCallAttributesV3.is_client_local).write(1);
        field!(a, RpcCallAttributesV3.client_pid).write(u64::from(pid));
        // rcsInProgress, rctNormal (both inferred).
        field!(a, RpcCallAttributesV3.call_status).write(1);
        field!(a, RpcCallAttributesV3.call_type).write(1);
        field!(a, RpcCallAttributesV3.call_local_address).write(GuestPtr::null());
        field!(a, RpcCallAttributesV3.op_num).write(opnum);
        crate::uuid_out(field!(a, RpcCallAttributesV3.interface_uuid), iface.uuid);
    }
    if version >= 3 {
        field!(a, RpcCallAttributesV3.client_identifier_buffer_length).write(0);
        field!(a, RpcCallAttributesV3.client_identifier).write(GuestPtr::null());
    }
    Ok(())
}
