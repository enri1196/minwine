# D1069. Exports are read with their directory and found by hint

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

The text of a module's exports (D1065) begins with the whole export directory,
copied in one read. A name or a forwarder string that lies in the directory,
as every linker lays them, is a position in that copy instead of a copy of its
own. An import by name keeps the hint the file gives it, and the loader looks
at that entry of the exporting module's name table before it searches.

## Rules

- What is refused, what is left out and which of two equal names wins stay as
  D969 and D1065 have them. A name outside the directory is appended to the
  text, as every name was before.
- A directory of more than 16 MiB is not copied whole. Its strings are read
  one by one.
- The PE format defines the hint as an index into the exporting module's name
  table. It is a guess and nothing more: the entry has to be the exact name,
  and any other entry, or an index past the table, means the search. The
  loader looks in its own table, where each name is once and leads to its
  first entry, so a hint that hits gives what the search gives.
- The hint is for the module the import names. A forwarder leads to another
  module, where the name is searched.

## Effect

Release builds, interleaved samples, medians, against the build of D1068:

| | before | after |
|---|---|---|
| `minwine run` of `bench_startup` (100 samples, run alone) | 1.712 ms | 1.689 ms |
| `bench_create_process`, per process (40) | 1.658 ms | 1.614 ms |

User cycles of one start: about 3.6 million before, 3.0 million after.

## Tried and rejected

- **`-z pack-relative-relocs` for the host binary** (LLD 23.1.5). It shrinks
  `.rela.dyn` from 797,904 to 4,968 bytes, with 9,928 bytes of RELR, and is
  slower: start-up 1.908 ms (interquartile range 0.048) against 2.007 ms
  (0.049), 100 samples; a child process 1.704 ms (0.014) against 1.792 ms
  (0.011), 60 samples.
- **A host binary at a fixed address**, which would need no relocation. At an
  address above the guest's range it does not link: `crtbegin.o` has 32-bit
  absolute relocations. A low address belongs to the guest.
