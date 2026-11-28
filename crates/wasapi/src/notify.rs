//! The notification clients and the callbacks each record gives (D481).
//!
//! The list is the process's: [`MAX_CLIENTS`] slots, 0 for a free one. The
//! guest DLL keeps it under an SRW lock and calls [`register`] and
//! [`unregister`] on a copy. Neither calls the client's AddRef or Release.

use crate::device::{self, Flow};
use crate::hr;
use crate::table::{self, Note};

/// The most registrations the process holds at once.
pub const MAX_CLIENTS: usize = 64;

/// `RegisterEndpointNotificationCallback(client)`: NULL is `E_POINTER`; a
/// full list is `E_OUTOFMEMORY`. A pointer registered already takes a
/// second slot (to check: r1 `notify-register-twice`). The slot used.
pub fn register(slots: &mut [u64; MAX_CLIENTS], client: u64) -> Result<usize, u32> {
    if client == 0 {
        return Err(hr::E_POINTER);
    }
    let i = slots.iter().position(|&s| s == 0).ok_or(hr::E_OUTOFMEMORY)?;
    slots[i] = client;
    Ok(i)
}

/// `UnregisterEndpointNotificationCallback(client)`: NULL is `E_POINTER`;
/// a client that is not registered is `E_NOTFOUND`. One registration of it
/// goes. The slot freed.
pub fn unregister(slots: &mut [u64; MAX_CLIENTS], client: u64) -> Result<usize, u32> {
    if client == 0 {
        return Err(hr::E_POINTER);
    }
    let i = slots.iter().position(|&s| s == client).ok_or(hr::E_NOTFOUND)?;
    slots[i] = 0;
    Ok(i)
}

/// An IMMNotificationClient method to call, with its arguments other than
/// the endpoint ID (which is the record's endpoint's).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Callback {
    /// `OnDeviceStateChanged(id, state)` (vtable slot 3).
    StateChanged(u32),
    /// `OnDeviceAdded(id)` (slot 4).
    Added,
    /// `OnDefaultDeviceChanged(flow, role, id)` (slot 6); the ID is NULL
    /// when the record names no endpoint.
    DefaultChanged { flow: u32, role: u32 },
}

impl Callback {
    /// The method's slot in IMMNotificationClient's vtable.
    pub fn slot(self) -> usize {
        match self {
            Callback::StateChanged(_) => 3,
            Callback::Added => 4,
            Callback::DefaultChanged { .. } => 6,
        }
    }
}

/// The callbacks of one record, in order, at most three.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Calls {
    calls: [Option<Callback>; 3],
}

impl Calls {
    pub fn iter(&self) -> impl Iterator<Item = Callback> + '_ {
        self.calls.iter().map_while(|c| *c)
    }
}

/// The callbacks a record gives (D481; to check with slice 5's hotplug run
/// and a native observation):
/// - added: `OnDeviceAdded`, then `OnDeviceStateChanged(ACTIVE)`;
/// - removed: `OnDeviceStateChanged(NOTPRESENT)`: the endpoint stays in the
///   table, absent;
/// - default changed: `OnDefaultDeviceChanged` once per role;
/// - format changed, or an unknown kind: none (until the mix-format
///   property exists).
pub fn callbacks(n: &Note) -> Calls {
    let flow = match n.flow {
        Flow::Render => device::E_RENDER,
        Flow::Capture => device::E_CAPTURE,
    };
    let calls = match n.kind {
        table::KIND_ADDED => [Some(Callback::Added), Some(Callback::StateChanged(device::DEVICE_STATE_ACTIVE)), None],
        table::KIND_REMOVED => [Some(Callback::StateChanged(device::DEVICE_STATE_NOTPRESENT)), None, None],
        table::KIND_DEFAULT_CHANGED => device::ROLES.map(|role| Some(Callback::DefaultChanged { flow, role })),
        _ => [None; 3],
    };
    Calls { calls }
}
