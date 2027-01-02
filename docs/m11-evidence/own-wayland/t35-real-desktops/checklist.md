# T35: the checklist for a real desktop

For each desktop: KDE, GNOME, COSMIC, and nested gamescope if you use it. Install the newest commit of
`feat/wayland-windowing` and start the programs with `MINWINE_WINDOWS=own`. If something is wrong, start it once
more without the setting, which uses SDL's windows: that tells whether the new windows are at fault.

Write `ok`, `wrong: what you saw`, or `not tried`. Two programs are enough: a game, and a program with menus and
text fields (SumatraPDF, 7-Zip's file manager, an installer).

| | what to do | right when | KDE | GNOME | COSMIC | gamescope |
|---|---|---|---|---|---|---|
| 1 | Drag the window by its title, and an edge to size it | it follows the mouse, the picture is not stretched or torn | | | | |
| 2 | Maximize, restore, minimize, bring it back | the size returns, and clicks land where the mouse is | | | | |
| 3 | Snap it to half the screen | it fills that half | | | | |
| 4 | Game: fullscreen, windowed, fullscreen again | the picture has the right size and the mouse is right in both | | | | |
| 5 | Game: fullscreen on the second monitor | it goes to that monitor and back | | | | |
| 6 | Alt+Tab out of the fullscreen game and back | the mouse is free outside, held again inside, no key stays down | | | | |
| 7 | Game: look around with the mouse for a minute | no jumps, no edge that stops you | | | | |
| 8 | Open menus and lists, also near the screen's edge | they appear at their place, a click elsewhere closes them | | | | |
| 9 | Switch the keyboard layout and type accents or dead keys | the right letters | | | | |
| 10 | Input method, if you use one (Chinese, Japanese, ...) | the candidates appear at the text, the text arrives | | | | |
| 11 | Copy text from a Linux program into the Windows one, and back | the same text | | | | |
| 12 | Unplug and plug the gamepad while playing | it works again | | | | |
| 13 | GNOME only: minwine's own title bar | it looks acceptable; its three buttons, double click and right click work | | | | |

Please note the desktop's version, the monitors (size, scale, refresh rate) and the graphics card.

## Results so far

- 2026-12-31, the user, The Witcher 3 through Steam at 3440x1440 (desktop not noted): fullscreen, windowed and the
  switch between them right, the mouse held and its clicks right, since `b64653fb`.
