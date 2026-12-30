# D1400. ntdll corrected by the native run

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1416, D1427, D1428, D1436
- **Superseded by:** —

What native run 51923981536 (Windows Server 2025, build 26100,
`docs/m11-evidence/base-api-waves/r1`) shows of ntdll's packages P01, P03 and
P04 replaces the rules D1271, D1272, D1275, D1276, D1277 and D1283 inferred,
took from Learn or phnt, or knew only from Wine. Where the run and Learn
disagree, the run holds. This also amends D346, D771, D984, D987 and D1010.
Decided by the agent that compared the run, and flagged for review in the pull
request.

The sources are the probe `m11_waves_nt_probe` in both widths and the programs
`m11_b_p01_ntdll_*`, `m11_b_p03_*` and `m11_b_p04_*`. *Inferred* marks what the
run does not show. The machine's own values (its product, session, build and
locale) are not copied.

## Argument sizes (amends D1277)

A 32-bit caller loses its stack when these differ. D1277 followed the import
library where it and phnt disagree; Windows agrees with phnt for three:
`LdrAddLoadAsDataTable` takes 20 bytes, `RtlQueryCriticalSectionOwner` and
`LdrInitShimEngineDynamic` 8.

The run also gives the sizes of functions minwine lacks. They stay out, since
a size is no rule for what a function does; a later package takes them from the
probe's section `args`.

## The C runtime (amends D984, D987, D1271, D1272, D1283)

- **Numbers.** `strtol` and its relatives set `errno` out of range (for the wide
  ones inferred). A `0x` without a digit is no number. A negative number out of
  an unsigned type's range is 1. The wide forms read the decimal digits of other
  scripts: four are seen, the others are the Unicode 3.0 scripts with ten digits
  (inferred). `_atoi64` stops at the limits; `atoi` wraps (inferred).
- **Comparisons and classes.** `memcmp` gives the sign alone. The wide classes
  above ASCII are the run's, not CTYPE1's and Learn's as D1283 had them.
  `toupper(-1)` takes the low byte through the ANSI code page.
- **Formats.** In the `_s` functions a character that is no conversion is an
  error: -1 and an empty string. That includes floating point, which D984 and
  D1272 gave `_snwprintf_s`.
- **Failures** of the `_s` copies empty the buffer and leave behind the NUL what
  fitted. `wcstombs` counts the NUL and takes one off.
- `_errno` stays where D1272 put it; Windows has a TLS index.

## Containers, numbers and atoms (amends D1010, D1275, D1276)

- **`RtlCrc32`** is CRC-32C, and `RtlCrc64`'s polynomial follows from the run's
  answers. **`RtlDeleteElementGenericTableAvlEx`** takes the node. All three
  were left out before.
- **Red-black trees with encoded links** work: a link is stored exclusive-or'ed
  with its own place. The insertions and removals return nothing.
- **`RtlUniform`** has Windows' numbers. `RtlRandom` and `RtlRandomEx` move the
  seed as Windows does; their value is not reproducible there, and is ours.
- **`A_SHA_CTX`** begins with the 64 bytes of the block, not with the state as
  the Media Format SDK's `sha.h` has it. The state and then the count behind
  it are inferred.
- **`RtlReleaseResource`** of a resource nobody holds leaves it held. That it
  counts up as for an exclusive holder is inferred.
- **Atoms.** A name of more than 255 characters is not found when it is looked
  up. A room of 2 or 3 bytes is too small and keeps its size.
- Handing `RtlDeleteElementGenericTableAvlEx` an element or a key, which is
  wrong, faults here and there. What is left of the table then differs, and is
  not copied.

## Compression (amends D1275, D1276)

- Decompression passes over an engine beside the format, against phnt and D1276.
  XPRESS_HUFF without a work space is `STATUS_INVALID_USER_BUFFER`, no longer
  refused as a format.
- `RtlGetCompressionWorkSpaceSize` has Windows' sizes in each width; that of the
  maximum engine of XPRESS_HUFF is inferred.
- LZNT1's errors store a size of 0 where Windows does. A fragment ends at the
  data of a short chunk. That a stored chunk's fragment is bounded by the
  input's end is ours.
- Only LZNT1 reports `STATUS_BUFFER_ALL_ZEROS`. A chunk is stored only when it
  would take more than 4096 bytes (inferred). XPRESS refuses 5 bytes and less;
  that 6 are enough is inferred.
- Formats 5 to 8, which Windows has, stay `STATUS_UNSUPPORTED_COMPRESSION`. The
  choice of matches is ours, so compressed bytes may differ.

## Heaps, time and addresses (amends D1277)

- A 64-bit heap of a fixed size keeps blocks up to a page below 1 MiB; that the
  difference is a page is inferred.
- `RtlTimeToElapsedTimeFields` takes negative intervals (beyond one day
  inferred). A cutover date with a year that has passed is none, unless it is
  asked for this year.
- `RtlIpv4StringToAddress`, `RtlIpv6StringToAddress` and their `Ex` forms store
  what they read before an error, and refuse parts of more than 32 bits. ws2_32
  shares the text rules.

## Names and OEM text (amends D1277)

- `RtlGenerate8dot3Name` makes the check digits, long extensions and shortened
  bases of all nine names in the run. A leading space is legal.
- GUID text has small letters. Two empty computer or domain names are not equal.
  `RtlGetParentLocaleName` of a neutral name needs its flag.
- Only the OEM functions that make upper case write code page 437. The others
  write the ANSI code page's bytes, also the counted one for wide text
  (inferred). `RtlUpcaseUnicodeStringToOemString` refuses a character without a
  byte. An empty counted string has no buffer.

## The registry (amends D1277)

`RtlQueryRegistryValues`: a default serves a `REQUIRED` value; a missing subkey
and a missing `OPTIONAL` key fail; a `DIRECT` buffer that is too short is a
success, with its contents left alone (inferred); a list has 2 bytes more. An
entry without a routine or a flag is no error; that it ends the table is
inferred. `RtlQueryRegistryValueWithFallback` answers a short buffer with
`STATUS_BUFFER_OVERFLOW`.

## Waits and pools (amends D346, D1277)

- `RtlDeregisterWait(NULL)` is `STATUS_INVALID_PARAMETER_1`; `UnregisterWait` and
  `UnregisterWaitEx` keep `ERROR_INVALID_HANDLE`.
- `DeleteTimerQueueEx` is pending only for timers it deletes itself, not for ones
  deleted before it, as D1277 read Learn.
- The routine of `RtlSetThreadPoolStartFunc` is never called. A worker that runs
  keeps its priority; that a new one takes the pool's is inferred.
- Windows hangs when a callback waits for itself with `UnregisterWaitEx` or
  `DeleteTimerQueueEx`. minwine answers that it is pending, and keeps doing so.
- In a 32-bit process a wait needs a stack here, and Windows registers one
  without. That gap stays.

## Event tracing (amends D771, D1277)

A classic registration and an event registration are one kind of handle, and
`EtwEventUnregister` ends a classic one. The reverse is inferred. The flags and
level are read out of the handle. A wrong one is `ERROR_INVALID_HANDLE`, and
`EtwTraceMessage` always is. Damaged provider traits are `ERROR_FILE_CORRUPT`, by
the one example in the run; other shapes are inferred. `EtwGetTraceLoggerHandle`
of NULL is 0xFFFFFFFF in the 32-bit ntdll.

## Processes and the loader (amends D1277)

`RtlCreateUserProcess` and `RtlCreateUserProcessEx` work in 32-bit programs too.
A bad token or job is `STATUS_INVALID_HANDLE` or
`STATUS_OBJECT_TYPE_MISMATCH`. `LdrGetDllPath` is empty for flags that name no
directory: Windows' text there is not one, so that is a choice.

## Tests

Programs that ended early on Windows now run each part guarded and write
unbuffered (`tests/guest-progs/m11_guard.h`). `m11_b_p04_heap_checks` could not
start: Windows 11 exports neither `RtlUsageHeap` nor `RtlExtendHeap`, so it looks
them up. Goldens that Wine contradicts moved to the self-checking programs. No
check the run confirms was dropped.

## Not confirmed, for a second run

- What these show after the place they ended: `m11_b_p03_compress2`, `_tables`,
  `_tables2`, `m11_b_p04_heap_checks`, `_loader_checks`, `_path_checks`,
  `_rest_checks`, and `m11_b_p01_ntdll_string` beyond its first two lines.
  `m11_b_p04_system_checks` never ran there.
- Which address `RtlEthernetStringToAddress` reads from `00:1B:63:84:45:E6`:
  Windows succeeds after 11 characters.
- The text `RtlAppendPathElement` makes of `C:`, `a` and `b\`.
- What a `DIRECT` buffer that is too short holds, for a string and a blob.
- The priority a new pool worker starts with.
- The bytes of `RtlUnicodeStringToCountedOemString` for text outside ASCII.
- The order of the state and the count in `A_SHA_CTX`.

The first two are not asserted, and their functions are `partial` in
`api/status.txt`.

## Ruled out

- Copying what Windows leaves behind a call with a wrong argument.
- Making a program's self-wait hang because Windows' does.
- An implementation of a function from its argument size alone.
