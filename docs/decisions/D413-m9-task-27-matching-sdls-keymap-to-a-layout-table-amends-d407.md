# D413. M9 Task 27: matching SDL's keymap to a layout table (amends D407)

- **Status:** active
- **Recorded:** 2026-11-22
- **Milestone:** M9
- **Amended by:** D1650
- **Superseded by:** —

**Decision.** The comparison D407 describes ("every plain and Shift
character agrees, the most AltGr agreements win") is made precise for what
SDL actually reports, so that the compositor's US, US-International and
Italian keymaps select their own tables. The rule lives in
`crates/keyboard/src/keymap.rs` and its tests build SDL-shaped keymaps from
the three tables.

**Context.** The pinned SDL 3.4.20 (read for behaviour, not copied) builds
its keymap from xkb per USB HID usage and modifier set
(`SDL_waylandevents.c`, the keymap iteration; `SDL_keymap.c`,
`SDL_GetKeymapKeycode`). Four facts matter:
- A dead keysym has no code point, so `SDL_GetKeyCodeFromKeySym` falls back
  to SDL's default (US) keymap: under xkb `us(intl)` the apostrophe key
  reports `'` and `"`, not a dead key.
- A modifier set the key lacks falls back to a lower level: AltGr on a key
  without level 3 reports the plain keycode.
- xkb's `pc` symbols, part of every common keymap, give the ISO key (evdev
  86, set-1 0x56) `<` and `>` whatever the layout; Windows' US table gives
  it `\` and `|` (run r2 `tu-us`, VK_OEM_102). As D407 wrote it, US would
  never match a US keymap.
- During video initialization SDL installs the first keymap without
  SDL_EVENT_KEYMAP_CHANGED (`Wayland_SeatSetKeymap`: no event while the
  display initializes).

**Decision: the rule.**
- *Keys compared:* the character keys of D407 (set-1 0x02 to 0x0D, 0x10 to
  0x1B, 0x1E to 0x29, 0x2B to 0x35, 0x56), reached from SDL's HID usages
  through minwine's table (`scan::from_hid`, from the USB HID usage tables
  and Microsoft's scan code specification; usage 50, the ISO `#` key, is
  0x2B like usage 49).
- *Required:* for every compared key but 0x56, at no modifier and Shift,
  where the table gives one character (not a dead key, not none), SDL's
  keycode is that character. A table cell that is a dead key or empty is
  not compared.
- *Score:* one point per key whose AltGr agrees: the table's AltGr
  character, or none, equals SDL's AltGr keycode taken as none when it is
  not a character or equals the plain keycode (the fallback). One point for
  each of the ISO key's plain and Shift characters that agree.
- *Choice:* the highest score among the tables that meet the requirement,
  ties going to US, US-International, Italian in that order. No table meets
  it, or SDL reported no compared key: the unknown layout of D407.
- *When:* `sys` reports the keymap at its first pump with video, and again
  at every SDL_EVENT_KEYMAP_CHANGED.

**Rules out:** treating SDL's US fallback for a dead key as the layout's
character; requiring the ISO key, which xkb and Windows' US layout type
differently.

**Amends D407:** the comparison and its keys, as above.
