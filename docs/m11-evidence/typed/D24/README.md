# Native run D24 of the typing work

Run 52278536349 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit 488df96c9 of `typed/d-com-gui`, `seconds=600`. The files are as the run made them, `SHA256SUMS`
included.

Asked: which damaged JPEG files Windows refuses, and with what; what a crash in the program's memory leaves of an
array's locks; what a VARIANT may point to; how the standard font, picture and property frame behave where Microsoft
says nothing.

- **Arrays** (`m11_typed_arrays_probe`): a string, object or VARIANT with a bad address leaves Windows' array locked,
  in `SafeArrayPutElement`, `SafeArrayGetElement`, `SafeArrayCopy` and `SafeArrayCopyData`. `SysReAllocString*` from a
  bad address keeps the old string. `VariantCopyInd` follows one level: an unknown type is 80020008 directly and
  80070057 behind `VT_BYREF`; an array of anything is taken; a record without a description is 80070057.
- **JPEG** (`m11_typed_picture_probe`): a file of less than its headers is 8000ffff, a damaged one 80004005, one with
  sides above 65500 80004005, a bitmap of 2 GB 8007000e. The parts `damaged-1`, `-3` and `-p` took longer than their
  20 seconds and have no answer.
- **Pictures**: only an unknown kind of file is 800a01e1. Metafiles and enhanced metafiles load, draw and are saved.
  A picture is always dirty. With `fOwn`, the last reference ends icons and metafiles, not bitmaps and palettes.
- **Fonts** (`m11_typed_font_probe`) and **frames** (`m11_typed_frame_probe`): the answers are in the files; D1491 says
  which minwine follows.
- The parts `own-*` run the checks of `m11_b_p15_font_own.c` and `m11_b_p15_picture_own.c`, of which run r2 showed
  none. What FAILED there is what those files had inferred and Windows does otherwise. The picture's `own-creating`
  crashes in Windows' ole32.
