# D1035. M11: the KDE output order is read through wayland-rs, its protocol generated from the vendored XML (amends D947, D1032)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** D1648
- **Superseded by:** —

D947's query of KWin's output order (`crates/sys/src/sdl/output_order.rs`)
speaks Wayland through wayland-rs, as D1032's wl_shm presenter does,
instead of hand-written libwayland bindings. `kde_output_order_v1`'s client
code is generated at build time by `wayland-scanner` 0.31.11 (now a direct
dependency of `sys`, pinned exactly) from the protocol's XML, vendored
unchanged in `crates/sys/protocols/kde-output-order-v1.xml`. The query
keeps its own connection: a backend made per query on SDL's `wl_display`
with `Backend::from_foreign_display`, an event queue of its own, dropped
before the query returns. The user approved the port on 2026-12-22, on
the `wl-shm-presenter` branch, with the protocol generated from its XML,
through the coordinating session.

## What stays

The query's behaviour and its surface to `Owner::displays` are D947's and
D950's: the same `query(display) -> Option<Announced>`, `Order`,
`OutputInfo` and `primary_index`.

- It runs on the SDL owner thread, on a private queue, and never
  dispatches SDL's default queue.
- One roundtrip reads the registry. It binds `kde_output_order_v1` at
  version 1 when advertised, then every `wl_output` advertised at version 4
  or later, at version 4.
- Then up to four roundtrips, stopping at the first one after which there
  is no order global or the order's list is complete.
- Every bound object is destroyed with its destructor request
  (`wl_output.release`, `kde_output_order_v1.destroy`). The registry and
  the queue are freed when the backend is dropped.
- A failed roundtrip answers `None`, and so does a display without
  libwayland-client (`wayland_sys::client::is_lib_available()`, checked
  first because a `dlopen` backend panics without it). A compositor without
  the global (sway, COSMIC, GNOME) answers its outputs with no order.
- KWin's `output` and `done` events still go through `Order`.

What the `WAYLAND_DEBUG=client` streams of `gdi_draw.exe display` show,
before and after, under an owned headless sway with two outputs
(`docs/m11-evidence/output-order-wayland-rs/`): the same requests in the
same order with the same object ids, on a queue without a name, and none
on `{Default Queue}`. Those requests are `get_registry`, `sync`, two
`wl_output` binds, `sync` and two `release`s. Only the callbacks' serials
differ (sway's counter). The rest of each stream (SDL's and the
presenter's) differs only in serials, an exported handle and teardown
timing.

## One change: the destructors are flushed

The query now flushes the connection before it returns (a full socket
leaves the rest to SDL's next flush, as the presenter does). The
hand-written query queued its destructor requests and left them to SDL's
next flush. A test compositor on a socket pair (`output_order.rs`'s unit
tests) shows the difference: run against the old code, it gets the same
answers, binds and `sync`s, but no `release` and no `destroy`, because its
client disconnected without flushing. Under SDL its next pump flushed them.
Now they go at once.

## One connection per query, not the presenter's

The query makes its own backend each time rather than sharing the
presenter's `Connection` (`shm_present::wayland::Wayland`):

- The presenter's connection exists only once a window has presented
  through `wl_shm`. It is made lazily, and torn down before SDL's video
  quits (D1031, D1032). Displays are enumerated at start, before any
  window, and on display events, also in processes that present through
  Vulkan only and never open the presenter. Sharing would mean making the
  presenter's wire early, or keeping two paths.
- Per-query state is D947's rule: nothing outlives a query, and KWin sends
  the whole list on every bind.
- The cost is one `wl_event_queue` and three roundtrips per enumeration,
  as before. Enumerations are rare.

Both connections are wayland-rs backends on the same foreign display,
each with its own queue. libwayland keeps them apart, as it kept the old
private queue apart from SDL's.

## libwayland loading

The hand-written query was the only code of minwine's own that opened
`libwayland-client.so.0` besides `wayland-sys`. It used `dlopen` with
`RTLD_NOLOAD`, then `RTLD_NOW | RTLD_LOCAL`, kept the handle forever, and
looked up ten functions and the `wl_registry_interface` and
`wl_output_interface` data symbols with `dlsym`. That code is gone.

Now `wayland-sys`'s loader (`dlopen` feature: `dlib` over `libloading`,
`RTLD_LAZY | RTLD_LOCAL`, once per process) is minwine's only load of the
library. The query and the presenter share it. In a Wayland process it
finds the copy SDL already loaded (same soname). The interface tables
handed to libwayland are wayland-rs's own, generated from its
`wayland.xml` and the vendored XML, not libwayland's exported ones.
libwayland matches interfaces by name, so this changes nothing on the
wire. SDL still loads its own handle through `SDL_LoadObject`, as before.

## `unsafe`

The hand-written module had 25 `unsafe` blocks and an `unsafe impl Sync`:
`dlopen`, `dlsym`, `transmute`s of function pointers, the listeners' raw
`data` casts, `CStr::from_ptr` and every libwayland call. One block is
left, `Backend::from_foreign_display` on SDL's display, with its
`// SAFETY:` comment. The generated code holds the scanner's own `unsafe`
(a `Sync` wrapper of its C tables and a reference to a static), inside the
macro expansion, as in wayland-client's core protocol.

## The dependency and the XML

- **`wayland-scanner` 0.31.11** (`=0.31.11`, no features), MIT, crate
  SHA-256 `338e30461b3a2b67d70eb30a6d89f8e0c93a833e07d2ae89085cd070c4a00ac0`.
  It was already in `Cargo.lock` as wayland-client's proc macro (D1032), so
  no package joins the lock; `sys` now names it. It is a build-time proc
  macro and links nothing into `minwine`. It must stay at the version
  wayland-client 0.31.15 uses, so the generated code fits that
  wayland-client.
- **`kde-output-order-v1.xml`**, copied byte for byte from
  plasma-wayland-protocols 1.16.0 as shipped in the crate
  `wayland-protocols-plasma` 0.3.12 (crate SHA-256
  `2b6d8cf1eb2c1c31ed1f5643c88a6e53538129d4af80030c8cabd1f9fa884d91`,
  `plasma-wayland-protocols/src/protocols/kde-output-order-v1.xml`). File
  SHA-256 `fb7800fa589309d918f16db202d4f95b0632932bda017c0969bdaca21ee28290`.
  `SPDX-FileCopyrightText: 2022 Xaver Hugl`, `SPDX-License-Identifier:
  MIT-CMU`. Its copyright block is kept. The licence text sits beside it in
  `crates/sys/protocols/LICENSES/MIT-CMU.txt`, copied from the same package
  (SHA-256
  `577bcdce29392adc2d1eb2233d999589e2950bd0ea5aa5e6525568794571fead`), as
  the licence asks that its notice go with copies.
- **Not `wayland-protocols-plasma`**: it would bring every Plasma protocol,
  and its `wayland-protocols` dependency, for one interface of two events
  and a destructor.

Recorded in `docs/dependencies.md` §1l.

## Not observed

No KDE compositor runs on this host (cosmic-comp, and sway headless
through `xtask`), so no run has seen KWin's `kde_output_order_v1` through
the new code. That path is covered by unit tests against a test compositor
that speaks the wire protocol by hand on a socket pair, through the real
libwayland-client. They cover:

- an order with `done`, the outputs bound and a version 3 `wl_output` left
  out;
- no order global;
- an order without `done`, given four roundtrips and then left out;
- a display whose compositor is gone, which answers `None`.

The test compositor follows the protocol's XML and D947's description of
KWin. It is not KWin.

## What this rules out

- Hand-written libwayland bindings anywhere in minwine. Wayland code is
  wayland-rs, in `crates/sys` (D1032).
- Taking other Plasma or wayland-protocols interfaces from crates without
  a new entry. The next one is vendored and generated the same way, or
  argued for there.

Amends D947: its "loads the libwayland-client SDL already loaded with
`dlopen` (no new dependency)" becomes "through wayland-rs and
`wayland-sys`'s loader (D1032), with the protocol generated from the
vendored XML". Amends D1032: its "D947's hand-written table … stays as it
is" no longer holds, and `wayland-scanner` is named by `sys`.
