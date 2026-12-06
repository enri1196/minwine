# Mouse controls, run 4 (Windows Server 2025)

`m9_mouse_controls.exe` (tests/guest-progs/m9_mouse_raw.c) at b3b62c39, built
and run by `.github/workflows/m9-inherit-windows.yml` (run 47625263939,
windows-2025, `programs="m9_mouse_controls m9_ctl_defects_probe"`): the
artifact's `m9_mouse_controls` folder as downloaded. Every line passes. The
run adds the `observe controls dd-*` lines, which record DoDragDrop's start:
- one QueryGetData in the whole drag (`dd-qgd-count 1`), for
  `cf=0x000f` (CF_HDROP, a predefined format: no registered name), no target
  device, DVASPECT_CONTENT, lindex -1, TYMED_HGLOBAL;
- before the first QueryContinueDrag, QueryInterface calls on the data
  object for at least 20 interfaces (`dd-calls`, IIDs by their first
  DWORD). The 200-character record filled with them, so where
  EnumFormatEtc (if called) and the QueryGetData fall in that order is not
  in this run.
