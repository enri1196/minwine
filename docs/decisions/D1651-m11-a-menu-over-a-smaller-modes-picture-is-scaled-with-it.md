# D1651. M11: a menu over a smaller mode's picture is scaled with it, in minwine's own windows (amends D1228)

- **Status:** active
- **Recorded:** 2026-12-31
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

In the windows minwine makes itself (D1647), a menu, a list or a tooltip over
a fullscreen window in a smaller display mode is part of that window's picture:
it is at its place of the picture and scaled as much as the picture is. On
Windows the monitor scales the whole desktop, menus too.

D1228 opens a menu "at its place in the picture, in its own size", which is
all that SDL allows. The program then sees the menu in other places than the
user does. In an 800 x 600 mode on a 1920 x 1080 monitor:

- a menu in a menu began in the middle of the first one (SDL also limits its
  place to the mode's size), or apart from it;
- a click beside the menu chose an entry, because the program's menu is as
  large as the picture's scale makes it.

A `wp_viewport` scales the popup's buffer, which keeps the size the program
gave the menu, and positions of the mouse in it are scaled back. Without
`wp_viewporter` there are no smaller modes in these windows.

SDL's windows keep D1228's rule as long as they exist.
