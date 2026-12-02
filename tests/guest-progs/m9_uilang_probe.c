// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 41 slice 1 (D666 item 7): an observation-only probe of the UI
// language settings on native Windows. No verdict and no golden: every line
// is "observe <family>-<key> <values...>" and the program exits 0. NTSTATUS,
// HRESULT, flags and LANGIDs print in hex, counts and sizes in decimal.
// Strings print in brackets, with units other than printable ASCII (and
// "\", "[", "]") as \uXXXX, so the NULs of a multi-string show as \u0000.
// Out-buffers start filled with 0xAAAA units (0xAA bytes for ANSI) and
// trailing sentinel units are not printed; counts and sizes start as
// 0xCCCCCCCC (3435973836), so a value the call leaves alone shows. No
// pointer, handle, user name or machine-specific value prints.
//
// Every function this probe studies is resolved at run time (m9probe.h), so
// a missing export prints "observe missing <name>" once and its lines are
// left out: the probe also runs under minwine. API-set contract rows are
// resolved as a program would see them: LoadLibraryA of the contract name,
// then GetProcAddress, and the line names the module the address is in.
//
// Families, each in its own thread (regprobe.h's runner, at most 60 s):
// - exports: for each of the 152 Task 41 ledger rows (docs/m9-api-scope.tsv):
//     observe exports-<dll>-<name> <module of the address>|missing <kind>
//   <kind> is "code ord=<n>", "fwd=<forwarder text> ord=<n>", "absent"
//   (not in the export table of the module LoadLibraryA returned) or
//   "nomodule e=<error>"; <dll> is the ledger DLL without ".dll".
// - registry: the values that hold UI languages:
//     observe registry-<label> open=<error>                (key missing)
//     observe registry-<label> [<value>] r=<error>         (value missing)
//     observe registry-<label> [<value>] type=<n> data=<data>
//     observe registry-<label> subkeys [<name>]... end=<error>
//     observe registry-<label>-sub [<subkey>] [<value>] type=<n> data=<data>
//   <data> is [units] for REG_SZ, REG_EXPAND_SZ and REG_MULTI_SZ (every
//   unit of the stored size), hex for REG_DWORD, hex bytes for other types
//   of 16 bytes or fewer, else len=<n>. Labels: hkcu-desktop,
//   hkcu-desktop-muicached, hkcu-international,
//   hkcu-international-userprofile, hklm-mui, hklm-mui-settings,
//   hklm-mui-uilanguages, hklm-nls-language, hku-default-desktop,
//   hku-default-desktop-muicached, hklm-policies-mui.
// - query: GetUserDefaultUILanguage, GetSystemDefaultUILanguage and
//   GetThreadUILanguage (observe query-<fn> <langid>), then
//   Get{Process,Thread,User,System}PreferredUILanguages for each flag set
//   (MUI_LANGUAGE_ID/NAME, MUI_MERGE_*, MUI_THREAD_LANGUAGES,
//   MUI_MACHINE_LANGUAGE_SETTINGS, undefined bits):
//     observe query-<fn>-<flags>-<mode> r=<bool>|exc:<code> e=<error> n=<count> cch=<size> [data=[units]]
//   <mode>: null (NULL buffer, size 0), big (256 units), exact (the size
//   null or big returned), short (that size less one), zero (a buffer and
//   size 0); "observe query-<fn>-<flags>-exact nosize" when no size came.
// - nt: observe nt-<Name> st=<status> [lang=<hex>] [size=<n>] for
//   NtQueryDefaultUILanguage, NtQueryInstallUILanguage,
//   NtIsUILanguageComitted, NtGetMUIRegistryInfo-<flags> (size query only:
//   size 0, NULL data), NtSetDefaultUILanguage of the current value and
//   NtFlushInstallUILanguage of the install language with flag 0;
//   observe nt-zw-<Name> same|other|missing (the Zw export's address
//   against the Nt one's); the Rtl functions through phnt's declarations:
//     observe nt-<Rtl name>-<flags>-<mode> st=<status>|exc:<code> n=<count> len=<size> [data=[units]]
//     observe nt-RtlGetUILanguageInfo-<lang>-<mode> st=|exc: n=<count> attrs=<hex> [data=[units]]
//     observe nt-RtlpGetSystemDefaultUILanguage st=|exc: lcid=<hex>
//     observe nt-<name> no-public-declaration present=<0|1>
// - info: GetUILanguageInfo, EnumUILanguagesA/W, IsValidLanguageGroup,
//   EnumLanguageGroupLocalesA/W, VerLanguageNameA/W (kernel32, kernelbase,
//   version), GetAcceptLanguagesA/W (shlwapi, kernelbase) and
//   NotifyUILanguageChange:
//     observe info-GetUILanguageInfo-<flags>-<lang>-<mode> r= e= cch= attrs=<hex> [data=]
//     observe info-EnumUILanguages<A|W>-<flags> r= e= count=<n> lparam=same|other list=[...]
//     observe info-IsValidLanguageGroup-<group>-<flags> r= e=
//     observe info-EnumLanguageGroupLocales<A|W>-<group>-<flags> r= e= count=<n> fnv=<hash of the LCIDs> first=[g:lcid:name,...]
//     observe info-VerLanguageName<A|W>-<dll>-<lang>-<cap> r= e= data=[...]
//     observe info-GetAcceptLanguages<A|W>-<dll>-<cap|nullbuf|nullcch> hr=<hex> e= cch= data=[...]
//     observe info-NotifyUILanguageChange-<case> r= e= status=<hex>
//     observe info-IsValidUILanguage no-public-declaration present=<0|1>
// - teb: the TEB bytes 0x17C0..0x1837 (to the x64 TEB's end) before and
//   after each step: SetThreadPreferredUILanguages (one, then two
//   languages), the thread and user queries, SetThreadUILanguage(0x410), a
//   reset with NULL, a new list, then RtlCleanUpTEBLangLists (phnt) in a
//   thread of its own:
//     observe teb-initial nonzero=<qword offsets>
//     observe teb-<step> r=<bool> changed=<offset>:<byte mask>,...|-
//     observe teb-<step>-<offset> before=<v> after=<v>
//   <v> is zero, small:<hex> (below 0x10000, not a pointer) or ptr
//   heap=default|other|none [busy=<0|1> off=<offset in block> size=<block size>]
//   (HeapWalk of the process heaps finds the block the pointer is in).
// - set: SetThreadPreferredUILanguages with one, two and six languages, the
//   ID form, a language not installed, an invalid name, a duplicate, an
//   empty list, NULL, MUI_RESET_FILTERS and other flags;
//   SetThreadPreferredUILanguages2 with a snapshot and
//   RestoreThreadPreferredUILanguages; SetThreadUILanguage with 0, 0x409,
//   0x410 and 0x1234; SetProcessPreferredUILanguages:
//     observe set-<step> r=<bool>|ret=<langid> e=<error> [num=<n>] [snap=zero|sentinel|set]
//   then, after each step, the state:
//     observe set-<step>-<thread|merged|process|user> r= e= n= cch= data=[...]
//     observe set-<step>-tui <langid>
//     observe set-<step>-child r= e= n= data=[...] tui=<langid>   (a new thread)
//   The process list is reset with NULL at the end.
//
// Probe r2 (D667 item 7) adds four families after r1's, whose lines are
// unchanged:
// - muireg: NtGetMUIRegistryInfo's data for flags 1 (r1: 1,232 bytes),
//   whose layout is undocumented:
//     observe muireg-1 st=<status> size=<n> got=<n>
//     observe muireg-0 st=<status> got=<n> same-as-1=<yes|no>   (flags 0, compared byte for byte)
//   then the flags-1 data, walked from offset 0 in runs:
//     observe muireg-1-<offset> str [text]        a NUL-terminated run of two or more printable
//                                                 UTF-16 units that is a language tag (en, en-US,
//                                                 zh-Hans-CN) or a path with a backslash and no
//                                                 "S-1-", "{", "@" or "Users"
//     observe muireg-1-<offset> str-masked units=<n>   any other such text: it could be a
//                                                 machine or user name, a SID or a GUID
//     observe muireg-1-<offset> dw=<hex>          an aligned DWORD below 0x10000 (a LANGID, a
//                                                 count, a size, a flag, an offset)
//     observe muireg-1-<offset> zero len=<n>      a run of zero bytes
//     observe muireg-1-<offset> opaque len=<n>    a run of larger values (a time stamp, a GUID,
//                                                 a hash or anything else that could be specific
//                                                 to the machine): its length only
// - rtlset: the ntdll setters with no public declaration, each called with
//   the argument list of its documented kernel32 counterpart (all guesses;
//   the key says "guess"), and the documented getters after each, so a
//   guess is accepted only when its effect shows:
//     RtlSetThreadPreferredUILanguages(ULONG Flags, PCZZWSTR Languages, PULONG NumLanguages)
//         as SetThreadPreferredUILanguages: it-IT;de-DE, then NULL
//     RtlSetThreadPreferredUILanguages2(ULONG Flags, PCZZWSTR Languages, PULONG NumLanguages,
//         PHSAVEDUILANGUAGES Snapshot) as SetThreadPreferredUILanguages2: fr-FR over de-DE
//     RtlRestoreThreadPreferredUILanguages(HSAVEDUILANGUAGES Snapshot) on that snapshot
//     RtlSetProcessPreferredUILanguages(ULONG Flags, PCZZWSTR Languages, PULONG NumLanguages):
//         de-DE, then NULL
//     RtlGetThreadLangIdByIndex, no documented counterpart; three guesses, each for
//         index 0 to 3, under the default list and under it-IT;de-DE:
//         a (ULONG Index, PLANGID LangId), b (ULONG Flags = 0, ULONG Index, PLANGID LangId),
//         c (ULONG Flags = 0, ULONG Index, PLANGID LangId, PULONG Count)
//     observe rtlset-guess-<step> ret=<hex>|ret=ptr|ret=other al=<low byte> e=<error> num=<n> [snap=zero|sentinel|set]
//     observe rtlset-<step>-<thread|merged|process|user|tui|child> ...   (set's state lines)
//     observe rtlset-<pre2|clear2|proc-reset|pre-byindex|clear-byindex> r= e= num=   (kernel32 setters)
//     observe rtlset-guess-byindex-<a|b|c>-<default|it-de>-<index> ret= al= langid=<sentinel|hex> [count=<sentinel|hex>]
// - comctl: comctl32's GetMUILanguage and InitMUILanguage, comctl32 loaded
//   by LoadLibraryW (on Windows, without a manifest, the version-5 one):
//     observe comctl-load <ok|null> e=<error>
//     observe comctl-ordinals 38=<GetMUILanguage|other|noname> 84=<InitMUILanguage|other|noname>
//     observe comctl-<initial|after-0x410|after-0> lang=<GetMUILanguage> tui=<GetThreadUILanguage>
//     observe comctl-init-<0x410|0> returned e=<error>
// - private: the remaining ntdll functions with no public declaration,
//   called with guessed arguments:
//     RtlpGetSystemDefaultUILanguage(LANGID *Lang, PLCID Lcid) (r1 passed
//         the LANGID by value, as phnt declares it, and got
//         STATUS_INVALID_PARAMETER), and with Lcid NULL:
//       observe private-guess-RtlpGetSystemDefaultUILanguage-ptr-<ptr|null> ret= al= lang=<slot> [lcid=<slot>]
//     LdrRscIsTypeExist: the likeliest reading of its name is a check that a
//         resource type is listed in a module's RT_MUI configuration, so the
//         guesses are (PVOID DllHandle, PCWSTR Type) (mod-type), with a third
//         argument PVOID Out (mod-type-out), with a fourth (mod-type-0-out),
//         and the same with the configuration's address (from FindResourceW
//         of kernelbase's "MUI" 1) in place of the handle (cfg-type,
//         cfg-type-out), each for kernelbase.dll and the types 11 and 16
//         (r1: in its MUI and main lists), 6 (in neither), "MUI", "MOFDATA"
//         and "M9ABSENT":
//       observe private-guess-LdrRscIsTypeExist-<variant>-<type> ret= al= [out=<slot>]
//       observe private-LdrRscIsTypeExist-observable changed=<yes|no>
//     LdrSetMUICacheType(ULONG Type), guessed from its name: 1, then 0, last
//         as it may change how the loader caches satellites:
//       observe private-guess-LdrSetMUICacheType-<1|0> ret= al= e= changed=<yes|no>
//     "changed" compares a hash of what such a call could change, taken
//     before and after: FindResourceExW of kernelbase's RT_MESSAGETABLE 1
//     (which lives in its satellite) and "MUI" 1 (size, error, first 64
//     bytes) and the thread's merged list.
//   Every guessed call passes four register and two stack arguments, all
//   set (zero when the guess has fewer), runs under __try with every
//   out-slot starting as 0xCCCCCCCCCCCCCCCC, and prints a returned or
//   written value only when it is not a pointer ("ptr" when it points at
//   committed memory).
// "observe done" ends a complete run.
//
// Private declarations used (phnt, github.com/winsiderss/phnt, master of
// 2026-12-02; none from Wine):
//   ntrtl.h:  NTSTATUS RtlGetThreadPreferredUILanguages(ULONG Flags, PULONG NumberOfLanguages, PZZWSTR Languages, PULONG ReturnLength)
//             NTSTATUS RtlGetProcessPreferredUILanguages(same)
//             NTSTATUS RtlGetSystemPreferredUILanguages(ULONG Flags, PCWSTR LocaleName, PULONG NumberOfLanguages, PZZWSTR Languages, PULONG ReturnLength)
//             NTSTATUS RtlGetUserPreferredUILanguages(same as System)
//             NTSTATUS RtlGetUILanguageInfo(ULONG Flags, PCZZWSTR Languages, PZZWSTR FallbackLanguages, PULONG NumberOfFallbackLanguages, PULONG Attributes)
//             NTSTATUS RtlpGetSystemDefaultUILanguage(LANGID DefaultUILanguageId, PLCID Lcid)
//                 (phnt marks the LANGID _Out_ although it is passed by value; called as declared)
//             VOID RtlCleanUpTEBLangLists(VOID)
//   ntexapi.h: NTSTATUS NtQueryDefaultUILanguage(LANGID *), NtQueryInstallUILanguage(LANGID *),
//             NtSetDefaultUILanguage(LANGID), NtFlushInstallUILanguage(LANGID, ULONG SetComittedFlag),
//             NtIsUILanguageComitted(VOID), NtGetMUIRegistryInfo(ULONG Flags, PULONG DataSize, PVOID Data)
// Each runs under __try ("exc:<code>"), with every out-pointer starting as a
// sentinel. Neither phnt nor the ReactOS NDK declares
// RtlSet{Thread,Process}PreferredUILanguages(2),
// RtlRestoreThreadPreferredUILanguages, RtlGetThreadLangIdByIndex, the other
// Rtlp*UILanguage* functions or kernel32's IsValidUILanguage: r1's families
// do not call them, and a "no-public-declaration" line records their
// presence; r2's rtlset and private families call some of them with the
// guessed argument lists above.

#include "m9probe.h"
#include <winnls.h>

#pragma clang diagnostic ignored "-Wcast-function-type-mismatch"
#pragma clang diagnostic ignored "-Wcast-function-type"

static HMODULE k32_, kb_, nt_;

/// `n` from `m`, or 0 after one "observe missing <n>" line.
static FARPROC get(HMODULE m, const char *n) {
    FARPROC p = m ? GetProcAddress(m, n) : 0;
    if (!p)
        resolve(m, n);
    return p;
}

// ------------------------------------------------------------ output

#define SENT 0xCCCCCCCCu
#define QCAP 1024

static WCHAR qb[QCAP];
static char qa[QCAP];

static void fillw(WCHAR *b, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        b[i] = 0xAAAA;
}

static void filla(char *b, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        b[i] = (char)0xAA;
}

static unsigned trim_w(const WCHAR *b, unsigned cap) {
    while (cap && b[cap - 1] == 0xAAAA)
        cap--;
    return cap;
}

static unsigned trim_a(const char *b, unsigned cap) {
    while (cap && (unsigned char)b[cap - 1] == 0xAA)
        cap--;
    return cap;
}

static void esc_unit(unsigned c) {
    static const char d[] = "0123456789abcdef";
    if (c >= 0x20 && c < 0x7f && c != '\\' && c != '[' && c != ']') {
        char ch = (char)c;
        out_n(&ch, 1);
    } else {
        char t[6] = {'\\', 'u', d[(c >> 12) & 15], d[(c >> 8) & 15], d[(c >> 4) & 15], d[c & 15]};
        out_n(t, 6);
    }
}

/// `n` units in brackets.
static void put_w(const WCHAR *s, unsigned n) {
    out("[");
    for (unsigned i = 0; i < n; i++)
        esc_unit(s[i]);
    out("]");
}

/// `n` bytes in brackets (bytes above 0x7e as \u00XX).
static void put_a(const char *s, unsigned n) {
    out("[");
    for (unsigned i = 0; i < n; i++)
        esc_unit((unsigned char)s[i]);
    out("]");
}

static void put_wz(const WCHAR *s) {
    put_w(s, wlen(s));
}

static void kd(const char *k, long long v) {
    out(" ");
    out(k);
    out("=");
    dec(v);
}

static void kh(const char *k, unsigned long long v) {
    out(" ");
    out(k);
    out("=");
    hex(v);
}

static void res(DWORD exc, const char *k, long long v) {
    if (exc) {
        out(" exc:");
        hex(exc);
    } else
        kd(k, v);
}

static void res_st(DWORD exc, LONG st) {
    if (exc) {
        out(" exc:");
        hex(exc);
    } else
        kh("st", (unsigned)st);
}

/// "observe <a>[-<b>[-<c>[-<d>]]]" (no trailing space).
static void beg(const char *a, const char *b, const char *c, const char *d) {
    out("observe ");
    out(a);
    const char *p[3] = {b, c, d};
    for (int i = 0; i < 3; i++)
        if (p[i]) {
            out("-");
            out(p[i]);
        }
}

static void nl(void) {
    out("\n");
}

// ------------------------------------------------------------ the ledger rows

struct row {
    const char *dll, *name;
};

static const struct row ROWS[] = {
    {"advapi32.dll", "RegLoadMUIStringA"},
    {"advapi32.dll", "RegLoadMUIStringW"},
    {"api-ms-win-core-delayload-l1-1-1.dll", "ResolveDelayLoadedAPI"},
    {"api-ms-win-core-delayload-l1-1-1.dll", "ResolveDelayLoadsFromDll"},
    {"api-ms-win-core-libraryloader-l1-2-0.dll", "LoadStringA"},
    {"api-ms-win-core-libraryloader-l1-2-0.dll", "LoadStringW"},
    {"api-ms-win-core-localization-ansi-l1-1-0.dll", "EnumLanguageGroupLocalesA"},
    {"api-ms-win-core-localization-ansi-l1-1-0.dll", "EnumUILanguagesA"},
    {"api-ms-win-core-localization-l1-2-0.dll", "GetFileMUIInfo"},
    {"api-ms-win-core-localization-l1-2-0.dll", "GetFileMUIPath"},
    {"api-ms-win-core-localization-l1-2-0.dll", "GetProcessPreferredUILanguages"},
    {"api-ms-win-core-localization-l1-2-0.dll", "GetSystemPreferredUILanguages"},
    {"api-ms-win-core-localization-l1-2-0.dll", "GetThreadPreferredUILanguages"},
    {"api-ms-win-core-localization-l1-2-0.dll", "GetThreadUILanguage"},
    {"api-ms-win-core-localization-l1-2-0.dll", "GetUILanguageInfo"},
    {"api-ms-win-core-localization-l1-2-0.dll", "GetUserPreferredUILanguages"},
    {"api-ms-win-core-localization-l1-2-0.dll", "IsValidLanguageGroup"},
    {"api-ms-win-core-localization-l1-2-0.dll", "SetProcessPreferredUILanguages"},
    {"api-ms-win-core-localization-l1-2-0.dll", "SetThreadPreferredUILanguages"},
    {"api-ms-win-core-localization-l1-2-0.dll", "SetThreadUILanguage"},
    {"api-ms-win-core-localization-l1-2-0.dll", "VerLanguageNameA"},
    {"api-ms-win-core-localization-l1-2-0.dll", "VerLanguageNameW"},
    {"api-ms-win-core-localization-l1-2-4.dll", "RestoreThreadPreferredUILanguages"},
    {"api-ms-win-core-localization-l1-2-4.dll", "SetThreadPreferredUILanguages2"},
    {"api-ms-win-core-localization-obsolete-l1-2-0.dll", "EnumLanguageGroupLocalesW"},
    {"api-ms-win-core-localization-obsolete-l1-2-0.dll", "EnumUILanguagesW"},
    {"api-ms-win-core-localization-obsolete-l1-2-0.dll", "GetSystemDefaultUILanguage"},
    {"api-ms-win-core-localization-obsolete-l1-2-0.dll", "GetUserDefaultUILanguage"},
    {"api-ms-win-core-registry-l1-1-0.dll", "RegLoadMUIStringA"},
    {"api-ms-win-core-registry-l1-1-0.dll", "RegLoadMUIStringW"},
    {"api-ms-win-core-string-l2-1-1.dll", "SHLoadIndirectString"},
    {"api-ms-win-core-url-l1-1-0.dll", "GetAcceptLanguagesA"},
    {"api-ms-win-core-url-l1-1-0.dll", "GetAcceptLanguagesW"},
    {"api-ms-win-downlevel-advapi32-l1-1-0.dll", "RegLoadMUIStringA"},
    {"api-ms-win-downlevel-advapi32-l1-1-0.dll", "RegLoadMUIStringW"},
    {"api-ms-win-downlevel-shlwapi-l1-1-0.dll", "GetAcceptLanguagesW"},
    {"api-ms-win-downlevel-shlwapi-l1-1-0.dll", "SHLoadIndirectString"},
    {"api-ms-win-downlevel-user32-l1-1-0.dll", "LoadStringA"},
    {"api-ms-win-downlevel-user32-l1-1-0.dll", "LoadStringW"},
    {"comctl32.dll", "GetMUILanguage"},
    {"comctl32.dll", "InitMUILanguage"},
    {"kernel32.dll", "BeginUpdateResourceA"},
    {"kernel32.dll", "BeginUpdateResourceW"},
    {"kernel32.dll", "EndUpdateResourceA"},
    {"kernel32.dll", "EndUpdateResourceW"},
    {"kernel32.dll", "EnumLanguageGroupLocalesA"},
    {"kernel32.dll", "EnumLanguageGroupLocalesW"},
    {"kernel32.dll", "EnumUILanguagesA"},
    {"kernel32.dll", "EnumUILanguagesW"},
    {"kernel32.dll", "GetFileMUIInfo"},
    {"kernel32.dll", "GetFileMUIPath"},
    {"kernel32.dll", "GetProcessPreferredUILanguages"},
    {"kernel32.dll", "GetSystemDefaultUILanguage"},
    {"kernel32.dll", "GetSystemPreferredUILanguages"},
    {"kernel32.dll", "GetThreadPreferredUILanguages"},
    {"kernel32.dll", "GetThreadUILanguage"},
    {"kernel32.dll", "GetUILanguageInfo"},
    {"kernel32.dll", "GetUserDefaultUILanguage"},
    {"kernel32.dll", "GetUserPreferredUILanguages"},
    {"kernel32.dll", "IsValidLanguageGroup"},
    {"kernel32.dll", "IsValidUILanguage"},
    {"kernel32.dll", "LoadStringBaseExW"},
    {"kernel32.dll", "LoadStringBaseW"},
    {"kernel32.dll", "NotifyUILanguageChange"},
    {"kernel32.dll", "ResolveDelayLoadedAPI"},
    {"kernel32.dll", "ResolveDelayLoadsFromDll"},
    {"kernel32.dll", "SetProcessPreferredUILanguages"},
    {"kernel32.dll", "SetThreadPreferredUILanguages"},
    {"kernel32.dll", "SetThreadUILanguage"},
    {"kernel32.dll", "UpdateResourceA"},
    {"kernel32.dll", "UpdateResourceW"},
    {"kernel32.dll", "VerLanguageNameA"},
    {"kernel32.dll", "VerLanguageNameW"},
    {"kernelbase.dll", "EnumLanguageGroupLocalesW"},
    {"kernelbase.dll", "EnumUILanguagesW"},
    {"kernelbase.dll", "GetAcceptLanguagesA"},
    {"kernelbase.dll", "GetAcceptLanguagesW"},
    {"kernelbase.dll", "GetFileMUIInfo"},
    {"kernelbase.dll", "GetFileMUIPath"},
    {"kernelbase.dll", "GetSystemDefaultUILanguage"},
    {"kernelbase.dll", "GetSystemPreferredUILanguages"},
    {"kernelbase.dll", "GetThreadPreferredUILanguages"},
    {"kernelbase.dll", "GetThreadUILanguage"},
    {"kernelbase.dll", "GetUILanguageInfo"},
    {"kernelbase.dll", "GetUserDefaultUILanguage"},
    {"kernelbase.dll", "GetUserPreferredUILanguages"},
    {"kernelbase.dll", "IsValidLanguageGroup"},
    {"kernelbase.dll", "LoadStringA"},
    {"kernelbase.dll", "LoadStringW"},
    {"kernelbase.dll", "RestoreThreadPreferredUILanguages"},
    {"kernelbase.dll", "SHLoadIndirectString"},
    {"kernelbase.dll", "SetThreadPreferredUILanguages"},
    {"kernelbase.dll", "SetThreadPreferredUILanguages2"},
    {"kernelbase.dll", "SetThreadUILanguage"},
    {"kernelbase.dll", "VerLanguageNameA"},
    {"kernelbase.dll", "VerLanguageNameW"},
    {"ntdll.dll", "LdrAccessOutOfProcessResource"},
    {"ntdll.dll", "LdrAlternateResourcesEnabled"},
    {"ntdll.dll", "LdrFlushAlternateResourceModules"},
    {"ntdll.dll", "LdrLoadAlternateResourceModule"},
    {"ntdll.dll", "LdrLoadAlternateResourceModuleEx"},
    {"ntdll.dll", "LdrResFindResource"},
    {"ntdll.dll", "LdrResFindResourceDirectory"},
    {"ntdll.dll", "LdrResGetRCConfig"},
    {"ntdll.dll", "LdrResRelease"},
    {"ntdll.dll", "LdrResSearchResource"},
    {"ntdll.dll", "LdrResolveDelayLoadedAPI"},
    {"ntdll.dll", "LdrResolveDelayLoadsFromDll"},
    {"ntdll.dll", "LdrRscIsTypeExist"},
    {"ntdll.dll", "LdrSetMUICacheType"},
    {"ntdll.dll", "LdrUnloadAlternateResourceModule"},
    {"ntdll.dll", "LdrUnloadAlternateResourceModuleEx"},
    {"ntdll.dll", "LdrpResGetMappingSize"},
    {"ntdll.dll", "LdrpResGetResourceDirectory"},
    {"ntdll.dll", "NtFlushInstallUILanguage"},
    {"ntdll.dll", "NtGetMUIRegistryInfo"},
    {"ntdll.dll", "NtIsUILanguageComitted"},
    {"ntdll.dll", "NtQueryDefaultUILanguage"},
    {"ntdll.dll", "NtQueryInstallUILanguage"},
    {"ntdll.dll", "NtSetDefaultUILanguage"},
    {"ntdll.dll", "RtlCleanUpTEBLangLists"},
    {"ntdll.dll", "RtlGetFileMUIPath"},
    {"ntdll.dll", "RtlGetProcessPreferredUILanguages"},
    {"ntdll.dll", "RtlGetSystemPreferredUILanguages"},
    {"ntdll.dll", "RtlGetThreadLangIdByIndex"},
    {"ntdll.dll", "RtlGetThreadPreferredUILanguages"},
    {"ntdll.dll", "RtlGetUILanguageInfo"},
    {"ntdll.dll", "RtlGetUserPreferredUILanguages"},
    {"ntdll.dll", "RtlRestoreThreadPreferredUILanguages"},
    {"ntdll.dll", "RtlSetProcessPreferredUILanguages"},
    {"ntdll.dll", "RtlSetThreadPreferredUILanguages"},
    {"ntdll.dll", "RtlSetThreadPreferredUILanguages2"},
    {"ntdll.dll", "RtlpGetSystemDefaultUILanguage"},
    {"ntdll.dll", "RtlpGetUserOrMachineUILanguage4NLS"},
    {"ntdll.dll", "RtlpQueryDefaultUILanguage"},
    {"ntdll.dll", "RtlpRefreshCachedUILanguage"},
    {"ntdll.dll", "RtlpSetPreferredUILanguages"},
    {"ntdll.dll", "RtlpSetUserPreferredUILanguages"},
    {"ntdll.dll", "RtlpVerifyAndCommitUILanguageSettings"},
    {"ntdll.dll", "ZwFlushInstallUILanguage"},
    {"ntdll.dll", "ZwGetMUIRegistryInfo"},
    {"ntdll.dll", "ZwIsUILanguageComitted"},
    {"ntdll.dll", "ZwQueryDefaultUILanguage"},
    {"ntdll.dll", "ZwQueryInstallUILanguage"},
    {"ntdll.dll", "ZwSetDefaultUILanguage"},
    {"shlwapi.dll", "GetAcceptLanguagesA"},
    {"shlwapi.dll", "GetAcceptLanguagesW"},
    {"shlwapi.dll", "SHLoadIndirectString"},
    {"user32.dll", "LoadStringA"},
    {"user32.dll", "LoadStringW"},
    {"version.dll", "VerLanguageNameA"},
    {"version.dll", "VerLanguageNameW"},
};

// ------------------------------------------------------------ exports

static int same_a(const char *a, const char *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

/// The lower-case file name of the module holding `p`.
static void put_module_of(const void *p) {
    HMODULE m = 0;
    if (!p) {
        out("missing");
        return;
    }
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                            (LPCWSTR)p, &m)) {
        out("unknown");
        return;
    }
    WCHAR n[MAX_PATH];
    DWORD k = GetModuleFileNameW(m, n, MAX_PATH);
    unsigned s = k;
    while (s && n[s - 1] != '\\' && n[s - 1] != '/')
        s--;
    for (unsigned i = s; i < k; i++) {
        WCHAR c = n[i] >= 'A' && n[i] <= 'Z' ? (WCHAR)(n[i] + 32) : n[i];
        esc_unit(c);
    }
}

/// Task 22's export-placement method: the entry of `name` in `m`'s export
/// table, code or forwarder, with its ordinal.
static void put_export_kind(HMODULE m, const char *name) {
    unsigned char *b = (unsigned char *)m;
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(b + ((IMAGE_DOS_HEADER *)b)->e_lfanew);
    IMAGE_DATA_DIRECTORY dd = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
    if (!dd.VirtualAddress) {
        out("absent");
        return;
    }
    IMAGE_EXPORT_DIRECTORY *ed = (IMAGE_EXPORT_DIRECTORY *)(b + dd.VirtualAddress);
    DWORD *names = (DWORD *)(b + ed->AddressOfNames);
    WORD *ords = (WORD *)(b + ed->AddressOfNameOrdinals);
    DWORD *funcs = (DWORD *)(b + ed->AddressOfFunctions);
    for (DWORD i = 0; i < ed->NumberOfNames; i++) {
        if (!same_a((const char *)(b + names[i]), name))
            continue;
        DWORD rva = funcs[ords[i]];
        if (rva >= dd.VirtualAddress && rva < dd.VirtualAddress + dd.Size) {
            out("fwd=");
            out((const char *)(b + rva));
        } else
            out("code");
        out(" ord=");
        dec(ords[i] + ed->Base);
        return;
    }
    out("absent");
}

static const char *mod_names[24];
static HMODULE mod_handles[24];
static DWORD mod_errors[24];
static unsigned mod_count;

static HMODULE module_for(const char *dll, DWORD *err) {
    for (unsigned i = 0; i < mod_count; i++)
        if (same_a(mod_names[i], dll)) {
            *err = mod_errors[i];
            return mod_handles[i];
        }
    SetLastError(0);
    HMODULE m = LoadLibraryA(dll);
    *err = m ? 0 : GetLastError();
    if (mod_count < 24) {
        mod_names[mod_count] = dll;
        mod_handles[mod_count] = m;
        mod_errors[mod_count++] = *err;
    }
    return m;
}

static void family_exports(void) {
    for (unsigned i = 0; i < sizeof ROWS / sizeof ROWS[0]; i++) {
        const char *dll = ROWS[i].dll, *name = ROWS[i].name;
        char key[64];
        unsigned k = 0;
        while (dll[k] && k < 63 && !(dll[k] == '.' && same_a(dll + k, ".dll"))) {
            key[k] = dll[k];
            k++;
        }
        key[k] = 0;
        DWORD err = 0;
        HMODULE m = module_for(dll, &err);
        beg("exports", key, name, 0);
        out(" ");
        put_module_of(m ? (const void *)GetProcAddress(m, name) : 0);
        out(" ");
        if (!m) {
            out("nomodule e=");
            dec(err);
        } else
            put_export_kind(m, name);
        nl();
    }
}

// ------------------------------------------------------------ registry

static WCHAR rname[512];
static unsigned char rdata[8192];

static void put_reg_data(DWORD t, const unsigned char *d, DWORD sz) {
    out(" type=");
    dec(t);
    out(" data=");
    if (t == REG_SZ || t == REG_EXPAND_SZ || t == REG_MULTI_SZ)
        put_w((const WCHAR *)d, sz / 2);
    else if (t == REG_DWORD && sz == 4)
        hex(*(const DWORD *)d);
    else if (sz <= 16) {
        if (!sz)
            out("-");
        put_hexbytes(d, sz);
    } else {
        out("len=");
        dec(sz);
    }
}

static HKEY ropen(HKEY root, const WCHAR *path, const char *label) {
    HKEY k = 0;
    LONG r = RegOpenKeyExW(root, path, 0, KEY_READ, &k);
    if (r) {
        beg("registry", label, 0, 0);
        kd("open", r);
        nl();
        return 0;
    }
    return k;
}

static void rvalue(HKEY k, const char *label, const WCHAR *name) {
    DWORD t = 0, sz = sizeof rdata;
    LONG r = RegQueryValueExW(k, name, 0, &t, rdata, &sz);
    beg("registry", label, 0, 0);
    out(" ");
    put_wz(name);
    if (r)
        kd("r", r);
    else
        put_reg_data(t, rdata, sz);
    nl();
}

/// Every value of `k`; with `sub`, each line also names the subkey.
static void rvalues(HKEY k, const char *label, const WCHAR *sub) {
    for (DWORD i = 0; i < 256; i++) {
        DWORD n = 512, t = 0, sz = sizeof rdata;
        LONG r = RegEnumValueW(k, i, rname, &n, 0, &t, rdata, &sz);
        if (r)
            break;
        beg("registry", label, sub ? "sub" : 0, 0);
        if (sub) {
            out(" ");
            put_wz(sub);
        }
        out(" ");
        put_w(rname, n);
        put_reg_data(t, rdata, sz);
        nl();
    }
}

static WCHAR subnames[32][128];

/// The subkey names of `k` (up to 32 kept in subnames); their count.
static unsigned rsubkeys(HKEY k, const char *label) {
    unsigned c = 0;
    beg("registry", label, "subkeys", 0);
    for (DWORD i = 0;; i++) {
        DWORD n = 128;
        LONG r = RegEnumKeyExW(k, i, c < 32 ? subnames[c] : rname, &n, 0, 0, 0, 0);
        if (r) {
            kd("end", r);
            break;
        }
        out(" ");
        put_w(c < 32 ? subnames[c] : rname, n);
        if (c < 32)
            c++;
    }
    nl();
    return c;
}

static void rtree(HKEY k, const char *label) {
    rvalues(k, label, 0);
    unsigned c = rsubkeys(k, label);
    for (unsigned i = 0; i < c; i++) {
        HKEY s = 0;
        if (RegOpenKeyExW(k, subnames[i], 0, KEY_READ, &s) == 0) {
            rvalues(s, label, subnames[i]);
            RegCloseKey(s);
        }
    }
}

static void family_registry(void) {
    static const WCHAR *const desktop[] = {L"PreferredUILanguages", L"PreferredUILanguagesPending",
                                           L"PreviousPreferredUILanguages", L"MultiUILanguageId",
                                           L"MachinePreferredUILanguages", 0};
    static const WCHAR *const intl[] = {L"LocaleName", L"Locale", L"sLanguage", L"sCountry", L"iCountry", 0};
    static const WCHAR *const nls[] = {L"Default", L"InstallLanguage", L"InstallLanguageFallback", 0};
    HKEY k;
    if ((k = ropen(HKEY_CURRENT_USER, L"Control Panel\\Desktop", "hkcu-desktop"))) {
        for (unsigned i = 0; desktop[i]; i++)
            rvalue(k, "hkcu-desktop", desktop[i]);
        RegCloseKey(k);
    }
    if ((k = ropen(HKEY_CURRENT_USER, L"Control Panel\\Desktop\\MuiCached", "hkcu-desktop-muicached"))) {
        rtree(k, "hkcu-desktop-muicached");
        RegCloseKey(k);
    }
    if ((k = ropen(HKEY_CURRENT_USER, L"Control Panel\\International", "hkcu-international"))) {
        for (unsigned i = 0; intl[i]; i++)
            rvalue(k, "hkcu-international", intl[i]);
        RegCloseKey(k);
    }
    if ((k = ropen(HKEY_CURRENT_USER, L"Control Panel\\International\\User Profile",
                   "hkcu-international-userprofile"))) {
        rtree(k, "hkcu-international-userprofile");
        RegCloseKey(k);
    }
    if ((k = ropen(HKEY_LOCAL_MACHINE, L"SYSTEM\\CurrentControlSet\\Control\\MUI", "hklm-mui"))) {
        rvalues(k, "hklm-mui", 0);
        rsubkeys(k, "hklm-mui");
        RegCloseKey(k);
    }
    if ((k = ropen(HKEY_LOCAL_MACHINE, L"SYSTEM\\CurrentControlSet\\Control\\MUI\\Settings", "hklm-mui-settings"))) {
        rtree(k, "hklm-mui-settings");
        RegCloseKey(k);
    }
    if ((k = ropen(HKEY_LOCAL_MACHINE, L"SYSTEM\\CurrentControlSet\\Control\\MUI\\UILanguages",
                   "hklm-mui-uilanguages"))) {
        rtree(k, "hklm-mui-uilanguages");
        RegCloseKey(k);
    }
    if ((k = ropen(HKEY_LOCAL_MACHINE, L"SYSTEM\\CurrentControlSet\\Control\\Nls\\Language", "hklm-nls-language"))) {
        for (unsigned i = 0; nls[i]; i++)
            rvalue(k, "hklm-nls-language", nls[i]);
        RegCloseKey(k);
    }
    if ((k = ropen(HKEY_USERS, L".DEFAULT\\Control Panel\\Desktop", "hku-default-desktop"))) {
        for (unsigned i = 0; desktop[i]; i++)
            rvalue(k, "hku-default-desktop", desktop[i]);
        RegCloseKey(k);
    }
    if ((k = ropen(HKEY_USERS, L".DEFAULT\\Control Panel\\Desktop\\MuiCached", "hku-default-desktop-muicached"))) {
        rtree(k, "hku-default-desktop-muicached");
        RegCloseKey(k);
    }
    if ((k = ropen(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Policies\\Microsoft\\MUI\\Settings", "hklm-policies-mui"))) {
        rtree(k, "hklm-policies-mui");
        RegCloseKey(k);
    }
}

// ------------------------------------------------------------ query

typedef BOOL(WINAPI *getpref_fn)(DWORD, PULONG, PZZWSTR, PULONG);
typedef LANGID(WINAPI *langid_fn)(void);

/// One Get*PreferredUILanguages call: "observe <a>-<b>-<c>-<d> r= e= n=
/// cch= data="; the size it returned when it succeeded, else 0.
static ULONG pref_call(const char *a, const char *b, const char *c, const char *d, getpref_fn f, DWORD flags,
                       int nullbuf, ULONG cap) {
    ULONG num = SENT, cch = cap;
    BOOL r = 0;
    DWORD exc = 0;
    fillw(qb, QCAP);
    SetLastError(0);
    __try {
        r = f(flags, &num, nullbuf ? 0 : qb, &cch);
    } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    DWORD e = GetLastError();
    beg(a, b, c, d);
    res(exc, "r", r);
    kd("e", e);
    kd("n", num);
    kd("cch", cch);
    if (!nullbuf) {
        out(" data=");
        put_w(qb, trim_w(qb, cap + 2 < QCAP ? cap + 2 : QCAP));
    }
    nl();
    return !exc && r ? cch : 0;
}

static const char *const PREF_FNS[] = {"GetProcessPreferredUILanguages", "GetThreadPreferredUILanguages",
                                       "GetUserPreferredUILanguages", "GetSystemPreferredUILanguages", 0};
static const DWORD QFLAGS[] = {0,     0x4,   0x8,   0xc,   0x14,  0x18,   0x24,   0x28,
                               0x38,  0x48,  0x78,  0x404, 0x408, 0x418,  0x1008, 0x80000008};

static void family_query(void) {
    static const char *const ids[] = {"GetUserDefaultUILanguage", "GetSystemDefaultUILanguage",
                                      "GetThreadUILanguage", 0};
    for (unsigned i = 0; ids[i]; i++) {
        langid_fn f = (langid_fn)(void *)get(k32_, ids[i]);
        if (!f)
            continue;
        beg("query", ids[i], 0, 0);
        out(" ");
        hex(f());
        nl();
    }
    for (unsigned i = 0; PREF_FNS[i]; i++) {
        getpref_fn f = (getpref_fn)(void *)get(k32_, PREF_FNS[i]);
        if (!f)
            continue;
        for (unsigned j = 0; j < sizeof QFLAGS / sizeof QFLAGS[0]; j++) {
            char fl[24];
            const char *x = numx(QFLAGS[j]);
            unsigned n = 0;
            while ((fl[n] = x[n]))
                n++;
            ULONG need = pref_call("query", PREF_FNS[i], fl, "null", f, QFLAGS[j], 1, 0);
            ULONG big = pref_call("query", PREF_FNS[i], fl, "big", f, QFLAGS[j], 0, 256);
            if (!need)
                need = big;
            if (need && need <= 512) {
                pref_call("query", PREF_FNS[i], fl, "exact", f, QFLAGS[j], 0, need);
                pref_call("query", PREF_FNS[i], fl, "short", f, QFLAGS[j], 0, need - 1);
            } else {
                beg("query", PREF_FNS[i], fl, "exact");
                out(" nosize\n");
            }
            pref_call("query", PREF_FNS[i], fl, "zero", f, QFLAGS[j], 0, 0);
        }
    }
}

// ------------------------------------------------------------ nt

typedef LONG(NTAPI *qlang_fn)(LANGID *);
typedef LONG(NTAPI *setlang_fn)(LANGID);
typedef LONG(NTAPI *void_st_fn)(void);
typedef LONG(NTAPI *flush_fn)(LANGID, ULONG);
typedef LONG(NTAPI *muireg_fn)(ULONG, PULONG, PVOID);
typedef LONG(NTAPI *rtlget_fn)(ULONG, PULONG, PZZWSTR, PULONG);
typedef LONG(NTAPI *rtlget2_fn)(ULONG, PCWSTR, PULONG, PZZWSTR, PULONG);
typedef LONG(NTAPI *rtluiinfo_fn)(ULONG, PCZZWSTR, PZZWSTR, PULONG, PULONG);
typedef LONG(NTAPI *rtlpsys_fn)(LANGID, PLCID);
typedef VOID(NTAPI *cleanup_fn)(void);

/// A LANGID query: the status and the 32-bit word the LANGID is the low
/// half of (it starts as 0xCCCCCCCC).
static ULONG nt_qlang(const char *name) {
    qlang_fn f = (qlang_fn)(void *)get(nt_, name);
    if (!f)
        return SENT;
    ULONG v = SENT;
    LONG st = 0;
    DWORD exc = 0;
    __try {
        st = f((LANGID *)&v);
    } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    beg("nt", name, 0, 0);
    res_st(exc, st);
    kh("lang", v);
    nl();
    return !exc && st == 0 ? v & 0xFFFF : SENT;
}

static void nt_rtlget(const char *name, int two, ULONG flags, const char *mode, ULONG cap) {
    FARPROC p = get(nt_, name);
    if (!p)
        return;
    ULONG num = SENT, len = cap;
    LONG st = 0;
    DWORD exc = 0;
    fillw(qb, QCAP);
    __try {
        if (two)
            st = ((rtlget2_fn)(void *)p)(flags, 0, &num, cap ? qb : 0, &len);
        else
            st = ((rtlget_fn)(void *)p)(flags, &num, cap ? qb : 0, &len);
    } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    beg("nt", name, numx(flags), mode);
    res_st(exc, st);
    kd("n", num);
    kd("len", len);
    if (cap) {
        out(" data=");
        put_w(qb, trim_w(qb, cap + 2));
    }
    nl();
}

static void nt_uiinfo(const char *key, const WCHAR *langs, ULONG cap) {
    rtluiinfo_fn f = (rtluiinfo_fn)(void *)get(nt_, "RtlGetUILanguageInfo");
    if (!f)
        return;
    ULONG num = cap, attrs = SENT;
    LONG st = 0;
    DWORD exc = 0;
    fillw(qb, QCAP);
    __try {
        st = f(MUI_LANGUAGE_NAME, langs, cap ? qb : 0, &num, &attrs);
    } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    beg("nt", "RtlGetUILanguageInfo", key, cap ? "big" : "null");
    res_st(exc, st);
    kd("n", num);
    kh("attrs", attrs);
    if (cap) {
        out(" data=");
        put_w(qb, trim_w(qb, cap + 2));
    }
    nl();
}

static void zw_same(const char *nt, const char *zw) {
    FARPROC a = GetProcAddress(nt_, nt), b = GetProcAddress(nt_, zw);
    beg("nt", "zw", zw, 0);
    out(!a || !b ? " missing\n" : a == b ? " same\n" : " other\n");
}

static void family_nt(void) {
    ULONG def = nt_qlang("NtQueryDefaultUILanguage");
    ULONG inst = nt_qlang("NtQueryInstallUILanguage");
    void_st_fn comm = (void_st_fn)(void *)get(nt_, "NtIsUILanguageComitted");
    if (comm) {
        LONG st = 0;
        DWORD exc = 0;
        __try {
            st = comm();
        } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
        }
        beg("nt", "NtIsUILanguageComitted", 0, 0);
        res_st(exc, st);
        nl();
    }
    muireg_fn mr = (muireg_fn)(void *)get(nt_, "NtGetMUIRegistryInfo");
    static const ULONG mflags[] = {1, 0, 4};
    for (unsigned i = 0; mr && i < 3; i++) {
        ULONG size = 0;
        LONG st = 0;
        DWORD exc = 0;
        __try {
            st = mr(mflags[i], &size, 0);
        } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
        }
        beg("nt", "NtGetMUIRegistryInfo", numx(mflags[i]), 0);
        res_st(exc, st);
        kd("size", size);
        nl();
    }
    setlang_fn sd = (setlang_fn)(void *)get(nt_, "NtSetDefaultUILanguage");
    if (sd && def != SENT) {
        LONG st = 0;
        DWORD exc = 0;
        __try {
            st = sd((LANGID)def);
        } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
        }
        beg("nt", "NtSetDefaultUILanguage", "current", 0);
        res_st(exc, st);
        nl();
        nt_qlang("NtQueryDefaultUILanguage");
    }
    flush_fn fl = (flush_fn)(void *)get(nt_, "NtFlushInstallUILanguage");
    if (fl && inst != SENT) {
        LONG st = 0;
        DWORD exc = 0;
        __try {
            st = fl((LANGID)inst, 0);
        } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
        }
        beg("nt", "NtFlushInstallUILanguage", "install-0", 0);
        res_st(exc, st);
        nl();
    }
    zw_same("NtQueryDefaultUILanguage", "ZwQueryDefaultUILanguage");
    zw_same("NtQueryInstallUILanguage", "ZwQueryInstallUILanguage");
    zw_same("NtSetDefaultUILanguage", "ZwSetDefaultUILanguage");
    zw_same("NtFlushInstallUILanguage", "ZwFlushInstallUILanguage");
    zw_same("NtIsUILanguageComitted", "ZwIsUILanguageComitted");
    zw_same("NtGetMUIRegistryInfo", "ZwGetMUIRegistryInfo");

    static const ULONG rflags[] = {MUI_LANGUAGE_NAME, MUI_LANGUAGE_ID, MUI_LANGUAGE_NAME | MUI_UI_FALLBACK};
    static const char *const rnames[] = {"RtlGetThreadPreferredUILanguages", "RtlGetProcessPreferredUILanguages",
                                         "RtlGetSystemPreferredUILanguages", "RtlGetUserPreferredUILanguages"};
    for (unsigned i = 0; i < 4; i++)
        for (unsigned j = 0; j < 3; j++) {
            nt_rtlget(rnames[i], i >= 2, rflags[j], "null", 0);
            nt_rtlget(rnames[i], i >= 2, rflags[j], "big", 256);
        }
    nt_uiinfo("en-US", L"en-US\0", 0);
    nt_uiinfo("en-US", L"en-US\0", 256);
    nt_uiinfo("de-DE", L"de-DE\0", 256);
    nt_uiinfo("invalid", L"xx-INVALID\0", 256);

    rtlpsys_fn ps = (rtlpsys_fn)(void *)get(nt_, "RtlpGetSystemDefaultUILanguage");
    if (ps) {
        LCID lcid = SENT;
        LONG st = 0;
        DWORD exc = 0;
        __try {
            st = ps(0, &lcid);
        } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
        }
        beg("nt", "RtlpGetSystemDefaultUILanguage", 0, 0);
        res_st(exc, st);
        kh("lcid", lcid);
        nl();
    }
    static const char *const nodecl[] = {"RtlSetThreadPreferredUILanguages",
                                         "RtlSetThreadPreferredUILanguages2",
                                         "RtlSetProcessPreferredUILanguages",
                                         "RtlRestoreThreadPreferredUILanguages",
                                         "RtlGetThreadLangIdByIndex",
                                         "RtlpGetUserOrMachineUILanguage4NLS",
                                         "RtlpQueryDefaultUILanguage",
                                         "RtlpRefreshCachedUILanguage",
                                         "RtlpSetPreferredUILanguages",
                                         "RtlpSetUserPreferredUILanguages",
                                         "RtlpVerifyAndCommitUILanguageSettings",
                                         0};
    for (unsigned i = 0; nodecl[i]; i++) {
        beg("nt", nodecl[i], 0, 0);
        out(" no-public-declaration");
        kd("present", has_export(nt_, nodecl[i]));
        nl();
    }
}

// ------------------------------------------------------------ info

typedef BOOL(WINAPI *uiinfo_fn)(DWORD, PCZZWSTR, PZZWSTR, PDWORD, PDWORD);
typedef BOOL(WINAPI *enumui_w_fn)(UILANGUAGE_ENUMPROCW, DWORD, LONG_PTR);
typedef BOOL(WINAPI *enumui_a_fn)(UILANGUAGE_ENUMPROCA, DWORD, LONG_PTR);
typedef BOOL(WINAPI *validlg_fn)(LGRPID, DWORD);
typedef BOOL(WINAPI *enumlgl_w_fn)(LANGGROUPLOCALE_ENUMPROCW, LGRPID, DWORD, LONG_PTR);
typedef BOOL(WINAPI *enumlgl_a_fn)(LANGGROUPLOCALE_ENUMPROCA, LGRPID, DWORD, LONG_PTR);
typedef DWORD(WINAPI *verlang_w_fn)(DWORD, LPWSTR, DWORD);
typedef DWORD(WINAPI *verlang_a_fn)(DWORD, LPSTR, DWORD);
typedef HRESULT(WINAPI *accept_w_fn)(LPWSTR, DWORD *);
typedef HRESULT(WINAPI *accept_a_fn)(LPSTR, DWORD *);
typedef BOOL(WINAPI *notify_fn)(DWORD, PCWSTR, PCWSTR, DWORD, PDWORD);

static WCHAR eb[4096];
static unsigned elen, ecount, elp_other;
static unsigned long long efnv;

static void eput(unsigned c) {
    if (elen < 4095)
        eb[elen++] = (WCHAR)c;
}

static void eput_hex(unsigned long long v) {
    const char *x = numx(v);
    while (*x)
        eput((unsigned char)*x++);
}

static void ereset(void) {
    elen = ecount = elp_other = 0;
    efnv = 0xcbf29ce484222325ull;
}

static BOOL CALLBACK enum_ui_w(LPWSTR s, LONG_PTR lp) {
    if (ecount++)
        eput(',');
    for (unsigned i = 0; s && s[i] && i < 128; i++)
        eput(s[i]);
    if (lp != 0x5150)
        elp_other = 1;
    return TRUE;
}

static BOOL CALLBACK enum_ui_a(LPSTR s, LONG_PTR lp) {
    if (ecount++)
        eput(',');
    for (unsigned i = 0; s && s[i] && i < 128; i++)
        eput((unsigned char)s[i]);
    if (lp != 0x5150)
        elp_other = 1;
    return TRUE;
}

static void lgl_common(LGRPID g, LCID l, unsigned n, const void *s, int wide, LONG_PTR lp) {
    for (int i = 0; i < 4; i++) {
        efnv ^= (l >> (8 * i)) & 0xFF;
        efnv *= 0x100000001b3ull;
    }
    if (lp != 0x5150)
        elp_other = 1;
    if (ecount++ < 4) {
        if (ecount > 1)
            eput(',');
        eput_hex(g);
        eput(':');
        eput_hex(l);
        eput(':');
        for (unsigned i = 0; i < n; i++)
            eput(wide ? ((const WCHAR *)s)[i] : (unsigned char)((const char *)s)[i]);
    }
}

static BOOL CALLBACK enum_lgl_w(LGRPID g, LCID l, LPWSTR s, LONG_PTR lp) {
    lgl_common(g, l, s ? wlen(s) : 0, s, 1, lp);
    return TRUE;
}

static BOOL CALLBACK enum_lgl_a(LGRPID g, LCID l, LPSTR s, LONG_PTR lp) {
    lgl_common(g, l, s ? slen_(s) : 0, s, 0, lp);
    return TRUE;
}

static void info_uiinfo(uiinfo_fn f, DWORD flags, const char *lkey, const WCHAR *langs, DWORD cap) {
    DWORD cch = cap, attrs = SENT;
    BOOL r = 0;
    DWORD exc = 0;
    fillw(qb, QCAP);
    SetLastError(0);
    __try {
        r = f(flags, langs, cap ? qb : 0, &cch, &attrs);
    } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    DWORD e = GetLastError();
    beg("info", "GetUILanguageInfo", numx(flags), lkey);
    out(cap ? "-big" : "-null");
    res(exc, "r", r);
    kd("e", e);
    kd("cch", cch);
    kh("attrs", attrs);
    if (cap) {
        out(" data=");
        put_w(qb, trim_w(qb, cap + 2));
    }
    nl();
}

static void info_verlang(HMODULE m, const char *dll) {
    static const DWORD langs[] = {0, 0x409, 0x410, 0x804, 0x1234, 0xFFFF};
    static const DWORD caps[] = {0, 1, 8, 128};
    verlang_w_fn w = (verlang_w_fn)(void *)get(m, "VerLanguageNameW");
    verlang_a_fn a = (verlang_a_fn)(void *)get(m, "VerLanguageNameA");
    if (!w && !a) {
        beg("info", "VerLanguageName", dll, 0);
        out(" missing\n");
    }
    for (unsigned i = 0; i < 6; i++)
        for (unsigned j = 0; j < 4; j++) {
            char key[48];
            const char *x = numx(langs[i]);
            unsigned n = 0;
            while ((key[n] = x[n]))
                n++;
            key[n++] = '-';
            x = num(caps[j]);
            while ((key[n] = *x++))
                n++;
            for (int wide = 1; wide >= 0; wide--) {
                if (wide ? !w : !a)
                    continue;
                DWORD r = 0, exc = 0;
                fillw(qb, QCAP);
                filla(qa, QCAP);
                SetLastError(0);
                __try {
                    r = wide ? w(langs[i], qb, caps[j]) : a(langs[i], qa, caps[j]);
                } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
                }
                DWORD e = GetLastError();
                beg("info", wide ? "VerLanguageNameW" : "VerLanguageNameA", dll, key);
                res(exc, "r", r);
                kd("e", e);
                out(" data=");
                if (wide)
                    put_w(qb, trim_w(qb, caps[j] + 2));
                else
                    put_a(qa, trim_a(qa, caps[j] + 2));
                nl();
            }
        }
}

static void info_accept(HMODULE m, const char *dll) {
    static const DWORD caps[] = {0, 1, 5, 6, 64};
    accept_w_fn w = (accept_w_fn)(void *)get(m, "GetAcceptLanguagesW");
    accept_a_fn a = (accept_a_fn)(void *)get(m, "GetAcceptLanguagesA");
    if (!w && !a) {
        beg("info", "GetAcceptLanguages", dll, 0);
        out(" missing\n");
    }
    for (unsigned j = 0; j < 7; j++)
        for (int wide = 1; wide >= 0; wide--) {
            if (wide ? !w : !a)
                continue;
            int nullbuf = j == 5, nullcch = j == 6;
            DWORD cap = j < 5 ? caps[j] : 64, cch = cap;
            HRESULT hr = 0;
            DWORD exc = 0;
            fillw(qb, QCAP);
            filla(qa, QCAP);
            SetLastError(0);
            __try {
                hr = wide ? w(nullbuf ? 0 : qb, nullcch ? 0 : &cch) : a(nullbuf ? 0 : qa, nullcch ? 0 : &cch);
            } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
            }
            DWORD e = GetLastError();
            beg("info", wide ? "GetAcceptLanguagesW" : "GetAcceptLanguagesA", dll,
                nullbuf ? "nullbuf" : nullcch ? "nullcch" : num(cap));
            if (exc) {
                out(" exc:");
                hex(exc);
            } else
                kh("hr", (unsigned)hr);
            kd("e", e);
            kd("cch", cch);
            out(" data=");
            if (wide)
                put_w(qb, trim_w(qb, cap + 2));
            else
                put_a(qa, trim_a(qa, cap + 2));
            nl();
        }
}

static void family_info(void) {
    uiinfo_fn ui = (uiinfo_fn)(void *)get(k32_, "GetUILanguageInfo");
    if (ui) {
        static const DWORD fl[] = {0, 4, 8, 0xc, 0x10, 0x1008};
        static const char *const lk[] = {"en-US", "de-DE", "invalid", "en-US+de-DE", "id-0409", "empty"};
        static const WCHAR *const lv[] = {L"en-US\0", L"de-DE\0", L"xx-INVALID\0", L"en-US\0de-DE\0", L"0409\0", L"\0"};
        for (unsigned i = 0; i < 6; i++)
            for (unsigned j = 0; j < 6; j++) {
                info_uiinfo(ui, fl[i], lk[j], lv[j], 0);
                info_uiinfo(ui, fl[i], lk[j], lv[j], 256);
            }
    }
    beg("info", "IsValidUILanguage", 0, 0);
    out(" no-public-declaration");
    kd("present", has_export(k32_, "IsValidUILanguage"));
    nl();

    static const DWORD ef[] = {0, 4, 8, 0x20, 0x40, 0x24, 0x28, 0x48, 0x10, 0x80000000};
    enumui_w_fn ew = (enumui_w_fn)(void *)get(k32_, "EnumUILanguagesW");
    enumui_a_fn ea = (enumui_a_fn)(void *)get(k32_, "EnumUILanguagesA");
    for (unsigned i = 0; i < sizeof ef / sizeof ef[0]; i++)
        for (int wide = 1; wide >= 0; wide--) {
            if (wide ? !ew : !ea)
                continue;
            BOOL r = 0;
            DWORD exc = 0;
            ereset();
            SetLastError(0);
            __try {
                r = wide ? ew(enum_ui_w, ef[i], 0x5150) : ea(enum_ui_a, ef[i], 0x5150);
            } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
            }
            DWORD e = GetLastError();
            beg("info", wide ? "EnumUILanguagesW" : "EnumUILanguagesA", numx(ef[i]), 0);
            res(exc, "r", r);
            kd("e", e);
            kd("count", ecount);
            out(elp_other ? " lparam=other list=" : " lparam=same list=");
            put_w(eb, elen);
            nl();
        }

    validlg_fn vg = (validlg_fn)(void *)get(k32_, "IsValidLanguageGroup");
    static const LGRPID groups[] = {0, 1, 2, 7, 0xa, 0x11, 0x12, 0xffff};
    for (unsigned i = 0; vg && i < 8; i++)
        for (DWORD f = 0; f < 4; f++) {
            SetLastError(0);
            BOOL r = 0;
            DWORD exc = 0;
            __try {
                r = vg(groups[i], f);
            } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
            }
            DWORD e = GetLastError();
            beg("info", "IsValidLanguageGroup", numx(groups[i]), numx(f));
            res(exc, "r", r);
            kd("e", e);
            nl();
        }

    enumlgl_w_fn lw = (enumlgl_w_fn)(void *)get(k32_, "EnumLanguageGroupLocalesW");
    enumlgl_a_fn la = (enumlgl_a_fn)(void *)get(k32_, "EnumLanguageGroupLocalesA");
    static const LGRPID lgs[] = {1, 7, 0x11, 0x99};
    for (unsigned i = 0; i < 4; i++)
        for (DWORD f = 0; f < 2; f++)
            for (int wide = 1; wide >= 0; wide--) {
                if (wide ? !lw : !la)
                    continue;
                BOOL r = 0;
                DWORD exc = 0;
                ereset();
                SetLastError(0);
                __try {
                    r = wide ? lw(enum_lgl_w, lgs[i], f, 0x5150) : la(enum_lgl_a, lgs[i], f, 0x5150);
                } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
                }
                DWORD e = GetLastError();
                beg("info", wide ? "EnumLanguageGroupLocalesW" : "EnumLanguageGroupLocalesA", numx(lgs[i]), numx(f));
                res(exc, "r", r);
                kd("e", e);
                kd("count", ecount);
                out(elp_other ? " lparam=other" : " lparam=same");
                kh("fnv", efnv);
                out(" first=");
                put_w(eb, elen);
                nl();
            }

    info_verlang(k32_, "kernel32");
    info_verlang(kb_, "kernelbase");
    SetLastError(0);
    HMODULE ver = LoadLibraryW(L"version.dll");
    if (ver)
        info_verlang(ver, "version");
    else {
        beg("info", "VerLanguageName", "version", 0);
        kd("nomodule e", GetLastError());
        nl();
    }
    SetLastError(0);
    HMODULE shl = LoadLibraryW(L"shlwapi.dll");
    if (shl)
        info_accept(shl, "shlwapi");
    else {
        beg("info", "GetAcceptLanguages", "shlwapi", 0);
        kd("nomodule e", GetLastError());
        nl();
    }
    info_accept(kb_, "kernelbase");

    notify_fn nf = (notify_fn)(void *)get(k32_, "NotifyUILanguageChange");
    for (int c = 0; nf && c < 3; c++) {
        DWORD status = SENT, exc = 0;
        BOOL r = 0;
        SetLastError(0);
        __try {
            if (c == 0)
                r = nf(0, L"en-US", L"en-US", 0, &status);
            else if (c == 1)
                r = nf(0, 0, 0, 0, &status);
            else
                r = nf(0, L"en-US", 0, 0, 0);
        } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
        }
        DWORD e = GetLastError();
        beg("info", "NotifyUILanguageChange", c == 0 ? "same" : c == 1 ? "null" : "nullstatus", 0);
        res(exc, "r", r);
        kd("e", e);
        kh("status", status);
        nl();
    }
}

// ------------------------------------------------------------ teb

typedef BOOL(WINAPI *setpref_fn)(DWORD, PCZZWSTR, PULONG);
typedef BOOL(WINAPI *setpref2_fn)(ULONG, PCZZWSTR, PULONG, PVOID *);
typedef void(WINAPI *restore_fn)(PVOID);
typedef LANGID(WINAPI *setui_fn)(LANGID);

static getpref_fn g_thread, g_process, g_user;
static setpref_fn g_setthread, g_setproc;
static setpref2_fn g_set2;
static restore_fn g_restore;
static langid_fn g_tui;
static setui_fn g_settui;
static cleanup_fn g_cleanup;

#define TEB_LO 0x17C0
#define TEB_HI 0x1838
#define TEB_N (TEB_HI - TEB_LO)

static unsigned char tsnap[2][TEB_N];

static void teb_snap(unsigned char *d) {
    const volatile unsigned char *t = (const volatile unsigned char *)NtCurrentTeb();
    for (unsigned i = 0; i < TEB_N; i++)
        d[i] = t[TEB_LO + i];
}

static unsigned long long qword_at(const unsigned char *s, unsigned off) {
    unsigned long long v = 0;
    for (int i = 7; i >= 0; i--)
        v = (v << 8) | s[off + i];
    return v;
}

static HANDLE heaps[64];

/// Where `p` is: "heap=default|other|none" and, when found, the block's
/// busy flag, the offset of `p` in it and the block's size.
static void put_heap_place(ULONG_PTR p) {
    DWORD nh = GetProcessHeaps(64, heaps);
    HANDLE def = GetProcessHeap();
    if (nh > 64)
        nh = 64;
    for (int pass = 0; pass < 2; pass++)
        for (DWORD i = 0; i < nh; i++) {
            HANDLE h = heaps[i];
            if ((pass == 0) != (h == def))
                continue;
            PROCESS_HEAP_ENTRY e;
            zero(&e, sizeof e);
            int found = 0, busy = 0;
            ULONG_PTR off = 0, size = 0;
            DWORD exc = 0;
            if (!HeapLock(h))
                continue;
            __try {
                while (HeapWalk(h, &e)) {
                    if (e.wFlags & (PROCESS_HEAP_REGION | PROCESS_HEAP_UNCOMMITTED_RANGE))
                        continue;
                    ULONG_PTR a = (ULONG_PTR)e.lpData;
                    if (p >= a && p < a + e.cbData) {
                        found = 1;
                        busy = (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) != 0;
                        off = p - a;
                        size = e.cbData;
                        break;
                    }
                }
            } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
            }
            HeapUnlock(h);
            if (found) {
                out(pass == 0 ? " heap=default" : " heap=other");
                kd("busy", busy);
                kd("off", (long long)off);
                kd("size", (long long)size);
                return;
            }
            if (exc) {
                out(" heapwalk-exc:");
                hex(exc);
            }
        }
    out(" heap=none");
}

static void put_qv(const char *k, unsigned long long v) {
    out(" ");
    out(k);
    out("=");
    if (!v)
        out("zero");
    else if (v < 0x10000) {
        out("small:");
        hex(v);
    } else
        out("ptr");
}

/// Compare tsnap[0] (before) with the TEB now, print the step, then make
/// the current TEB the new "before".
static void teb_step(const char *step, long long r) {
    teb_snap(tsnap[1]);
    beg("teb", step, 0, 0);
    kd("r", r);
    out(" changed=");
    int any = 0;
    for (unsigned q = 0; q < TEB_N; q += 8) {
        unsigned mask = 0;
        for (unsigned b = 0; b < 8 && q + b < TEB_N; b++)
            if (tsnap[0][q + b] != tsnap[1][q + b])
                mask |= 1u << b;
        if (!mask)
            continue;
        if (any++)
            out(",");
        hex(TEB_LO + q);
        out(":");
        hex(mask);
    }
    if (!any)
        out("-");
    nl();
    for (unsigned q = 0; q + 8 <= TEB_N; q += 8) {
        unsigned long long a = qword_at(tsnap[0], q), b = qword_at(tsnap[1], q);
        if (a == b)
            continue;
        beg("teb", step, numx(TEB_LO + q), 0);
        put_qv("before", a);
        put_qv("after", b);
        if (b >= 0x10000)
            put_heap_place((ULONG_PTR)b);
        nl();
    }
    for (unsigned i = 0; i < TEB_N; i++)
        tsnap[0][i] = tsnap[1][i];
}

static BOOL teb_set(const WCHAR *list) {
    ULONG n = SENT;
    BOOL r = 0;
    __try {
        r = g_setthread(MUI_LANGUAGE_NAME, list, &n);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    return r;
}

static DWORD WINAPI teb_cleanup_thread(void *unused) {
    (void)unused;
    teb_snap(tsnap[0]);
    teb_step("cleanup-start", 0);
    teb_step("cleanup-set", teb_set(L"en-GB\0de-DE\0"));
    unsigned char held[TEB_N];
    for (unsigned i = 0; i < TEB_N; i++)
        held[i] = tsnap[0][i];
    DWORD exc = 0;
    __try {
        g_cleanup();
    } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    teb_step("cleanup", exc ? -(long long)exc : 0);
    if (exc) {
        beg("teb", "cleanup", 0, 0);
        out(" exc:");
        hex(exc);
        nl();
    }
    if (g_thread)
        pref_call("teb", "cleanup", "thread", 0, g_thread, MUI_LANGUAGE_NAME, 0, 256);
    // A pointer RtlCleanUpTEBLangLists freed but left in place would be
    // freed again at thread exit: such a field is cleared (and reported).
    for (unsigned q = 0; q + 8 <= TEB_N; q += 8) {
        unsigned long long v = qword_at(tsnap[0], q);
        if (v < 0x10000 || v != qword_at(held, q))
            continue;
        // Still the pointer the set stored: is its block still busy?
        int busy = -1;
        HANDLE h = GetProcessHeap();
        PROCESS_HEAP_ENTRY e;
        zero(&e, sizeof e);
        if (HeapLock(h)) {
            __try {
                while (HeapWalk(h, &e))
                    if (!(e.wFlags & (PROCESS_HEAP_REGION | PROCESS_HEAP_UNCOMMITTED_RANGE)) &&
                        v >= (ULONG_PTR)e.lpData && v < (ULONG_PTR)e.lpData + e.cbData) {
                        busy = (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) != 0;
                        break;
                    }
            } __except (EXCEPTION_EXECUTE_HANDLER) {
            }
            HeapUnlock(h);
        }
        if (busy == 0) {
            volatile unsigned long long *t = (volatile unsigned long long *)((char *)NtCurrentTeb() + TEB_LO + q);
            *t = 0;
            beg("teb", "cleanup", numx(TEB_LO + q), 0);
            out(" freed-but-kept cleared\n");
        }
    }
    return 0;
}

static void family_teb(void) {
    teb_snap(tsnap[0]);
    beg("teb", "initial", 0, 0);
    out(" nonzero=");
    int any = 0;
    for (unsigned q = 0; q + 8 <= TEB_N; q += 8)
        if (qword_at(tsnap[0], q)) {
            if (any++)
                out(",");
            hex(TEB_LO + q);
        }
    if (!any)
        out("-");
    nl();
    if (!g_setthread)
        return;
    teb_step("set-one", teb_set(L"en-US\0"));
    teb_step("set-two", teb_set(L"de-DE\0fr-FR\0"));
    if (g_thread) {
        ULONG n = SENT, c = 256;
        BOOL r = g_thread(MUI_LANGUAGE_NAME | MUI_UI_FALLBACK, &n, qb, &c);
        teb_step("query-thread-merged", r);
    }
    if (g_user) {
        ULONG n = SENT, c = 256;
        BOOL r = g_user(MUI_LANGUAGE_NAME, &n, qb, &c);
        teb_step("query-user", r);
    }
    if (g_settui)
        teb_step("tui-0x410", g_settui(0x410));
    teb_step("clear", teb_set(0));
    if (g_settui)
        teb_step("tui-0", g_settui(0));
    teb_step("set-again", teb_set(L"en-GB\0"));
    teb_step("clear-again", teb_set(0));
    if (g_cleanup) {
        HANDLE th = CreateThread(0, 0, teb_cleanup_thread, 0, 0, 0);
        if (th) {
            WaitForSingleObject(th, 20000);
            CloseHandle(th);
        }
    }
}

// ------------------------------------------------------------ set

static ULONG ch_n, ch_cch;
static BOOL ch_r;
static DWORD ch_e;
static WCHAR ch_buf[512];
static LANGID ch_tui;

static DWORD WINAPI child_fn(void *unused) {
    (void)unused;
    ch_n = SENT;
    ch_cch = 256;
    fillw(ch_buf, 512);
    SetLastError(0);
    ch_r = g_thread ? g_thread(MUI_LANGUAGE_NAME, &ch_n, ch_buf, &ch_cch) : 0;
    ch_e = GetLastError();
    ch_tui = g_tui ? g_tui() : 0;
    return 0;
}

/// The documented state after a step, under family `fm`.
static void state_in(const char *fm, const char *step) {
    if (g_thread) {
        pref_call(fm, step, "thread", 0, g_thread, MUI_LANGUAGE_NAME, 0, 256);
        pref_call(fm, step, "merged", 0, g_thread, MUI_LANGUAGE_NAME | MUI_UI_FALLBACK, 0, 256);
    }
    if (g_process)
        pref_call(fm, step, "process", 0, g_process, MUI_LANGUAGE_NAME, 0, 256);
    if (g_user)
        pref_call(fm, step, "user", 0, g_user, MUI_LANGUAGE_NAME, 0, 256);
    if (g_tui) {
        beg(fm, step, "tui", 0);
        out(" ");
        hex(g_tui());
        nl();
    }
    HANDLE th = g_thread || g_tui ? CreateThread(0, 0, child_fn, 0, 0, 0) : 0;
    if (th) {
        WaitForSingleObject(th, 10000);
        CloseHandle(th);
        beg(fm, step, "child", 0);
        kd("r", ch_r);
        kd("e", ch_e);
        kd("n", ch_n);
        out(" data=");
        put_w(ch_buf, trim_w(ch_buf, 258));
        kh("tui", ch_tui);
        nl();
    }
}

static void state(const char *step) {
    state_in("set", step);
}

static void set_call(const char *step, setpref_fn f, DWORD flags, const WCHAR *list, int nullnum) {
    ULONG num = SENT;
    BOOL r = 0;
    DWORD exc = 0;
    SetLastError(0);
    __try {
        r = f(flags, list, nullnum ? 0 : &num);
    } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    DWORD e = GetLastError();
    beg("set", step, 0, 0);
    res(exc, "r", r);
    kd("e", e);
    kd("num", num);
    nl();
    state(step);
}

static void set2_call(const char *step, DWORD flags, const WCHAR *list, int snap, PVOID *saved) {
    ULONG num = SENT;
    PVOID h = (PVOID)(ULONG_PTR)0xCCCCCCCCCCCCCCCCull;
    BOOL r = 0;
    DWORD exc = 0;
    SetLastError(0);
    __try {
        r = g_set2(flags, list, &num, snap ? &h : 0);
    } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    DWORD e = GetLastError();
    beg("set", step, 0, 0);
    res(exc, "r", r);
    kd("e", e);
    kd("num", num);
    if (snap)
        out(!h ? " snap=zero" : h == (PVOID)(ULONG_PTR)0xCCCCCCCCCCCCCCCCull ? " snap=sentinel" : " snap=set");
    nl();
    if (saved)
        *saved = h != (PVOID)(ULONG_PTR)0xCCCCCCCCCCCCCCCCull ? h : 0;
    state(step);
}

static void restore_call(const char *step, PVOID h) {
    DWORD exc = 0;
    SetLastError(0);
    __try {
        g_restore(h);
    } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    DWORD e = GetLastError();
    beg("set", step, 0, 0);
    if (exc) {
        out(" exc:");
        hex(exc);
    } else
        out(" returned");
    kd("e", e);
    nl();
    state(step);
}

static void tui_call(const char *step, LANGID id) {
    LANGID r = 0;
    DWORD exc = 0;
    SetLastError(0);
    __try {
        r = g_settui(id);
    } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    DWORD e = GetLastError();
    beg("set", step, 0, 0);
    if (exc) {
        out(" exc:");
        hex(exc);
    } else
        kh("ret", r);
    kd("e", e);
    nl();
    state(step);
}

static void family_set(void) {
    state("initial");
    if (g_setthread) {
        setpref_fn f = g_setthread;
        set_call("one", f, MUI_LANGUAGE_NAME, L"en-US\0", 0);
        set_call("two", f, MUI_LANGUAGE_NAME, L"en-US\0en-GB\0", 0);
        set_call("six", f, MUI_LANGUAGE_NAME, L"en-US\0en-GB\0de-DE\0fr-FR\0it-IT\0ja-JP\0", 0);
        set_call("id", f, MUI_LANGUAGE_ID, L"0409\0" L"0410\0", 0);
        set_call("notinstalled", f, MUI_LANGUAGE_NAME, L"it-IT\0", 0);
        set_call("invalid", f, MUI_LANGUAGE_NAME, L"xx-INVALID\0", 0);
        set_call("duplicate", f, MUI_LANGUAGE_NAME, L"en-US\0en-US\0", 0);
        set_call("empty", f, MUI_LANGUAGE_NAME, L"\0", 0);
        set_call("pre-null", f, MUI_LANGUAGE_NAME, L"de-DE\0", 0);
        set_call("null", f, MUI_LANGUAGE_NAME, 0, 0);
        set_call("pre-reset", f, MUI_LANGUAGE_NAME, L"de-DE\0", 0);
        set_call("reset-filters", f, MUI_RESET_FILTERS, 0, 0);
        set_call("flags0", f, 0, L"en-US\0", 0);
        set_call("both-forms", f, MUI_LANGUAGE_NAME | MUI_LANGUAGE_ID, L"en-US\0", 0);
        set_call("console-filter", f, MUI_LANGUAGE_NAME | MUI_CONSOLE_FILTER, L"en-US\0", 0);
        set_call("complex-filter", f, MUI_LANGUAGE_NAME | MUI_COMPLEX_SCRIPT_FILTER, L"en-US\0", 0);
        set_call("undefined-bit", f, MUI_LANGUAGE_NAME | 0x1000, L"en-US\0", 0);
        set_call("nullnum", f, MUI_LANGUAGE_NAME, L"de-DE\0", 1);
        set_call("clear", f, MUI_LANGUAGE_NAME, 0, 0);
    }
    if (g_set2 && g_restore && g_setthread) {
        PVOID h = 0, h2 = 0;
        set_call("pre2", g_setthread, MUI_LANGUAGE_NAME, L"de-DE\0", 0);
        set2_call("set2", MUI_LANGUAGE_NAME, L"it-IT\0fr-FR\0", 1, &h);
        if (h)
            restore_call("restore", h);
        set2_call("set2-nosnap", MUI_LANGUAGE_NAME, L"en-GB\0", 0, 0);
        set2_call("set2-null", MUI_LANGUAGE_NAME, 0, 1, &h2);
        if (h2)
            restore_call("restore-null", h2);
        set_call("clear2", g_setthread, MUI_LANGUAGE_NAME, 0, 0);
    }
    if (g_settui) {
        tui_call("tui-0", 0);
        tui_call("tui-0x409", 0x409);
        tui_call("tui-0x410", 0x410);
        tui_call("tui-0x1234", 0x1234);
        tui_call("tui-0-again", 0);
    }
    if (g_setproc) {
        set_call("proc-de", g_setproc, MUI_LANGUAGE_NAME, L"de-DE\0", 0);
        if (g_setthread) {
            set_call("proc-thread-it", g_setthread, MUI_LANGUAGE_NAME, L"it-IT\0", 0);
            set_call("proc-thread-clear", g_setthread, MUI_LANGUAGE_NAME, 0, 0);
        }
        set_call("proc-again", g_setproc, MUI_LANGUAGE_NAME, L"fr-FR\0en-US\0", 0);
        set_call("proc-id", g_setproc, MUI_LANGUAGE_ID, L"0407\0", 0);
        set_call("proc-invalid", g_setproc, MUI_LANGUAGE_NAME, L"xx-INVALID\0", 0);
        set_call("proc-empty", g_setproc, MUI_LANGUAGE_NAME, L"\0", 0);
        set_call("proc-null", g_setproc, MUI_LANGUAGE_NAME, 0, 0);
    }
}

// ------------------------------------------------------------ probe r2: guessed calls

typedef ULONG_PTR(NTAPI *g6_fn)(ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR);
#define SENTP ((ULONG_PTR)0xCCCCCCCCCCCCCCCCull)

static unsigned pr16_(const unsigned char *b, unsigned p) {
    return b[p] | (unsigned)b[p + 1] << 8;
}

static int committed(ULONG_PTR v) {
    MEMORY_BASIC_INFORMATION mb;
    return v >= 0x10000 && VirtualQuery((const void *)v, &mb, sizeof mb) && mb.State == MEM_COMMIT;
}

/// A guessed function's return register: "ret=<hex>" when it holds a
/// 32-bit value (an NTSTATUS, a LANGID, a BOOL), "ret=ptr" when it points
/// at committed memory, else "ret=other"; and its low byte (a BOOLEAN's)
/// as "al=". Never a pointer's value.
static void put_ret(DWORD exc, ULONG_PTR v) {
    if (exc) {
        out(" exc:");
        hex(exc);
        return;
    }
    if (committed(v))
        out(" ret=ptr");
    else if (!(v >> 32))
        kh("ret", v);
    else
        out(" ret=other");
    kh("al", v & 0xff);
}

/// An out-slot that started as SENTP: "sentinel", "ptr" or its value.
static void put_slot(const char *k, ULONG_PTR v) {
    out(" ");
    out(k);
    out("=");
    if (v == SENTP)
        out("sentinel");
    else if (committed(v))
        out("ptr");
    else
        hex(v);
}

static DWORD g6_err;

/// A guessed call: four register arguments and two stack ones, all given
/// (zero when the guess has fewer), so the callee reads nothing the probe
/// did not set. The last error right after it is in g6_err.
static ULONG_PTR g6(g6_fn f, DWORD *exc, ULONG_PTR a, ULONG_PTR b, ULONG_PTR c, ULONG_PTR d) {
    ULONG_PTR r = 0;
    *exc = 0;
    SetLastError(0);
    __try {
        r = f(a, b, c, d, 0, 0);
    } __except (*exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    g6_err = GetLastError();
    return r;
}

// ------------------------------------------------------------ muireg

static unsigned char mr1[8192], mr0[8192];

/// May the UTF-16 text print? A language tag (xx or xxx, then -XX, -Xxxx
/// or -999 parts) or a path-like text with a backslash and no "S-1-", "{"
/// or "Users"; anything else could name the machine or the user.
static int mr_safe(const unsigned char *d, unsigned units) {
    unsigned c0 = pr16_(d, 0);
    int path = 0;
    for (unsigned i = 0; i < units; i++) {
        unsigned c = pr16_(d, 2 * i);
        if (c == '\\')
            path = 1;
        if (c == '{' || c == '@')
            return 0;
        if (i + 3 < units && c == 'S' && pr16_(d, 2 * i + 2) == '-' && pr16_(d, 2 * i + 4) == '1' &&
            pr16_(d, 2 * i + 6) == '-')
            return 0;
        if (i + 4 < units && c == 'U' && pr16_(d, 2 * i + 2) == 's' && pr16_(d, 2 * i + 4) == 'e' &&
            pr16_(d, 2 * i + 6) == 'r' && pr16_(d, 2 * i + 8) == 's')
            return 0;
    }
    if (path)
        return 1;
    // Language tag.
    unsigned i = 0, seg = 0;
    (void)c0;
    while (i < units) {
        unsigned st = i, alpha = 0, upper = 0, lower = 0, digit = 0;
        while (i < units && pr16_(d, 2 * i) != '-') {
            unsigned c = pr16_(d, 2 * i);
            if (c >= 'a' && c <= 'z')
                lower++, alpha++;
            else if (c >= 'A' && c <= 'Z')
                upper++, alpha++;
            else if (c >= '0' && c <= '9')
                digit++;
            else
                return 0;
            i++;
        }
        unsigned n = i - st;
        if (seg == 0 && !(lower == n && (n == 2 || n == 3)))
            return 0;
        if (seg > 0 && !((upper == n && n == 2) || (alpha == n && n == 4 && upper == 1) || (digit == n && n == 3)))
            return 0;
        seg++;
        if (i < units)
            i++; /* the '-' */
        if (seg > 3)
            return 0;
    }
    return seg > 0;
}

static unsigned mr_run_kind, mr_run_off, mr_run_len; /* 0 none, 1 zero, 2 opaque */

static void mr_flush(void) {
    if (mr_run_kind) {
        beg("muireg", "1", numx(mr_run_off), 0);
        out(mr_run_kind == 1 ? " zero" : " opaque");
        kd("len", mr_run_len);
        nl();
    }
    mr_run_kind = mr_run_len = 0;
}

static void mr_run(unsigned kind, unsigned off, unsigned len) {
    if (mr_run_kind != kind) {
        mr_flush();
        mr_run_kind = kind;
        mr_run_off = off;
    }
    mr_run_len += len;
}

/// The units of the text at `o` (two or more printable UTF-16 units and a
/// NUL), or 0.
static unsigned mr_str_at(unsigned o, unsigned n) {
    unsigned u = 0;
    while (o + 2 * u + 2 <= n) {
        unsigned c = pr16_(mr1, o + 2 * u);
        if (c < 0x20 || c >= 0x7f)
            break;
        u++;
    }
    return u >= 2 && o + 2 * u + 2 <= n && pr16_(mr1, o + 2 * u) == 0 ? u : 0;
}

static void family_muireg(void) {
    muireg_fn mr = (muireg_fn)(void *)get(nt_, "NtGetMUIRegistryInfo");
    if (!mr)
        return;
    ULONG size = 0;
    LONG st = 0;
    DWORD exc = 0;
    __try {
        st = mr(1, &size, 0);
    } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    if (exc || st || !size || size > sizeof mr1) {
        beg("muireg", "sizeq", 0, 0);
        res_st(exc, st);
        kd("size", size);
        nl();
        return;
    }
    ULONG got1 = size, got0 = size;
    fill(mr1, sizeof mr1, 0xCC);
    fill(mr0, sizeof mr0, 0xCC);
    __try {
        st = mr(1, &got1, mr1);
    } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    beg("muireg", "1", 0, 0);
    res_st(exc, st);
    kd("size", size);
    kd("got", got1);
    nl();
    if (exc || st)
        return;
    LONG st0 = 0;
    DWORD exc0 = 0;
    __try {
        st0 = mr(0, &got0, mr0);
    } __except (exc0 = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    unsigned same = !exc0 && !st0 && got0 == got1;
    for (unsigned i = 0; same && i < got1; i++)
        same = mr0[i] == mr1[i];
    beg("muireg", "0", 0, 0);
    res_st(exc0, st0);
    kd("got", got0);
    out(same ? " same-as-1=yes" : " same-as-1=no");
    nl();
    unsigned n = got1 < size ? got1 : size, o = 0;
    while (o + 2 <= n) {
        unsigned u = mr_str_at(o, n);
        if (u) {
            mr_flush();
            beg("muireg", "1", numx(o), 0);
            if (mr_safe(mr1 + o, u)) {
                out(" str ");
                put_w((const WCHAR *)(mr1 + o), u);
            } else {
                out(" str-masked");
                kd("units", u);
            }
            nl();
            o += 2 * u + 2;
            continue;
        }
        if (!(o & 3) && o + 4 <= n && !pr16_(mr1, o) && mr_str_at(o + 2, n)) {
            mr_run(1, o, 2); /* a NUL unit before a text at o + 2 */
            o += 2;
        } else if (!(o & 3) && o + 4 <= n) {
            unsigned v = pr16_(mr1, o) | pr16_(mr1, o + 2) << 16;
            if (!v)
                mr_run(1, o, 4);
            else if (v < 0x10000) {
                mr_flush();
                beg("muireg", "1", numx(o), 0);
                kh("dw", v);
                nl();
            } else
                mr_run(2, o, 4);
            o += 4;
        } else {
            mr_run(pr16_(mr1, o) ? 2 : 1, o, 2);
            o += 2;
        }
    }
    if (o < n)
        mr_run(2, o, n - o);
    mr_flush();
}

// ------------------------------------------------------------ rtlset

static void rs_line(const char *step, DWORD exc, ULONG_PTR r, ULONG num, int has_snap, ULONG_PTR snap) {
    beg("rtlset", step, 0, 0);
    put_ret(exc, r);
    kd("e", g6_err);
    kd("num", num);
    if (has_snap)
        out(!snap ? " snap=zero" : snap == SENTP ? " snap=sentinel" : " snap=set");
    nl();
}

static void rs_k32(const char *step, setpref_fn f, DWORD flags, const WCHAR *list) {
    ULONG num = SENT;
    SetLastError(0);
    BOOL r = f(flags, list, &num);
    beg("rtlset", step, 0, 0);
    kd("r", r);
    kd("e", GetLastError());
    kd("num", num);
    nl();
}

static void rs_byindex(g6_fn f, const char *list) {
    static const char *const vk[3] = {"a", "b", "c"};
    for (unsigned v = 0; v < 3; v++)
        for (unsigned i = 0; i < 4; i++) {
            ULONG_PTR lid = SENTP, cnt = SENTP;
            DWORD exc = 0;
            ULONG_PTR r;
            if (v == 0)
                r = g6(f, &exc, i, (ULONG_PTR)&lid, 0, 0);
            else if (v == 1)
                r = g6(f, &exc, 0, i, (ULONG_PTR)&lid, 0);
            else
                r = g6(f, &exc, 0, i, (ULONG_PTR)&lid, (ULONG_PTR)&cnt);
            char k[48];
            const char *pre = "guess-byindex-";
            unsigned n = 0;
            while (pre[n])
                k[n] = pre[n], n++;
            k[n++] = vk[v][0];
            k[n++] = '-';
            for (const char *s = list; *s; s++)
                k[n++] = *s;
            k[n++] = '-';
            k[n++] = (char)('0' + i);
            k[n] = 0;
            beg("rtlset", k, 0, 0);
            put_ret(exc, r);
            put_slot("langid", lid);
            if (v == 2)
                put_slot("count", cnt);
            nl();
        }
}

static void family_rtlset(void) {
    g6_fn st_ = (g6_fn)(void *)get(nt_, "RtlSetThreadPreferredUILanguages");
    g6_fn st2 = (g6_fn)(void *)get(nt_, "RtlSetThreadPreferredUILanguages2");
    g6_fn rst = (g6_fn)(void *)get(nt_, "RtlRestoreThreadPreferredUILanguages");
    g6_fn sp = (g6_fn)(void *)get(nt_, "RtlSetProcessPreferredUILanguages");
    g6_fn bi = (g6_fn)(void *)get(nt_, "RtlGetThreadLangIdByIndex");
    state_in("rtlset", "initial");
    if (st_) {
        ULONG num = SENT;
        DWORD exc = 0;
        ULONG_PTR r = g6(st_, &exc, MUI_LANGUAGE_NAME, (ULONG_PTR)L"it-IT\0de-DE\0", (ULONG_PTR)&num, 0);
        rs_line("guess-setthread-it-de", exc, r, num, 0, 0);
        state_in("rtlset", "guess-setthread-it-de");
        num = SENT;
        r = g6(st_, &exc, MUI_LANGUAGE_NAME, 0, (ULONG_PTR)&num, 0);
        rs_line("guess-setthread-null", exc, r, num, 0, 0);
        state_in("rtlset", "guess-setthread-null");
    }
    if (st2 && g_setthread) {
        rs_k32("pre2", g_setthread, MUI_LANGUAGE_NAME, L"de-DE\0");
        ULONG num = SENT;
        ULONG_PTR snap = SENTP;
        DWORD exc = 0;
        ULONG_PTR r = g6(st2, &exc, MUI_LANGUAGE_NAME, (ULONG_PTR)L"fr-FR\0", (ULONG_PTR)&num, (ULONG_PTR)&snap);
        rs_line("guess-setthread2-fr", exc, r, num, 1, snap);
        state_in("rtlset", "guess-setthread2-fr");
        if (rst && snap && snap != SENTP && !exc) {
            r = g6(rst, &exc, snap, 0, 0, 0);
            beg("rtlset", "guess-restore", 0, 0);
            put_ret(exc, r);
            kd("e", g6_err);
            nl();
            state_in("rtlset", "guess-restore");
        }
        rs_k32("clear2", g_setthread, MUI_LANGUAGE_NAME, 0);
    }
    if (sp) {
        ULONG num = SENT;
        DWORD exc = 0;
        ULONG_PTR r = g6(sp, &exc, MUI_LANGUAGE_NAME, (ULONG_PTR)L"de-DE\0", (ULONG_PTR)&num, 0);
        rs_line("guess-setprocess-de", exc, r, num, 0, 0);
        state_in("rtlset", "guess-setprocess-de");
        num = SENT;
        r = g6(sp, &exc, MUI_LANGUAGE_NAME, 0, (ULONG_PTR)&num, 0);
        rs_line("guess-setprocess-null", exc, r, num, 0, 0);
        state_in("rtlset", "guess-setprocess-null");
        if (g_setproc)
            rs_k32("proc-reset", g_setproc, MUI_LANGUAGE_NAME, 0);
    }
    if (bi) {
        rs_byindex(bi, "default");
        if (g_setthread) {
            rs_k32("pre-byindex", g_setthread, MUI_LANGUAGE_NAME, L"it-IT\0de-DE\0");
            rs_byindex(bi, "it-de");
            rs_k32("clear-byindex", g_setthread, MUI_LANGUAGE_NAME, 0);
        }
    }
}

// ------------------------------------------------------------ comctl

typedef LANGID(WINAPI *getmui_fn)(void);
typedef void(WINAPI *initmui_fn)(LANGID);

static void cc_get(const char *step, getmui_fn g) {
    beg("comctl", step, 0, 0);
    DWORD exc = 0;
    LANGID l = 0;
    __try {
        l = g();
    } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    if (exc) {
        out(" exc:");
        hex(exc);
    } else
        kh("lang", l);
    if (g_tui)
        kh("tui", g_tui());
    nl();
}

static void cc_init(const char *step, initmui_fn f, LANGID l) {
    DWORD exc = 0;
    SetLastError(0);
    __try {
        f(l);
    } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    beg("comctl", step, 0, 0);
    if (exc) {
        out(" exc:");
        hex(exc);
    } else
        out(" returned");
    kd("e", GetLastError());
    nl();
}

static void family_comctl(void) {
    SetLastError(0);
    HMODULE cc = LoadLibraryW(L"comctl32.dll");
    beg("comctl", "load", 0, 0);
    out(cc ? " ok" : " null");
    kd("e", GetLastError());
    nl();
    if (!cc)
        return;
    getmui_fn g = (getmui_fn)(void *)get(cc, "GetMUILanguage");
    initmui_fn in = (initmui_fn)(void *)get(cc, "InitMUILanguage");
    beg("comctl", "ordinals", 0, 0);
    FARPROC o38 = GetProcAddress(cc, (LPCSTR)(ULONG_PTR)38), o84 = GetProcAddress(cc, (LPCSTR)(ULONG_PTR)84);
    out(!g ? " 38=noname" : o38 == (FARPROC)(void *)g ? " 38=GetMUILanguage" : " 38=other");
    out(!in ? " 84=noname" : o84 == (FARPROC)(void *)in ? " 84=InitMUILanguage" : " 84=other");
    nl();
    if (!g)
        return;
    cc_get("initial", g);
    if (!in)
        return;
    cc_init("init-0x410", in, 0x410);
    cc_get("after-0x410", g);
    cc_init("init-0", in, 0);
    cc_get("after-0", g);
}

// ------------------------------------------------------------ private

/// What a resource-cache change could show: kernelbase's message table
/// (an RT_MESSAGETABLE that lives in its en-US satellite) and RT_MUI, and
/// the thread's merged list, as one hash.
static unsigned long long pv_observe(void) {
    unsigned long long h = 0xcbf29ce484222325ull;
    static const ULONG_PTR types[2] = {11, (ULONG_PTR)L"MUI"};
    for (unsigned i = 0; i < 2; i++) {
        SetLastError(0);
        HRSRC r = kb_ ? FindResourceExW(kb_, (LPCWSTR)types[i], MAKEINTRESOURCEW(1), 0) : 0;
        DWORD v[2] = {r ? SizeofResource(kb_, r) : 0, r ? 0 : GetLastError()};
        const unsigned char *d = r ? (const unsigned char *)LockResource(LoadResource(kb_, r)) : 0;
        h = (h ^ fnv((const unsigned char *)v, sizeof v)) * 0x100000001b3ull;
        if (d)
            h = (h ^ fnv(d, v[0] < 64 ? v[0] : 64)) * 0x100000001b3ull;
    }
    if (g_thread) {
        ULONG num = 0, cch = 256;
        WCHAR b[256];
        fillw(b, 256);
        BOOL r = g_thread(MUI_LANGUAGE_NAME | MUI_UI_FALLBACK, &num, b, &cch);
        h = (h ^ fnv((const unsigned char *)b, r && cch <= 256 ? 2 * cch : 0)) * 0x100000001b3ull;
    }
    return h;
}

static void family_private(void) {
    // RtlpGetSystemDefaultUILanguage(LANGID *, PLCID): r1 passed the LANGID
    // by value as phnt declares it and got STATUS_INVALID_PARAMETER.
    g6_fn ps = (g6_fn)(void *)get(nt_, "RtlpGetSystemDefaultUILanguage");
    if (ps) {
        ULONG_PTR lang = SENTP, lcid = SENTP;
        DWORD exc = 0;
        ULONG_PTR r = g6(ps, &exc, (ULONG_PTR)&lang, (ULONG_PTR)&lcid, 0, 0);
        beg("private", "guess-RtlpGetSystemDefaultUILanguage-ptr-ptr", 0, 0);
        put_ret(exc, r);
        put_slot("lang", lang);
        put_slot("lcid", lcid);
        nl();
        lang = SENTP;
        r = g6(ps, &exc, (ULONG_PTR)&lang, 0, 0, 0);
        beg("private", "guess-RtlpGetSystemDefaultUILanguage-ptr-null", 0, 0);
        put_ret(exc, r);
        put_slot("lang", lang);
        nl();
    }
    // LdrRscIsTypeExist: (module or RT_MUI configuration, type, ...).
    g6_fn te = (g6_fn)(void *)get(nt_, "LdrRscIsTypeExist");
    if (te && kb_) {
        HRSRC rc = FindResourceW(kb_, MAKEINTRESOURCEW(1), L"MUI");
        ULONG_PTR cfg = rc ? (ULONG_PTR)LockResource(LoadResource(kb_, rc)) : 0;
        static const ULONG_PTR types[6] = {11, 16, 6, (ULONG_PTR)L"MUI", (ULONG_PTR)L"MOFDATA", (ULONG_PTR)L"M9ABSENT"};
        static const char *const tk[6] = {"11", "16", "6", "MUI", "MOFDATA", "M9ABSENT"};
        static const char *const vk[5] = {"mod-type", "mod-type-out", "mod-type-0-out", "cfg-type", "cfg-type-out"};
        unsigned long long before = pv_observe();
        for (unsigned v = 0; v < 5; v++)
            for (unsigned t = 0; t < 6; t++) {
                ULONG_PTR o = SENTP;
                ULONG_PTR first = v < 3 ? (ULONG_PTR)kb_ : cfg;
                DWORD exc = 0;
                ULONG_PTR r;
                if (v == 0 || v == 3)
                    r = g6(te, &exc, first, types[t], 0, 0);
                else if (v == 1 || v == 4)
                    r = g6(te, &exc, first, types[t], (ULONG_PTR)&o, 0);
                else
                    r = g6(te, &exc, first, types[t], 0, (ULONG_PTR)&o);
                beg("private", "guess-LdrRscIsTypeExist", vk[v], tk[t]);
                if (v >= 3 && !cfg) {
                    out(" nocfg");
                    nl();
                    continue;
                }
                put_ret(exc, r);
                if (v == 1 || v == 2 || v == 4)
                    put_slot("out", o);
                nl();
            }
        beg("private", "LdrRscIsTypeExist-observable", 0, 0);
        out(pv_observe() == before ? " changed=no" : " changed=yes");
        nl();
    }
    // LdrSetMUICacheType(ULONG): last, as it may change how the loader
    // caches satellites for the rest of the process.
    g6_fn ct = (g6_fn)(void *)get(nt_, "LdrSetMUICacheType");
    if (ct) {
        static const ULONG_PTR vals[2] = {1, 0};
        for (unsigned i = 0; i < 2; i++) {
            unsigned long long before = pv_observe();
            DWORD exc = 0;
            ULONG_PTR r = g6(ct, &exc, vals[i], 0, 0, 0);
            beg("private", "guess-LdrSetMUICacheType", vals[i] ? "1" : "0", 0);
            put_ret(exc, r);
            kd("e", g6_err);
            out(pv_observe() == before ? " changed=no" : " changed=yes");
            nl();
        }
    }
}

// ------------------------------------------------------------ entry

void entry(void) {
    tr_init();
    k32_ = GetModuleHandleW(L"kernel32.dll");
    kb_ = GetModuleHandleW(L"kernelbase.dll");
    nt_ = GetModuleHandleW(L"ntdll.dll");
    g_thread = (getpref_fn)(void *)get(k32_, "GetThreadPreferredUILanguages");
    g_process = (getpref_fn)(void *)get(k32_, "GetProcessPreferredUILanguages");
    g_user = (getpref_fn)(void *)get(k32_, "GetUserPreferredUILanguages");
    g_setthread = (setpref_fn)(void *)get(k32_, "SetThreadPreferredUILanguages");
    g_setproc = (setpref_fn)(void *)get(k32_, "SetProcessPreferredUILanguages");
    g_set2 = (setpref2_fn)(void *)get(kb_, "SetThreadPreferredUILanguages2");
    g_restore = (restore_fn)(void *)get(kb_, "RestoreThreadPreferredUILanguages");
    g_tui = (langid_fn)(void *)get(k32_, "GetThreadUILanguage");
    g_settui = (setui_fn)(void *)get(k32_, "SetThreadUILanguage");
    g_cleanup = (cleanup_fn)(void *)get(nt_, "RtlCleanUpTEBLangLists");
    if (fam("exports", family_exports) && fam("registry", family_registry) && fam("query", family_query) &&
        fam("nt", family_nt) && fam("info", family_info) && fam("teb", family_teb) && fam("set", family_set) &&
        // Probe r2's families (D667 item 7), after r1's.
        fam("muireg", family_muireg) && fam("rtlset", family_rtlset) && fam("comctl", family_comctl) &&
        fam("private", family_private))
        out("observe done\n");
    if (g_setproc) {
        ULONG n = 0;
        g_setproc(MUI_LANGUAGE_NAME, 0, &n);
    }
    ExitProcess(0);
}
