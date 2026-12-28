# D497. M9 Task 32: fixed streams stay on their PipeWire node, a patch to the pinned SDL (amends D225, D495)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D1026, D1033, D1100, D1105, D1420
- **Superseded by:** —

**Decision.** Every PipeWire stream that SDL opens on a specific node
(`target.object` set) also carries `node.dont-reconnect = true`, so the
session manager never moves it to another device. This is one small
patch to the pinned SDL 3.4.20, a committed file with its own SHA-256
that `cargo xtask sdl-build` verifies and applies to a fresh copy of the
verified archive. The archive pin does not change. With it a *fixed*
WASAPI client (`IMMDevice::Activate`, or an endpoint's SWD path; D483
item 1, D494) stays on its endpoint when the default device changes, as
on Windows; *following* clients keep moving with the default, through
SDL's own migration. Taken by the agent within Task 32, on the main
session's brief of 2026-11-28, after the evidence below.

**Windows.** Microsoft Learn's "Automatic Stream Routing" (read
2026-11-28, D494): the stream moves to the new default only for a client
made from `DEVINTERFACE_AUDIO_RENDER` or `DEVINTERFACE_AUDIO_CAPTURE`
through `ActivateAudioInterfaceAsync`. A client activated on an endpoint
is bound to that endpoint: it keeps playing there when the default
changes, and it is invalidated (`AUDCLNT_E_DEVICE_INVALIDATED`) only when
that endpoint goes (D467, D483). A default change never moves it.

**The divergence it removes.** minwine opens a fixed client's stream on
SDL's physical device for its endpoint (D467, D468:
`Target::Device`), and SDL's PipeWire backend names that node in
`target.object` (`src/audio/pipewire/SDL_pipewire.c`, `PIPEWIRE_OpenDevice`).
It leaves `PW_KEY_NODE_DONT_RECONNECT` commented out on purpose, so that
users can move SDL's streams with PipeWire tools. WirePlumber 0.5.19 then
treats such a stream as PulseAudio does: when a rescan finds it linked to
its `target.object` while that node is the default, `checkFollowDefault`
(`/usr/share/wireplumber/scripts/lib/linking-utils.lua`, called from
`linking/prepare-link.lua` while `linking.follow-default-target` is on,
its default) writes `target.node = -1` for it in the default metadata, and
`linking/find-defined-target.lua` then ignores its `target.object`: at the
next default change the stream follows the default. Measured in the
`audio-loopback` profile's own instance with the new case
`m9_wasapi_fixed` (below), before this patch: the fixed client's 5 s tone
(left 880 Hz at 0.5) reached `minwine test sink` from 64.0 ms to 3029.3 ms
only (2965.3 ms, peak 0.5000; right channel silent), and was cut when the
harness made `minwine hotplug sink` the default at 3000 ms; the program
itself saw no error (the stream was never invalidated). xtask:
`left 880 Hz: lasts 142328 frames, 240000 declared`. Logs:
`target/m9/task-32/logs/wp-m9check-before.log`, `wp-capture-before.log`.

**1. Following clients are SDL's own (why this cannot break them).** SDL
3.4.20 opens only physical devices: a logical device opened as the
default sits on the current default's physical device, whose stream also
names its node. When the default changes, PipeWire's metadata
(`default.audio.sink`/`source`) reaches SDL (`metadata_property`,
`change_default_device`), and `SDL_DefaultAudioDeviceChanged`
(`src/audio/SDL_audio.c`) moves every logical device `opened_as_default`
to the new default's physical device, opening a new stream there, and
leaves the others ("not opened as a default, leave it on the current
physical device"). A following stream therefore never relied on
WirePlumber's move (D468's "default migration", D474 item 5, D494).
`m9_wasapi_activate`'s following client, `platform`'s and `sys`'s real-SDL
hotplug tests are the check.

**2. The patch.** `xtask/patches/sdl-3.4.20-pipewire-dont-reconnect.patch`
(SHA-256 in `xtask/src/m9.rs`'s `SDL_PATCHES` and `docs/dependencies.md`
§5): inside `PIPEWIRE_OpenDevice`'s `if (node)` branch, after
`PW_KEY_TARGET_OBJECT`, it sets `PW_KEY_NODE_DONT_RECONNECT` to `"true"`.
Only there: a stream whose node lookup failed has no target, goes to the
default and keeps WirePlumber's default policy. The changed code carries a
comment marking it as altered from upstream (Zlib licence's third
condition). Nothing else in SDL changes.

**3. The build (amends D225).** D225 built SDL from the upstream archive
as shipped; it now builds it with minwine's patches. `sdl-build` checks
the archive (unchanged pin) and each patch against its pin, unpacks the
archive into `target/deps/sdl3-patched/`, applies the patches with
`patch -p1 --batch --fuzz=0` (a patch that does not apply exactly stops
the build), and writes a stamp naming the archive and patch hashes; a tree
whose stamp matches is reused. A new tree removes the old CMake build
directory and runs `cargo clean -p sdl3-sys` (debug and release), because
`sdl3-sys`'s build script does not watch the static library and cargo
would keep linking the old one. The tree `fetch-tools` unpacks
(`target/deps/SDL-release-3.4.20/`) stays as upstream ships it. `xtask`'s
test `the_sdl_patches_match_their_pins` fails when a patch changes
without its pin.

**4. The test.** `tests/guest-progs/m9_wasapi_fixed.c` and the case
`m9_wasapi_fixed` (oracle = no, profile `audio-loopback`): a client from
`IMMDevice::Activate` on `minwine test sink`, the default, plays one 5 s
tone; the harness adds the hotplug sink at 2 s (a rescan while the
stream sits on the default, which arms WirePlumber's follow), makes it
the default at 3 s, and puts the test sink back and removes the hotplug
sink after the tone. The program checks that it saw the default move with
at least 1 s of the tone still to write and that every call succeeded;
xtask checks the whole tone on the test sink's monitor, without gaps, and
the right channel silent. Natively there is no harness: the program
prints `observe native yes` and skips both families.

**5. What it removes (amends D495 item 3).** D495 item 3 left SDL's
streams to WirePlumber's default policy; a stream on a specific node is
now pinned there, as D495 pinned the recorder. The cost: a user can no
longer move minwine's streams to another device with PipeWire tools
(`pavucontrol`, `pw-metadata target.object`, a WirePlumber rule). WirePlumber's
linking scripts skip a dont-reconnect stream that is already linked. That
matches Windows, where a default change or the user's choice of a new
default does not move a fixed client's stream either. When the node goes,
WirePlumber destroys the stream instead of moving it ("target not found",
`prepare-link.lua`); SDL learns of the removal from the registry as before
and disconnects the device, so D467's invalidation of a fixed client and
SDL's migration of a following one are unchanged (`m9_wasapi_hotplug`,
`m9_wasapi_activate`).

**Rules out.**
- Setting `node.dont-reconnect` for every stream of the process with
  `PIPEWIRE_PROPS`: it would also reach a stream with no target, and the
  environment leaks to child processes.
- An SDL hint for it: SDL 3.4.20 has none (its PipeWire backend reads only
  the app name, icon, stream name and role hints).
- Hand edits under `target/deps`, or a patch applied with fuzz.
- Changing the archive pin for this patch.
