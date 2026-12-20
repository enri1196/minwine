# D1009. PeekMessage skips work whose result cannot have changed (amends D426)

- **Status:** active
- **Recorded:** 2026-12-20
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** A `GET`/`PEEK`/`FOCUS`/`CURSOR`/`IMM` window call skips three
steps when their result is provably the same as at the last call, and
keeps the D600 order for the steps it runs:

1. **The pointer plan** (`pointer_plan_if_changed`, `crates/runtime/src/mouse.rs`)
   runs only when a key of everything `pointer_plan` reads differs from the
   key taken right after the last plan: keyboard and foreground window, the
   root, raw-input captures and DirectInput exclusive mouse, the clip, the
   hidden cursor, the sent relative and rect state, the topology generation,
   and the root's geometry and view when the plan reads them (keyboard held,
   a root, and a clip or a hidden cursor). `sync_pointer` still plans
   directly.
2. **`present_dirty`** returns when no frame was marked since its last look.
   `Frame::mark` counts marks in a process-wide atomic
   (`platform::video::marks`); the runtime keeps the count it last acted on.
3. **`display_ready`** answers from an atomic once the monitors are known.

`nt_layer::focus::Input::caret` returns a thread's caret without cloning its
whole state, for the IME area.

**Why.** The Witcher 3 trace (2026-12-20) showed its main thread spinning
on PeekMessage during intros, menus and loading: 52M window calls in
150 s, about 45% of that core in our bridge, with `pointer_plan`
(`Topology::rects` and an allocation under a clip and a hidden cursor),
`present_dirty` (a Vec of dirty frames, one lock per frame) and
`display_ready` (the windows lock) on every call.

**Numbers.** `cargo xtask bench --engines minwine --samples 25
peek-message-empty` (a new workload: 1,000,000 empty
`PeekMessageW(PM_REMOVE)` on a visible window), old and new builds
interleaved, median ns per call (IQR):

| build | runs |
|---|---|
| old | 254.9 (2.3), 255.9 (2.4), 255.7 (2.0), 255.3 (2.5) |
| new | 214.5 (3.5), 214.0 (1.1) |

About 16% faster. The workload has no clip and a visible cursor, so it
does not show the larger pointer-plan saving a fullscreen game with a
clipped, hidden cursor gets; a clip variant was not added because it would
confine the real pointer of the machine running it. Gameplay frame rates
do not change: games present through Vulkan, not through the frames
`present_dirty` handles.

**Consequences.**
- D426 amended: a present request dropped while the platform is not yet
  running (or the frame not yet attached) is retried at the next mark or by
  the owner's stale present (`STALE`, 100 ms), not at the next peek. A
  window that draws once at startup may show up to 100 ms late; a window
  that draws again is not affected.
- The skip is only correct while the key covers every input of
  `pointer_plan`. A new input to `pointer_plan` must join `pointer_key`.
  A topology update that changes nothing that matters must still bump its
  generation if it can change the plan.
- The key cache is a thread-local shared by every runtime on the thread: a
  key taken after a plan witnesses an empty plan for any state with that key.

**Left for later, measured but not done.** About 220 ns remain per empty
peek: guest copies (about 30%: a locked add per unleased write and
`rep movsb` for small copies, D312), SipHash on the `u32`-keyed maps of
`Input` and `Imm`, a second `windows` lock in `next`, the separate 48-byte
MSG probe write, and `text_input_plan` on every call.
