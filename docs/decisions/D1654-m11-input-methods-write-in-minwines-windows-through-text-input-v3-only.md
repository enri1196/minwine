# D1654. M11: input methods write in minwine's windows through text-input-v3 only (amends D410, D418)

- **Status:** active
- **Recorded:** 2026-12-31
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

minwine's own windows (D1647) take text from input methods through the
compositor's `zwp_text_input_manager_v3` and in no other way. This is
decision E of `docs/plans/wayland-without-sdl.md`, which the user called
sound on 2026-12-30.

**Context.** D410 has the composition from SDL. SDL uses text-input-v3 where
the compositor offers it, and otherwise speaks to ibus or fcitx over D-Bus.
Of sway, COSMIC, KWin, Mutter and gamescope only gamescope does not offer it.

**What it does.**
- Each seat has a text input. It is on while the window that has the keyboard
  wants text, by D410's rule, and gets D410's area on the window's surface.
- What the input method sends counts at its `done`: first the text, then the
  composition that goes on after it. SDL passes both on as they come, so a
  text that comes with the next composition, as with Korean, ends that one.
- When the keyboard leaves the window, or the text input goes off, the
  program's composition is cancelled. SDL leaves it open.
- ImmNotifyIME's end of a composition turns the text input off and on, so the
  input method begins anew. What was on its way is dropped. SDL's
  `SDL_ClearComposition` does nothing on Wayland.
- Text around the cursor is not told, so an input method cannot delete it.

The rest of D410 and D418 stands: the messages, their parameters, the target
and the area.

**Consequences.** Without the protocol there is no input method, and the log
says so. Keys, dead keys and compose sequences work without it (D1650).

**Rules out:** ibus, fcitx or another input method over D-Bus.
