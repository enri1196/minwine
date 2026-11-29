# D495. M9 Task 32: the audio-default case key (amends D476, D491)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D497
- **Superseded by:** —

**Decision.** A case of the `audio-loopback` profile may declare
`audio-default` lines. Each makes `minwine test sink` or `minwine hotplug
sink` the default sink of the profile's own PipeWire instance, at a time
on the case clock (D476 item 4), by setting WirePlumber's configured
default with `pw-metadata` inside the instance. This lets
`m9_wasapi_activate` (D496) check that a following client (D494) moves
with the default, which slice 5's `audio-hotplug` key could not: WirePlumber
does not make an added sink the default by itself (Task 31's real-SDL
hotplug test moves it with `wpctl set-default`). It amends D476 item 3's
grammar and D491, whose "Rules out" excluded "Changing the default device
from the harness": the harness may now change the default, only through
this key and only inside the owned instance. D470's rules for the instance
stand. Taken by the agent within Task 32's instructions and slice 6's
brief.

**1. The grammar** (`case.txt`, parsed in `xtask/src/oracle.rs`):
`audio-default = <test|hotplug> <ms>`, repeatable.
- The key needs `audio-loopback` in `profiles`, as D476's keys do.
- `<ms>` is whole ms on the case clock, at most 60000.
- At most 8 lines.
- The `audio-default` lines come in time order, each strictly later than
  the one before (as D491's lines do), and no `audio-default` time equals
  an `audio-hotplug` time: the actions of both keys run in time order on
  one thread.
- `hotplug` may only be named while the hotplug sink exists: after an
  `audio-hotplug = add` and before the next `remove`.
- The last `audio-default` line names `test`. Every guest case of a
  profile run shares one instance (`xtask/src/m9check.rs`), and
  WirePlumber remembers a configured default (D476 item 2's comment), so
  a case that moves the default puts it back for the cases after it.

**2. The action.** Inside the instance (its environment, D470):
`pw-metadata -n default 0 default.configured.audio.sink
'{ "name": "<node.name>" }' Spa:String:JSON`, with `minwine-test-sink` or
`minwine-hotplug-sink`. That is the metadata `wpctl set-default` writes;
naming the node avoids looking its id up first. WirePlumber's policy then
makes the node the default (`default.audio.sink`), which SDL follows.
`pw-metadata` joins the profile's tools (D476 item 2): without it the
profile is absent (`skip-feature-absent`), as without the others.

**3. The run.** The actions run on the thread D491 item 3 made for
`audio-hotplug`, merged with its actions in time order, each with the
same bound (5 s), process group and exact-PID cleanup. A failed or
overrun action fails the case, with the command named. Nothing runs
outside the instance: the user's PipeWire, pipewire-pulse and WirePlumber
are never reached.

*The recorder stays on the test sink (amends D476 item 4).* WirePlumber's
`linking.follow-default-target` (on by default) moves a stream whose
target is the default sink to the next default. D476's recorder targets
`minwine test sink`, the default, so the first run of
`m9_wasapi_activate` recorded the hotplug sink's monitor while that sink
was the default (tone B appeared in the capture at 4.1 s). The recorder
therefore runs with `node.dont-reconnect = true` beside
`stream.capture.sink = true`, which WirePlumber's linking scripts read as
"do not move this stream": it records the sink it names, whatever the
default. Its other behaviour is unchanged. SDL's own streams are left to
WirePlumber's default policy: a following stream is moved by SDL (D468),
and WirePlumber's move of SDL's stream on the default goes the same way.

**4. Tests.** Host tests cover the grammar (each refusal above) and the
command's arguments. The real run is the `m9_wasapi_activate` case (D496).

**Rules out.**
- A default change in the user's PipeWire session, or outside the owned
  instance.
- A case that leaves the shared instance's default on another sink.
- A failed default action counted as a pass.
