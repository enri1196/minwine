use super::*;
use guest_mem::VecMemory;

const OUT: u64 = 0x1000;
/// Not mapped.
const BAD: u64 = 0x10;

fn mem() -> VecMemory {
    let m = VecMemory::new();
    m.map(OUT, 0x1000);
    m.write(OUT, &[0xcc; 0x100]).unwrap();
    m
}

fn pad(key: u32) -> Pad {
    Pad {
        key,
        name: format!("pad {key}"),
        vendor: 0x045e,
        product: 0x028e,
        version: 0x0114,
        wireless: false,
        rumble: true,
        power: Power::Wired,
    }
}

fn input(buttons: u32, axes: [i16; 6]) -> Input {
    Input { buttons, axes }
}

/// Bit of SDL's gamepad button `n`.
fn sdl(n: u32) -> u32 {
    1 << n
}

const SUCCESS: Reply = Reply { code: 0, clear_last_error: false };
const BAD_ARGS: Reply = Reply { code: 160, clear_last_error: false };
const ABSENT: Reply = Reply { code: 1167, clear_last_error: true };
const ABSENT_DISABLED: Reply = Reply { code: 1167, clear_last_error: false };
const EMPTY: Reply = Reply { code: 4306, clear_last_error: true };

fn state(g: &Gamepads, m: &VecMemory, index: u32, ex: bool) -> (u32, XInputGamepad) {
    assert_eq!(g.get_state(m, index, OUT, ex), Ok(SUCCESS));
    let b = m.read_vec(OUT, 16).unwrap();
    let w = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let packet = u32::from_le_bytes(b[0..4].try_into().unwrap());
    (
        packet,
        XInputGamepad {
            buttons: w(4),
            left_trigger: b[6],
            right_trigger: b[7],
            thumb_lx: w(8) as i16,
            thumb_ly: w(10) as i16,
            thumb_rx: w(12) as i16,
            thumb_ry: w(14) as i16,
        },
    )
}

fn key(g: &mut Gamepads, m: &VecMemory, index: u32, now: u64) -> Option<(u16, u16, u8)> {
    m.write(OUT, &[0xcc; 8]).unwrap();
    match g.keystroke(m, index, OUT, now) {
        Ok(SUCCESS) => {
            let b = m.read_vec(OUT, 8).unwrap();
            assert_eq!((b[2], b[3], b[7]), (0, 0, 0), "Unicode and HidCode are 0");
            Some((u16::from_le_bytes([b[0], b[1]]), u16::from_le_bytes([b[4], b[5]]), b[6]))
        }
        Ok(r) => {
            assert_eq!(m.read_vec(OUT, 8).unwrap(), [0xcc; 8], "nothing written");
            assert!(r.code == 4306 || r.code == 1167, "{r:?}");
            None
        }
        Err(e) => panic!("{e:?}"),
    }
}

fn drain(g: &mut Gamepads, m: &VecMemory, index: u32, now: u64) -> Vec<(u16, u16, u8)> {
    std::iter::from_fn(|| key(g, m, index, now)).collect()
}

#[test]
fn the_state_conversion_follows_d453() {
    // Every positional button to its XInput bit.
    for (n, bit) in SDL_BUTTONS.iter().enumerate() {
        assert_eq!(gamepad_of(&input(sdl(n as u32), [0; 6])).buttons, *bit, "SDL button {n}");
    }
    // SDL's extra buttons (misc, paddles, touchpad) are not reported.
    assert_eq!(gamepad_of(&input(0xFFFF_8000, [0; 6])).buttons, 0);
    assert_eq!(gamepad_of(&input(0x7FFF, [0; 6])).buttons, 0xF7FF, "every bit but 0x0800");
    // Y inverted, both endpoints kept, 0 stays 0; X as SDL gives it.
    for (sdl_y, xinput) in [(0, 0), (-32768, 32767), (32767, -32768), (1, -2), (-1, 0), (100, -101)] {
        assert_eq!(thumb_y(sdl_y), xinput, "{sdl_y}");
    }
    let g = gamepad_of(&input(0, [-32768, -32768, 32767, 32767, 0, 32767]));
    assert_eq!((g.thumb_lx, g.thumb_ly, g.thumb_rx, g.thumb_ry), (-32768, 32767, 32767, -32768));
    // Triggers: 0 is 0, 32767 is 255, rounding to nearest; nothing below 0.
    for (v, t) in [(0, 0), (32767, 255), (64, 0), (65, 1), (128, 1), (16384, 128), (-5, 0), (-32768, 0)] {
        assert_eq!(trigger(v), t, "{v}");
    }
    assert_eq!((g.left_trigger, g.right_trigger), (0, 255));
    assert_eq!(
        guest_mem::to_bytes(&XInputGamepad {
            buttons: 0x1234,
            left_trigger: 1,
            right_trigger: 2,
            thumb_lx: -1,
            thumb_ly: 3,
            thumb_rx: 4,
            thumb_ry: 5
        }),
        [0x34, 0x12, 1, 2, 0xff, 0xff, 3, 0, 4, 0, 5, 0]
    );
}

/// Run r1's disconnected and bad-argument rows: 160 leaves the last error
/// alone, 1167 sets it to 0, nothing is written but the battery's two bytes.
#[test]
fn disconnected_and_bad_argument_rows_follow_run_r1() {
    let mut g = Gamepads::default();
    let m = mem();
    for index in 0..4 {
        // getstate-N, getstateex-N, caps-N-0x0/0x1, capsex-1-N, setstate-*.
        assert_eq!(g.get_state(&m, index, OUT, false), Ok(ABSENT));
        assert_eq!(g.get_state(&m, index, OUT, true), Ok(ABSENT));
        assert_eq!(g.capabilities(&m, index, 0, OUT, false), Ok(ABSENT));
        assert_eq!(g.capabilities(&m, index, 1, OUT, true), Ok(ABSENT));
        assert_eq!(g.set_state(&m, index, OUT), Ok(ABSENT));
        // keystroke-N-*: the reserved argument is the guest's to ignore.
        assert_eq!(g.keystroke(&m, index, OUT, 0), Ok(ABSENT));
        assert_eq!(m.read_vec(OUT, 0x100).unwrap(), vec![0xcc; 0x100], "nothing written for {index}");
        // battery-N-*: any device type, DISCONNECTED and EMPTY written.
        for device in [0, 1, 2, 255] {
            assert_eq!(g.battery(&m, index, device, OUT), Ok(ABSENT));
            assert_eq!(m.read_vec(OUT, 4).unwrap(), [0, 0, 0xcc, 0xcc]);
            m.write(OUT, &[0xcc; 2]).unwrap();
        }
    }
    // keystroke-255-*: ERROR_EMPTY, the last error 0.
    assert_eq!(g.keystroke(&m, INDEX_ANY, OUT, 0), Ok(EMPTY));
    for index in [4, 5, 255, 256, u32::MAX] {
        assert_eq!(g.get_state(&m, index, OUT, false), Ok(BAD_ARGS), "getstate-{index}");
        assert_eq!(g.get_state(&m, index, OUT, true), Ok(BAD_ARGS));
        assert_eq!(g.set_state(&m, index, OUT), Ok(BAD_ARGS));
        assert_eq!(g.battery(&m, index, 0, OUT), Ok(BAD_ARGS));
        for flags in [0, 1, 2, 4, 0x8000_0000, u32::MAX] {
            assert_eq!(g.capabilities(&m, index, flags, OUT, false), Ok(BAD_ARGS));
        }
        assert_eq!(g.audio(&m, index, (OUT, OUT + 0x80), (OUT + 0x40, OUT + 0x84)), Ok(BAD_ARGS));
        if index != INDEX_ANY {
            assert_eq!(g.keystroke(&m, index, OUT, 0), Ok(BAD_ARGS), "keystroke-{index}");
        }
    }
    assert_eq!(m.read_vec(OUT, 0x100).unwrap(), vec![0xcc; 0x100]);
    // caps-0-0x2 to 0xffffffff and capsex-flag2-0: the flags.
    for flags in [2, 4, 0x8000_0000, u32::MAX] {
        assert_eq!(g.capabilities(&m, 0, flags, OUT, false), Ok(BAD_ARGS));
        assert_eq!(g.capabilities(&m, 0, flags, OUT, true), Ok(BAD_ARGS));
    }
    // Null pointers (`*-null-*`) are 160; a bad non-null pointer on an
    // empty slot is never touched (`getstate-bad-0`, `caps-bad-0`,
    // `setstate-bad-0`).
    assert_eq!(g.get_state(&m, 0, 0, false), Ok(BAD_ARGS));
    assert_eq!(g.get_state(&m, 0, 0, true), Ok(BAD_ARGS));
    assert_eq!(g.capabilities(&m, 0, 0, 0, false), Ok(BAD_ARGS));
    assert_eq!(g.capabilities(&m, 0, 2, 0, false), Ok(BAD_ARGS));
    assert_eq!(g.capabilities(&m, 0, 1, 0, true), Ok(BAD_ARGS));
    assert_eq!(g.set_state(&m, 0, 0), Ok(BAD_ARGS));
    assert_eq!(g.battery(&m, 0, 0, 0), Ok(BAD_ARGS));
    assert_eq!(g.battery(&m, 0, 2, 0), Ok(BAD_ARGS));
    assert_eq!(g.keystroke(&m, 0, 0, 0), Ok(BAD_ARGS));
    assert_eq!(g.keystroke(&m, INDEX_ANY, 0, 0), Ok(BAD_ARGS));
    assert_eq!(g.get_state(&m, 0, BAD, false), Ok(ABSENT));
    assert_eq!(g.capabilities(&m, 0, 0, BAD, false), Ok(ABSENT));
    assert_eq!(g.set_state(&m, 0, BAD), Ok(ABSENT));
    // The battery's own write is guarded.
    assert_eq!(g.battery(&m, 0, 0, BAD), Err(Fault));
}

/// Run r1's `audio-*` rows: a buffer needs its count and some count is
/// needed; an empty slot leaves the counts and buffers as they were.
#[test]
fn audio_device_ids_follow_run_r1() {
    let mut g = Gamepads::default();
    let m = mem();
    let (rb, cb, rc, cc) = (OUT, OUT + 0x40, OUT + 0x80, OUT + 0x84);
    m.write_u32(rc, 300).unwrap();
    m.write_u32(cc, 300).unwrap();
    for (render, capture, want) in [
        ((rb, rc), (cb, cc), ABSENT), // audio-full-0
        ((0, rc), (0, cc), ABSENT),   // audio-null-buffers
        ((rb, 0), (cb, 0), BAD_ARGS), // audio-null-counts
        ((0, 0), (0, 0), BAD_ARGS),   // audio-null-all
        ((rb, rc), (0, 0), ABSENT),   // audio-render-only
        ((0, 0), (cb, cc), ABSENT),   // audio-capture-only
        ((BAD, 0), (0, 0), BAD_ARGS), // audio-bad-render
        ((BAD, rc), (0, 0), ABSENT),  // a bad buffer of an empty slot is not touched
    ] {
        assert_eq!(g.audio(&m, 0, render, capture), Ok(want), "{render:?} {capture:?}");
        assert_eq!((m.read_u32(rc).unwrap(), m.read_u32(cc).unwrap()), (300, 300));
        assert_eq!(m.read_vec(rb, 2).unwrap(), [0xcc, 0xcc]);
    }
    // Not gated by XInputEnable (`audio-disabled 1167 0`).
    g.enable(false, 0);
    assert_eq!(g.audio(&m, 0, (rb, rc), (cb, cc)), Ok(ABSENT));
    g.enable(true, 0);
    // A connected pad has no headset: both counts 0, an empty string where
    // a buffer of a unit or more is given.
    g.added(pad(7), &Input::default());
    assert_eq!(g.audio(&m, 0, (rb, rc), (cb, cc)), Ok(SUCCESS));
    assert_eq!((m.read_u32(rc).unwrap(), m.read_u32(cc).unwrap()), (0, 0));
    assert_eq!((m.read_vec(rb, 2).unwrap(), m.read_vec(cb, 2).unwrap()), (vec![0, 0], vec![0, 0]));
    m.write(rb, &[0xcc; 2]).unwrap();
    m.write_u32(rc, 0).unwrap();
    assert_eq!(g.audio(&m, 0, (rb, rc), (0, 0)), Ok(SUCCESS));
    assert_eq!(m.read_vec(rb, 2).unwrap(), [0xcc, 0xcc], "a zero-unit buffer is not written");
    // A connected slot's bad buffer is a fault.
    m.write_u32(rc, 5).unwrap();
    assert_eq!(g.audio(&m, 0, (BAD, rc), (0, 0)), Err(Fault));
    assert_eq!(g.audio(&m, 0, (0, BAD), (0, 0)), Err(Fault));
}

/// Run r1's `*-disabled-*` rows: while disabled nothing is queried, so the
/// last error is left alone.
#[test]
fn disabled_answers_follow_run_r1() {
    let mut g = Gamepads::default();
    let m = mem();
    g.enable(false, 0);
    assert!(!g.enabled());
    assert_eq!(g.get_state(&m, 0, OUT, false), Ok(ABSENT_DISABLED));
    assert_eq!(g.get_state(&m, 4, OUT, false), Ok(BAD_ARGS));
    assert_eq!(g.get_state(&m, 0, OUT, true), Ok(ABSENT_DISABLED));
    assert_eq!(g.capabilities(&m, 0, 0, OUT, false), Ok(ABSENT_DISABLED));
    assert_eq!(g.set_state(&m, 0, OUT), Ok(ABSENT_DISABLED));
    assert_eq!(g.set_state(&m, 4, OUT), Ok(BAD_ARGS));
    assert_eq!(g.keystroke(&m, 0, OUT, 0), Ok(ABSENT_DISABLED));
    assert_eq!(g.keystroke(&m, INDEX_ANY, OUT, 0), Ok(Reply { code: 4306, clear_last_error: false }));
    assert_eq!(g.battery(&m, 0, 0, OUT), Ok(ABSENT_DISABLED));
    assert_eq!(m.read_vec(OUT, 4).unwrap(), [0, 0, 0xcc, 0xcc], "battery-disabled-0 0000cccc");
    // Any nonzero argument enables (`getstate-enable2-0`).
    g.enable(true, 0);
    assert_eq!(g.get_state(&m, 0, OUT, false), Ok(ABSENT));
}

#[test]
fn slots_are_the_lowest_free_and_a_fifth_pad_waits() {
    let mut g = Gamepads::default();
    let m = mem();
    // Instance ids are keys, never slots.
    for (k, slot) in [(40, 0), (3, 1), (17, 2), (0, 3)] {
        assert_eq!(g.added(pad(k), &Input::default()), Some(slot));
    }
    assert_eq!(g.added(pad(3), &Input::default()), Some(1), "a known pad keeps its slot");
    assert_eq!(g.added(pad(99), &input(sdl(0), [0; 6])), None);
    assert_eq!(g.added(pad(98), &Input::default()), None);
    assert_eq!(g.waiting(), 2);
    // The waiting pad's state is kept while it waits.
    g.state(99, &input(sdl(1), [0; 6]), 5);
    // A removal frees the slot at once; the first waiting pad takes it.
    assert_eq!(g.removed(3), Some(1));
    assert_eq!(g.slot_of(99), Some(1));
    assert_eq!(state(&g, &m, 1, false), (1, XInputGamepad { buttons: B, ..Default::default() }));
    assert_eq!(g.waiting(), 1);
    // A waiting pad that goes leaves the queue.
    assert_eq!(g.removed(98), None);
    assert_eq!(g.waiting(), 0);
    assert_eq!(g.removed(17), Some(2));
    assert_eq!(g.get_state(&m, 2, OUT, false), Ok(ABSENT));
    // A pad that comes back is a new connection in the lowest free slot.
    g.state(40, &input(sdl(0), [0; 6]), 6);
    assert_eq!(state(&g, &m, 0, false).0, 2);
    assert_eq!(g.removed(40), Some(0));
    assert_eq!(g.added(pad(40), &input(sdl(0), [0; 6])), Some(0));
    assert_eq!(state(&g, &m, 0, false), (1, XInputGamepad { buttons: A, ..Default::default() }));
    assert_eq!(g.added(pad(17), &Input::default()), Some(2));
    // An unknown key changes nothing.
    g.state(1234, &input(sdl(0), [0; 6]), 7);
    g.power(1234, Power::Charged);
    assert_eq!(g.removed(1234), None);
}

#[test]
fn packet_numbers_move_only_on_change_and_see_the_guide_button() {
    let mut g = Gamepads::default();
    let m = mem();
    g.added(pad(1), &Input::default());
    assert_eq!(state(&g, &m, 0, false).0, 1, "a new connection starts at 1");
    // The same data again: no move.
    g.state(1, &Input::default(), 1);
    g.state(1, &Input::default(), 2);
    assert_eq!(state(&g, &m, 0, false).0, 1);
    g.state(1, &input(0, [100, 0, 0, 0, 0, 0]), 3);
    assert_eq!(state(&g, &m, 0, false).0, 2);
    // A change SDL reports that XInput cannot see (an extra button) is no
    // data change.
    g.state(1, &input(sdl(15), [100, 0, 0, 0, 0, 0]), 4);
    assert_eq!(state(&g, &m, 0, false).0, 2);
    // The Guide button: a new packet; GetState's data stay the same,
    // ordinal 100 sees it.
    g.state(1, &input(sdl(5), [100, 0, 0, 0, 0, 0]), 5);
    let (p, d) = state(&g, &m, 0, false);
    assert_eq!((p, d.buttons, d.thumb_lx), (3, 0, 100));
    let (p, d) = state(&g, &m, 0, true);
    assert_eq!((p, d.buttons), (3, GUIDE));
    // A connected slot's bad buffer is a fault, never a host crash.
    assert_eq!(g.get_state(&m, 0, BAD, false), Err(Fault));
}

#[test]
fn xinput_enable_gives_neutral_data_and_keeps_the_vibration() {
    let mut g = Gamepads::default();
    let m = mem();
    g.added(pad(1), &input(sdl(0), [1000, -2000, 0, 0, 32767, 0]));
    m.write(OUT, &[0x34, 0x12, 0x78, 0x56]).unwrap();
    assert_eq!(g.set_state(&m, 0, OUT), Ok(SUCCESS));
    assert_eq!(g.rumble(10), [Rumble { key: 1, low: 0x1234, high: 0x5678 }]);
    assert_eq!(g.rumble(11), [], "only a change is sent");
    g.enable(false, 20);
    g.enable(false, 21);
    assert_eq!(g.rumble(22), [Rumble { key: 1, low: 0, high: 0 }], "stopped on the host");
    // Neutral data, the packet number kept (and frozen by changes).
    assert_eq!(state(&g, &m, 0, true), (1, XInputGamepad::default()));
    g.state(1, &input(sdl(1), [0; 6]), 30);
    assert_eq!(state(&g, &m, 0, true), (1, XInputGamepad::default()));
    // SetState while disabled is kept, not sent.
    m.write(OUT, &[1, 0, 2, 0]).unwrap();
    assert_eq!(g.set_state(&m, 0, OUT), Ok(SUCCESS));
    assert_eq!(g.rumble(31), []);
    // Capabilities and the battery still answer.
    assert_eq!(g.capabilities(&m, 0, 0, OUT, false), Ok(SUCCESS));
    assert_eq!(g.battery(&m, 0, 0, OUT), Ok(SUCCESS));
    g.enable(true, 40);
    assert_eq!(state(&g, &m, 0, true), (2, XInputGamepad { buttons: B, ..Default::default() }));
    assert_eq!(g.rumble(41), [Rumble { key: 1, low: 1, high: 2 }], "sent again at enable");
    // A pad without rumble is never sent one.
    let mut quiet = pad(2);
    quiet.rumble = false;
    g.added(quiet, &Input::default());
    m.write(OUT, &[9, 0, 9, 0]).unwrap();
    assert_eq!(g.set_state(&m, 1, OUT), Ok(SUCCESS));
    assert_eq!(g.rumble(42), []);
    // A connected slot's bad vibration pointer is a fault.
    assert_eq!(g.set_state(&m, 0, BAD), Err(Fault));
}

#[test]
fn a_vibration_is_sent_again_before_sdl_ends_it_and_stopped_at_the_end() {
    let mut g = Gamepads::default();
    let m = mem();
    g.added(pad(1), &Input::default());
    g.added(pad(2), &Input::default());
    m.write(OUT, &[0, 0x80, 0, 0x40]).unwrap();
    g.set_state(&m, 0, OUT).unwrap();
    assert_eq!(g.rumble(1000), [Rumble { key: 1, low: 0x8000, high: 0x4000 }]);
    assert_eq!(g.rumble(1000 + REARM_MS - 1), []);
    assert_eq!(g.rumble(1000 + REARM_MS), [Rumble { key: 1, low: 0x8000, high: 0x4000 }]);
    const { assert!(REARM_MS < 65_535, "inside SDL's longest rumble") };
    // Zero stops at once and is not re-sent.
    m.write(OUT, &[0; 4]).unwrap();
    g.set_state(&m, 0, OUT).unwrap();
    assert_eq!(g.rumble(40_000), [Rumble { key: 1, low: 0, high: 0 }]);
    assert_eq!(g.rumble(200_000), []);
    // The process's end stops what runs.
    m.write(OUT, &[1, 0, 1, 0]).unwrap();
    g.set_state(&m, 1, OUT).unwrap();
    g.rumble(200_001);
    assert_eq!(g.stop_all(), [Rumble { key: 2, low: 0, high: 0 }]);
    assert_eq!(g.stop_all(), []);
    assert_eq!(g.rumble(200_001 + REARM_MS), [], "nothing is sent once the process ends");
    // A removed pad's vibration goes with it.
    g.set_state(&m, 1, OUT).unwrap();
    g.removed(2);
    assert_eq!(g.rumble(200_002), []);
}

#[test]
fn capabilities_and_battery_come_from_what_the_host_reports() {
    let mut g = Gamepads::default();
    let m = mem();
    let mut p = pad(5);
    p.wireless = true;
    p.power = Power::Battery(Some(50));
    g.added(p, &Input::default());
    for flags in [0, 1] {
        assert_eq!(g.capabilities(&m, 0, flags, OUT, false), Ok(SUCCESS));
        let mut want = vec![1, 1, 3, 0, 0xff, 0xf3, 0xff, 0xff, 0xc0, 0xff, 0xc0, 0xff, 0xc0, 0xff, 0xc0, 0xff];
        want.extend([0xff, 0xff, 0xff, 0xff, 0xcc]);
        assert_eq!(m.read_vec(OUT, 21).unwrap(), want, "XINPUT_FLAG_GAMEPAD changes nothing");
    }
    assert_eq!(g.capabilities(&m, 0, 1, OUT, true), Ok(SUCCESS));
    assert_eq!(m.read_vec(OUT + 20, 13).unwrap(), [0x5e, 0x04, 0x8e, 0x02, 0x14, 0x01, 0, 0, 0, 0, 0, 0, 0xcc]);
    assert_eq!(g.capabilities(&m, 0, 0, BAD, true), Err(Fault));
    // Without rumble or a wireless link: no flags, no motors.
    let mut q = pad(6);
    q.rumble = false;
    g.added(q, &Input::default());
    assert_eq!(g.capabilities(&m, 1, 0, OUT, false), Ok(SUCCESS));
    let b = m.read_vec(OUT, 20).unwrap();
    assert_eq!((&b[2..4], &b[16..20]), (&[0u8, 0][..], &[0u8; 4][..]));
    // The battery: a wireless pad's level; the headset is not there.
    assert_eq!(g.battery(&m, 0, 0, OUT), Ok(SUCCESS));
    assert_eq!(m.read_vec(OUT, 2).unwrap(), [BATTERY_TYPE_UNKNOWN, BATTERY_LEVEL_MEDIUM]);
    assert_eq!(g.battery(&m, 0, BATTERY_DEVTYPE_HEADSET, OUT), Ok(SUCCESS));
    assert_eq!(m.read_vec(OUT, 2).unwrap(), [BATTERY_TYPE_DISCONNECTED, BATTERY_LEVEL_EMPTY]);
    assert_eq!(g.battery(&m, 1, 0, OUT), Ok(SUCCESS));
    assert_eq!(m.read_vec(OUT, 2).unwrap(), [BATTERY_TYPE_WIRED, BATTERY_LEVEL_FULL]);
    g.power(5, Power::Battery(Some(3)));
    g.battery(&m, 0, 0, OUT).unwrap();
    assert_eq!(m.read_vec(OUT, 2).unwrap(), [BATTERY_TYPE_UNKNOWN, BATTERY_LEVEL_EMPTY]);
    assert_eq!(g.battery(&m, 0, 0, BAD), Err(Fault));
    // The levels and types.
    for (p, l) in [(Some(0), 0), (Some(5), 0), (Some(6), 1), (Some(40), 1), (Some(41), 2), (Some(70), 2), (Some(71), 3)]
    {
        assert_eq!(level(p), l, "{p:?}");
    }
    assert_eq!(level(None), BATTERY_LEVEL_FULL);
    let with = |wireless, power| {
        let b = battery_of(&Pad { wireless, power, ..pad(1) });
        [b.battery_type, b.battery_level]
    };
    assert_eq!(with(false, Power::Unknown), [BATTERY_TYPE_WIRED, BATTERY_LEVEL_FULL]);
    assert_eq!(with(false, Power::Charging(Some(10))), [BATTERY_TYPE_WIRED, BATTERY_LEVEL_FULL]);
    assert_eq!(with(false, Power::Battery(Some(10))), [BATTERY_TYPE_UNKNOWN, BATTERY_LEVEL_LOW]);
    assert_eq!(with(true, Power::Unknown), [BATTERY_TYPE_UNKNOWN, BATTERY_LEVEL_FULL]);
    assert_eq!(with(true, Power::Charging(Some(60))), [BATTERY_TYPE_UNKNOWN, BATTERY_LEVEL_MEDIUM]);
    assert_eq!(with(true, Power::Charged), [BATTERY_TYPE_UNKNOWN, BATTERY_LEVEL_FULL]);
    assert_eq!(with(true, Power::Wired), [BATTERY_TYPE_WIRED, BATTERY_LEVEL_FULL]);
}

#[test]
fn keystrokes_follow_state_changes_dead_zones_and_thresholds() {
    let mut g = Gamepads::default();
    let m = mem();
    // Keys held when the pad connects never went down.
    g.added(pad(1), &input(sdl(0), [0; 6]));
    assert_eq!(g.keystroke(&m, 0, OUT, 0), Ok(EMPTY));
    // A goes up, B and the left trigger past its threshold go down.
    g.state(1, &input(sdl(1), [0, 0, 0, 0, 3856, 0]), 10);
    assert_eq!(trigger(3856), 30);
    assert_eq!(drain(&mut g, &m, 0, 10), [(VK_PAD_A, KEYSTROKE_KEYUP, 0), (VK_PAD_B, KEYSTROKE_KEYDOWN, 0)]);
    g.state(1, &input(sdl(1), [0, 0, 0, 0, 3985, 0]), 11);
    assert_eq!(trigger(3985), 31);
    assert_eq!(drain(&mut g, &m, 0, 11), [(VK_PAD_LTRIGGER, KEYSTROKE_KEYDOWN, 0)]);
    g.state(1, &Input::default(), 12);
    assert_eq!(drain(&mut g, &m, 0, 12), [(VK_PAD_B, KEYSTROKE_KEYUP, 0), (VK_PAD_LTRIGGER, KEYSTROKE_KEYUP, 0)]);
    // The left stick: inside its dead zone nothing; past it a direction;
    // two axes past it a diagonal (SDL's Y down is XInput's Y up inverted).
    g.state(1, &input(0, [7849, 0, 0, 0, 0, 0]), 13);
    assert_eq!(drain(&mut g, &m, 0, 13), []);
    g.state(1, &input(0, [7850, 0, 0, 0, 0, 0]), 14);
    assert_eq!(drain(&mut g, &m, 0, 14), [(VK_PAD_LTHUMB_UP + 2, KEYSTROKE_KEYDOWN, 0)]);
    g.state(1, &input(0, [7850, -9000, 0, 0, 0, 0]), 15);
    assert_eq!(
        drain(&mut g, &m, 0, 15),
        [(VK_PAD_LTHUMB_UP + 2, KEYSTROKE_KEYUP, 0), (VK_PAD_LTHUMB_UP + 5, KEYSTROKE_KEYDOWN, 0)],
        "up-right"
    );
    // The right stick's dead zone is larger.
    g.state(1, &input(0, [0, 0, -8689, 8688, 0, 0]), 16);
    assert_eq!(thumb_y(8688), -8689);
    assert_eq!(drain(&mut g, &m, 0, 16), [(VK_PAD_LTHUMB_UP + 5, KEYSTROKE_KEYUP, 0)]);
    g.state(1, &input(0, [0, 0, -8690, 8690, 0, 0]), 17);
    assert_eq!(drain(&mut g, &m, 0, 17), [(VK_PAD_RTHUMB_UP + 7, KEYSTROKE_KEYDOWN, 0)], "down-left");
    for (x, y, k) in [(0, 9000, 0), (0, -9000, 1), (9000, 0, 2), (-9000, 0, 3), (-9000, 9000, 4), (9000, 9000, 5)] {
        assert_eq!(stick_key(x, y, RIGHT_THUMB_DEADZONE, VK_PAD_RTHUMB_UP), Some(VK_PAD_RTHUMB_UP + k));
    }
    assert_eq!(stick_key(9000, -9000, RIGHT_THUMB_DEADZONE, 0), Some(6));
    // Every button but Guide is a key, in the table's order.
    g.state(1, &input(0x7FFF, [0; 6]), 18);
    let downs: Vec<u16> = drain(&mut g, &m, 0, 18).iter().filter(|k| k.1 == KEYSTROKE_KEYDOWN).map(|k| k.0).collect();
    assert_eq!(
        downs,
        [
            0x5800, 0x5801, 0x5802, 0x5803, 0x5804, 0x5805, 0x5810, 0x5811, 0x5812, 0x5813, 0x5814, 0x5815, 0x5816,
            0x5817
        ]
    );
    // A bad buffer loses no keystroke.
    g.state(1, &Input::default(), 19);
    assert_eq!(g.keystroke(&m, 0, BAD, 19), Err(Fault));
    assert_eq!(key(&mut g, &m, 0, 19).map(|k| k.1), Some(KEYSTROKE_KEYUP));
}

#[test]
fn held_keys_repeat_after_400_ms_then_every_100_ms() {
    let mut g = Gamepads::default();
    let m = mem();
    g.added(pad(1), &Input::default());
    g.state(1, &input(sdl(0), [0; 6]), 1000);
    assert_eq!(drain(&mut g, &m, 0, 1000), [(VK_PAD_A, KEYSTROKE_KEYDOWN, 0)]);
    assert_eq!(drain(&mut g, &m, 0, 1399), []);
    let repeat = (VK_PAD_A, KEYSTROKE_KEYDOWN | KEYSTROKE_REPEAT, 0);
    assert_eq!(drain(&mut g, &m, 0, 1400), [repeat]);
    assert_eq!(drain(&mut g, &m, 0, 1499), []);
    assert_eq!(drain(&mut g, &m, 0, 1500), [repeat]);
    // A late read gets one repeat, not the missed ones.
    assert_eq!(drain(&mut g, &m, 0, 2050), [repeat]);
    assert_eq!(drain(&mut g, &m, 0, 2099), []);
    assert_eq!(drain(&mut g, &m, 0, 2100), [repeat]);
    g.state(1, &Input::default(), 2120);
    assert_eq!(drain(&mut g, &m, 0, 3000), [(VK_PAD_A, KEYSTROKE_KEYUP, 0)]);
}

#[test]
fn queues_hold_32_events_and_any_slot_reads_the_oldest() {
    let mut g = Gamepads::default();
    let m = mem();
    g.added(pad(1), &Input::default());
    g.added(pad(2), &Input::default());
    // 40 changes: 40 events, the last 8 dropped.
    for i in 0..40u64 {
        g.state(1, &input(if i % 2 == 0 { sdl(0) } else { 0 }, [0; 6]), i);
    }
    let all = drain(&mut g, &m, 0, 40);
    assert_eq!(all.len(), QUEUE);
    assert_eq!(all[31], (VK_PAD_A, KEYSTROKE_KEYUP, 0));
    // Slot 1's B, then slot 0's X, then slot 1's B up: 255 takes them in
    // order, each with its user index.
    g.state(2, &input(sdl(1), [0; 6]), 50);
    g.state(1, &input(sdl(2), [0; 6]), 51);
    g.state(2, &Input::default(), 52);
    assert_eq!(
        drain(&mut g, &m, INDEX_ANY, 52),
        [(VK_PAD_B, KEYSTROKE_KEYDOWN, 1), (VK_PAD_X, KEYSTROKE_KEYDOWN, 0), (VK_PAD_B, KEYSTROKE_KEYUP, 1)]
    );
    assert_eq!(g.keystroke(&m, INDEX_ANY, OUT, 52), Ok(EMPTY));
    assert_eq!(g.keystroke(&m, 1, OUT, 52), Ok(EMPTY), "a connected slot's empty queue");
    // A removed pad's queue goes with it.
    g.state(2, &input(sdl(1), [0; 6]), 53);
    g.removed(2);
    assert_eq!(g.keystroke(&m, 1, OUT, 54), Ok(ABSENT));
    assert_eq!(drain(&mut g, &m, INDEX_ANY, 54), []);
}

#[test]
fn xinput_enable_ends_held_keys_and_brings_them_back() {
    let mut g = Gamepads::default();
    let m = mem();
    g.added(pad(1), &Input::default());
    g.state(1, &input(sdl(0), [0; 6]), 10);
    assert_eq!(drain(&mut g, &m, 0, 10).len(), 1);
    g.enable(false, 20);
    // While disabled a connected slot has nothing to read and nothing is
    // derived from its changes.
    assert_eq!(g.keystroke(&m, 0, OUT, 21), Ok(Reply { code: 4306, clear_last_error: false }));
    g.state(1, &input(sdl(1), [0; 6]), 22);
    g.enable(true, 30);
    assert_eq!(drain(&mut g, &m, 0, 30), [(VK_PAD_A, KEYSTROKE_KEYUP, 0), (VK_PAD_B, KEYSTROKE_KEYDOWN, 0)]);
}
