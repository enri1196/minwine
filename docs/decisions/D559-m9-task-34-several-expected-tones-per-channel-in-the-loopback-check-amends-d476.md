# D559. M9 Task 34: several expected tones per channel in the loopback check (amends D476)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** A case's `audio-tone` key may name a channel more than once,
when that channel's tones are apart in time: each tone's latest end
(`<to> + <ms>`) comes before the next tone's earliest start (`<from>`) on
the same channel. The 2 % frequency rule applies to two tones whose
windows overlap in time on the two channels (a swap can only show between
them); tones that never sound together may share a frequency. `audio-inject`
keeps one tone per channel. Recorded in slice 4 of Task 34, with the
`xtask` change, for the main session's review: the `m9_xaudio2` fixture
plays seven tones in turn (D558's routes, ratio, operation set and
MS-ADPCM families) and D476 item 3 allowed one per channel.

**The analysis** (D476 item 5, per channel). A channel with several tones
is cut between each tone's latest end and the next one's earliest start
(the midpoint), and each part is checked as D476 item 5 checks a channel:
start window, duration, frequency, peak, the other channel's simultaneous
tone (the swap check), silence around it within its part, no gaps. A
channel without tones must still be silent for the whole capture when the
case declares some. `xtask/src/tone.rs` (`overlap`, `analyse`) and
`xtask/src/oracle.rs` (the case rules) carry it; two tests (`tone`:
`tones_in_turn_on_one_channel`; `oracle`: `au-apart`) and D476's earlier
tests (`au-twice`, `au-three`, `au-close` refused) cover it.

**Amends** D476 item 3's rules "Each key names a channel at most once"
(now: `audio-inject` only) and "Two expected tones must differ in frequency
by more than 2 %" (now: two tones that overlap in time).

**What this rules out.**
- Overlapping windows on one channel (the cut would be ambiguous).
- A swap check between tones that never sound together.
