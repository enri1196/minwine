# D491. M9 Task 32: the audio-hotplug case key (amends D476)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D495
- **Superseded by:** —

**Decision.** A case of the `audio-loopback` profile may declare
`audio-hotplug` lines. Each adds or removes one null sink,
`minwine hotplug sink`, inside the profile's own PipeWire instance, at a
time on the case clock (D476 item 4). This lets a guest program see a
device arrive and go while it runs, which D481 and D486 could not test.
The key amends D476 item 3's grammar; D470's rules for the instance stand.
It was taken by the agent within Task 32's instructions (the validation
asks for "real device-loss/notification" evidence) and the brief of slice
5.

**1. The grammar** (`case.txt`, parsed in `xtask/src/oracle.rs`):
`audio-hotplug = <add|remove> <ms>`, repeatable.
- The key needs `audio-loopback` in `profiles`, as D476's keys do.
- `<ms>` is whole ms on the case clock, at most 60000.
- The lines come in time order, each strictly later than the one before,
  and alternate, starting with `add`: the node exists between an `add` and
  the next `remove`. At most 8 lines.
- A case may end with the node present; the instance's teardown removes
  it with everything else.

**2. The node.** `add` runs, inside the instance (its environment, D470):
`pw-cli create-node adapter { factory.name=support.null-audio-sink
node.name=minwine-hotplug-sink node.description="minwine hotplug sink"
media.class=Audio/Sink audio.position=[FL FR] audio.rate=48000
object.linger=true }`. `object.linger` keeps the node after `pw-cli`
exits. `remove` runs `pw-cli destroy minwine-hotplug-sink`. These are the
commands Task 31's real-SDL hotplug test already uses
(`crates/sys/tests/sdl_audio.rs`). The harness never sets a default:
WirePlumber's policy decides it, and a program that cares reads it.

**3. The run.** The actions run on a thread of their own, started with
the recorder and the injector (the case clock starts when they are
spawned, D476 item 4). It sleeps until each action's time, then runs
`pw-cli` in a process group of its own, bounded to 5 s, stopped by its
exact PID if it overruns. An action that fails or overruns is a problem of
the case and fails it, with the command named. After the case the thread
is joined before the recorder stops. Nothing runs outside the instance:
the user's PipeWire, pipewire-pulse and WirePlumber are never reached.

**4. Tests.** Host tests cover the grammar (each refusal) and the
commands' arguments. The real run is the `m9_wasapi_hotplug` case (D492).

**Rules out.**
- Hotplug in the user's PipeWire session, or any `pw-cli` outside the
  owned instance.
- Changing the default device from the harness.
- A failed hotplug action counted as a pass.
