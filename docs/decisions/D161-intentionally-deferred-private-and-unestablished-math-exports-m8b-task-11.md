# D161. Intentionally deferred private and unestablished math exports (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Eleven D122 DLL/name pairs remain unimplemented by decision, not oversight:
`_dexp`, `_fdexp`, `_ldexp`, `_o__fdexp`, `_o__ldexp`, `_dnorm`, `_fdnorm`,
`_o__dnorm`, `_fpieee_flt`, `_except1` and `_o__except1` (ucrtbase). Each is a
private or compiler-support helper whose x64 observable behaviour (output,
input mutation, return code, exception-record/handler contract, `_o_`
signature) is not established by Microsoft headers or documentation. D122
already requires actual Windows evidence before the `_dexp`/`_dnorm` family is
written. None appears in `api/scope.txt`, the M8b corpus or any conformance
case; no retained corpus program depends on them.

Wine behaviour is not evidence (it is neither Windows nor verified against
it) and is not consulted or copied. No signature is inferred from a name or
`_o_` prefix. The names stay absent from `exports.def` and `api/status.txt`, so
inventory reports them `missing`; they are not promoted or stubbed.

Closing condition for Task 11 is amended accordingly: every retained export
other than these eleven has an implementation, and the remaining unsettled
behaviour of the other exposures stays `partial` with its evidence gap named.
The deferral is lifted by a Windows capture of the behaviour (the standalone
capture-probe pattern from D160) or by a primary Microsoft contract. Revisit
after Task 12 only if a corpus program starts importing one of them.
IMPLEMENTED remains 7.

### D161 addendum: first actual-Windows existence capture (2026-11-01)

The `windows-capture` workflow (`.github/workflows/windows-capture.yml`) ran
`tools/windows-capture/export_probe.c` on a GitHub `windows-latest` runner.
The raw output is retained at
`tools/windows-capture/evidence/ucrtbase-6.2.26100.33648-deferred-exports.tsv`.

Recorded environment: Windows NT build 26100 (platform 2) and
`C:\Windows\system32\ucrtbase.dll` version 6.2.26100.33648. The probe loaded
the DLL, called `GetProcAddress` for each of the eleven D161 names, and made no
export calls. `probed=11`, failed loads or malformed lines `0`.

| Name | Present | RVA |
| --- | --- | --- |
| `_dexp` | yes | `0xe7510` |
| `_fdexp` | yes | `0xe7980` |
| `_ldexp` | yes | `0xcb580` |
| `_o__fdexp` | yes | `0xba060` |
| `_o__ldexp` | yes | `0xbb3c0` |
| `_dnorm` | yes | `0x29a20` |
| `_fdnorm` | yes | `0x2aeb0` |
| `_o__dnorm` | yes | `0xb9d50` |
| `_fpieee_flt` | yes | `0xdf4d0` |
| `_except1` | yes | `0x25460` |
| `_o__except1` | yes | `0xb9ea0` |

Status: the existence question is answered for this build. The deferral is
NOT lifted. Each name's signature, return value, input/output mutation, flags,
errno and handler behaviour remain unestablished, and no signature may be
inferred from the name or the `_o_` prefix. The lift still requires either a
primary Microsoft contract for the signature or a behaviour capture that
records the effects without guessing the signature. Only one Windows build has
been recorded; further builds would strengthen the existence evidence but do
not change the behaviour gap. IMPLEMENTED remains 7.
