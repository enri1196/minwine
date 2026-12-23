//! M9 Task 31 (D469, D475): window-bridge operation 114, AUDIO, through
//! the gate's decoding, with no platform: the audio part is unavailable.
use super::*;
use guest_mem::GuestPtr;
use nt_types::window::{self as op, WindowCall, WindowResult, audio as au};

/// The bridge's value and Win32 error for operation `operation`.
fn bridge(t: &T, operation: u32, args: &[u64]) -> Result<(u64, u32), NtStatus> {
    let at = t.page + 0x400;
    let out = t.page + 0x500;
    let mut call = WindowCall::default();
    call.args[..args.len()].copy_from_slice(args);
    t.mem.write_pod(GuestPtr::new(at), &call).unwrap();
    match t.status(RawCall::new(Sysno::MinwineWindow, &[u64::from(operation), at, out])) {
        NtStatus::SUCCESS => {
            let r = t.mem.read_pod(GuestPtr::<WindowResult>::new(out)).unwrap();
            Ok((r.value, r.error))
        }
        s => Err(s),
    }
}

fn st(s: NtStatus) -> (u64, u32) {
    (u64::from(s.to_raw()), 0)
}

#[test]
fn task_31_audio_operation_decodes_and_answers_without_a_platform() {
    let t = T::new("window-task31-audio");
    assert_eq!(op::LAST, op::PACE_SWAP, "121 is the last operation (D1089)");
    assert_eq!(bridge(&t, op::LAST + 1, &[]), Err(NtStatus::NOT_IMPLEMENTED));
    // Not a device context: no swapchain, and no error of the bridge's.
    assert_eq!(bridge(&t, op::PACE_SWAP, &[0x1234, op::swap::WAIT]), Ok((0, 0)));
    assert_eq!(bridge(&t, op::PACE_SWAP, &[0x1234, op::swap::PRESENTED]), Ok((0, 0)));
    assert_eq!(bridge(&t, op::PACE_SWAP, &[0, op::swap::OFF]), Ok((1, 0)));
    assert_eq!(bridge(&t, op::PACE_SWAP, &[0, 3]), Ok((0, 0)));
    // sensapi's network operation answers from the host's interfaces: some
    // NETWORK_ALIVE_* flags, or ERROR_NOT_SUPPORTED, never an NT failure.
    match bridge(&t, op::NETWORK, &[nt_types::window::network::ALIVE]) {
        Ok((v, 0)) => assert_eq!(v & !3, 0, "flags {v:#x}"),
        Ok((0, 50)) => {}
        other => panic!("{other:?}"),
    }
    assert_eq!(bridge(&t, op::NETWORK, &[9]), Ok((0, 87)));
    // A stream selector before any start: no stream, and no start.
    assert_eq!(bridge(&t, op::AUDIO, &[au::CLOSE, 1 << 8]), Ok(st(NtStatus::INVALID_HANDLE)));
    assert_eq!(t.rt.audio_start.get(), None, "stream selectors do not start the part");
    // START: no platform service, the restriction; the Win32 error is 0.
    assert_eq!(bridge(&t, op::AUDIO, &[au::START]), Ok(st(NtStatus::DEVICE_NOT_CONNECTED)));
    assert_eq!(t.rt.audio_start.get(), Some(&false));
    assert_eq!(bridge(&t, op::AUDIO, &[au::START]), Ok(st(NtStatus::DEVICE_NOT_CONNECTED)));
    let out = t.page + 0x3000;
    assert_eq!(bridge(&t, op::AUDIO, &[au::ENDPOINTS, out, 0, 64]), Ok((0, 0)));
    assert_eq!(t.mem.read_vec(out, 16).unwrap(), [0; 16], "generation 0, no endpoint");
    assert_eq!(bridge(&t, op::AUDIO, &[au::ENDPOINTS, 0x10, 0, 64]), Ok(st(NtStatus::ACCESS_VIOLATION)));
    let pcm = [au::TAG_PCM, 16, 16, 2, 48000, au::NO_MASK];
    let mut open = vec![au::OPEN, 0, 0];
    open.extend(pcm);
    open.extend([0, 0, out]);
    assert_eq!(bridge(&t, op::AUDIO, &open), Ok(st(NtStatus::NO_SUCH_DEVICE)));
    // An event handle that is no event (no in-process NT layer here).
    assert_eq!(bridge(&t, op::AUDIO, &[au::NOTIFY, 0x1234]), Ok(st(NtStatus::INVALID_HANDLE)));
    assert_eq!(bridge(&t, op::AUDIO, &[77]), Ok(st(NtStatus::NOT_IMPLEMENTED)));
    // The operation gives the calling thread no message queue (D469).
    assert!(!lock(&t.rt.windows).queues.has(t.rt.tid()));
    // The process's end closes every stream (none here) without the
    // platform.
    t.rt.stop_audio();
}

/// M9 Task 32 (D478): selector 14, EVENT, through the gate: a stale id is
/// refused (whatever the handle), and the selector never starts the audio
/// part.
#[test]
fn task_32_audio_event_selector_decodes_and_never_starts_the_part() {
    let t = T::new("window-task32-audio-event");
    assert_eq!(au::EVENT, au::GAIN + 1);
    assert_eq!(bridge(&t, op::AUDIO, &[au::EVENT, 1 << 8, 0x1234]), Ok(st(NtStatus::INVALID_HANDLE)));
    assert_eq!(bridge(&t, op::AUDIO, &[au::EVENT, 0, 0]), Ok(st(NtStatus::INVALID_HANDLE)));
    assert_eq!(t.rt.audio_start.get(), None, "EVENT does not start the part");
    assert_eq!(bridge(&t, op::AUDIO, &[au::START]), Ok(st(NtStatus::DEVICE_NOT_CONNECTED)));
    assert_eq!(bridge(&t, op::AUDIO, &[au::EVENT, 1 << 8, 0]), Ok(st(NtStatus::INVALID_HANDLE)));
    t.rt.stop_audio();
}
