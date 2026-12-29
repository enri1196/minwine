# Native run A46 of the typing work

Run 52577861071 of `m11-three-games-windows.yml`, 2026-12-29, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1430: `m11_ntdll_texts_probe` and its 32-bit form. What ntdll's texts, atom tables, zones, trees, hash tables and
compression do when a pointer of the program's is bad, and when links that lie in the program's memory are broken. Each
part is a process of its own, watched by a debugger for 4 seconds. The two widths answer the same.

- **Texts.** `RtlCopyUnicodeString` keeps an odd length, and writes no terminator behind 0xFFFE bytes.
  `RtlFreeUnicodeString` raises for a read-only descriptor, and here its block was still in use; in run A47 it was free,
  as for the ANSI and UTF-8 forms in both runs. A descriptor without a buffer stays as it is. When the text that an
  allocating conversion reads is bad, the ANSI and OEM ones leave MaximumLength 0 and Buffer NULL, the upper and lower
  case ones Length 0 as well, the others the descriptor as it was.
- **Atom tables.** A bad name, or a bad place for the atom, answers 0xC0000005 and raises nothing. After a bad place the
  atom has no reference (`references 0`), and yet it is in the table: the look for its name with a bad place answers
  0xC0000005, where one for a name that is not there answers 0xC0000034 (run A47).
  `RtlQueryAtomInAtomTable` reads the length first, then writes usage, flags, name and
  length. `RtlGetIntegerAtom` raises.
- **Lookasides.** A bad block raises, and the lookaside can be used afterwards. A foreign block raises too.
- **The mapping of pointers.** The first call, with a `CompareValue` that cannot be read, or the query behind it, does not
  end. The rest of the part has no answer.
- **Trees.** `RtlRbRemoveNode` and `RtlAvlRemoveNode` fail fast with code 29 when the parent does not know the node, when the
  node or its left child names another parent, and when the node is its own parent. A node that is its own child, and splay links
  or prefix tables that go in a circle, do not end. An insertion below a leaf with a wrong parent does nothing special.
- **Generic tables.** When the program's data cannot be read, the node stays in the table, in both forms. A last entry that
  does not know the list's head fails fast with code 3.
- **Hash tables.** Taking an entry out twice, inserting in front of an entry with another link back, and ending an
  enumeration whose link is broken fail fast with code 3. The parts `hash_remove`, `hash_ring` and `hash_expand` broke links
  of entries that are in other chains on Windows, so they say nothing.
- **Compression.** A bad source, room or place raises, no memory is lost, and the bytes before the bad page are written.
- **Addresses.** `RtlIpv4StringToAddressW` writes the end before the address, `RtlIpv4AddressToStringExW` the text before the
  size.
