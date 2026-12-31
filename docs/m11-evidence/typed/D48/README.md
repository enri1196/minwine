# D48: user32's input functions with bad places, and calls that a message ends

- Run: 53020301679 of `m11-three-games-windows.yml`, commit 085793e7, `seconds=330`.
- Programs: `m11_user32_input_probe` and its 32-bit twin.
- The files are the run's output, unedited.

**Question.** What do the functions of user32 for the keyboard, the mouse, pointers, gestures, the
focus, accelerators and raw input answer for a place that the program cannot use? What do they
answer when a message that they send destroys the window they were about, or raises an exception?

**Answer.** `bad-places` has one line per function: some fail with 998, 87, 6 or 5, others pass the
exception on, and blocks of the process heap are lost then on Windows as well. The other parts:

- `enumerations`: windows that are gone when their turn comes are left out, and the last error is
  1400 afterwards; a thread that does not exist is 87, a window 1400.
- `focus-goes`: `SetFocus` and `SetCapture` answer NULL when the window that they would name was
  destroyed by the message about its loss.
- `menu-key`: F10 or Alt still opens the menu after another plain key; only another
  `WM_SYSKEYDOWN` between press and release stops it.
- `accelerators`: after `WM_INITMENU` the item, the window and the capture are looked at again. A
  key that becomes ANSI keeps its low byte only.
- `key-names`: a size of 0 or 1 still writes the terminating zero (`A` at 0, both at 1).
- `gestures`: configurations before a bad one are taken.
- `idle`: a process that waits for itself gets 1471, a handle that is no process 87.
- `swapped`: with swapped buttons the messages and key states are those of the button that the
  event names.
- `drags`: `DragDetect` ends when the capture goes, also by a sent message.

The two widths differ in one line of `key-names` (a size of 0x7FFFFFFF is refused in 32 bits).
