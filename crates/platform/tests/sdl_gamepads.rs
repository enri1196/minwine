//! A real-SDL check of the gamepad part (M9 Task 29, D454; M9 Task 30,
//! D463): the owner on the process's main thread (so no libtest harness)
//! starts SDL's gamepad subsystem without video, attaches a scripted
//! virtual pad and a virtual joystick that is not a gamepad, reads their
//! records and the pad's rumble, detaches them and stops. It runs only when asked
//! (`cargo test -p platform --test sdl_gamepads -- --ignored`) and ends by
//! itself: every wait is bounded.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use platform::gamepad::{Command as G, JoystickState, PadEvent, PadPower};
use platform::service::{Command, Owner, SdlBackend};

const SCRIPT: &str = "\
attach p1 045e 028e wireless rumble minwine test pad
joystick j1 044f b10a 9 130 5 minwine test stick
sync
button p1 south down
button p1 guide down
axis p1 lefttrigger 32767
axis p1 lefty -32768
hat j1 0 rightup
hat j1 4 left
button j1 127 down
button j1 129 down
axis j1 8 -32768
sync
rumble p1 4660 22136
rumble j1 0 0
sync
detach p1
detach j1
";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if !args.iter().any(|a| a == "--ignored" || a == "--include-ignored") {
        println!("sdl_gamepads: skipped (real SDL; run with --ignored)");
        return;
    }
    let backend = SdlBackend::new().expect("the SDL owner on the main thread");
    let (mut owner, client) = Owner::new(backend);
    let seen: Arc<Mutex<Vec<PadEvent>>> = Arc::default();
    let (c, s) = (client.clone(), seen.clone());
    client.set_pad_waker(Arc::new(move || s.lock().unwrap().extend(c.drain_pad_events())));
    let c = client.clone();
    let worker = std::thread::spawn(move || {
        let wait = Duration::from_secs(5);
        let run = |cmd: G| {
            let done = c.submit(c.generation(), Command::Gamepad(cmd)).unwrap().wait(wait);
            let payload = done.unwrap_or_else(|e| panic!("gamepad command: {e:?}")).payload;
            String::from_utf8(payload).unwrap()
        };
        let take = || std::mem::take(&mut *seen.lock().unwrap());
        // Start: the pad of the script's first step is there at once.
        assert_eq!(run(G::Start { script: Some(SCRIPT.into()) }), "", "no failed line");
        let added = take();
        let Some(PadEvent::Added(info, state)) = added.iter().find(|e| matches!(e, PadEvent::Added(..))) else {
            panic!("no pad added: {added:?}");
        };
        println!("added: {info:?} {state:?}");
        assert!(!added.iter().any(|e| matches!(e, PadEvent::Error(_))), "every pinned mapping accepted: {added:?}");
        assert_eq!((info.name.as_str(), info.vendor, info.product), ("minwine test pad", 0x045e, 0x028e));
        assert!(info.wireless && info.rumble, "the script's flags");
        assert_eq!(info.power, PadPower::Unknown, "SDL's virtual driver reports no power");
        assert_eq!((state.buttons, state.axes), (0, [0; 6]), "at rest, triggers included");
        let pad = info.instance;
        // The joystick is no gamepad: its own records, SDL's counts all.
        let Some(PadEvent::JoystickAdded(joy, at_rest)) =
            added.iter().find(|e| matches!(e, PadEvent::JoystickAdded(..)))
        else {
            panic!("no joystick added: {added:?}");
        };
        println!("joystick: {joy:?} {at_rest:?}");
        assert_eq!((joy.name.as_str(), joy.vendor, joy.product), ("minwine test stick", 0x044f, 0xb10a));
        assert_eq!((joy.axes, joy.buttons, joy.hats), (9, 130, 5));
        assert_eq!(*at_rest, JoystickState { axes: vec![0; 9], buttons: 0, hats: vec![0; 5] });
        let stick = joy.instance;
        assert!(!added.iter().any(|e| matches!(e, PadEvent::Added(i, _) if i.instance == stick)), "not a pad");
        assert_eq!(added.iter().filter(|e| matches!(e, PadEvent::Added(..))).count(), 1, "one pad");
        // A step: south and guide down, the left trigger full, the stick up.
        assert_eq!(run(G::TestStep), "");
        let step = take();
        let states: Vec<_> = step
            .iter()
            .filter_map(|e| match e {
                PadEvent::State(id, s) if *id == pad => Some(*s),
                _ => None,
            })
            .collect();
        let sticks: Vec<_> = step
            .iter()
            .filter_map(|e| match e {
                PadEvent::JoystickState(id, s) if *id == stick => Some(s.clone()),
                _ => None,
            })
            .collect();
        println!("joystick states: {sticks:?}");
        assert_eq!(sticks.len(), 1, "one state per pump");
        let mut axes = vec![0; 9];
        axes[8] = -32768;
        // SDL_HAT_RIGHTUP and SDL_HAT_LEFT; button 129 is beyond the 128 bits.
        assert_eq!(sticks[0], JoystickState { axes, buttons: 1 << 127, hats: vec![3, 0, 0, 0, 8] });
        assert!(!step.iter().any(|e| matches!(e, PadEvent::State(id, _) if *id == stick)));
        println!("states: {states:?}");
        let last = states.last().expect("a state record");
        assert_eq!(last.buttons, 1 | 1 << 5);
        assert_eq!((last.axes[1], last.axes[4]), (-32768, 32767));
        // Rumble reaches the pad's callback; the script checks it.
        assert_eq!(run(G::Rumble { instance: pad, low: 4660, high: 22136 }), "");
        assert_eq!(run(G::TestStep), "", "the rumble check passes");
        let unknown = c.submit(c.generation(), Command::Gamepad(G::Rumble { instance: 999_999, low: 1, high: 1 }));
        assert!(matches!(unknown.unwrap().wait(wait), Err(platform::service::Error::Native(_))));
        // Detach: the pad goes.
        assert_eq!(run(G::TestStep), "");
        let gone = take();
        assert!(gone.contains(&PadEvent::Removed(pad)), "{gone:?}");
        assert!(gone.contains(&PadEvent::JoystickRemoved(stick)), "{gone:?}");
        // No step is left.
        assert_eq!(run(G::TestStep), "");
        c.stop();
    });
    owner.run(|| {});
    worker.join().expect("the checks passed");
    println!("sdl_gamepads: ok");
}
