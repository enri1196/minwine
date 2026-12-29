# D314. M9 Task 20: the process manifest, version, code page and DPI at startup (amends D59, D48)

- **Status:** active
- **Recorded:** 2026-11-15
- **Milestone:** M9
- **Amended by:** D595, D799, D1153, D1198, D1625
- **Superseded by:** —

**Decision.** The runtime reads the exe's manifest on the host before
ntdll's initialization: the exe's `RT_MANIFEST` resource with ID 1 (any
language), otherwise the file `<exe>.manifest` beside it. Resource IDs 2 and
higher give an exe no context, and an external file is not read when an ID 1
resource exists (native run r1). The manifest is parsed and its
dependencies resolved (D313, D316), and the compiled context is placed in
the process and named by `PEB.ActivationContextData`; the system default
context (D316) by `PEB.SystemDefaultActivationContextData`. ntdll derives
the version answer, the ANSI code page and the DPI setting from them during
its process initialization, before any other DLL's.

A manifest that fails to parse or resolve stops the process as Windows
does: `minwine run` reports it and exits with
`STATUS_SXS_CANT_GEN_ACTCTX`; `CreateProcess` of such an exe fails in the
parent with error 14001 (an empty manifest file: 1006, an oversized one:
14105), checked in the launcher before the child is spawned.

**Version (amends D59).** The version `GetVersion`, `GetVersionEx` and
`VerifyVersionInfo` use depends on the root manifest's `supportedOS`
elements, as measured in run r1: the Windows 10 GUID
`{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}` gives the real version, 10.0.19045
(D9); otherwise the Windows 8.1 GUID gives 6.3.9600; otherwise (no manifest,
no element, only Vista, 7, 8 or unknown GUIDs) 6.2.9200. `maxversiontested`
is recorded as a compatibility element of type 3 and changes nothing.
`RtlGetVersion`, `RtlGetNtVersionNumbers` and the PEB stay 10.0.19045 in
every case. D59's rule for programs without a manifest is unchanged; its
"minwine reads no manifests" is what this entry replaces.

**ANSI code page (amends D48).** `activeCodePage` in the 2019
WindowsSettings namespace selects the process's ANSI code page, for
kernelbase (`GetACP`, `CP_ACP` conversions, the A functions) and for
ntdll's ANSI Rtl functions alike. Run r1 measured five values: `UTF-8` in
any case and `foo` give 65001, `Legacy`, `en-US` and `windows-1253` give
1252. The rule applied: `Legacy` (any case) keeps 1252; a value with a
hyphen other than `UTF-8` is taken as a locale name and keeps 1252, the
ANSI code page of every locale minwine has; any other value gives 65001.
Values beyond those five follow the rule, not evidence. The OEM code page
stays 437. The CRT's narrow functions follow through the kernelbase
conversions they use; the CRT's own locale tables are not changed by this
entry.

**DPI.** `dpiAware` (2005 namespace) and `dpiAwareness` (2016) are kept as
settings text in the compiled context, where `QueryActCtxSettingsW` returns
them as written (run r1: `true`, `true/pm`, `maybe`, `PerMonitorV2`). Their
effect on DPI queries is Task 25's, which owns every DPI function; run r1's
mapping (`true`: awareness 1; `true/pm` or PerMonitorV2: 2; anything else:
0) is recorded here for it.

**Rules out:** reading a manifest after any guest code ran; applying a
DLL's own manifest to the process; letting a manifest change what
`RtlGetVersion` or the PEB report.
