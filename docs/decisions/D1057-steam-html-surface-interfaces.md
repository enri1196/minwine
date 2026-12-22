# D1057. M11: ISteamHTMLSurface 004 and 005, a list of file names, X11 keysyms for keys, and the game's own answer to "is this callback registered?" (amends D787, D1043)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** D1058
- **Superseded by:** —

`STEAMHTMLSURFACE_INTERFACE_VERSION_004` and `_005`, the browser that draws pages into a
game's own textures, are bridged. Every method reaches the user's client except the C++
destructor, which would free an object the client still holds. Three things needed more than a
forward: a list of file names, the native key codes, and the client's question whether the game
has a handler for a callback, which now gets the game's own answer. This is slice S16 of
`docs/steam-bridge-plan.md`.

"Observed" below means read in the code of the Windows and Linux clients on this machine, or
seen in a live run where it says so. "Reference" is Valve's public page for the interface, which
describes version 003.

## The interfaces

| version | slots | forwarded | refused |
|---|---:|---:|---:|
| 004 | 37 | 36 | 1 |
| 005 | 38 | 37 | 1 |

- **Every slot after the first is one further on Linux** (observed: the Windows adapters have 37
  and 38 entries, the Linux ones 38 and 39). MSVC puts a virtual destructor in one slot, the
  Itanium ABI in two.
- **The destructor, slot 0, is refused** (`why=bridge-objects`). On Windows it is MSVC's deleting
  destructor: it frees the 16-byte adapter when bit 0 of its argument is set (observed). The
  flat export `SteamAPI_ISteamHTMLSurface_DestructISteamHTMLSurface` passes 1. The client's table
  still has that adapter and hands it out again, so on Windows the call leaves a freed object in
  use. The Linux slot that does the same is 1. Forwarding would destroy an object the bridge
  holds too, D1051's one ground for a refusal of this kind. It is logged once and does nothing.
- **005 adds** `OpenDeveloperTools`, and a fourth argument to `KeyDown`, a bool that marks a
  system key. Neither is on the reference page. Their widths are those Proton's `lsteamclient`
  passes, their meaning is inferred from the names and the client's code.
- **Callbacks** 4501 to 4516 and 4521 to 4527 are described; the numbers between are not used
  (observed). 4527 is not on the reference page, and its name in our description is ours. A
  callback with a pointer or a 64-bit member after a 4-byte browser handle is converted from the
  Linux packing of 4 to the Windows packing of 8.
- **Mouse buttons and modifiers** are the interface's own numbers and go as they are, as does
  the character of `KeyChar`, which is Unicode.

## The pixels of HTML_NeedsPaint_t

`pBGRA` is given to the game as the client wrote it, with no copy. Reference: it is valid until
`SteamAPI_RunCallbacks` is next called. Observed: the client frees the paint buffers of the last
frame at the start of its next `RunFrame`, which is what `SteamAPI_RunCallbacks` calls. A copy
would cost a whole page of pixels a frame and live no longer. The strings of the other callbacks
are in the client's own ring of return buffers, and are not copied either.

## A list of file names

`FileLoadDialogResponse` takes a NULL-terminated array of names. Each is a file the browser will
open, so D1043's rule applies to each (argument kind `path-in-array`): the thunk makes it
absolute, and the host gives the client its host path.

- NULL, which is the player's "cancel", stays NULL, and an empty list stays empty.
- More than 1024 names, or a name with no host path: one log line without the name, and the
  method returns uncalled.
- A list or a name that cannot be read is an access violation in the game, as on Windows.
- The client copies the names inside the call (observed), so nothing outlives it.

## Key codes

`KeyDown` and `KeyUp` take a "native key code", on Windows a virtual-key code. Both clients pass
the number on unchanged, and the Linux browser process reads it as an X11 keysym (observed: it
has a table from keysyms to virtual keys, and answers 0 for what it does not know). A game's
`VK_LEFT` (25h) would arrive as "%". The argument kind `key` turns the virtual key into the keysym
from which that table makes the same virtual key. A code the table cannot produce becomes 0: the
number as it is could be another key (`VK_APPS`, 5Dh, is the keysym of "]").

## Is this callback registered?

`SteamAPI_Init` gives the client a function that says whether the game has a handler for a
callback. D787 §6 replaced it by one that always says yes. For this interface that is wrong.
Before it posts one of five callbacks the client asks, and when the answer is no it answers for
the game (observed, the same in both clients):

| callback | with no handler the client |
|---|---|
| 4503 HTML_StartRequest_t | allows the request |
| 4514 HTML_JSAlert_t, 4515 HTML_JSConfirm_t | answers yes |
| 4516 HTML_FileOpenDialog_t | answers with no file |
| 4521 HTML_NewWindow_t | removes the new browser |

With "yes" for a game that handles none of them, a page would wait for ever.

- The client asks inside its `RunFrame`, where the bridge cannot call the game. So the guest DLL
  keeps the game's function and asks it about these five on the thread that calls `RunFrame`,
  just before it, once the game has asked for an ISteamHTMLSurface. It tells the host only when
  an answer changed (operation 13, `CALLBACKS_HANDLED`).
- The host's function gives the last answers for the five, and yes for every other callback, as
  before.
- A game that passes NULL has no handlers, as on Windows. NULL now reaches the client.

## Known limits

- **A URL is not rewritten**, as in `ActivateGameOverlayToWebPage`: `LoadURL` passes the game's
  text, and a `file:` URL with a Windows path does not find the file. URLs in callbacks are the
  client's.
- The initial file of `HTML_FileOpenDialog_t` passes as it is. It comes from the page (inferred),
  not from the host's file system.
- The answers to the five questions are those from just before the frame. A handler registered
  or removed by a callback inside it counts from the next frame.

## Checks

- Unit tests: every method of both versions with its arguments, and with NULL for each pointer;
  every callback's layout; the list of names with NULL, no names, too many, one that cannot be
  read and one that cannot be converted; each virtual key through the browser's table; the five
  answers.
- `steam-check --bridge` has five `html.*` lines. What `Init` and `CreateBrowser` start was read
  first: `Init` connects to the browser process the Steam client already runs, and
  `CreateBrowser` makes a browser without a window. The probe loads `about:blank` and no other
  page.
- Live: a browser, its page, a paint of the whole surface whose every pixel could be read, and
  the game's function asked in the frame and only about the five.
- One of the two full probe runs failed on a line of D1052's: the relay network's status was
  no longer 0 at the end. The other full run had 0 after every check, and so had nine runs of
  the `html.*` lines without the game server's. What started it is not known.
- **Not exercised live:** the five callbacks and the client's own answers, a file list, keys and
  the mouse, cookies, the clipboard, `ViewSource` and `OpenDeveloperTools`, which open windows,
  and any method of 004. No game here is known to call this interface.
