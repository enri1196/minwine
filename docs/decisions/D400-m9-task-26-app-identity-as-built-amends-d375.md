# D400. M9 Task 26: app identity as built (amends D375)

- **Status:** active
- **Recorded:** 2026-11-21
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Context.** Slice 9 builds D375's app identity. The user chose D375's
design as written, and no clipboard keeper. A demo exe with a version
resource and an icon ran under minwine on the user's desktop (COSMIC):
- the identity line named the derived and the declared app id, the name
  and version from the version resource, and the icon protocol;
- `WAYLAND_DEBUG` showed `xdg_toplevel.set_app_id` with the app id and
  `set_title` with the window text;
- `minwine desktop-entry` wrote an entry `desktop-file-validate` accepts,
  with the exe's 32 by 32 icon as a PNG.

COSMIC does not offer `xdg-toplevel-icon-v1`, so the line reports it
absent.

**Decision: the identity.**
- *Where it lives.* The rules are in `runtime::identity`, host-tested.
  `validate` and `derived` follow D375's characters and length.
- *Where it comes from.*
  - The display name is the version resource's FileDescription, from its
    first string table, else the file stem.
  - The version is ProductVersion.
  - The runtime makes the identity from the exe it already reads at
    startup, and from `RunConfig.app_id`.
  - A child process has no RunConfig of its own, so it derives its own,
    as D375 says.
- *When the compositor is told* (amends D375). Just before the first
  toplevel, not before SDL video starts: SDL reads the app id when it
  makes each toplevel, so the effect is the same. Popups and dropped lists
  carry none.

**Decision: the icon.**
- *Which images.* A toplevel gets its WM_SETICON icons, else its class's
  (big and small). They are ARGB, smallest first: SDL keeps images below
  the first one's size out, and the larger ones become its alternate
  images for higher scales.
- *When.* When the window is made, after WM_SETICON, and after
  SetClassLongPtr(GCLP_HICON or GCLP_HICONSM) for the class's toplevels.
  It is sent again only when the handles change.
- *Telling the protocol is there.* SDL's error for a compositor without
  `xdg-toplevel-icon-v1` names the protocol, and that answer sets the
  identity line's "present" or "absent". A first window with no icon says
  "not tried". Any other failure is logged once per window.

**Decision: `minwine desktop-entry`.**
- *Its options.* `minwine desktop-entry [--prefix DIR] [--app-id ID]
  [--output FILE] <program>`. `--prefix` is optional (amends D375): it
  defaults to the persistent prefix, as `minwine run` does, and the entry
  always names it absolutely.
- *What the entry holds.*
  - Name is the display name, and Comment the name and version.
  - Exec runs the canonical minwine binary with `run --prefix`,
    `--app-id` (always the effective id, so the windows match
    StartupWMClass) and the program, quoted and escaped as the Desktop
    Entry Specification requires.
  - StartupWMClass is the app id.
  - Terminal is false.
- *The icon.*
  - With `--output`, the largest image of the exe's first RT_GROUP_ICON
    is written beside the file as `<app id>.png`, and Icon names it.
  - An image stored as PNG is copied; a DIB image is converted with
    minwine's own PNG writer (stored deflate blocks).
  - Written to standard output, the entry has no Icon line.
- *Nothing is installed.* The README says how to install it.

**Decision: the clipboard after the program exits.** No keeper process.
The user declined one, so D376's row stands: the data goes with the
process, unless the desktop's own clipboard manager kept it.

**Not yet:** the `m9_focus` fixture's printing of its identity (D375) comes
with the fixture.

**Amends D375** (when the identity is applied, `--prefix` optional, the
icon only with `--output`, the protocol's report).
