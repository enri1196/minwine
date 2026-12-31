# D1452. M11: searches without case are fast again, and the hashes are Windows'

- **Status:** active
- **Recorded:** 2026-12-31
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** Two things that D1450 left open in kernelbase's shell functions are settled. A search without case compares two letters by their weights without asking for all of them, and answers as before. `HashData`, `UrlHashA` and `UrlHashW` give Windows' values. It amends D1450.

**Letters.** `crt::windows_collation::Letter` is the unit that a search looks for, weighed once; `same_letter` compares two units. Letters and ideographs that most texts are of are compared by their small form when both are of these. Otherwise the weights of letter and accent decide, which `NORM_IGNORECASE` leaves as they are, and only units that have the same ones go through `compare_with`. The run of a unit in the table of weights is found through an index of every sixteenth unit, which is made from that table when the crate is compiled; `CompareString` gets faster by it too. There is no new table of letters of two cases.

One shorter way is ruled out: "no other unit is equal to a common letter" is wrong for more than 700 pairs, U+212A and `K`, U+24FF and `0`, U+205F and the blank, and the compatibility ideographs among them. The test found them.

**The hash.** On 2026-12-31 the user agreed to a table of 256 bytes in the project if no more than a table is needed. No more is. It was observed, and is taken from no source: native run B45 (`docs/m11-evidence/typed/B45/`) asked `HashData` for each byte alone, for 600 places of one byte, for 167 texts and for data in the same memory as its hash. The rule read from it:
- Place `i` of the hash begins as the byte `i`, its lowest 8 bits.
- For each byte of the data, the last one first, every place becomes the table's entry at itself XOR that byte.
- The places are done from the last to the first, and the byte is read again for each. This shows only when data and hash share memory.
- The table is the first 256 places of the hash of a single byte 0. It has every byte once.
- `UrlHash` is the hash of the address in the ANSI code page, in both forms. For a UTF-8 process it was not asked.

It gives every hash of runs B38, B39 and B45. The time grows with the size of the data times that of the hash, as the rule wants.

**What was wrong before beside the values.** A size of -1 wraps around the address in 32 bits. Windows begins before the place of the hash and goes backwards until that faults (inferred: the call faults, and the program in run B38 goes on). minwine wrote forwards over the program's own data, and the program ended: `m11_wow64_kernelbase_shell_random` did so with each of six seeds. It goes backwards now.

**Speed** (nanoseconds a call, best of 3 rounds in turns, old, new):

| | 64-bit | 32-bit |
|---|---|---|
| `StrChrIW` of U+046F in 97 Cyrillic letters | 11,553, 1,121 | 15,246, 896 |
| `StrChrIW` of a Greek letter in Greek | 11,317, 1,110 | 15,089, 870 |
| `StrChrIW` of U+3400 in ideographs | 11,318, 1,415 | 18,254, 1,033 |
| `StrChrIA` of the byte D7 in Latin-1 | 14,563, 1,127 | 19,771, 1,030 |
| `StrRChrIW` of U+046F in Cyrillic | 11,533, 1,112 | 18,662, 1,122 |
| `StrStrIW` of U+046F and x in Cyrillic | 14,841, 2,404 | 19,231, 2,620 |
| `StrRStrIW` of the same | 14,876, 2,406 | 19,302, 2,572 |
| `StrCSpnIW` of two such letters | 29,257, 4,639 | 38,433, 4,971 |
| `StrCmpIW` of two words | 89, 49 | 95, 56 |
| `StrChrIW` of z in Cyrillic | 355, 478 | 341, 406 |
| `StrChrIW` of an ideograph in ideographs | 281, 484 | 307, 407 |
| `StrChrIW` that finds the second letter | 6, 17 | 6, 15 |
| `StrStrIW` of Cyrillic | 671, 687 | 681, 805 |
| `HashData` of 40 bytes to 16 | 35, 290 | 97, 510 |
| `HashData` of 1,000 bytes to 256 | 1,418, 131,526 | 2,388, 124,790 |
| `UrlHashW` of 34 units to 16 | 178, 389 | 210, 481 |
| `UrlHashA` of the same | 117, 328 | 139, 421 |

Before D1450 the first row took 1,253 and 930. A common letter that is looked for among common ones takes longer than on the DLL before, by a fifth to two thirds, and a search that ends at once does because the letter is weighed first. The hashes take the time of their rule. The machine is a shared one, and two rounds differ by up to a third.

**Checks.**
- A test compares `Letter` and `same_letter` with the keys of all 65,536 units: every pair that is not refused at once, and that no pair that is has one key.
- The DLL before and this one answer the same to 2.3 million random searches in each width, two for every unit as the letter among them, and to the 51,000 calls of `m11_kernelbase_shell_more` that make no hash.
- Of those calls the 423 lines with another hash than Windows' are 0 now, and so are those of `m11_kernelbase_shell_random` in both widths.
- `shell::urls` has the filed lines as tests; `m11_kernelbase_shell` `T-answers` has seven hashes, six of which are wrong on the DLL before.
