# D570. M9 Task 35: the advertised algorithm, provider and property matrix, frozen from native Windows

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D574, D587, D588, D589
- **Superseded by:** —

**Decision.** `bcrypt.dll` advertises Windows 10 19045's full Microsoft
Primitive Provider algorithm list, legacy algorithms included, frozen from
the native probe `m9_bcrypt_probe` (D573): the names, classes, flags and
order `BCryptEnumAlgorithms` returns for each operation mask, the
providers `BCryptEnumProviders` returns, and every property value an
algorithm handle answers. From Task 35 on, every advertised algorithm
opens and answers its properties; the operations on it arrive with the
task that owns them (36 to 38), each primitive crate with its own
decision. The user decided the list on 2026-11-30.

**Context.**
- Microsoft's documentation, read 2026-11-30: "BCryptEnumAlgorithms
  function", "BCryptEnumProviders function", "BCryptOpenAlgorithmProvider
  function", "CNG Algorithm Identifiers", "CNG Algorithm Pseudo-Handles"
  and "Cryptography Primitive Property Identifiers".
- The native runner is GitHub's `windows-2025` image (Windows Server 2025,
  build 26100, D279), not Windows 10 19045. Its list may include
  algorithms added after 19045.
- `docs/dependencies.md` §2 selects the RustCrypto family for Tasks 36 to
  38 (D238); it has no crate yet for some legacy primitives (MD2, MD4,
  RC2, RC4, DES and 3DES, DESX, DSA, P-521, XTS, CMAC, and others the list
  shows). Each such crate needs its own entry in the task that adds it.

**1. The list.** The tables in `crates/cng` (D569) hold, for every
algorithm: its name exactly as Windows spells it, its class
(`BCRYPT_*_INTERFACE`), the `dwFlags` Windows reports in
`BCRYPT_ALGORITHM_IDENTIFIER`, its position in each operation mask's
enumeration, its pseudo-handle value if it has one, and its property
values. The order of `BCryptEnumAlgorithms` for mask 0, for each single
`BCRYPT_*_OPERATION` bit and for their union, and its answer for unknown
bits and flags, are **to check (probe, enum)**. Names are never taken from
Wine or ReactOS.

**2. From the runner's build to 19045.** An algorithm the runner
enumerates is kept unless public Microsoft material dates it after
Windows 10 version 22H2: the "CNG Algorithm Pseudo-Handles" page's version
notes (SHA3-256/384/512, their HMACs, cSHAKE128/256 and KMAC128/256 are
"available in Windows 11, version 23H2"; ML-KEM and ML-DSA are pre-release
there), or an `NTDDI_VERSION` guard later than `NTDDI_WIN10_VB` (the
19041 family, of which 19045 is a release) on the algorithm's identifier
or pseudo-handle in the SDK's `bcrypt.h` (llvm-mingw 20261006 guards
`BCRYPT_CHACHA20_POLY1305_ALG_HANDLE` by `NTDDI_WIN10_FE`, the SHA3 and
cSHAKE/KMAC handles by `NTDDI_WIN11_ZN` and `BCRYPT_AES_KWP_ALG_HANDLE` by
`NTDDI_WIN11_GA`). An algorithm neither source dates is kept and listed in
the decision that applies the probe run, so the user can decide it; a run
on an older image (`windows-2022`, build 20348) is a cross-check the main
session may propose. The same rule filters pseudo-handle values,
properties and provider names. The applied list, with what was dropped
and why, is recorded in the entry that applies the first run, before the
tables are written.

**3. Providers.** Every advertised algorithm has the provider names the
probe shows for it (expected `Microsoft Primitive Provider` only, **to
check (probe, providers)**). `BCryptOpenAlgorithmProvider` takes NULL or
a listed provider name; how it compares the name (case) and what it
answers for an unknown provider are **to check (probe, open)**.
`BCryptEnumRegisteredProviders` and the rest of provider configuration are
Task 39's (D568).

**4. Opening and properties before the operations exist.** Every
advertised algorithm opens, with every flag Windows accepts for it
(`BCRYPT_ALG_HANDLE_HMAC_FLAG` on hashes, `BCRYPT_HASH_REUSABLE_FLAG`,
`BCRYPT_PROV_DISPATCH`; which combinations, and the answer for the rest,
are **to check (probe, open)**), and answers every property the probe
shows, because properties are table data. This fails visibly and stays
faithful: an operation export is absent until its task adds it (D568 item
3), so no call claims an operation succeeded, while a program that opens
a provider to query lengths or check availability (common before choosing
an algorithm) sees Windows' answers. When a later task's primitive is
missing, that task records it as a blocker; it does not remove the
algorithm from the list (Task 37 instruction 2, Task 38 instruction 4).
- RNG-class algorithms are Task 35's, since `BCryptGenRandom` is: every
  enumerated RNG algorithm (`RNG`, and `FIPS186DSARNG` and `DUALECRNG` if
  the probe lists them) produces bytes from D571's device. minwine runs
  no FIPS 186-2 or Dual_EC generator; the output is the host kernel's
  CSPRNG for all of them. This is a recorded difference, bounded in
  `api/status.txt`, and no statistical test is offered as evidence for or
  against it.
- Unknown algorithm names, the empty name and NULL get Windows' statuses
  (**to check (probe, open)**, expected `STATUS_NOT_FOUND` and
  `STATUS_INVALID_PARAMETER`). Whether names compare case-insensitively,
  and which spelling `BCRYPT_ALGORITHM_NAME` returns after an open with
  another case, are **to check (probe, open, props)**.

**5. Property rules.** For each property name and handle type: the size
query (NULL output), the exact size, a short buffer (status, whether bytes
were written, and `*pcbResult`), an unknown name, nonzero flags, a NULL
`pcbResult` and a NULL handle are **to check (probe, props)**. Values come
from the probe, per algorithm and per open flag (an HMAC-flagged handle
may answer differently from a plain one). Property names are matched as
Windows matches them (case, **to check (probe, props)**).

**6. Settable properties.** `BCRYPT_CHAINING_MODE` on the block ciphers,
`BCRYPT_EFFECTIVE_KEY_LENGTH` on RC2, `BCRYPT_MESSAGE_BLOCK_LENGTH` with
CFB, and `BCRYPT_ECC_CURVE_NAME` on the generic ECDH and ECDSA algorithms
are set on algorithm objects and read by later keys (Tasks 37 and 38).
Which values and sizes each accepts (with or without the terminating
NUL), what a read-only or unknown property returns, nonzero flags, and
what reading back returns, are **to check (probe, setprop)**.

**What this rules out.** A list shortened to what a library or a target
needs, algorithm names or property values from Wine, the runner's
post-19045 algorithms without a dated source, a success stub for an
operation, and removing an advertised algorithm because its primitive is
missing.
