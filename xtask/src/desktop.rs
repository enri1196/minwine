//! `cargo xtask scripted-desktop`: a person at a desktop, for the windows'
//! backends (`docs/plans/wayland-without-sdl-tasks.md`, T04).
//!
//! `scripted_desktop.exe` runs on a headless sway of its own and prints what
//! reaches it. Here a virtual keyboard and pointer type, hold keys, click, turn
//! the wheel, open menus and copy text, also from and to another program
//! (`peer.rs`), an input method (`ime.rs`) composes, a finger and a pen (`hands.rs`) touch,
//! and the focus goes and comes back. After each step the program must have
//! printed exactly the step's lines, so an event that comes twice, or late,
//! fails too.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::Stdio;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use crate::hands::{Does, Hands};
use crate::ime::InputMethod;
use crate::peer::Peer;
use crate::probe::Probe;
use crate::util::Result;
use crate::wayland::{self, KeyEvent, PointerHold};

const READY: Duration = Duration::from_secs(30);
const SETTLE: Duration = Duration::from_secs(2);
const LIMIT: Duration = Duration::from_secs(10);
/// How long a step's lines may take.
const ANSWER: Duration = Duration::from_secs(10);
/// How long the program must then stay silent.
const SILENCE: Duration = Duration::from_millis(300);
/// Between a person's acts: a menu opens, a click is not a double click.
const PAUSE: Duration = Duration::from_millis(100);
/// Longer than a double click.
const APART: Duration = Duration::from_millis(700);

const LEFT: u32 = 0x110;
const RIGHT: u32 = 0x111;

const SHIFT: u16 = 42;
const CAPS: u16 = 58;
const ALTGR: u16 = 100;

/// What a person does. Places are the window's, whose menu bar is 20 high;
/// sway puts the window at the output's corner.
#[derive(Clone, Copy, Debug)]
enum Act {
    /// A key with its modifiers (`wayland::combo_events`).
    Key(&'static str),
    Type(&'static str),
    /// A key that goes down, or up.
    Down(&'static str),
    Up(&'static str),
    /// Another keyboard, with these xkb symbols.
    Keyboard(&'static str),
    /// Its key with this evdev code, while these are held.
    Code(&'static [u16], u16),
    /// Its locked modifiers.
    Locks(u32),
    /// Which of its layouts is on, from 0.
    Layout(u32),
    /// Wait this long, in milliseconds.
    Wait(u64),
    /// A command to sway.
    Sway(&'static str),
    Move(f64, f64),
    Click(u32),
    DoubleClick,
    /// Notches; up is positive.
    Wheel(i32),
    /// What this finger does.
    Finger(u32, Does),
    Pen(Does),
    /// Another program copies this text, or something that it never gives.
    Copies(Option<&'static str>),
    /// Another program pastes, which is the answer's first line.
    Pastes,
    /// An input method puts in the first text, and composes the second.
    Writes(&'static str, &'static str),
}

use Act::*;

struct Step {
    name: &'static str,
    acts: &'static [Act],
    lines: &'static [&'static str],
}

const STEPS: &[Step] = &[
    Step { name: "a key", acts: &[Key("a")], lines: &["key down 65", "character 97", "key up 65"] },
    Step {
        name: "a key with Shift",
        acts: &[Key("shift+a")],
        lines: &["key down 16", "key down 65", "character 65", "key up 65", "key up 16"],
    },
    // Repeats at 300 and 500 ms, far from the release.
    Step {
        name: "a held key",
        acts: &[
            Sway("input type:keyboard repeat_rate 5"),
            Sway("input type:keyboard repeat_delay 300"),
            Down("b"),
            Wait(400),
            Up("b"),
        ],
        lines: &[
            "key down 66",
            "character 98",
            "key down 66",
            "character 98",
            "key down 66",
            "character 98",
            "key up 66",
        ],
    },
    Step {
        name: "the focus goes while a key is held",
        acts: &[Down("a"), Sway("workspace 2"), Wait(400), Up("a"), Sway("workspace 1")],
        lines: &["key down 65", "character 97", "inactive", "active"],
    },
    // It shifts, but no message tells of a key that went down elsewhere.
    Step {
        name: "the focus comes while Shift is held",
        acts: &[Sway("workspace 2"), Down("Shift_L"), Sway("workspace 1"), Key("a"), Up("Shift_L")],
        lines: &["inactive", "active", "key down 65", "character 65", "key up 65", "key up 16"],
    },
    Step {
        name: "Caps Lock",
        acts: &[
            Keyboard("pc+us+de:2+fr:3+inet(evdev)"),
            Code(&[], CAPS),
            Locks(2),
            Code(&[], 30),
            Code(&[], CAPS),
            Locks(0),
            Code(&[], 30),
        ],
        lines: &[
            "key down 20",
            "key up 20",
            "key down 65",
            "character 65",
            "key up 65",
            "key down 20",
            "key up 20",
            "key down 65",
            "character 97",
            "key up 65",
        ],
    },
    Step {
        name: "German: z, ü, Ü, ß, @, €, and an accent for e",
        acts: &[
            Layout(1),
            Code(&[], 21),
            Code(&[], 26),
            Code(&[SHIFT], 26),
            Code(&[], 12),
            Code(&[ALTGR], 16),
            Code(&[ALTGR], 18),
            Code(&[], 13),
            Code(&[], 18),
        ],
        lines: &[
            "key down 90",
            "character 122",
            "key up 90",
            "key down 219",
            "character 252",
            "key up 219",
            "key down 16",
            "key down 219",
            "character 220",
            "key up 219",
            "key up 16",
            "key down 189",
            "character 223",
            "key up 189",
            "key down 17",
            "key down 18",
            "key down 81",
            "character 64",
            "key up 81",
            "key up 18",
            "key down 17",
            "key down 18",
            "key down 69",
            "character 8364",
            "key up 69",
            "key up 18",
            "key down 187",
            "key up 187",
            "key down 69",
            "character 233",
            "key up 69",
        ],
    },
    Step {
        name: "French: a, é, 2, and a circumflex for e",
        acts: &[Layout(2), Code(&[], 16), Code(&[], 3), Code(&[SHIFT], 3), Code(&[], 26), Code(&[], 18), Layout(0)],
        lines: &[
            "key down 65",
            "character 97",
            "key up 65",
            "key down 50",
            "character 233",
            "key up 50",
            "key down 16",
            "key down 50",
            "character 50",
            "key up 50",
            "key up 16",
            "key down 219",
            "key up 219",
            "key down 69",
            "character 234",
            "key up 69",
        ],
    },
    Step {
        name: "a click",
        acts: &[Move(500.0, 300.0), Click(LEFT)],
        lines: &["left button down 500,280", "left button up 500,280"],
    },
    Step {
        name: "a double click",
        acts: &[Move(400.0, 120.0), DoubleClick],
        lines: &[
            "left button down 400,100",
            "left button up 400,100",
            "double click 400,100",
            "left button up 400,100",
        ],
    },
    Step { name: "the wheel up", acts: &[Wheel(1)], lines: &["wheel 120"] },
    Step { name: "the wheel down", acts: &[Wheel(-1)], lines: &["wheel -120"] },
    Step {
        name: "a finger, and a second one",
        acts: &[
            Finger(0, Does::Down(200.0, 120.0)),
            Finger(1, Does::Down(300.0, 120.0)),
            Finger(0, Does::Move(210.0, 125.0)),
            Finger(0, Does::Up),
            Finger(1, Does::Up),
        ],
        lines: &["left button down 200,100 by touch", "left button up 210,105 by touch"],
    },
    Step {
        name: "a pen",
        acts: &[Pen(Does::Move(500.0, 120.0)), Pen(Does::Down(510.0, 120.0)), Pen(Does::Up)],
        lines: &["left button down 510,100 by pen", "left button up 510,100 by pen"],
    },
    Step {
        name: "an input method composes",
        acts: &[Writes("", "ni"), Writes("", "nih"), Writes("\u{4f60}", "")],
        lines: &[
            "composition begins",
            "composition \"ni\"",
            "cursor 2",
            "composition \"nih\"",
            "cursor 3",
            "composed \"<4F60>\"",
            "composition ends",
        ],
    },
    Step {
        name: "it gives up",
        acts: &[Writes("", "ni"), Writes("", "")],
        lines: &["composition begins", "composition \"ni\"", "cursor 2", "composition gone", "composition ends"],
    },
    // The program takes what is composed as it is.
    Step {
        name: "a click while it composes",
        acts: &[Writes("", "ni"), Move(500.0, 300.0), Click(LEFT), Writes("", "h"), Writes("ha", "")],
        lines: &[
            "composition begins",
            "composition \"ni\"",
            "cursor 2",
            "left button down 500,280",
            "composed \"ni\"",
            "composition ends",
            "left button up 500,280",
            "composition begins",
            "composition \"h\"",
            "cursor 1",
            "composed \"ha\"",
            "composition ends",
        ],
    },
    Step {
        name: "a menu by keys",
        acts: &[Key("alt+f"), Key("n")],
        lines: &["menu opens", "menus closed", "command 101", "key up 78"],
    },
    Step {
        name: "a menu by the mouse",
        acts: &[Move(18.0, 10.0), Click(LEFT), Move(24.0, 34.0), Click(LEFT)],
        lines: &["menu opens", "menus closed", "command 101"],
    },
    Step {
        name: "a menu closed by Escape",
        acts: &[Move(18.0, 10.0), Click(LEFT), Key("Escape"), Key("Escape")],
        lines: &["menu opens", "menus closed", "key up 27"],
    },
    Step {
        name: "a menu in a menu, by keys",
        acts: &[Key("alt+m"), Key("n"), Key("Right"), Key("i")],
        lines: &["menu opens", "menu opens", "menus closed", "command 104", "key up 73"],
    },
    // The inner menu begins at the right edge of the outer one, which is as
    // wide as its font.
    Step {
        name: "a menu in a menu, by the mouse",
        acts: &[Move(56.0, 10.0), Click(LEFT), Move(70.0, 56.0), Click(LEFT), Move(240.0, 56.0), Click(LEFT)],
        lines: &["menu opens", "menu opens", "menus closed", "command 104"],
    },
    Step {
        name: "a context menu",
        acts: &[Move(300.0, 120.0), Click(RIGHT), Move(320.0, 132.0), Click(LEFT)],
        lines: &["context menu", "menu opens", "menus closed", "command 201"],
    },
    Step {
        name: "typing in a control",
        acts: &[Move(100.0, 234.0), Click(LEFT), Type("Hi 5")],
        lines: &["edit \"H\"", "edit \"Hi\"", "edit \"Hi \"", "edit \"Hi 5\""],
    },
    Step {
        name: "composing in a control",
        acts: &[Writes("", "ni"), Writes("\u{4f60}", ""), Key("BackSpace")],
        lines: &["edit \"Hi 5<4F60>\"", "edit \"Hi 5\""],
    },
    Step { name: "copying", acts: &[Key("shift+Home"), Key("ctrl+c")], lines: &["clipboard \"Hi 5\""] },
    Step { name: "another program pastes", acts: &[Pastes], lines: &["pasted \"Hi 5\""] },
    Step { name: "pasting", acts: &[Key("End"), Key("ctrl+v")], lines: &["edit \"Hi 5Hi 5\""] },
    Step { name: "another program copies", acts: &[Copies(Some(" there"))], lines: &["clipboard \" there\""] },
    Step { name: "pasting its text", acts: &[Key("ctrl+v")], lines: &["edit \"Hi 5Hi 5 there\""] },
    Step {
        name: "another program copies and does not answer",
        acts: &[Copies(None)],
        lines: &["clipboard without text"],
    },
    Step {
        name: "copying again",
        acts: &[Key("shift+Home"), Key("ctrl+c"), Wait(200), Pastes],
        lines: &["pasted \"Hi 5Hi 5 there\"", "clipboard \"Hi 5Hi 5 there\""],
    },
    Step {
        name: "leaving",
        acts: &[Move(500.0, 300.0), Click(LEFT), Key("alt+f"), Key("q")],
        lines: &[
            "left button down 500,280",
            "left button up 500,280",
            "menu opens",
            "menus closed",
            "command 102",
            "ended",
        ],
    },
];

struct Person<'a> {
    probe: &'a Probe,
    keyboard: wayland::Keyboard,
    pointer: PointerHold,
    hands: Hands,
    peer: Peer,
    method: InputMethod,
}

impl Person<'_> {
    fn act(&mut self, act: Act) -> Result<Option<String>> {
        match act {
            Key(k) => self.keyboard.send(&wayland::combo_events(k)?, Duration::from_millis(10), LIMIT)?,
            Type(t) => self.keyboard.send(&wayland::text_events(t)?, Duration::from_millis(10), LIMIT)?,
            Down(k) => self.keyboard.send(&wayland::half_events(k, true)?, Duration::ZERO, LIMIT)?,
            Up(k) => self.keyboard.send(&wayland::half_events(k, false)?, Duration::ZERO, LIMIT)?,
            Keyboard(symbols) => {
                let text = wayland::layouts_keymap(symbols);
                // The one before goes when this one is there.
                self.keyboard = wayland::Keyboard::with_keymap(&self.probe.sway().socket(), text, LIMIT)?;
            }
            Code(mods, code) => {
                self.keyboard.send(&wayland::chord_events(mods, code), Duration::from_millis(10), LIMIT)?
            }
            Locks(m) => self.keyboard.send(&[KeyEvent::Locks(m)], Duration::ZERO, LIMIT)?,
            Layout(n) => self.keyboard.send(&[KeyEvent::Group(n)], Duration::ZERO, LIMIT)?,
            Wait(ms) => std::thread::sleep(Duration::from_millis(ms)),
            Sway(command) => drop(self.probe.swaymsg(&[command])?),
            Move(x, y) => {
                // The corner stops the pointer, so its place is known.
                self.pointer.motion(-10_000.0, -10_000.0, LIMIT)?;
                self.pointer.motion(x, y, LIMIT)?;
            }
            Click(b) => {
                // The one before must not make it a double click.
                std::thread::sleep(APART);
                self.click(b)?;
            }
            DoubleClick => {
                std::thread::sleep(APART);
                self.click(LEFT)?;
                std::thread::sleep(PAUSE);
                self.click(LEFT)?;
            }
            Wheel(n) => self.pointer.wheel(n, LIMIT)?,
            Finger(n, does) => self.hands.finger(n, does)?,
            Pen(does) => self.hands.pen(does)?,
            Copies(text) => self.peer.copy(text)?,
            Writes(text, preedit) => self.method.write(text, preedit, LIMIT)?,
            Pastes => return Ok(Some(self.peer.paste(LIMIT).map_or_else(|e| e, |text| format!("pasted {text:?}")))),
        }
        std::thread::sleep(PAUSE);
        Ok(None)
    }

    fn click(&mut self, button: u32) -> Result<()> {
        self.pointer.button(button, true, LIMIT)?;
        self.pointer.button(button, false, LIMIT)
    }
}

/// The lines that came, until there are `count` and then silence.
fn answer(rx: &Receiver<String>, count: usize, limit: Duration, silence: Duration) -> Vec<String> {
    let start = Instant::now();
    let mut lines = Vec::new();
    loop {
        let wait = if lines.len() < count { limit.saturating_sub(start.elapsed()) } else { silence };
        match rx.recv_timeout(wait) {
            Ok(line) => lines.push(line),
            Err(_) => return lines,
        }
    }
}

pub fn run(root: &Path, repeat: u32) -> Result<()> {
    let probe = Probe::new(root, "scripted-desktop", "scripted_desktop")?;
    let socket = probe.sway().socket();
    let mut person = Person {
        probe: &probe,
        keyboard: wayland::Keyboard::hold(&socket, LIMIT)?,
        pointer: wayland::hold_pointer(&socket, LIMIT)?,
        hands: Hands::new(socket.with_file_name("hands"), &socket)?,
        peer: Peer::new(&socket, LIMIT)?,
        method: InputMethod::new(&socket, LIMIT)?,
    };
    let mut text = String::new();
    let mut failed = 0;
    for round in 1..=repeat {
        let mut program = probe.launch(&[], &[("WAYLAND_DISPLAY", person.hands.socket())], Stdio::piped())?;
        let stdout = BufReader::new(program.0.stdout.take().expect("piped"));
        let (tx, rx) = channel();
        std::thread::spawn(move || stdout.lines().map_while(|l| l.ok()).try_for_each(|l| tx.send(l)));
        match rx.recv_timeout(READY) {
            Ok(l) if l == "ready" => {}
            other => return Err(format!("scripted-desktop: not ready: {other:?}; logs: {}", probe.dir.display())),
        }
        // sway gives the window its size.
        std::thread::sleep(SETTLE);
        while rx.try_recv().is_ok() {}
        for step in STEPS {
            // What another program pasted is part of the answer.
            let mut got = Vec::new();
            for act in step.acts {
                got.extend(person.act(*act)?);
            }
            got.extend(answer(&rx, step.lines.len(), ANSWER, SILENCE));
            let ok = got == step.lines;
            text.push_str(&format!("{round}\t{}\t{}\n", if ok { "pass" } else { "FAIL" }, step.name));
            if !ok {
                failed += 1;
                text.push_str(&format!("\texpected {:?}\n\tgot      {got:?}\n", step.lines));
            }
        }
    }
    probe.finish("scripted-desktop", &text)?;
    if failed == 0 { Ok(()) } else { Err(format!("scripted-desktop: {failed} steps failed")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_of_the_script_is_on_the_keyboard() {
        for act in STEPS.iter().flat_map(|s| s.acts) {
            match act {
                Key(k) => drop(wayland::combo_events(k).unwrap()),
                Type(t) => drop(wayland::text_events(t).unwrap()),
                Down(k) | Up(k) => drop(wayland::half_events(k, true).unwrap()),
                _ => {}
            }
        }
    }

    #[test]
    fn an_answer_has_the_lines_too_many_as_well() {
        let (tx, rx) = channel();
        for l in ["a", "b", "c"] {
            tx.send(l.to_string()).unwrap();
        }
        let short = Duration::from_millis(1);
        assert_eq!(answer(&rx, 2, short, short), ["a", "b", "c"]);
        assert_eq!(answer(&rx, 2, short, short), [""; 0]);
    }
}
