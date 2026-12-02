// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 41 slice 2 (D667 items 1 to 3, D668): UI-language settings,
// queries, information functions, the NT calls, the Rtl setters, the TEB
// fields, the registry seed, comctl32's MUI language and the export
// placements, checked by the program itself against Windows' answers in
// native run r2 of m9_uilang_probe (GitHub run 46923264251, windows-2025,
// Windows Server 2025 10.0.26100.33828, built from 89f94f1;
// docs/m9-evidence/task41-uilang-r2-windows/m9_uilang_probe/; D668, which
// supersedes run r1 for this probe). Wine is not Windows here, so there is
// no golden (D49).
//
// The program compiles the probe itself (m9_uilang_probe.c, included below
// with its entry renamed probe_entry; m9_uilang_probe.exe still builds from
// the same file for native probe runs). Run with no argument, it starts
// itself as "<this program>" --probe, with stdout and stderr on one pipe,
// reads every line the child prints and compares, in order, the lines of
// r2's families (exports, registry, query, nt, info, teb, set, muireg,
// rtlset, comctl and private, and "done") with r2's lines (R2 below, every
// line of r2's stdout, copied verbatim by the sed line; crates/nt-layer's
// test the_uilang_case_embeds_r2 keeps the copy equal to the evidence).
// Lines of families a later probe run adds are not compared. "--probe"
// runs the probe's entry unchanged.
//
// The rules below apply to r2's lines and the child's alike, before the
// comparison. Each is a documented difference, not a tolerance:
// - SKIP drops a line:
//   - "observe missing <name>": r2 has none; a function minwine lacks also
//     drops its family's lines, which the comparison sees.
//   - exports of the names later slices implement (D667 item 8: resource
//     updates, LoadString*, the MUI paths, the indirect strings,
//     RegLoadMUIString, the LdrRes* and alternate resource helpers,
//     RtlGetFileMUIPath): 26100 has code, minwine nothing yet. Slice 5's
//     delay-load names are compared (D667 item 1: kernel32's forwarders
//     to NTDLL.LdrResolveDelay*, kernelbase's and ntdll's code).
//   - wontfix per D668 item 6 (the user's decision; not exported): the
//     exports, "no-public-declaration" and call lines of the Rtlp*
//     helpers, LdrRscIsTypeExist, LdrSetMUICacheType and
//     Nt/ZwGetMUIRegistryInfo, and the whole muireg and private families,
//     which call them.
//   - registry values and keys D667 item 2 does not seed because they say
//     nothing about the language or are not the user's (the User Profile's
//     Show* switches, the MUI key's other subkeys, MUI\Settings, and
//     HKU\.DEFAULT, a profile minwine does not have).
//   - VerLanguageName of 0x0410 and 0x0804: display names of languages
//     other than en-US have no documented source minwine can use (D667
//     item 3; the rows stay partial).
//   - EnumLanguageGroupLocales of groups 1, 7 and 0x11 with flags 0: the
//     enumeration is of minwine's locales, English (United States) alone
//     (D107; D666 item 1 does not widen them).
//   - teb-initial: which TEB fields are set when a thread starts includes
//     FlsData (0x17C8), which minwine allocates on first use (Task 41 does
//     not own it); the UI-language fields start zero in both.
// - TEB (D668 item 1): the teb family compares offsets and the kind of
//   value (zero, small, pointer, which heap, block size), not heap
//   addresses. A "changed=<offset>:<mask>,..." list loses its byte masks
//   (which bytes of a pointer differ depends on where the heap put the
//   block) and the offsets whose own line shows a pointer replaced by a
//   pointer; that line is left out too (whether a new block lands where
//   the old one was varies between runs: r1's teb-tui-0 moved, r2's did
//   not). An emptied list reads "changed=-".
// - MASK "ord=<n>" of an exports line, except shlwapi's, comctl32's and
//   version.dll's: minwine's kernel32, kernelbase, ntdll, advapi32 and
//   user32 do not keep Windows' ordinals (no program imports them by
//   ordinal); the three DLLs that do are compared exactly.
// HeapWalk is post-M9 in minwine (a static import of it is a fail-closed
// thunk), so the program gives the probe its own walk (case_heap_walk): the
// blocks of the default process heap that the TEB's qwords from 0x17C0 to
// 0x1838 (the probe's range) point at, checked with HeapValidate and sized
// with HeapSize, each reported busy. It answers what the probe asks of a
// walk: which heap, busy or free, the offset in the block and its size.
//
// A difference prints "observe mismatch line=<n> want=<r2's line>
// got=<the child's line>" (n counts the compared lines), at most 20, then
// "m9 uilang: fail <count>" and exit 1; a child that exits other than 0 is
// one more difference. Otherwise "m9 uilang: pass" and exit 0.
//
// Native run: gh workflow run m9-inherit-windows.yml --ref master
// -f programs=m9_uilang -f runner=windows-2025

#include <windows.h>

static BOOL WINAPI case_heap_walk(HANDLE heap, LPPROCESS_HEAP_ENTRY e);
#define HeapWalk case_heap_walk
#define entry probe_entry
#include "m9_uilang_probe.c"
#undef entry
#undef HeapWalk

// ------------------------------------------------------------ r2's lines

// The rows between BEGIN and END are generated; never edit them by hand.
// Regenerate them with (r2's stdout as the input file):
//   sed -e 's/\r$//' -e 's/\\/\\\\/g' -e 's/"/\\"/g' -e 's/^/    "/' -e 's/$/",/'
// (crates/nt-layer's test the_uilang_case_embeds_r2 checks them).
// BEGIN r2
static const char *const R2[] = {
    "observe begin-exports ",
    "observe exports-advapi32-RegLoadMUIStringA advapi32.dll code ord=1641",
    "observe exports-advapi32-RegLoadMUIStringW advapi32.dll code ord=1642",
    "observe exports-api-ms-win-core-delayload-l1-1-1-ResolveDelayLoadedAPI kernelbase.dll code ord=1537",
    "observe exports-api-ms-win-core-delayload-l1-1-1-ResolveDelayLoadsFromDll kernelbase.dll code ord=1538",
    "observe exports-api-ms-win-core-libraryloader-l1-2-0-LoadStringA kernelbase.dll code ord=1078",
    "observe exports-api-ms-win-core-libraryloader-l1-2-0-LoadStringW kernelbase.dll code ord=1081",
    "observe exports-api-ms-win-core-localization-ansi-l1-1-0-EnumLanguageGroupLocalesA kernel32.dll code ord=357",
    "observe exports-api-ms-win-core-localization-ansi-l1-1-0-EnumUILanguagesA kernel32.dll code ord=384",
    "observe exports-api-ms-win-core-localization-l1-2-0-GetFileMUIInfo kernelbase.dll code ord=608",
    "observe exports-api-ms-win-core-localization-l1-2-0-GetFileMUIPath kernelbase.dll code ord=609",
    "observe exports-api-ms-win-core-localization-l1-2-0-GetProcessPreferredUILanguages kernelbase.dll code ord=757",
    "observe exports-api-ms-win-core-localization-l1-2-0-GetSystemPreferredUILanguages kernelbase.dll code ord=828",
    "observe exports-api-ms-win-core-localization-l1-2-0-GetThreadPreferredUILanguages kernelbase.dll code ord=859",
    "observe exports-api-ms-win-core-localization-l1-2-0-GetThreadUILanguage kernelbase.dll code ord=865",
    "observe exports-api-ms-win-core-localization-l1-2-0-GetUILanguageInfo kernelbase.dll code ord=877",
    "observe exports-api-ms-win-core-localization-l1-2-0-GetUserPreferredUILanguages kernelbase.dll code ord=890",
    "observe exports-api-ms-win-core-localization-l1-2-0-IsValidLanguageGroup kernelbase.dll code ord=1021",
    "observe exports-api-ms-win-core-localization-l1-2-0-SetProcessPreferredUILanguages kernelbase.dll code ord=1668",
    "observe exports-api-ms-win-core-localization-l1-2-0-SetThreadPreferredUILanguages kernelbase.dll code ord=1700",
    "observe exports-api-ms-win-core-localization-l1-2-0-SetThreadUILanguage kernelbase.dll code ord=1708",
    "observe exports-api-ms-win-core-localization-l1-2-0-VerLanguageNameA kernelbase.dll code ord=1886",
    "observe exports-api-ms-win-core-localization-l1-2-0-VerLanguageNameW kernelbase.dll code ord=1887",
    "observe exports-api-ms-win-core-localization-l1-2-4-RestoreThreadPreferredUILanguages kernelbase.dll code ord=1541",
    "observe exports-api-ms-win-core-localization-l1-2-4-SetThreadPreferredUILanguages2 kernelbase.dll code ord=1701",
    "observe exports-api-ms-win-core-localization-obsolete-l1-2-0-EnumLanguageGroupLocalesW kernelbase.dll code ord=343",
    "observe exports-api-ms-win-core-localization-obsolete-l1-2-0-EnumUILanguagesW kernelbase.dll code ord=367",
    "observe exports-api-ms-win-core-localization-obsolete-l1-2-0-GetSystemDefaultUILanguage kernelbase.dll code ord=818",
    "observe exports-api-ms-win-core-localization-obsolete-l1-2-0-GetUserDefaultUILanguage kernelbase.dll code ord=884",
    "observe exports-api-ms-win-core-registry-l1-1-0-RegLoadMUIStringA kernelbase.dll code ord=1474",
    "observe exports-api-ms-win-core-registry-l1-1-0-RegLoadMUIStringW kernelbase.dll code ord=1475",
    "observe exports-api-ms-win-core-string-l2-1-1-SHLoadIndirectString kernelbase.dll code ord=1548",
    "observe exports-api-ms-win-core-url-l1-1-0-GetAcceptLanguagesA kernelbase.dll code ord=458",
    "observe exports-api-ms-win-core-url-l1-1-0-GetAcceptLanguagesW kernelbase.dll code ord=459",
    "observe exports-api-ms-win-downlevel-advapi32-l1-1-0-RegLoadMUIStringA kernelbase.dll code ord=1474",
    "observe exports-api-ms-win-downlevel-advapi32-l1-1-0-RegLoadMUIStringW kernelbase.dll code ord=1475",
    "observe exports-api-ms-win-downlevel-shlwapi-l1-1-0-GetAcceptLanguagesW kernelbase.dll code ord=459",
    "observe exports-api-ms-win-downlevel-shlwapi-l1-1-0-SHLoadIndirectString kernelbase.dll code ord=1548",
    "observe exports-api-ms-win-downlevel-user32-l1-1-0-LoadStringA kernelbase.dll code ord=1078",
    "observe exports-api-ms-win-downlevel-user32-l1-1-0-LoadStringW kernelbase.dll code ord=1081",
    "observe exports-comctl32-GetMUILanguage comctl32.dll code ord=38",
    "observe exports-comctl32-InitMUILanguage comctl32.dll code ord=84",
    "observe exports-kernel32-BeginUpdateResourceA kernel32.dll code ord=118",
    "observe exports-kernel32-BeginUpdateResourceW kernel32.dll code ord=119",
    "observe exports-kernel32-EndUpdateResourceA kernel32.dll code ord=342",
    "observe exports-kernel32-EndUpdateResourceW kernel32.dll code ord=343",
    "observe exports-kernel32-EnumLanguageGroupLocalesA kernel32.dll code ord=357",
    "observe exports-kernel32-EnumLanguageGroupLocalesW kernel32.dll code ord=358",
    "observe exports-kernel32-EnumUILanguagesA kernel32.dll code ord=384",
    "observe exports-kernel32-EnumUILanguagesW kernel32.dll code ord=385",
    "observe exports-kernel32-GetFileMUIInfo kernel32.dll code ord=630",
    "observe exports-kernel32-GetFileMUIPath kernel32.dll code ord=631",
    "observe exports-kernel32-GetProcessPreferredUILanguages kernel32.dll code ord=748",
    "observe exports-kernel32-GetSystemDefaultUILanguage kernel32.dll code ord=784",
    "observe exports-kernel32-GetSystemPreferredUILanguages kernel32.dll code ord=791",
    "observe exports-kernel32-GetThreadPreferredUILanguages kernel32.dll code ord=821",
    "observe exports-kernel32-GetThreadUILanguage kernel32.dll code ord=828",
    "observe exports-kernel32-GetUILanguageInfo kernel32.dll code ord=838",
    "observe exports-kernel32-GetUserDefaultUILanguage kernel32.dll code ord=845",
    "observe exports-kernel32-GetUserPreferredUILanguages kernel32.dll code ord=847",
    "observe exports-kernel32-IsValidLanguageGroup kernel32.dll code ord=960",
    "observe exports-kernel32-IsValidUILanguage missing absent",
    "observe exports-kernel32-LoadStringBaseExW kernel32.dll code ord=1020",
    "observe exports-kernel32-LoadStringBaseW kernel32.dll code ord=1021",
    "observe exports-kernel32-NotifyUILanguageChange kernel32.dll code ord=1069",
    "observe exports-kernel32-ResolveDelayLoadedAPI ntdll.dll fwd=NTDLL.LdrResolveDelayLoadedAPI ord=1284",
    "observe exports-kernel32-ResolveDelayLoadsFromDll ntdll.dll fwd=NTDLL.LdrResolveDelayLoadsFromDll ord=1285",
    "observe exports-kernel32-SetProcessPreferredUILanguages kernel32.dll code ord=1421",
    "observe exports-kernel32-SetThreadPreferredUILanguages kernel32.dll code ord=1447",
    "observe exports-kernel32-SetThreadUILanguage kernel32.dll code ord=1454",
    "observe exports-kernel32-UpdateResourceA kernel32.dll code ord=1546",
    "observe exports-kernel32-UpdateResourceW kernel32.dll code ord=1547",
    "observe exports-kernel32-VerLanguageNameA kernel32.dll code ord=1550",
    "observe exports-kernel32-VerLanguageNameW kernel32.dll code ord=1551",
    "observe exports-kernelbase-EnumLanguageGroupLocalesW kernelbase.dll code ord=343",
    "observe exports-kernelbase-EnumUILanguagesW kernelbase.dll code ord=367",
    "observe exports-kernelbase-GetAcceptLanguagesA kernelbase.dll code ord=458",
    "observe exports-kernelbase-GetAcceptLanguagesW kernelbase.dll code ord=459",
    "observe exports-kernelbase-GetFileMUIInfo kernelbase.dll code ord=608",
    "observe exports-kernelbase-GetFileMUIPath kernelbase.dll code ord=609",
    "observe exports-kernelbase-GetSystemDefaultUILanguage kernelbase.dll code ord=818",
    "observe exports-kernelbase-GetSystemPreferredUILanguages kernelbase.dll code ord=828",
    "observe exports-kernelbase-GetThreadPreferredUILanguages kernelbase.dll code ord=859",
    "observe exports-kernelbase-GetThreadUILanguage kernelbase.dll code ord=865",
    "observe exports-kernelbase-GetUILanguageInfo kernelbase.dll code ord=877",
    "observe exports-kernelbase-GetUserDefaultUILanguage kernelbase.dll code ord=884",
    "observe exports-kernelbase-GetUserPreferredUILanguages kernelbase.dll code ord=890",
    "observe exports-kernelbase-IsValidLanguageGroup kernelbase.dll code ord=1021",
    "observe exports-kernelbase-LoadStringA kernelbase.dll code ord=1078",
    "observe exports-kernelbase-LoadStringW kernelbase.dll code ord=1081",
    "observe exports-kernelbase-RestoreThreadPreferredUILanguages kernelbase.dll code ord=1541",
    "observe exports-kernelbase-SHLoadIndirectString kernelbase.dll code ord=1548",
    "observe exports-kernelbase-SetThreadPreferredUILanguages kernelbase.dll code ord=1700",
    "observe exports-kernelbase-SetThreadPreferredUILanguages2 kernelbase.dll code ord=1701",
    "observe exports-kernelbase-SetThreadUILanguage kernelbase.dll code ord=1708",
    "observe exports-kernelbase-VerLanguageNameA kernelbase.dll code ord=1886",
    "observe exports-kernelbase-VerLanguageNameW kernelbase.dll code ord=1887",
    "observe exports-ntdll-LdrAccessOutOfProcessResource missing absent",
    "observe exports-ntdll-LdrAlternateResourcesEnabled missing absent",
    "observe exports-ntdll-LdrFlushAlternateResourceModules ntdll.dll code ord=128",
    "observe exports-ntdll-LdrLoadAlternateResourceModule ntdll.dll code ord=147",
    "observe exports-ntdll-LdrLoadAlternateResourceModuleEx ntdll.dll code ord=148",
    "observe exports-ntdll-LdrResFindResource ntdll.dll code ord=165",
    "observe exports-ntdll-LdrResFindResourceDirectory ntdll.dll code ord=166",
    "observe exports-ntdll-LdrResGetRCConfig ntdll.dll code ord=167",
    "observe exports-ntdll-LdrResRelease ntdll.dll code ord=168",
    "observe exports-ntdll-LdrResSearchResource ntdll.dll code ord=169",
    "observe exports-ntdll-LdrResolveDelayLoadedAPI ntdll.dll code ord=170",
    "observe exports-ntdll-LdrResolveDelayLoadsFromDll ntdll.dll code ord=171",
    "observe exports-ntdll-LdrRscIsTypeExist ntdll.dll code ord=172",
    "observe exports-ntdll-LdrSetMUICacheType ntdll.dll code ord=178",
    "observe exports-ntdll-LdrUnloadAlternateResourceModule ntdll.dll code ord=183",
    "observe exports-ntdll-LdrUnloadAlternateResourceModuleEx ntdll.dll code ord=184",
    "observe exports-ntdll-LdrpResGetMappingSize ntdll.dll code ord=191",
    "observe exports-ntdll-LdrpResGetResourceDirectory ntdll.dll code ord=192",
    "observe exports-ntdll-NtFlushInstallUILanguage ntdll.dll code ord=373",
    "observe exports-ntdll-NtGetMUIRegistryInfo ntdll.dll code ord=390",
    "observe exports-ntdll-NtIsUILanguageComitted ntdll.dll code ord=406",
    "observe exports-ntdll-NtQueryDefaultUILanguage ntdll.dll code ord=486",
    "observe exports-ntdll-NtQueryInstallUILanguage ntdll.dll code ord=508",
    "observe exports-ntdll-NtSetDefaultUILanguage ntdll.dll code ord=597",
    "observe exports-ntdll-RtlCleanUpTEBLangLists ntdll.dll code ord=802",
    "observe exports-ntdll-RtlGetFileMUIPath ntdll.dll code ord=1102",
    "observe exports-ntdll-RtlGetProcessPreferredUILanguages ntdll.dll code ord=1131",
    "observe exports-ntdll-RtlGetSystemPreferredUILanguages ntdll.dll code ord=1143",
    "observe exports-ntdll-RtlGetThreadLangIdByIndex ntdll.dll code ord=1147",
    "observe exports-ntdll-RtlGetThreadPreferredUILanguages ntdll.dll code ord=1148",
    "observe exports-ntdll-RtlGetUILanguageInfo ntdll.dll code ord=1151",
    "observe exports-ntdll-RtlGetUserPreferredUILanguages ntdll.dll code ord=1156",
    "observe exports-ntdll-RtlRestoreThreadPreferredUILanguages ntdll.dll code ord=1489",
    "observe exports-ntdll-RtlSetProcessPreferredUILanguages ntdll.dll code ord=1536",
    "observe exports-ntdll-RtlSetThreadPreferredUILanguages ntdll.dll code ord=1550",
    "observe exports-ntdll-RtlSetThreadPreferredUILanguages2 ntdll.dll code ord=1551",
    "observe exports-ntdll-RtlpGetSystemDefaultUILanguage ntdll.dll code ord=1732",
    "observe exports-ntdll-RtlpGetUserOrMachineUILanguage4NLS ntdll.dll code ord=1733",
    "observe exports-ntdll-RtlpQueryDefaultUILanguage ntdll.dll code ord=1750",
    "observe exports-ntdll-RtlpRefreshCachedUILanguage ntdll.dll code ord=1753",
    "observe exports-ntdll-RtlpSetPreferredUILanguages ntdll.dll code ord=1756",
    "observe exports-ntdll-RtlpSetUserPreferredUILanguages ntdll.dll code ord=1757",
    "observe exports-ntdll-RtlpVerifyAndCommitUILanguageSettings ntdll.dll code ord=1761",
    "observe exports-ntdll-ZwFlushInstallUILanguage ntdll.dll code ord=2044",
    "observe exports-ntdll-ZwGetMUIRegistryInfo ntdll.dll code ord=2061",
    "observe exports-ntdll-ZwIsUILanguageComitted ntdll.dll code ord=2076",
    "observe exports-ntdll-ZwQueryDefaultUILanguage ntdll.dll code ord=2156",
    "observe exports-ntdll-ZwQueryInstallUILanguage ntdll.dll code ord=2178",
    "observe exports-ntdll-ZwSetDefaultUILanguage ntdll.dll code ord=2267",
    "observe exports-shlwapi-GetAcceptLanguagesA shlwapi.dll code ord=14",
    "observe exports-shlwapi-GetAcceptLanguagesW shlwapi.dll code ord=15",
    "observe exports-shlwapi-SHLoadIndirectString shlwapi.dll code ord=487",
    "observe exports-user32-LoadStringA user32.dll code ord=2122",
    "observe exports-user32-LoadStringW user32.dll code ord=2123",
    "observe exports-version-VerLanguageNameA kernel32.dll fwd=KERNEL32.VerLanguageNameA ord=14",
    "observe exports-version-VerLanguageNameW kernel32.dll fwd=KERNEL32.VerLanguageNameW ord=15",
    "observe begin-registry ",
    "observe registry-hkcu-desktop [PreferredUILanguages] r=2",
    "observe registry-hkcu-desktop [PreferredUILanguagesPending] r=2",
    "observe registry-hkcu-desktop [PreviousPreferredUILanguages] r=2",
    "observe registry-hkcu-desktop [MultiUILanguageId] r=2",
    "observe registry-hkcu-desktop [MachinePreferredUILanguages] r=2",
    "observe registry-hkcu-desktop-muicached [MachinePreferredUILanguages] type=7 data=[en-US\\u0000]",
    "observe registry-hkcu-desktop-muicached-subkeys end=259",
    "observe registry-hkcu-international [LocaleName] type=1 data=[en-US\\u0000]",
    "observe registry-hkcu-international [Locale] type=1 data=[00000409\\u0000]",
    "observe registry-hkcu-international [sLanguage] type=1 data=[ENU\\u0000]",
    "observe registry-hkcu-international [sCountry] r=2",
    "observe registry-hkcu-international [iCountry] type=1 data=[1\\u0000]",
    "observe registry-hkcu-international-userprofile [Languages] type=7 data=[en-US\\u0000\\u0000]",
    "observe registry-hkcu-international-userprofile [ShowAutoCorrection] type=4 data=0x1",
    "observe registry-hkcu-international-userprofile [ShowTextPrediction] type=4 data=0x1",
    "observe registry-hkcu-international-userprofile [ShowCasing] type=4 data=0x1",
    "observe registry-hkcu-international-userprofile [ShowShiftLock] type=4 data=0x1",
    "observe registry-hkcu-international-userprofile-subkeys [en-US] end=259",
    "observe registry-hkcu-international-userprofile-sub [en-US] [0409:00000409] type=4 data=0x1",
    "observe registry-hklm-mui-subkeys [CallbackDlls] [LanguageSettings] [PreinstalledLanguages] [Settings] [StringCacheSettings] [UILanguages] end=259",
    "observe registry-hklm-mui-settings-subkeys [LanguageConfiguration] end=259",
    "observe registry-hklm-mui-uilanguages-subkeys [en-US] end=259",
    "observe registry-hklm-mui-uilanguages-sub [en-US] [LCID] type=4 data=0x409",
    "observe registry-hklm-mui-uilanguages-sub [en-US] [Type] type=4 data=0x111",
    "observe registry-hklm-nls-language [Default] type=1 data=[0409\\u0000]",
    "observe registry-hklm-nls-language [InstallLanguage] type=1 data=[0409\\u0000]",
    "observe registry-hklm-nls-language [InstallLanguageFallback] r=2",
    "observe registry-hku-default-desktop [PreferredUILanguages] r=2",
    "observe registry-hku-default-desktop [PreferredUILanguagesPending] r=2",
    "observe registry-hku-default-desktop [PreviousPreferredUILanguages] r=2",
    "observe registry-hku-default-desktop [MultiUILanguageId] r=2",
    "observe registry-hku-default-desktop [MachinePreferredUILanguages] r=2",
    "observe registry-hku-default-desktop-muicached [MachinePreferredUILanguages] type=7 data=[en-US\\u0000]",
    "observe registry-hku-default-desktop-muicached-subkeys end=259",
    "observe registry-hklm-policies-mui open=2",
    "observe begin-query ",
    "observe query-GetUserDefaultUILanguage 0x409",
    "observe query-GetSystemDefaultUILanguage 0x409",
    "observe query-GetThreadUILanguage 0x409",
    "observe query-GetProcessPreferredUILanguages-0x0-null r=1 e=0 n=3435973836 cch=2",
    "observe query-GetProcessPreferredUILanguages-0x0-big r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe query-GetProcessPreferredUILanguages-0x0-exact r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe query-GetProcessPreferredUILanguages-0x0-short r=0 e=122 n=3435973836 cch=2 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x0-zero r=0 e=122 n=3435973836 cch=2 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x4-null r=1 e=0 n=3435973836 cch=2",
    "observe query-GetProcessPreferredUILanguages-0x4-big r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe query-GetProcessPreferredUILanguages-0x4-exact r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe query-GetProcessPreferredUILanguages-0x4-short r=0 e=122 n=3435973836 cch=2 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x4-zero r=0 e=122 n=3435973836 cch=2 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x8-null r=1 e=0 n=3435973836 cch=2",
    "observe query-GetProcessPreferredUILanguages-0x8-big r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe query-GetProcessPreferredUILanguages-0x8-exact r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe query-GetProcessPreferredUILanguages-0x8-short r=0 e=122 n=3435973836 cch=2 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x8-zero r=0 e=122 n=3435973836 cch=2 data=[]",
    "observe query-GetProcessPreferredUILanguages-0xc-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetProcessPreferredUILanguages-0xc-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetProcessPreferredUILanguages-0xc-exact nosize",
    "observe query-GetProcessPreferredUILanguages-0xc-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x14-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetProcessPreferredUILanguages-0x14-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x14-exact nosize",
    "observe query-GetProcessPreferredUILanguages-0x14-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x18-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetProcessPreferredUILanguages-0x18-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x18-exact nosize",
    "observe query-GetProcessPreferredUILanguages-0x18-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x24-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetProcessPreferredUILanguages-0x24-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x24-exact nosize",
    "observe query-GetProcessPreferredUILanguages-0x24-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x28-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetProcessPreferredUILanguages-0x28-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x28-exact nosize",
    "observe query-GetProcessPreferredUILanguages-0x28-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x38-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetProcessPreferredUILanguages-0x38-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x38-exact nosize",
    "observe query-GetProcessPreferredUILanguages-0x38-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x48-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetProcessPreferredUILanguages-0x48-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x48-exact nosize",
    "observe query-GetProcessPreferredUILanguages-0x48-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x78-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetProcessPreferredUILanguages-0x78-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x78-exact nosize",
    "observe query-GetProcessPreferredUILanguages-0x78-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x404-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetProcessPreferredUILanguages-0x404-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x404-exact nosize",
    "observe query-GetProcessPreferredUILanguages-0x404-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x408-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetProcessPreferredUILanguages-0x408-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x408-exact nosize",
    "observe query-GetProcessPreferredUILanguages-0x408-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x418-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetProcessPreferredUILanguages-0x418-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x418-exact nosize",
    "observe query-GetProcessPreferredUILanguages-0x418-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x1008-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetProcessPreferredUILanguages-0x1008-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x1008-exact nosize",
    "observe query-GetProcessPreferredUILanguages-0x1008-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x80000008-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetProcessPreferredUILanguages-0x80000008-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetProcessPreferredUILanguages-0x80000008-exact nosize",
    "observe query-GetProcessPreferredUILanguages-0x80000008-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetThreadPreferredUILanguages-0x0-null r=1 e=0 n=2 cch=10",
    "observe query-GetThreadPreferredUILanguages-0x0-big r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x0-exact r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x0-short r=0 e=122 n=2 cch=10 data=[\\u0000\\u0000-US\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x0-zero r=0 e=122 n=2 cch=10 data=[]",
    "observe query-GetThreadPreferredUILanguages-0x4-null r=1 e=0 n=2 cch=11",
    "observe query-GetThreadPreferredUILanguages-0x4-big r=1 e=0 n=2 cch=11 data=[0409\\u00000009\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x4-exact r=1 e=0 n=2 cch=11 data=[0409\\u00000009\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x4-short r=0 e=122 n=2 cch=11 data=[\\u0000\\u000009\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x4-zero r=0 e=122 n=2 cch=11 data=[]",
    "observe query-GetThreadPreferredUILanguages-0x8-null r=1 e=0 n=2 cch=10",
    "observe query-GetThreadPreferredUILanguages-0x8-big r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x8-exact r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x8-short r=0 e=122 n=2 cch=10 data=[\\u0000\\u0000-US\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x8-zero r=0 e=122 n=2 cch=10 data=[]",
    "observe query-GetThreadPreferredUILanguages-0xc-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetThreadPreferredUILanguages-0xc-big r=0 e=87 n=3435973836 cch=256 data=[\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0xc-exact nosize",
    "observe query-GetThreadPreferredUILanguages-0xc-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetThreadPreferredUILanguages-0x14-null r=1 e=0 n=2 cch=11",
    "observe query-GetThreadPreferredUILanguages-0x14-big r=1 e=0 n=2 cch=11 data=[0409\\u00000009\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x14-exact r=1 e=0 n=2 cch=11 data=[0409\\u00000009\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x14-short r=0 e=122 n=2 cch=11 data=[\\u0000\\u000009\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x14-zero r=0 e=122 n=2 cch=11 data=[]",
    "observe query-GetThreadPreferredUILanguages-0x18-null r=1 e=0 n=2 cch=10",
    "observe query-GetThreadPreferredUILanguages-0x18-big r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x18-exact r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x18-short r=0 e=122 n=2 cch=10 data=[\\u0000\\u0000-US\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x18-zero r=0 e=122 n=2 cch=10 data=[]",
    "observe query-GetThreadPreferredUILanguages-0x24-null r=1 e=0 n=2 cch=11",
    "observe query-GetThreadPreferredUILanguages-0x24-big r=1 e=0 n=2 cch=11 data=[0409\\u00000009\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x24-exact r=1 e=0 n=2 cch=11 data=[0409\\u00000009\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x24-short r=0 e=122 n=2 cch=11 data=[\\u0000\\u000009\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x24-zero r=0 e=122 n=2 cch=11 data=[]",
    "observe query-GetThreadPreferredUILanguages-0x28-null r=1 e=0 n=2 cch=10",
    "observe query-GetThreadPreferredUILanguages-0x28-big r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x28-exact r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x28-short r=0 e=122 n=2 cch=10 data=[\\u0000\\u0000-US\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x28-zero r=0 e=122 n=2 cch=10 data=[]",
    "observe query-GetThreadPreferredUILanguages-0x38-null r=1 e=0 n=2 cch=10",
    "observe query-GetThreadPreferredUILanguages-0x38-big r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x38-exact r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x38-short r=0 e=122 n=2 cch=10 data=[\\u0000\\u0000-US\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x38-zero r=0 e=122 n=2 cch=10 data=[]",
    "observe query-GetThreadPreferredUILanguages-0x48-null r=1 e=0 n=0 cch=2",
    "observe query-GetThreadPreferredUILanguages-0x48-big r=1 e=0 n=0 cch=2 data=[\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x48-exact r=1 e=0 n=0 cch=2 data=[\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x48-short r=0 e=122 n=0 cch=2 data=[\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x48-zero r=0 e=122 n=0 cch=2 data=[]",
    "observe query-GetThreadPreferredUILanguages-0x78-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetThreadPreferredUILanguages-0x78-big r=0 e=87 n=3435973836 cch=256 data=[\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x78-exact nosize",
    "observe query-GetThreadPreferredUILanguages-0x78-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetThreadPreferredUILanguages-0x404-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetThreadPreferredUILanguages-0x404-big r=0 e=87 n=3435973836 cch=256 data=[\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x404-exact nosize",
    "observe query-GetThreadPreferredUILanguages-0x404-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetThreadPreferredUILanguages-0x408-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetThreadPreferredUILanguages-0x408-big r=0 e=87 n=3435973836 cch=256 data=[\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x408-exact nosize",
    "observe query-GetThreadPreferredUILanguages-0x408-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetThreadPreferredUILanguages-0x418-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetThreadPreferredUILanguages-0x418-big r=0 e=87 n=3435973836 cch=256 data=[\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x418-exact nosize",
    "observe query-GetThreadPreferredUILanguages-0x418-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetThreadPreferredUILanguages-0x1008-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetThreadPreferredUILanguages-0x1008-big r=0 e=87 n=3435973836 cch=256 data=[\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x1008-exact nosize",
    "observe query-GetThreadPreferredUILanguages-0x1008-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetThreadPreferredUILanguages-0x80000008-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetThreadPreferredUILanguages-0x80000008-big r=0 e=87 n=3435973836 cch=256 data=[\\u0000\\u0000]",
    "observe query-GetThreadPreferredUILanguages-0x80000008-exact nosize",
    "observe query-GetThreadPreferredUILanguages-0x80000008-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetUserPreferredUILanguages-0x0-null r=1 e=0 n=1 cch=7",
    "observe query-GetUserPreferredUILanguages-0x0-big r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe query-GetUserPreferredUILanguages-0x0-exact r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe query-GetUserPreferredUILanguages-0x0-short r=0 e=122 n=3435973836 cch=7 data=[\\u0000\\u0000]",
    "observe query-GetUserPreferredUILanguages-0x0-zero r=0 e=122 n=3435973836 cch=7 data=[]",
    "observe query-GetUserPreferredUILanguages-0x4-null r=1 e=0 n=1 cch=6",
    "observe query-GetUserPreferredUILanguages-0x4-big r=1 e=0 n=1 cch=6 data=[0409\\u0000\\u0000]",
    "observe query-GetUserPreferredUILanguages-0x4-exact r=1 e=0 n=1 cch=6 data=[0409\\u0000\\u0000]",
    "observe query-GetUserPreferredUILanguages-0x4-short r=0 e=122 n=3435973836 cch=6 data=[\\u0000\\u0000]",
    "observe query-GetUserPreferredUILanguages-0x4-zero r=0 e=122 n=3435973836 cch=6 data=[]",
    "observe query-GetUserPreferredUILanguages-0x8-null r=1 e=0 n=1 cch=7",
    "observe query-GetUserPreferredUILanguages-0x8-big r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe query-GetUserPreferredUILanguages-0x8-exact r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe query-GetUserPreferredUILanguages-0x8-short r=0 e=122 n=3435973836 cch=7 data=[\\u0000\\u0000]",
    "observe query-GetUserPreferredUILanguages-0x8-zero r=0 e=122 n=3435973836 cch=7 data=[]",
    "observe query-GetUserPreferredUILanguages-0xc-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetUserPreferredUILanguages-0xc-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetUserPreferredUILanguages-0xc-exact nosize",
    "observe query-GetUserPreferredUILanguages-0xc-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetUserPreferredUILanguages-0x14-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetUserPreferredUILanguages-0x14-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetUserPreferredUILanguages-0x14-exact nosize",
    "observe query-GetUserPreferredUILanguages-0x14-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetUserPreferredUILanguages-0x18-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetUserPreferredUILanguages-0x18-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetUserPreferredUILanguages-0x18-exact nosize",
    "observe query-GetUserPreferredUILanguages-0x18-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetUserPreferredUILanguages-0x24-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetUserPreferredUILanguages-0x24-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetUserPreferredUILanguages-0x24-exact nosize",
    "observe query-GetUserPreferredUILanguages-0x24-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetUserPreferredUILanguages-0x28-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetUserPreferredUILanguages-0x28-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetUserPreferredUILanguages-0x28-exact nosize",
    "observe query-GetUserPreferredUILanguages-0x28-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetUserPreferredUILanguages-0x38-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetUserPreferredUILanguages-0x38-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetUserPreferredUILanguages-0x38-exact nosize",
    "observe query-GetUserPreferredUILanguages-0x38-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetUserPreferredUILanguages-0x48-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetUserPreferredUILanguages-0x48-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetUserPreferredUILanguages-0x48-exact nosize",
    "observe query-GetUserPreferredUILanguages-0x48-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetUserPreferredUILanguages-0x78-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetUserPreferredUILanguages-0x78-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetUserPreferredUILanguages-0x78-exact nosize",
    "observe query-GetUserPreferredUILanguages-0x78-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetUserPreferredUILanguages-0x404-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetUserPreferredUILanguages-0x404-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetUserPreferredUILanguages-0x404-exact nosize",
    "observe query-GetUserPreferredUILanguages-0x404-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetUserPreferredUILanguages-0x408-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetUserPreferredUILanguages-0x408-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetUserPreferredUILanguages-0x408-exact nosize",
    "observe query-GetUserPreferredUILanguages-0x408-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetUserPreferredUILanguages-0x418-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetUserPreferredUILanguages-0x418-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetUserPreferredUILanguages-0x418-exact nosize",
    "observe query-GetUserPreferredUILanguages-0x418-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetUserPreferredUILanguages-0x1008-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetUserPreferredUILanguages-0x1008-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetUserPreferredUILanguages-0x1008-exact nosize",
    "observe query-GetUserPreferredUILanguages-0x1008-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetUserPreferredUILanguages-0x80000008-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetUserPreferredUILanguages-0x80000008-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetUserPreferredUILanguages-0x80000008-exact nosize",
    "observe query-GetUserPreferredUILanguages-0x80000008-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x0-null r=1 e=0 n=1 cch=7",
    "observe query-GetSystemPreferredUILanguages-0x0-big r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe query-GetSystemPreferredUILanguages-0x0-exact r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe query-GetSystemPreferredUILanguages-0x0-short r=0 e=122 n=3435973836 cch=7 data=[\\u0000\\u0000]",
    "observe query-GetSystemPreferredUILanguages-0x0-zero r=0 e=122 n=3435973836 cch=7 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x4-null r=1 e=0 n=1 cch=6",
    "observe query-GetSystemPreferredUILanguages-0x4-big r=1 e=0 n=1 cch=6 data=[0409\\u0000\\u0000]",
    "observe query-GetSystemPreferredUILanguages-0x4-exact r=1 e=0 n=1 cch=6 data=[0409\\u0000\\u0000]",
    "observe query-GetSystemPreferredUILanguages-0x4-short r=0 e=122 n=3435973836 cch=6 data=[\\u0000\\u0000]",
    "observe query-GetSystemPreferredUILanguages-0x4-zero r=0 e=122 n=3435973836 cch=6 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x8-null r=1 e=0 n=1 cch=7",
    "observe query-GetSystemPreferredUILanguages-0x8-big r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe query-GetSystemPreferredUILanguages-0x8-exact r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe query-GetSystemPreferredUILanguages-0x8-short r=0 e=122 n=3435973836 cch=7 data=[\\u0000\\u0000]",
    "observe query-GetSystemPreferredUILanguages-0x8-zero r=0 e=122 n=3435973836 cch=7 data=[]",
    "observe query-GetSystemPreferredUILanguages-0xc-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetSystemPreferredUILanguages-0xc-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetSystemPreferredUILanguages-0xc-exact nosize",
    "observe query-GetSystemPreferredUILanguages-0xc-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x14-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetSystemPreferredUILanguages-0x14-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x14-exact nosize",
    "observe query-GetSystemPreferredUILanguages-0x14-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x18-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetSystemPreferredUILanguages-0x18-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x18-exact nosize",
    "observe query-GetSystemPreferredUILanguages-0x18-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x24-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetSystemPreferredUILanguages-0x24-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x24-exact nosize",
    "observe query-GetSystemPreferredUILanguages-0x24-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x28-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetSystemPreferredUILanguages-0x28-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x28-exact nosize",
    "observe query-GetSystemPreferredUILanguages-0x28-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x38-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetSystemPreferredUILanguages-0x38-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x38-exact nosize",
    "observe query-GetSystemPreferredUILanguages-0x38-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x48-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetSystemPreferredUILanguages-0x48-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x48-exact nosize",
    "observe query-GetSystemPreferredUILanguages-0x48-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x78-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetSystemPreferredUILanguages-0x78-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x78-exact nosize",
    "observe query-GetSystemPreferredUILanguages-0x78-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x404-null r=1 e=0 n=1 cch=6",
    "observe query-GetSystemPreferredUILanguages-0x404-big r=1 e=0 n=1 cch=6 data=[0409\\u0000\\u0000]",
    "observe query-GetSystemPreferredUILanguages-0x404-exact r=1 e=0 n=1 cch=6 data=[0409\\u0000\\u0000]",
    "observe query-GetSystemPreferredUILanguages-0x404-short r=0 e=122 n=3435973836 cch=6 data=[\\u0000\\u0000]",
    "observe query-GetSystemPreferredUILanguages-0x404-zero r=0 e=122 n=3435973836 cch=6 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x408-null r=1 e=0 n=1 cch=7",
    "observe query-GetSystemPreferredUILanguages-0x408-big r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe query-GetSystemPreferredUILanguages-0x408-exact r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe query-GetSystemPreferredUILanguages-0x408-short r=0 e=122 n=3435973836 cch=7 data=[\\u0000\\u0000]",
    "observe query-GetSystemPreferredUILanguages-0x408-zero r=0 e=122 n=3435973836 cch=7 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x418-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetSystemPreferredUILanguages-0x418-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x418-exact nosize",
    "observe query-GetSystemPreferredUILanguages-0x418-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x1008-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetSystemPreferredUILanguages-0x1008-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x1008-exact nosize",
    "observe query-GetSystemPreferredUILanguages-0x1008-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x80000008-null r=0 e=87 n=3435973836 cch=0",
    "observe query-GetSystemPreferredUILanguages-0x80000008-big r=0 e=87 n=3435973836 cch=256 data=[]",
    "observe query-GetSystemPreferredUILanguages-0x80000008-exact nosize",
    "observe query-GetSystemPreferredUILanguages-0x80000008-zero r=0 e=87 n=3435973836 cch=0 data=[]",
    "observe begin-nt ",
    "observe nt-NtQueryDefaultUILanguage st=0x0 lang=0xcccc0409",
    "observe nt-NtQueryInstallUILanguage st=0x0 lang=0xcccc0409",
    "observe nt-NtIsUILanguageComitted st=0x0",
    "observe nt-NtGetMUIRegistryInfo-0x1 st=0x0 size=1232",
    "observe nt-NtGetMUIRegistryInfo-0x0 st=0x0 size=1232",
    "observe nt-NtGetMUIRegistryInfo-0x4 st=0xc000000d size=0",
    "observe nt-NtSetDefaultUILanguage-current st=0x0",
    "observe nt-NtQueryDefaultUILanguage st=0x0 lang=0xcccc0409",
    "observe nt-NtFlushInstallUILanguage-install-0 st=0xc0000022",
    "observe nt-zw-ZwQueryDefaultUILanguage same",
    "observe nt-zw-ZwQueryInstallUILanguage same",
    "observe nt-zw-ZwSetDefaultUILanguage same",
    "observe nt-zw-ZwFlushInstallUILanguage same",
    "observe nt-zw-ZwIsUILanguageComitted same",
    "observe nt-zw-ZwGetMUIRegistryInfo same",
    "observe nt-RtlGetThreadPreferredUILanguages-0x8-null st=0x0 n=2 len=10",
    "observe nt-RtlGetThreadPreferredUILanguages-0x8-big st=0x0 n=2 len=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe nt-RtlGetThreadPreferredUILanguages-0x4-null st=0x0 n=2 len=11",
    "observe nt-RtlGetThreadPreferredUILanguages-0x4-big st=0x0 n=2 len=11 data=[0409\\u00000009\\u0000\\u0000]",
    "observe nt-RtlGetThreadPreferredUILanguages-0x38-null st=0x0 n=2 len=10",
    "observe nt-RtlGetThreadPreferredUILanguages-0x38-big st=0x0 n=2 len=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe nt-RtlGetProcessPreferredUILanguages-0x8-null st=0x0 n=3435973836 len=2",
    "observe nt-RtlGetProcessPreferredUILanguages-0x8-big st=0x0 n=3435973836 len=2 data=[\\u0000\\u0000]",
    "observe nt-RtlGetProcessPreferredUILanguages-0x4-null st=0x0 n=3435973836 len=2",
    "observe nt-RtlGetProcessPreferredUILanguages-0x4-big st=0x0 n=3435973836 len=2 data=[\\u0000\\u0000]",
    "observe nt-RtlGetProcessPreferredUILanguages-0x38-null st=0xc000000d n=3435973836 len=0",
    "observe nt-RtlGetProcessPreferredUILanguages-0x38-big st=0xc000000d n=3435973836 len=256 data=[]",
    "observe nt-RtlGetSystemPreferredUILanguages-0x8-null st=0x0 n=1 len=7",
    "observe nt-RtlGetSystemPreferredUILanguages-0x8-big st=0x0 n=1 len=7 data=[en-US\\u0000\\u0000]",
    "observe nt-RtlGetSystemPreferredUILanguages-0x4-null st=0x0 n=1 len=6",
    "observe nt-RtlGetSystemPreferredUILanguages-0x4-big st=0x0 n=1 len=6 data=[0409\\u0000\\u0000]",
    "observe nt-RtlGetSystemPreferredUILanguages-0x38-null st=0xc000000d n=3435973836 len=0",
    "observe nt-RtlGetSystemPreferredUILanguages-0x38-big st=0xc000000d n=3435973836 len=256 data=[]",
    "observe nt-RtlGetUserPreferredUILanguages-0x8-null st=0x0 n=1 len=7",
    "observe nt-RtlGetUserPreferredUILanguages-0x8-big st=0x0 n=1 len=7 data=[en-US\\u0000\\u0000]",
    "observe nt-RtlGetUserPreferredUILanguages-0x4-null st=0x0 n=1 len=6",
    "observe nt-RtlGetUserPreferredUILanguages-0x4-big st=0x0 n=1 len=6 data=[0409\\u0000\\u0000]",
    "observe nt-RtlGetUserPreferredUILanguages-0x38-null st=0xc000000d n=3435973836 len=0",
    "observe nt-RtlGetUserPreferredUILanguages-0x38-big st=0xc000000d n=3435973836 len=256 data=[]",
    "observe nt-RtlGetUILanguageInfo-en-US-null st=0x0 n=2 attrs=0x171",
    "observe nt-RtlGetUILanguageInfo-en-US-big st=0x0 n=2 attrs=0x171 data=[\\u0000\\u0000]",
    "observe nt-RtlGetUILanguageInfo-de-DE-big st=0xc0000034 n=2 attrs=0x0 data=[\\u0000\\u0000]",
    "observe nt-RtlGetUILanguageInfo-invalid-big st=0xc000000d n=2 attrs=0x0 data=[\\u0000\\u0000]",
    "observe nt-RtlpGetSystemDefaultUILanguage st=0xc000000d lcid=0xcccccccc",
    "observe nt-RtlSetThreadPreferredUILanguages no-public-declaration present=1",
    "observe nt-RtlSetThreadPreferredUILanguages2 no-public-declaration present=1",
    "observe nt-RtlSetProcessPreferredUILanguages no-public-declaration present=1",
    "observe nt-RtlRestoreThreadPreferredUILanguages no-public-declaration present=1",
    "observe nt-RtlGetThreadLangIdByIndex no-public-declaration present=1",
    "observe nt-RtlpGetUserOrMachineUILanguage4NLS no-public-declaration present=1",
    "observe nt-RtlpQueryDefaultUILanguage no-public-declaration present=1",
    "observe nt-RtlpRefreshCachedUILanguage no-public-declaration present=1",
    "observe nt-RtlpSetPreferredUILanguages no-public-declaration present=1",
    "observe nt-RtlpSetUserPreferredUILanguages no-public-declaration present=1",
    "observe nt-RtlpVerifyAndCommitUILanguageSettings no-public-declaration present=1",
    "observe begin-info ",
    "observe info-GetUILanguageInfo-0x0-en-US-null r=1 e=0 cch=2 attrs=0x61",
    "observe info-GetUILanguageInfo-0x0-en-US-big r=1 e=0 cch=2 attrs=0x61 data=[\\u0000\\u0000]",
    "observe info-GetUILanguageInfo-0x0-de-DE-null r=0 e=2 cch=2 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x0-de-DE-big r=0 e=2 cch=2 attrs=0xcccccccc data=[\\u0000\\u0000]",
    "observe info-GetUILanguageInfo-0x0-invalid-null r=0 e=87 cch=2 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x0-invalid-big r=0 e=87 cch=2 attrs=0xcccccccc data=[\\u0000\\u0000]",
    "observe info-GetUILanguageInfo-0x0-en-US+de-DE-null r=0 e=2 cch=2 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x0-en-US+de-DE-big r=0 e=2 cch=2 attrs=0xcccccccc data=[\\u0000\\u0000]",
    "observe info-GetUILanguageInfo-0x0-id-0409-null r=0 e=87 cch=2 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x0-id-0409-big r=0 e=87 cch=2 attrs=0xcccccccc data=[\\u0000\\u0000]",
    "observe info-GetUILanguageInfo-0x0-empty-null r=0 e=87 cch=0 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x0-empty-big r=0 e=87 cch=256 attrs=0xcccccccc data=[]",
    "observe info-GetUILanguageInfo-0x4-en-US-null r=0 e=87 cch=2 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x4-en-US-big r=0 e=87 cch=2 attrs=0xcccccccc data=[\\u0000\\u0000]",
    "observe info-GetUILanguageInfo-0x4-de-DE-null r=0 e=87 cch=2 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x4-de-DE-big r=0 e=87 cch=2 attrs=0xcccccccc data=[\\u0000\\u0000]",
    "observe info-GetUILanguageInfo-0x4-invalid-null r=0 e=87 cch=2 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x4-invalid-big r=0 e=87 cch=2 attrs=0xcccccccc data=[\\u0000\\u0000]",
    "observe info-GetUILanguageInfo-0x4-en-US+de-DE-null r=0 e=87 cch=2 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x4-en-US+de-DE-big r=0 e=87 cch=2 attrs=0xcccccccc data=[\\u0000\\u0000]",
    "observe info-GetUILanguageInfo-0x4-id-0409-null r=1 e=0 cch=2 attrs=0x61",
    "observe info-GetUILanguageInfo-0x4-id-0409-big r=1 e=0 cch=2 attrs=0x61 data=[\\u0000\\u0000]",
    "observe info-GetUILanguageInfo-0x4-empty-null r=0 e=87 cch=0 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x4-empty-big r=0 e=87 cch=256 attrs=0xcccccccc data=[]",
    "observe info-GetUILanguageInfo-0x8-en-US-null r=1 e=0 cch=2 attrs=0x61",
    "observe info-GetUILanguageInfo-0x8-en-US-big r=1 e=0 cch=2 attrs=0x61 data=[\\u0000\\u0000]",
    "observe info-GetUILanguageInfo-0x8-de-DE-null r=0 e=2 cch=2 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x8-de-DE-big r=0 e=2 cch=2 attrs=0xcccccccc data=[\\u0000\\u0000]",
    "observe info-GetUILanguageInfo-0x8-invalid-null r=0 e=87 cch=2 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x8-invalid-big r=0 e=87 cch=2 attrs=0xcccccccc data=[\\u0000\\u0000]",
    "observe info-GetUILanguageInfo-0x8-en-US+de-DE-null r=0 e=2 cch=2 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x8-en-US+de-DE-big r=0 e=2 cch=2 attrs=0xcccccccc data=[\\u0000\\u0000]",
    "observe info-GetUILanguageInfo-0x8-id-0409-null r=0 e=87 cch=2 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x8-id-0409-big r=0 e=87 cch=2 attrs=0xcccccccc data=[\\u0000\\u0000]",
    "observe info-GetUILanguageInfo-0x8-empty-null r=0 e=87 cch=0 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x8-empty-big r=0 e=87 cch=256 attrs=0xcccccccc data=[]",
    "observe info-GetUILanguageInfo-0xc-en-US-null r=0 e=87 cch=0 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0xc-en-US-big r=0 e=87 cch=256 attrs=0xcccccccc data=[]",
    "observe info-GetUILanguageInfo-0xc-de-DE-null r=0 e=87 cch=0 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0xc-de-DE-big r=0 e=87 cch=256 attrs=0xcccccccc data=[]",
    "observe info-GetUILanguageInfo-0xc-invalid-null r=0 e=87 cch=0 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0xc-invalid-big r=0 e=87 cch=256 attrs=0xcccccccc data=[]",
    "observe info-GetUILanguageInfo-0xc-en-US+de-DE-null r=0 e=87 cch=0 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0xc-en-US+de-DE-big r=0 e=87 cch=256 attrs=0xcccccccc data=[]",
    "observe info-GetUILanguageInfo-0xc-id-0409-null r=0 e=87 cch=0 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0xc-id-0409-big r=0 e=87 cch=256 attrs=0xcccccccc data=[]",
    "observe info-GetUILanguageInfo-0xc-empty-null r=0 e=87 cch=0 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0xc-empty-big r=0 e=87 cch=256 attrs=0xcccccccc data=[]",
    "observe info-GetUILanguageInfo-0x10-en-US-null r=0 e=87 cch=0 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x10-en-US-big r=0 e=87 cch=256 attrs=0xcccccccc data=[]",
    "observe info-GetUILanguageInfo-0x10-de-DE-null r=0 e=87 cch=0 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x10-de-DE-big r=0 e=87 cch=256 attrs=0xcccccccc data=[]",
    "observe info-GetUILanguageInfo-0x10-invalid-null r=0 e=87 cch=0 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x10-invalid-big r=0 e=87 cch=256 attrs=0xcccccccc data=[]",
    "observe info-GetUILanguageInfo-0x10-en-US+de-DE-null r=0 e=87 cch=0 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x10-en-US+de-DE-big r=0 e=87 cch=256 attrs=0xcccccccc data=[]",
    "observe info-GetUILanguageInfo-0x10-id-0409-null r=0 e=87 cch=0 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x10-id-0409-big r=0 e=87 cch=256 attrs=0xcccccccc data=[]",
    "observe info-GetUILanguageInfo-0x10-empty-null r=0 e=87 cch=0 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x10-empty-big r=0 e=87 cch=256 attrs=0xcccccccc data=[]",
    "observe info-GetUILanguageInfo-0x1008-en-US-null r=0 e=87 cch=0 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x1008-en-US-big r=0 e=87 cch=256 attrs=0xcccccccc data=[]",
    "observe info-GetUILanguageInfo-0x1008-de-DE-null r=0 e=87 cch=0 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x1008-de-DE-big r=0 e=87 cch=256 attrs=0xcccccccc data=[]",
    "observe info-GetUILanguageInfo-0x1008-invalid-null r=0 e=87 cch=0 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x1008-invalid-big r=0 e=87 cch=256 attrs=0xcccccccc data=[]",
    "observe info-GetUILanguageInfo-0x1008-en-US+de-DE-null r=0 e=87 cch=0 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x1008-en-US+de-DE-big r=0 e=87 cch=256 attrs=0xcccccccc data=[]",
    "observe info-GetUILanguageInfo-0x1008-id-0409-null r=0 e=87 cch=0 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x1008-id-0409-big r=0 e=87 cch=256 attrs=0xcccccccc data=[]",
    "observe info-GetUILanguageInfo-0x1008-empty-null r=0 e=87 cch=0 attrs=0xcccccccc",
    "observe info-GetUILanguageInfo-0x1008-empty-big r=0 e=87 cch=256 attrs=0xcccccccc data=[]",
    "observe info-IsValidUILanguage no-public-declaration present=0",
    "observe info-EnumUILanguagesW-0x0 r=1 e=0 count=1 lparam=same list=[0409]",
    "observe info-EnumUILanguagesA-0x0 r=1 e=0 count=1 lparam=same list=[0409]",
    "observe info-EnumUILanguagesW-0x4 r=1 e=0 count=1 lparam=same list=[0409]",
    "observe info-EnumUILanguagesA-0x4 r=1 e=0 count=1 lparam=same list=[0409]",
    "observe info-EnumUILanguagesW-0x8 r=1 e=0 count=1 lparam=same list=[en-US]",
    "observe info-EnumUILanguagesA-0x8 r=1 e=0 count=1 lparam=same list=[en-US]",
    "observe info-EnumUILanguagesW-0x20 r=1 e=0 count=1 lparam=same list=[0409]",
    "observe info-EnumUILanguagesA-0x20 r=1 e=0 count=1 lparam=same list=[0409]",
    "observe info-EnumUILanguagesW-0x40 r=1 e=0 count=1 lparam=same list=[0409]",
    "observe info-EnumUILanguagesA-0x40 r=1 e=0 count=1 lparam=same list=[0409]",
    "observe info-EnumUILanguagesW-0x24 r=1 e=0 count=1 lparam=same list=[0409]",
    "observe info-EnumUILanguagesA-0x24 r=1 e=0 count=1 lparam=same list=[0409]",
    "observe info-EnumUILanguagesW-0x28 r=1 e=0 count=1 lparam=same list=[en-US]",
    "observe info-EnumUILanguagesA-0x28 r=1 e=0 count=1 lparam=same list=[en-US]",
    "observe info-EnumUILanguagesW-0x48 r=1 e=0 count=1 lparam=same list=[en-US]",
    "observe info-EnumUILanguagesA-0x48 r=1 e=0 count=1 lparam=same list=[en-US]",
    "observe info-EnumUILanguagesW-0x10 r=1 e=0 count=1 lparam=same list=[0409]",
    "observe info-EnumUILanguagesA-0x10 r=1 e=0 count=1 lparam=same list=[0409]",
    "observe info-EnumUILanguagesW-0x80000000 r=0 e=1004 count=0 lparam=same list=[]",
    "observe info-EnumUILanguagesA-0x80000000 r=0 e=1004 count=0 lparam=same list=[]",
    "observe info-IsValidLanguageGroup-0x0-0x0 r=0 e=0",
    "observe info-IsValidLanguageGroup-0x0-0x1 r=0 e=0",
    "observe info-IsValidLanguageGroup-0x0-0x2 r=0 e=0",
    "observe info-IsValidLanguageGroup-0x0-0x3 r=0 e=0",
    "observe info-IsValidLanguageGroup-0x1-0x0 r=1 e=0",
    "observe info-IsValidLanguageGroup-0x1-0x1 r=1 e=0",
    "observe info-IsValidLanguageGroup-0x1-0x2 r=1 e=0",
    "observe info-IsValidLanguageGroup-0x1-0x3 r=0 e=0",
    "observe info-IsValidLanguageGroup-0x2-0x0 r=1 e=0",
    "observe info-IsValidLanguageGroup-0x2-0x1 r=1 e=0",
    "observe info-IsValidLanguageGroup-0x2-0x2 r=1 e=0",
    "observe info-IsValidLanguageGroup-0x2-0x3 r=0 e=0",
    "observe info-IsValidLanguageGroup-0x7-0x0 r=1 e=0",
    "observe info-IsValidLanguageGroup-0x7-0x1 r=1 e=0",
    "observe info-IsValidLanguageGroup-0x7-0x2 r=1 e=0",
    "observe info-IsValidLanguageGroup-0x7-0x3 r=0 e=0",
    "observe info-IsValidLanguageGroup-0xa-0x0 r=1 e=0",
    "observe info-IsValidLanguageGroup-0xa-0x1 r=1 e=0",
    "observe info-IsValidLanguageGroup-0xa-0x2 r=1 e=0",
    "observe info-IsValidLanguageGroup-0xa-0x3 r=0 e=0",
    "observe info-IsValidLanguageGroup-0x11-0x0 r=1 e=0",
    "observe info-IsValidLanguageGroup-0x11-0x1 r=1 e=0",
    "observe info-IsValidLanguageGroup-0x11-0x2 r=1 e=0",
    "observe info-IsValidLanguageGroup-0x11-0x3 r=0 e=0",
    "observe info-IsValidLanguageGroup-0x12-0x0 r=0 e=0",
    "observe info-IsValidLanguageGroup-0x12-0x1 r=0 e=0",
    "observe info-IsValidLanguageGroup-0x12-0x2 r=0 e=0",
    "observe info-IsValidLanguageGroup-0x12-0x3 r=0 e=0",
    "observe info-IsValidLanguageGroup-0xffff-0x0 r=0 e=0",
    "observe info-IsValidLanguageGroup-0xffff-0x1 r=0 e=0",
    "observe info-IsValidLanguageGroup-0xffff-0x2 r=0 e=0",
    "observe info-IsValidLanguageGroup-0xffff-0x3 r=0 e=0",
    "observe info-EnumLanguageGroupLocalesW-0x1-0x0 r=1 e=0 count=159 lparam=same fnv=0x42607823712a772f first=[0x1:0x403:00000403,0x1:0x406:00000406,0x1:0x407:00000407,0x1:0x409:00000409]",
    "observe info-EnumLanguageGroupLocalesA-0x1-0x0 r=1 e=0 count=159 lparam=same fnv=0x42607823712a772f first=[0x1:0x403:00000403,0x1:0x406:00000406,0x1:0x407:00000407,0x1:0x409:00000409]",
    "observe info-EnumLanguageGroupLocalesW-0x1-0x1 r=0 e=1004 count=0 lparam=same fnv=0xcbf29ce484222325 first=[]",
    "observe info-EnumLanguageGroupLocalesA-0x1-0x1 r=0 e=1004 count=0 lparam=same fnv=0xcbf29ce484222325 first=[]",
    "observe info-EnumLanguageGroupLocalesW-0x7-0x0 r=1 e=0 count=2 lparam=same fnv=0x266d741e51f639f1 first=[0x7:0x411:00000411,0x7:0x40411:00040411]",
    "observe info-EnumLanguageGroupLocalesA-0x7-0x0 r=1 e=0 count=2 lparam=same fnv=0x266d741e51f639f1 first=[0x7:0x411:00000411,0x7:0x40411:00040411]",
    "observe info-EnumLanguageGroupLocalesW-0x7-0x1 r=0 e=1004 count=0 lparam=same fnv=0xcbf29ce484222325 first=[]",
    "observe info-EnumLanguageGroupLocalesA-0x7-0x1 r=0 e=1004 count=0 lparam=same fnv=0xcbf29ce484222325 first=[]",
    "observe info-EnumLanguageGroupLocalesW-0x11-0x0 r=1 e=0 count=1 lparam=same fnv=0x1045edbff29a1d9a first=[0x11:0x42b:0000042b]",
    "observe info-EnumLanguageGroupLocalesA-0x11-0x0 r=1 e=0 count=1 lparam=same fnv=0x1045edbff29a1d9a first=[0x11:0x42b:0000042b]",
    "observe info-EnumLanguageGroupLocalesW-0x11-0x1 r=0 e=1004 count=0 lparam=same fnv=0xcbf29ce484222325 first=[]",
    "observe info-EnumLanguageGroupLocalesA-0x11-0x1 r=0 e=1004 count=0 lparam=same fnv=0xcbf29ce484222325 first=[]",
    "observe info-EnumLanguageGroupLocalesW-0x99-0x0 r=0 e=87 count=0 lparam=same fnv=0xcbf29ce484222325 first=[]",
    "observe info-EnumLanguageGroupLocalesA-0x99-0x0 r=0 e=87 count=0 lparam=same fnv=0xcbf29ce484222325 first=[]",
    "observe info-EnumLanguageGroupLocalesW-0x99-0x1 r=0 e=87 count=0 lparam=same fnv=0xcbf29ce484222325 first=[]",
    "observe info-EnumLanguageGroupLocalesA-0x99-0x1 r=0 e=87 count=0 lparam=same fnv=0xcbf29ce484222325 first=[]",
    "observe info-VerLanguageNameW-kernel32-0x0-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernel32-0x0-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameW-kernel32-0x0-1 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernel32-0x0-1 r=0 e=0 data=[\\u0000]",
    "observe info-VerLanguageNameW-kernel32-0x0-8 r=7 e=0 data=[Languag\\u0000]",
    "observe info-VerLanguageNameA-kernel32-0x0-8 r=7 e=0 data=[Languag\\u0000]",
    "observe info-VerLanguageNameW-kernel32-0x0-128 r=16 e=0 data=[Language Neutral\\u0000]",
    "observe info-VerLanguageNameA-kernel32-0x0-128 r=16 e=0 data=[Language Neutral\\u0000]",
    "observe info-VerLanguageNameW-kernel32-0x409-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernel32-0x409-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameW-kernel32-0x409-1 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernel32-0x409-1 r=0 e=0 data=[\\u0000]",
    "observe info-VerLanguageNameW-kernel32-0x409-8 r=7 e=0 data=[English\\u0000]",
    "observe info-VerLanguageNameA-kernel32-0x409-8 r=7 e=0 data=[English\\u0000]",
    "observe info-VerLanguageNameW-kernel32-0x409-128 r=23 e=0 data=[English (United States)\\u0000]",
    "observe info-VerLanguageNameA-kernel32-0x409-128 r=23 e=0 data=[English (United States)\\u0000]",
    "observe info-VerLanguageNameW-kernel32-0x410-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernel32-0x410-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameW-kernel32-0x410-1 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernel32-0x410-1 r=0 e=0 data=[\\u0000]",
    "observe info-VerLanguageNameW-kernel32-0x410-8 r=7 e=0 data=[Italian\\u0000]",
    "observe info-VerLanguageNameA-kernel32-0x410-8 r=7 e=0 data=[Italian\\u0000]",
    "observe info-VerLanguageNameW-kernel32-0x410-128 r=15 e=0 data=[Italian (Italy)\\u0000]",
    "observe info-VerLanguageNameA-kernel32-0x410-128 r=15 e=0 data=[Italian (Italy)\\u0000]",
    "observe info-VerLanguageNameW-kernel32-0x804-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernel32-0x804-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameW-kernel32-0x804-1 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernel32-0x804-1 r=0 e=0 data=[\\u0000]",
    "observe info-VerLanguageNameW-kernel32-0x804-8 r=7 e=0 data=[Chinese\\u0000]",
    "observe info-VerLanguageNameA-kernel32-0x804-8 r=7 e=0 data=[Chinese\\u0000]",
    "observe info-VerLanguageNameW-kernel32-0x804-128 r=36 e=0 data=[Chinese (Simplified, Mainland China)\\u0000]",
    "observe info-VerLanguageNameA-kernel32-0x804-128 r=36 e=0 data=[Chinese (Simplified, Mainland China)\\u0000]",
    "observe info-VerLanguageNameW-kernel32-0x1234-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernel32-0x1234-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameW-kernel32-0x1234-1 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernel32-0x1234-1 r=0 e=0 data=[\\u0000]",
    "observe info-VerLanguageNameW-kernel32-0x1234-8 r=7 e=0 data=[Languag\\u0000]",
    "observe info-VerLanguageNameA-kernel32-0x1234-8 r=7 e=0 data=[Languag\\u0000]",
    "observe info-VerLanguageNameW-kernel32-0x1234-128 r=16 e=0 data=[Language Neutral\\u0000]",
    "observe info-VerLanguageNameA-kernel32-0x1234-128 r=16 e=0 data=[Language Neutral\\u0000]",
    "observe info-VerLanguageNameW-kernel32-0xffff-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernel32-0xffff-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameW-kernel32-0xffff-1 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernel32-0xffff-1 r=0 e=0 data=[\\u0000]",
    "observe info-VerLanguageNameW-kernel32-0xffff-8 r=7 e=0 data=[Languag\\u0000]",
    "observe info-VerLanguageNameA-kernel32-0xffff-8 r=7 e=0 data=[Languag\\u0000]",
    "observe info-VerLanguageNameW-kernel32-0xffff-128 r=16 e=0 data=[Language Neutral\\u0000]",
    "observe info-VerLanguageNameA-kernel32-0xffff-128 r=16 e=0 data=[Language Neutral\\u0000]",
    "observe info-VerLanguageNameW-kernelbase-0x0-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernelbase-0x0-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameW-kernelbase-0x0-1 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernelbase-0x0-1 r=0 e=0 data=[\\u0000]",
    "observe info-VerLanguageNameW-kernelbase-0x0-8 r=7 e=0 data=[Languag\\u0000]",
    "observe info-VerLanguageNameA-kernelbase-0x0-8 r=7 e=0 data=[Languag\\u0000]",
    "observe info-VerLanguageNameW-kernelbase-0x0-128 r=16 e=0 data=[Language Neutral\\u0000]",
    "observe info-VerLanguageNameA-kernelbase-0x0-128 r=16 e=0 data=[Language Neutral\\u0000]",
    "observe info-VerLanguageNameW-kernelbase-0x409-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernelbase-0x409-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameW-kernelbase-0x409-1 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernelbase-0x409-1 r=0 e=0 data=[\\u0000]",
    "observe info-VerLanguageNameW-kernelbase-0x409-8 r=7 e=0 data=[English\\u0000]",
    "observe info-VerLanguageNameA-kernelbase-0x409-8 r=7 e=0 data=[English\\u0000]",
    "observe info-VerLanguageNameW-kernelbase-0x409-128 r=23 e=0 data=[English (United States)\\u0000]",
    "observe info-VerLanguageNameA-kernelbase-0x409-128 r=23 e=0 data=[English (United States)\\u0000]",
    "observe info-VerLanguageNameW-kernelbase-0x410-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernelbase-0x410-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameW-kernelbase-0x410-1 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernelbase-0x410-1 r=0 e=0 data=[\\u0000]",
    "observe info-VerLanguageNameW-kernelbase-0x410-8 r=7 e=0 data=[Italian\\u0000]",
    "observe info-VerLanguageNameA-kernelbase-0x410-8 r=7 e=0 data=[Italian\\u0000]",
    "observe info-VerLanguageNameW-kernelbase-0x410-128 r=15 e=0 data=[Italian (Italy)\\u0000]",
    "observe info-VerLanguageNameA-kernelbase-0x410-128 r=15 e=0 data=[Italian (Italy)\\u0000]",
    "observe info-VerLanguageNameW-kernelbase-0x804-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernelbase-0x804-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameW-kernelbase-0x804-1 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernelbase-0x804-1 r=0 e=0 data=[\\u0000]",
    "observe info-VerLanguageNameW-kernelbase-0x804-8 r=7 e=0 data=[Chinese\\u0000]",
    "observe info-VerLanguageNameA-kernelbase-0x804-8 r=7 e=0 data=[Chinese\\u0000]",
    "observe info-VerLanguageNameW-kernelbase-0x804-128 r=36 e=0 data=[Chinese (Simplified, Mainland China)\\u0000]",
    "observe info-VerLanguageNameA-kernelbase-0x804-128 r=36 e=0 data=[Chinese (Simplified, Mainland China)\\u0000]",
    "observe info-VerLanguageNameW-kernelbase-0x1234-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernelbase-0x1234-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameW-kernelbase-0x1234-1 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernelbase-0x1234-1 r=0 e=0 data=[\\u0000]",
    "observe info-VerLanguageNameW-kernelbase-0x1234-8 r=7 e=0 data=[Languag\\u0000]",
    "observe info-VerLanguageNameA-kernelbase-0x1234-8 r=7 e=0 data=[Languag\\u0000]",
    "observe info-VerLanguageNameW-kernelbase-0x1234-128 r=16 e=0 data=[Language Neutral\\u0000]",
    "observe info-VerLanguageNameA-kernelbase-0x1234-128 r=16 e=0 data=[Language Neutral\\u0000]",
    "observe info-VerLanguageNameW-kernelbase-0xffff-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernelbase-0xffff-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameW-kernelbase-0xffff-1 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-kernelbase-0xffff-1 r=0 e=0 data=[\\u0000]",
    "observe info-VerLanguageNameW-kernelbase-0xffff-8 r=7 e=0 data=[Languag\\u0000]",
    "observe info-VerLanguageNameA-kernelbase-0xffff-8 r=7 e=0 data=[Languag\\u0000]",
    "observe info-VerLanguageNameW-kernelbase-0xffff-128 r=16 e=0 data=[Language Neutral\\u0000]",
    "observe info-VerLanguageNameA-kernelbase-0xffff-128 r=16 e=0 data=[Language Neutral\\u0000]",
    "observe info-VerLanguageNameW-version-0x0-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-version-0x0-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameW-version-0x0-1 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-version-0x0-1 r=0 e=0 data=[\\u0000]",
    "observe info-VerLanguageNameW-version-0x0-8 r=7 e=0 data=[Languag\\u0000]",
    "observe info-VerLanguageNameA-version-0x0-8 r=7 e=0 data=[Languag\\u0000]",
    "observe info-VerLanguageNameW-version-0x0-128 r=16 e=0 data=[Language Neutral\\u0000]",
    "observe info-VerLanguageNameA-version-0x0-128 r=16 e=0 data=[Language Neutral\\u0000]",
    "observe info-VerLanguageNameW-version-0x409-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-version-0x409-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameW-version-0x409-1 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-version-0x409-1 r=0 e=0 data=[\\u0000]",
    "observe info-VerLanguageNameW-version-0x409-8 r=7 e=0 data=[English\\u0000]",
    "observe info-VerLanguageNameA-version-0x409-8 r=7 e=0 data=[English\\u0000]",
    "observe info-VerLanguageNameW-version-0x409-128 r=23 e=0 data=[English (United States)\\u0000]",
    "observe info-VerLanguageNameA-version-0x409-128 r=23 e=0 data=[English (United States)\\u0000]",
    "observe info-VerLanguageNameW-version-0x410-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-version-0x410-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameW-version-0x410-1 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-version-0x410-1 r=0 e=0 data=[\\u0000]",
    "observe info-VerLanguageNameW-version-0x410-8 r=7 e=0 data=[Italian\\u0000]",
    "observe info-VerLanguageNameA-version-0x410-8 r=7 e=0 data=[Italian\\u0000]",
    "observe info-VerLanguageNameW-version-0x410-128 r=15 e=0 data=[Italian (Italy)\\u0000]",
    "observe info-VerLanguageNameA-version-0x410-128 r=15 e=0 data=[Italian (Italy)\\u0000]",
    "observe info-VerLanguageNameW-version-0x804-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-version-0x804-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameW-version-0x804-1 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-version-0x804-1 r=0 e=0 data=[\\u0000]",
    "observe info-VerLanguageNameW-version-0x804-8 r=7 e=0 data=[Chinese\\u0000]",
    "observe info-VerLanguageNameA-version-0x804-8 r=7 e=0 data=[Chinese\\u0000]",
    "observe info-VerLanguageNameW-version-0x804-128 r=36 e=0 data=[Chinese (Simplified, Mainland China)\\u0000]",
    "observe info-VerLanguageNameA-version-0x804-128 r=36 e=0 data=[Chinese (Simplified, Mainland China)\\u0000]",
    "observe info-VerLanguageNameW-version-0x1234-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-version-0x1234-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameW-version-0x1234-1 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-version-0x1234-1 r=0 e=0 data=[\\u0000]",
    "observe info-VerLanguageNameW-version-0x1234-8 r=7 e=0 data=[Languag\\u0000]",
    "observe info-VerLanguageNameA-version-0x1234-8 r=7 e=0 data=[Languag\\u0000]",
    "observe info-VerLanguageNameW-version-0x1234-128 r=16 e=0 data=[Language Neutral\\u0000]",
    "observe info-VerLanguageNameA-version-0x1234-128 r=16 e=0 data=[Language Neutral\\u0000]",
    "observe info-VerLanguageNameW-version-0xffff-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-version-0xffff-0 r=0 e=0 data=[]",
    "observe info-VerLanguageNameW-version-0xffff-1 r=0 e=0 data=[]",
    "observe info-VerLanguageNameA-version-0xffff-1 r=0 e=0 data=[\\u0000]",
    "observe info-VerLanguageNameW-version-0xffff-8 r=7 e=0 data=[Languag\\u0000]",
    "observe info-VerLanguageNameA-version-0xffff-8 r=7 e=0 data=[Languag\\u0000]",
    "observe info-VerLanguageNameW-version-0xffff-128 r=16 e=0 data=[Language Neutral\\u0000]",
    "observe info-VerLanguageNameA-version-0xffff-128 r=16 e=0 data=[Language Neutral\\u0000]",
    "observe info-GetAcceptLanguagesW-shlwapi-0 hr=0x8007010a e=266 cch=0 data=[]",
    "observe info-GetAcceptLanguagesA-shlwapi-0 hr=0x8007010a e=266 cch=0 data=[]",
    "observe info-GetAcceptLanguagesW-shlwapi-1 hr=0x8007010a e=266 cch=0 data=[\\u0000]",
    "observe info-GetAcceptLanguagesA-shlwapi-1 hr=0x8007010a e=266 cch=0 data=[]",
    "observe info-GetAcceptLanguagesW-shlwapi-5 hr=0x8007010a e=266 cch=0 data=[en-U\\u0000]",
    "observe info-GetAcceptLanguagesA-shlwapi-5 hr=0x8007010a e=266 cch=0 data=[]",
    "observe info-GetAcceptLanguagesW-shlwapi-6 hr=0x0 e=0 cch=5 data=[en-US\\u0000]",
    "observe info-GetAcceptLanguagesA-shlwapi-6 hr=0x0 e=0 cch=5 data=[en-US\\u0000]",
    "observe info-GetAcceptLanguagesW-shlwapi-64 hr=0x0 e=0 cch=5 data=[en-US\\u0000]",
    "observe info-GetAcceptLanguagesA-shlwapi-64 hr=0x0 e=0 cch=5 data=[en-US\\u0000\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u0000]",
    "observe info-GetAcceptLanguagesW-shlwapi-nullbuf hr=0x80070002 e=0 cch=85 data=[]",
    "observe info-GetAcceptLanguagesA-shlwapi-nullbuf hr=0x80070002 e=0 cch=85 data=[]",
    "observe info-GetAcceptLanguagesW-shlwapi-nullcch hr=0x80070057 e=0 cch=64 data=[]",
    "observe info-GetAcceptLanguagesA-shlwapi-nullcch hr=0x80070057 e=0 cch=64 data=[]",
    "observe info-GetAcceptLanguagesW-kernelbase-0 hr=0x8007010a e=266 cch=0 data=[]",
    "observe info-GetAcceptLanguagesA-kernelbase-0 hr=0x8007010a e=266 cch=0 data=[]",
    "observe info-GetAcceptLanguagesW-kernelbase-1 hr=0x8007010a e=266 cch=0 data=[\\u0000]",
    "observe info-GetAcceptLanguagesA-kernelbase-1 hr=0x8007010a e=266 cch=0 data=[]",
    "observe info-GetAcceptLanguagesW-kernelbase-5 hr=0x8007010a e=266 cch=0 data=[en-U\\u0000]",
    "observe info-GetAcceptLanguagesA-kernelbase-5 hr=0x8007010a e=266 cch=0 data=[]",
    "observe info-GetAcceptLanguagesW-kernelbase-6 hr=0x0 e=0 cch=5 data=[en-US\\u0000]",
    "observe info-GetAcceptLanguagesA-kernelbase-6 hr=0x0 e=0 cch=5 data=[en-US\\u0000]",
    "observe info-GetAcceptLanguagesW-kernelbase-64 hr=0x0 e=0 cch=5 data=[en-US\\u0000]",
    "observe info-GetAcceptLanguagesA-kernelbase-64 hr=0x0 e=0 cch=5 data=[en-US\\u0000\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u00aa\\u0000]",
    "observe info-GetAcceptLanguagesW-kernelbase-nullbuf hr=0x80070002 e=0 cch=85 data=[]",
    "observe info-GetAcceptLanguagesA-kernelbase-nullbuf hr=0x80070002 e=0 cch=85 data=[]",
    "observe info-GetAcceptLanguagesW-kernelbase-nullcch hr=0x80070057 e=0 cch=64 data=[]",
    "observe info-GetAcceptLanguagesA-kernelbase-nullcch hr=0x80070057 e=0 cch=64 data=[]",
    "observe info-NotifyUILanguageChange-same r=0 e=87 status=0xc000000d",
    "observe info-NotifyUILanguageChange-null r=0 e=87 status=0xc000000d",
    "observe info-NotifyUILanguageChange-nullstatus r=0 e=87 status=0xcccccccc",
    "observe begin-teb ",
    "observe teb-initial nonzero=0x17c8",
    "observe teb-set-one r=1 changed=0x17d0:0x3f",
    "observe teb-set-one-0x17d0 before=zero after=ptr heap=default busy=1 off=0 size=94",
    "observe teb-set-two r=1 changed=0x17d0:0x3",
    "observe teb-set-two-0x17d0 before=ptr after=ptr heap=default busy=1 off=0 size=94",
    "observe teb-query-thread-merged r=1 changed=0x17d8:0x3f,0x17e0:0x3f,0x17e8:0x1",
    "observe teb-query-thread-merged-0x17d8 before=zero after=ptr heap=default busy=1 off=0 size=16",
    "observe teb-query-thread-merged-0x17e0 before=zero after=ptr heap=default busy=1 off=0 size=214",
    "observe teb-query-thread-merged-0x17e8 before=zero after=small:0x1",
    "observe teb-query-user r=1 changed=-",
    "observe teb-tui-0x410 r=1040 changed=0x17d0:0x3",
    "observe teb-tui-0x410-0x17d0 before=ptr after=ptr heap=default busy=1 off=0 size=94",
    "observe teb-clear r=1 changed=0x17d0:0x3f",
    "observe teb-clear-0x17d0 before=ptr after=zero",
    "observe teb-tui-0 r=1033 changed=-",
    "observe teb-set-again r=1 changed=0x17d0:0x3f",
    "observe teb-set-again-0x17d0 before=zero after=ptr heap=default busy=1 off=0 size=94",
    "observe teb-clear-again r=1 changed=0x17d0:0x3f",
    "observe teb-clear-again-0x17d0 before=ptr after=zero",
    "observe teb-cleanup-start r=0 changed=-",
    "observe teb-cleanup-set r=1 changed=0x17d0:0x3f",
    "observe teb-cleanup-set-0x17d0 before=zero after=ptr heap=default busy=1 off=0 size=94",
    "observe teb-cleanup r=0 changed=0x17d0:0x3f",
    "observe teb-cleanup-0x17d0 before=ptr after=zero",
    "observe teb-cleanup-thread r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe begin-set ",
    "observe set-initial-thread r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-initial-merged r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-initial-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-initial-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-initial-tui 0x409",
    "observe set-initial-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-one r=1 e=0 num=1",
    "observe set-one-thread r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-one-merged r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-one-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-one-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-one-tui 0x409",
    "observe set-one-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-two r=1 e=0 num=2",
    "observe set-two-thread r=1 e=0 n=3 cch=16 data=[en-US\\u0000en\\u0000en-GB\\u0000\\u0000]",
    "observe set-two-merged r=1 e=0 n=3 cch=16 data=[en-US\\u0000en\\u0000en-GB\\u0000\\u0000]",
    "observe set-two-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-two-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-two-tui 0x409",
    "observe set-two-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-six r=1 e=0 num=5",
    "observe set-six-thread r=1 e=0 n=6 cch=34 data=[en-US\\u0000en\\u0000en-GB\\u0000de-DE\\u0000fr-FR\\u0000it-IT\\u0000\\u0000]",
    "observe set-six-merged r=1 e=0 n=9 cch=43 data=[en-US\\u0000en\\u0000en-GB\\u0000de-DE\\u0000de\\u0000fr-FR\\u0000fr\\u0000it-IT\\u0000it\\u0000\\u0000]",
    "observe set-six-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-six-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-six-tui 0x409",
    "observe set-six-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-id r=1 e=0 num=2",
    "observe set-id-thread r=1 e=0 n=3 cch=16 data=[en-US\\u0000en\\u0000it-IT\\u0000\\u0000]",
    "observe set-id-merged r=1 e=0 n=4 cch=19 data=[en-US\\u0000en\\u0000it-IT\\u0000it\\u0000\\u0000]",
    "observe set-id-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-id-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-id-tui 0x409",
    "observe set-id-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-notinstalled r=1 e=0 num=1",
    "observe set-notinstalled-thread r=1 e=0 n=3 cch=16 data=[it-IT\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-notinstalled-merged r=1 e=0 n=4 cch=19 data=[it-IT\\u0000it\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-notinstalled-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-notinstalled-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-notinstalled-tui 0x410",
    "observe set-notinstalled-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-invalid r=0 e=31 num=3435973836",
    "observe set-invalid-thread r=1 e=0 n=3 cch=16 data=[it-IT\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-invalid-merged r=1 e=0 n=4 cch=19 data=[it-IT\\u0000it\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-invalid-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-invalid-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-invalid-tui 0x410",
    "observe set-invalid-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-duplicate r=1 e=0 num=1",
    "observe set-duplicate-thread r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-duplicate-merged r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-duplicate-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-duplicate-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-duplicate-tui 0x409",
    "observe set-duplicate-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-empty r=1 e=0 num=3435973836",
    "observe set-empty-thread r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-empty-merged r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-empty-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-empty-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-empty-tui 0x409",
    "observe set-empty-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-pre-null r=1 e=0 num=1",
    "observe set-pre-null-thread r=1 e=0 n=3 cch=16 data=[de-DE\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-pre-null-merged r=1 e=0 n=4 cch=19 data=[de-DE\\u0000de\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-pre-null-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-pre-null-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-pre-null-tui 0x407",
    "observe set-pre-null-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-null r=1 e=0 num=3435973836",
    "observe set-null-thread r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-null-merged r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-null-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-null-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-null-tui 0x409",
    "observe set-null-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-pre-reset r=1 e=0 num=1",
    "observe set-pre-reset-thread r=1 e=0 n=3 cch=16 data=[de-DE\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-pre-reset-merged r=1 e=0 n=4 cch=19 data=[de-DE\\u0000de\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-pre-reset-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-pre-reset-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-pre-reset-tui 0x407",
    "observe set-pre-reset-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-reset-filters r=1 e=0 num=3435973836",
    "observe set-reset-filters-thread r=1 e=0 n=3 cch=16 data=[de-DE\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-reset-filters-merged r=1 e=0 n=4 cch=19 data=[de-DE\\u0000de\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-reset-filters-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-reset-filters-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-reset-filters-tui 0x407",
    "observe set-reset-filters-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-flags0 r=1 e=0 num=1",
    "observe set-flags0-thread r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-flags0-merged r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-flags0-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-flags0-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-flags0-tui 0x409",
    "observe set-flags0-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-both-forms r=0 e=87 num=3435973836",
    "observe set-both-forms-thread r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-both-forms-merged r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-both-forms-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-both-forms-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-both-forms-tui 0x409",
    "observe set-both-forms-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-console-filter r=0 e=87 num=3435973836",
    "observe set-console-filter-thread r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-console-filter-merged r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-console-filter-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-console-filter-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-console-filter-tui 0x409",
    "observe set-console-filter-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-complex-filter r=0 e=87 num=3435973836",
    "observe set-complex-filter-thread r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-complex-filter-merged r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-complex-filter-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-complex-filter-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-complex-filter-tui 0x409",
    "observe set-complex-filter-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-undefined-bit r=0 e=87 num=3435973836",
    "observe set-undefined-bit-thread r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-undefined-bit-merged r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-undefined-bit-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-undefined-bit-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-undefined-bit-tui 0x409",
    "observe set-undefined-bit-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-nullnum r=1 e=0 num=3435973836",
    "observe set-nullnum-thread r=1 e=0 n=3 cch=16 data=[de-DE\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-nullnum-merged r=1 e=0 n=4 cch=19 data=[de-DE\\u0000de\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-nullnum-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-nullnum-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-nullnum-tui 0x407",
    "observe set-nullnum-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-clear r=1 e=0 num=3435973836",
    "observe set-clear-thread r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-clear-merged r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-clear-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-clear-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-clear-tui 0x409",
    "observe set-clear-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-pre2 r=1 e=0 num=1",
    "observe set-pre2-thread r=1 e=0 n=3 cch=16 data=[de-DE\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-pre2-merged r=1 e=0 n=4 cch=19 data=[de-DE\\u0000de\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-pre2-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-pre2-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-pre2-tui 0x407",
    "observe set-pre2-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-set2 r=1 e=0 num=2 snap=set",
    "observe set-set2-thread r=1 e=0 n=4 cch=22 data=[it-IT\\u0000fr-FR\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-set2-merged r=1 e=0 n=6 cch=28 data=[it-IT\\u0000it\\u0000fr-FR\\u0000fr\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-set2-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-set2-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-set2-tui 0x410",
    "observe set-set2-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-restore returned e=0",
    "observe set-restore-thread r=1 e=0 n=3 cch=16 data=[de-DE\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-restore-merged r=1 e=0 n=4 cch=19 data=[de-DE\\u0000de\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-restore-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-restore-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-restore-tui 0x407",
    "observe set-restore-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-set2-nosnap r=1 e=0 num=1",
    "observe set-set2-nosnap-thread r=1 e=0 n=3 cch=16 data=[en-GB\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-set2-nosnap-merged r=1 e=0 n=3 cch=16 data=[en-GB\\u0000en\\u0000en-US\\u0000\\u0000]",
    "observe set-set2-nosnap-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-set2-nosnap-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-set2-nosnap-tui 0x809",
    "observe set-set2-nosnap-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-set2-null r=1 e=0 num=3435973836 snap=set",
    "observe set-set2-null-thread r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-set2-null-merged r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-set2-null-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-set2-null-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-set2-null-tui 0x409",
    "observe set-set2-null-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-restore-null returned e=0",
    "observe set-restore-null-thread r=1 e=0 n=3 cch=16 data=[en-GB\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-restore-null-merged r=1 e=0 n=3 cch=16 data=[en-GB\\u0000en\\u0000en-US\\u0000\\u0000]",
    "observe set-restore-null-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-restore-null-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-restore-null-tui 0x809",
    "observe set-restore-null-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-clear2 r=1 e=0 num=3435973836",
    "observe set-clear2-thread r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-clear2-merged r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-clear2-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-clear2-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-clear2-tui 0x409",
    "observe set-clear2-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-tui-0 ret=0x409 e=0",
    "observe set-tui-0-thread r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-tui-0-merged r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-tui-0-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-tui-0-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-tui-0-tui 0x409",
    "observe set-tui-0-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-tui-0x409 ret=0x409 e=0",
    "observe set-tui-0x409-thread r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-tui-0x409-merged r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-tui-0x409-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-tui-0x409-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-tui-0x409-tui 0x409",
    "observe set-tui-0x409-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-tui-0x410 ret=0x410 e=0",
    "observe set-tui-0x410-thread r=1 e=0 n=3 cch=16 data=[it-IT\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-tui-0x410-merged r=1 e=0 n=4 cch=19 data=[it-IT\\u0000it\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-tui-0x410-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-tui-0x410-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-tui-0x410-tui 0x410",
    "observe set-tui-0x410-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-tui-0x1234 ret=0x410 e=2",
    "observe set-tui-0x1234-thread r=1 e=0 n=3 cch=16 data=[it-IT\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-tui-0x1234-merged r=1 e=0 n=4 cch=19 data=[it-IT\\u0000it\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-tui-0x1234-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-tui-0x1234-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-tui-0x1234-tui 0x410",
    "observe set-tui-0x1234-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-tui-0-again ret=0x410 e=0",
    "observe set-tui-0-again-thread r=1 e=0 n=3 cch=16 data=[it-IT\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-tui-0-again-merged r=1 e=0 n=4 cch=19 data=[it-IT\\u0000it\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-tui-0-again-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-tui-0-again-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-tui-0-again-tui 0x410",
    "observe set-tui-0-again-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-proc-de r=1 e=0 num=1",
    "observe set-proc-de-thread r=1 e=0 n=4 cch=22 data=[it-IT\\u0000de-DE\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-proc-de-merged r=1 e=0 n=6 cch=28 data=[it-IT\\u0000it\\u0000de-DE\\u0000de\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-proc-de-process r=1 e=0 n=1 cch=7 data=[de-DE\\u0000\\u0000]",
    "observe set-proc-de-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-proc-de-tui 0x410",
    "observe set-proc-de-child r=1 e=0 n=3 data=[de-DE\\u0000en-US\\u0000en\\u0000\\u0000] tui=0x407",
    "observe set-proc-thread-it r=1 e=0 num=1",
    "observe set-proc-thread-it-thread r=1 e=0 n=4 cch=22 data=[it-IT\\u0000de-DE\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-proc-thread-it-merged r=1 e=0 n=6 cch=28 data=[it-IT\\u0000it\\u0000de-DE\\u0000de\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-proc-thread-it-process r=1 e=0 n=1 cch=7 data=[de-DE\\u0000\\u0000]",
    "observe set-proc-thread-it-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-proc-thread-it-tui 0x410",
    "observe set-proc-thread-it-child r=1 e=0 n=3 data=[de-DE\\u0000en-US\\u0000en\\u0000\\u0000] tui=0x407",
    "observe set-proc-thread-clear r=1 e=0 num=3435973836",
    "observe set-proc-thread-clear-thread r=1 e=0 n=3 cch=16 data=[de-DE\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-proc-thread-clear-merged r=1 e=0 n=4 cch=19 data=[de-DE\\u0000de\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-proc-thread-clear-process r=1 e=0 n=1 cch=7 data=[de-DE\\u0000\\u0000]",
    "observe set-proc-thread-clear-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-proc-thread-clear-tui 0x407",
    "observe set-proc-thread-clear-child r=1 e=0 n=3 data=[de-DE\\u0000en-US\\u0000en\\u0000\\u0000] tui=0x407",
    "observe set-proc-again r=1 e=0 num=2",
    "observe set-proc-again-thread r=1 e=0 n=3 cch=16 data=[fr-FR\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-proc-again-merged r=1 e=0 n=4 cch=19 data=[fr-FR\\u0000fr\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-proc-again-process r=1 e=0 n=2 cch=13 data=[fr-FR\\u0000en-US\\u0000\\u0000]",
    "observe set-proc-again-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-proc-again-tui 0x40c",
    "observe set-proc-again-child r=1 e=0 n=3 data=[fr-FR\\u0000en-US\\u0000en\\u0000\\u0000] tui=0x40c",
    "observe set-proc-id r=1 e=0 num=1",
    "observe set-proc-id-thread r=1 e=0 n=3 cch=16 data=[de-DE\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-proc-id-merged r=1 e=0 n=4 cch=19 data=[de-DE\\u0000de\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-proc-id-process r=1 e=0 n=1 cch=7 data=[de-DE\\u0000\\u0000]",
    "observe set-proc-id-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-proc-id-tui 0x407",
    "observe set-proc-id-child r=1 e=0 n=3 data=[de-DE\\u0000en-US\\u0000en\\u0000\\u0000] tui=0x407",
    "observe set-proc-invalid r=0 e=31 num=3435973836",
    "observe set-proc-invalid-thread r=1 e=0 n=3 cch=16 data=[de-DE\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-proc-invalid-merged r=1 e=0 n=4 cch=19 data=[de-DE\\u0000de\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe set-proc-invalid-process r=1 e=0 n=1 cch=7 data=[de-DE\\u0000\\u0000]",
    "observe set-proc-invalid-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-proc-invalid-tui 0x407",
    "observe set-proc-invalid-child r=1 e=0 n=3 data=[de-DE\\u0000en-US\\u0000en\\u0000\\u0000] tui=0x407",
    "observe set-proc-empty r=1 e=0 num=3435973836",
    "observe set-proc-empty-thread r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-proc-empty-merged r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-proc-empty-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-proc-empty-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-proc-empty-tui 0x409",
    "observe set-proc-empty-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe set-proc-null r=1 e=0 num=3435973836",
    "observe set-proc-null-thread r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-proc-null-merged r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe set-proc-null-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe set-proc-null-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe set-proc-null-tui 0x409",
    "observe set-proc-null-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe begin-muireg ",
    "observe muireg-1 st=0x0 size=1232 got=1232",
    "observe muireg-0 st=0x0 got=1232 same-as-1=yes",
    "observe muireg-1-0x0 dw=0x400",
    "observe muireg-1-0x4 dw=0x409",
    "observe muireg-1-0x8 zero len=4",
    "observe muireg-1-0xc dw=0x1",
    "observe muireg-1-0x10 zero len=8",
    "observe muireg-1-0x18 dw=0xa8",
    "observe muireg-1-0x1c zero len=4",
    "observe muireg-1-0x20 dw=0x130",
    "observe muireg-1-0x24 zero len=4",
    "observe muireg-1-0x28 dw=0x1a8",
    "observe muireg-1-0x2c zero len=76",
    "observe muireg-1-0x78 dw=0x3e8",
    "observe muireg-1-0x7c zero len=12",
    "observe muireg-1-0x88 dw=0x1c8",
    "observe muireg-1-0x8c zero len=4",
    "observe muireg-1-0x90 dw=0x306",
    "observe muireg-1-0x94 zero len=20",
    "observe muireg-1-0xa8 dw=0x88",
    "observe muireg-1-0xac opaque len=4",
    "observe muireg-1-0xb0 zero len=16",
    "observe muireg-1-0xc0 dw=0x931",
    "observe muireg-1-0xc4 opaque len=4",
    "observe muireg-1-0xc8 zero len=104",
    "observe muireg-1-0x130 dw=0x78",
    "observe muireg-1-0x134 opaque len=8",
    "observe muireg-1-0x13c zero len=20",
    "observe muireg-1-0x150 opaque len=4",
    "observe muireg-1-0x154 zero len=6",
    "observe muireg-1-0x15a str [en-US]",
    "observe muireg-1-0x166 zero len=66",
    "observe muireg-1-0x1a8 dw=0x1c",
    "observe muireg-1-0x1ac opaque len=4",
    "observe muireg-1-0x1b0 zero len=24",
    "observe muireg-1-0x1c8 str [en-US]",
    "observe muireg-1-0x1d4 str [en-AU]",
    "observe muireg-1-0x1e0 str [en-CA]",
    "observe muireg-1-0x1ec str [en-GB]",
    "observe muireg-1-0x1f8 str [en-HK]",
    "observe muireg-1-0x204 str [en-IE]",
    "observe muireg-1-0x210 str [en-NZ]",
    "observe muireg-1-0x21c str [en-SG]",
    "observe muireg-1-0x228 str [ar-SA]",
    "observe muireg-1-0x234 str [pt-BR]",
    "observe muireg-1-0x240 str [zh-TW]",
    "observe muireg-1-0x24c str [zh-CN]",
    "observe muireg-1-0x258 str [zh-HK]",
    "observe muireg-1-0x264 str [zh-SG]",
    "observe muireg-1-0x270 str [cs-CZ]",
    "observe muireg-1-0x27c str [da-DK]",
    "observe muireg-1-0x288 str [el-GR]",
    "observe muireg-1-0x294 str [es-AR]",
    "observe muireg-1-0x2a0 str [es-CL]",
    "observe muireg-1-0x2ac str [es-CO]",
    "observe muireg-1-0x2b8 str [es-ES]",
    "observe muireg-1-0x2c4 str [es-MX]",
    "observe muireg-1-0x2d0 str [es-US]",
    "observe muireg-1-0x2dc str [fi-FI]",
    "observe muireg-1-0x2e8 str [fr-BE]",
    "observe muireg-1-0x2f4 str [fr-CA]",
    "observe muireg-1-0x300 str [fr-CH]",
    "observe muireg-1-0x30c str [fr-FR]",
    "observe muireg-1-0x318 str [de-AT]",
    "observe muireg-1-0x324 str [de-CH]",
    "observe muireg-1-0x330 str [de-DE]",
    "observe muireg-1-0x33c str [he-IL]",
    "observe muireg-1-0x348 str [hu-HU]",
    "observe muireg-1-0x354 str [it-IT]",
    "observe muireg-1-0x360 str [ja-JP]",
    "observe muireg-1-0x36c str [ko-KR]",
    "observe muireg-1-0x378 str [nl-BE]",
    "observe muireg-1-0x384 str [nl-NL]",
    "observe muireg-1-0x390 str [nb-NO]",
    "observe muireg-1-0x39c str [pl-PL]",
    "observe muireg-1-0x3a8 str [pt-PT]",
    "observe muireg-1-0x3b4 str [ru-RU]",
    "observe muireg-1-0x3c0 str [sv-SE]",
    "observe muireg-1-0x3cc str [tr-TR]",
    "observe muireg-1-0x3d8 str [bg-BG]",
    "observe muireg-1-0x3e4 str [hr-HR]",
    "observe muireg-1-0x3f0 str [et-EE]",
    "observe muireg-1-0x3fc str [lv-LV]",
    "observe muireg-1-0x408 str [lt-LT]",
    "observe muireg-1-0x414 str [ro-RO]",
    "observe muireg-1-0x420 str [sr-Latn-CS]",
    "observe muireg-1-0x436 str [sr-Latn-RS]",
    "observe muireg-1-0x44c str [sk-SK]",
    "observe muireg-1-0x458 str [sl-SI]",
    "observe muireg-1-0x464 str [th-TH]",
    "observe muireg-1-0x470 str [uk-UA]",
    "observe muireg-1-0x47c str [fy-NL]",
    "observe muireg-1-0x488 str-masked units=8",
    "observe muireg-1-0x49a str-masked units=9",
    "observe muireg-1-0x4ae str-masked units=13",
    "observe muireg-1-0x4ca zero len=6",
    "observe begin-rtlset ",
    "observe rtlset-initial-thread r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe rtlset-initial-merged r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe rtlset-initial-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe rtlset-initial-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe rtlset-initial-tui 0x409",
    "observe rtlset-initial-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe rtlset-guess-setthread-it-de ret=0x0 al=0x0 e=0 num=2",
    "observe rtlset-guess-setthread-it-de-thread r=1 e=0 n=4 cch=22 data=[it-IT\\u0000de-DE\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe rtlset-guess-setthread-it-de-merged r=1 e=0 n=6 cch=28 data=[it-IT\\u0000it\\u0000de-DE\\u0000de\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe rtlset-guess-setthread-it-de-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe rtlset-guess-setthread-it-de-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe rtlset-guess-setthread-it-de-tui 0x410",
    "observe rtlset-guess-setthread-it-de-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe rtlset-guess-setthread-null ret=0x0 al=0x0 e=0 num=3435973836",
    "observe rtlset-guess-setthread-null-thread r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe rtlset-guess-setthread-null-merged r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe rtlset-guess-setthread-null-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe rtlset-guess-setthread-null-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe rtlset-guess-setthread-null-tui 0x409",
    "observe rtlset-guess-setthread-null-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe rtlset-pre2 r=1 e=0 num=1",
    "observe rtlset-guess-setthread2-fr ret=0x0 al=0x0 e=0 num=1 snap=set",
    "observe rtlset-guess-setthread2-fr-thread r=1 e=0 n=3 cch=16 data=[fr-FR\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe rtlset-guess-setthread2-fr-merged r=1 e=0 n=4 cch=19 data=[fr-FR\\u0000fr\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe rtlset-guess-setthread2-fr-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe rtlset-guess-setthread2-fr-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe rtlset-guess-setthread2-fr-tui 0x40c",
    "observe rtlset-guess-setthread2-fr-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe rtlset-guess-restore ret=0x1 al=0x1 e=0",
    "observe rtlset-guess-restore-thread r=1 e=0 n=3 cch=16 data=[de-DE\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe rtlset-guess-restore-merged r=1 e=0 n=4 cch=19 data=[de-DE\\u0000de\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe rtlset-guess-restore-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe rtlset-guess-restore-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe rtlset-guess-restore-tui 0x407",
    "observe rtlset-guess-restore-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe rtlset-clear2 r=1 e=0 num=3435973836",
    "observe rtlset-guess-setprocess-de ret=0x0 al=0x0 e=0 num=1",
    "observe rtlset-guess-setprocess-de-thread r=1 e=0 n=3 cch=16 data=[de-DE\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe rtlset-guess-setprocess-de-merged r=1 e=0 n=4 cch=19 data=[de-DE\\u0000de\\u0000en-US\\u0000en\\u0000\\u0000]",
    "observe rtlset-guess-setprocess-de-process r=1 e=0 n=1 cch=7 data=[de-DE\\u0000\\u0000]",
    "observe rtlset-guess-setprocess-de-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe rtlset-guess-setprocess-de-tui 0x407",
    "observe rtlset-guess-setprocess-de-child r=1 e=0 n=3 data=[de-DE\\u0000en-US\\u0000en\\u0000\\u0000] tui=0x407",
    "observe rtlset-guess-setprocess-null ret=0x0 al=0x0 e=0 num=3435973836",
    "observe rtlset-guess-setprocess-null-thread r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe rtlset-guess-setprocess-null-merged r=1 e=0 n=2 cch=10 data=[en-US\\u0000en\\u0000\\u0000]",
    "observe rtlset-guess-setprocess-null-process r=1 e=0 n=3435973836 cch=2 data=[\\u0000\\u0000]",
    "observe rtlset-guess-setprocess-null-user r=1 e=0 n=1 cch=7 data=[en-US\\u0000\\u0000]",
    "observe rtlset-guess-setprocess-null-tui 0x409",
    "observe rtlset-guess-setprocess-null-child r=1 e=0 n=2 data=[en-US\\u0000en\\u0000\\u0000] tui=0x409",
    "observe rtlset-proc-reset r=1 e=0 num=3435973836",
    "observe rtlset-guess-byindex-a-default-0 ret=0xc000000d al=0xd langid=sentinel",
    "observe rtlset-guess-byindex-a-default-1 ret=0xc000000d al=0xd langid=sentinel",
    "observe rtlset-guess-byindex-a-default-2 ret=0xc000000d al=0xd langid=sentinel",
    "observe rtlset-guess-byindex-a-default-3 ret=0xc000000d al=0xd langid=sentinel",
    "observe rtlset-guess-byindex-b-default-0 ret=0xc0000225 al=0x25 langid=0xcccccccc00000000",
    "observe rtlset-guess-byindex-b-default-1 ret=0xc0000225 al=0x25 langid=0xcccccccc00000000",
    "observe rtlset-guess-byindex-b-default-2 ret=0xc0000225 al=0x25 langid=0xcccccccc00000000",
    "observe rtlset-guess-byindex-b-default-3 ret=0xc0000225 al=0x25 langid=0xcccccccc00000000",
    "observe rtlset-guess-byindex-c-default-0 ret=0xc0000225 al=0x25 langid=0xcccccccc00000000 count=0xcccccccc00000000",
    "observe rtlset-guess-byindex-c-default-1 ret=0xc0000225 al=0x25 langid=0xcccccccc00000000 count=0xcccccccc00000000",
    "observe rtlset-guess-byindex-c-default-2 ret=0xc0000225 al=0x25 langid=0xcccccccc00000000 count=0xcccccccc00000000",
    "observe rtlset-guess-byindex-c-default-3 ret=0xc0000225 al=0x25 langid=0xcccccccc00000000 count=0xcccccccc00000000",
    "observe rtlset-pre-byindex r=1 e=0 num=2",
    "observe rtlset-guess-byindex-a-it-de-0 ret=0xc000000d al=0xd langid=sentinel",
    "observe rtlset-guess-byindex-a-it-de-1 ret=0xc000000d al=0xd langid=sentinel",
    "observe rtlset-guess-byindex-a-it-de-2 ret=0xc000000d al=0xd langid=sentinel",
    "observe rtlset-guess-byindex-a-it-de-3 ret=0xc000000d al=0xd langid=sentinel",
    "observe rtlset-guess-byindex-b-it-de-0 ret=0x0 al=0x0 langid=0xcccccccc00000410",
    "observe rtlset-guess-byindex-b-it-de-1 ret=0x0 al=0x0 langid=0xcccccccc00000407",
    "observe rtlset-guess-byindex-b-it-de-2 ret=0xc0000225 al=0x25 langid=0xcccccccc00000000",
    "observe rtlset-guess-byindex-b-it-de-3 ret=0xc0000225 al=0x25 langid=0xcccccccc00000000",
    "observe rtlset-guess-byindex-c-it-de-0 ret=0x0 al=0x0 langid=0xcccccccc00000410 count=0xcccccccc00000002",
    "observe rtlset-guess-byindex-c-it-de-1 ret=0x0 al=0x0 langid=0xcccccccc00000407 count=0xcccccccc00000002",
    "observe rtlset-guess-byindex-c-it-de-2 ret=0xc0000225 al=0x25 langid=0xcccccccc00000000 count=0xcccccccc00000002",
    "observe rtlset-guess-byindex-c-it-de-3 ret=0xc0000225 al=0x25 langid=0xcccccccc00000000 count=0xcccccccc00000002",
    "observe rtlset-clear-byindex r=1 e=0 num=3435973836",
    "observe begin-comctl ",
    "observe comctl-load ok e=0",
    "observe comctl-ordinals 38=GetMUILanguage 84=InitMUILanguage",
    "observe comctl-initial lang=0x0 tui=0x409",
    "observe comctl-init-0x410 returned e=0",
    "observe comctl-after-0x410 lang=0x410 tui=0x409",
    "observe comctl-init-0 returned e=0",
    "observe comctl-after-0 lang=0x0 tui=0x409",
    "observe begin-private ",
    "observe private-guess-RtlpGetSystemDefaultUILanguage-ptr-ptr ret=0x0 al=0x0 lang=sentinel lcid=sentinel",
    "observe private-guess-RtlpGetSystemDefaultUILanguage-ptr-null ret=0x0 al=0x0 lang=0xcccccccccccc0409",
    "observe private-guess-LdrRscIsTypeExist-mod-type-11 ret=0xc000000d al=0xd",
    "observe private-guess-LdrRscIsTypeExist-mod-type-16 ret=0xc000000d al=0xd",
    "observe private-guess-LdrRscIsTypeExist-mod-type-6 ret=0xc000000d al=0xd",
    "observe private-guess-LdrRscIsTypeExist-mod-type-MUI ret=0xc000000d al=0xd",
    "observe private-guess-LdrRscIsTypeExist-mod-type-MOFDATA ret=0xc000000d al=0xd",
    "observe private-guess-LdrRscIsTypeExist-mod-type-M9ABSENT ret=0xc000000d al=0xd",
    "observe private-guess-LdrRscIsTypeExist-mod-type-out-11 ret=0xc000000d al=0xd out=sentinel",
    "observe private-guess-LdrRscIsTypeExist-mod-type-out-16 ret=0xc000000d al=0xd out=sentinel",
    "observe private-guess-LdrRscIsTypeExist-mod-type-out-6 ret=0xc000000d al=0xd out=sentinel",
    "observe private-guess-LdrRscIsTypeExist-mod-type-out-MUI ret=0xc000000d al=0xd out=sentinel",
    "observe private-guess-LdrRscIsTypeExist-mod-type-out-MOFDATA ret=0xc000000d al=0xd out=sentinel",
    "observe private-guess-LdrRscIsTypeExist-mod-type-out-M9ABSENT ret=0xc000000d al=0xd out=sentinel",
    "observe private-guess-LdrRscIsTypeExist-mod-type-0-out-11 ret=0xc0000005 al=0x5 out=sentinel",
    "observe private-guess-LdrRscIsTypeExist-mod-type-0-out-16 ret=0xc0000005 al=0x5 out=sentinel",
    "observe private-guess-LdrRscIsTypeExist-mod-type-0-out-6 ret=0xc0000005 al=0x5 out=sentinel",
    "observe private-guess-LdrRscIsTypeExist-mod-type-0-out-MUI ret=0xc0000005 al=0x5 out=sentinel",
    "observe private-guess-LdrRscIsTypeExist-mod-type-0-out-MOFDATA ret=0xc0000005 al=0x5 out=sentinel",
    "observe private-guess-LdrRscIsTypeExist-mod-type-0-out-M9ABSENT ret=0xc0000005 al=0x5 out=sentinel",
    "observe private-guess-LdrRscIsTypeExist-cfg-type-11 ret=0xc000000d al=0xd",
    "observe private-guess-LdrRscIsTypeExist-cfg-type-16 ret=0xc000000d al=0xd",
    "observe private-guess-LdrRscIsTypeExist-cfg-type-6 ret=0xc000000d al=0xd",
    "observe private-guess-LdrRscIsTypeExist-cfg-type-MUI ret=0xc000000d al=0xd",
    "observe private-guess-LdrRscIsTypeExist-cfg-type-MOFDATA ret=0xc000000d al=0xd",
    "observe private-guess-LdrRscIsTypeExist-cfg-type-M9ABSENT ret=0xc000000d al=0xd",
    "observe private-guess-LdrRscIsTypeExist-cfg-type-out-11 ret=0xc000000d al=0xd out=sentinel",
    "observe private-guess-LdrRscIsTypeExist-cfg-type-out-16 ret=0xc000000d al=0xd out=sentinel",
    "observe private-guess-LdrRscIsTypeExist-cfg-type-out-6 ret=0xc000000d al=0xd out=sentinel",
    "observe private-guess-LdrRscIsTypeExist-cfg-type-out-MUI ret=0xc000000d al=0xd out=sentinel",
    "observe private-guess-LdrRscIsTypeExist-cfg-type-out-MOFDATA ret=0xc000000d al=0xd out=sentinel",
    "observe private-guess-LdrRscIsTypeExist-cfg-type-out-M9ABSENT ret=0xc000000d al=0xd out=sentinel",
    "observe private-LdrRscIsTypeExist-observable changed=no",
    "observe private-guess-LdrSetMUICacheType-1 ret=0x0 al=0x0 e=0 changed=no",
    "observe private-guess-LdrSetMUICacheType-0 ret=0xc0000001 al=0x1 e=0 changed=no",
    "observe done",
};
// END r2
#define NR2 (sizeof R2 / sizeof R2[0])

// ------------------------------------------------------------ the walk

/// HeapWalk over the default heap's blocks the TEB's language range points
/// at (see the header). The next candidate's index is kept in
/// iRegionIndex, which a walk starting from a zeroed entry begins at 0.
static BOOL WINAPI case_heap_walk(HANDLE heap, LPPROCESS_HEAP_ENTRY e) {
    const unsigned char *t = (const unsigned char *)NtCurrentTeb();
    unsigned i = e->lpData ? e->iRegionIndex : 0;
    if (heap == GetProcessHeap())
        for (; 0x17C0 + 8 * i + 8 <= 0x1838; i++) {
            ULONG_PTR v = *(const volatile ULONG_PTR *)(t + 0x17C0 + 8 * i);
            if (v < 0x10000 || !HeapValidate(heap, 0, (void *)v))
                continue;
            e->lpData = (void *)v;
            e->cbData = (DWORD)HeapSize(heap, 0, (void *)v);
            e->cbOverhead = 0;
            e->iRegionIndex = (BYTE)(i + 1);
            e->wFlags = PROCESS_HEAP_ENTRY_BUSY;
            return TRUE;
        }
    SetLastError(ERROR_NO_MORE_ITEMS);
    return FALSE;
}

// ------------------------------------------------------------ the rules

/// Lines dropped on both sides (by prefix of the text after "observe "),
/// with the header's reasons.
static const char *const SKIPS[] = {
    "missing ",
    // Later slices' names (D667 item 8).
    "exports-advapi32-RegLoadMUIString",
    "exports-api-ms-win-core-libraryloader-",
    "exports-api-ms-win-core-localization-l1-2-0-GetFileMUI",
    "exports-api-ms-win-core-registry-",
    "exports-api-ms-win-core-string-l2-",
    "exports-api-ms-win-downlevel-advapi32-",
    "exports-api-ms-win-downlevel-shlwapi-l1-1-0-SHLoadIndirectString",
    "exports-api-ms-win-downlevel-user32-",
    "exports-kernel32-BeginUpdateResource",
    "exports-kernel32-EndUpdateResource",
    "exports-kernel32-UpdateResource",
    "exports-kernel32-GetFileMUI",
    "exports-kernel32-LoadStringBase",
    "exports-kernelbase-GetFileMUI",
    "exports-kernelbase-LoadString",
    "exports-kernelbase-SHLoadIndirectString",
    "exports-ntdll-LdrFlushAlternate",
    "exports-ntdll-LdrLoadAlternate",
    "exports-ntdll-LdrUnloadAlternate",
    "exports-ntdll-LdrResF",
    "exports-ntdll-LdrResG",
    "exports-ntdll-LdrResR",
    "exports-ntdll-LdrResS",
    "exports-ntdll-LdrpRes",
    "exports-ntdll-RtlGetFileMUIPath",
    "exports-shlwapi-SHLoadIndirectString",
    // wontfix per D668 item 6: not exported.
    "exports-ntdll-LdrRscIsTypeExist ",
    "exports-ntdll-LdrSetMUICacheType ",
    "exports-ntdll-NtGetMUIRegistryInfo ",
    "exports-ntdll-ZwGetMUIRegistryInfo ",
    "exports-ntdll-Rtlp",
    "nt-Rtlp",
    "nt-NtGetMUIRegistryInfo-",
    "nt-zw-ZwGetMUIRegistryInfo ",
    "muireg-",
    "private-",
    // Registry data D667 item 2 does not seed.
    "registry-hkcu-international-userprofile [Show",
    "registry-hklm-mui-subkeys ",
    "registry-hklm-mui-settings",
    "registry-hku-default-desktop",
    // Other languages' display names (D667 item 3).
    "info-VerLanguageNameW-kernel32-0x410-",
    "info-VerLanguageNameA-kernel32-0x410-",
    "info-VerLanguageNameW-kernel32-0x804-",
    "info-VerLanguageNameA-kernel32-0x804-",
    "info-VerLanguageNameW-kernelbase-0x410-",
    "info-VerLanguageNameA-kernelbase-0x410-",
    "info-VerLanguageNameW-kernelbase-0x804-",
    "info-VerLanguageNameA-kernelbase-0x804-",
    "info-VerLanguageNameW-version-0x410-",
    "info-VerLanguageNameA-version-0x410-",
    "info-VerLanguageNameW-version-0x804-",
    "info-VerLanguageNameA-version-0x804-",
    // minwine's locales are en-US alone (D107).
    "info-EnumLanguageGroupLocalesW-0x1-0x0 ",
    "info-EnumLanguageGroupLocalesA-0x1-0x0 ",
    "info-EnumLanguageGroupLocalesW-0x7-0x0 ",
    "info-EnumLanguageGroupLocalesA-0x7-0x0 ",
    "info-EnumLanguageGroupLocalesW-0x11-0x0 ",
    "info-EnumLanguageGroupLocalesA-0x11-0x0 ",
    // FlsData at thread start (not Task 41's).
    "teb-initial ",
};

/// The families compared: r2's (a later run adds others after them).
static const char *const FAMILIES[] = {
    "exports-",       "registry-",       "query-",       "nt-",           "info-",          "teb-",
    "set-",           "muireg-",         "rtlset-",      "comctl-",       "private-",       "begin-exports ",
    "begin-registry ", "begin-query ",   "begin-nt ",    "begin-info ",   "begin-teb ",     "begin-set ",
    "begin-muireg ",  "begin-rtlset ",   "begin-comctl ", "begin-private ", "done",          "family-",
    "missing "};

static int starts(const char *s, const char *p) {
    while (*p && *s == *p)
        s++, p++;
    return !*p;
}

static int contains(const char *s, const char *p) {
    for (; *s; s++)
        if (starts(s, p))
            return 1;
    return 0;
}

static unsigned slen2(const char *s) {
    unsigned n = 0;
    while (s[n])
        n++;
    return n;
}

#define LINE_MAX_ 4096
static char norm_buf_[2][LINE_MAX_];

/// Is there, among the lines after lines[i] that belong to the same teb
/// step, "observe <key>-<off> before=ptr after=ptr"? `key` and `off` are
/// given by length.
static int ptr_to_ptr(const char *const *lines, unsigned count, unsigned i, const char *key, unsigned kn,
                      const char *off, unsigned on) {
    for (unsigned j = i + 1; j < count; j++) {
        const char *l = lines[j];
        if (!starts(l, "observe "))
            return 0;
        l += 8;
        unsigned m = 0;
        while (m < kn && l[m] == key[m])
            m++;
        if (m < kn || l[m] != '-' || l[m + 1] != '0')
            return 0;
        const char *o = l + kn + 1;
        unsigned q = 0;
        while (q < on && o[q] == off[q])
            q++;
        if (q == on && o[on] == ' ')
            return starts(o + on, " before=ptr after=ptr");
    }
    return 0;
}

/// lines[i] as the rules leave it, in norm_buf_[slot], or 0 when it is not
/// compared.
static const char *normalize(const char *const *lines, unsigned count, unsigned i, int slot) {
    const char *line = lines[i];
    if (!starts(line, "observe "))
        return line;
    const char *k = line + 8;
    int in = 0;
    for (unsigned f = 0; f < sizeof FAMILIES / sizeof FAMILIES[0]; f++)
        if (starts(k, FAMILIES[f]))
            in = 1;
    if (!in)
        return 0;
    for (unsigned f = 0; f < sizeof SKIPS / sizeof SKIPS[0]; f++)
        if (starts(k, SKIPS[f]))
            return 0;
    // TEB: a pointer replaced by a pointer is left out (D668 item 1).
    if (starts(k, "teb-") && contains(k, " before=ptr after=ptr"))
        return 0;
    char *o = norm_buf_[slot];
    unsigned n = slen2(line);
    if (n >= LINE_MAX_)
        n = LINE_MAX_ - 1;
    unsigned w = 0;
    if (starts(k, "teb-") && contains(k, " changed=")) {
        // "changed=<off>:<mask>,...": offsets only, without those whose
        // own line shows a pointer replaced by a pointer.
        unsigned kn = 0;
        while (k[kn] && k[kn] != ' ')
            kn++;
        unsigned c = 0;
        while (!starts(line + c, " changed="))
            c++;
        c += 9;
        for (unsigned x = 0; x < c && w + 1 < LINE_MAX_; x++)
            o[w++] = line[x];
        unsigned kept = 0;
        unsigned x = c;
        while (x < n && line[x] != ' ' && line[x] != '-') {
            unsigned s0 = x;
            while (x < n && line[x] != ':' && line[x] != ',' && line[x] != ' ')
                x++;
            unsigned on = x - s0;
            while (x < n && line[x] != ',' && line[x] != ' ')
                x++;
            if (!ptr_to_ptr(lines, count, i, k, kn, line + s0, on)) {
                if (kept++)
                    o[w++] = ',';
                for (unsigned y = 0; y < on && w + 2 < LINE_MAX_; y++)
                    o[w++] = line[s0 + y];
            }
            if (x < n && line[x] == ',')
                x++;
        }
        if (!kept)
            o[w++] = '-';
        while (x < n && line[x] != ' ')
            x++;
        while (x < n && w + 1 < LINE_MAX_)
            o[w++] = line[x++];
        o[w] = 0;
        return o;
    }
    int exports = starts(k, "exports-") && !starts(k, "exports-shlwapi-") && !starts(k, "exports-comctl32-") &&
                  !starts(k, "exports-version-");
    for (unsigned x = 0; x < n; x++) {
        // MASK: " ord=<n>" at the end of an exports line.
        if (exports && starts(line + x, " ord=")) {
            unsigned j = x + 5;
            while (line[j] >= '0' && line[j] <= '9')
                j++;
            if (j == n)
                break;
        }
        o[w++] = line[x];
    }
    o[w] = 0;
    return o;
}

// ------------------------------------------------------------ the child

#define GOT_MAX 8192
static char gbuf_[1 << 21];
static unsigned glen_, gover_;
static const char *got_[GOT_MAX];
static unsigned ngot_;
static WCHAR rc_self_[MAX_PATH + 1];
static WCHAR rc_cmd_[MAX_PATH + 16];

/// Is "--probe" a word of the command line?
static int probe_arg(void) {
    const WCHAR *cl = GetCommandLineW();
    const char *w = "--probe";
    for (unsigned i = 0; cl[i]; i++) {
        unsigned j = 0;
        while (w[j] && cl[i + j] == (WCHAR)w[j])
            j++;
        if (!w[j] && (cl[i + j] == ' ' || cl[i + j] == 0) && (i == 0 || cl[i - 1] == ' '))
            return 1;
    }
    return 0;
}

static void rc_zero(void *p, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        ((volatile char *)p)[i] = 0;
}

/// Run this program as "--probe", keep its stdout and stderr (one pipe);
/// its exit code, or -1 when it did not start, -2 when it did not end.
static long long run_probe(void) {
    DWORD n = GetModuleFileNameW(0, rc_self_, MAX_PATH);
    rc_self_[n < MAX_PATH ? n : MAX_PATH] = 0;
    WCHAR *c = rc_cmd_;
    *c++ = '"';
    for (const WCHAR *s = rc_self_; *s;)
        *c++ = *s++;
    *c++ = '"';
    for (const WCHAR *s = L" --probe"; *s;)
        *c++ = *s++;
    *c = 0;
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    HANDLE rd = 0, wr = 0;
    if (!CreatePipe(&rd, &wr, &sa, 0))
        return -1;
    SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0);
    STARTUPINFOW si;
    rc_zero(&si, sizeof si);
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdOutput = wr;
    si.hStdError = wr;
    si.hStdInput = 0;
    PROCESS_INFORMATION pi;
    rc_zero(&pi, sizeof pi);
    BOOL started = CreateProcessW(0, rc_cmd_, 0, 0, TRUE, 0, 0, 0, &si, &pi);
    CloseHandle(wr);
    if (!started) {
        CloseHandle(rd);
        return -1;
    }
    static char cbuf[4096];
    for (;;) {
        DWORD got = 0;
        if (!ReadFile(rd, cbuf, sizeof cbuf, &got, 0) || got == 0)
            break;
        for (DWORD i = 0; i < got; i++) {
            if (glen_ + 1 < sizeof gbuf_)
                gbuf_[glen_++] = cbuf[i];
            else
                gover_ = 1;
        }
    }
    DWORD w = WaitForSingleObject(pi.hProcess, 100000);
    DWORD code = 0;
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    CloseHandle(rd);
    return w == WAIT_OBJECT_0 ? (long long)code : -2;
}

/// The child's output as lines (a trailing '\r' dropped).
static void split_lines(void) {
    gbuf_[glen_] = 0;
    unsigned s = 0;
    for (unsigned i = 0; i <= glen_; i++) {
        if (i < glen_ && gbuf_[i] != '\n')
            continue;
        if (i == glen_ && s == i)
            break;
        unsigned e = i;
        if (e > s && gbuf_[e - 1] == '\r')
            e--;
        gbuf_[e] = 0;
        if (ngot_ < GOT_MAX)
            got_[ngot_++] = gbuf_ + s;
        else
            gover_ = 1;
        s = i + 1;
    }
}

// ------------------------------------------------------------ the run

static unsigned failures_;

static void mismatch(long long line, const char *want, const char *got) {
    failures_++;
    if (failures_ > 20)
        return;
    out("observe mismatch line=");
    if (line < 0)
        out("-");
    else
        dec(line);
    out(" want=");
    out(want ? want : "-");
    out(" got=");
    out(got ? got : "-");
    out("\n");
}

void entry(void) {
    if (probe_arg())
        probe_entry();
    long long code = run_probe();
    split_lines();
    // r2's compared lines and the child's, in order.
    unsigned a = 0, b = 0, k = 0;
    for (;;) {
        const char *w = 0, *g = 0;
        while (a < NR2 && !(w = normalize(R2, NR2, a, 0)))
            a++;
        while (b < ngot_ && !(g = normalize(got_, ngot_, b, 1)))
            b++;
        if (!w && !g)
            break;
        k++;
        if (!w || !g || !same(w, g))
            mismatch(w ? (long long)k : -1, w ? R2[a] : 0, g ? got_[b] : 0);
        if (w)
            a++;
        if (g)
            b++;
    }
    out("compared lines=");
    dec(k);
    out("\n");
    if (gover_) {
        failures_++;
        out("observe mismatch output-too-long\n");
    }
    if (code != 0) {
        failures_++;
        out("observe mismatch child-exit=");
        if (code == -1)
            out("not-started");
        else if (code == -2)
            out("timeout");
        else
            dec(code);
        out("\n");
    }
    if (failures_) {
        out("m9 uilang: fail ");
        dec(failures_);
        out("\n");
        ExitProcess(1);
    }
    out("m9 uilang: pass\n");
    ExitProcess(0);
}
