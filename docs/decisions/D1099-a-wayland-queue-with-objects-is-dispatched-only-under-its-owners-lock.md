# D1099. A Wayland queue with objects is dispatched only under its owner's lock (amends D1089, D1090)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M10
- **Amended by:** —
- **Superseded by:** —

**Decision.** The event queue that holds a window's frame callbacks is
dispatched only under the lock of the state that owns them. A read of the
socket made outside that lock goes through a second queue on the same display,
which has no objects. A host panic prints its place and message on a second
stderr line.

**Why.** A frame's wait (D1089, D1090) reads the socket without the window's
lock, so that a resize or a close can end it. wayland-backend 0.3.17's
`ReadEventsGuard::read` also dispatches the queue it was made on. A frame
callback's `done` destroys its object there, and the crate panics ("NULL user
data on object") when another thread destroyed that object in between. SDL's
owner thread does exactly that when it drops the callback at a resize. The
program then ended with exit 229.

**Measured.** With the compositor at 500 Hz, `m10_gl_contexts` panicked in 10 of
3356 runs before and 0 of 3361 after. A program that resizes all the time while it
swaps panicked in 59 of 112 runs before and 0 of 152 after. The one panic in
717 runs that started the search printed no place. That it was this one is
inferred from its identical output.

**Consequences.**
- The read queues the window's events. The next look, under the lock, runs
  them. A wait is still made without the lock.
- `Link::prepare_read` holds the read of the link's own queue until the second
  one is announced, so no event can arrive unseen between the two.
- The first stderr line of a host panic, its status record and its exit code
  are unchanged. The second line is formatted on the stack and cut at 1024
  bytes.

**Ruled out.** Holding the window's lock during the read: a resize would wait
for the frame. Leaving the callback alive at a resize: a hidden window's
callback may never come (D1090).
