//! The notification clients and the callbacks each record gives (D481,
//! D490).
//!
//! The list is the process's: [`MAX_CLIENTS`] slots, 0 for a free one. The
//! guest DLL keeps it under an SRW lock and calls [`register`] and
//! [`unregister`] on a copy. Neither calls the client's AddRef or Release.

use crate::device::{self, Flow};
use crate::format;
use crate::guid::Guid;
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
    /// `OnPropertyValueChanged(id, PKEY_AudioEngine_DeviceFormat)` (slot 7,
    /// D490 item 2).
    PropertyChanged,
}

impl Callback {
    /// The method's slot in IMMNotificationClient's vtable.
    pub fn slot(self) -> usize {
        match self {
            Callback::StateChanged(_) => 3,
            Callback::Added => 4,
            Callback::DefaultChanged { .. } => 6,
            Callback::PropertyChanged => 7,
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

/// The callbacks a record gives (D481, D490 item 2; to check with a
/// native observation):
/// - added: `OnDeviceAdded`, then `OnDeviceStateChanged(ACTIVE)`;
/// - removed: `OnDeviceStateChanged(NOTPRESENT)`: the endpoint stays in the
///   table, absent (the sessions' `OnSessionDisconnected` is the session
///   table's);
/// - default changed: `OnDefaultDeviceChanged` once per role;
/// - format changed: `OnPropertyValueChanged(PKEY_AudioEngine_DeviceFormat)`
///   when `format_changed` (the property's value changed, [`Formats`]);
/// - an unknown kind: none.
pub fn callbacks(n: &Note, format_changed: bool) -> Calls {
    let flow = match n.flow {
        Flow::Render => device::E_RENDER,
        Flow::Capture => device::E_CAPTURE,
    };
    let calls = match n.kind {
        table::KIND_ADDED => [Some(Callback::Added), Some(Callback::StateChanged(device::DEVICE_STATE_ACTIVE)), None],
        table::KIND_REMOVED => [Some(Callback::StateChanged(device::DEVICE_STATE_NOTPRESENT)), None, None],
        table::KIND_DEFAULT_CHANGED => device::ROLES.map(|role| Some(Callback::DefaultChanged { flow, role })),
        table::KIND_FORMAT_CHANGED if format_changed => [Some(Callback::PropertyChanged), None, None],
        _ => [None; 3],
    };
    Calls { calls }
}

/// The last `PKEY_AudioEngine_DeviceFormat` value the worker saw for each
/// endpoint, by its channel count (the rest of the mix format is fixed,
/// D484 item 1), so a format record gives `OnPropertyValueChanged` only
/// when the property's value changes (D490 item 2).
#[derive(Clone, Debug)]
pub struct Formats {
    seen: [(u8, Guid, u16); MAX_FORMATS],
    n: usize,
}

/// The endpoints [`Formats`] remembers; past that the oldest is forgotten
/// (its next format record then counts as a change).
pub const MAX_FORMATS: usize = 64;

impl Default for Formats {
    fn default() -> Self {
        Formats { seen: [(0, [0; 16], 0); MAX_FORMATS], n: 0 }
    }
}

impl Formats {
    fn key(flow: Flow) -> u8 {
        match flow {
            Flow::Render => 0,
            Flow::Capture => 1,
        }
    }

    /// Record that endpoint `guid` of `flow` has SDL's `sdl_channels` (0
    /// when SDL reports none); true when the property's value differs from
    /// the one recorded before, or none was.
    pub fn update(&mut self, flow: Flow, guid: &Guid, sdl_channels: u32) -> bool {
        let ch = format::mix_channels(sdl_channels);
        let f = Self::key(flow);
        if let Some(e) = self.seen[..self.n].iter_mut().find(|e| e.0 == f && e.1 == *guid) {
            let changed = e.2 != ch;
            e.2 = ch;
            return changed;
        }
        if self.n == MAX_FORMATS {
            self.seen.copy_within(1.., 0);
            self.n -= 1;
        }
        self.seen[self.n] = (f, *guid, ch);
        self.n += 1;
        true
    }

    /// Remember a value without reporting (the table read when the worker
    /// starts, and an added endpoint).
    pub fn know(&mut self, flow: Flow, guid: &Guid, sdl_channels: u32) {
        let _ = self.update(flow, guid, sdl_channels);
    }
}
