# D601. Message-wait polls are bounded by the measured cost of a wake-up, and burn no processor (amends D600)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M10
- **Amended by:** —
- **Superseded by:** —

**Decision.** D600's long poll of a message wait (a `GetMessage` wait, a
sender's wait for its reply, an inbox thread's wait on its doorbell) is no
longer a fixed 200 µs. It lasts 8 times the host's measured wake-up cost,
at least the engine's 2 µs (D110) and at most 50 µs. As in D600, it applies
only when the thread's last message wait ended within it; otherwise the
wait polls 2 µs and sleeps. D424's rule governs every poll: a poll may cost
a few wake-ups, and never keeps a processor busy, whether its thread is
idle or its partner is slow. The user raised the question on 2026-11-30,
after D600.

- **The measure.** A signaller that wakes a sleeping engine waiter stamps
  the time on the waiter's outcome. The waiter, back from its condition
  variable, folds the gap into a process-wide moving average (weight 1/8;
  a sample above 200 µs counts as 200 µs: a longer one is a host too busy
  to run the waiter, not the cost to learn). `nt_layer::sync::wake_cost`
  reads it. Until a wait has slept, 2 µs is assumed.
- **The factor and the bound.** A poll that fails costs its length, and a
  sleep costs a wake-up, so a poll of a few wake-ups wastes a few wake-ups
  at most. D110 sized its 2 µs poll the same way, from a cost it assumed.
  Eight, not two: a cross-process answer comes through three other
  hand-overs, each a wake-up and some work while the exchange sleeps, and
  the poll must cover them for the exchange to stay awake (D600's
  equilibrium). The 50 µs bound is what one wait may burn on a host whose
  wake-ups are slow, such as a virtual machine.
- **The guard.** `m9_message_cpu` (profile `no-display`, self-checking)
  fails when a thread whose partner works 100 µs between messages makes
  the process use more than 1.5 times its wall time in CPU, or when half a
  second of idleness after 20,000 sends costs a process more than 50 ms of
  CPU, within a process or across two (their inbox threads included).

## Why

D600's rule polled 200 µs after any wait that had ended within 200 µs. It
kept no thread busy while idle, but a thread whose partner answered in tens
to hundreds of microseconds polled through every wait. Measured on the
4-vCPU KVM guest of D600, with a probe whose sender works a set time
between `SendMessageW` calls to another thread's window (3,000 sends;
processors used is CPU time over wall time; the build before D600, D600's,
and this one):

| partner's work | per message, µs | processors used | CPU per message, µs |
|---|---|---|---|
| none | 31.7 / 6.6 / 6.9 | 1.18 / 1.91 / 1.86 | 37.5 / 12.7 / 12.8 |
| 20 µs | 67.2 / 29.9 / 29.7 | 0.97 / 1.92 / 1.83 | 64.9 / 57.4 / 54.3 |
| 50 µs | 97.7 / 62.8 / 87.0 | 0.98 / 1.88 / 1.02 | 96.0 / 118.1 / 88.9 |
| 100 µs | 143.7 / 112.6 / 134.9 | 1.01 / 1.96 / 1.02 | 145.8 / 220.3 / 138.0 |
| 150 µs | 202.1 / 194.0 / 184.1 | 0.98 / 1.70 / 1.05 | 197.4 / 330.2 / 192.4 |
| 250 µs | 349.1 / 325.2 / 342.5 | 0.91 / 1.06 / 0.93 | 316.3 / 344.0 / 319.8 |

An idle half second after the exchange cost each build 1.5 to 5 ms of CPU.
Under D600 a partner of 50 to 150 µs cost a second processor and up to
66 % more CPU per message, for a small gain; here it costs what it did
before D600, and a fast exchange keeps D600's gain. In a fast exchange the
total CPU per message is lower than before D600 in every build: sleeping
and waking costs CPU too (`send-message-process`, measured with `perf
stat`: 78 µs of CPU per message before D600, 41 under it, 43 to 46 here).

A poll of 4 wake-ups with no condition on the last wait was tried first:
on this guest it polled 100 µs (its bound then) on every wait, using 1.29
to 1.57 processors with a partner of 100 to 250 µs.

**The price.** This guest's wake-ups are slow (35 to 94 µs from an idle
vCPU, about 13 µs in an exchange), so its long poll is the 50 µs bound,
which no longer covers a cross-process exchange that has fallen asleep:
`send-message-process` settles at 16 to 26 µs here instead of D600's 9 to
10 (81 before D600). Interleaved medians of seven rounds, ns per operation
(before D600 / D600 / this):
- `send-message-process` 81,170 / 8,911 / 16,310;
- `copydata-process` 78,467 / 10,993 / 11,036;
- `send-message-thread` 26,991 / 6,763 / 6,399;
- `post-message` 1,886 / 905 / 929;
- `event-ping-pong` 760 / 808 / 708 (its spread).

On a host whose wake-up costs about 1 µs, as the 9800X3D of the published
runs suggests (a same-process send of two wake-ups took 1.93 µs), the long
poll is about 8 µs and covers the sleeping cross-process wait of about
5 µs, so that exchange stays awake there. That is an estimate from those
runs, not a measurement on that host.

## Validation

- `m9_message_cpu` passes under `cargo xtask m9-check --profile
  no-display`. Run directly, it fails D600's build (`steady`: 194 units of
  CPU time per 100 of wall time) and passes the build before D600 and this
  one (`docs/m9-evidence/message-cpu/`).
- `nt-layer`'s new `a_woken_sleeper_measures_its_wake_up`.
- The M9 cases, which `cargo xtask conformance` (D600's run) leaves out,
  were run on the same guest with this build:
  - `no-display`: 56 pass; 4 fail only the harness's check of printed
    absolute values (`com_propvariant`, `gdi_draw`, `image_sections`,
    `k32_power`).
  - `physical-desktop`, under a headless Weston (`--backend=headless`): 19
    pass, among them `m9_window`, `m9_msg`, `hooks`, `m9_com` and
    `m9_wnd_state`; 8 fail (`cc_ordinals`, `dwm_attrs`, `m9_dpi`,
    `m9_focus`, `m9_keyboard`, `m9_mouse_raw`, `shell_accept`, `ux_theme`)
    with output byte for byte the same as commit 519a31d's under the same
    compositor, release guest DLLs on both.
  - `nested-wayland` (`m9_launcher`, `m9_second_instance`) was not run
    here: the user takes the remaining checks to the reference PC
    (2026-11-30).

It amends **D600**: rule 1's 200 µs poll is replaced by this one, and its
consequence that "a thread in a message exchange with a fast partner keeps
a CPU busy for up to 200 µs per wait" now reads "for up to 50 µs, and only
while its partner answers within its poll". D600's statement that the
conformance suite passes covered `cargo xtask conformance`, which runs the
cases up to M8; the M9 cases that cover window messages are run here (see
Validation).

## Rules out

- A poll longer than a few measured wake-ups, or longer than 50 µs.
- A long poll after a wait that its partner took longer than the poll to
  answer: it could only have failed.
