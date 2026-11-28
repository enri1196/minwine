//! ActivateAudioInterfaceAsync (D493) and its following clients (D494):
//! the call's own checks, the device interface paths, the activation
//! parameters, the order of the activation's results and the operation's
//! answers. The DLL copies the path and the PROPVARIANT during the call
//! and asks this module; the completion thread then looks the endpoint up.

use crate::device::{self, Activation, Flow};
use crate::guid::{self, Guid};
use crate::hr;
use crate::id;

/// The longest path the DLL copies, in units without the NUL: longer than
/// any accepted path (an SWD path is [`SWD_UNITS`]), so a longer string is
/// refused whole without being read further.
pub const MAX_PATH_UNITS: usize = 256;

/// `\\?\SWD#MMDEVAPI#`.
const SWD_PREFIX: &[u8; 17] = b"\\\\?\\SWD#MMDEVAPI#";
/// An endpoint's device interface path: the prefix, the endpoint ID, `#`
/// and the interface class.
pub const SWD_UNITS: usize = SWD_PREFIX.len() + id::UNITS + 1 + id::GUID_TEXT;
/// `VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK` (`<mmdeviceapi.h>`).
const PROCESS_LOOPBACK: &[u8] = b"VAD\\Process_Loopback";

/// What a device interface path names (D493 item 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Path {
    /// `DEVINTERFACE_AUDIO_RENDER` or `_CAPTURE` as GUID text: the
    /// default of that flow, a following client (D494).
    Default(Flow),
    /// `\\?\SWD#MMDEVAPI#<endpoint id>#<class>`: that endpoint, a fixed
    /// client.
    Endpoint(Flow, Guid),
    /// `VAD\Process_Loopback`: process-loopback capture, left out.
    ProcessLoopback,
    /// Anything else: no audio device.
    Unknown,
}

/// The flow of a device interface class.
fn class_flow(g: &Guid) -> Option<Flow> {
    if *g == guid::DEVINTERFACE_AUDIO_RENDER {
        Some(Flow::Render)
    } else if *g == guid::DEVINTERFACE_AUDIO_CAPTURE {
        Some(Flow::Capture)
    } else {
        None
    }
}

fn lower(c: u16) -> u16 {
    if (0x41..=0x5A).contains(&c) { c + 0x20 } else { c }
}

/// Classify `units`, the path without its NUL (at most
/// [`MAX_PATH_UNITS`] + 1 units: a longer one is refused).
pub fn parse_path(units: &[u16]) -> Path {
    let at = |i: usize| units.get(i).copied().unwrap_or(0);
    if units.len() == id::GUID_TEXT {
        return id::parse_guid(at).and_then(|g| class_flow(&g)).map_or(Path::Unknown, Path::Default);
    }
    if units.len() == PROCESS_LOOPBACK.len() && units.iter().zip(PROCESS_LOOPBACK).all(|(&u, &b)| u == u16::from(b)) {
        return Path::ProcessLoopback;
    }
    if units.len() != SWD_UNITS || !units.iter().zip(SWD_PREFIX).all(|(&u, &b)| lower(u) == lower(u16::from(b))) {
        return Path::Unknown;
    }
    let p = SWD_PREFIX.len();
    // The endpoint ID ends at the `#`, read as its end.
    let Some((flow, endpoint)) = id::parse(|i| if i < id::UNITS { at(p + i) } else { 0 }) else {
        return Path::Unknown;
    };
    if at(p + id::UNITS) != u16::from(b'#') {
        return Path::Unknown;
    }
    match id::parse_guid(|i| at(p + id::UNITS + 1 + i)).and_then(|g| class_flow(&g)) {
        Some(f) if f == flow => Path::Endpoint(flow, endpoint),
        _ => Path::Unknown,
    }
}

/// The call's own checks (D493 item 2, amended by D507): a NULL path or
/// handler is `E_INVALIDARG` with `*activationOperation` left untouched,
/// as Windows answers them (native runs r1 and r2 `async-null-path`,
/// `async-null-handler`). A NULL operation pointer is `E_POINTER` (D512:
/// run r3 `async-null-operation 0x80004003`, with no reference kept on the
/// handler). The IID is not checked: it is read, and a NULL one faults in
/// the caller, as on Windows (r1 and r2 ended the family with an access
/// violation at `async-null-iid`; r3 `async-null-iid fault 0xc0000005`).
pub fn call_args(path: bool, handler: bool, operation: bool) -> Result<(), u32> {
    if !path || !handler {
        return Err(hr::E_INVALIDARG);
    }
    if operation { Ok(()) } else { Err(hr::E_POINTER) }
}

/// The copy of the activation parameters during the call (D512): a
/// `VT_BLOB` with a size and no data cannot be copied, and the call itself
/// answers `STG_E_INVALIDPARAMETER` (`0x80030057`), with no operation and
/// no completion. Native run r3's `m9_wasapi_activate` got that answer in
/// its params family, from the one case whose blob has no data (the other
/// six cases, the probe's four `async-params-*` among them, were accepted
/// at the call); r4's case-named lines confirm which case it was.
pub fn copy_params(p: Params) -> Result<(), u32> {
    match p {
        Params::Variant { vt: VT_BLOB, size, data: false, .. } if size != 0 => Err(hr::STG_E_INVALIDPARAMETER),
        _ => Ok(()),
    }
}

/// The handler's agility (D507, amends D493 item 3): Windows refuses a
/// handler that answers neither IAgileObject nor IMarshal with
/// `E_ILLEGAL_METHOD_CALL`, no operation and no completion (native runs r1
/// and r2 `async-render-default-not-agile-call 0x8000000e null`, on
/// Windows Server 2025, although the page names that answer only before
/// Windows 10). A handler that answers IAgileObject is taken (the probe's
/// own handlers); one that answers only IMarshal, the page's "aggregating
/// a free-threaded marshaler", is taken too (to check: no run observed it).
pub fn agile(answers_agile: bool, answers_marshal: bool) -> Result<(), u32> {
    if answers_agile || answers_marshal { Ok(()) } else { Err(hr::E_ILLEGAL_METHOD_CALL) }
}

/// `VT_EMPTY`, `VT_I4` and `VT_BLOB` (`<wtypes.h>`).
pub const VT_EMPTY: u16 = 0;
pub const VT_I4: u16 = 3;
pub const VT_BLOB: u16 = 65;
/// `sizeof(AUDIOCLIENT_ACTIVATION_PARAMS)`: the type and the 8-byte union.
pub const ACTIVATION_PARAMS_SIZE: u32 = 12;
/// `AUDIOCLIENT_ACTIVATION_TYPE`.
pub const ACTIVATION_TYPE_DEFAULT: u32 = 0;
pub const ACTIVATION_TYPE_PROCESS_LOOPBACK: u32 = 1;

/// The activation parameters as the DLL copied them: none (NULL), or a
/// PROPVARIANT's `vt`, `blob.cbSize`, whether `blob.pBlobData` is set, and
/// the blob's first u32 (the activation type) when it is a 12-byte blob.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Params {
    None,
    Variant { vt: u16, size: u32, data: bool, kind: u32 },
}

/// A refused activation: its result, and whether it asked for the
/// left-out process loopback (logged once, D493 item 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub hr: u32,
    pub loopback: bool,
}

const fn refused(hr: u32) -> Refusal {
    Refusal { hr, loopback: false }
}

const LOOPBACK: Refusal = Refusal { hr: hr::E_INVALIDARG, loopback: true };

/// D493 item 8: the parameters' answer.
pub fn params(p: Params) -> Result<(), Refusal> {
    match p {
        Params::None | Params::Variant { vt: VT_EMPTY, .. } => Ok(()),
        Params::Variant { vt: VT_BLOB, size: ACTIVATION_PARAMS_SIZE, data: true, kind } => match kind {
            ACTIVATION_TYPE_DEFAULT => Ok(()),
            ACTIVATION_TYPE_PROCESS_LOOPBACK => Err(LOOPBACK),
            _ => Err(refused(hr::E_INVALIDARG)),
        },
        Params::Variant { .. } => Err(refused(hr::E_INVALIDARG)),
    }
}

/// What the completion thread activates, once [`plan`] accepted the
/// request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// A following client on the default of the flow (D494).
    Following(Flow),
    /// A fixed client on the endpoint (D483).
    Fixed(Flow, Guid),
}

/// An accepted request: the target, and the parameters' answer, which
/// counts only once the device is there (D507).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub target: Target,
    pub params: Result<(), Refusal>,
}

/// The order of the results (D507, amends D493 item 9): the path, then the
/// interface, then the device ([`finish`]), then the parameters. Windows
/// answered, with no device (native runs r1 and r2): a path that names no
/// device `HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)` (`async-bogus`,
/// `async-render-default-nobraces`); IAudioSessionManager and
/// IAudioEndpointVolume `E_INVALIDARG` before the device
/// (`async-render-default-sessmgr`, `-epvol`); the parameters, bad or
/// loopback, `E_NOTFOUND`, so after the device (`async-params-*`). The
/// other audio interfaces IMMDevice::Activate knows (the session managers
/// and the left-out ones) are `E_INVALIDARG`; any other IID is
/// `E_NOINTERFACE`, also before the device (D512: run r3's
/// `m9_wasapi_activate`, `interfaces an unknown IID got 0x80004002` with no
/// render endpoint). The process-loopback device without parameters is
/// `E_INVALIDARG` (`async-process-loopback-noparams`); with them Windows
/// activates a client, which D477 item 1 leaves out: `E_INVALIDARG` with
/// the restriction line.
pub fn plan(path: Path, p: Params, iid: &Guid) -> Result<Plan, Refusal> {
    let target = match path {
        Path::Default(f) => Target::Following(f),
        Path::Endpoint(f, g) => Target::Fixed(f, g),
        Path::ProcessLoopback => {
            return Err(match p {
                Params::Variant { vt: VT_BLOB, size: ACTIVATION_PARAMS_SIZE, data: true, kind }
                    if kind == ACTIVATION_TYPE_PROCESS_LOOPBACK =>
                {
                    LOOPBACK
                }
                _ => refused(hr::E_INVALIDARG),
            });
        }
        Path::Unknown => return Err(refused(hr::E_FILE_NOT_FOUND)),
    };
    match device::activation(iid) {
        Activation::Client => {}
        Activation::SessionManager | Activation::LeftOut => return Err(refused(hr::E_INVALIDARG)),
        Activation::Unknown => return Err(refused(hr::E_NOINTERFACE)),
    }
    Ok(Plan { target, params: params(p) })
}

/// The device's part (D493 items 6 and 9): `state` is the default's state
/// (a following target) or the endpoint's (a fixed one), `None` when there
/// is no default or the table lacks the endpoint.
pub fn device_result(state: Option<u32>) -> Result<(), u32> {
    match state {
        None => Err(hr::E_NOTFOUND),
        Some(device::DEVICE_STATE_ACTIVE) => Ok(()),
        Some(_) => Err(hr::AUDCLNT_E_DEVICE_INVALIDATED),
    }
}

/// After [`plan`]: the device's answer, then the parameters' (D507).
pub fn finish(device: Result<(), u32>, params: Result<(), Refusal>) -> Result<(), Refusal> {
    device.map_err(refused)?;
    params
}

/// The operation's states: pending until the completion thread stores the
/// result, complete after (D493 item 4).
pub const PENDING: u32 = 0;
pub const COMPLETE: u32 = 1;

/// `GetActivateResult`'s answer: a pending operation is
/// `E_ILLEGAL_METHOD_CALL`. The DLL writes `*activatedInterface` first
/// (NULL while pending), then, once complete, `*activateResult`; a pending
/// operation leaves the result untouched (native runs r1 and r2
/// `async-render-default-early-get 0x8000000e result-untouched null`,
/// D507). The pointers are not checked: a NULL one faults in the caller,
/// as on Windows, the interface's before the result is written (D512: run
/// r3 `async-getresult-null-result fault 0xc0000005`,
/// `async-getresult-null-interface fault 0xc0000005` with the result
/// `untouched`).
pub fn get_result(state: u32) -> Result<(), u32> {
    if state == COMPLETE { Ok(()) } else { Err(hr::E_ILLEGAL_METHOD_CALL) }
}
