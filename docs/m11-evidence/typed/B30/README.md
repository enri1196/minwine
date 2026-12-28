# Native run B30 of the typing work

Run 52322351317 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025). `source-revision.txt` names the commit of `typed/b-kernel` (4cfa7e321). The files are as the run made them,
`SHA256SUMS` included.

Asked after the review of the first three areas: what a place that is NULL gives, the old names of `GlobalLock`,
fibers and odd module names (`m11_kernelbase_questions`, parts `Q-places` and `Q-review`, D1445), what run B29 left
open about the registry (`m11_kernelbase_registry`, part `K-more`, D1447), and the tests of the modules and resources
again, all in both widths.

- With NULL for a buffer that is said to have room, most functions fault when the text would fit and give the size that
  they need when it would not. `GetEnvironmentVariableW`, `GetShortPathNameW` and `ExpandEnvironmentStringsW` give
  the size in both cases. `GetTempPathW`, `GetFullPathNameW` and `SearchPathW` fault in both.
- `GetTempFileNameW` without a place for the name faults and makes no file. `PssCaptureSnapshot` without a place
  faults before it looks at the process.
- `WaitForDebugEvent` in a thread that debugs nothing is error 6, whatever the place.
- `GlobalWire` and `GlobalFix` count a lock as `GlobalLock` does, `GlobalUnWire` and `GlobalUnfix` take one away.
  `GlobalWire` of a freed block is error 6.
- `DeleteFiber(NULL)` in a thread that is no fiber faults. `GetCurrentFiber` of such a thread is a small number, not
  NULL.
- `LoadLibraryW`: "." and ".." are error 6; names of dots and spaces error 5, also as data files. A space behind a data
  file's name does not count, a dot does.
- `R-strings` faulted: `LoadStringW` with room for −1 characters. The test catches that now. `F-ref`, which is
  no check for Windows, saw 3 to 5 references of another module: Windows has that race too.

Registry:

- `RegSetValueEx` and `RegSetKeyValue` store the NUL behind a text when it is there, in both character sets and for all
  text types but `REG_LINK`; they add none, and a place behind the text that cannot be read does no harm.
- `RegQueryValueExA` gives the size in bytes of the code page, `RegGetValueA` one more until the buffer is large enough;
  a text without its NUL gets one from `RegGetValueA`, and a list both.
- `RegCopyTreeW` of a key's subkey to that key is error 87, onto itself it is success.
- `RegCreateKeyExW` of a name with a backslash before it is error 161 and gives NULL.
- `RegQueryMultipleValuesA` puts each value at a multiple of 4 and asks for the size in UTF-16.
