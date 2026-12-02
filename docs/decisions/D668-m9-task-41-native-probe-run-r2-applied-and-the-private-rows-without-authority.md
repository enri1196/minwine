# D668. M9 Task 41: native probe run r2 applied, and the private rows without authority (amends D667 and D196)

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** D670
- **Superseded by:** —

**Decision.** This entry applies D667 item 7's run r2 and records the
user's decision on the private ntdll rows that no observation can settle.
It is recorded before the code it governs.

**Run r2.** Run 46923264251 on windows-2025 (Windows Server 2025
Datacenter, 10.0.26100.33828), built from 89f94f1, exited 0 for all three
probes. The output is filed unedited:
- `m9_uilang_probe`: 1,368 lines, in `docs/m9-evidence/task41-uilang-r2-windows/`;
- `m9_mui_probe`: 1,228 lines, in `task41-mui-r2-windows/`;
- `m9_resupdate_probe`: 390 lines, in `task41-resupdate-r2-windows/`.

r2 supersedes r1 for these three probes. The cases compare with r2.

**1. What r1's families show again in r2.**
- **uilang.** r2 repeats r1's uilang lines, apart from the `teb` family's
  byte masks and one `changed=` line. Those vary because they compare heap
  pointers between runs. So `m9_uilang` compares the `teb` family's
  offsets and the kind of value (zero, small, pointer, which heap). It
  leaves out byte masks, and it leaves out a `changed=` line whose only
  change is a pointer value.
- **resupdate.** Its hashes, `.rdata` size and directory count changed
  because the generated image's headers changed (item 2). The cases' file
  effects are as r1 showed. `m9_resupdate` compares with r2.

**2. Images whose relocations are stripped (`loadcheck`).** 26100 refuses
to load an image marked `IMAGE_FILE_RELOCS_STRIPPED` even when its base is
free. It fails with 487 (`STATUS_CONFLICTING_ADDRESSES`), and an image with
relocations is mapped away from its base. minwine loads such images at
their base. That is the module loader's behaviour, not Task 41's: Task 46,
the image-section owner, is named as the follow-up owner. With
relocations, r2's generated image loads natively, and the `fallback`,
`satellite`, `ldrres` and resupdate `loaded` lines now hold native values.

**3. Resource language selection (`fallback`, `satellite`).** Slice 3
reproduces these lines; the order they show replaces D196's unverified
"neutral, US English, then first" default (amends D196's default, not its
other contracts). r2 shows the following.
- **Language 0 (neutral).** The lookup tries the neutral language, then the
  thread's resolved list, then the first language in the directory.
- **`SUBLANG_SYS_DEFAULT` (0x0800) and 0x0400** resolve to the system and
  user UI languages.
- **An explicit language** matches exactly, or fails with 1815.
- **Strings.** `LoadString*`, `LoadStringBase(Ex)W` and `RtlLoadString` use
  the same order. `RtlLoadString` with a language name also returns that
  name.
- **The `RT_MUI` layout** of D667 item 6 is accepted by Windows.
  `GetFileMUIInfo` reads minwine's generated language-neutral file as file
  type 0x2 and its satellites as 0x4, with their languages and checksums,
  and explicit-language lookups load the it-IT and de-DE satellites.
- **When no satellite answers.** A language-neutral file whose satellite for
  the resolved language is missing fails with 15100 or 15105, and
  `LdrResFindResource` with `0xC00B0006`. Slice 3 reproduces each line.
- **`LdrRes*` and the alternate-module functions** behave on minwine's own
  images as r2 shows for the generated one.

**4. The `Rtl` setters (`rtlset`).** Their effects through the documented
getters establish these signatures, so they are implemented and exported
by slice 2:
- `NTSTATUS RtlSetThreadPreferredUILanguages(ULONG Flags, PCZZWSTR
  Languages, PULONG NumLanguages)`;
- `NTSTATUS RtlSetThreadPreferredUILanguages2(ULONG Flags, PCZZWSTR
  Languages, PULONG NumLanguages, PHSAVEDUILANGUAGES Snapshot)`;
- `BOOLEAN RtlRestoreThreadPreferredUILanguages(HSAVEDUILANGUAGES
  Snapshot)`, which r2 shows returning 1;
- `NTSTATUS RtlSetProcessPreferredUILanguages(ULONG Flags, PCZZWSTR
  Languages, PULONG NumLanguages)`;
- `NTSTATUS RtlGetThreadLangIdByIndex(ULONG Flags, ULONG Index, LANGID
  *LangId, PULONG Count)`. It indexes the thread's own preferred list, not
  the fallbacks: `STATUS_NOT_FOUND` past its end, and `Count` receives the
  list's length. Index 0 of an empty list is `STATUS_NOT_FOUND`.

**5. comctl32.** `GetMUILanguage` returns 0 until `InitMUILanguage` sets a
value. It then returns that value, including 0, and the thread UI language
does not change.

**6. Rows with no authority: `wontfix`, not exported (the user's decision,
2026-12-02).** These 11 ntdll rows have no public declaration, and r1 and
r2 give no observation that fixes their ABI or behaviour:
- `RtlpGetSystemDefaultUILanguage`. Both of r2's forms returned 0 but wrote
  inconsistently.
- `RtlpGetUserOrMachineUILanguage4NLS`, `RtlpQueryDefaultUILanguage`,
  `RtlpRefreshCachedUILanguage`, `RtlpSetPreferredUILanguages`,
  `RtlpSetUserPreferredUILanguages` and
  `RtlpVerifyAndCommitUILanguageSettings`.
- `LdrRscIsTypeExist`. Every guessed form failed with
  `STATUS_INVALID_PARAMETER` or an access violation.
- `LdrSetMUICacheType`. It returns 0 with no observable effect.
- `NtGetMUIRegistryInfo` and `ZwGetMUIRegistryInfo`. The 1,232-byte data
  has opaque fields that cannot be reproduced.

The user chose to classify them `wontfix` in `api/scope.txt`, citing this
entry, as D639 did. minwine does not export them. This is a recorded
decision about rows without authority, not a claim that the functions are
implemented. D667 item 1's three absent names are classified the same way.

**7. Undo of D667 item 2's deferral.** D667 left the `Rtl` setters and
`RtlGetThreadLangIdByIndex` missing until r2. Item 4 now gives their ABI,
so slice 2 implements them.
