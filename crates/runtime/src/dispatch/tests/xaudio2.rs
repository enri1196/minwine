//! M9 Task 34 (D550, D554): window-bridge operation 115, XAUDIO2, through
//! the gate's decoding, on a thread that is not an engine's: the tables'
//! ids, the checks made before FAudio is called, and the selectors only the
//! engine's own thread may use. The pass and the callbacks need the
//! facade's engine thread and are the `m9_xaudio2` case's.
use super::*;
use ::xaudio2::hr::{E_NOTIMPL, S_OK, XAUDIO2_E_INVALID_CALL};
use guest_mem::GuestPtr;
use nt_types::window::{self as op, WindowCall, WindowResult, xaudio2 as sel};

/// The bridge's HRESULT and high half.
fn x(t: &T, args: &[u64]) -> (u32, u32) {
    let at = t.page + 0x400;
    let out = t.page + 0x500;
    let mut call = WindowCall::default();
    call.args[..args.len()].copy_from_slice(args);
    t.mem.write_pod(GuestPtr::new(at), &call).unwrap();
    assert_eq!(t.status(RawCall::new(Sysno::MinwineWindow, &[u64::from(op::XAUDIO2), at, out])), NtStatus::SUCCESS);
    let r = t.mem.read_pod(GuestPtr::<WindowResult>::new(out)).unwrap();
    assert_eq!(r.error, 0, "no Win32 error");
    (r.value as u32, (r.value >> 32) as u32)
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

/// D560: effects through the gate on a voice of an engine without a pass:
/// creation, chains and their refusals, parameters with their sizes, the
/// effect's life after the program's release, and X3DAudio.
#[test]
fn task_34_xaudio2_effects_and_x3daudio() {
    use ::xaudio2::effect::Kind;
    let t = T::new("window-task34-xaudio2-fx");
    assert_eq!(x(&t, &[sel::EFFECT_CREATE, 99, 0, 0]).0, XAUDIO2_E_INVALID_CALL, "no such kind");
    let (h, meter) = x(&t, &[sel::EFFECT_CREATE, Kind::VolumeMeter.code(), 0, 0]);
    assert_eq!(h, S_OK);
    let (_, reverb) = x(&t, &[sel::EFFECT_CREATE, Kind::Reverb.code(), 0, 0]);
    let (_, echo) = x(&t, &[sel::EFFECT_CREATE, Kind::Echo.code(), 0, 0]);
    let (m, r, ec) = (u64::from(meter), u64::from(reverb), u64::from(echo));
    // The 2.9 reverb's parameters: 57 bytes, FAudio's 53 and the late field.
    let p = t.page + 0x900;
    assert_eq!(x(&t, &[sel::EFFECT_PARAMS_GET, r, p, 128]).0, S_OK);
    let mut params = [0u8; 57];
    t.mem.read(p, &mut params).unwrap();
    assert_eq!(f32::from_le_bytes(params[0..4].try_into().unwrap()), 100.0, "the default WetDryMix");
    params[53] = 1;
    t.mem.write(p, &params).unwrap();
    assert_eq!(x(&t, &[sel::EFFECT_PARAMS_SET, r, p, 0]).0, XAUDIO2_E_INVALID_CALL, "none");
    // D561: a shorter block is laid over the current parameters (r4).
    assert_eq!(x(&t, &[sel::EFFECT_PARAMS_SET, r, p, 56]).0, S_OK);
    assert_eq!(x(&t, &[sel::EFFECT_PARAMS_SET, r, p, 57]).0, S_OK);
    t.mem.write(p, &[0u8; 57]).unwrap();
    assert_eq!(x(&t, &[sel::EFFECT_PARAMS_GET, r, p, 57]).0, S_OK);
    assert_eq!(t.mem.read_u32(p + 53).unwrap(), 1, "DisableLateField as set");
    assert_eq!(x(&t, &[sel::EFFECT_PARAMS_GET, r, p, 0]).0, XAUDIO2_E_INVALID_CALL);
    // D561: out of range is taken and clamped (r4 `reverb-set-range`).
    t.mem.write(p + 4, &301u32.to_le_bytes()).unwrap();
    assert_eq!(x(&t, &[sel::EFFECT_PARAMS_SET, r, p, 57]).0, S_OK);
    assert_eq!(x(&t, &[sel::EFFECT_PARAMS_GET, r, p, 57]).0, S_OK);
    assert_eq!(t.mem.read_u32(p + 4).unwrap(), 300, "ReflectionsDelay clamped");
    // D563: a longer block is taken, its first 57 bytes (r5
    // `followup-echo-set-13`); last, since without a pass FAudio's
    // GetParameters answers one of its three blocks by the count of sets.
    assert_eq!(x(&t, &[sel::EFFECT_PARAMS_SET, r, p, 58]).0, S_OK, "longer than the effect's");
    // An engine and a mastering voice (no pass needed to make them).
    let (_, engine) = x(&t, &[sel::ENGINE_CREATE, 0, 0xFFFF_FFFF, 0x1000]);
    let e = u64::from(engine);
    let (h, master) = x(&t, &[sel::MASTER_CREATE, e, 2, 48000, 0, t.page + 0xA00]);
    assert_eq!(h, S_OK);
    // A submix with [echo 2, meter 2].
    let chain = t.page + 0xB00;
    let triples = |list: &[(u64, u64, u64)]| {
        let mut b = Vec::new();
        for &(id, on, out) in list {
            for v in [id, on, out] {
                b.extend_from_slice(&v.to_le_bytes());
            }
        }
        t.mem.write(chain, &b).unwrap();
    };
    triples(&[(ec, 1, 2), (m, 1, 3)]);
    let sub = [sel::SUBMIX_CREATE, e, 2, 48000, 0, 0, 0, sel::SENDS_DEFAULT, chain, 2];
    assert_eq!(x(&t, &sub).0, XAUDIO2_E_INVALID_CALL, "the meter keeps the channel count");
    triples(&[(ec, 1, 2), (m, 1, 2)]);
    let (h, submix) = x(&t, &sub);
    assert_eq!(h, S_OK);
    let s = u64::from(submix);
    assert_eq!(x(&t, &[sel::EFFECT_USES, m]), (S_OK, 1));
    assert_eq!(x(&t, &sub).0, XAUDIO2_E_INVALID_CALL, "an effect in one chain at a time");
    assert_eq!(x(&t, &[sel::EFFECT_STATE, s, 1]), (S_OK, 1));
    assert_eq!(x(&t, &[sel::EFFECT_STATE, s, 2]).0, XAUDIO2_E_INVALID_CALL);
    assert_eq!(x(&t, &[sel::EFFECT_ENABLE, s, 2, 1, 0]).0, XAUDIO2_E_INVALID_CALL, "r1 enable-1");
    assert_eq!(x(&t, &[sel::EFFECT_ENABLE, s, 1, 0, 0]).0, S_OK);
    // D561: the state in effect changes at the next pass (none here).
    assert_eq!(x(&t, &[sel::EFFECT_STATE, s, 1]), (S_OK, 1));
    // The meter's levels: the channel count must be the meter's.
    let levels = t.page + 0xC00;
    let mut l = Vec::new();
    l.extend_from_slice(&(t.page + 0xC40).to_le_bytes());
    l.extend_from_slice(&(t.page + 0xC80).to_le_bytes());
    l.extend_from_slice(&1u32.to_le_bytes());
    t.mem.write(levels, &l).unwrap();
    // D561: another channel count is answered (r4); fewer than the meter's
    // are written as asked.
    t.mem.write(t.page + 0xC40, &[0xFF; 8]).unwrap();
    assert_eq!(x(&t, &[sel::EFFECT_GET, s, 1, levels, 20]).0, S_OK, "one channel of two");
    assert_eq!(t.mem.read_u32(t.page + 0xC40).unwrap(), 0, "one level written");
    assert_eq!(t.mem.read_u32(t.page + 0xC44).unwrap(), u32::MAX, "and only one");
    // D563: more than the meter's two: that many, the third 0 (r5
    // `followup-meter-2ch`).
    t.mem.write(levels + 16, &3u32.to_le_bytes()).unwrap();
    t.mem.write(t.page + 0xC40, &[0xFF; 16]).unwrap();
    assert_eq!(x(&t, &[sel::EFFECT_GET, s, 1, levels, 20]).0, S_OK, "three channels of two");
    assert_eq!(t.mem.read_u32(t.page + 0xC48).unwrap(), 0, "the third level 0");
    assert_eq!(t.mem.read_u32(t.page + 0xC4C).unwrap(), u32::MAX, "and no fourth");
    t.mem.write(levels + 16, &0u32.to_le_bytes()).unwrap();
    assert_eq!(x(&t, &[sel::EFFECT_GET, s, 1, levels, 20]).0, XAUDIO2_E_INVALID_CALL, "none");
    t.mem.write(levels + 16, &2u32.to_le_bytes()).unwrap();
    assert_eq!(x(&t, &[sel::EFFECT_GET, s, 1, levels, 19]).0, S_OK, "short: nothing written (r4, D561)");
    assert_eq!(x(&t, &[sel::EFFECT_GET, s, 1, levels, 20]).0, S_OK);
    assert_eq!(x(&t, &[sel::EFFECT_SET, s, 1, levels, 20, 0]).0, XAUDIO2_E_INVALID_CALL, "nothing to set");
    let echo_params = t.page + 0xD00;
    assert_eq!(x(&t, &[sel::EFFECT_GET, s, 0, echo_params, 12]).0, S_OK);
    assert_eq!(x(&t, &[sel::EFFECT_SET, s, 0, echo_params, 12, 0]).0, S_OK);
    assert_eq!(x(&t, &[sel::EFFECT_SET, s, 0, echo_params, 12, u64::from(u32::MAX)]).0, XAUDIO2_E_INVALID_CALL);
    // The program releases the meter: it lives on in the chain.
    assert_eq!(x(&t, &[sel::EFFECT_RELEASE, m]), (S_OK, 1));
    assert_eq!(x(&t, &[sel::EFFECT_GET, s, 1, levels, 20]).0, S_OK);
    // SetEffectChain may not change the output channels; NULL frees both.
    triples(&[(r, 1, 6)]);
    assert_eq!(x(&t, &[sel::CHAIN, s, chain, 1]).0, XAUDIO2_E_INVALID_CALL);
    assert_eq!(x(&t, &[sel::CHAIN, s, 0, 0]).0, S_OK);
    assert_eq!(x(&t, &[sel::EFFECT_USES, m]).0, XAUDIO2_E_INVALID_CALL, "released and unchained: gone");
    assert_eq!(x(&t, &[sel::EFFECT_USES, ec]), (S_OK, 0));
    // The mastering voice keeps its channel count.
    triples(&[(r, 1, 2)]);
    assert_eq!(x(&t, &[sel::CHAIN, u64::from(master), chain, 1]).0, S_OK);
    assert_eq!(x(&t, &[sel::EFFECT_USES, r]), (S_OK, 1));
    assert_eq!(x(&t, &[sel::VOICE_DESTROY, s]).0, S_OK);
    assert_eq!(x(&t, &[sel::ENGINE_RELEASE, e]).0, S_OK);
    assert_eq!(x(&t, &[sel::EFFECT_USES, r]), (S_OK, 0), "the engine took its voices");
    for v in [r, ec] {
        assert_eq!(x(&t, &[sel::EFFECT_RELEASE, v]), (S_OK, 0));
    }
    // X3DAudio: r1's handle, and mask 0 as one channel.
    let handle = t.page + 0xE00;
    assert_eq!(x(&t, &[sel::X3D_INIT, 3, u64::from(343.5f32.to_bits()), handle]).0, S_OK);
    let mut hb = [0u8; 20];
    t.mem.read(handle, &mut hb).unwrap();
    assert_eq!(&hb[..12], &[3, 0, 0, 0, 2, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF]);
    assert_eq!(x(&t, &[sel::X3D_INIT, 0, u64::from(343.5f32.to_bits()), handle + 0x40]).0, S_OK);
    assert_eq!(t.mem.read_u32(handle + 0x44).unwrap(), 1, "r1 x3d-init-mask-0");
    // A calculation whose DSP counts do not match: nothing written.
    let (listener, emitter, dsp) = (t.page + 0xE80, t.page + 0xF00, t.page + 0x1000);
    let mut lb = vec![0u8; 56];
    lb[8..12].copy_from_slice(&1f32.to_le_bytes());
    lb[16..20].copy_from_slice(&1f32.to_le_bytes());
    t.mem.write(listener, &lb).unwrap();
    let mut eb = vec![0u8; 128];
    eb[16..20].copy_from_slice(&1f32.to_le_bytes());
    eb[24..28].copy_from_slice(&1f32.to_le_bytes());
    eb[32..36].copy_from_slice(&1f32.to_le_bytes());
    eb[40..44].copy_from_slice(&1f32.to_le_bytes());
    eb[64..68].copy_from_slice(&1u32.to_le_bytes());
    eb[120..124].copy_from_slice(&1f32.to_le_bytes());
    eb[124..128].copy_from_slice(&1f32.to_le_bytes());
    t.mem.write(emitter, &eb).unwrap();
    let mut db = vec![0u8; 56];
    db[0..8].copy_from_slice(&(t.page + 0x1100).to_le_bytes());
    db[16..20].copy_from_slice(&1u32.to_le_bytes());
    db[20..24].copy_from_slice(&6u32.to_le_bytes());
    t.mem.write(dsp, &db).unwrap();
    assert_eq!(x(&t, &[sel::X3D_CALC, handle, listener, emitter, 1, dsp]).0, 1, "S_FALSE");
    db[20..24].copy_from_slice(&2u32.to_le_bytes());
    t.mem.write(dsp, &db).unwrap();
    assert_eq!(x(&t, &[sel::X3D_CALC, handle, listener, emitter, 0x1 | 0x40, dsp]).0, S_OK);
    let mut out = [0u8; 8];
    t.mem.read(t.page + 0x1100, &mut out).unwrap();
    let (l0, r0) =
        (f32::from_le_bytes(out[0..4].try_into().unwrap()), f32::from_le_bytes(out[4..8].try_into().unwrap()));
    assert!(l0 > 0.0 && r0 > l0, "an emitter on the right: {l0} {r0}");
}

/// D552 item 4, D561: the tables under churn (voices made and destroyed,
/// send targets destroyed while sent to, engines made and released), and
/// the voice answers native run r3 settled (levels beyond ±2^24 and NaN
/// taken and read back, NaN ratios taken, Windows' 5.1-to-stereo default
/// matrix, the mastering voice's GetChannelVolumes writing nothing, the
/// filter in effect of a voice no pass processed).
#[test]
fn task_34_xaudio2_churn_and_r3_answers() {
    let t = T::new("window-task34-xaudio2-churn");
    let fmt = |at: u64, channels: u16| {
        let mut pcm = [0u8; 18];
        pcm[0] = 1;
        pcm[2..4].copy_from_slice(&channels.to_le_bytes());
        pcm[4..8].copy_from_slice(&48000u32.to_le_bytes());
        pcm[8..12].copy_from_slice(&(96000u32 * u32::from(channels)).to_le_bytes());
        pcm[12..14].copy_from_slice(&(2 * channels).to_le_bytes());
        pcm[14] = 16;
        t.mem.write(at, &pcm).unwrap();
    };
    let (mono, six) = (t.page + 0x600, t.page + 0x640);
    fmt(mono, 1);
    fmt(six, 6);
    let two = u64::from(2.0f32.to_bits());
    for round in 0..5u64 {
        let (h, engine) = x(&t, &[sel::ENGINE_CREATE, 0, 0xFFFF_FFFF, 0x1000]);
        assert_eq!(h, S_OK);
        let e = u64::from(engine);
        assert_eq!(x(&t, &[sel::MASTER_CREATE, e, 2, 48000, 0, t.page + 0xA00]).0, S_OK);
        let mut first = None;
        for i in 0..200u64 {
            let (h, sub) = x(&t, &[sel::SUBMIX_CREATE, e, 2, 48000, 0, 0, 0, sel::SENDS_DEFAULT]);
            assert_eq!(h, S_OK);
            let sends = t.page + 0x680;
            let mut b = Vec::new();
            b.extend_from_slice(&u64::from(sub).to_le_bytes());
            b.extend_from_slice(&0u64.to_le_bytes());
            t.mem.write(sends, &b).unwrap();
            let (h, v) = x(&t, &[sel::SOURCE_CREATE, e, mono, 18, 0, two, 0, sends, 1]);
            assert_eq!(h, S_OK, "round {round} cycle {i}");
            first.get_or_insert(v);
            assert_eq!(x(&t, &[sel::VOICE_DESTROY, u64::from(sub)]).0, XAUDIO2_E_INVALID_CALL, "a target stays");
            assert_eq!(x(&t, &[sel::VOICE_DESTROY, u64::from(v)]).0, S_OK);
            assert_eq!(x(&t, &[sel::VOICE_DESTROY, u64::from(sub)]).0, S_OK);
            assert_eq!(x(&t, &[sel::VOICE_DESTROY, u64::from(v)]).0, XAUDIO2_E_INVALID_CALL, "stale");
        }
        let perf = t.page + 0x800;
        assert_eq!(x(&t, &[sel::PERF, e, perf]).0, S_OK);
        assert_eq!(t.mem.read_u32(perf + 44).unwrap(), 0, "no source voice left");
        assert_eq!(x(&t, &[sel::ENGINE_RELEASE, e]).0, S_OK);
        assert!(first.is_some());
    }
    // r3's answers on one engine.
    let (_, engine) = x(&t, &[sel::ENGINE_CREATE, 0, 0xFFFF_FFFF, 0x1000]);
    let e = u64::from(engine);
    let (_, master) = x(&t, &[sel::MASTER_CREATE, e, 2, 48000, 0, t.page + 0xA00]);
    let (h, v6) = x(&t, &[sel::SOURCE_CREATE, e, six, 18, 0, two, 0, 0, sel::SENDS_DEFAULT]);
    assert_eq!(h, S_OK);
    let out = t.page + 0x900;
    let m = u64::from(master);
    assert_eq!(x(&t, &[sel::OUTPUT_MATRIX_GET, u64::from(v6), m, 6, 2, out]).0, S_OK);
    let mut got = [0u8; 48];
    t.mem.read(out, &mut got).unwrap();
    let level = |i: usize| f32::from_le_bytes(got[4 * i..4 * i + 4].try_into().unwrap());
    assert_eq!((level(0), level(1), level(2), level(3), level(4)), (1.0, 0.0, 0.707_946, 0.0, 0.707_946));
    let (h, v) = x(&t, &[sel::SOURCE_CREATE, e, mono, 18, 0x8, two, 0, 0, sel::SENDS_DEFAULT]);
    assert_eq!(h, S_OK, "USEFILTER");
    let v = u64::from(v);
    let levels = t.page + 0x980;
    t.mem.write(levels, &[f32::NAN.to_le_bytes(), 33_554_432f32.to_le_bytes()].concat()).unwrap();
    assert_eq!(x(&t, &[sel::CHANNEL_VOLUMES, v, 1, levels + 4, 0]).0, S_OK, "beyond 2^24");
    assert_eq!(x(&t, &[sel::OUTPUT_MATRIX, v, 0, 1, 2, levels, 0]).0, S_OK, "NaN");
    assert_eq!(x(&t, &[sel::OUTPUT_MATRIX_GET, v, m, 1, 2, out]).0, S_OK);
    assert!(f32::from_le_bytes(t.mem.read_u32(out).unwrap().to_le_bytes()).is_nan(), "read back as set");
    assert_eq!(x(&t, &[sel::FREQ_RATIO, v, u64::from(f32::NAN.to_bits()), 0]).0, S_OK);
    assert_eq!(x(&t, &[sel::FREQ_RATIO_GET, v]), (S_OK, 1.0f32.to_bits()));
    t.mem.write(out, &[0xCC; 8]).unwrap();
    assert_eq!(x(&t, &[sel::CHANNEL_VOLUMES_GET, m, 2, out]).0, XAUDIO2_E_INVALID_CALL);
    assert_eq!(t.mem.read_u32(out).unwrap(), 0xCCCC_CCCC, "the mastering voice's: nothing written");
    let filter = t.page + 0x9C0;
    t.mem.write(filter, &[0u8, 0, 0, 0, 0, 0, 0, 0x3F, 0, 0, 0x80, 0x3F]).unwrap();
    assert_eq!(x(&t, &[sel::FILTER, v, filter, 0]).0, S_OK);
    assert_eq!(x(&t, &[sel::FILTER_GET, v, out]).0, S_OK);
    assert_eq!(t.mem.read_u32(out).unwrap(), 4, "the one-pole default until a pass processes it");
    assert_eq!(x(&t, &[sel::ENGINE_RELEASE, e]).0, S_OK);
}
