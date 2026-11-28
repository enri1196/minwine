//! Host tests of ActivateAudioInterfaceAsync's logic (D493, D494).

extern crate std;

use std::string::String;
use std::vec::Vec;

use crate::activate::{self, Params, Path, Plan, Refusal, Target};
use crate::device::{self, Flow};
use crate::guid::{self, Guid};
use crate::hr;
use crate::id;

/// `{12345678-9abc-def0-1122-334455667788}`.
const G: Guid = guid::of(0x1234_5678, 0x9ABC, 0xDEF0, [0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88]);
const RENDER_IF: &str = "{E6327CAD-DCEC-4949-AE8A-991E976A79D2}";
const CAPTURE_IF: &str = "{2EEF81BE-33FA-4800-9670-1CD474972C3F}";

fn u(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn path(s: &str) -> Path {
    activate::parse_path(&u(s))
}

fn endpoint_id(flow: Flow) -> String {
    String::from_utf16(&id::format(flow, &G)[..id::UNITS]).unwrap()
}

fn swd(flow: Flow, class: &str) -> String {
    let mut s = String::from("\\\\?\\SWD#MMDEVAPI#");
    s.push_str(&endpoint_id(flow));
    s.push('#');
    s.push_str(class);
    s
}

#[test]
fn the_default_interfaces_follow_in_either_case() {
    assert_eq!(path(RENDER_IF), Path::Default(Flow::Render));
    assert_eq!(path(CAPTURE_IF), Path::Default(Flow::Capture));
    assert_eq!(path(&RENDER_IF.to_lowercase()), Path::Default(Flow::Render));
    assert_eq!(path(&CAPTURE_IF.to_lowercase()), Path::Default(Flow::Capture));
    // StringFromIID's form only: no braces, other GUIDs, trailing text.
    assert_eq!(path(&RENDER_IF[1..37]), Path::Unknown);
    assert_eq!(path("{1CB9AD4C-DBFA-4c32-B178-C2F568A703B2}"), Path::Unknown, "IID_IAudioClient is no device");
    assert_eq!(path(&std::format!("{RENDER_IF} ")), Path::Unknown);
    assert_eq!(path(&RENDER_IF.replace('-', "_")), Path::Unknown);
    assert_eq!(path(&RENDER_IF.replace('E', "G")), Path::Unknown);
}

#[test]
fn an_endpoints_device_interface_path_is_fixed() {
    let render = swd(Flow::Render, &RENDER_IF.to_lowercase());
    assert_eq!(render.encode_utf16().count(), activate::SWD_UNITS);
    assert_eq!(path(&render), Path::Endpoint(Flow::Render, G));
    assert_eq!(path(&swd(Flow::Render, RENDER_IF)), Path::Endpoint(Flow::Render, G), "class in upper case");
    assert_eq!(path(&swd(Flow::Capture, CAPTURE_IF)), Path::Endpoint(Flow::Capture, G));
    assert_eq!(path(&render.replace("SWD#MMDEVAPI", "swd#mmdevapi")), Path::Endpoint(Flow::Render, G));
    // The endpoint ID in upper case, as D480 item 1 parses it.
    let upper_id = render.replacen("12345678-9abc", "12345678-9ABC", 1);
    assert_eq!(path(&upper_id), Path::Endpoint(Flow::Render, G));
}

#[test]
fn other_paths_name_no_device() {
    for bad in [
        String::new(),
        String::from("bogus"),
        endpoint_id(Flow::Render),
        swd(Flow::Render, CAPTURE_IF),
        swd(Flow::Capture, RENDER_IF),
        swd(Flow::Render, "{1CB9AD4C-DBFA-4c32-B178-C2F568A703B2}"),
        swd(Flow::Render, RENDER_IF).replace("\\\\?\\", "\\\\.\\"),
        swd(Flow::Render, RENDER_IF).replace("MMDEVAPI#", "MMDEVAPI_"),
        swd(Flow::Render, RENDER_IF).replacen("}#{", "}_{", 1),
        swd(Flow::Render, RENDER_IF).replace("{0.0.0.00000000}", "{0.0.2.00000000}"),
        std::format!("{}x", swd(Flow::Render, RENDER_IF)),
        swd(Flow::Render, &RENDER_IF[..37]),
        String::from("vad\\process_loopback"),
    ] {
        assert_eq!(path(&bad), Path::Unknown, "{bad:?}");
    }
    assert_eq!(path("VAD\\Process_Loopback"), Path::ProcessLoopback);
    // A string longer than any accepted path, as the DLL hands it over.
    assert_eq!(activate::parse_path(&[u16::from(b'{'); activate::MAX_PATH_UNITS + 1]), Path::Unknown);
}

#[test]
fn the_call_refuses_null_pointers_as_windows() {
    // D507: native runs r1 and r2 `async-null-path`, `async-null-handler`.
    assert_eq!(activate::call_args(true, true, true), Ok(()));
    for i in 0..2 {
        let mut a = [true; 3];
        a[i] = false;
        assert_eq!(activate::call_args(a[0], a[1], a[2]), Err(hr::E_INVALIDARG), "{i}");
        // The path and the handler come before the operation pointer.
        assert_eq!(activate::call_args(a[0], a[1], false), Err(hr::E_INVALIDARG), "{i}");
    }
    // D512: run r3 `async-null-operation 0x80004003`.
    assert_eq!(activate::call_args(true, true, false), Err(hr::E_POINTER));
}

#[test]
fn a_blob_with_a_size_and_no_data_is_refused_at_the_call() {
    // D512: run r3's `m9_wasapi_activate`, `params the call S_OK got 0x80030057`.
    let blob = |size, data| Params::Variant { vt: activate::VT_BLOB, size, data, kind: 0 };
    assert_eq!(activate::copy_params(blob(12, false)), Err(hr::STG_E_INVALIDPARAMETER));
    assert_eq!(activate::copy_params(blob(1, false)), Err(hr::STG_E_INVALIDPARAMETER));
    assert_eq!(hr::STG_E_INVALIDPARAMETER, 0x8003_0057);
    // An empty blob, a blob with data, other types and no parameters copy.
    assert_eq!(activate::copy_params(blob(0, false)), Ok(()));
    assert_eq!(activate::copy_params(blob(8, true)), Ok(()));
    assert_eq!(activate::copy_params(Params::None), Ok(()));
    for vt in [activate::VT_EMPTY, activate::VT_I4] {
        assert_eq!(activate::copy_params(Params::Variant { vt, size: 12, data: false, kind: 0 }), Ok(()), "{vt}");
    }
}

#[test]
fn a_handler_must_be_agile() {
    // D507: `async-render-default-not-agile-call 0x8000000e`.
    assert_eq!(activate::agile(true, false), Ok(()));
    assert_eq!(activate::agile(false, true), Ok(()));
    assert_eq!(activate::agile(true, true), Ok(()));
    assert_eq!(activate::agile(false, false), Err(hr::E_ILLEGAL_METHOD_CALL));
}

#[test]
fn the_parameters_are_none_empty_or_default_activation() {
    let blob = |size, data, kind| Params::Variant { vt: activate::VT_BLOB, size, data, kind };
    let inval = Err(Refusal { hr: hr::E_INVALIDARG, loopback: false });
    assert_eq!(activate::params(Params::None), Ok(()));
    assert_eq!(activate::params(Params::Variant { vt: activate::VT_EMPTY, size: 0, data: false, kind: 0 }), Ok(()));
    assert_eq!(activate::params(blob(12, true, activate::ACTIVATION_TYPE_DEFAULT)), Ok(()));
    assert_eq!(
        activate::params(blob(12, true, activate::ACTIVATION_TYPE_PROCESS_LOOPBACK)),
        Err(Refusal { hr: hr::E_INVALIDARG, loopback: true })
    );
    assert_eq!(activate::params(blob(12, true, 2)), inval, "an unknown type");
    assert_eq!(activate::params(blob(12, true, u32::MAX)), inval);
    assert_eq!(activate::params(blob(8, true, 0)), inval, "a short blob");
    assert_eq!(activate::params(blob(16, true, 0)), inval, "a long blob");
    assert_eq!(activate::params(blob(12, false, 0)), inval, "no data");
    assert_eq!(activate::params(Params::Variant { vt: activate::VT_I4, size: 0, data: false, kind: 0 }), inval);
    assert_eq!(activate::params(Params::Variant { vt: 0xFFFF, size: 12, data: true, kind: 0 }), inval);
}

#[test]
fn the_plan_takes_the_path_then_the_interface_and_keeps_the_parameters_for_later() {
    let ok = Params::None;
    let bad = Params::Variant { vt: activate::VT_I4, size: 0, data: false, kind: 0 };
    let loopback = Params::Variant {
        vt: activate::VT_BLOB,
        size: activate::ACTIVATION_PARAMS_SIZE,
        data: true,
        kind: activate::ACTIVATION_TYPE_PROCESS_LOOPBACK,
    };
    let no = |h| Err(Refusal { hr: h, loopback: false });
    for iid in [guid::IID_IAUDIOCLIENT, guid::IID_IAUDIOCLIENT2, guid::IID_IAUDIOCLIENT3] {
        assert_eq!(
            activate::plan(Path::Default(Flow::Render), ok, &iid),
            Ok(Plan { target: Target::Following(Flow::Render), params: Ok(()) })
        );
        assert_eq!(
            activate::plan(Path::Endpoint(Flow::Capture, G), ok, &iid),
            Ok(Plan { target: Target::Fixed(Flow::Capture, G), params: Ok(()) })
        );
    }
    // D507: the other audio interfaces are E_INVALIDARG (r1 and r2
    // `-sessmgr`, `-epvol`).
    for iid in [
        guid::IID_IAUDIOSESSIONMANAGER,
        guid::IID_IAUDIOSESSIONMANAGER2,
        guid::IID_IAUDIOENDPOINTVOLUME,
        guid::IID_IAUDIOMETERINFORMATION,
        guid::IID_IDEVICETOPOLOGY,
    ] {
        assert_eq!(activate::plan(Path::Default(Flow::Render), ok, &iid), no(hr::E_INVALIDARG));
    }
    // D512: any other IID is E_NOINTERFACE (r3's `m9_wasapi_activate`).
    for iid in [guid::IID_IUNKNOWN, G] {
        assert_eq!(activate::plan(Path::Default(Flow::Render), ok, &iid), no(hr::E_NOINTERFACE));
    }
    // The order: the path, then the interface; the parameters wait.
    assert_eq!(activate::plan(Path::Unknown, bad, &G), no(hr::E_FILE_NOT_FOUND));
    assert_eq!(activate::plan(Path::Default(Flow::Render), bad, &G), no(hr::E_NOINTERFACE));
    assert_eq!(activate::plan(Path::Default(Flow::Render), bad, &guid::IID_IAUDIOENDPOINTVOLUME), no(hr::E_INVALIDARG));
    let p = activate::plan(Path::Default(Flow::Render), bad, &guid::IID_IAUDIOCLIENT).unwrap();
    let fin = |h| Err::<(), Refusal>(Refusal { hr: h, loopback: false });
    assert_eq!(p.params, fin(hr::E_INVALIDARG));
    // Without a device the parameters never answer (r1 and r2 `async-params-*`).
    assert_eq!(activate::finish(Err(hr::E_NOTFOUND), p.params), fin(hr::E_NOTFOUND));
    assert_eq!(activate::finish(Ok(()), p.params), fin(hr::E_INVALIDARG));
    assert_eq!(activate::finish(Ok(()), Ok(())), Ok(()));
    let l = activate::plan(Path::Default(Flow::Render), loopback, &guid::IID_IAUDIOCLIENT).unwrap();
    assert_eq!(activate::finish(Err(hr::E_NOTFOUND), l.params), fin(hr::E_NOTFOUND));
    assert_eq!(activate::finish(Ok(()), l.params), Err(Refusal { hr: hr::E_INVALIDARG, loopback: true }));
    // The process-loopback device: E_INVALIDARG without its parameters, and
    // left out (logged) with them.
    assert_eq!(activate::plan(Path::ProcessLoopback, ok, &guid::IID_IAUDIOCLIENT), no(hr::E_INVALIDARG));
    assert_eq!(
        activate::plan(Path::ProcessLoopback, loopback, &guid::IID_IAUDIOCLIENT),
        Err(Refusal { hr: hr::E_INVALIDARG, loopback: true })
    );
    assert_eq!(hr::E_FILE_NOT_FOUND, 0x8007_0002);
}

#[test]
fn the_device_part_needs_an_active_endpoint() {
    assert_eq!(activate::device_result(Some(device::DEVICE_STATE_ACTIVE)), Ok(()));
    assert_eq!(activate::device_result(None), Err(hr::E_NOTFOUND));
    assert_eq!(activate::device_result(Some(device::DEVICE_STATE_NOTPRESENT)), Err(hr::AUDCLNT_E_DEVICE_INVALIDATED));
}

#[test]
fn get_activate_result_waits_for_the_completion() {
    use activate::{COMPLETE, PENDING};
    // D512: NULL pointers are not answered (they fault in the DLL, run r3
    // `async-getresult-null-*`); only the state is.
    assert_eq!(activate::get_result(PENDING), Err(hr::E_ILLEGAL_METHOD_CALL));
    assert_eq!(activate::get_result(COMPLETE), Ok(()));
    assert_eq!(hr::E_ILLEGAL_METHOD_CALL, 0x8000_000E);
}

#[test]
fn guid_text_parses_in_either_case_and_stops_at_the_brace() {
    let text = u("{e6327cad-dcec-4949-ae8a-991e976a79d2}tail");
    assert_eq!(id::parse_guid(|i| text[i]), Some(guid::DEVINTERFACE_AUDIO_RENDER));
    let upper = u(CAPTURE_IF);
    assert_eq!(id::parse_guid(|i| upper[i]), Some(guid::DEVINTERFACE_AUDIO_CAPTURE));
    // A short string is never read past its end (0 there).
    let short = u("{e6327cad-dcec");
    let furthest = std::cell::Cell::new(0usize);
    let r = id::parse_guid(|i| {
        furthest.set(furthest.get().max(i));
        short.get(i).copied().unwrap_or(0)
    });
    assert_eq!(r, None);
    assert!(furthest.get() <= short.len());
}
