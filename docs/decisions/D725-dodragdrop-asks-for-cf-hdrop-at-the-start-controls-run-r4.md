# D725. DoDragDrop asks for CF_HDROP at the start (controls run r4)

- **Status:** active
- **Recorded:** 2026-12-06
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Amends D399 ("The start": "QueryGetData of `DragImageBits`")
and D449 (the drag's start, "EnumFormatEtc and QueryGetData at the
start"). DoDragDrop's start asks the data object one QueryGetData, for
`CF_HDROP` (15), with no target device, DVASPECT_CONTENT, lindex -1 and
TYMED_HGLOBAL. ole32 no longer registers `DragImageBits`, which was
minwine's guess: D399 recorded it as minwine's choice because its run
showed a QueryGetData there but not the format. D449's "Already right"
item, "EnumFormatEtc and QueryGetData at the start", held for the call
but not for its format. Its "Not reproduced" item (the data object's
extra QueryInterface at the start) stands: r4 shows those calls, and
they are still not made.

**Evidence.** Controls run r4 of `m9_mouse_controls`
(`docs/m9-evidence/task28-mouse-controls-r4-windows/`): run 47625263939 of
`m9-inherit-windows`, built from b3b62c39, on Windows Server 2025
Datacenter 10.0.26100.33828. Its data object answers DV_E_FORMATETC to
QueryGetData and E_NOTIMPL to EnumFormatEtc and GetData. Observed:
- `observe controls dd-qgd.1 cf=0x000f name=none ptd=NULL aspect=1
  lindex=-1 tymed=1`: one QueryGetData, for a predefined format (no
  registered name);
- `observe controls dd-qgd-count 1`: the only QueryGetData of the drag;
- `observe controls dd-calls Iecc8691b,I94ea2b94,I2132b005,I00000003,…,I816e5b3e`:
  20 QueryInterface calls on the data object before the first
  QueryContinueDrag, for 15 interfaces (IIDs by their first DWORD;
  `334d391f` five times, `94ea2b94` twice). The 200-character record
  filled with them, so it does not show whether EnumFormatEtc is called,
  nor where it and the QueryGetData fall.

Run r3 (run 47557822114) had shown the device, aspect, lindex and medium;
r4 adds the format.

**Verification.** Controls run r5 of `m9_mouse_controls`
(`docs/m9-evidence/task28-mouse-controls-r5-windows/`): run 47626929981,
built from 893adde3 (this decision's code), on the same Windows build.
Every line passes, `dd-querygetdata-format` among them, and the case's
`windows-evidence` names r5. Its 2000-character record did not fill:
`dd-calls` is 36 QueryInterface calls on the data object, for 28
interfaces (r4's 20 first), then `E1` (EnumFormatEtc with DATADIR_GET),
then `Q` (the QueryGetData). `dd-qgd.1` and `dd-qgd-count` are r4's.

**What changes.**
- ole32 `dragdrop.rs` `ask_formats`: the QueryGetData's `cfFormat` is the
  named constant `CF_HDROP`. The `DragImageBits` registration is removed,
  and with it ole32's import of RegisterClipboardFormatW.
- `m9_mouse_raw.c` checks `dd-querygetdata-format` (the first
  QueryGetData's `cfFormat` is CF_HDROP). Its call record now holds 2000
  characters, and a record that fills ends with `,...`.
- `tests/conformance/m9_mouse_controls/case.txt` cites r4 for the format
  and names r5 as its `windows-evidence`.

**Kept.** EnumFormatEtc with DATADIR_GET, then the QueryGetData, as D399
has it and r5 shows.

**Not done, or not observed (minwine's choices).**
- *The QueryInterface calls.* minwine does not make them. r4 and r5 show
  them, but adding them is outside this decision.
- *What follows a success.* What Windows asks after a QueryGetData that
  succeeds, or from an enumerator that works, was not observed. r4's and
  r5's data object refuses both.

Under minwine the case's `dd-qgd.1` and `dd-qgd-count` lines now equal
r4's and r5's. `dd-calls` is `E1,Q`: r5's end, without the QueryInterface
calls.
