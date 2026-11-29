//! M9 Task 34 (D550, D554): window-bridge operation 115, XAUDIO2, through
//! the gate's decoding, on a thread that is not an engine's: the tables'
//! ids, the checks made before FAudio is called, and the selectors only the
//! engine's own thread may use. The pass and the callbacks need the
//! facade's engine thread and are the `m9_xaudio2` case's.
use super::*;
use ::xaudio2::hr::{E_NOTIMPL, S_OK, XAUDIO2_E_INVALID_CALL};
use nt_types::window::{self as op, xaudio2 as sel};

/// The bridge's HRESULT and high half.
fn x(t: &T, args: &[u64]) -> (u32, u32) {
    let at = t.page + 0x400;
    let out = t.page + 0x500;
    let mut b = [0; 96];
    for (i, v) in args.iter().enumerate() {
        b[i * 8..i * 8 + 8].copy_from_slice(&v.to_le_bytes());
    }
    t.mem.write(at, &b).unwrap();
    assert_eq!(t.status(RawCall::new(Sysno::MinwineWindow, &[u64::from(op::XAUDIO2), at, out])), NtStatus::SUCCESS);
    assert_eq!(t.mem.read_u32(out + 8).unwrap(), 0, "no Win32 error");
    let v = t.mem.read_u64(out).unwrap();
    (v as u32, (v >> 32) as u32)
}

#[test]
fn task_34_xaudio2_operation_checks_ids_and_threads() {
    let t = T::new("window-task34-xaudio2");
    assert_eq!(x(&t, &[99]), (E_NOTIMPL, 0), "an unknown selector");
    // XAudio2Create's flags (D554 item 2) are checked before FAudio.
    assert_eq!(x(&t, &[sel::ENGINE_CREATE, 0x1_0000, 0xFFFF_FFFF, 0x1000]), (XAUDIO2_E_INVALID_CALL, 0));
    let (h, engine) = x(&t, &[sel::ENGINE_CREATE, 0, 0xFFFF_FFFF, 0x1000]);
    assert_eq!(h, S_OK);
    assert_ne!(engine, 0);
    let e = u64::from(engine);
    // No engine thread registered: no pass; no mastering voice: no source.
    assert_eq!(x(&t, &[sel::PASS, e, t.page + 0x2000, 1]).0, XAUDIO2_E_INVALID_CALL);
    let fmt = t.page + 0x600;
    let mut pcm = [0u8; 18];
    pcm[0] = 1;
    pcm[2] = 1;
    pcm[4..8].copy_from_slice(&48000u32.to_le_bytes());
    pcm[8..12].copy_from_slice(&96000u32.to_le_bytes());
    pcm[12] = 2;
    pcm[14] = 16;
    t.mem.write(fmt, &pcm).unwrap();
    let create = [sel::SOURCE_CREATE, e, fmt, 18, 0, u64::from(2.0f32.to_bits()), 0, 0, sel::SENDS_DEFAULT];
    assert_eq!(x(&t, &create).0, XAUDIO2_E_INVALID_CALL, "no mastering voice yet");
    // D558: no submix before a mastering voice; the send list's ids are
    // checked against the engine's voices.
    assert_eq!(x(&t, &[sel::SUBMIX_CREATE, e, 2, 48000, 0, 0, 0, sel::SENDS_DEFAULT]).0, XAUDIO2_E_INVALID_CALL);
    let perf = t.page + 0x800;
    assert_eq!(x(&t, &[sel::PERF, e, perf]).0, S_OK);
    assert_eq!(t.mem.read_u32(perf + 40).unwrap(), 0, "no source voice");
    assert_eq!(x(&t, &[sel::OUTPUT_VOICES, 0x1_0001, 0, 0]).0, XAUDIO2_E_INVALID_CALL, "no such voice");
    assert_eq!(x(&t, &[sel::ENGINE_STOP, e]).0, S_OK);
    assert_eq!(x(&t, &[sel::ENGINE_START, e]).0, S_OK);
    assert_eq!(x(&t, &[sel::COMMIT, e, 0]).0, S_OK);
    assert_eq!(x(&t, &[sel::COMMIT, e, u64::from(u32::MAX)]).0, XAUDIO2_E_INVALID_CALL, "XAUDIO2_INVALID_OPSET");
    assert_eq!(x(&t, &[sel::ENGINE_EVENTS, e, 1]).0, S_OK);
    // Stale and made-up ids.
    assert_eq!(x(&t, &[sel::VOICE_DESTROY, 0x1_0001]).0, XAUDIO2_E_INVALID_CALL);
    assert_eq!(x(&t, &[sel::STATE, 0, t.page + 0x700, 0]).0, XAUDIO2_E_INVALID_CALL);
    assert_eq!(x(&t, &[sel::ENGINE_RELEASE, e]).0, S_OK);
    assert_eq!(x(&t, &[sel::ENGINE_RELEASE, e]).0, XAUDIO2_E_INVALID_CALL, "released");
    assert_eq!(x(&t, &[sel::ENGINE_START, e]).0, XAUDIO2_E_INVALID_CALL, "a stale id");
    let (_, again) = x(&t, &[sel::ENGINE_CREATE, 0, 0, 0x1000]);
    assert_eq!(again & 0xFFFF, engine & 0xFFFF, "the slot is reused");
    assert_ne!(again, engine, "with a new generation");
    assert_eq!(x(&t, &[sel::ENGINE_RELEASE, u64::from(again)]).0, S_OK);
}
