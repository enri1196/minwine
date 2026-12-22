# D947. On KDE the primary monitor is the one KWin announces first in its output order (amends D824)

- **Status:** active
- **Recorded:** 2026-12-17
- **Milestone:** M11
- **Amended by:** D950, D1031, D1035
- **Superseded by:** —

**Decision.** minwine's primary monitor is the output the compositor
announces as the user's primary, when it announces one; else the output at
the compositor's logical origin (D824 rule 1); else the one SDL calls
primary; else the first. KDE's KWin announces it through
`kde_output_order_v1`: on bind it sends one `output` event per output,
each naming a `wl_output.name` (the connector, `DP-1`), then `done`; the
first name of a completed list is the primary. The primary monitor then
holds the virtual screen's origin, as Windows' does, and the other
monitors are placed around it, at negative coordinates when they are left
of or above it. GNOME, COSMIC and sway announce nothing of the kind and
keep D824's rule.

The user chose to work on this on 2026-12-17, from the tester's report.

## Why

- "The primary monitor contains the origin (0,0)" (Learn, *The Virtual
  Screen*). minwine already placed monitor 0 at (0, 0) and the others
  relative to it; only the choice of monitor 0 was wrong.
- D824 took the output at the compositor's origin, because SDL's primary
  flag on Wayland is not the user's (on COSMIC and sway it named another
  output). SDL 3.4.20's Wayland primary is GNOME's DBus answer or a
  heuristic that prefers a landscape, high-resolution output
  (`Wayland_GetPrimaryDisplay`), so it is no source either.
- On KDE the origin is not the primary. The tester's report of Clair
  Obscur: Expedition 33 (minwine 0.0.0-14, KDE Plasma on Wayland) has a
  portrait 2160x3840 output at logical (0, 0) and KDE's primary, a
  landscape 2560x1440 output, at (2160, 1020). minwine made the portrait
  output primary: the game went fullscreen there and snapped back to it
  when moved. With this rule the landscape output is the primary at
  (0, 0)–(2560, 1440), the portrait one at (−2160, −1020)–(0, 2820), and
  the virtual screen is (−2160, −1020)–(2560, 2820).

## The protocol's warning

`kde_output_order_v1`'s description says it is a desktop environment
implementation detail that regular clients must not use, and that it may
change without a version bump. minwine uses it anyway: it only reads the
order, and it is the only source of KDE's primary on Wayland. If KWin
changes it incompatibly, the query fails and D824's rule applies again.

## How

- `crates/sys` (`sdl/output_order.rs`) reads the order on SDL's own
  `wl_display`, on SDL's owner thread, each time the display list is read
  (at start and on SDL's display events). It loads the libwayland-client
  SDL already loaded with `dlopen` (no new dependency) and works on a
  private event queue, so SDL's queue is never dispatched. It binds the
  global only when the registry advertises it, binds the `wl_output`s
  (version 4) for their names, descriptions and positions, and roundtrips
  until `done`; it destroys everything before returning. No state is kept
  between reads: they are rare, and KWin sends the whole list on every
  bind. No library, no global or no `done` means no announced primary.
- SDL names a Wayland display by its `wl_output` description and does not
  give its `wl_output` name, so the announced name is matched to SDL's
  display through the description, the position deciding between equal
  descriptions (identical monitors), else through a description that
  names the connector.
- The flag travels as `DisplayInfo::compositor_primary` and
  `display::Output::compositor_primary`, separate from SDL's `primary`;
  the platform's display list carries both in its flags byte.

## Rules out

- Using SDL's primary on KDE: it is a guess (above).
- Setting SDL's display priority hint from the order: it must be set
  before SDL's video starts, and SDL's primary would still not be what
  `Topology::update` asks first.
- Reading KDE's configuration files or KScreen's DBus service: the
  compositor's own announcement is current and needs nothing else.

## Files

- `crates/sys/src/sdl/output_order.rs`, `crates/sys/src/sdl.rs`: the
  query and the matching.
- `crates/platform/src/video.rs`: the flag in the display list.
- `crates/display/src/topology.rs`: the primary rule and the tester's
  layout as a test.
- `crates/runtime/src/geometry.rs`: the flag into `Output` and the window
  trace.
