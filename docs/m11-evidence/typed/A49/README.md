# Native run A49 of the typing work

Run 52627496826 of `m11-three-games-windows.yml`, 2026-12-29, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1431: the probe of run A48 with the questions that it left open, and the self-checking test `m11_ntdll_except`, each
with its 32-bit form.

- **The test.** Windows passes all of it in both widths.
- **Growable tables (64 bits).** A count over the maximum and an empty range end the process with 0xC0000409. A maximum of 0
  is taken. A bad place for the handle raises 0xC0000005, and the table stays in the list.
- **Callbacks.** An identifier without its two low bits gives 0. A NULL function is taken.
- **Lookups.** `RtlLookupFunctionEntry` that finds an entry raises for a bad or NULL `ImageBase`. `RtlLookupFunctionTable`
  without a table writes nothing.
- **Unwinding (64 bits).** Versions 0 and 3 of the unwind information are read as version 1, the operation 7 and missing
  codes are passed over. minwine's `RtlVirtualUnwind` gives NULL for these and leaves the context alone. A handler's data
  is not written without a handler.
- **Vectored handlers.** One that is put at the end during an exception is called for it, one at the front is not.
- **Registrations (32 bits).** For a ring, and for one that names itself, no handler is called, and the process ends with the
  exception's code. The same happens for a chain that goes down and for one on the heap. That this is the check of the
  whole chain that Windows Server has on (SEHOP) is inferred.
- **Extended contexts.** `RtlGetExtendedFeaturesMask` and `RtlSetExtendedFeaturesMask` raise for a bad place.
