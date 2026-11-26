//! Owned gamepad commands for the original-main SDL loop and the test
//! script of scripted virtual pads (M9 Task 29, D454) and joysticks (M9
//! Task 30, D463). XInput's slots and DirectInput's devices live in
//! nt-layer.
//!
//! The test script (`MINWINE_TEST_GAMEPADS`, tests only) is plain text, one
//! action per line; `#` starts a comment line and blank lines are skipped:
//!
//! ```text
//! attach <label> <vendor> <product> wired|wireless rumble|norumble <name...>
//! button <label> <button> down|up
//! axis <label> <axis> <value>
//! detach <label>
//! rumble <label> <low> <high>
//! joystick <label> <vendor> <product> <axes> <buttons> <hats> <name...>
//! hat <label> <hat> <position>
//! sync
//! ```
//!
//! - `attach` makes an SDL virtual joystick of type gamepad (15 buttons and
//!   6 axes in SDL's gamepad order) named `<name...>`, with the vendor and
//!   product ids in hex, the wireless flag the pad reports, and with or
//!   without a rumble callback. `<label>` names it in later lines; it is
//!   not a slot.
//! - `button` sets an SDL gamepad button: `south`, `east`, `west`,
//!   `north`, `back`, `guide`, `start`, `leftstick`, `rightstick`,
//!   `leftshoulder`, `rightshoulder`, `dpup`, `dpdown`, `dpleft`,
//!   `dpright`, or a button's number 0 to 255 (a pad has 0 to 14).
//! - `axis` sets a virtual axis to a value -32768 to 32767 as
//!   `SDL_SetJoystickVirtualAxis` takes it: `leftx`, `lefty`, `rightx`,
//!   `righty`, `lefttrigger`, `righttrigger`, or an axis's number 0 to 255
//!   (a pad has 0 to 5; a trigger rests at -32768 and is full at 32767;
//!   SDL's stick Y is positive down).
//! - `detach` removes the pad or joystick.
//! - `joystick` makes an SDL virtual joystick that is not a gamepad (SDL's
//!   flight-stick type, no mapping) named `<name...>`, with the vendor and
//!   product ids in hex and its counts of axes, buttons and hats in
//!   decimal (0 to 65535). `button`, `axis`, `hat` and `detach` work on it.
//! - `hat` sets a virtual hat: `centered`, `up`, `right`, `down`, `left`,
//!   `rightup`, `rightdown`, `leftup`, `leftdown`, or SDL's `SDL_HAT_*`
//!   bits as a number 0 to 15.
//! - `rumble` checks the last values (decimal) the pad's rumble callback
//!   received; a mismatch is a failure.
//! - `sync` ends a step. The lines before the first `sync` are applied when
//!   the gamepad part starts; each `XInputEnable(TRUE)` the program makes
//!   applies the next step, then pumps, before it returns.
//!
//! A line that fails (a failed check, an SDL error, a malformed line) is
//! reported back; the runtime logs it as `gamepad-test FAIL <line>`.

pub use sys::sdl::{JoystickInfo, JoystickState, PadEvent, PadInfo, PadPower, PadState, TestStep};

/// The environment variable naming a test script (D454).
pub const TEST_SCRIPT_VAR: &str = "MINWINE_TEST_GAMEPADS";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Start the gamepad part, with a test script's text; the answer comes
    /// after a first pump and carries the failed lines of the script's
    /// first step, one per line.
    Start { script: Option<String> },
    /// Pad `instance`'s motors (SDL's longest rumble; 0, 0 stops it).
    Rumble { instance: u32, low: u16, high: u16 },
    /// Apply the test script's next step; the answer, after a pump,
    /// carries its failed lines.
    TestStep,
}

/// The test script named by [`TEST_SCRIPT_VAR`], if any: its text, or why
/// it could not be read.
pub fn test_script() -> Option<Result<String, String>> {
    let path = std::env::var_os(TEST_SCRIPT_VAR)?;
    Some(std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", std::path::Path::new(&path).display())))
}

/// A parsed script: its steps, each a list of (line, action).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Script {
    steps: Vec<Vec<(String, TestStep)>>,
    next: usize,
}

const BUTTONS: [&str; 15] = [
    "south",
    "east",
    "west",
    "north",
    "back",
    "guide",
    "start",
    "leftstick",
    "rightstick",
    "leftshoulder",
    "rightshoulder",
    "dpup",
    "dpdown",
    "dpleft",
    "dpright",
];
const AXES: [&str; 6] = ["leftx", "lefty", "rightx", "righty", "lefttrigger", "righttrigger"];

fn index(names: &[&str], word: &str) -> Option<u8> {
    names
        .iter()
        .position(|n| *n == word)
        .or_else(|| word.parse::<usize>().ok().filter(|i| *i < names.len()))
        .map(|i| i as u8)
}

/// A name of `names`, or any number up to 255 (a joystick's button or
/// axis; SDL refuses one the device lacks).
fn index_or_number(names: &[&str], word: &str) -> Option<u8> {
    index(names, word).or_else(|| word.parse::<u8>().ok())
}

/// SDL's hat positions (`SDL_HAT_*`).
const HATS: [(&str, u8); 9] = [
    ("centered", 0),
    ("up", 1),
    ("right", 2),
    ("down", 4),
    ("left", 8),
    ("rightup", 3),
    ("rightdown", 6),
    ("leftup", 9),
    ("leftdown", 12),
];

fn hat(word: &str) -> Option<u8> {
    HATS.iter().find(|(n, _)| *n == word).map(|(_, v)| *v).or_else(|| word.parse::<u8>().ok().filter(|v| *v < 16))
}

fn hex(word: &str) -> Option<u16> {
    u16::from_str_radix(word.trim_start_matches("0x"), 16).ok()
}

/// One line's action; `None` for `sync`.
fn action(line: &str) -> Result<Option<TestStep>, String> {
    let w: Vec<&str> = line.split_whitespace().collect();
    let label = |i: usize| w.get(i).map(|s| s.to_string()).ok_or("a label is missing");
    let bad = || format!("malformed line: {line}");
    Ok(Some(match w[0] {
        "sync" if w.len() == 1 => return Ok(None),
        "attach" if w.len() >= 7 => TestStep::Attach {
            label: label(1)?,
            vendor: hex(w[2]).ok_or_else(bad)?,
            product: hex(w[3]).ok_or_else(bad)?,
            wireless: match w[4] {
                "wired" => false,
                "wireless" => true,
                _ => return Err(bad()),
            },
            rumble: match w[5] {
                "rumble" => true,
                "norumble" => false,
                _ => return Err(bad()),
            },
            name: w[6..].join(" "),
        },
        "button" if w.len() == 4 => TestStep::Button {
            label: label(1)?,
            button: index_or_number(&BUTTONS, w[2]).ok_or_else(bad)?,
            down: match w[3] {
                "down" => true,
                "up" => false,
                _ => return Err(bad()),
            },
        },
        "axis" if w.len() == 4 => TestStep::Axis {
            label: label(1)?,
            axis: index_or_number(&AXES, w[2]).ok_or_else(bad)?,
            value: w[3].parse().map_err(|_| bad())?,
        },
        "detach" if w.len() == 2 => TestStep::Detach { label: label(1)? },
        "joystick" if w.len() >= 8 => TestStep::Joystick {
            label: label(1)?,
            vendor: hex(w[2]).ok_or_else(bad)?,
            product: hex(w[3]).ok_or_else(bad)?,
            axes: w[4].parse().map_err(|_| bad())?,
            buttons: w[5].parse().map_err(|_| bad())?,
            hats: w[6].parse().map_err(|_| bad())?,
            name: w[7..].join(" "),
        },
        "hat" if w.len() == 4 => {
            TestStep::Hat { label: label(1)?, hat: w[2].parse().map_err(|_| bad())?, value: hat(w[3]).ok_or_else(bad)? }
        }
        "rumble" if w.len() == 4 => TestStep::Rumble {
            label: label(1)?,
            low: w[2].parse().map_err(|_| bad())?,
            high: w[3].parse().map_err(|_| bad())?,
        },
        _ => return Err(bad()),
    }))
}

impl Script {
    /// Parse a script's text; the first malformed line is the error.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut steps = vec![Vec::new()];
        for (n, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            match action(line).map_err(|e| format!("line {}: {e}", n + 1))? {
                Some(a) => steps.last_mut().expect("a step").push((line.to_string(), a)),
                None => steps.push(Vec::new()),
            }
        }
        Ok(Script { steps, next: 0 })
    }

    /// The next step's lines, none once every step was taken.
    pub fn next_step(&mut self) -> Vec<(String, TestStep)> {
        let step = self.steps.get(self.next).cloned().unwrap_or_default();
        self.next += 1;
        step
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_parse_into_steps_split_at_sync() {
        let text = "# two pads\n\
                    attach p1 045e 028e wired rumble Test Pad One\n\
                    \n\
                    sync\n\
                    button p1 south down\n\
                    axis p1 lefty -32768\n\
                    axis p1 5 32767\n\
                    sync\n\
                    rumble p1 65535 0\n\
                    detach p1\n";
        let mut s = Script::parse(text).unwrap();
        let first = s.next_step();
        assert_eq!(
            first,
            [(
                "attach p1 045e 028e wired rumble Test Pad One".to_string(),
                TestStep::Attach {
                    label: "p1".into(),
                    name: "Test Pad One".into(),
                    vendor: 0x045e,
                    product: 0x028e,
                    wireless: false,
                    rumble: true
                }
            )]
        );
        let second: Vec<TestStep> = s.next_step().into_iter().map(|(_, a)| a).collect();
        assert_eq!(
            second,
            [
                TestStep::Button { label: "p1".into(), button: 0, down: true },
                TestStep::Axis { label: "p1".into(), axis: 1, value: -32768 },
                TestStep::Axis { label: "p1".into(), axis: 5, value: 32767 },
            ]
        );
        let third: Vec<TestStep> = s.next_step().into_iter().map(|(_, a)| a).collect();
        assert_eq!(
            third,
            [TestStep::Rumble { label: "p1".into(), low: 65535, high: 0 }, TestStep::Detach { label: "p1".into() }]
        );
        assert!(s.next_step().is_empty(), "no step after the last");
        assert!(s.next_step().is_empty());
        // The buttons by name and number.
        assert_eq!(index(&BUTTONS, "dpright"), Some(14));
        assert_eq!(index(&BUTTONS, "14"), Some(14));
        assert_eq!(index(&BUTTONS, "15"), None);
    }

    /// D463: a joystick that is not a gamepad, its hats, and the buttons
    /// and axes beyond a pad's by number.
    #[test]
    fn joystick_steps_parse() {
        let text = "joystick j1 044f b10a 9 130 5 Test Flight Stick\n\
                    sync\n\
                    hat j1 0 rightup\n\
                    hat j1 3 12\n\
                    button j1 129 down\n\
                    axis j1 8 -32768\n\
                    detach j1\n";
        let mut s = Script::parse(text).unwrap();
        let first: Vec<TestStep> = s.next_step().into_iter().map(|(_, a)| a).collect();
        assert_eq!(
            first,
            [TestStep::Joystick {
                label: "j1".into(),
                name: "Test Flight Stick".into(),
                vendor: 0x044f,
                product: 0xb10a,
                axes: 9,
                buttons: 130,
                hats: 5
            }]
        );
        let second: Vec<TestStep> = s.next_step().into_iter().map(|(_, a)| a).collect();
        assert_eq!(
            second,
            [
                TestStep::Hat { label: "j1".into(), hat: 0, value: 3 },
                TestStep::Hat { label: "j1".into(), hat: 3, value: 12 },
                TestStep::Button { label: "j1".into(), button: 129, down: true },
                TestStep::Axis { label: "j1".into(), axis: 8, value: -32768 },
                TestStep::Detach { label: "j1".into() },
            ]
        );
        for bad in [
            "joystick j1 044f b10a 9 130 Stick",
            "joystick j1 044f b10a 9 70000 5 Stick",
            "joystick j1 zz b10a 9 1 5 Stick",
            "hat j1 0 north",
            "hat j1 0 16",
            "hat j1 x up",
            "button j1 256 down",
            "axis j1 300 0",
        ] {
            let e = Script::parse(&format!("{bad}\n")).unwrap_err();
            assert!(e.starts_with("line 1: "), "{bad}: {e}");
        }
    }

    #[test]
    fn malformed_lines_name_their_line() {
        for bad in [
            "attach p1 zz 028e wired rumble X",
            "attach p1 045e 028e cable rumble X",
            "attach p1 045e 028e wired rumble",
            "button p1 select down",
            "button p1 south pressed",
            "axis p1 leftx 40000",
            "rumble p1 1",
            "detach",
            "sync now",
            "press p1",
        ] {
            let e = Script::parse(&format!("# c\n{bad}\n")).unwrap_err();
            assert!(e.starts_with("line 2: "), "{bad}: {e}");
        }
        assert_eq!(Script::parse("").unwrap().next_step(), []);
    }
}
