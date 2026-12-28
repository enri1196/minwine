# Native run B32 of the typing work

Run 52343585249 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025). `source-revision.txt` names the commit of `typed/b-kernel` (a17c2b3ce). The files are as the run made them,
`SHA256SUMS` included.

Asked after the repairs that run B31 led to (D1447): `m11_kernelbase_registry`, `m11_kernelbase_questions2`,
`m11_kernelbase_files` in both widths and `m11_kernelbase_resources`. All parts that are asked of Windows hold in
the first three. `R-strings` of the resources faults as in run B31: the test wrote over its own stack, which it
does no longer.

- `RegEnumKeyExA` cuts a class that does not fit, with a NUL, keeps the size that the program gave and gives the
  key's name. `RegEnumKeyExW` gives neither name nor class, and 0 as the class's size. Both say error 234.
- `RegEnumKeyExW` and `RegEnumValueW` past the last entry are error 259 also when the places are nowhere.
- `RegCopyTreeW` of a key to the key that has it is error 87 in all six cases whose destination is the test's own key,
  and it is no error for `a\c` to `a`. What makes the difference is not known.
- `RegCopyTreeW` of a key to one below it is error 87 after a part has been copied.
- `RegQueryMultipleValuesW` puts each value at a multiple of 4 and takes more than 4,096 values; 65,536 are error 14.
- A link that leads nowhere cannot be opened: error 2. Without the flag for links its own key is not reached.
- The parts that are not checks for Windows (`U-close`, `L-uskey`, `L-registry`) show that it leaks there too and that
  two threads that close one `HUSKEY` destroy the heap.
