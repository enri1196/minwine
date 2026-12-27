# D1313. M11: what a metafile covers comes from its points (amends D1312)

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1414, D1418
- **Superseded by:** —

On a metafile's DC a shape's bounds are computed from its points and its pen. Nothing is rasterised, because such a DC has no pixels. A picture in 0.01 mm can have millions of them: a polygon of 400 000 points took more than 100 seconds to record, and a damaged EMF played into another took half a minute.

Decided by the agent that reviewed package P11, and flagged for review in the pull request. The review's checks are in `tests/guest-progs/m11_b_p11_extents.c`.

**Consequences.**

- The bounds of a clipped shape are the shape's box within the clip's box. They can be larger than the pixels the clip leaves. An open line's last pixel, which is not drawn, is within them. Both are inferred.
- A metafile's DC still ends at 2^20 units from the origin on each side, so recorded bounds do too.

**Rules that were wrong or missing in D1312.**

- *Bitmaps in records.* `biSizeImage` of an RLE bitmap comes from the metafile and is believed only up to the bytes the record has. Otherwise the record is left out. Before, it was read beyond the record: the program crashed, or neighbouring memory went into the new metafile.
- *Enumerating* works on a copy of the metafile, so the procedure may delete the metafile. The records go on (inferred).
- *An empty EMF* plays and answers TRUE. Its frame has no size, so it is placed as if it had one unit.
- *A comment* in an EMF that is played into another one is recorded there. The EMF's case said the opposite, and passed only because the empty EMF it played was refused.
- *Pen widths* are rounded to sixteenths of a pixel after scaling. An EMF is rarely played at exactly its own size, and a pen of two pixels scaled by 1.001 was drawn three pixels wide. The sixteenth is inferred: it is the step of GDI's device coordinates.
- *`SetPixel`* outside the clip is no failure of the record.
- *`DrawFocusRect`* sets the dots within the clip box only, and answers FALSE where more than 65 536 would remain, as on a metafile's DC. Before, a rectangle of two billion pixels did not come to an end. The limit is minwine's own.

- *A round pen* scaled far beyond any surface, as a damaged EMF has it, asked for 64 GB of points. An arc of a widened line has 8192 steps at most, which is enough for a radius of some millions.
- *A blend in a WMF* is drawn on white and recorded as a bitmap (D1312). Beyond 2^26 pixels, or 32 767 on a side, it is drawn coarser and stretched when it is played. A picture taken from a DC is refused with `ERROR_NOT_ENOUGH_MEMORY` beyond 2^28 pixels. Without these limits one call took 4 GB. All three limits are minwine's own.
- *Text* (D1404). DrawText's kerned advances are recorded, and `SetTextCharacterExtra` is in the recorded advances of an EMF, which has no record for it. A ligature that DrawText makes is recorded as its letters.
- *Arcs* (D1404). An arc's rays go from the centre of its whole rectangle. A record's rectangle leaves the right and bottom edges out, so while it is played they are a unit further out. That assumes it was recorded in `GM_COMPATIBLE`; a record does not say (inferred).

**Still open.** The clipboard does not convert between `CF_ENHMETAFILE` and `CF_METAFILEPICT` (Learn lists both as synthesized formats). A record that minwine does not know is left out and `PlayEnhMetaFile` still answers TRUE.
