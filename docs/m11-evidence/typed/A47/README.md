# Native run A47 of the typing work

Run 52583589321 of `m11-three-games-windows.yml`, 2026-12-29, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1430: `m11_ntdll_texts_probe` with the questions that run A46 left open (from the part `copy_odd` on), and the
self-checking test `m11_ntdll_texts`, each with its 32-bit form. The two widths answer the same.

- **The test.** Windows passes 66 of 68 checks in each width. The other two were wrong about Windows:
  `free.fixed-descriptor-keeps-its-block` (the block of `RtlFreeUnicodeString`'s read-only descriptor is free) and
  `atoms.bad-place-adds-nothing` (an atom whose place is bad is found by its name afterwards). They are in the part `own`
  now. Checks of what this run's probe shows were added to the test after the run: nodes without a parent, the removal
  from the mapping, and three of IPv6 texts.
- **An odd length** of `RtlCopyUnicodeString` is kept, and the terminator is written at the unit in which the text ends,
  when there is room for a unit behind it: the last odd byte is lost.
- **Atom tables.** A look for a name that is not there answers 0xC0000034 without touching the place.
- **The mapping of pointers.** A `CompareValue` or a `PreviousValue` that cannot be used raises, whether the key is there or
  not, and the next query does not end (the lock is still held, as it seems). A bad place of `RtlRemovePointerMapping` raises, and the
  key is gone. One of `RtlQueryPointerMapping` raises and changes nothing.
- **Trees.** A node without a parent that is not the root (in no tree, taken out before, or the only one, taken out before)
  fails fast with code 29 in `RtlRbRemoveNode` and `RtlAvlRemoveNode`.
- **Addresses.** The IPv4 and Ethernet parses write the end before the address. The IPv6 parse writes the groups before
  `::` first, then the end, then the last groups. `RtlIpv6StringToAddressExW` writes the address, the port and the scope,
  in this order. `RtlIpv6AddressToStringExW` writes the size before the text, where the IPv4 form writes the text first.
