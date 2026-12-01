# D642. M9 Task 39 slice 3: the test provider m9_bcrypt_testprov, the router probe, and how the workflow ships the DLL (amends D636)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D643, D644, D645
- **Superseded by:** —

**Decision.** D636 item 5 asks for the router's evidence: a test provider
DLL built as a guest program, registered and used against Windows' and
minwine's `bcrypt.dll`. This entry fixes the DLL, the probe that drives
it, and the one workflow change that ships the DLL to the runner. Recorded
before their code.

**1. The test provider, `m9_bcrypt_testprov.dll`.** Its source is
`tests/guest-progs/m9_bcrypt_testprov.c`.
- **Build.** `// output: dll`, kernel32 its only import.
  `cargo xtask guest-progs` already builds such DLLs (with entry
  `DllMain`, DLLs first), so xtask does not change.
- **Exports.** `GetCipherInterface`, `GetHashInterface`,
  `GetAsymmetricEncryptionInterface`, `GetSecretAgreementInterface`,
  `GetSignatureInterface`, `GetRngInterface` and
  `GetKeyDerivationInterface`, with the prototypes and table layouts of
  `bcrypt_provider.h` (D633), and nothing else of bcrypt's.
- **Algorithms.** One of its own per interface: `MinwineToyCipher`,
  `MinwineToyHash`, `MinwineToyAsym`, `MinwineToyAgree`,
  `MinwineToySign`, `MinwineToyRng` and `MinwineToyKdf`. Each has a
  deterministic, recognisable transform: an 8-byte toy hash, an XOR
  cipher, toy signatures and secrets, a counting RNG and an XOR KDF. No
  Windows algorithm is registered or replaced.
- **Variants.** The DLL keys its answers on the provider name
  `Get*Interface` receives:
  - `Minwine Router Provider` has every table, hash at version 2.0;
  - `… V1` has a hash table at 1.0, whose two words after the nine entries
    point to functions that only record being called;
  - `… V0` has a hash table at 0.0;
  - `… Fail` has a table whose `OpenAlgorithmProvider` fails with
    `STATUS_DEVICE_NOT_READY`;
  - `… NoTable` makes `Get*Interface` fail with `STATUS_NO_SUCH_DEVICE`;
  - `… NullTable` makes `Get*Interface` succeed with a NULL table.
- **Records.** At `DLL_PROCESS_ATTACH` the DLL finds the probe's exported
  sink `MinwineRouterSink` (`GetModuleHandleW(NULL)`, `GetProcAddress`).
  Each record goes through it as one line: `DllMain` attach and detach,
  and every entry with
  - its handles as the DLL's own object numbers, or "null" or "foreign";
  - its flags and sizes;
  - each object buffer as "null", an offset into the buffer the probe
    names through its export `MinwineRouterBase`, or "ext";
  - the names it was given, and its status.
- **Handle check.** Its export `MinwineTestProvId(h)` answers the number
  of a live object of its own whose pointer equals `h`, else 0, without
  reading `h`. The probe uses it to see whether the caller's handle is
  the provider's or a wrapper.

**2. The probe, `m9_bcrypt_router_probe`.** Its source is
`tests/guest-progs/m9_bcrypt_router_probe.c`, kernel32 its only static
import. It follows `m9_bcrypt_config_probe`'s line conventions (D634,
`m9probe.h`): "observe" lines, no pointer values, exit 0, last line
`m9 bcrypt router probe: done`.
- **Setup.** It registers the six provider names with
  `BCryptRegisterProvider`, all on the DLL's full path next to the probe
  (r2 shows 26100 takes a full path, D639 item 3), so nothing is copied
  to the system directory. D636 item 5 allowed that copy only if full
  paths did not load. It adds the toy algorithms' functions to `Default`
  only.
- **Families.** setup, hash, unnamed, cipher, asym, agree, sign, rng,
  kdf, mix, lifetime, nulltable and cleanup. nulltable comes late, since
  a NULL table may crash Windows' `bcrypt.dll` (the runner catches it and
  cleanup still runs). They print each call's status and outputs, the
  DLL's records, the handle relation, and whether the module is loaded
  (`GetModuleHandleW`). They settle D641's "to check" points.
- **Records.** A record prints as `observe <family>-tp <record>` after
  the probe line of the call that caused it, held until that line ends.
  Records after `done` are dropped, so the process-exit detach is not
  printed; `observe final loaded=` comes just before `done`.
- **Restore.** Every change is undone, leftovers of an earlier run are
  swept first (each toy function's key is deleted with
  `BCryptConfigureContextFunction(NULL)`, r2 `r2-configure-fn-null`,
  before the function is removed, since adding a provider creates the
  key), and the cleanup family prints `restored=yes` or `no` for
  digests of `Configuration` and `Providers`, as `m9_bcrypt_config_probe`
  does.

**3. The workflow.** `m9-iocp-windows.yml` gets one change. In the build
job, each name in `programs` is copied as `<name>.exe`, or as `<name>.dll`
when there is no such executable, and both kinds are hashed. The run step
passes `run.ps1` only the names that have an `.exe`, so the DLL travels
next to the probe in `binary/` and `run.ps1` does not change. The native
run is

`gh workflow run m9-iocp-windows.yml --ref master -f programs="m9_bcrypt_router_probe m9_bcrypt_testprov" -f runner=windows-2025`

and its output is filed unedited as
`docs/m9-evidence/task39-bcrypt-router-r1-windows/`.

**4. Under minwine.** The probe runs with
`minwine run --system32 target/guest/system32` on a fresh prefix, the DLL
beside it in `target/guest-progs/`, and must reach `done`. The comparison
with the native run, and any conformance case built from it, come in the
slice that files the run. `m9_bcrypt_config`'s case does not change in
slice 3.

**What this rules out.**
- A provider written in Rust inside minwine's tree, which would share
  minwine's assumptions.
- Registering any Windows algorithm under the test provider.
- Copying the DLL into the runner's system directory.
- Changing `run.ps1`.
