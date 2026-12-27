# D1276. ntdll's containers and compression: reviewed rules and sources

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1400, D1416
- **Superseded by:** —

Amends D1275 after an independent review of its functions: where the two
differ, this entry holds. It follows phnt and \[MS-XCA\] in two places where
D1275's code did not, adds `RtlContractHashTable`, makes two failures visible,
and corrects what D1275 says about its sources. Decided by the agent that
built the package, and flagged for review in the pull request. No native run
was made.

## Rules that change

- **Decompression takes a format and no engine.** phnt: `RtlDecompressBuffer`,
  `RtlDecompressBufferEx` and `RtlDecompressFragment` "accept a format, not
  format-or-engine flags", below 2 is `STATUS_INVALID_PARAMETER` and above 8
  `STATUS_UNSUPPORTED_COMPRESSION`. So `COMPRESSION_FORMAT_LZNT1 |
  COMPRESSION_ENGINE_MAXIMUM` is refused. D1275's code looked at the low byte
  alone, as Wine does. The compressing functions and
  `RtlGetCompressionWorkSpaceSize` still take both.
- **An XPRESS_HUFF match may have a length of 32 bits.** \[MS-XCA\] contradicts
  itself: the encoder of section 2.1.4.3 writes 255, a 16-bit 0 and the length
  in 32 bits for a length of 65536 and more, while the decoder of section 2.2.4
  knows only 16 bits, where 0 is invalid. The form is read, as in plain
  XPRESS. A length that goes past the output is `STATUS_BAD_COMPRESSION_BUFFER`,
  whatever its size.
- **`RtlContractHashTable`** undoes one `RtlExpandHashTable`: the last bucket's
  entries go back to the bucket they were split from, in the order of their
  signatures. As phnt has it, a call removes one bucket, and is FALSE at 128
  buckets and while an ordinary or weak enumeration is active. The table's
  memory for a group of buckets goes back to the heap with the last of them
  (ours). D1275 left the function out because the ledger did; ntdll now
  exports 157 of the package's 160 functions.
- **A resource's wait that fails raises its status**, as with a semaphore that
  was closed or deleted under the waiter. It used to be repeated without end.
  The raise is inferred.
- **A red-black tree with encoded links** is still refused with FALSE, and the
  first refusal of each of the two functions is now logged through
  `MinwineLog`: a caller may not look at the result.
- **`RtlRandom` is `partial`**, as `RtlUniform` is: its numbers are those of
  `RtlRandomEx` (D1010) and not the sequence of Windows.

## Sources, corrected

- D1275 lists Wine's `critsection.c` among the files read. There is no such
  file in Wine's ntdll and nothing was read under that name.
- "A search for no bits answers the hint rounded down to 8, and a query of no
  bits is FALSE" is marked *(Wine)* there. Both are in phnt's remarks, and the
  second is also on Learn's pages of `RtlAreBitsClear` and `RtlAreBitsSet`.
- That `A_SHAFinal` starts the context over is known only from Wine. The code
  called it inferred, and D1275 did not name it.
- That the `RTL_BITMAP_EX` functions exist only in 64-bit ntdll is inferred.
  phnt declares them without a condition.
- The caller of the handle table and hash table functions serializes the calls.
  phnt says so of strong enumerations; for the rest it is inferred.
- D1275's rules for LZNT1 marked *(Wine)* keep that mark: none of them has been
  observed on Windows. Comments and headers of tests that called them Windows'
  behaviour now name the decision.

## Tests

- D1275 says that no test input was taken from Wine. The bytes of its LZNT1
  cases were its own, but the selection and the order of the cases followed
  those of Wine's tests. They are deleted. The new ones are generated from the
  grammar of \[MS-XCA\] section 2.5.1 by an assembler of chunks that computes
  the width of a displacement from the specification's rule: every width at its
  first and last place with the longest displacement and length, each element of the
  grammar, one stream cut at every byte and written into every room, and round
  trips around the size of a chunk.
- `RtlFreeHandle` is now called by the test that `api/status.txt` cites for
  it. The citations of all other functions of the package were checked to be
  calls and not only declarations.

## Ruled out

- Accepting engine bits in the decompressing functions because Wine does.
- Returning from a resource's failed wait as if the lock were held.
