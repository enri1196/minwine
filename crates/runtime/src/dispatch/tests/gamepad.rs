//! M9 Task 29 (D453, D454): window-bridge operation 112, GAMEPAD, end to
//! end over a deterministic platform double.
use super::*;
use guest_mem::GuestPtr;
use nt_layer::gamepad as model;
use nt_types::window::{self as op, WindowCall, WindowResult, gamepad as gp};
use platform::{
    gamepad::{Command as G, PadEvent, PadInfo, PadPower, PadState},
    service::{Backend, Owner},
};

fn win(t: &T, args: &[u64]) -> (u64, u32) {
    let at = t.page + 0x400;
    let out = t.page + 0x500;
    let mut call = WindowCall::default();
    call.args[..args.len()].copy_from_slice(args);
    t.mem.write_pod(GuestPtr::new(at), &call).unwrap();
    assert_eq!(t.status(RawCall::new(Sysno::MinwineWindow, &[u64::from(op::GAMEPAD), at, out])), NtStatus::SUCCESS);
    let r = t.mem.read_pod(GuestPtr::<WindowResult>::new(out)).unwrap();
    (r.value, r.error)
}

/// An answer that sets the last error to 0 (D453).
const fn cleared(code: u64) -> (u64, u32) {
    (code | gp::LAST_ERROR_ZERO, 0)
}
/// An answer that leaves the last error alone.
const fn kept(code: u64) -> (u64, u32) {
    (code, 0)
}
const BAD: u64 = 0x10;

/// Every selector's argument checks, sizes and disconnected answers (run
/// r1), with no platform: the gamepad part is unavailable, so every slot
/// reads disconnected.
#[test]
fn task_29_gamepad_operation_checks_its_arguments() {
    let t = T::new("window-task29-gamepad");
    // The render and capture counts: two UINTs.
    let (out, cnt, cnt2) = (t.page + 0x3000, t.page + 0x3800, t.page + 0x3804);
    let fresh = |t: &T| t.mem.write(out, &[0xcc; 64]).unwrap();
    fresh(&t);
    // An unknown selector.
    assert_eq!(win(&t, &[99]), (0, 87));
    for index in 0..4 {
        assert_eq!(win(&t, &[gp::STATE, index, out]), cleared(1167));
        assert_eq!(win(&t, &[gp::STATE_EX, index, out]), cleared(1167));
        assert_eq!(win(&t, &[gp::SET_STATE, index, BAD]), cleared(1167), "never read for an empty slot");
        assert_eq!(win(&t, &[gp::CAPS, index, 0, out]), cleared(1167));
        assert_eq!(win(&t, &[gp::CAPS, index, 1, BAD]), cleared(1167), "never written for an empty slot");
        assert_eq!(win(&t, &[gp::CAPS_EX, index, 1, out]), cleared(1167));
        assert_eq!(win(&t, &[gp::KEYSTROKE, index, out]), cleared(1167));
        assert_eq!(t.mem.read_vec(out, 64).unwrap(), vec![0xcc; 64]);
        assert_eq!(win(&t, &[gp::BATTERY, index, 2, out]), cleared(1167));
        assert_eq!(t.mem.read_vec(out, 4).unwrap(), [0, 0, 0xcc, 0xcc], "battery-N-* 0000cccc");
        fresh(&t);
    }
    assert_eq!(win(&t, &[gp::KEYSTROKE, 255, out]), cleared(4306));
    // The index, the flags and null pointers: 160 with the last error kept
    // (the guest checks them first; the operation refuses them too).
    for index in [4, 255, 256, u64::from(u32::MAX)] {
        assert_eq!(win(&t, &[gp::STATE, index, out]), kept(160));
        assert_eq!(win(&t, &[gp::STATE_EX, index, out]), kept(160));
        assert_eq!(win(&t, &[gp::SET_STATE, index, out]), kept(160));
        assert_eq!(win(&t, &[gp::CAPS, index, 0, out]), kept(160));
        assert_eq!(win(&t, &[gp::CAPS_EX, index, 1, out]), kept(160));
        assert_eq!(win(&t, &[gp::BATTERY, index, 0, out]), kept(160));
        assert_eq!(win(&t, &[gp::AUDIO, index, out, cnt, 0, 0]), kept(160));
    }
    assert_eq!(win(&t, &[gp::KEYSTROKE, 4, out]), kept(160));
    for flags in [2, 4, 0x8000_0000, 0xffff_ffff] {
        assert_eq!(win(&t, &[gp::CAPS, 0, flags, out]), kept(160));
        assert_eq!(win(&t, &[gp::CAPS_EX, 0, flags, out]), kept(160));
    }
    for s in [gp::STATE, gp::STATE_EX, gp::SET_STATE, gp::KEYSTROKE] {
        assert_eq!(win(&t, &[s, 0, 0]), kept(160));
    }
    assert_eq!(win(&t, &[gp::KEYSTROKE, 255, 0]), kept(160));
    assert_eq!(win(&t, &[gp::CAPS, 0, 0, 0]), kept(160));
    assert_eq!(win(&t, &[gp::CAPS_EX, 0, 1, 0]), kept(160));
    assert_eq!(win(&t, &[gp::BATTERY, 0, 0, 0]), kept(160));
    assert_eq!(t.mem.read_vec(out, 64).unwrap(), vec![0xcc; 64]);
    // The battery's own write is guarded: the bridge's bad-pointer answer.
    assert_eq!(win(&t, &[gp::BATTERY, 0, 0, BAD]), (0, 998));
    // Audio (r1 `audio-*`): counts needed for buffers, and one at least.
    t.mem.write_u32(cnt, 300).unwrap();
    t.mem.write_u32(cnt2, 300).unwrap();
    assert_eq!(win(&t, &[gp::AUDIO, 0, out, cnt, out + 32, cnt2]), cleared(1167));
    assert_eq!(win(&t, &[gp::AUDIO, 0, out, cnt, 0, 0]), cleared(1167));
    assert_eq!(win(&t, &[gp::AUDIO, 0, 0, 0, out, cnt2]), cleared(1167));
    assert_eq!(win(&t, &[gp::AUDIO, 0, out, 0, out + 32, 0]), kept(160));
    assert_eq!(win(&t, &[gp::AUDIO, 0, 0, 0, 0, 0]), kept(160));
    assert_eq!(win(&t, &[gp::AUDIO, 0, BAD, 0, 0, 0]), kept(160));
    assert_eq!((t.mem.read_u32(cnt).unwrap(), t.mem.read_u32(cnt2).unwrap()), (300, 300));
    // XInputEnable (r1 `begin-enable`): nothing returned, the last error
    // kept; while disabled nothing is queried (the last error kept), but
    // the audio query is not gated.
    assert_eq!(win(&t, &[gp::ENABLE, 0]), (0, 0));
    assert_eq!(win(&t, &[gp::STATE, 0, out]), kept(1167));
    assert_eq!(win(&t, &[gp::STATE, 4, out]), kept(160));
    assert_eq!(win(&t, &[gp::CAPS, 0, 0, out]), kept(1167));
    assert_eq!(win(&t, &[gp::SET_STATE, 0, out]), kept(1167));
    assert_eq!(win(&t, &[gp::KEYSTROKE, 0, out]), kept(1167));
    assert_eq!(win(&t, &[gp::KEYSTROKE, 255, out]), kept(4306));
    assert_eq!(win(&t, &[gp::BATTERY, 0, 0, out]), kept(1167));
    assert_eq!(win(&t, &[gp::AUDIO, 0, out, cnt, out + 32, cnt2]), cleared(1167));
    // Any nonzero argument enables (`getstate-enable2-0`).
    assert_eq!(win(&t, &[gp::ENABLE, 2]), (0, 0));
    assert_eq!(win(&t, &[gp::STATE, 0, out]), cleared(1167));
    // The operation gives the calling thread no message queue (D454).
    assert!(!lock(&t.rt.windows).queues.has(t.rt.tid()));
    assert_eq!(t.rt.gamepad_start.get(), Some(&false), "no platform: unavailable");
}

type Rumbles = Arc<Mutex<Vec<(u32, u16, u16)>>>;

/// A platform double: the gamepad part starts with pad 7 attached; the
/// test injects records and sees the rumble commands.
struct Pads {
    events: Arc<Mutex<Vec<PadEvent>>>,
    rumbles: Rumbles,
}
impl Backend for Pads {
    fn tid(&self) -> u32 {
        123
    }
    fn initialize_video(&mut self) -> Result<String, String> {
        Err("no video in this test".into())
    }
    fn pump(&mut self) {}
    fn shutdown(&mut self) {}
    fn gamepad(&mut self, c: G) -> Result<Vec<u8>, String> {
        match c {
            G::Start { script } => {
                assert_eq!(script, None, "no test script in unit tests");
                let info = PadInfo {
                    instance: 7,
                    name: "pad".into(),
                    vendor: 0x054c,
                    product: 0x0ce6,
                    version: 0x0100,
                    wireless: false,
                    rumble: true,
                    power: PadPower::Wired,
                    path: None,
                    serial: None,
                };
                self.events.lock().unwrap().push(PadEvent::Added(info, PadState::default()));
                Ok(Vec::new())
            }
            G::Rumble { instance, low, high } => {
                self.rumbles.lock().unwrap().push((instance, low, high));
                Ok(Vec::new())
            }
            G::TestStep => Err("no script".into()),
        }
    }
    fn pad_events(&mut self) -> Vec<PadEvent> {
        std::mem::take(&mut *self.events.lock().unwrap())
    }
    fn pads_open(&self) -> bool {
        true
    }
}

/// Wait (bounded) until `f` holds.
fn until(what: &str, f: impl Fn() -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !f() {
        assert!(std::time::Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The connected answers, packet numbers, keystrokes, XInputEnable,
/// vibration and its stop, and removal, through the platform's records.
#[test]
fn task_29_gamepads_follow_the_platform_records() {
    let t = T::new("window-task29-pads");
    let events: Arc<Mutex<Vec<PadEvent>>> = Arc::default();
    let rumbles: Rumbles = Arc::default();
    let (mut owner, client) = Owner::new(Pads { events: events.clone(), rumbles: rumbles.clone() });
    t.rt.platform.set(client.clone()).unwrap();
    let join = std::thread::spawn(move || owner.run(|| {}));
    let (out, vib, cnt) = (t.page + 0x3000, t.page + 0x3800, t.page + 0x3900);
    let state = |t: &T, s: u64| {
        t.mem.write(out, &[0xcc; 20]).unwrap();
        assert_eq!(win(t, &[s, 0, out]), kept(0));
        let b = t.mem.read_vec(out, 20).unwrap();
        assert_eq!(&b[16..], [0xcc; 4], "16 bytes");
        (u32::from_le_bytes(b[0..4].try_into().unwrap()), u16::from_le_bytes([b[4], b[5]]), b[6])
    };
    // The pad present at start is in slot 0 by the first answer.
    assert_eq!(state(&t, gp::STATE), (1, 0, 0));
    assert_eq!(win(&t, &[gp::STATE, 1, out]), cleared(1167));
    assert_eq!(t.rt.gamepad_start.get(), Some(&true));
    // South and Guide down, the left trigger full: a new packet; GetState
    // hides Guide, ordinal 100 shows it.
    let pressed = PadState { buttons: 1 | 1 << 5, axes: [0, 0, 0, 0, 32767, 0] };
    events.lock().unwrap().push(PadEvent::State(7, pressed));
    until("the pressed state", || state(&t, gp::STATE).0 == 2);
    assert_eq!(state(&t, gp::STATE), (2, model::A, 255));
    assert_eq!(state(&t, gp::STATE_EX), (2, model::A | model::GUIDE, 255));
    // Keystrokes: A and the left trigger went down.
    let key = |t: &T| {
        t.mem.write(out, &[0xcc; 12]).unwrap();
        let r = win(t, &[gp::KEYSTROKE, 255, out]);
        let b = t.mem.read_vec(out, 12).unwrap();
        assert_eq!(&b[8..], [0xcc; 4], "8 bytes");
        (r, u16::from_le_bytes([b[0], b[1]]), u16::from_le_bytes([b[4], b[5]]), b[6])
    };
    assert_eq!(key(&t), (kept(0), model::VK_PAD_A, model::KEYSTROKE_KEYDOWN, 0));
    assert_eq!(key(&t), (kept(0), model::VK_PAD_LTRIGGER, model::KEYSTROKE_KEYDOWN, 0));
    assert_eq!(key(&t).0, cleared(4306));
    // Capabilities: 20 and 32 bytes.
    t.mem.write(out, &[0xcc; 40]).unwrap();
    assert_eq!(win(&t, &[gp::CAPS, 0, 1, out]), kept(0));
    let b = t.mem.read_vec(out, 33).unwrap();
    assert_eq!((b[0], b[1], b[2], b[20]), (1, 1, 1, 0xcc), "a gamepad with force feedback, 20 bytes");
    assert_eq!(win(&t, &[gp::CAPS_EX, 0, 0, out]), kept(0));
    let b = t.mem.read_vec(out, 33).unwrap();
    assert_eq!((&b[20..26], b[32]), (&[0x4c, 0x05, 0xe6, 0x0c, 0x00, 0x01][..], 0xcc), "32 bytes");
    // The battery of a wired pad; the audio query.
    assert_eq!(win(&t, &[gp::BATTERY, 0, 0, out]), kept(0));
    assert_eq!(t.mem.read_vec(out, 2).unwrap(), [model::BATTERY_TYPE_WIRED, model::BATTERY_LEVEL_FULL]);
    t.mem.write_u32(cnt, 300).unwrap();
    assert_eq!(win(&t, &[gp::AUDIO, 0, out, cnt, 0, 0]), kept(0));
    assert_eq!(t.mem.read_u32(cnt).unwrap(), 0);
    // A connected slot's bad buffers are the bridge's bad-pointer answer.
    assert_eq!(win(&t, &[gp::STATE, 0, BAD]), (0, 998));
    assert_eq!(win(&t, &[gp::SET_STATE, 0, BAD]), (0, 998));
    assert_eq!(win(&t, &[gp::KEYSTROKE, 0, BAD]), cleared(4306), "nothing to write");
    // XInputSetState reaches the pad; XInputEnable(FALSE) stops it and
    // gives neutral data with the packet kept; TRUE sends it again.
    t.mem.write(vib, &[0x34, 0x12, 0x78, 0x56]).unwrap();
    assert_eq!(win(&t, &[gp::SET_STATE, 0, vib]), kept(0));
    until("the rumble", || rumbles.lock().unwrap().last() == Some(&(7, 0x1234, 0x5678)));
    assert_eq!(win(&t, &[gp::ENABLE, 0]), (0, 0));
    until("the stop", || rumbles.lock().unwrap().last() == Some(&(7, 0, 0)));
    assert_eq!(state(&t, gp::STATE_EX), (2, 0, 0));
    assert_eq!(win(&t, &[gp::ENABLE, 1]), (0, 0));
    until("the rumble again", || rumbles.lock().unwrap().last() == Some(&(7, 0x1234, 0x5678)));
    assert_eq!(state(&t, gp::STATE), (2, model::A, 255));
    // The process's end stops the running vibration first.
    let before = rumbles.lock().unwrap().len();
    t.rt.stop_gamepads();
    assert_eq!(rumbles.lock().unwrap()[before..], [(7, 0, 0)]);
    // The pad goes: its slot reads disconnected again.
    events.lock().unwrap().push(PadEvent::Removed(7));
    until("the removal", || win(&t, &[gp::STATE, 0, out]) == cleared(1167));
    assert!(!lock(&t.rt.windows).queues.has(t.rt.tid()));
    client.stop();
    join.join().unwrap();
}
