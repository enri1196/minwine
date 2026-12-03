# D673. M9 Task 41 close-out: UI languages, MUI, resource updates and delay-load

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Task 41 is complete. This entry gathers what it built,
the evidence for it, and the limits and follow-ups it leaves, so a later
task can find them.

**1. What exists.**
- **UI languages (D667, D668; slice 2).**
  - **Settings.** System, user, process and thread settings, with the
    thread lists in the TEB at 26100's offsets.
  - **Functions.** The Nt and Rtl UI-language functions with the setters'
    ABI fixed by their effects, and kernelbase's queries, setters and
    information functions.
  - **Exports.** Each at 26100's placement: kernel32's own entries, shlwapi
    `GetAcceptLanguages`, comctl32 `Get/InitMUILanguage`, and
    `version.dll`'s forwarders.
  - **Registry.** A seed of the en-US MUI registry values.
- **Resource language order and MUI (D670, D671; slice 3).**
  - **One order for every lookup.** It replaces D196's unverified default.
  - **Satellites.** MUI satellites and alternate resource modules, and the
    `LdrRes*` helpers.
  - **Strings.** `LoadString` in kernelbase, `LoadStringBase(Ex)W`, and
    `RtlLoadString` with its language outputs.
  - **MUI files.** `GetFileMUIInfo`, and `GetFileMUIPath` over ntdll's
    `RtlGetFileMUIPath`.
  - **Indirect strings.** `SHLoadIndirectString` and `RegLoadMUIString`.
- **Resource updates (D672; slice 4).** kernel32's
  `Begin/Update/EndUpdateResourceA/W` over a fuzzed no_std writer. A commit
  is atomic, in the same directory, and leaves the image layout 26100
  writes.
- **Delay-load (D669; slice 5).** `LdrResolveDelayLoadedAPI` and
  `LdrResolveDelayLoadsFromDll` and their kernelbase and kernel32 names. A
  guest call through NULL now raises an access violation (amends D85).

**2. Evidence.**
- **Probe runs** (windows-2025, 10.0.26100.33828), filed unedited under
  `docs/m9-evidence/task41-*`:
  - r1 of four probes (runs 46917318792, 46917481133);
  - r2 of three (46923264251);
  - the `RtlGetFileMUIPath` run (46966528350).
- **Six cases.** Each compares its probe's lines with the evidence in
  order, and passes under minwine and on Windows (`native-windows`):
  - `m9_uilang`: 1,145 lines;
  - `m9_mui`: 943;
  - `m9_resupdate`: 353;
  - `m9_rtlmuipath`: 252;
  - `m9_delayload`: 201;
  - `m9_known_folders`, re-run with its indirect-string lines.

  Host tests keep every embedded copy equal to its evidence file.
- **Host tests and fuzzing.** Host tests in `rtl` (`uilang`, `mui`,
  `delayload`), `pe` (`resource_write`, goblin-checked), `registry`, `sys`
  and `nt-layer`. `pe_parse` fuzzing covers the `RT_MUI` reader and the
  resource writer: two writer panics found by fuzzing are fixed.

**3. Ledger.** 158 T41 rows: 80 tested, 64 partial with named limits, and
14 `wontfix-kept`.
- **The three names 26100 does not export** (D667 item 1).
- **The 11 private ntdll rows without authority,** by the user's decision
  (D668 item 6).

No row is `implemented` without evidence, and none is missing without a
recorded classification.

**4. Limits and recorded differences** (each named in `api/status.txt`):
- **Language names.** Names outside minwine's [MS-LCID] subset are refused
  where a call parses one. `VerLanguageName` has names for en-US and the
  neutral language only. `EnumLanguageGroupLocales` lists only D107's one
  locale. `GetAcceptLanguages` does not read Internet Explorer's
  `AcceptLanguage` value.
- **Delay-load** does not see the directories set by
  `SetDefaultDllDirectories` or `AddDllDirectory`. A read-only `.didat` IAT
  write is tested only under minwine.
- **Indirect strings** do not search MUI satellites.
- **`GetFileMUIPath`.** Its all-languages table order and its enumerator
  encoding are minwine's (D670 item 4).
- **`EndUpdateResource`.**
  - **Unparsed bytes.** Padding and the directory headers' stamp and
    characteristics are zeros. 26100's bytes there are unknown (D672
    item 3).
  - **A header-cut file.** Its rebuild is minwine's.
  - **The 1359 rule.** It is one of two readings r2 allows.
  - **A loaded image.** It is replaced rather than refused.
- **Undeclared helpers.** `LdrResGetRCConfig` and `LdrpResGetMappingSize`
  are inferred where native success was seen only on Windows' own files.

**5. Follow-ups for other owners.**
- **Task 46 (image sections and the loader).**
  - 26100 refuses images whose relocations are stripped. minwine loads
    them.
  - 26100 maps relocatable DLLs away from their ImageBase.
  - `LoadLibraryExW(AS_DATAFILE)` and `AS_IMAGE_RESOURCE` are still
    refused by minwine.
  - The loader holds no image record of a loaded file, so replacing a
    loaded DLL is not refused. These lines are left out of `m9_mui` and
    `m9_resupdate`.
- **Task 47 (scope).** `api/scope.txt` still plans `RtlGetFileMUIPath` as
  `later`, while the row is T41's and tested. The M9-bounded T41 rows wait
  for its reconciliation (D224).
- **Not this task's.**
  - `m9_actctx.c`'s embedded-manifest variants, deferred to Task 41 there,
    need more than resource updates and stay deferred (D672 item 5).
  - `nt-layer`'s `m9_cng::rng_and_rekey_fill_the_output_and_set_information`
    fails about once in 128 runs. A random 1-byte output can equal the
    test's "untouched" fill. It failed Task 41's first release ci and passed
    on rerun. Its owner is Task 35.
  - The four no-display cases that fail `m9-check`'s absolute-values rule
    (D665) are unchanged.
