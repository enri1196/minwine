# Native run E3 of the typing work

Run 52829632518 of `m11-three-games-windows.yml`, 2026-12-30, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/guest-dlls` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1436: `m11_ntdll_crt_bounds`, whose 64 checks all pass in both widths, and `m11_ntdll_crt_probe` with two more
parts, "left open" and "printing into a full buffer". Both widths answer the new questions alike:

- **A full buffer:** `_snprintf` and `_snwprintf` end at the first unit that does not fit, before they take the next
  argument; one more unit of the format is read. A buffer that is exactly full does not end them. The `_s` functions
  end behind `count` units, or behind `size` of them when that is the limit.
- **Before a fault:** each unit is in the buffer. A `%s` is measured first, its padding included; `%Z` and `%wZ` are not.
- **A letter that is no conversion** in an `_s` function empties the first unit alone; the rest stays, and the last unit
  of the room is a NUL, in `sprintf_s` too.
- **Counted strings:** `w` alone makes `%Z` wide, in any place among the prefixes; with `l`, `ll`, `L` and `h` it stays
  narrow, and `%IZ` is no conversion. A `%wZ` of an odd length, and a narrow string with a NUL in a wide function, end the
  output with -1; what came before is terminated.
- **Scanning:** `_snscanf_s` and `_snwscanf_s` of a NULL text answer -1, and so does a length of more bytes than an `int`
  counts. `atol` and `_wtol` of NULL are 0; `sscanf` of NULL raises.
- **Case:** `_strlwr`, `_strupr`, the wide ones and the `_s` ones do not write a unit that stays as it is.
