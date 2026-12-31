//! Input methods over `text-input-v3` (D1654): each seat has a text input,
//! which is on while the window that has the keyboard wants text (D410), and
//! gives what the user composes and the text that comes of it.

use wayland_client::protocol::{wl_callback, wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::wp::text_input::zv3::client::{zwp_text_input_manager_v3, zwp_text_input_v3};

use super::hold::Rect;
use super::seat::window;
use super::windows::Windows;
use super::{Global, State};
use crate::window::WindowEvent;

/// What an input method makes, up to its next `done`.
#[derive(Debug, Default, PartialEq, Eq)]
struct Draft {
    /// The composition, and the bytes its cursor or its marked part begins and
    /// ends at; negative without a cursor.
    preedit: (String, i32, i32),
    commit: String,
    /// The program shows a composition.
    shown: bool,
}

/// The characters before byte `at` of `text`.
fn characters(text: &str, at: i32) -> i32 {
    text.char_indices().take_while(|(i, _)| i64::try_from(*i).is_ok_and(|i| i < i64::from(at))).count() as i32
}

impl Draft {
    /// What was made counts now for window `id`: the text comes before the
    /// composition that goes on after it.
    fn done(&mut self, id: u64, out: &mut Vec<WindowEvent>) {
        let commit = std::mem::take(&mut self.commit);
        let (text, begin, end) = std::mem::take(&mut self.preedit);
        let ended = self.shown && commit.is_empty();
        if !commit.is_empty() {
            out.push(WindowEvent::Text { id, text: commit, from_key: false });
        }
        self.shown = !text.is_empty();
        if self.shown {
            let (start, length) = if begin < 0 || end < 0 {
                (-1, 0)
            } else {
                let start = characters(&text, begin.min(end));
                (start, characters(&text, begin.max(end)) - start)
            };
            out.push(WindowEvent::Editing { id, text, start, length });
        } else if ended {
            out.push(WindowEvent::Editing { id, text, start: 0, length: 0 });
        }
    }

    /// The input method is off, and its composition gone.
    fn cancel(&mut self, id: u64, out: &mut Vec<WindowEvent>) {
        *self = Draft { shown: self.shown, ..Draft::default() };
        self.done(id, out);
    }
}

/// A seat's text input.
#[derive(Debug)]
struct Input {
    /// The seat's name in the registry.
    seat: u32,
    input: zwp_text_input_v3::ZwpTextInputV3,
    /// The window it is in.
    window: Option<u64>,
    /// It is on, with this place of the text on the window's surface.
    on: Option<Option<Rect>>,
    /// How often it was turned off without the compositor having seen it. What
    /// comes until then was composed before.
    unseen: u32,
    draft: Draft,
}

impl Input {
    fn enable(&mut self, area: Option<Rect>) {
        self.input.enable();
        self.place(area);
    }

    fn place(&mut self, area: Option<Rect>) {
        if let Some((x, y, w, h)) = area {
            self.input.set_cursor_rectangle(x, y, w, h);
        }
        self.input.commit();
        self.on = Some(area);
    }

    fn disable(&mut self, conn: &Connection, qh: &QueueHandle<State>) {
        self.input.disable();
        self.input.commit();
        self.on = None;
        conn.display().sync(qh, self.seat);
        self.unseen += 1;
    }

    /// It is in no window any more, so the compositor has turned it off.
    fn leave(&mut self, out: &mut Vec<WindowEvent>) {
        if let Some(id) = self.window.take() {
            self.on = None;
            self.draft.cancel(id, out);
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct InputMethods {
    manager: Option<zwp_text_input_manager_v3::ZwpTextInputManagerV3>,
    list: Vec<Input>,
    /// The window that wants text, and the place of the text in it.
    wanted: Option<(u64, Option<Rect>)>,
}

impl InputMethods {
    /// Before the first [`InputMethods::add`]. In version 2 a place counts
    /// only with the window's next frame.
    pub(super) fn bind(&mut self, registry: &wl_registry::WlRegistry, globals: &[Global], qh: &QueueHandle<State>) {
        let manager = zwp_text_input_manager_v3::ZwpTextInputManagerV3::interface().name;
        self.manager = globals.iter().find(|g| g.interface == manager).map(|g| registry.bind(g.name, 1, qh, ()));
    }

    /// Seat `global` came.
    pub(super) fn add(&mut self, global: u32, seat: &wl_seat::WlSeat, qh: &QueueHandle<State>) {
        if let Some(m) = &self.manager {
            let input = m.get_text_input(seat, qh, global);
            self.list.push(Input { seat: global, input, window: None, on: None, unseen: 0, draft: Draft::default() });
        }
    }

    /// Global `name` went: a seat, perhaps.
    pub(super) fn remove(&mut self, name: u32, out: &mut Vec<WindowEvent>) {
        if let Some(at) = self.list.iter().position(|i| i.seat == name) {
            let mut i = self.list.remove(at);
            i.leave(out);
            i.input.destroy();
        }
    }

    /// Window `id` is destroyed.
    pub(super) fn forget(&mut self, id: u64) {
        self.wanted = self.wanted.filter(|w| w.0 != id);
        for i in self.list.iter_mut().filter(|i| i.window == Some(id)) {
            (i.window, i.on, i.draft) = (None, None, Draft::default());
        }
    }

    /// Window `id` wants text, or no more.
    pub(super) fn want(&mut self, id: u64, on: bool) {
        if on {
            self.wanted = Some(self.wanted.filter(|w| w.0 == id).unwrap_or((id, None)));
        } else {
            self.wanted = self.wanted.filter(|w| w.0 != id);
        }
    }

    /// The place of the text in window `id`, in its units.
    pub(super) fn place(&mut self, id: u64, area: Rect) {
        if let Some(w) = self.wanted.as_mut().filter(|w| w.0 == id) {
            w.1 = Some(area);
        }
    }

    /// The program ended the composition in window `id`: the input method
    /// begins anew.
    pub(super) fn clear(&mut self, id: u64, conn: &Connection, qh: &QueueHandle<State>) {
        for i in self.list.iter_mut().filter(|i| i.window == Some(id)) {
            if let Some(area) = i.on {
                i.disable(conn, qh);
                i.enable(area);
            }
            i.draft = Draft::default();
        }
    }

    /// Every text input is on and off as the program wants it.
    pub(super) fn settle(&mut self, windows: &mut Windows, conn: &Connection, qh: &QueueHandle<State>) {
        for i in &mut self.list {
            let Some(id) = i.window else { continue };
            let wanted = self.wanted.filter(|w| w.0 == id).map(|w| w.1.and_then(|r| windows.part_on(id, r)));
            match (wanted, i.on) {
                (None, Some(_)) => {
                    i.disable(conn, qh);
                    i.draft.cancel(id, &mut windows.events);
                }
                // One that began without a place need not take one later.
                (Some(area), None | Some(None)) if i.on != Some(area) => i.enable(area),
                (Some(area), Some(_)) if i.on != Some(area) => i.place(area),
                _ => {}
            }
        }
    }

    fn get(&mut self, seat: u32) -> Option<&mut Input> {
        self.list.iter_mut().find(|i| i.seat == seat)
    }
}

impl Dispatch<zwp_text_input_v3::ZwpTextInputV3, u32> for State {
    fn event(
        s: &mut Self,
        _: &zwp_text_input_v3::ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        &global: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_text_input_v3::Event;
        let State { methods, windows, .. } = s;
        let Some(i) = methods.get(global) else { return };
        match event {
            Event::Enter { surface } => {
                i.leave(&mut windows.events);
                i.window = window(windows, &surface);
            }
            Event::Leave { .. } => i.leave(&mut windows.events),
            Event::PreeditString { text, cursor_begin, cursor_end } => {
                i.draft.preedit = (text.unwrap_or_default(), cursor_begin, cursor_end);
            }
            Event::CommitString { text } => i.draft.commit = text.unwrap_or_default(),
            Event::Done { serial: _ } => match i.window.filter(|_| i.on.is_some() && i.unseen == 0) {
                Some(id) => i.draft.done(id, &mut windows.events),
                None => i.draft = Draft { shown: i.draft.shown, ..Draft::default() },
            },
            // It was told of no text around the cursor, so none is to delete.
            _ => {}
        }
    }
}

/// The compositor has seen that a text input was turned off.
impl Dispatch<wl_callback::WlCallback, u32> for State {
    fn event(
        s: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        &global: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(i) = s.methods.get(global) {
            i.unseen = i.unseen.saturating_sub(1);
        }
    }
}

wayland_client::delegate_noop!(State: zwp_text_input_manager_v3::ZwpTextInputManagerV3);

#[cfg(test)]
mod tests {
    use super::*;

    /// What a `done` says after this preedit and commit: `[text start length]`
    /// for a composition and the text itself for a commit.
    fn done(d: &mut Draft, preedit: (&str, i32, i32), commit: &str) -> String {
        d.preedit = (preedit.0.into(), preedit.1, preedit.2);
        d.commit = commit.into();
        let mut out = Vec::new();
        d.done(1, &mut out);
        short(out)
    }

    fn short(out: Vec<WindowEvent>) -> String {
        let one = |e| match e {
            WindowEvent::Editing { id: 1, text, start, length } => format!("[{text} {start} {length}]"),
            WindowEvent::Text { id: 1, text, from_key: false } => text,
            e => format!("{e:?}"),
        };
        out.into_iter().map(one).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn places_are_in_characters() {
        let mut d = Draft::default();
        assert_eq!(done(&mut d, ("にほん", 9, 9), ""), "[にほん 3 0]");
        assert_eq!(done(&mut d, ("にほん", 3, 9), ""), "[にほん 1 2]");
        assert_eq!(done(&mut d, ("にほん", 9, 3), ""), "[にほん 1 2]");
        assert_eq!(done(&mut d, ("にほん", -1, -1), ""), "[にほん -1 0]");
        assert_eq!(done(&mut d, ("にほん", 99, i32::MAX), ""), "[にほん 3 0]", "no such places");
    }

    #[test]
    fn a_composition_ends_once() {
        let mut d = Draft::default();
        assert_eq!(done(&mut d, ("", 0, 0), ""), "", "there was none");
        assert_eq!(done(&mut d, ("ni", 2, 2), ""), "[ni 2 0]");
        assert_eq!(done(&mut d, ("", 0, 0), "你"), "你", "the text is its end");
        assert_eq!(done(&mut d, ("", 0, 0), ""), "");
        done(&mut d, ("ni", 2, 2), "");
        assert_eq!(done(&mut d, ("", 0, 0), ""), "[ 0 0]");
    }

    /// As with Korean, where the next syllable begins as the last one is done.
    #[test]
    fn the_text_comes_before_the_next_composition() {
        let mut d = Draft::default();
        done(&mut d, ("하", 3, 3), "");
        assert_eq!(done(&mut d, ("ㄴ", 3, 3), "하"), "하 [ㄴ 1 0]");
    }

    #[test]
    fn what_is_not_done_goes_with_a_cancel() {
        let mut d = Draft::default();
        done(&mut d, ("ni", 2, 2), "");
        d.commit = "你".into();
        let mut out = Vec::new();
        d.cancel(1, &mut out);
        assert_eq!(short(out), "[ 0 0]");
        assert_eq!(d, Draft::default());
    }
}
