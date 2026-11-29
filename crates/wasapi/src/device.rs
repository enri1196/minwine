//! Flows, roles and states, and the argument checks of
//! IMMDeviceEnumerator, IMMDeviceCollection and IMMDevice::Activate (D480
//! items 2 to 6). Null-pointer checks (`E_POINTER`) come first and are the
//! DLL's: it is the one that sees the pointers.

use crate::guid::{self, Guid};
use crate::hr;

/// An endpoint's data-flow direction: operation 114's direction, and
/// `EDataFlow`'s `eRender` (0) and `eCapture` (1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    Render,
    Capture,
}

impl Flow {
    /// Operation 114's direction (0 playback, 1 capture).
    pub fn from_direction(d: u32) -> Option<Flow> {
        match d {
            0 => Some(Flow::Render),
            1 => Some(Flow::Capture),
            _ => None,
        }
    }

    /// The `EDataFlow` value, which is also operation 114's direction.
    pub fn edataflow(self) -> u32 {
        match self {
            Flow::Render => E_RENDER,
            Flow::Capture => E_CAPTURE,
        }
    }
}

/// `EDataFlow`.
pub const E_RENDER: u32 = 0;
pub const E_CAPTURE: u32 = 1;
pub const E_ALL: u32 = 2;

/// `ERole`: `eConsole`, `eMultimedia`, `eCommunications`, the order in
/// which a default change calls `OnDefaultDeviceChanged` (D481).
pub const ROLES: [u32; 3] = [0, 1, 2];

/// `DEVICE_STATE_XXX` (Microsoft Learn, "DEVICE_STATE_XXX Constants").
pub const DEVICE_STATE_ACTIVE: u32 = 0x1;
pub const DEVICE_STATE_DISABLED: u32 = 0x2;
pub const DEVICE_STATE_NOTPRESENT: u32 = 0x4;
pub const DEVICE_STATE_UNPLUGGED: u32 = 0x8;
pub const DEVICE_STATEMASK_ALL: u32 = 0xF;

/// The state of an endpoint whose operation 114 record says `table_state`
/// (0 active, 1 absent): active, or not present (D480 item 2). minwine
/// never reports disabled or unplugged.
pub fn state_of(table_state: u32) -> u32 {
    if table_state == 0 { DEVICE_STATE_ACTIVE } else { DEVICE_STATE_NOTPRESENT }
}

/// Which endpoints `EnumAudioEndpoints` puts in its collection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Filter {
    render: bool,
    capture: bool,
    mask: u32,
}

impl Filter {
    /// Does an endpoint of `flow` in device state `state` belong?
    pub fn admits(&self, flow: Flow, state: u32) -> bool {
        let f = match flow {
            Flow::Render => self.render,
            Flow::Capture => self.capture,
        };
        f && self.mask & state != 0
    }
}

/// `EnumAudioEndpoints(dataFlow, dwStateMask, ...)`'s arguments: a flow
/// other than eRender, eCapture and eAll, a mask with bits outside
/// `DEVICE_STATEMASK_ALL`, or a mask of 0 is `E_INVALIDARG` ("out of
/// range"; the mask of 0 is Windows' answer in native runs r1 and r2,
/// `enum-*-zero`, D507).
pub fn enum_args(flow: u32, mask: u32) -> Result<Filter, u32> {
    if mask == 0 || mask & !DEVICE_STATEMASK_ALL != 0 {
        return Err(hr::E_INVALIDARG);
    }
    let (render, capture) = match flow {
        E_RENDER => (true, false),
        E_CAPTURE => (false, true),
        E_ALL => (true, true),
        _ => return Err(hr::E_INVALIDARG),
    };
    Ok(Filter { render, capture, mask })
}

/// `GetDefaultAudioEndpoint(dataFlow, role, ...)`'s arguments: eRender or
/// eCapture (eAll too is refused, native runs r1 and r2 `default-all-*`)
/// and one of the three roles; else `E_INVALIDARG`. The role is checked
/// first: see [`default_role`].
pub fn default_args(flow: u32, role: u32) -> Result<Flow, u32> {
    default_role(role)?;
    Flow::from_direction(flow).ok_or(hr::E_INVALIDARG)
}

/// The role's own check, made before `*ppEndpoint` is written: Windows
/// leaves the out-pointer untouched for a role out of range, and writes
/// NULL for every other failure (native runs r1 and r2
/// `default-*-bad3 0x80070057 untouched`, D507).
pub fn default_role(role: u32) -> Result<(), u32> {
    if ROLES.contains(&role) { Ok(()) } else { Err(hr::E_INVALIDARG) }
}

/// `IMMDeviceCollection::Item(nDevice, ...)` on a collection of `count`:
/// "not a valid device number" is `E_INVALIDARG`.
pub fn item(n: u32, count: u32) -> Result<usize, u32> {
    if n < count { Ok(n as usize) } else { Err(hr::E_INVALIDARG) }
}

/// What `IMMDevice::Activate` does with an interface (D480 item 6, D483
/// item 1, D489 item 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activation {
    /// IAudioClient, IAudioClient2 or IAudioClient3: a new audio client
    /// (D483), one object for the three.
    Client,
    /// IAudioSessionManager or IAudioSessionManager2: a new session manager
    /// (D489 item 8), one object for the two.
    SessionManager,
    /// Left out by D477 item 1: `E_NOINTERFACE`.
    LeftOut,
    /// Any other interface: `E_NOINTERFACE` ("The object does not support
    /// the requested interface type").
    Unknown,
}

/// The interfaces `Activate` is asked for, and what it does with each.
pub fn activation(iid: &Guid) -> Activation {
    const CLIENT: [Guid; 3] = [guid::IID_IAUDIOCLIENT, guid::IID_IAUDIOCLIENT2, guid::IID_IAUDIOCLIENT3];
    const MANAGER: [Guid; 2] = [guid::IID_IAUDIOSESSIONMANAGER, guid::IID_IAUDIOSESSIONMANAGER2];
    const LEFT_OUT: [Guid; 3] =
        [guid::IID_IAUDIOENDPOINTVOLUME, guid::IID_IAUDIOMETERINFORMATION, guid::IID_IDEVICETOPOLOGY];
    if CLIENT.contains(iid) {
        Activation::Client
    } else if MANAGER.contains(iid) {
        Activation::SessionManager
    } else if LEFT_OUT.contains(iid) {
        Activation::LeftOut
    } else {
        Activation::Unknown
    }
}

/// `Activate`'s answer for an interface on an endpoint in `state`, before
/// any object exists: an endpoint that is not active is
/// `AUDCLNT_E_DEVICE_INVALIDATED`; a client or a session manager is `S_OK`
/// (the DLL then makes it); every interface the DLL does not provide is
/// `E_NOINTERFACE`.
pub fn activate(state: u32, what: Activation) -> u32 {
    if state != DEVICE_STATE_ACTIVE {
        return hr::AUDCLNT_E_DEVICE_INVALIDATED;
    }
    match what {
        Activation::Client | Activation::SessionManager => hr::S_OK,
        Activation::LeftOut | Activation::Unknown => hr::E_NOINTERFACE,
    }
}
