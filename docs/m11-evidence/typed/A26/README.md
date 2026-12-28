# Native run A26 of the typing work

Run 52278967522 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

**`m11_bcrypt_faults`** and its 32-bit form (D1435), all checks. As run A25, and:
- a bad size pointer or a bad list pointer of `BCryptEnumContexts` leaves no list; the list pointer is still
  empty when the size faults (`kept.contexts`), so Windows does not give the list first;
- `BCryptEnumContextFunctionProviders`, `BCryptAddContextFunction` and their like leave no copy of a name if a
  later name is bad (`texts.query-function`, `texts.add-function`).

**`m11_ntdll_paths_probe`** and its 32-bit form (for D1426) observe ntdll's paths and environment; nothing in them
is a check. The answers are the same in both widths but for the size of a structure:
- `RTL_RELATIVE_NAME_U` is written whole, 32 bytes in 64 bits and 16 in 32 bits. A failed call leaves it alone and
  sets the part to NULL;
- `RtlDetermineDosPathNameType_U` reads one character more than most types need, and never more than four;
- a full path or a value may be written over the text it was made from: the text is not copied first;
- a value set to NULL is deleted, also if it is not there; a name may begin with `=`, and may not have one later;
- a bad pointer for a result leaves blocks of the process heap behind in most calls.

**`m11_wow64_ntdll_high_heap`** (for D1426): a new heap is below 2 GB there also in a program that may use more, so
`heap.high` and `heap.high-fixed` fail and the others show nothing about a heap above 2 GB.
