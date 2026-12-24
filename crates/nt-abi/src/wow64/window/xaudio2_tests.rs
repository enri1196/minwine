//! XAudio2's structures (D1185), with hand-written x86 bytes.

use guest_mem::{GuestMemory, GuestPtr};
use nt_types::abi::{
    VoiceState, X3dAudioDistanceCurve, X3dAudioDspSettings, X3dAudioEmitter, X3dAudioListener, Xaudio2Buffer,
};

use super::super::tests::{A, B, answer, call, mem, read_words, words};
use super::*;
use nt_types::window as op;

const GONE: u64 = 0x7000_0000;

#[test]
fn a_buffer_of_36_bytes_is_submitted_whole() {
    let m = mem();
    words(&m, A, &[0x40, 4096, 0x50_0000, 1, 2, 3, 4, 5, 0x9000_0010]);
    let (t, seen) = call(&m, op::XAUDIO2, &[sel::SUBMIT, 7, A]);
    let b: Xaudio2Buffer = m.read_pod(GuestPtr::new(seen[2])).unwrap();
    assert_eq!(({ b.flags }, { b.audio_bytes }, { b.audio_data }), (0x40, 4096, 0x50_0000));
    assert_eq!(({ b.play_begin }, { b.play_length }, { b.loop_begin }), (1, 2, 3));
    assert_eq!(({ b.loop_length }, { b.loop_count }), (4, 5));
    assert_eq!({ b.context }, 0x9000_0010, "a pointer above 2 GiB is not sign-extended");
    assert_eq!(answer(&m, &t, 0, 0).0, NtStatus::SUCCESS);
    // One that cannot be read reaches the handler where it is.
    assert_eq!(call(&m, op::XAUDIO2, &[sel::SUBMIT, 7, GONE]).1[2], GONE);
}

#[test]
fn a_voice_state_is_written_in_16_bytes() {
    let m = mem();
    words(&m, A, &[0xEEEE_EEEE; 6]);
    let (t, seen) = call(&m, op::XAUDIO2, &[sel::STATE, 7, A, 0]);
    let s = VoiceState { current_buffer_context: 0x9000_0010, buffers_queued: 3, samples_played: 0x1_0000_0002 };
    m.write_pod(GuestPtr::new(seen[2]), &s).unwrap();
    assert_eq!(answer(&m, &t, 0, 0).0, NtStatus::SUCCESS);
    assert_eq!(read_words(&m, A, 5), [0x9000_0010, 3, 2, 1, 0xEEEE_EEEE]);
    // Without SamplesPlayed (XAUDIO2_VOICE_NOSAMPLESPLAYED) it stays.
    words(&m, A, &[0xEEEE_EEEE; 6]);
    let (t, seen) = call(&m, op::XAUDIO2, &[sel::STATE, 7, A, 0x100]);
    m.write(seen[2], &[0u8; 12]).unwrap();
    assert_eq!(answer(&m, &t, 0, 0).0, NtStatus::SUCCESS);
    assert_eq!(read_words(&m, A, 5), [0, 0, 0xEEEE_EEEE, 0xEEEE_EEEE, 0xEEEE_EEEE]);
}

#[test]
fn x3daudio_reads_an_emitters_curves_and_writes_the_dsp_settings() {
    let m = mem();
    let f = |x: f32| x.to_bits();
    let (listener, emitter, dsp, curve) = (A, A + 0x100, A + 0x200, A + 0x300);
    words(&m, listener, &[f(0.0), f(0.0), f(1.0), f(0.0), f(1.0), f(0.0), f(1.0), f(2.0), f(3.0), 0, 0, 0, B as u32]);
    let mut e = [0u32; 25];
    // pCone, the vectors, then ChannelCount at 60, pVolumeCurve at 72,
    // pReverbCurve at 88, CurveDistanceScaler at 92, DopplerScaler at 96.
    (e[0], e[3], e[7], e[15]) = (B as u32, f(1.0), f(9.0), 2);
    (e[17], e[18], e[22], e[23], e[24]) = (B as u32 + 64, curve as u32, GONE as u32, f(14.0), f(1.5));
    words(&m, emitter, &e);
    words(&m, curve, &[B as u32 + 128, 2]);
    words(&m, dsp, &[B as u32 + 256, 0, 2, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0xEEEE_EEEE]);
    let (t, seen) = call(&m, op::XAUDIO2, &[sel::X3D_CALC, B, listener, emitter, 1, dsp]);
    let l: X3dAudioListener = m.read_pod(GuestPtr::new(seen[2])).unwrap();
    assert_eq!(({ l.position.y }, { l.cone }), (2.0, B));
    let e: X3dAudioEmitter = m.read_pod(GuestPtr::new(seen[3])).unwrap();
    assert_eq!(({ e.cone }, { e.orient_front.z }, { e.position.x }), (B, 1.0, 9.0));
    assert_eq!(({ e.channel_count }, { e.channel_azimuths }, { e.lfe_curve }), (2, B + 64, 0));
    assert_eq!(({ e.reverb_curve }, { e.curve_distance_scaler }, { e.doppler_scaler }), (GONE, 14.0, 1.5));
    let c: X3dAudioDistanceCurve = m.read_pod(GuestPtr::new(e.volume_curve)).unwrap();
    assert_eq!(({ c.points }, { c.point_count }), (B + 128, 2));
    let mut d: X3dAudioDspSettings = m.read_pod(GuestPtr::new(seen[5])).unwrap();
    assert_eq!(({ d.matrix_coefficients }, { d.src_channel_count }, { d.dst_channel_count }), (B + 256, 2, 6));
    d.doppler_factor = 0.5;
    m.write_pod(GuestPtr::new(seen[5]), &d).unwrap();
    assert_eq!(answer(&m, &t, 0, 0).0, NtStatus::SUCCESS);
    let w = read_words(&m, dsp, 13);
    assert_eq!((w[0], w[2], w[3], w[12]), (B as u32 + 256, 2, 6, 0xEEEE_EEEE));
    assert!(w[4..12].contains(&f(0.5)));
    // The program's emitter and curve are as they were.
    assert_eq!(read_words(&m, curve, 2), [B as u32 + 128, 2]);
}
