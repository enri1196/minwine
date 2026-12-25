// level: crt
// cflags: -D_WIN32_WINNT=0x0A00 -DPSAPI_VERSION=2
//
// Observation only (M11, D1115 to D1118): what Windows answers where those
// decisions infer. It checks nothing and exits 0. No addresses, pids, paths
// or counts of the machine. A message text is never printed, only its
// length and how it ends: minwine's texts come from Microsoft's
// documentation and are not corrected from Windows (D1115).
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>
// After windows.h.
#include <psapi.h>
#include <winternl.h>

#define PAGE 4096

static void print(const WCHAR *w, int n) {
    printf(" \"");
    for (int i = 0; i < n; i++)
        if (w[i] >= 0x20 && w[i] < 0x7f)
            printf("%c", w[i]);
        else
            printf("<%x>", w[i]);
    printf("\"");
}

static void line(const char *what, long long r) {
    DWORD e = GetLastError();
    printf("%s: %lld error %lu\n", what, r, e);
    SetLastError(0);
}

// ------------------------------------------------------------ messages

static void message(DWORD flags, HMODULE m, DWORD id, DWORD lang) {
    WCHAR w[2048];
    SetLastError(0);
    DWORD n = FormatMessageW(flags | FORMAT_MESSAGE_IGNORE_INSERTS, m, id, lang, w, 2048, NULL);
    DWORD e = GetLastError();
    printf("message flags %lx module %d id %lx lang %lx: %lu error %lu", flags, m != NULL, id, lang, n, e);
    if (n >= 3)
        printf(" ends %x %x %x", w[n - 3], w[n - 2], w[n - 1]);
    printf("\n");
}

static void messages(void) {
    static const DWORD ids[] = {0, 1, 2, 5, 87, 122, 183, 317, 1223, 15841, 0x80004005, 0x80070005, 0x80280087, 0xC0000005, 0x7FFFFFF0};
    static const DWORD langs[] = {0, 0x400, 0x409, 0x9, 0x809, 0x410, 0x7F, 0xFFFF, 0x800, 0xC00, 0xC09, 0x10, 0x7, 0x3FF, 0x3333, 0x10409,
        // Why 0x10 is ERROR_MUI_FILE_NOT_LOADED and 0x7 and 0x9 are not, and
        // where the languages end (D1262).
        0x1, 0x4, 0xA, 0xB, 0xC, 0xF, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x18, 0x19, 0x20, 0x407, 0x40C, 0x810, 0x93, 0x94, 0xFF, 0x100, 0x200, 0x493, 0x494};
    for (int i = 0; i < (int)(sizeof ids / sizeof *ids); i++)
        message(FORMAT_MESSAGE_FROM_SYSTEM, NULL, ids[i], 0);
    for (int i = 0; i < (int)(sizeof langs / sizeof *langs); i++)
        message(FORMAT_MESSAGE_FROM_SYSTEM, NULL, 5, langs[i]);
    HMODULE nt = GetModuleHandleW(L"ntdll.dll"), own = GetModuleHandleW(NULL);
    message(FORMAT_MESSAGE_FROM_HMODULE, own, 5, 0);
    message(FORMAT_MESSAGE_FROM_HMODULE, NULL, 5, 0);
    message(FORMAT_MESSAGE_FROM_HMODULE, nt, 0xC0000005, 0);
    message(FORMAT_MESSAGE_FROM_HMODULE, nt, 0x7FFFFFF0, 0);
    message(FORMAT_MESSAGE_FROM_HMODULE, nt, 0xC0000005, 0x410);
    message(FORMAT_MESSAGE_FROM_HMODULE | FORMAT_MESSAGE_FROM_SYSTEM, nt, 5, 0);
    // FROM_STRING beside another source; a NULL string would tell too.
    WCHAR w[64];
    SetLastError(0);
    DWORD n = FormatMessageW(FORMAT_MESSAGE_FROM_STRING | FORMAT_MESSAGE_FROM_SYSTEM, L"own %%", 5, 0, w, 64, NULL);
    printf("message string and system: %lu error %lu own %d\n", n, GetLastError(), n == 5 && !memcmp(w, L"own %", 10));
}

// ------------------------------------------------------------ Unicode

static void normalize(const char *what, NORM_FORM f, const WCHAR *s, int n) {
    WCHAR w[128];
    SetLastError(0);
    int want = NormalizeString(f, s, n, NULL, 0);
    DWORD e = GetLastError();
    SetLastError(0);
    int r = NormalizeString(f, s, n, w, 128);
    printf("normalize %s form %d: estimate %d error %lu, result %d error %lu", what, f, want, e, r, GetLastError());
    if (r > 0)
        print(w, r);
    SetLastError(0);
    BOOL is = IsNormalizedString(f, s, n);
    printf(", is %d error %lu\n", is, GetLastError());
}

static void normalizing(void) {
    static const int forms[] = {NormalizationC, NormalizationD, NormalizationKC, NormalizationKD};
    for (int i = 0; i < 4; i++) {
        normalize("e acute", forms[i], L"\u00e9", 1);
        normalize("e and acute", forms[i], L"e\u0301", 2);
        normalize("ligature fi", forms[i], L"\ufb01", 1);
        normalize("lone surrogate", forms[i], L"ab\xd800" L"c", 4);
        normalize("fffe", forms[i], L"ab\xfffe", 3);
        normalize("ffff", forms[i], L"ab\xffff", 3);
        // One mapping each from Unicode 3.2, 4.1, 5.2, 6.1, 13, 14, 15, 16.
        normalize("u2adc", forms[i], L"\u2adc", 1);
        normalize("ufa70", forms[i], L"\ufa70", 1);
        normalize("u1109a", forms[i], L"\xd804\xdc9a", 2);
        normalize("ua7f8", forms[i], L"\ua7f8", 1);
        normalize("u11938", forms[i], L"\xd806\xdd38", 2);
        normalize("u10780", forms[i], L"\xd801\xdf81", 2);
        normalize("u1e030", forms[i], L"\xd838\xdc30", 2);
        normalize("u105c9", forms[i], L"\xd801\xddc9", 2);
        normalize("empty", forms[i], L"", 0);
        normalize("terminated", forms[i], L"\u00e9", -1);
        // Other text that is not Unicode, and where it is noticed.
        normalize("low surrogate", forms[i], L"ab\xdc00" L"c", 4);
        normalize("high surrogate at the end", forms[i], L"ab\xd800", 3);
        normalize("two high surrogates", forms[i], L"ab\xd800\xd800\xdc00", 5);
        normalize("fdd0", forms[i], L"ab\xfdd0", 3);
        normalize("1fffe", forms[i], L"ab\xd83f\xdffe", 4);
        normalize("fdef", forms[i], L"ab\xfdef", 3);
        normalize("fdf0", forms[i], L"ab\xfdf0", 3);
        normalize("10ffff", forms[i], L"ab\xdbff\xdfff", 4);
        // Normalization data between Unicode 6.1 and 13: no character of
        // 7.0 to 12.0 but these has a mapping.
        normalize("ua69c", forms[i], L"\ua69c", 1);
        normalize("uab5c", forms[i], L"\uab5c", 1);
        normalize("u32ff", forms[i], L"\u32ff", 1);
        // Estimates of longer text.
        static const int counts[] = {3, 4, 5, 21, 22, 40, 57, 64, 65, 100, 1000};
        static WCHAR letters[1000];
        wmemset(letters, L'a', 1000);
        printf("normalize lengths form %d:", forms[i]);
        for (int k = 0; k < 11; k++)
            printf(" %d=%d", counts[k], NormalizeString(forms[i], letters, counts[k], NULL, 0));
        printf("\n");
        WCHAR small[16];
        wmemset(letters, L'\u00e9', 1000);
        printf("normalize retries form %d:", forms[i]);
        for (int k = 0; k < 5; k++)
            printf(" %d=%d", counts[k], NormalizeString(forms[i], letters, counts[k], small, 2));
        printf("\n");
        // A rest of over 64 units, and text that needs more than its estimate.
        printf("normalize more retries form %d:", forms[i]);
        for (int k = 7; k < 11; k++)
            printf(" %d=%d", counts[k], NormalizeString(forms[i], letters, counts[k], small, 2));
        printf(" estimates");
        for (int k = 7; k < 11; k++)
            printf(" %d=%d", counts[k], NormalizeString(forms[i], letters, counts[k], NULL, 0));
        printf("\n");
    }
    WCHAR w[2];
    SetLastError(0);
    line("normalize too small", NormalizeString(NormalizationD, L"\u00e9\u00e9", 2, w, 2));
    line("normalize bad form", NormalizeString(0x77, L"a", 1, w, 2));
}

static void idn(const char *what, DWORD flags, const WCHAR *s, int n) {
    static const char *const names[] = {"ascii", "nameprep", "unicode"};
    int (WINAPI *const calls[])(DWORD, LPCWSTR, int, LPWSTR, int) = {IdnToAscii, IdnToNameprepUnicode, IdnToUnicode};
    for (int i = 0; i < 3; i++) {
        WCHAR w[600];
        SetLastError(0);
        int size = calls[i](flags, s, n, NULL, 0);
        SetLastError(0);
        int r = calls[i](flags, s, n, w, 600);
        printf("idn %s %s flags %lx: size %d, %d error %lu", names[i], what, flags, size, r, GetLastError());
        if (r > 0 && r < 80)
            print(w, r);
        printf("\n");
    }
}

static void domains(void) {
    static WCHAR label63[64], label64[65], name255[260];
    wmemset(label63, L'a', 63);
    wmemset(label64, L'a', 64);
    for (int i = 0; i < 259; i++)
        name255[i] = i % 50 == 49 ? L'.' : L'a';
    for (DWORD f = 0; f <= 0xC; f += 4) {
        idn("sharp s", f, L"stra\u00dfe.de", -1);
        idn("umlaut", f, L"b\u00fccher.example", -1);
        idn("encoded", f, L"xn--bcher-kva.example", -1);
        idn("bad encoded", f, L"xn--\u00fc.example", -1);
        idn("address", f, L"b\u00fccher@b\u00fccher.example", -1);
    }
    idn("underscore", 0, L"a_b.example", -1);
    idn("underscore", IDN_USE_STD3_ASCII_RULES, L"a_b.example", -1);
    idn("leading hyphen", IDN_USE_STD3_ASCII_RULES, L"-a.example", -1);
    idn("unassigned", 0, L"\u0221.example", -1);
    idn("unassigned", IDN_ALLOW_UNASSIGNED, L"\u0221.example", -1);
    idn("empty label", 0, L"a..b", -1);
    idn("final dot", 0, L"a.b.", -1);
    idn("ideographic dot", 0, L"a\u3002b", -1);
    idn("label of 63", 0, label63, 63);
    idn("label of 64", 0, label64, 64);
    static const int lengths[] = {253, 254, 255, 256};
    for (int i = 0; i < 4; i++)
        idn(i == 0 ? "name of 253" : i == 1 ? "name of 254" : i == 2 ? "name of 255" : "name of 256", 0, name255, lengths[i]);
    idn("bad flags", 0x100, L"a", -1);
    idn("coded address", IDN_EMAIL_ADDRESS, L"xl--bcher-kva@xn--bcher-kva.example", -1);
    idn("two at signs", IDN_EMAIL_ADDRESS, L"b\u00fc@c@d\u00fc.example", -1);
    idn("address without a local part", IDN_EMAIL_ADDRESS, L"@a.example", -1);
    idn("address without a domain", IDN_EMAIL_ADDRESS, L"a@", -1);
    idn("address with a space", IDN_EMAIL_ADDRESS, L"a b@c", -1);
    idn("address with a tab", IDN_EMAIL_ADDRESS, L"a\tb@c", -1);
    idn("address with a space in the domain", IDN_EMAIL_ADDRESS, L"a@b c", -1);
    idn("noncharacter fdd0", 0, L"\ufdd0.example", -1);
    idn("noncharacter fffe", 0, L"\ufffe.example", -1);
    // Newer than Unicode 3.2 with a capital in their normalized form.
    idn("modifier capital", 0, L"\u1d2c\u1d2e.example", -1);
    idn("squared capital", 0, L"\U0001f130.example", -1);
    idn("capital of 5.0", 0, L"\u2c60.example", -1);
    idn("local part of 64", IDN_EMAIL_ADDRESS, label64, 64);
    idn("never assigned", 0, L"\u0378.example", -1);
    idn("assigned in 6.1", 0, L"\ua7f8.example", -1);
    idn("assigned in 14", 0, L"\u061d.example", -1);
}

// ------------------------------------------------------------ folding, searches

static void folding(void) {
    // A digit of each kind, and letters that join two.
    static const WCHAR digits[] = L"\u00b2\u00bc\u0663\u0967\u2074\u2083\u2460\u2473\u2488\u2776\u2474\u247c\u2490\u24ea\u24f5\u3007\u3021\u4e00\uff15";
    static const WCHAR letters[] = L"\u00e6\u00c6\u00df\u0132\u0133\u0152\u0153\u01c4\u01c5\u01c6\u01c7\u01cb\u01f1\u01e2\u01e3\u01fc\u01fd\u0238\u0239\u05f0\u05f1\u05f2\ua733\ufb00\ufb01\ufb03\ufb05\ufb06\ufb13\ufb17\ufdf2";
    static const DWORD flags[] = {MAP_FOLDCZONE, MAP_FOLDDIGITS, MAP_EXPAND_LIGATURES, MAP_PRECOMPOSED, MAP_COMPOSITE};
    for (int f = 0; f < 5; f++)
        for (int set = 0; set < 2; set++)
            for (const WCHAR *p = set ? letters : digits; *p; p++) {
                WCHAR w[32];
                SetLastError(0);
                int n = FoldStringW(flags[f], p, 1, w, 32);
                printf("fold %lx %x: %d error %lu", flags[f], *p, n, GetLastError());
                if (n > 0)
                    print(w, n);
                printf("\n");
            }
    SetLastError(0);
    line("fold size", FoldStringW(MAP_COMPOSITE, L"\u00e9\u01d5", 2, NULL, 0));
}

static void find(const char *what, DWORD flags, const WCHAR *text, const WCHAR *value) {
    int len = -7;
    SetLastError(0);
    int at = FindNLSStringEx(L"en-US", flags, text, -1, value, -1, &len, NULL, NULL, 0);
    printf("find %s flags %lx: %d length %d error %lu\n", what, flags, at, len, GetLastError());
}

static void searches(void) {
    static const DWORD from[] = {0, FIND_FROMSTART, FIND_FROMEND, FIND_STARTSWITH, FIND_ENDSWITH};
    for (int i = 0; i < 5; i++) {
        find("soft hyphen in the text", from[i], L"ani\u00admal", L"m");
        find("soft hyphen after", from[i], L"am\u00ad", L"m");
        find("soft hyphen before", from[i], L"\u00adma", L"m");
        find("only a soft hyphen", from[i], L"abc", L"\u00ad");
        find("a mark follows", from[i], L"xe\u0301", L"e");
        find("marks ignored", from[i] | NORM_IGNORENONSPACE, L"xe\u0301\u0301y", L"e");
        find("symbols ignored", from[i] | NORM_IGNORESYMBOLS, L"--a--", L"a");
        find("empty value", from[i], L"abc", L"");
        find("empty text", from[i], L"", L"a");
        SetLastError(0);
        printf("ordinal flags %lx:", from[i]);
        printf(" %d", FindStringOrdinal(from[i], L"abcabc", 6, L"bc", 2, FALSE));
        printf(" %d", FindStringOrdinal(from[i], L"abcabc", 6, L"", 0, FALSE));
        printf(" %d", FindStringOrdinal(from[i], L"", 0, L"", 0, FALSE));
        printf(" error %lu\n", GetLastError());
    }
    static const LCID ids[] = {0, 0x400, 0x800, 0x7F, 0x9, 0x409, 0x809, 0x10, 0x410, 0xC00, 0x1000, 0x1400, 0x4, 0x7C04, 0x1A, 0x14, 0xFFFF, 0xA, 0x16, 0x7, 0x3C, 0x7C1A, 0x7814, 0x5F, 0x3FF, 0x1007F};
    for (int i = 0; i < (int)(sizeof ids / sizeof *ids); i++)
        printf("default locale of %lx: %lx\n", ids[i], ConvertDefaultLocale(ids[i]));
}

// ------------------------------------------------------------ process status

static void working_set_page(const char *what, void *p) {
    PSAPI_WORKING_SET_EX_INFORMATION x = {p, {0}};
    SetLastError(0);
    BOOL ok = QueryWorkingSetEx(GetCurrentProcess(), &x, sizeof x);
    PSAPI_WORKING_SET_EX_BLOCK b = x.VirtualAttributes;
    printf("page %s: %d error %lu valid %d shared %d protection %x locked %d large %d", what, ok, GetLastError(), (int)b.Valid,
           (int)b.Shared, (unsigned)b.Win32Protection, (int)b.Locked, (int)b.LargePage);
    if (b.Valid)
        printf(" count %s", b.ShareCount == 0 ? "0" : b.ShareCount == 1 ? "1" : "more");
    printf("\n");
}

static void mapped_name(const char *what, void *p) {
    WCHAR w[512];
    SetLastError(0);
    DWORD n = GetMappedFileNameW(GetCurrentProcess(), p, w, 512);
    printf("mapped name of %s: %d error %lu device %d\n", what, n != 0, GetLastError(), n > 8 && !wcsncmp(w, L"\\Device\\", 8));
}

static void process_status(void) {
    char *p = VirtualAlloc(NULL, 4 * PAGE, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    p[0] = p[PAGE] = p[2 * PAGE] = 1;
    working_set_page("private written", p);
    VirtualProtect(p + PAGE, PAGE, PAGE_NOACCESS, &old);
    working_set_page("no access", p + PAGE);
    VirtualLock(p + 2 * PAGE, PAGE);
    working_set_page("locked", p + 2 * PAGE);
    working_set_page("never touched", p + 3 * PAGE);
    HMODULE own = GetModuleHandleW(NULL), nt = GetModuleHandleW(L"ntdll.dll");
    volatile char *header = (volatile char *)own;
    (void)*header;
    working_set_page("own image header", own);
    working_set_page("ntdll header", nt);
    HANDLE section = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, PAGE, NULL);
    char *v = MapViewOfFile(section, FILE_MAP_WRITE, 0, 0, 0), *v2 = MapViewOfFile(section, FILE_MAP_WRITE, 0, 0, 0);
    v[0] = v2[0] = 1;
    working_set_page("pagefile section, two views", v);
    mapped_name("private memory", p);
    mapped_name("a pagefile section", v);
    mapped_name("the program", own);
    mapped_name("free memory", (void *)0x10000);
    mapped_name("NULL", NULL);

    PSAPI_WORKING_SET_EX_INFORMATION x[2] = {{p, {0}}, {p, {0}}};
    static const DWORD sizes[] = {0, 1, 8, 15, 16, 17, 24, 31, 32};
    for (int i = 0; i < 9; i++) {
        SetLastError(0);
        BOOL ok = QueryWorkingSetEx(GetCurrentProcess(), x, sizes[i]);
        printf("working set ex of %lu bytes: %d error %lu\n", sizes[i], ok, GetLastError());
    }
    ULONG_PTR two[2] = {0};
    line("working set of 0 bytes", QueryWorkingSet(GetCurrentProcess(), two, 0));
    line("working set of 8 bytes", QueryWorkingSet(GetCurrentProcess(), two, 8));
    HANDLE limited = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, GetCurrentProcessId());
    line("empty working set, limited handle", EmptyWorkingSet(limited));
    line("empty working set", EmptyWorkingSet(GetCurrentProcess()));
    line("watch, limited handle", InitializeProcessForWsWatch(limited));
    PSAPI_WS_WATCH_INFORMATION one[2];
    line("changes before the watch", GetWsChanges(GetCurrentProcess(), one, sizeof one));
    line("watch", InitializeProcessForWsWatch(GetCurrentProcess()));
    line("watch again", InitializeProcessForWsWatch(GetCurrentProcess()));
    line("changes, small buffer", GetWsChanges(GetCurrentProcess(), one, 8));
    line("changes", GetWsChanges(GetCurrentProcess(), one, sizeof one));
    PSAPI_WS_WATCH_INFORMATION_EX wide[2];
    DWORD bytes = sizeof wide;
    // llvm-mingw declares the last parameter as a DWORD; Learn, a pointer.
    typedef BOOL(WINAPI * changes_ex)(HANDLE, PSAPI_WS_WATCH_INFORMATION_EX *, DWORD *);
    changes_ex ex = (changes_ex)(void *)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "K32GetWsChangesEx");
    SetLastError(0);
    line("changes ex", ex(GetCurrentProcess(), wide, &bytes));
    line("changes ex count is whole entries", bytes % sizeof *wide == 0);
    WCHAR w[64];
    line("driver name of NULL", GetDeviceDriverBaseNameW(NULL, w, 64));
    line("driver name of a bad address", GetDeviceDriverBaseNameW((void *)0x1230000, w, 64));
    line("driver file of a bad address", GetDeviceDriverFileNameW((void *)0x1230000, w, 64));
    void *drivers[1] = {NULL};
    DWORD need = 0;
    BOOL ok = EnumDeviceDrivers(drivers, sizeof drivers, &need);
    printf("drivers: %d error %lu some %d shown %d\n", ok, GetLastError(), need != 0, drivers[0] != NULL);

    // The classes of NtQueryVirtualMemory that phnt names, with bad lengths.
    typedef NTSTATUS(NTAPI * query)(HANDLE, void *, int, void *, SIZE_T, SIZE_T *);
    query q = (query)(void *)GetProcAddress(nt, "NtQueryVirtualMemory");
    static char buffer[1024];
    static const int classes[] = {1, 2, 4};
    static const int lengths[] = {0, 8, 16, 17, 32};
    for (int c = 0; c < 3; c++)
        for (int i = 0; i < 5; i++) {
            SIZE_T got = 0;
            memset(buffer, 0, sizeof buffer);
            *(void **)buffer = own;
            NTSTATUS s = q(GetCurrentProcess(), own, classes[c], buffer, lengths[i], &got);
            printf("virtual memory class %d length %d: %08lx returned %d\n", classes[c], lengths[i], (unsigned long)s, got != 0);
        }
    SIZE_T got = 0;
    printf("virtual memory class 2 of private memory: %08lx\n",
           (unsigned long)q(GetCurrentProcess(), p, 2, buffer, sizeof buffer, &got));
}

int main(void) {
    messages();
    normalizing();
    domains();
    folding();
    searches();
    process_status();
    printf("done\n");
    return 0;
}
