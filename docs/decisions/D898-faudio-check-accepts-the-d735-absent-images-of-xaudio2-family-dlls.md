# D898. faudio-check accepts the D735 absent images of XAudio2-family DLLs (amends D549, D552)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`cargo xtask faudio-check` (D552 item 5) accepts an XAudio2-family DLL in
`target/guest/system32` that is listed in `docs/absent-dlls.txt`, when the
file is byte for byte the export-less image `cargo xtask guest-dlls` writes
for it (`pe::absent_dll_image`, D735). Any other XAudio2-family file there
is still an error, as is a listed name whose bytes differ.

**Context.** D549 ships no XAudio2-family DLL but minwine's own
`xaudio2_9.dll`, and D552's check enforces it by name. D852 (Hogwarts
Legacy) added `x3daudio1_7.dll` and `xapofx1_5.dll` to the absent list,
so `guest-dlls` writes their D735 images and the check has failed since
on files minwine itself generates. The failure went unseen because
`cargo xtask ci` stopped earlier, at the bench manifest count fixed in
799ba7ec, until the `_o_` twins task's close-out on 2026-12-16 reached
it. The user approved the fix that day.

**Consequences.** An absent image carries no code and no exports, so it
is not an XAudio2 implementation and D549's rule is kept: the check names
the absent images it accepted in its report. A real XAudio2-family DLL
from elsewhere, or a hand-placed file under a listed name, still fails.
No guest DLL, loader or runtime behaviour changes.
