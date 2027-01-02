# D426. M9 Task 27: presents wait for a finished redraw, and layouts are kept (amends D337)

- **Status:** active
- **Recorded:** 2026-11-24
- **Milestone:** M9
- **Amended by:** D1009, D1655
- **Superseded by:** —

**Context.** The first hands-on keyboard session (`m9_keyboard.exe hands`,
D405's physical runs) reported two problems:
- the Edit control's text flickered;
- each Backspace took visibly long to delete.

Under D337 every GDI call that draws into a window's frame asks the
platform owner to present it, and the owner presents as soon as it wakes.
An Edit redraw is several calls: the caret hidden, the background filled,
the text drawn, the caret shown again. So the owner showed states the
program never meant to show, such as the erased background before its
text: the flicker.

Each present also waits in SDL_RenderPresent, on the thread that pumps SDL's
events. A redraw split into several presents delayed both the picture and
the next keys: the lag. A count during the session ruled out a repaint
loop: idle, each control painted once in six seconds.

On Windows, GDI draws into the window's surface and the compositor shows it
at the display's refresh. A redraw that takes a fraction of a millisecond
almost never shows half done.

**Decision.**
- *Drawing marks, it does not present.* GDI drawing into a frame records
  the changed rectangle, as D337 says, and the time the frame became dirty.
  It no longer asks the owner to present.
- *Finished redraws present.* The runtime asks the owner to present every
  dirty frame of the process when a thread retrieves messages
  (GetMessage, PeekMessage) and at EndPaint. These are the points where a
  Windows program has finished what it was drawing.
- *Nothing waits forever.* The owner also presents, at each pass of its
  loop (at least every 8 ms while video runs), a frame that has been dirty
  for 100 ms or more. A program that draws without retrieving messages, a
  game loop or a long computation that updates its window, is still shown
  about ten times a second. The bound is longer than a slow redraw: a first
  bound of 16 ms presented half of one in the debug build (the third
  session: one flicker when a U+007F was deleted).
- Unchanged from D337: the whole frame is presented after SDL's show, on
  expose and on pixel-size changes; requests coalesce; nobody waits for a
  present.

**Decision: kept layouts.** The second session's log still showed key-ups
waiting 450 to 700 ms, always after Ctrl+Backspace had put U+007F into the
line (a plain Windows Edit inserts it, run r3).
- An Edit keystroke measures its line several times. `keep_caret`,
  `point_of`, `line_x` and the redraw each ask for the whole line's or a
  prefix's extents.
- Each measurement shaped the text again through cosmic-text.
- A character no installed font has, such as U+007F, sends cosmic-text
  through its font fallback on every shaping.

Measured on the host:

| Build | Plain text | With U+007F |
|---|---|---|
| Debug, which the hands-on session ran | about 2 ms | about 12 ms |
| Release | about 80 µs | about 400 µs |

So the text engine (`text::Engine`) keeps its 64 latest layouts, keyed by
face, size, weight, slant and text, and a repeated measurement is not
shaped again. A changed line is shaped once per keystroke for each string
asked.

**Rules out:**
- a present per GDI call;
- presenting only at message retrieval (a program that never retrieves
  would never be shown);
- double-buffering every window in the runtime. The frame is already the
  back buffer, and SDL's texture the front one.

**Amends D337:** when presents are requested.
