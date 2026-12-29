# D1430. M11: ntdll's texts, containers and times hold under threads, bad pointers and broken links

- **Status:** active
- **Recorded:** 2026-12-29
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The texts, conversions, code pages, normalization, address texts, atom tables, memory zones, trees, generic tables, prefix tables, the pointer mapping, dynamic hash tables, bitmaps, compression, digests and times of ntdll.dll take and give typed pointers and statuses. `rtl` keeps its functions over numbers; ntdll's typed exports hand the numbers over in lines that say so. It is the sixth of eight groups of ntdll (D1425 to D1432). It amends D1275, D1277 and D1427.

**What was wrong.** Each was shown on the DLL before by `m11_ntdll_texts` in both widths, unless it says otherwise:
- *Written past a block or a buffer.* `RtlUTF8StringToUnicodeString` and `RtlUnicodeStringToUTF8String` counted a text in one pass and wrote it in another without a limit: a text that another thread makes longer in between is written past the new block. `RtlCreateUnicodeString` answered a text without a terminator in the same way. `RtlCopyUnicodeString` wrote the terminator of a text of 0xFFFE bytes behind the buffer.
- *A block or a region lost for each bad pointer:* the twelve functions that make a new string, `RtlCreateAtomTable`, `RtlCreateHashTable`, `RtlCreateMemoryZone`, `RtlCreateMemoryBlockLookaside`, and `RtlCompressBuffer` and `RtlDecompressFragment`, whose work space was lost (up to 1.2 MB a call).
- *A lock held for ever:* a bad name or place in the atom functions, and a bad block given to `RtlFreeMemoryBlockLookaside`. The next call on the same table or lookaside did not come back.
- *A lock held while the heap is waited for:* that of an atom table and that of the pointer mapping, against D1427.
- *A free string that names a freed block:* the `RtlFree*String` functions freed the block and cleared the descriptor after that, which can fault.
- *An atom that cannot be found again*, because its name was read several times while another thread changed it.
- *Broken links.* A node that its tree does not know was taken out all the same. One that was in no tree, or was taken out before, made the root NULL: the program lost the tree. An entry taken out of a hash table twice, or put next to an entry with a wrong link, damaged the lists further. Links that go round never ended.
- `RtlInsertElementGenericTable` and its AVL form had counted and linked a node before a fault in the program's data, and `RtlCompareExchangePointerMapping` had changed the mapping before it found the place for the old value bad.
- `RtlAnsiCharToUnicodeChar` moved the program's pointer past a byte that it could not read.
- `RtlAnsiStringToUnicodeString` and `RtlUnicodeStringToAnsiString` read the source's descriptor twice, so `Length` could count bytes that were never written (the test shows it in 32 bits; in 64 bits it did not happen).
- *By reading only:* `RtlNormalizeString` and the `RtlIdn*` functions stored the length of one pass and wrote the text of another. The digests held Rust slices over memory that the program may change. The first has a test, which did not fail on the DLL before.

**Rules.**
- A new buffer belongs to the call until the string names it (`strings::in_new_buffer`). What the string has meanwhile, and keeps if the source faults, is Windows' (`Meanwhile`).
- A second pass over a text writes no more than the first one counted, and the length is what was written.
- What `rtl` takes while it makes something belongs to the call until the program has it (`mem::making`, `mem::with_heap`).
- Under a lock of ntdll's own, the memory that `rtl` lacks is not taken: the function answers that there is none, the lock is let go, the memory is taken, and the function runs again (`mem::locked_with_memory`). What it frees waits until the lock is let go. The one NT call under such a lock is the one that pins a zone's pages, which cannot come or go meanwhile.
- The names of atoms are copied before the table is locked, and places are written after it.
- The pointer mapping looks at the places that the program gives before it changes anything. `RtlRemovePointerMapping` does not.
- Links that lie in the program's memory are checked where Windows checks them, and the process ends with `__fastfail` as there: code 3 for lists, 29 for balanced trees. `rtl` has the checks (`balanced::{avl_is_known, rb_is_known}`, `hash_table::insert_checked`).
- A walk along such links ends the process with the same code when it has read more links than any call needs: 2^16 in a balanced tree, 2^26 in a prefix table, 2^31 elsewhere.

**Answers as native runs A46 and A47 show them** (`docs/m11-evidence/typed/`), changed here:
- *Texts:* `RtlCopyUnicodeString` keeps an odd length, and writes a terminator only when there is room for a unit. After a source that cannot be read, `RtlUpcaseUnicodeString` and `RtlDowncaseUnicodeString` with a new buffer leave an empty descriptor, the ANSI and OEM conversions one with its old length, no room and no buffer, and the other functions the one that there was. The `RtlFree*String` functions leave a descriptor without a buffer as it is.
- *Atom tables:* a bad name or place answers 0xC0000005 and raises nothing. `RtlQueryAtomInAtomTable` reads the length first and then writes the references, the flags, the name and the length. `RtlGetIntegerAtom` raises.
- *The mapping:* with a bad place, `RtlRemovePointerMapping` raises and the key is gone.
- *Trees:* `RtlRbRemoveNode` and `RtlAvlRemoveNode` end the process with code 29 when the parent or a child does not know the node, and when a node without a parent is not the root.
- *Lists:* `RtlInsertElementGenericTable`, `RtlInsertEntryHashTable`, `RtlRemoveEntryHashTable` and `RtlEndEnumerationHashTable` end it with code 3 when a neighbour does not know the entry.
- *Address texts:* the IPv4 and Ethernet parses store where they stopped before the address. `RtlIpv4AddressToStringEx` writes the text before the size, the IPv6 form the size first. `RtlIpv6StringToAddressEx` writes the port before the scope.

**Different from Windows, and left so.** `m11_ntdll_texts own` checks most of these.
- Windows leaves the new block behind when the descriptor cannot be written, in all string functions but `RtlDuplicateUnicodeString`, and the blocks of `RtlCreateAtomTable` and `RtlCreateHashTable`.
- `RtlFreeUnicodeString`, `RtlFreeAnsiString` and `RtlFreeUTF8String` clear the descriptor first here, so a descriptor that cannot be written goes on to name a block in use. On Windows the block is free (for `RtlFreeUnicodeString` run A46 found it in use, and run A47 free).
- An atom whose place is bad is not in the table. Windows keeps it without a reference.
- After a bad `CompareValue` or `PreviousValue`, Windows' mapping never answers again.
- `RtlFreeMemoryBlockLookaside` still answers `STATUS_INVALID_PARAMETER` for a foreign block and for one that is freed twice. Windows raises for the first and answers success for the second.
- A generic table does not have the new element when the program's data cannot be read. On Windows it has.
- Links that go round do not end on Windows.
- `RtlIpv6StringToAddress` stores the whole address and then where it stopped. Windows stores the last groups after that.

**Inferred.** That the ANSI forms of the address functions write in the order of the wide ones. That `RtlDeleteElementGenericTable` and enumerations need no other checks than those of the lists. The numbers of links after which a walk is given up.

**Not asked:** which of two bad arguments in one call Windows finds first. `RtlNormalizeString` and `RtlIsNormalizedString` answer 0xC000000D now for some such calls that raised before.

**Shared code.** `rtl::compress` read the code lengths of an XPRESS Huffman block twice. When another thread changed them in between, an index was out of range and the process ended (a scratch program showed it within ten seconds in 64 bits). They are read once now. The user agreed to this change of shared code on 2026-12-29. It makes unpacking neither faster nor slower beyond what the measurement varies by (256 bytes, 4 KiB and 64 KiB: +2 %, -4 %, +3 %).

**Proof.** Old and new ntdll were given the same 100,000 random calls in each width over 128 functions and kinds of container, 17,513 of them with a bad pointer. 235 differ in each width: 51 calls of `RtlCopyUnicodeString` with an odd length, and 184 with a bad pointer, whose answers are those above. The same calls (20,000 in each width) and the tests answer the same on a build that fills freed memory. Nine wrong uses of the new types do not compile.

**Speed.** The least of 7 interleaved runs, each the best of 15 rounds, in ns. Slower are:
- *Atoms.* The name is copied before the lock, and an atom that is added takes its memory outside of the lock, which costs a second look.
- *Trees and hash tables.* A node or entry is checked before it is linked or taken out, and a walk counts its links.
- *Two 32-bit conversions,* `RtlMultiByteToUnicodeN` and `RtlAnsiStringToUnicodeString`. Their loop has the same instructions as before; its place in the DLL is another one (D324).
- *A string with a new buffer in 32 bits,* and the CRC-32 of a short buffer, whose bytes are copied in pieces of 256.

| call | 64 before | 64 now | 32 before | 32 now |
|---|---|---|---|---|
| `RtlMultiByteToUnicodeN.64` | 27.1 | 28.1 | 32.0 | 48.3 |
| `RtlUnicodeToMultiByteN.64` | 49.0 | 48.7 | 104.2 | 110.7 |
| `RtlUTF8ToUnicodeN.64` | 198.1 | 212.0 | 275.6 | 273.5 |
| `RtlUnicodeToUTF8N.64` | 128.0 | 144.2 | 113.0 | 112.0 |
| `RtlInitUnicodeString.64` | 25.7 | 25.6 | 24.6 | 24.0 |
| `RtlInitAnsiString.64` | 24.9 | 25.3 | 24.7 | 23.8 |
| `RtlEqualUnicodeString.ci.64` | 321.5 | 281.1 | 290.1 | 274.9 |
| `RtlEqualUnicodeString.64` | 33.9 | 34.8 | 46.0 | 34.5 |
| `RtlCompareUnicodeString.ci.64` | 333.1 | 294.1 | 283.6 | 336.8 |
| `RtlCopyUnicodeString.64` | 5.3 | 5.5 | 6.9 | 6.5 |
| `RtlUpcaseUnicodeString.64` | 104.3 | 92.8 | 104.1 | 108.1 |
| `RtlAnsiStringToUnicodeString.64` | 33.1 | 32.8 | 36.4 | 53.0 |
| `RtlAnsiStringToUnicodeString.alloc` | 67.0 | 67.0 | 83.7 | 93.3 |
| `RtlCreateUnicodeString.alloc` | 62.6 | 64.2 | 69.5 | 80.0 |
| `GenericTableAvl.insert+delete` | 61.3 | 68.4 | 57.2 | 73.4 |
| `GenericTableAvl.lookup` | 17.9 | 18.8 | 13.9 | 15.2 |
| `GenericTable.insert+delete` | 90.9 | 96.2 | 103.6 | 127.6 |
| `GenericTable.lookup` | 24.4 | 23.9 | 24.4 | 27.4 |
| `HashTable.insert+remove` | 9.4 | 11.5 | 11.4 | 17.4 |
| `HashTable.lookup` | 5.2 | 7.2 | 6.8 | 11.4 |
| `RtlRb.insert+remove` | 26.8 | 39.1 | 36.2 | 53.4 |
| `Atom.add+delete` | 133.8 | 224.8 | 159.8 | 364.5 |
| `Atom.lookup` | 53.3 | 64.0 | 50.0 | 84.4 |
| `RtlFindClearBitsAndSet+Clear` | 56.3 | 56.3 | 87.1 | 88.6 |
| `RtlTestBit` | 2.3 | 2.0 | 1.7 | 1.7 |
| `RtlComputeCrc32.64` | 115.8 | 122.3 | 119.2 | 147.5 |
| `RtlComputeCrc32.64k` | 182,496 | 181,100 | 158,736 | 184,750 |
| `RtlQueryPerformanceCounter` | 27.1 | 27.8 | 29.2 | 29.1 |
| `RtlTimeToTimeFields` | 17.8 | 17.9 | 29.7 | 29.9 |
| `RtlCompressBuffer.lznt1.64k` | 270,567 | 278,900 | 311,600 | 311,167 |

**Tests.** `m11_ntdll_texts`, `m11_ntdll_texts own` and their `m11_wow64_` forms. Windows ran the first in both widths (run A47): it passes 66 of the 68 checks that the test had then, the other two are in the part `own` now, and the checks that came later are of what `m11_ntdll_texts_probe` shows in the same run. In `crates/rtl`: `balanced`'s unit tests, with nodes that their tree does not know, and `compress`'s, with code lengths that change when they are read again.
