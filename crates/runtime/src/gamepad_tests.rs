//! The pad records' two readers (D454, D462, D463): XInput's model never
//! sees a joystick, DirectInput lists the pads that have an XInput slot
//! and every joystick, and XInputEnable does not gate DirectInput.
use super::*;

fn info(instance: u32) -> PadInfo {
    PadInfo {
        instance,
        name: format!("pad {instance}"),
        vendor: 0x045e,
        product: 0x028e,
        version: 1,
        wireless: false,
        rumble: true,
        power: PadPower::Wired,
        path: None,
        serial: None,
    }
}

fn joystick(instance: u32) -> (JoystickInfo, JoystickState) {
    let info = JoystickInfo {
        instance,
        name: "stick".into(),
        vendor: 0x044f,
        product: 0xb10a,
        version: 1,
        axes: 3,
        buttons: 12,
        hats: 1,
    };
    (info, JoystickState { axes: vec![0; 3], buttons: 0, hats: vec![0] })
}

/// The keys of the records' kinds, in order.
fn kinds(events: &[CtrlEvent]) -> Vec<(char, u32)> {
    events
        .iter()
        .map(|e| match e {
            CtrlEvent::Added(c, _) => ('+', c.key),
            CtrlEvent::Removed(k) => ('-', *k),
            CtrlEvent::State(k, _) => ('s', *k),
        })
        .collect()
}

#[test]
fn xinput_ignores_joysticks_and_directinput_gets_them_in_order() {
    let mut g = GamepadState::default();
    let (ji, js) = joystick(9);
    let moved = JoystickState { axes: vec![100, 0, 0], buttons: 1, hats: vec![1] };
    let out = apply(
        &mut g,
        vec![PadEvent::JoystickAdded(ji, js), PadEvent::JoystickState(9, moved.clone()), PadEvent::JoystickRemoved(9)],
        0,
    );
    assert_eq!(kinds(&out), [('+', 9), ('s', 9), ('-', 9)]);
    let CtrlEvent::State(_, input) = &out[1] else { unreachable!() };
    assert_eq!(*input, di::joystick_input(&moved.axes, moved.buttons, &moved.hats));
    // XInput's model has no slot, no waiting pad.
    assert_eq!(g.model.slot_of(9), None);
    assert_eq!(g.model.waiting(), 0);
    let mem = guest_mem::VecMemory::new();
    for slot in 0..4 {
        assert_eq!(g.model.get_state(&mem, slot, 0x1000, false).map(|r| r.code), Ok(1167), "slot {slot} empty");
    }
}

#[test]
fn directinput_lists_a_pad_once_it_has_an_xinput_slot() {
    let mut g = GamepadState::default();
    let added: Vec<PadEvent> = (1..=5).map(|i| PadEvent::Added(info(i), PadState::default())).collect();
    let out = apply(&mut g, added, 0);
    assert_eq!(kinds(&out), [('+', 1), ('+', 2), ('+', 3), ('+', 4)], "the fifth waits for a slot");
    let CtrlEvent::Added(c, _) = &out[3] else { unreachable!() };
    assert_eq!((c.kind, c.slot), (di::Kind::Pad, Some(3)));
    // A waiting pad's state reaches DirectInput only once it is listed.
    let pressed = PadState { buttons: 1, axes: [0; 6] };
    let out = apply(&mut g, vec![PadEvent::State(5, pressed), PadEvent::State(2, pressed)], 0);
    assert_eq!(kinds(&out), [('s', 2)]);
    // Pad 2 goes: the fifth takes its slot and is listed with its state.
    let out = apply(&mut g, vec![PadEvent::Removed(2)], 0);
    assert_eq!(kinds(&out), [('-', 2), ('+', 5)]);
    let CtrlEvent::Added(c, input) = &out[1] else { unreachable!() };
    assert_eq!((c.slot, input.buttons), (Some(1), 1));
    // A waiting pad that goes was never listed.
    let out = apply(&mut g, vec![PadEvent::Added(info(6), PadState::default()), PadEvent::Removed(6)], 0);
    assert!(out.is_empty());
}

#[test]
fn xinput_enable_false_leaves_directinput_alone() {
    let mut g = GamepadState::default();
    apply(&mut g, vec![PadEvent::Added(info(1), PadState::default())], 0);
    g.model.enable(false, 0);
    let pressed = PadState { buttons: 1, axes: [0, 0, 0, 0, 32767, 0] };
    let out = apply(&mut g, vec![PadEvent::State(1, pressed)], 0);
    let [CtrlEvent::State(1, input)] = &out[..] else { panic!("{out:?}") };
    assert_eq!(*input, di::pad_input(1, [0, 0, 0, 0, 32767, 0]));
}
