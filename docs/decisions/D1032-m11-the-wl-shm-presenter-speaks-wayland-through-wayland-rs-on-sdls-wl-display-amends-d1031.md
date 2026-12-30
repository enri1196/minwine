# D1032. M11: the wl_shm presenter speaks Wayland through wayland-rs on SDL's wl_display (amends D1031)

- **Status:** active
- **Recorded:** 2026-12-21
- **Milestone:** M11
- **Amended by:** D1035, D1646, D1648
- **Superseded by:** —

The `sys` crate depends on `wayland-client` 0.31.15 with the features
`system` and `dlopen` and no others, and on `wayland-sys` 0.31.11 with
`client` and `dlopen`, both pinned exactly. D1031's presenter
(`crates/sys/src/sdl/shm_present/wayland.rs`) uses them instead of
hand-written libwayland bindings: a `wayland_backend` backend made from
SDL's `wl_display` with `Backend::from_foreign_display`, a `Connection` and
an `EventQueue` of its own, and SDL's `wl_surface` wrapped with
`ObjectId::from_ptr` and `Proxy::from_id`. The user asked for wayland-rs
on 2026-12-21, through the coordinating session. D947's hand-written table
in `sdl/output_order.rs` stays as it is: moving it to wayland-rs is a
possible follow-up, not part of this entry.

## Why these features

- **`system`** (`wayland-backend`'s `client_system`) drives the system
  libwayland-client, the one SDL uses. Only that backend can share a
  `wl_display` another library made; the pure-Rust backend owns its own
  socket.
- **`dlopen`** (`wayland-sys`'s) loads `libwayland-client.so.0` at run time,
  as SDL's `WAYLAND_SHARED` build does, so the `minwine` binary gains no
  link-time library and starts on hosts without Wayland. In a Wayland
  process it gets the library SDL already loaded (same soname).
- **No `log`**: without it `wayland-backend` builds no C shim (its
  `build.rs` compiles `log_shim.c` only with `log`) and `cc` stays out of
  the build. wayland-client then reports its rare internal errors on
  stderr.
- **No `wayland-protocols`**: the presenter needs only the core protocol
  (`wl_registry`, `wl_shm`, `wl_shm_pool`, `wl_buffer`, `wl_surface`).
- **`wayland-sys` by name** only for `is_lib_available()`: with `dlopen`,
  `from_foreign_display` panics when the library cannot be loaded, and a
  host panic ends the process (plan §8, invariant 6). The presenter checks
  first and fails the present visibly instead (D1031's failure rules).

## What the source shows, and what is inferred

Read in wayland-backend 0.3.17 (`src/sys/client_impl/mod.rs`,
`src/sys/mod.rs`) and wayland-client 0.31.15 (`src/conn.rs`,
`src/event_queue.rs`, `src/globals.rs`); observed in the source, not run
against a debugger:

- `from_foreign_display` makes a new `wl_event_queue` on the display
  (`wl_display_create_queue`) and records that it does not own the
  display. Dropping the backend's state destroys only the proxies it
  manages (those it created), then its queue; it calls
  `wl_display_disconnect` only for a display it owns.
- Its dispatch is `wl_display_dispatch_queue_pending` on its own queue,
  and its reads are `wl_display_prepare_read_queue` on that queue followed
  by `wl_display_read_events`. It never dispatches SDL's default queue.
  Events a read of ours takes off the socket for SDL's objects stay on
  SDL's queue; SDL 3.4.20's `Wayland_PumpEvents` dispatches pending events
  whenever its own `prepare_read` fails, so they are not lost
  (`src/video/wayland/SDL_waylandevents.c`).
- Objects it creates from a foreign display get a proxy wrapper set on its
  queue (`wl_proxy_create_wrapper`, `wl_proxy_set_queue`), so the
  registry, `wl_shm`, pools and buffers deliver their events to the
  presenter's queue only.
- `ObjectId::from_ptr` on SDL's `wl_surface` reads the proxy's class,
  id and listener (to tell a proxy wayland-rs manages from a foreign
  one). It sets no listener, no user data and no queue; for a foreign
  proxy the id has no liveness flag. `Proxy::from_id` finds no object
  data for it and keeps none. Requests on it (`attach`,
  `damage`/`damage_buffer`, `commit`) go through
  `wl_proxy_marshal_array` on SDL's proxy. Dropping the handle sends
  nothing and destroys nothing: wayland-client proxies destroy only
  through a destructor request.

Inferred, not observed:

- That SDL's `wl_surface` stays alive while the presenter holds a handle
  on it. wayland-rs cannot tell (no liveness flag on a foreign id), so the
  owner drops the handle (`Presenter::forget`) before
  `SDL_DestroyWindow`, and drops the whole connection
  (`Presenter::teardown`) before SDL's video quits. Both are the callers'
  safety contracts in `shm_present`.
- That a blocking roundtrip at the first present (two of them, as D1031
  planned) cannot deadlock with SDL: both run on the owner thread, so SDL
  is never between its own `prepare_read` and `read_events` then.

## The crates

All MIT, or MIT/Apache-2.0. Eight packages join `Cargo.lock`:
`wayland-client` 0.31.15, `wayland-backend` 0.3.17, `wayland-sys` 0.31.11,
`wayland-scanner` 0.31.11 (a proc macro that generates the core protocol
from its XML at build time), `quick-xml` 0.41.0 (the scanner's), `dlib`
0.5.3 (the `dlopen` loader), `downcast-rs` 1.2.1 and `scoped-tls` 1.0.1.
Their other dependencies (`libloading`, `once_cell`, `rustix`, `bitflags`,
`smallvec`, `log`, `memchr`, `proc-macro2`, `quote`) were already in the
lock at the versions it has. Hashes and the list are in
`docs/dependencies.md` §1l.

## What this rules out

- Hand-written libwayland bindings for the presenter, and wayland-rs
  anywhere outside `crates/sys` (the wrapping of SDL's pointers is
  `unsafe`, which only `sys` may hold).
- The `log` feature, `wayland-protocols` or the pure-Rust backend without
  a new entry.

Amends D1031: its "libwayland-client SDL already loaded (`dlsym`, D947's
pattern, no new crate), on a private `wl_event_queue`" becomes "the same
library through wayland-rs, on an event queue of the presenter's own".
Everything else in D1031 stands.
