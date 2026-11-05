`resource_fixture.h` generates a deterministic, valid x64 PE DLL with no entry
point or imports. Tests call `rf_write()` through normal kernel32 file I/O, then
load the file normally. No binary fixture is committed. Its resource tree has a
named type/name, an ANSI CP1252 name, numeric IDs, English and Italian payloads,
a zero-sized resource, and an RT_VERSION VS_VERSION_INFO block (1.2.3.4).

`k32_resources` exercises public resource APIs against the oracle. The separate
`ntdll_resources_subset` case checks the undocumented Ldr ABI and malformed input
choices of D181; these remain partial/unverified on native Windows. Neither
fixture supplies evidence for MUI, data-file loading or full language fallback.

`string_fixture.h` (D183) generates a second such DLL whose only resource is
an RT_STRING table (blocks 1 and 2, US English). `ntdll_rtlmessage21_windows`
loads it to check the RtlLoadString subset, which the oracle Wine does not
export; it is not Windows evidence.
