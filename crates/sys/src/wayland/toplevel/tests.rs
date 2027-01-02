//! The window's state machine against recordings of real compositors, against
//! the sequences behind past faults, and against a compositor that checks the
//! rules of xdg-shell.

use super::*;

const FULL: States =
    States { maximized: false, fullscreen: true, resizing: false, activated: true, tiled: false, suspended: false };
const FLOATS: States = States { fullscreen: false, ..FULL };
const MAX: States = States { maximized: true, ..FLOATS };
const TILE: States = States { tiled: true, ..FLOATS };
const DRAG: States = States { resizing: true, ..FLOATS };

/// A window and a compositor that ends the test at a protocol error.
struct World {
    w: Toplevel,
    now: Instant,
    /// The compositor's side: the live show, the serials sent to it, the size
    /// an acknowledged configure orders, and the surface's size as committed
    /// and as set for the next commit.
    show: Option<u32>,
    sent: Vec<(u32, Size, States)>,
    ordered: Option<Size>,
    acked: bool,
    size: Size,
    serial: u32,
    /// What the program was told.
    told: Vec<Step>,
    /// The show and the serial it asked to be told of.
    settles: Option<(u32, u32)>,
}

impl World {
    fn new(size: Size) -> World {
        World {
            w: Toplevel::new(size),
            now: Instant::now(),
            show: None,
            sent: Vec::new(),
            ordered: None,
            acked: false,
            size: (0, 0),
            serial: 0,
            told: Vec::new(),
            settles: None,
        }
    }

    /// Call the window and carry out what it asks for.
    fn run(&mut self, call: impl FnOnce(&mut Toplevel, Instant, &mut Vec<Step>)) -> Vec<Step> {
        let mut out = Vec::new();
        call(&mut self.w, self.now, &mut out);
        let mut held = false;
        for s in &out {
            match *s {
                Step::Map(n) => {
                    assert_eq!(self.show, None, "a surface has one role object at a time");
                    (self.show, self.acked, self.ordered) = (Some(n), false, None);
                    self.sent.clear();
                }
                Step::Unmap => assert!(self.show.take().is_some(), "nothing is mapped"),
                Step::Hold => held = true,
                Step::Resize(size) => {
                    assert!(self.show.is_some());
                    self.size = size;
                    // Another thread commits between any two requests.
                    if self.acked && !held {
                        self.commit();
                    }
                }
                Step::Ack(serial) => {
                    let i = self.sent.iter().position(|c| c.0 == serial).expect("the serial of a configure");
                    let (_, size, states) = self.sent.drain(..=i).next_back().expect("position");
                    self.ordered = states.bound().then_some(size);
                    self.acked = true;
                    self.commit();
                }
                Step::Maximize(_) | Step::Fullscreen(_) => {
                    assert!(self.show.is_some());
                    self.commit();
                }
                Step::Minimize => assert!(self.show.is_some()),
                Step::TellSize(size) => {
                    assert_eq!(size, self.w.size);
                    self.told.push(*s);
                }
                Step::TellState(_) | Step::Expose => self.told.push(*s),
                Step::Settle(show, serial) => self.settles = Some((show, serial)),
            }
        }
        assert_eq!(self.w.drawable(), self.show.is_some() && self.acked, "a buffer goes when it may");
        out
    }

    /// A commit with a buffer, as the program or its driver makes it.
    fn commit(&self) {
        if self.show.is_some() {
            assert!(self.acked, "a buffer before the first configure is acknowledged");
            if let Some(size) = self.ordered {
                assert_eq!(self.size_shown(), size, "a maximized or fullscreen window has the size ordered");
            }
        }
    }

    /// Without a `Resize` in this show, the size it has from before.
    fn size_shown(&self) -> Size {
        if self.size == (0, 0) { self.w.size } else { self.size }
    }

    fn send(&mut self, size: Size, states: States) -> Vec<Step> {
        self.serial += 1;
        self.send_as(self.serial, size, states)
    }

    fn send_as(&mut self, serial: u32, size: Size, states: States) -> Vec<Step> {
        let show = self.show.expect("a compositor configures what is mapped");
        self.sent.push((serial, size, states));
        self.run(|w, now, out| {
            w.configure(show, size, states);
            w.configured(show, serial, now, out);
        })
    }

    /// The compositor has read what it was sent.
    fn settle(&mut self) {
        let (show, serial) = self.settles.take().expect("it was asked");
        self.w.settled(show, serial);
    }

    fn show(&mut self) {
        self.run(|w, _, out| w.show(out));
    }

    fn hide(&mut self) {
        self.run(|w, _, out| w.hide(out));
    }

    fn resize(&mut self, size: Size) {
        self.run(|w, _, out| w.resize(size, out));
    }

    fn ask(&mut self, state: u32) -> Vec<Step> {
        self.run(|w, _, out| w.ask(state, out))
    }

    fn full(&mut self, on: Option<u32>) -> Vec<Step> {
        self.run(|w, _, out| w.ask_fullscreen(on, out))
    }

    fn told(&mut self) -> Vec<Step> {
        std::mem::take(&mut self.told)
    }
}

/// Replay a recording; the window has SDL's size at each acknowledgement.
fn replay(name: &str, recording: &str) {
    let mut w = World::new((976, 639));
    let mut latched = ((0, 0), States::default());
    let (mut acks, mut released) = (0, 0);
    for (line, n) in recording.lines().zip(1..) {
        let at = format!("{name}, line {n}: {line}");
        let words: Vec<&str> = line.split(' ').collect();
        let int = |i: usize| words[i].parse::<i32>().unwrap_or_else(|e| panic!("{at}: {e}"));
        let size = |i: usize| (int(i), int(i + 1));
        let output = |i: usize| words[i].parse::<u32>().ok();
        match (words[0], words.get(1).copied()) {
            ("#", _) => {}
            ("program", Some("show")) => w.show(),
            ("program", Some("hide")) => w.hide(),
            ("program", Some("size")) => w.resize(size(2)),
            ("program", Some("maximize")) => drop(w.ask(2)),
            ("program", Some("unmaximize")) => drop(w.ask(0)),
            ("close", _) => {}
            ("bounds", _) => w.w.bounds(w.show.expect("mapped"), size(1)),
            ("configure", _) => {
                let array: Vec<u8> = words[3..].iter().flat_map(|v| v.parse::<u32>().unwrap().to_ne_bytes()).collect();
                latched = (size(1), States::read(&array));
            }
            ("serial", _) => {
                w.send_as(int(1) as u32, latched.0, latched.1);
            }
            ("sdl", _) => {
                assert_eq!(w.w.size(), size(4), "{at}");
                assert!(w.sent.is_empty(), "{at}: acknowledged");
                acks += 1;
            }
            ("enter", _) => {
                w.w.entered(output(1));
                released += u32::from(output(1).is_none());
                assert!(w.w.output().is_some(), "{at}");
            }
            ("leave", _) => w.w.left(output(1)),
            _ => panic!("{at}"),
        }
    }
    assert!(acks > 5, "{name}");
    assert_eq!(released > 0, name.starts_with("sway"), "{name}: the mode changed only there");
}

#[test]
fn recordings_end_in_sdls_sizes() {
    replay("sway-tiling", include_str!("recorded/sway-tiling.txt"));
    replay("sway-floating", include_str!("recorded/sway-floating.txt"));
    replay("kwin", include_str!("recorded/kwin.txt"));
    replay("mutter", include_str!("recorded/mutter.txt"));
}

/// D1089: a driver that commits while the window is hidden and shown. The
/// world commits a buffer between any two requests once it may, and here
/// before, between and after the changes too.
#[test]
fn no_buffer_is_committed_before_the_first_configure() {
    let mut w = World::new((800, 600));
    for _ in 0..3 {
        w.show();
        assert!(w.w.waiting() && !w.w.drawable());
        let steps = w.send((0, 0), FLOATS);
        assert!(matches!(steps[..], [Step::Resize((800, 600)), Step::Ack(_), Step::TellSize(_), Step::Expose]));
        w.commit();
        w.hide();
        assert!(!w.w.waiting() && !w.w.drawable());
        w.commit();
    }
}

/// D1100: at a mode change the outputs are bound anew and released, and the
/// compositor names the released one.
#[test]
fn an_output_that_is_gone_changes_nothing() {
    let mut w = Toplevel::new((800, 600));
    w.entered(None);
    assert_eq!(w.output(), None);
    w.entered(Some(1));
    w.entered(Some(2));
    w.entered(None);
    assert_eq!(w.output(), Some(2));
    w.left(None);
    assert_eq!(w.output(), Some(2));
    w.left(Some(2));
    assert_eq!(w.output(), Some(1), "the one it is still on");
    w.left(Some(1));
    assert_eq!(w.output(), None);
}

/// D1101: a tiling compositor gives a window its own size at a show and at
/// each change of the output, and none of them is lost.
#[test]
fn every_size_of_the_compositors_is_told() {
    let mut w = World::new((960, 600));
    w.show();
    w.send((0, 0), States::default());
    assert_eq!(w.told(), [Step::TellSize((960, 600)), Step::Expose], "the size asked for is told as well");
    for size in [(1280, 800), (1600, 900), (1280, 800), (1920, 1080)] {
        w.send(size, TILE);
        assert_eq!(w.told(), [Step::TellSize(size), Step::Expose]);
    }
    w.send((1920, 1080), States { activated: false, ..TILE });
    assert_eq!(w.told(), [], "the focus alone is no size");
}

/// D1105: shown in a tile, hidden, sized, shown again in the same tile.
#[test]
fn a_window_sized_while_hidden_takes_its_tile_again() {
    let mut w = World::new((960, 600));
    w.show();
    w.send((1280, 800), TILE);
    w.hide();
    w.told();
    w.resize((624, 441));
    assert_eq!(w.told(), [Step::TellSize((624, 441))]);
    w.show();
    w.send((1280, 800), TILE);
    assert_eq!(w.told(), [Step::TellSize((1280, 800)), Step::Expose]);
    // And where nothing tiles it, it has the size it was given.
    w.hide();
    w.resize((624, 441));
    w.show();
    w.send((0, 0), FLOATS);
    assert_eq!(w.w.size(), (624, 441));
}

#[test]
fn a_repeated_size_does_not_undo_the_programs() {
    let mut w = World::new((800, 600));
    w.show();
    w.send((900, 700), FLOATS);
    w.resize((500, 400));
    w.send((900, 700), States { activated: false, ..FLOATS });
    assert_eq!(w.w.size(), (500, 400));
    // The same size with a new place is new.
    w.send((900, 700), TILE);
    assert_eq!(w.w.size(), (900, 700));
}

#[test]
fn a_maximized_window_obeys_and_comes_back() {
    let mut w = World::new((800, 600));
    w.show();
    w.send((0, 0), FLOATS);
    w.told();
    w.send((1280, 764), MAX);
    assert_eq!(w.told(), [Step::TellState(2), Step::TellSize((1280, 764)), Step::Expose]);
    w.resize((300, 200));
    assert_eq!((w.told(), w.w.size()), (vec![], (1280, 764)), "xdg-shell forbids another size");
    w.send((1280, 800), FULL);
    assert_eq!(w.told()[0], Step::TellState(0));
    w.send((0, 0), FLOATS);
    assert_eq!(w.w.size(), (800, 600));
}

/// The program maximizes, sizes and restores the window and says each time
/// what size it takes it to have, before the compositor answers.
#[test]
fn the_programs_own_size_outlives_a_maximized_state() {
    let mut w = World::new((800, 600));
    w.show();
    w.send((0, 0), FLOATS);
    w.told();
    assert_eq!(w.ask(2), [Step::Maximize(true)]);
    w.resize((1280, 764));
    w.told();
    w.send((1280, 764), MAX);
    assert_eq!(w.told(), [Step::TellState(2)]);
    assert_eq!(w.ask(2), [], "it is");
    // Restored by the user.
    w.send((0, 0), FLOATS);
    assert_eq!((w.told()[0], w.w.size()), (Step::TellState(0), (800, 600)));
    assert_eq!(w.ask(0), [], "it is");
    // Restored by the program, to another size than the compositor has kept.
    w.ask(2);
    w.send((1280, 764), MAX);
    assert_eq!(w.ask(0), [Step::Maximize(false)]);
    w.resize((640, 480));
    assert_eq!(w.w.size(), (1280, 764), "the order still stands");
    w.send((800, 600), FLOATS);
    assert_eq!(w.w.size(), (640, 480));
    // A tile is the compositor's.
    w.ask(2);
    w.send((1280, 764), MAX);
    w.ask(0);
    w.resize((500, 400));
    w.send((960, 764), TILE);
    assert_eq!(w.w.size(), (960, 764));
}

#[test]
fn a_state_asked_of_a_hidden_window_comes_with_its_show() {
    let mut w = World::new((800, 600));
    assert_eq!(w.ask(2), []);
    assert!(w.w.maximize());
    w.show();
    w.send((1280, 764), MAX);
    assert_eq!(w.told(), [Step::TellState(2), Step::TellSize((1280, 764)), Step::Expose]);
    w.hide();
    assert!(w.w.maximize(), "and is kept over a hide");
    w.show();
    // A compositor that does not maximize it.
    w.send((0, 0), FLOATS);
    assert_eq!(w.told(), [Step::TellState(0), Step::TellSize((800, 600)), Step::Expose]);
    w.hide();
    w.ask(2);
    w.ask(0);
    assert!(!w.w.maximize());
    w.ask(1);
    w.show();
    let steps = w.send((0, 0), FLOATS);
    assert_eq!(steps[steps.len() - 2..], [Step::Minimize, Step::TellState(1)], "after the first configure");
}

#[test]
fn a_smaller_picture_sent_back_is_not_the_outputs_size() {
    let (mut w, mut out, mut serial) = (Toplevel::new((320, 240)), Vec::new(), 0);
    w.show(&mut out);
    let mut send = |w: &mut Toplevel, size, states| {
        serial += 1;
        w.configure(1, size, states);
        w.configured(1, serial, Instant::now(), &mut out);
        w.size()
    };
    assert_eq!(send(&mut w, (1920, 1080), FULL), (1920, 1080));
    w.shows((1440, 1080));
    assert_eq!(send(&mut w, (1440, 1080), FULL), (1920, 1080));
    w.shows((1920, 1080));
    assert_eq!(send(&mut w, (1440, 1080), FULL), (1920, 1080), "a late one");
    assert_eq!(send(&mut w, (2560, 1440), FULL), (2560, 1440), "the output changed");
    assert_eq!(send(&mut w, (1440, 1080), FLOATS), (1440, 1080), "its own size again");
}

#[test]
fn a_fullscreen_window_changes_its_output_and_comes_back() {
    let mut w = World::new((800, 600));
    assert_eq!(w.full(Some(2)), []);
    assert_eq!(w.w.fullscreen(), Some(2), "with its show");
    w.show();
    w.send((1280, 800), FULL);
    assert_eq!(w.full(Some(2)), [], "it is");
    assert_eq!(w.full(Some(1)), [Step::Fullscreen(None)], "it leaves the one first");
    w.send((1280, 800), States { activated: false, ..FULL });
    assert_eq!(w.send((0, 0), FLOATS).last(), Some(&Step::Fullscreen(Some(1))));
    w.send((1920, 1080), FULL);
    assert_eq!(w.w.size(), (1920, 1080));
    w.hide();
    assert_eq!(w.w.fullscreen(), Some(1), "and is kept over a hide");
    w.show();
    w.send((1920, 1080), FULL);
    // Back, to a size the program sets before the answer.
    assert_eq!(w.full(None), [Step::Fullscreen(None)]);
    w.resize((640, 480));
    assert_eq!(w.w.size(), (1920, 1080), "the order still stands");
    w.send((800, 600), FLOATS);
    assert_eq!(w.w.size(), (640, 480));
    assert_eq!(w.full(None), []);
    // The user's word counts until the program's next.
    w.full(Some(1));
    w.send((1920, 1080), FULL);
    w.send((0, 0), FLOATS);
    assert_eq!(w.full(Some(1)), [Step::Fullscreen(Some(1))]);
}

/// COSMIC, when a game leaves fullscreen for a window as large as the screen:
/// a size of its own comes after the answer (The Witcher 3 in a window).
#[test]
fn the_programs_size_stands_while_the_compositor_settles() {
    let mut w = World::new((1920, 1080));
    w.full(Some(1));
    w.show();
    w.send((1920, 1080), FULL);
    w.full(None);
    w.resize((1920, 1061));
    w.told();
    w.send((1920, 1080), FLOATS);
    w.send((1280, 684), TILE);
    assert_eq!(w.told(), [Step::TellSize((1920, 1061)), Step::Expose]);
    // The focus alone brings no size back.
    w.settle();
    w.send((1280, 684), States { activated: false, ..TILE });
    assert_eq!(w.w.size(), (1920, 1061));
    w.send((900, 684), TILE);
    assert_eq!(w.w.size(), (900, 684), "later the compositor's word counts");
    // And the user's at any time.
    w.full(Some(1));
    w.send((1920, 1080), FULL);
    w.full(None);
    w.resize((640, 480));
    w.send((0, 0), FLOATS);
    w.resize((650, 480));
    w.send((700, 500), FLOATS);
    assert_eq!(w.w.size(), (650, 480), "the program's last");
    w.send((660, 490), DRAG);
    w.send((670, 490), FLOATS);
    assert_eq!(w.w.size(), (670, 490));
}

/// xdg-shell has no minimized state: it lasts until the window has the focus.
#[test]
fn a_minimized_window_is_so_until_it_has_the_focus() {
    let away = |s: States| States { activated: false, ..s };
    let mut w = World::new((800, 600));
    w.show();
    w.send((1280, 764), MAX);
    w.told();
    assert_eq!(w.ask(1), [Step::Minimize, Step::TellState(1)]);
    w.told();
    w.send((1280, 764), away(MAX));
    assert_eq!(w.told(), []);
    w.ask(0);
    w.send((800, 600), away(FLOATS));
    assert!(w.w.minimized() && !w.told().contains(&Step::TellState(0)), "nothing brings it back but the user");
    w.send((1280, 764), MAX);
    assert_eq!(w.told()[..2], [Step::TellState(0), Step::TellState(2)]);
    // One that cannot be minimized stays.
    w.w.capabilities(1, &3u32.to_ne_bytes());
    assert_eq!(w.ask(1), []);
    assert!(!w.w.minimized());
}

/// minwine's own title bar is a part of the size the compositor gives.
#[test]
fn a_title_bar_takes_its_height_from_the_compositors_size() {
    let (mut w, mut out, mut serial) = (Toplevel::new((800, 600)), Vec::new(), 0);
    w.set_bar(32, &mut out);
    w.show(&mut out);
    let mut send = |w: &mut Toplevel, size, states| {
        serial += 1;
        w.configure(1, size, states);
        w.configured(1, serial, Instant::now(), &mut out);
        (w.size(), w.bar())
    };
    w.bounds(1, (1280, 500));
    assert_eq!(send(&mut w, (0, 0), FLOATS), ((800, 468), 32));
    assert_eq!(send(&mut w, (800, 632), FLOATS), ((800, 600), 32));
    assert_eq!(send(&mut w, (1280, 764), MAX), ((1280, 732), 32));
    assert_eq!(send(&mut w, (1280, 800), FULL), ((1280, 800), 0));
    assert_eq!(send(&mut w, (1280, 764), MAX), ((1280, 732), 32));
    // The compositor draws one after all, or the program wants none.
    let mut out = Vec::new();
    w.set_bar(0, &mut out);
    assert_eq!(out, [Step::Resize((1280, 764)), Step::TellSize((1280, 764)), Step::Expose]);
    w.set_bar(32, &mut out);
    assert_eq!(send(&mut w, (800, 632), FLOATS), ((800, 600), 32));
    out.clear();
    w.set_bar(0, &mut out);
    assert_eq!((out.len(), w.size()), (0, (800, 600)), "its own size stays");
    w.hide(&mut out);
    w.set_bar(32, &mut out);
    assert_eq!((w.size(), w.bar()), ((800, 600), 32));
}

#[test]
fn the_first_size_keeps_to_the_bounds() {
    let mut w = World::new((3000, 700));
    w.show();
    w.w.bounds(1, (1280, 764));
    w.send((0, 0), FLOATS);
    assert_eq!(w.w.size(), (1280, 700));
    w.resize((3000, 700));
    w.send((0, 0), FLOATS);
    assert_eq!(w.w.size(), (3000, 700), "later the program's word counts");
}

#[test]
fn a_drag_takes_the_newest_size_once_a_frame() {
    let mut w = World::new((800, 600));
    w.show();
    w.send((0, 0), FLOATS);
    assert_ne!(w.send((810, 600), DRAG), [], "no frame is under way");
    w.w.committed(w.now);
    for x in 811..830 {
        assert_eq!(w.send((x, 600), DRAG), []);
    }
    let steps = w.run(|t, _, out| t.drawn(out));
    assert_eq!(steps[..2], [Step::Resize((829, 600)), Step::Ack(w.serial)], "older ones need no answer");
    // A frame that is never drawn holds the size for a moment only.
    w.w.committed(w.now);
    assert_eq!(w.send((840, 600), DRAG), []);
    w.now += FRAME_LIMIT / 2;
    assert_eq!(w.run(|t, now, out| t.tick(now, out)), []);
    w.now += FRAME_LIMIT;
    w.run(|t, now, out| t.tick(now, out));
    assert_eq!(w.w.size(), (840, 600));
    // The end of the drag is not held.
    w.w.committed(w.now);
    w.send((850, 600), DRAG);
    w.send((850, 600), FLOATS);
    assert_eq!(w.w.size(), (850, 600));
}

#[test]
fn what_an_earlier_show_was_sent_does_not_count() {
    let mut w = World::new((800, 600));
    w.show();
    w.hide();
    w.show();
    let steps = w.run(|t, now, out| {
        t.bounds(1, (10, 10));
        t.configure(1, (300, 200), TILE);
        t.configured(1, 7, now, out);
    });
    assert_eq!(steps, []);
    assert!(w.w.waiting() && !w.w.current(1) && w.w.current(2));
    w.hide();
    assert!(!w.w.current(2));
}

#[test]
fn a_window_drawn_again_gets_its_picture() {
    let mut w = World::new((800, 600));
    w.show();
    w.send((0, 0), FLOATS);
    w.told();
    w.send((800, 600), States { suspended: true, ..FLOATS });
    assert_eq!(w.told(), []);
    w.send((800, 600), FLOATS);
    assert_eq!(w.told(), [Step::Expose]);
}

#[test]
fn the_states_are_read_from_the_array() {
    let array = |v: &[u32]| v.iter().flat_map(|v| v.to_ne_bytes()).collect::<Vec<u8>>();
    assert_eq!(States::read(&array(&[1, 4, 77])), MAX);
    assert_eq!(States::read(&array(&[2, 4])), FULL);
    assert_eq!(States::read(&array(&[3, 4])), DRAG);
    assert_eq!(States::read(&array(&[4, 7])), TILE);
    assert_eq!(States::read(&array(&[9, 10])), States { suspended: true, ..States::default() });
    assert_eq!(States::read(&[1, 0]), States::default());
}

/// Every order of commands and configures keeps to xdg-shell, and at the end
/// the window has a size it was given.
#[test]
fn no_order_of_events_breaks_the_protocol() {
    // xorshift; the seed is fixed, so a failure repeats.
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    let mut below = |n: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x % n
    };
    let sizes = [(0, 0), (640, 480), (1280, 800), (1, 1), (800, 600)];
    for round in 0..2000 {
        let mut w = World::new((800, 600));
        for _ in 0..40 {
            let size = sizes[below(5) as usize];
            match below(14) {
                12 => drop(w.full(Some(below(3) as u32))),
                13 => drop(w.full(None)),
                10 => drop(w.ask(below(3) as u32)),
                11 => drop(w.ask(0)),
                0 => w.show(),
                1 => w.hide(),
                2 | 3 => w.resize(size),
                4 => w.w.committed(w.now),
                5 => {
                    w.run(|t, _, out| t.drawn(out));
                }
                6 => {
                    w.now += Duration::from_millis(below(80));
                    w.run(|t, now, out| t.tick(now, out));
                }
                _ if w.show.is_some() => {
                    let states = [FLOATS, MAX, FULL, TILE, DRAG][below(5) as usize];
                    // A compositor that orders a size names it.
                    let size = if states.bound() && size.0 == 0 { (1280, 764) } else { size };
                    w.send(size, states);
                }
                _ => {}
            }
            if w.w.drawable() {
                w.commit();
            }
        }
        w.now += FRAME_LIMIT;
        w.run(|t, now, out| t.tick(now, out));
        assert!(w.w.held.is_none(), "round {round}");
        assert!(w.w.size().0 > 0 && w.w.size().1 > 0);
        if let Some(Step::TellSize(size)) = w.told.iter().rfind(|s| matches!(s, Step::TellSize(_))) {
            assert_eq!(*size, w.w.size(), "round {round}: the program knows the size");
        }
    }
}
