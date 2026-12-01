# D631. M9 Task 39: CNG configuration lives in the guest prefix registry; contexts, functions, providers, resolution and precedence against the primitive provider

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D635, D636
- **Superseded by:** —

**Decision.** The CNG configuration (contexts, their functions and
function providers, function properties, configuration flags and provider
registrations) is state of the guest's prefix registry, kept where Windows
keeps it and in Windows' layout, read and written by `bcrypt.dll` through
ntdll's registry calls, as `BCryptGetFipsAlgorithmMode` reads its policy
(D572). Nothing about it is read from or written to the Linux host: no
host crypto policy, OpenSSL or GnuTLS configuration, file outside the
prefix or environment variable. Resolution and precedence follow the
documented model, with every undocumented step settled by the probe.
Recorded in slice 1, before any code.

**Context.**
- Learn's pages for each function (read 2026-12-01 from their sources,
  `target/m9/task-39/docs/sdk-api/`): every configuration function names a
  configuration table, `CRYPT_LOCAL` ("local-machine") or `CRYPT_DOMAIN`
  ("not available for use"); contexts are named, `CRYPT_DEFAULT_CONTEXT` is
  `L"Default"`; each context holds, per interface, an ordered list of
  functions, and each function an ordered list of providers and named
  properties of `cbValue` bytes "exactly" as stored;
  `CRYPT_CONTEXT_CONFIG`/`CRYPT_CONTEXT_FUNCTION_CONFIG` carry
  `CRYPT_EXCLUSIVE` (0x1) and `CRYPT_OVERRIDE` (0x10000, enterprise table
  only); `CRYPT_PRIORITY_TOP` (0) and `CRYPT_PRIORITY_BOTTOM` (0xFFFFFFFF)
  place a function, "inserted at this position ahead of any existing
  functions", and a function added again "will be removed and inserted at
  the new position". `BCryptResolveProviders`' context NULL or empty is
  the default context, `dwInterface` 0 infers the interface from the
  function, a NULL function with a nonzero interface means all;
  `CRYPT_ALL_FUNCTIONS` and `CRYPT_ALL_PROVIDERS` widen the answer from
  the first function and the first provider.
- No Microsoft page names the registry location. The configuration is
  expected below `HKLM\SYSTEM\CurrentControlSet\Control\Cryptography`,
  in `Configuration` (tables, contexts, interfaces, functions) and
  `Providers` (registrations); this is **to check (probe, registry)**: the
  probe prints both trees in full, every key's values and the SDDL of the
  keys down to the context and provider level, and shows which keys and
  values each of its own changes adds (`registry-ctx-*`,
  `registry-fn-*`, `registry-provider-*`).
- minwine's prefix registry (Tasks 18 and 19, D304 to D308) is shared by
  every process of the prefix, commits durably and notifies across
  processes (D306). `bcrypt.dll` imports only ntdll and today calls
  `NtOpenKey` and `NtQueryValueKey` (`guest-dlls/bcrypt/src/imports.rs`).

**1. Storage.** The keys, value names, types and encodings are Windows'
as the probe shows them (interface subkey names, the list values and
their order, how a flag, a property and a provider list are stored).
`bcrypt.dll` gains the ntdll registry calls it needs (create, set,
delete, enumerate, query, notify); the in-memory form of a context, a
function list and a registration, and their encoding to and from registry
values, live in `crates/cng` and are host-tested. Nothing is cached across
calls unless the probe shows Windows caching (a second process's view and
a change made directly in the registry, **to check (probe, child,
notify)**), so every process of the prefix sees one configuration.

**2. The fresh prefix.** A new seed level of `crates/registry` gives a
fresh prefix the `Default` context and the registrations 26100 shows,
taken from the filed run's lines by a generator, never typed by hand. The
values are Windows' installation defaults, not values of the runner's
virtual machine (D607); a machine or domain SID never enters the seed (the
probe prints them as `S-1-5-21-x-<rid>`). Which registrations are seeded:
recommended, all that the probe shows, as data, so enumeration and
registration queries answer as on Windows; only "Microsoft Primitive
Provider" is backed by code (item 4). Open for the user (item 5).

**3. Model and resolution.** Contexts in `CRYPT_LOCAL`; what
`CRYPT_DOMAIN`, table 0 and other tables answer, name case, empty and
NULL names, a backslash in a name and the longest name are **to check
(probe, ctx)**. Function order, positions past the end, a function added
again in another case, functions in interfaces outside 1 to 8 and the
NCrypt identifiers, unknown names, configuration flags beyond the two
documented and the reserved word, property sizes, a zero-length or NULL
value, and removal of a function with properties or providers are **to
check (probe, fn)**. Resolution: the order of the answer, interface
inference, `CRYPT_EXCLUSIVE`'s effect on a context and a function, modes
(`CRYPT_UM`, `CRYPT_KM`, `CRYPT_MM`, `CRYPT_ANY`), properties in
`CRYPT_PROVIDER_REF`, and whether a registered provider resolves before a
context names it are **to check (probe, resolve, fn, provider)**.

**4. The primitive provider and precedence.** minwine's "Microsoft
Primitive Provider" is `bcrypt.dll` itself, with the frozen 26100 matrix
(D589). Its registration keeps Windows' image name as data; minwine never
loads that image, so `bcryptprimitives.dll` stays M11 (D195, D630 item 4).
Whether `BCryptOpenAlgorithmProvider` with no provider name and
`BCryptEnumProviders` follow the `Default` context's provider order, and
what opening through a provider whose image is absent answers, are **to
check (probe, precedence, provider)**: the probe puts its own provider
(an image that does not exist) first for SHA256 in `Default`, opens in
the same process and in a fresh one, and takes it out at once. If they
follow it, Task 35's rows are extended (D630 item 3).

**5. Third-party providers: open for the user.** A provider registered
with an image other than the primitive provider's (by a program, or in
the seed) can either (a) get a controlled unsupported outcome: it is
registered, enumerated, resolved and placed as Windows does, and opening
an algorithm through it answers as Windows does when the image cannot be
used (the probe's `provider-open` and `precedence` lines); or (b) be
loaded from the guest's system directory through ntdll's loader and
driven through its `Get*Interface` tables, every bcrypt export wrapping
the provider's handles. Recommended: (a) for M9, which instruction 3
allows ("a controlled unsupported provider outcome must be
distinguishable from an inert success stub"); (b) is a separate piece of
work with its own entry.

**What this rules out.** Configuration in the host, a per-process copy,
configuration state in the runtime or nt-layer, hand-typed seed values,
copying machine-specific values from the runner, and loading
`bcryptprimitives.dll`.
