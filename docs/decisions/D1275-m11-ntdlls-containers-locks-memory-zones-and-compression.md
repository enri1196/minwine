# D1275. M11: ntdll's containers, locks, memory zones and compression

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1276, D1400, D1416, D1425, D1430
- **Superseded by:** —

ntdll exports 156 of package P03's 159 functions (D1270): bitmaps, splay, AVL and red-black trees, generic tables, prefix tables, the pointer mapping, dynamic hash tables, atom tables, handle tables, `RTL_RESOURCE` locks, memory zones, block lookasides, MD4, SHA-1, CRC-32, random numbers and compression. The public structures keep their documented layouts in both widths (`docs/abi.md`). The algorithms are in `crates/rtl` over a `Memory` trait (typed addresses of either pointer width), which ntdll implements with `ptr.rs` and the tests with a byte vector.

Decided by the agent that built the package, and flagged for review in the pull request.

**Sources.** Learn, the SDK headers and phnt for prototypes, layouts and remarks; \[MS-XCA\] 10.0 for the compression formats; RFC 1320 and FIPS 180-4; `sha.h` of Microsoft's Windows Media Format SDK for `A_SHA_CTX`. No native run was made: every item under "Inferred" is open.

Wine was read for behaviour: `rtl.c`, `rtlbitmap.c`, `crypt.c`, `atom.c`, `handletable.c`, `sync.c` and `critsection.c` of its ntdll, that DLL's tests `rtl.c`, `rtlbitmap.c` and `atom.c`, and advapi32's tests `crypt_md4.c` and `crypt_sha.c`. No ReactOS file was opened. No code, table or test input is taken from them. A first version of the tests had LZNT1 byte strings of Wine's tests, and `RtlUniform` had constants known only through Wine; both were replaced before the package was finished, and the inputs that resembled Wine's (atom names, table sizes, the splay tree, insertion orders) were chosen anew. Goldens are Wine 12's output for our own programs; what Wine lacks or answers otherwise is in self-checking cases (D49). The rules whose only source is Wine, or what its tests record of Windows, are marked *(Wine)* below.

**Rules.**

- *Bitmaps.* The `*Ex` functions exist only in 64-bit ntdll. Wine 12's functions for the longest clear runs return wrong runs, so those are self-checked. A search for no bits answers the hint rounded down to 8, and a query of no bits is FALSE *(Wine)*.
- *Generic tables.* The compare, allocate and free routines are called as documented; the deletion of an element steps the `RestartKey` of an AVL enumeration back to its predecessor.
- *Hash tables.* 128 to 8,388,480 buckets, grown one at a time by linear hashing. `RtlExpandHashTable` is FALSE while an enumerator is in the table. A strong enumeration leaves nothing in the table. The directory's layout is ours.
- *Atom tables.* `#` and digits is an integer atom, 255 characters are the most a name has (Learn on `AddAtom`). Leading zeroes may make a number longer than that; `#0` and `#49152` are `STATUS_INVALID_PARAMETER` with atom 0 *(Wine)*. `RtlCreateAtomTable` with a table there already succeeds and keeps it (phnt; Wine 12 fails).
- *Handle tables.* An allocated entry is cleared (phnt; Wine leaves its link). The pages are committed at once and taken into use one at a time, because D682 has one way to get pages; the host backs them when they are touched.
- *Resources.* The last release hands the lock over, to a waiting writer first, else to all waiting readers. The owner's shared acquisition counts as one more exclusive one.
- *Memory zones.* `RtlLockMemoryZone` locks each segment's pages with `NtLockVirtualMemory`.
- *Compression.* LZNT1, XPRESS and XPRESS_HUFF both ways. `RtlDecompressBuffer` refuses XPRESS_HUFF and `RtlDecompressFragment` all but LZNT1, as Learn says. For LZNT1, what \[MS-XCA\] leaves open is as follows *(Wine)*: a match that does not fit the output is `STATUS_BAD_COMPRESSION_BUFFER` while literals are cut; a chunk's signature is ignored; a short chunk in front of another is filled up with zeroes; in `RtlDecompressFragment` a short plain chunk is an error, and an offset behind a short chunk's data gives zeroes up to 4096. The caller's work space is not used: a program that brings its own idea of its size cannot be overrun. The compressed bytes differ from those of Windows where \[MS-XCA\] leaves the choice of matches open; its XPRESS examples come out the same.

**Earlier decisions.** Pages come from `VirtualRegion`, blocks from the heap owner (D682), structures are read by typed fields (D688, D716), contexts work as D971 has it for MD5, and the lock calls are D1111's. D862's global and local atom tables are not touched.

**Dependencies.** `rtl` now uses the workspace's pinned `sha1` for `A_SHAUpdate`, as D971 did with `md-5`, and in its tests the pinned `md4`. No crate is new to the workspace.

**Inferred, for a native run to settle.**

- `RtlAvlInsertNodeEx` returns 1 when the tree grew; a balance of −1 is 3 in the two low bits of `ParentValue`.
- `RtlRbInsertNodeEx` and `RtlRbRemoveNode` return TRUE. Both refuse a tree whose `Encoded` bit is set, with FALSE and no change, because the encoding is undocumented: they are `partial`.
- `RtlLookupFirstMatchingElementGenericTableAvl` writes a NULL key without a match, and a compare result that is none of the three counts as equal.
- `PfxFindPrefix` follows Learn's page for `RtlFindUnicodePrefix`.
- `RtlRandom` and `RtlUniform` give the sequence of `RtlRandomEx` (D1010), not that of Windows. phnt says that the first shares its implementation; Learn says of the other only that it uses "D. H. Lehmer's 1948 algorithm", which that is. The constants of Windows' `RtlUniform` are known only through Wine, so they are not used, and it is `partial`. `RtlUdiv128` raises `STATUS_INTEGER_DIVIDE_BY_ZERO` for a divisor of 0.
- An entry inserted with the reserved signature 0 gets 1.
- `RtlPinAtomInAtomTable` answers `STATUS_INVALID_HANDLE` for no such atom.
- Readers join readers although a writer waits, and the release of a resource nobody holds does nothing.
- `RtlFreeMemoryBlockLookaside` answers `STATUS_INVALID_PARAMETER` for a block that is not one in use; a zone that is not locked answers `STATUS_NOT_LOCKED` to an unlock.
- `STATUS_BUFFER_ALL_ZEROS` is for all three formats. The work space sizes are 4096 bytes. `UncompressedChunkSize` is ignored: LZNT1's chunks are always 4096 bytes. XPRESS_HUFF needs the exact uncompressed size.

**Left out, with the reason.**

- `RtlCrc32`, `RtlCrc64`: polynomial, seed and final inversion are undocumented, and a wrong checksum would be silent.
- `RtlDeleteElementGenericTableAvlEx`: the sources disagree on whether its argument is a key or a node, and a wrong guess corrupts the table.

**Tests.** Unit tests in `crates/rtl`; `m11_b_p03_bitmap`, `_trees`, `_tables` and `_compress` against Wine, the same names with `2` self-checking, all for x64 and x86.

**Ruled out.** An empty `RtlContractHashTable` or a checksum by guess; keeping the containers' logic in ntdll, where the host cannot test it.
