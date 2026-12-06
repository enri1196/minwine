# Mouse controls, run 5 (Windows Server 2025)

`m9_mouse_controls.exe` (tests/guest-progs/m9_mouse_raw.c) at 893adde3, built
and run by `.github/workflows/m9-inherit-windows.yml` (run 47626929981,
windows-2025, `programs=m9_mouse_controls`): the artifact's
`m9_mouse_controls` folder as downloaded. Every line passes, among them the
restored `dd-querygetdata-format` check (CF_HDROP, D725). The
`observe controls dd-*` lines record DoDragDrop's start:
- one QueryGetData in the whole drag (`dd-qgd-count 1`), for `cf=0x000f`
  (CF_HDROP), no target device, DVASPECT_CONTENT, lindex -1,
  TYMED_HGLOBAL, as in run r4;
- before the first QueryContinueDrag, in order (`dd-calls`, IIDs by their
  first DWORD; the 2000-character record did not fill): 36 QueryInterface
  calls on the data object, for 28 interfaces, then EnumFormatEtc with
  DATADIR_GET (`E1`), then the QueryGetData (`Q`). The first 20
  QueryInterface calls are r4's.
