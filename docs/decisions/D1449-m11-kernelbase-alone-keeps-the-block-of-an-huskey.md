# D1449. M11: kernelbase alone keeps the block of an HUSKEY

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** kernelbase.dll makes, reads, changes and frees the block behind an `HUSKEY`. It keeps a list of the handles that are open, and asks that list, never the block, whether a handle is open. shlwapi.dll asks kernelbase through two private functions. The user approved the two functions on 2026-12-28. This amends D1324 and D1447, and one rule of D1444.

**Why.** An open handle was known by a mark at the start of its block. A closed handle's block is freed memory, which the program may have got since. When it holds the mark there, the DLL took the closed handle as open: it used what stood there as registry keys, and a close wrote into the program's memory and freed it. D1447 made one of two closing threads win by swapping that same mark, which the memory's next owner can defeat. shlwapi read the same mark, and stored keys in the block itself.

**What happens to a handle that one thread closes while another uses it.** It is refused from the close on. A call that has begun goes on with the keys it found, and the last user closes them and frees the block. The uses are counted, as those of a replaced predefined key are (D1447). Without that a call could read or delete a value in a wrong key, one whose handle had got the same number. The close gives the error of closing the keys only when it is the last user.

**The two functions** (kernelbase's `shl_reg.rs`; no program should use them):
- `DWORD minwine_uskey_read(HUSKEY key, HKEY keys[2], PWSTR path, DWORD *length)` gives the user's and the machine's key and the path. The keys are duplicates which the caller closes, so that no close of another thread reaches them. The path goes to the caller's room, and its length is told. No pointer into the block leaves kernelbase. A predefined `HKEY` stands for both keys and has an empty path.
- `DWORD minwine_uskey_adopt(HUSKEY key, HKEY root, HKEY opened)` gives the handle a key for a root that it has none for. Of several threads one is told success. Every other keeps its key and closes it itself.

Both say `ERROR_INVALID_HANDLE` for a handle that is not open.

**shlwapi's side** (typed/c-crt). shlwapi neither reads nor writes the block. `SHRegCreateUSKey`, `SHRegDeleteEmptyUSKey`, `SHRegEnumUSValue`, `SHRegQueryInfoUSKey` and `SHRegWriteUSValue` take the keys and the path of a handle from `minwine_uskey_read`, and so refuse one that is not open. Before this they compared the mark in the block, which for a closed handle is freed memory. After a write that made the key of a root the handle had no key for, `SHRegWriteUSValue` opens that key and offers it with `minwine_uskey_adopt`, so that the handle reads what was written, as Windows does (run 52358195642). Of two threads that do so at once one is taken and the other closes its own key. Before, both were stored one over the other and the first stayed open (1,864 to 1,956 of 2,000 rounds in `m11_shlwapi_new_key`).

Until that side is merged, shlwapi reads and writes the block as before. For it the block keeps its layout, and a close still clears the mark.

**Locks.** A lock guards the list of open handles: a walk along the list and a count, and no call to the NT layer or the heap and no access to the program's memory runs under it. A key is adopted without a lock, by one compare-and-swap in the block, which stays while it is used.

**D1444.** `CreateFile` looked twice at the program's name: once to open the file, once to see whether it ends in a backslash. It now copies the name once and looks at the copy for both. What it answers for a folder stays the same: error 3 when the program's text ends in a backslash, else 5, so `there\` and `C:\` give 3, and `there/`, `C:`, `C:/` and `there\.` give 5. Windows does the same for 49 names in four current directories (`docs/m11-evidence/typed/B36`, `m11_kernelbase_files F-ends`). `FindFirstFile` now gives 123 for `//?/C:` and `\??\C:` too, as for `\\?\C:` (run B36).

**What it rules out.** A pointer into an `HUSKEY`'s block outside `shl_reg.rs`, once shlwapi's side is merged. A test of a handle by what its memory holds.

**Checks.** The parts named here are of `m11_kernelbase_registry`, in both widths:
- `U-stale` (a closed handle whose memory the program has) and `U-used` (one thread closes, another reads) fail on the DLL before in every run, and pass now. In `U-used` the DLL before read a value of another key.
- `U-close` and `U-used`, ten times each and in each width with freed memory filled (D1406): 40 of 40 pass. Each is four seconds of rounds.
- `U-adopt`: two threads offer a key at once, or one offers while the other closes the handle. One is taken in every round, and no handle is left over.
- `U-read`: the path with no room, too little and enough; the keys after the handle was closed; a closed handle, no handle and a predefined key.
- `U-written`: a key that a write through shlwapi has made is read by both DLLs, and is closed with the handle.
- 84 conformance cases of the registry, of files and of shlwapi, on a release set and again with freed memory filled: 84 of 84 both times. The other cases run again with the next area of kernelbase.
- `guest-clippy` in both widths, `check-guest-binaries`, `check-guest-unsafe`, `check-lints`, `api-status --check` (after `--write`) and `decisions --check` pass.
