# D1407. A typed DLL gains no raw address without a reason

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `cargo xtask check-lints` counts the raw addresses in each guest DLL whose typing is finished, and fails when a DLL has more than `xtask/raw-addresses.txt` records. A new one that has to be a number says why, at the end of its line. The user agreed to the check on 2026-12-27, asking that the types keep the defects out that the typing work removed.

**Why.** The compiler refuses the wrong type, but not `GuestPtr::<Anything>::new(number)`, nor a new function that takes a `u64`. Each of those is a place where the types say nothing, and nothing stopped a later change from adding them to a DLL that had been cleaned.

## What is counted

| count | what | example |
|---|---|---|
| made | a number becomes a pointer | `GuestPtr::new(a)`, `GuestFn::new(f)`, an alias ending in `Ptr` |
| raw | a pointer is a number | the types `Ptr` and `SPtr`, `.addr()`, `wide(…)` |

`use` lines, comments and test code do not count. `guest-common` is not in the list: it is where the types are made.

- **More than recorded** is an error. Either the code takes a typed pointer, or the line ends with `// raw-address: <why it has to be a number>` and is not counted.
- **A marker** without a reason does not count as one, and a marker on a line without an address is an error.
- **Fewer than recorded** is an error too, so that what a change removed cannot come back. `cargo xtask check-lints --record-raw-addresses` lowers the counts. It never raises one.
- **A DLL enters the list** when its typing is merged: `check-lints --record-raw-addresses <dll>`.

## What it does not see

The count is made from the text of a line. A `u64` that holds an address and has another name is not counted, nor is a pointer to the wrong structure. The review of each change looks for those.

**Not in the list yet:** the DLLs that the typing work has not reached, and `msvcp140` and `xaudio2_9`, which others are changing.

**Ruled out.** A list of every line, which each unrelated edit would change. A warning, which nobody reads after a month.
