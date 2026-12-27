// level: crt
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00 -Wno-format
// link: gdi32 user32 ole32 oleaut32 uuid advapi32
//
// Observation only (M11): what the first native run of the broad API packages
// left open (D1400 to D1404) and no conformance program prints. It checks
// nothing, and needs minwine-kern.ttf and minwine-test.ttf beside it.
//
//   address     which bytes RtlEthernetStringToAddress reads from other forms
//   element     the text RtlAppendPathElement makes
//   oem         RtlUnicodeStringToCountedOemString of text outside ASCII
//   sha         where A_SHA_CTX has its state and its count
//   priority    the priority a pool's new thread starts with
//   namespace   CreatePrivateNamespace with security descriptors
//   numbers     ucrtbase beside msvcrt: strtol, atoi and their kin, results of
//               comparisons, the class of a tab
//   digits      which characters of all are digits to wcstol, in both
//   lines       fgetws with a count of 0 and of -1, in both
//   calendars   the calendars of en-US; the order of GetStringScripts
//   widths      ABC widths past U+FFFF; GetCharWidthInfo beside the least of
//               each width
//   edges       Rectangle in both graphics modes
//   stock       what EnumObjects goes through
//   sets        property sets between 1 and 4 MB, PID_ILLEGAL as the first
//               identifier of a name
//   arrays      how long a byte array has to be to be a storage
//   missing     CoGetObject and MkParseDisplayName for a file that is not there
//   patterns    whether a user's own FileType pattern counts
//   blocks      the size of a movable block of 0 bytes
//   redim       SafeArrayRedim of arrays in the program's own memory
//   volumes     short buffers and paths that are no root (D1304); "C:" defined
//               once more as what it is already, and that taken back
//   expanded    GetExpandedName of a file that is not there
//   mailslots   the longest name, and a client's handle
//   streams     the order of BackupRead's streams, those of an empty file, and
//               BackupSeek within the offset of a sparse block
//   names       DnsHostnameToComputerName; GetComputerName without a size or a
//               buffer (D1305). Of the runner's own names only comparisons
//   dcb         what BuildCommDCB reads and leaves
//   binaries    GetBinaryType of headers made here
//   limits      WerRegisterMemoryBlock, WerRegisterFile and
//               RegisterApplicationRestart, all taken back
#define COBJMACROS
#include "m11_waves.h"
#include <errno.h>
#include <oleauto.h>
#include <sddl.h>
#include <winioctl.h>

typedef struct {
    USHORT Length, MaximumLength;
    void *Buffer;
} Counted;

// ---------------------------------------------------------------- ntdll

F(ULONG NTAPI, RtlEthernetStringToAddressA, (const char *, const char **, void *));
F(ULONG NTAPI, RtlAppendPathElement, (ULONG, void *, const Counted *));
F(ULONG NTAPI, RtlUnicodeStringToCountedOemString, (Counted *, const Counted *, BOOLEAN));
F(void NTAPI, A_SHAInit, (void *));
F(void NTAPI, A_SHAUpdate, (void *, const void *, ULONG));

static void address(void) {
    static const char *const texts[] = {"00:1B:63:84:45:E6", "00-1B-63:84-45-E6", "00-1B-63-84-45", "001B638445E6", "0-1-2-3-4-5", "00 1B 63 84 45 E6",
        "00:1B:63:84", "001B:6384:45E6", "00-1B-63-84-45-E6-07"};
    if (!HAS(nt, RtlEthernetStringToAddressA)) return;
    for (int i = 0; i < COUNT(texts); i++) {
        BYTE to[12];
        const char *end = NULL;
        memset(to, 0xEE, sizeof to);
        X(texts[i], pRtlEthernetStringToAddressA(texts[i], &end, to));
        printf(" after %d: ", end ? (int)(end - texts[i]) : -1);
        put_bytes(to, sizeof to);
        printf("\n");
    }
}

static void element(void) {
    static const struct {
        const WCHAR *path, *element;
    } q[] = {{L"C:", L"a"}, {L"C:", L"b\\"}, {L"C:\\", L"a"}, {L"a", L"b\\"}, {L"a", L"\\b"}, {L"a\\", L"\\b"}, {L"a", L""}, {L"", L"a"}, {L"", L"\\"}, {L"a/", L"b"}, {L"a", L"/b"}};
    if (!HAS(nt, RtlAppendPathElement)) return;
    for (int i = 0; i < COUNT(q); i++) {
        // An RTL_UNICODE_STRING_BUFFER on a buffer that is large enough.
        WCHAR room[64];
        struct {
            Counted text;
            void *buffer, *own;
            SIZE_T size, own_size;
            BYTE minimum[2];
        } s = {{(USHORT)(2 * wcslen(q[i].path)), sizeof room, room}, room, room, sizeof room, sizeof room, {0}};
        Counted e = {(USHORT)(2 * wcslen(q[i].element)), (USHORT)(2 * wcslen(q[i].element) + 2), (void *)q[i].element};
        memset(room, 0, sizeof room);
        wcscpy(room, q[i].path);
        put_w(q[i].path, -1), printf(" and "), put_w(q[i].element, -1);
        X("", pRtlAppendPathElement(0, &s, &e));
        printf(" ");
        if (s.text.Length <= sizeof room) put_w(s.text.Buffer, s.text.Length / 2);
        printf("\n");
    }
}

static void oem(void) {
    static const WCHAR *const texts[] = {L"abc", L"\xE9", L"\x416", L"a\x20AC z", L"\x3042"};
    if (!HAS(nt, RtlUnicodeStringToCountedOemString)) return;
    printf("OEM code page %u, ANSI %u\n", GetOEMCP(), GetACP());
    for (int i = 0; i < COUNT(texts); i++) {
        BYTE to[16];
        Counted from = {(USHORT)(2 * wcslen(texts[i])), (USHORT)(2 * wcslen(texts[i]) + 2), (void *)texts[i]}, d = {99, sizeof to, to};
        memset(to, 0xEE, sizeof to);
        put_w(texts[i], -1);
        X("", pRtlUnicodeStringToCountedOemString(&d, &from, FALSE));
        printf(" length %d: ", d.Length);
        put_bytes(to, sizeof to);
        printf("\n");
    }
}

static void sha(void) {
    BYTE c[256], text[70];
    if (!HAS(nt, A_SHAInit) || !HAS(nt, A_SHAUpdate)) return;
    memset(c, 0xEE, sizeof c);
    memset(text, 'a', sizeof text);
    for (int step = 0; step < 3; step++) {
        GUARD(step == 0 ? pA_SHAInit(c) : pA_SHAUpdate(c, text, step == 1 ? 3 : 64));
        printf("%s:%s", step == 0 ? "new" : step == 1 ? "3 bytes" : "67 bytes", raised ? " raised" : "");
        for (int i = 0; i < 160; i += 4) {
            DWORD w;
            memcpy(&w, c + i, 4);
            printf(" %lx", w);
        }
        printf("\n");
    }
}

static void CALLBACK pooled(PTP_CALLBACK_INSTANCE i, void *done) {
    BOOL no_boost = 9;
    (void)i;
    GetThreadPriorityBoost(GetCurrentThread(), &no_boost);
    printf("priority %d, no boost %d\n", GetThreadPriority(GetCurrentThread()), no_boost);
    SetEvent(done);
}
static void priority(void) {
    HANDLE done = CreateEventA(NULL, FALSE, FALSE, NULL);
    printf("the process's pool: ");
    if (TrySubmitThreadpoolCallback(pooled, done, NULL)) WaitForSingleObject(done, 5000);
    PTP_POOL pool = CreateThreadpool(NULL);
    TP_CALLBACK_ENVIRON e;
    InitializeThreadpoolEnvironment(&e);
    SetThreadpoolCallbackPool(&e, pool);
    for (int p = TP_CALLBACK_PRIORITY_HIGH; p <= TP_CALLBACK_PRIORITY_LOW; p++) {
        SetThreadpoolCallbackPriority(&e, p);
        printf("a pool of its own, callback priority %d: ", p);
        if (TrySubmitThreadpoolCallback(pooled, done, &e)) WaitForSingleObject(done, 5000);
    }
    SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS);
    PTP_POOL late = CreateThreadpool(NULL);
    SetThreadpoolCallbackPool(&e, late);
    printf("a pool in a process below normal: ");
    if (TrySubmitThreadpoolCallback(pooled, done, &e)) WaitForSingleObject(done, 5000);
}

static void name_space(void) {
    static const char *const sds[] = {NULL, "", "D:(A;;GA;;;WD)", "D:(A;;GA;;;OW)", "D:P(A;;0xF0003;;;WD)", "D:(A;;0x3;;;WD)", "O:BAD:(A;;GA;;;WD)", "D:(A;;GA;;;WD)S:(ML;;NW;;;LW)"};
    SID_IDENTIFIER_AUTHORITY world = {SECURITY_WORLD_SID_AUTHORITY};
    PSID sid = NULL;
    HANDLE b = CreateBoundaryDescriptorW(L"m11-waves-open", 0);
    AllocateAndInitializeSid(&world, 1, 0, 0, 0, 0, 0, 0, 0, 0, &sid);
    printf("boundary %d, its SID %d\n", b != NULL, AddSIDToBoundaryDescriptor(&b, sid));
    for (int i = 0; i < COUNT(sds); i++) {
        SECURITY_ATTRIBUTES a = {sizeof a, NULL, FALSE};
        WCHAR name[40];
        if (sds[i] && !ConvertStringSecurityDescriptorToSecurityDescriptorA(sds[i], SDDL_REVISION_1, &a.lpSecurityDescriptor, NULL)) {
            printf("%s: no descriptor, error %lu\n", sds[i], GetLastError());
            continue;
        }
        swprintf(name, 40, L"m11wavesopen%d", i);
        HANDLE h = NULL, again = NULL;
        printf("%s: ", sds[i] ? sds[i] : "no attributes");
        P("made", (h = CreatePrivateNamespaceW(sds[i] ? &a : NULL, b, name)) != NULL);
        printf(" ");
        P("opened", (again = OpenPrivateNamespaceW(b, name)) != NULL);
        printf("\n");
        if (again) ClosePrivateNamespace(again, 0);
        if (h) ClosePrivateNamespace(h, PRIVATE_NAMESPACE_FLAG_DESTROY);
    }
}

// ---------------------------------------------------------------- the two runtimes

typedef struct {
    const char *name;
    HMODULE m;
    int *(__cdecl *errnum)(void);
} Runtime;
static void __cdecl quiet(const wchar_t *a, const wchar_t *b, const wchar_t *c, unsigned d, uintptr_t e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
    printf("(handler) ");
}
static Runtime runtime(int i) {
    static const char *const names[] = {"ucrtbase", "msvcrt"};
    Runtime r = {names[i], LoadLibraryA(names[i]), NULL};
    r.errnum = (void *)GetProcAddress(r.m, "_errno");
    void *(__cdecl * set)(void *) = (void *)GetProcAddress(r.m, "_set_invalid_parameter_handler");
    if (set) set(quiet);
    return r;
}
#define OF(r, type, name, args) type(__cdecl *name) args = (type(__cdecl *) args)(void *)GetProcAddress((r).m, #name)

static void numbers(void) {
    static const char *const texts[] = {"0x", "0xg", "-5000000000", "5000000000", "99999999999", "99999999999999999999", "-99999999999999999999", "0b11", "08", "+-1", ""};
    static const char *const pairs[][2] = {{"a", "b"}, {"a", "z"}, {"A", "b"}, {"a", "B"}, {"ab", "AE"}, {"a", "\xE9"}, {"a", "abc"}, {"_", "A"}};
    Runtime r = runtime(which);
    OF(r, long, strtol, (const char *, char **, int));
    OF(r, unsigned long, strtoul, (const char *, char **, int));
    OF(r, long long, _strtoi64, (const char *, char **, int));
    OF(r, int, atoi, (const char *));
    OF(r, long, atol, (const char *));
    OF(r, long long, _atoi64, (const char *));
    OF(r, double, atof, (const char *));
    OF(r, char *, setlocale, (int, const char *));
    for (int i = 0; i < COUNT(texts); i++) {
        char *end[5] = {0};
        int e[8], *no = r.errnum();
        const char *s = texts[i];
        *no = 0;
        long a = strtol(s, &end[0], 0), b = (e[0] = *no, *no = 0, strtol(s, &end[1], 16)), c = (e[1] = *no, *no = 0, strtol(s, &end[2], 10));
        unsigned long u = (e[2] = *no, *no = 0, strtoul(s, &end[3], 10));
        long long l = (e[3] = *no, *no = 0, _strtoi64(s, &end[4], 10));
        e[4] = *no, *no = 0;
        int n = atoi(s);
        e[5] = *no, *no = 0;
        long long w = _atoi64(s);
        e[6] = *no, *no = 0;
        long m = atol(s);
        e[7] = *no;
        printf("%s \"%s\": base 0 %ld to %d errno %d, 16 %ld to %d errno %d, 10 %ld to %d errno %d, strtoul %lu to %d errno %d, _strtoi64 %lld to %d errno %d, atoi %d errno %d, _atoi64 %lld "
               "errno %d, atol %ld errno %d\n",
               r.name, s, a, (int)(end[0] - s), e[0], b, (int)(end[1] - s), e[1], c, (int)(end[2] - s), e[2], u, (int)(end[3] - s), e[3], l, (int)(end[4] - s), e[4], n, e[5], w, e[6], m, e[7]);
    }
    *r.errnum() = 0;
    int zero = 77;
    GUARD(zero = atoi(NULL));
    printf("%s atoi of NULL: %d errno %d raised %lx\n", r.name, zero, *r.errnum(), raised);
    *r.errnum() = 0;
    double big = atof("1e999");
    printf("%s atof of 1e999: infinite %d errno %d\n", r.name, big > 1e308, *r.errnum());

    static const char *const functions[] = {"strcmp", "_stricmp", "_strnicmp", "_memicmp", "strcoll", "_stricoll", "_strncoll", "_mbscmp", "_mbsicmp"};
    static const char *const locales[] = {"C", "English_United States.1252"};
    for (int k = 0; k < COUNT(locales); k++) {
        printf("%s locale %s: %s\n", r.name, locales[k], setlocale(0, locales[k]) ? "set" : "refused");
        for (int f = 0; f < COUNT(functions); f++) {
            int(__cdecl * compare)(const char *, const char *, size_t) = (void *)GetProcAddress(r.m, functions[f]);
            printf("%s %s:", r.name, functions[f]);
            for (int i = 0; compare && i < COUNT(pairs); i++) printf(" %d", compare(pairs[i][0], pairs[i][1], 1));
            printf(compare ? "\n" : " missing\n");
        }
        static const char *const classes[] = {"isprint", "isblank", "isspace", "iscntrl", "isgraph", "ispunct", "islower", "isalpha", "isdigit"};
        for (int f = 0; f < COUNT(classes); f++) {
            int(__cdecl * is)(int) = (void *)GetProcAddress(r.m, classes[f]);
            printf("%s %s:", r.name, classes[f]);
            for (int c = -1; is && c < 256; c++)
                if (is(c)) printf(" %x", c);
            printf(is ? "\n" : " missing\n");
        }
    }
}

static void digits(void) {
    Runtime r = runtime(which);
    OF(r, long, wcstol, (const WCHAR *, WCHAR **, int));
    printf("%s, the first of ten:", r.name);
    int next = 0, strange = 0;
    for (int c = 1; c < 0x10000; c++) {
        WCHAR s[2] = {(WCHAR)c, 0}, *end = s;
        int v = wcstol(s, &end, 10);
        if (end == s) {
            if (next) printf(" (only %d)", next), next = 0;
            continue;
        }
        if (v == 0 && !next) printf(" %x", c);
        else if (v != next) strange++;
        next = v == 9 ? 0 : v + 1;
    }
    printf("; others %d\n%s skips:", strange, r.name);
    for (int c = 1; c < 0x10000; c++) {
        WCHAR s[3] = {(WCHAR)c, '7', 0}, *end = s;
        if (wcstol(s, &end, 10) == 7 && end == s + 2 && c != '+' && c != '0') {
            WCHAR one[2] = {(WCHAR)c, 0}, *stop = one;
            wcstol(one, &stop, 10);
            if (stop == one) printf(" %x", c);
        }
    }
    printf("\n");
}

static void lines(void) {
    Runtime r = runtime(which / 2);
    OF(r, void *, _wfopen, (const WCHAR *, const WCHAR *));
    OF(r, WCHAR *, fgetws, (WCHAR *, int, void *));
    OF(r, int, fputs, (const char *, void *));
    OF(r, int, fclose, (void *));
    void *f = _wfopen(L"lines.txt", L"w");
    if (!f) return;
    fputs("xyz\n", f), fclose(f);
    f = _wfopen(L"lines.txt", L"r");
    WCHAR b[4] = L"~~~";
    volatile int same = -1;
    *r.errnum() = 0;
    int n = which % 2 ? -1 : 0;
    GUARD(same = fgetws(b, n, f) == b);
    printf("%s fgetws of %d: the buffer %d, errno %d, raised %lx, it has ", r.name, n, same, *r.errnum(), raised);
    put_w(b, 4);
    printf("\n");
    fclose(f);
}

// ---------------------------------------------------------------- text

static BOOL CALLBACK calendar(LPWSTR text, CALID id, LPWSTR reserved, LPARAM l) {
    (void)reserved, (void)l;
    printf(" %lu (\"%ls\")", id, text);
    return TRUE;
}
static void calendars(void) {
    static const WCHAR *const locales[] = {L"en-US", L"", L"ja-JP", L"ar-SA"};
    for (int i = 0; i < COUNT(locales); i++) {
        printf("\"%ls\":", locales[i]);
        EnumCalendarInfoExEx(calendar, locales[i], ENUM_ALL_CALENDARS, NULL, CAL_ICALINTVALUE, 0);
        printf("\n");
    }
    F(int WINAPI, GetStringScripts, (DWORD, const WCHAR *, int, WCHAR *, int));
    static const WCHAR *const texts[] = {L"a", L"a\x301", L"\x301", L"1", L"\x5D0 1\x301 \x416 a", L"\x416\x3B1\x61"};
    if (!HAS(base, GetStringScripts)) return;
    for (int i = 0; i < COUNT(texts); i++) {
        WCHAR out[80] = L"";
        put_w(texts[i], -1);
        P("", pGetStringScripts(0, texts[i], -1, out, 80));
        printf(" "), put_w(out, -1), printf("\n");
    }
}

// ---------------------------------------------------------------- gdi32

static HDC dc;
static DWORD *bits;
static void surface(void) {
    BITMAPINFO bi = {{sizeof(BITMAPINFOHEADER), 64, -32, 1, 32, BI_RGB, 0, 0, 0, 0, 0}, {{0, 0, 0, 0}}};
    dc = CreateCompatibleDC(NULL);
    SelectObject(dc, CreateDIBSection(dc, &bi, DIB_RGB_COLORS, (void **)&bits, NULL, 0));
}
static void widths(void) {
    static const struct {
        const char *file, *face;
    } q[] = {{"minwine-kern.ttf", "Minwine Kern"}, {"minwine-test.ttf", "Minwine Test"}};
    F(BOOL WINAPI, GetCharWidthInfo, (HDC, LONG *));
    HMODULE gdi = GetModuleHandleA("gdi32.dll");
    int known = HAS(gdi, GetCharWidthInfo);
    surface();
    for (int i = 0; i < 2 * COUNT(q); i++) {
        char path[MAX_PATH + 32], got[64] = "";
        LOGFONTA f = {.lfHeight = i % 2 ? -40 : -16, .lfCharSet = DEFAULT_CHARSET, .lfQuality = NONANTIALIASED_QUALITY};
        GetModuleFileNameA(NULL, path, MAX_PATH);
        strcpy(strrchr(path, '\\') + 1, q[i / 2].file);
        int added = AddFontResourceExA(path, FR_PRIVATE, 0);
        strcpy(f.lfFaceName, q[i / 2].face);
        SelectObject(dc, CreateFontIndirectA(&f));
        GetTextFaceA(dc, sizeof got, got);
        printf("%s %ld: added %d, %s\n", q[i / 2].face, f.lfHeight, added, strcmp(got, q[i / 2].face) ? "another face" : "selected");
        BYTE count[2] = {0};
        GetFontData(dc, 0x7078616D, 4, count, 2); // "maxp": the number of glyphs
        ABC low = {1000, 1000, 1000}, one, a, past;
        int whole = 1000;
        for (int g = 0; g < (count[0] << 8 | count[1]); g++)
            if (GetCharABCWidthsI(dc, g, 1, NULL, &one)) {
                int w = one.abcA + (int)one.abcB + one.abcC;
                low.abcA = min(low.abcA, one.abcA), low.abcB = min(low.abcB, one.abcB), low.abcC = min(low.abcC, one.abcC), whole = min(whole, w);
            }
        printf("  %d glyphs, the least A %d B %u C %d, width %d\n", count[0] << 8 | count[1], low.abcA, low.abcB, low.abcC, whole);
        LONG info[4] = {-7, -7, -7, -7};
        if (known) {
            P("  GetCharWidthInfo", pGetCharWidthInfo(dc, info));
            printf(" %ld %ld %ld %ld\n", info[0], info[1], info[2], info[3]);
        }
        BOOL first = GetCharABCWidthsW(dc, 'A', 'A', &a);
        memset(&past, 0x77, sizeof past);
        P("  ABC widths of U+10041", GetCharABCWidthsW(dc, 0x10041, 0x10041, &past));
        BOOL as_glyph_0 = GetCharABCWidthsI(dc, 0, 1, NULL, &one) && !memcmp(&one, &past, sizeof one);
        printf(" %d %u %d, A's: %s, glyph 0's: %s\n", past.abcA, past.abcB, past.abcC, first && !memcmp(&a, &past, sizeof a) ? "yes" : "no", as_glyph_0 ? "yes" : "no");
        P("  widths of U+FFFF to U+10001", GetCharABCWidthsW(dc, 0xFFFF, 0x10001, (ABC[3]){{0}}));
        printf("\n");
    }
}

static void edges(void) {
    static const char *const modes[] = {"compatible", "advanced", "compatible again"};
    surface();
    for (int m = 0; m < 3; m++) {
        SetGraphicsMode(dc, m == 1 ? GM_ADVANCED : GM_COMPATIBLE);
        for (int pen = 0; pen < 3; pen++) {
            int left = 99, top = 99, right = -1, bottom = -1;
            PatBlt(dc, 0, 0, 64, 32, WHITENESS);
            SelectObject(dc, pen == 0 ? GetStockObject(BLACK_PEN) : pen == 1 ? GetStockObject(NULL_PEN) : CreatePen(PS_INSIDEFRAME, 3, 0));
            SelectObject(dc, GetStockObject(BLACK_BRUSH));
            Rectangle(dc, 5, 5, 20, 12);
            for (int y = 0; y < 32; y++)
                for (int x = 0; x < 64; x++)
                    if ((bits[y * 64 + x] & 0xFFFFFF) != 0xFFFFFF) left = min(left, x), top = min(top, y), right = max(right, x), bottom = max(bottom, y);
            printf("%s, pen %d: 5,5,20,12 covers %d,%d to %d,%d\n", modes[m], pen, left, top, right, bottom);
        }
    }
}

static int CALLBACK object(void *o, LPARAM kind) {
    static int n;
    if (n++ > 200) return 0;
    if (kind == OBJ_PEN) printf("pen style %u width %ld colour %06lx\n", ((LOGPEN *)o)->lopnStyle, ((LOGPEN *)o)->lopnWidth.x, ((LOGPEN *)o)->lopnColor);
    else printf("brush style %u colour %06lx hatch %ld\n", ((LOGBRUSH *)o)->lbStyle, ((LOGBRUSH *)o)->lbColor, (long)((LOGBRUSH *)o)->lbHatch);
    return 5;
}
static void stock(void) {
    surface();
    printf("answers %d\n", EnumObjects(dc, OBJ_PEN, object, OBJ_PEN));
    printf("answers %d\n", EnumObjects(dc, OBJ_BRUSH, object, OBJ_BRUSH));
}

// ---------------------------------------------------------------- ole32

static const GUID FORMAT = {0x7E570101, 0x3C1A, 0x4B2E, {0x91, 0x5D, 0x10, 0x32, 0x54, 0x76, 0x98, 0x01}};
static const GUID CLASS = {0x7E570102, 0x3C1A, 0x4B2E, {0x91, 0x5D, 0x10, 0x32, 0x54, 0x76, 0x98, 0x02}};

static void sets(void) {
    static const DWORD kb[] = {1000, 1024, 1028, 1100, 1536, 2048, 2052, 3072, 4000, 4096};
    static const PROPID firsts[] = {2, 0x7FFFFFFF, 0x80000000, 0xFFFFFFFE, 0xFFFFFFFF};
    IStorage *s = NULL;
    IPropertySetStorage *all = NULL;
    CoInitialize(NULL);
    X("a storage", StgCreateDocfile(L"sets.stg", STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE, 0, &s)), printf("\n");
    if (!s || IStorage_QueryInterface(s, &IID_IPropertySetStorage, (void **)&all)) return;
    for (int i = 0; i < COUNT(kb) + COUNT(firsts); i++) {
        IPropertyStorage *p = NULL;
        HRESULT hr = IPropertySetStorage_Create(all, &FORMAT, NULL, PROPSETFLAG_DEFAULT, STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE, &p);
        if (hr) {
            printf("no set: %lx\n", hr);
            continue;
        }
        PROPVARIANT v = {0};
        PROPSPEC by = {PRSPEC_PROPID, {2}};
        PROPID first = 2;
        if (i < COUNT(kb)) {
            v.vt = VT_BLOB, v.blob.cbSize = 1024 * kb[i], v.blob.pBlobData = calloc(kb[i], 1024);
            printf("%lu KB", kb[i]);
        } else {
            v.vt = VT_I4, v.lVal = 7, by.ulKind = PRSPEC_LPWSTR, by.lpwstr = (LPOLESTR)L"named", first = firsts[i - COUNT(kb)];
            printf("a name from %lx", first);
        }
        X("", hr = IPropertyStorage_WriteMultiple(p, 1, &by, &v, first));
        if (!hr) {
            PROPVARIANT back = {0};
            X(", committed", IPropertyStorage_Commit(p, STGC_DEFAULT));
            X(", read", IPropertyStorage_ReadMultiple(p, 1, &by, &back));
            printf(", type %d", back.vt);
        }
        printf("\n");
        IPropertyStorage_Release(p);
    }
}

static void arrays(void) {
    static const DWORD sizes[] = {0, 7, 8, 9, 76, 511, 512, 513, 1024, 1536};
    CoInitialize(NULL);
    // The bytes of an empty compound file.
    IStorage *s = NULL;
    ILockBytes *whole = NULL;
    HGLOBAL h = NULL;
    CreateILockBytesOnHGlobal(NULL, TRUE, &whole);
    X("made", StgCreateDocfileOnILockBytes(whole, STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE, 0, &s)), printf("\n");
    if (!s) return;
    IStorage_Commit(s, 0), IStorage_Release(s);
    GetHGlobalFromILockBytes(whole, &h);
    BYTE *all = GlobalLock(h);
    for (int i = 0; i < COUNT(sizes); i++) {
        ILockBytes *b = NULL;
        ULARGE_INTEGER at = {.QuadPart = 0}, size = {.QuadPart = sizes[i]};
        ULONG n = 0;
        if (sizes[i] > GlobalSize(h)) continue;
        CreateILockBytesOnHGlobal(NULL, TRUE, &b);
        ILockBytes_SetSize(b, size);
        if (sizes[i]) ILockBytes_WriteAt(b, at, all, sizes[i], &n);
        IStorage *open = NULL;
        printf("%lu bytes", sizes[i]);
        X(" are a storage", StgIsStorageILockBytes(b));
        X(", opened", StgOpenStorageOnILockBytes(b, NULL, STGM_READ | STGM_SHARE_EXCLUSIVE, NULL, 0, &open)), printf("\n");
        if (open) IStorage_Release(open);
        ILockBytes_Release(b);
    }
}

static void missing_file(void) {
    WCHAR full[MAX_PATH];
    GetCurrentDirectoryW(MAX_PATH - 20, full);
    wcscat(full, L"\\none.txt");
    const WCHAR *const names[] = {full, L"none.txt", L".\\none.txt", L"none", L"none.txt!item", L"nofolder\\none.txt"};
    static const char *const called[] = {"the full name", "none.txt", ".\\none.txt", "none", "none.txt!item", "nofolder\\none.txt"};
    CoInitialize(NULL);
    for (int i = 0; i < COUNT(names); i++) {
        IBindCtx *c = NULL;
        IMoniker *m = NULL;
        void *o = NULL;
        ULONG eaten = 99;
        CreateBindCtx(0, &c);
        printf("%s:", called[i]);
        X(" MkParseDisplayName", MkParseDisplayName(c, names[i], &eaten, &m));
        printf(" eaten %s,", eaten == wcslen(names[i]) ? "all" : eaten == 0 ? "none" : "a part");
        X(" CoGetObject", CoGetObject(names[i], NULL, &IID_IUnknown, &o)), printf("\n");
        if (m) IMoniker_Release(m);
        IBindCtx_Release(c);
    }
}

static void patterns(void) {
    // Four bytes at the start of a file, for this user alone; removed below.
    static const char key[] = "Software\\Classes\\FileType\\{7E570102-3C1A-4B2E-915D-103254769802}";
    HKEY k = NULL;
    DWORD n;
    CoInitialize(NULL);
    HANDLE f = CreateFileW(L"pattern.bin", GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(f, "\x4D\x57\x50\x31\0\0\0\0", 8, &n, NULL);
    CloseHandle(f);
    for (int with = 0; with < 2; with++) {
        CLSID c = {0};
        if (with) {
            printf("key %ld ", RegCreateKeyExA(HKEY_CURRENT_USER, key, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &k, NULL));
            printf("value %ld\n", RegSetValueA(k, "0", REG_SZ, "0,4,FFFFFFFF,4D575031", 21));
            RegCloseKey(k);
        }
        X(with ? "with a pattern of the user's" : "without", GetClassFile(L"pattern.bin", &c));
        printf(" the class %s\n", IsEqualGUID(&c, &CLASS) ? "is ours" : "is not ours");
    }
    printf("removed %ld\n", RegDeleteTreeA(HKEY_CURRENT_USER, key));
    RegDeleteKeyA(HKEY_CURRENT_USER, "Software\\Classes\\FileType"); // Fails when it has others.
}

static void blocks(void) {
    static const UINT flags[] = {GMEM_MOVEABLE, GMEM_FIXED, GMEM_MOVEABLE | GMEM_ZEROINIT, GMEM_MOVEABLE | GMEM_DISCARDABLE};
    for (int i = 0; i < COUNT(flags); i++) {
        HGLOBAL h = GlobalAlloc(flags[i], 0);
        printf("GlobalAlloc %x of 0: ", flags[i]);
        P(h ? "size" : "none, size", GlobalSize(h));
        printf(", flags %x", GlobalFlags(h));
        P(", locked", GlobalLock(h) != NULL), printf("\n");
        HLOCAL l = LocalAlloc(flags[i], 0);
        printf("LocalAlloc %x of 0: ", flags[i]);
        P(l ? "size" : "none, size", LocalSize(l));
        printf(", flags %x\n", LocalFlags(l));
    }
    HGLOBAL h = GlobalReAlloc(GlobalAlloc(GMEM_MOVEABLE, 10), 0, GMEM_MOVEABLE);
    P("made 0 bytes, size", GlobalSize(h)), printf("\n");
}

static void redim(void) {
    static const struct {
        WORD flag;
        const char *name;
    } kinds[] = {{FADF_AUTO, "AUTO"}, {FADF_STATIC, "STATIC"}, {FADF_EMBEDDED, "EMBEDDED"}, {FADF_STATIC | FADF_FIXEDSIZE, "STATIC and FIXEDSIZE"}, {0, "none"}};
    static const ULONG sizes[] = {2, 4, 6, 6, 1};
    static struct {
        char before[16]; // Where a descriptor's prefix is.
        SAFEARRAY a;
    } own;
    static LONG data[8];
    SAFEARRAY *a = &own.a;
    memset(&own, 0, sizeof own);
    for (int k = 0; k < 8; k++) data[k] = k + 1;
    a->cDims = 1, a->fFeatures = kinds[which].flag, a->cbElements = 4, a->pvData = data, a->rgsabound[0].cElements = 4;
    // Without a flag the data has to be oleaut32's.
    if (!kinds[which].flag) SafeArrayAllocData(a), memcpy(a->pvData, data, 16);
    LONG *first = a->pvData;
    printf("%s, 4 elements\n", kinds[which].name);
    for (int i = 0; i < COUNT(sizes); i++) {
        SAFEARRAYBOUND to = {sizes[i], 0};
        printf("to %lu", sizes[i]);
        X("", SafeArrayRedim(a, &to));
        printf(" elements %lu, features %x, the same memory %d, has", a->rgsabound[0].cElements, a->fFeatures, a->pvData == first);
        for (ULONG k = 0; k < a->rgsabound[0].cElements && k < 8; k++) printf(" %ld", ((LONG *)a->pvData)[k]);
        printf(", ours has");
        for (int k = 0; k < 8; k++) printf(" %ld", data[k]);
        printf("\n");
        fflush(stdout);
    }
    X("destroy the data", SafeArrayDestroyData(a));
    printf(" the same memory %d, ours has", a->pvData == first);
    for (int k = 0; k < 8; k++) printf(" %ld", data[k]);
    printf("\n");
}

// ---------------------------------------------------------------- kernel32, D1304

static void volumes(void) {
    static const WCHAR *const paths[] = {L"C:\\", L"C:\\windows\\", L"C:\\windows", L"C:", L"C:\\no folder\\", L"C:/", L"", L"\\\\?\\C:\\", L"\\\\?\\C:", L"\\\\.\\C:\\", L"\\\\?\\C:\\windows\\", L"\\\\?\\c:/"};
    WCHAR w[64], all[2][300];
    char a[64];
    for (int i = 0; i < COUNT(paths); i++) {
        put_w(paths[i], -1);
        P(" GetVolumeInformation", GetVolumeInformationW(paths[i], NULL, 0, NULL, NULL, NULL, w, 64));
        P(", GetDriveType", GetDriveTypeW(paths[i])), printf("\n");
    }
    // The label is the machine's: only whether there is one, and what is touched.
    w[0] = 0;
    GetVolumeInformationW(L"C:\\", w, 64, NULL, NULL, NULL, NULL, 0);
    int long_ = (int)wcslen(w);
    printf("C: has a label: %d\n", long_ != 0);
    for (int k = 0; k < 3; k++) {
        // One too few, enough, and none at all.
        int size = k == 0 ? long_ : k == 1 ? long_ + 1 : 0, touched = 0;
        memset(w, 0xEE, sizeof w);
        P(k == 0 ? "room for the label without its end" : k == 1 ? "room for the label" : "a label's buffer of 0", GetVolumeInformationW(L"C:\\", w, size, NULL, NULL, NULL, NULL, 0));
        while (touched < 64 && w[touched] != 0xEEEE) touched++;
        printf(", written %s\n", !touched ? "nothing" : touched < long_ ? "a part" : touched == long_ ? "all but the end" : "all");
    }
    for (int size = 0; size < 7; size++) {
        DWORD longest = 0x77, flags = 0x77;
        memset(w, 0xEE, sizeof w), memset(a, 0xEE, sizeof a);
        printf("room for %d of the file system's name:", size);
        P(" W", GetVolumeInformationW(L"C:\\", NULL, 0, NULL, &longest, &flags, w, size));
        printf(", the first %x, longest component %s, flags %s;", w[0], longest == 0x77 ? "left alone" : "written", flags == 0x77 ? "left alone" : "written");
        P(" A", GetVolumeInformationA("C:\\", NULL, 0, NULL, NULL, NULL, a, size)), printf(", the first %x\n", (BYTE)a[0]);
    }
    for (int size = 0; size < 5; size++) {
        printf("GetVolumePathName, room for %d:", size);
        w[0] = 0xEEEE;
        P(" of nothing", GetVolumePathNameW(L"", w, size)), printf(", the first %x;", w[0]);
        w[0] = 0xEEEE;
        P(" of C:\\windows", GetVolumePathNameW(L"C:\\windows", w, size)), printf(", the first %x\n", w[0]);
    }
    a[0] = 7;
    P("GetVolumePathNameA of nothing", GetVolumePathNameA("", a, 64)), printf(", the first %x\n", a[0]);
    PL("GetVolumePathNameA of NULL", GetVolumePathNameA(NULL, a, 64));

    // The very device that C: is, so that whatever stays of it changes nothing.
    // The device is not printed: its number is the machine's.
    DWORD raw = DDD_RAW_TARGET_PATH | DDD_NO_BROADCAST_SYSTEM, n = QueryDosDeviceW(L"C:", all[0], 300), m;
    printf("C: is %s\n", n ? "a device" : "not a device");
    if (!n) return;
    P("a definition of C: that is none taken back", DefineDosDeviceW(raw | DDD_REMOVE_DEFINITION | DDD_EXACT_MATCH_ON_REMOVE, L"C:", L"\\Device\\None at all")), printf("\n");
    for (int k = 0; k < 2; k++) {
        const WCHAR *name = k ? L"C:\\" : L"C:";
        P(k ? "C:\\ defined" : "C: defined once more", DefineDosDeviceW(raw, name, all[0]));
        BOOL defined = result == 1;
        m = QueryDosDeviceW(L"C:", all[1], 300);
        printf(", it is then %s, %s\n", wcscmp(all[0], all[1]) ? "another" : "the same", m == n ? "once" : m > n ? "more than once" : "less than once");
        if (!defined) continue;
        P("taken back", DefineDosDeviceW(raw | DDD_REMOVE_DEFINITION | DDD_EXACT_MATCH_ON_REMOVE, name, all[0]));
        m = QueryDosDeviceW(L"C:", all[1], 300);
        printf(", C: is then %s, %s\n", !m || wcscmp(all[0], all[1]) ? "another" : "the same", m == n ? "once" : "not once");
    }
}

F(INT WINAPI, GetExpandedNameA, (const char *, char *));
F(INT WINAPI, GetExpandedNameW, (const WCHAR *, WCHAR *));
static void expanded(void) {
    static const char *const names[] = {"none.tx_", "none.txt", "none", "", "no folder\\none.tx_", ".", "small.tx_"};
    if (!HAS(k32, GetExpandedNameA) || !HAS(k32, GetExpandedNameW)) return;
    CloseHandle(CreateFileA("small.tx_", GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
    for (int i = 0; i < COUNT(names); i++) {
        char a[MAX_PATH] = "untouched";
        WCHAR w[MAX_PATH] = L"untouched", from[40];
        MultiByteToWideChar(CP_ACP, 0, names[i], -1, from, 40);
        put_a(names[i], -1);
        P(" A", pGetExpandedNameA(names[i], a)), printf(" "), put_a(a, -1);
        P(", W", pGetExpandedNameW(from, w)), printf(" "), put_w(w, -1), printf("\n");
    }
}

static void mailslots(void) {
    static WCHAR name[33000];
    static const int sizes[] = {200, 245, 246, 247, 248, 255, 256, 257, 300, 1000, 32000, 32766, 32767, 32768, 32900};
    char b[8];
    DWORD max, next, count, wait, n;
    for (int i = 0; i < COUNT(sizes); i++) {
        wcscpy(name, L"\\\\.\\mailslot\\");
        for (int k = (int)wcslen(name); k < sizes[i]; k++) name[k] = 'n';
        name[sizes[i]] = 0;
        HANDLE h = INVALID_HANDLE_VALUE;
        printf("a name of %d characters", sizes[i]);
        P("", (h = CreateMailslotW(name, 0, 0, NULL)) != INVALID_HANDLE_VALUE), printf("\n");
        CloseHandle(h);
    }
    HANDLE s = CreateMailslotW(L"\\\\.\\mailslot\\m11_open", 64, 0, NULL);
    HANDLE c = CreateFileW(L"\\\\.\\mailslot\\m11_open", GENERIC_WRITE, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    printf("a mailslot %d, a client %d\n", s != INVALID_HANDLE_VALUE, c != INVALID_HANDLE_VALUE);
    max = next = count = wait = 0x77;
    P("GetMailslotInfo of the client", GetMailslotInfo(c, &max, &next, &count, &wait)), printf(", %lx %lx %lx %lx\n", max, next, count, wait);
    PL("the same, asking for nothing", GetMailslotInfo(c, NULL, NULL, NULL, NULL));
    PL("SetMailslotInfo of the client", SetMailslotInfo(c, 5));
    PL("ReadFile of the client", ReadFile(c, b, sizeof b, &n, NULL));
    PL("WriteFile of the server", WriteFile(s, "abc", 3, &n, NULL));
    PL("WriteFile of 65 bytes where 64 are the most", WriteFile(c, name, 65, &n, NULL));
    P("GetFileType of the server", GetFileType(s));
    PL(", of the client", GetFileType(c));
}

static BYTE backup[0x60000];
/// Every stream header in the `n` bytes, and the offset at a sparse block's start.
static void put_streams(DWORD n) {
    DWORD at = 0;
    while (at + 20 <= n) {
        WIN32_STREAM_ID s;
        LONGLONG offset;
        memcpy(&s, backup + at, 20);
        at += 20;
        printf("  stream %lu, attributes %lx, size ", s.dwStreamId, s.dwStreamAttributes);
        // A descriptor's size and an object's identifier are the machine's.
        s.dwStreamId == BACKUP_SECURITY_DATA ? printf("some") : printf("%lld", s.Size.QuadPart);
        printf(", name ");
        put_w((WCHAR *)(backup + at), s.dwStreamNameSize / 2 > 40 ? 40 : (int)s.dwStreamNameSize / 2);
        at += s.dwStreamNameSize;
        if (s.dwStreamId == BACKUP_SPARSE_BLOCK && at + 8 <= n) memcpy(&offset, backup + at, 8), printf(", offset %llx", offset);
        printf("\n");
        if (s.Size.QuadPart > n - at) break;
        at += (DWORD)s.Size.QuadPart;
    }
    printf("  %s\n", at == n ? "that is all" : "there are bytes left over or missing");
}
static void put_backup(const char *what, const char *name, BOOL security) {
    HANDLE h = CreateFileA(name, GENERIC_READ, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    void *ctx = NULL;
    DWORD n = 0, got = 0;
    printf("%s, security %d:\n", what, security);
    for (int k = 0; k < 40; k++) {
        got = 0;
        P("  BackupRead", BackupRead(h, backup + n, sizeof backup - n, &got, FALSE, security, &ctx));
        printf(got ? ", some\n" : ", nothing\n");
        if (raised || !result || !got) break;
        n += got;
    }
    put_streams(n);
    BackupRead(h, NULL, 0, NULL, TRUE, FALSE, &ctx);
    CloseHandle(h);
}
static HANDLE made(const char *name, const char *text) {
    DWORD n;
    HANDLE h = CreateFileA(name, GENERIC_READ | GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    if (h == INVALID_HANDLE_VALUE) printf("%s is not made, error %lu\n", name, GetLastError());
    if (*text) WriteFile(h, text, (DWORD)strlen(text), &n, NULL);
    return h;
}
/// 0x30000 bytes, sparse, of which only four at 0x20000 are written.
static HANDLE made_sparse(const char *name) {
    DWORD n;
    HANDLE h = made(name, "");
    P("made sparse", DeviceIoControl(h, FSCTL_SET_SPARSE, NULL, 0, NULL, 0, &n, NULL)), printf("\n");
    SetFilePointer(h, 0x30000, NULL, FILE_BEGIN), SetEndOfFile(h);
    SetFilePointer(h, 0x20000, NULL, FILE_BEGIN), WriteFile(h, "tail", 4, &n, NULL);
    return h;
}

static void every_stream(void) {
    struct {
        ULONG next;
        BYTE flags, name;
        USHORT value;
        char text[8];
    } ea = {0, 0, 3, 4, "M11\0abcd"};
    void *io[2];
    BYTE id[64];
    DWORD n;
    LONG(NTAPI * set)(HANDLE, void *, void *, ULONG) = (void *)GetProcAddress(nt, "NtSetEaFile");
    HANDLE h = made("all", "the data");
    if (set) XL("an extended attribute", set(h, io, &ea, sizeof ea));
    P("an object identifier", DeviceIoControl(h, FSCTL_CREATE_OR_GET_OBJECT_ID, NULL, 0, id, sizeof id, &n, NULL)), printf("\n");
    CloseHandle(made("all:second", "2nd"));
    CloseHandle(made("all:another", "another"));
    CloseHandle(h);
    P("another name", CreateHardLinkA("all2", "all", NULL)), printf("\n");
    put_backup("everything", "all", TRUE);
    put_backup("everything", "all", FALSE);
    CloseHandle(made_sparse("sparse"));
    CloseHandle(made("sparse:second", "2nd"));
    put_backup("a sparse file", "sparse", FALSE);
}
static void empty_ones(void) {
    CloseHandle(made("empty", ""));
    put_backup("an empty file", "empty", FALSE);
    put_backup("an empty file", "empty", TRUE);
    CreateDirectoryA("folder", NULL);
    put_backup("a folder", "folder", FALSE);
    put_backup("a folder", "folder", TRUE);
    CloseHandle(made("folder:second", "2nd"));
    put_backup("a folder with a stream", "folder", FALSE);
    HANDLE h = made("end", "");
    P("an empty file made sparse", DeviceIoControl(h, FSCTL_SET_SPARSE, NULL, 0, NULL, 0, &(DWORD){0}, NULL)), printf("\n");
    CloseHandle(h);
    put_backup("an empty sparse file", "end", FALSE);
}
/// Reads up to `into` bytes behind the header of a sparse block, seeks 4 more,
/// and prints what comes then.
static void sought_reading(void) {
    static const DWORD into[] = {0, 2, 4, 6, 8, 10};
    CloseHandle(made_sparse("sparse"));
    for (int i = 0; i < COUNT(into); i++) {
        HANDLE h = CreateFileA("sparse", GENERIC_READ, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
        void *ctx = NULL;
        WIN32_STREAM_ID s;
        DWORD got = 0, low = 0x77, high = 0x77, n = 0;
        int found = 0;
        for (int k = 0; k < 6 && !found && BackupRead(h, (BYTE *)&s, 20, &got, FALSE, FALSE, &ctx) && got == 20; k++) {
            found = s.dwStreamId == BACKUP_SPARSE_BLOCK && s.Size.QuadPart > 12;
            for (LONGLONG left = found ? 0 : s.Size.QuadPart; left > 0 && BackupRead(h, backup, (DWORD)min(left, (LONGLONG)sizeof backup), &got, FALSE, FALSE, &ctx) && got;) left -= got;
        }
        printf("%lu bytes into a block%s:", into[i], found ? "" : " that is not found");
        if (found) {
            if (into[i]) BackupRead(h, backup, into[i], &got, FALSE, FALSE, &ctx);
            P(" BackupSeek of 4", BackupSeek(h, 4, 0, &low, &high, &ctx)), printf(", went %lx %lx;", low, high);
            P(" BackupRead of 16", BackupRead(h, backup, 16, &n, FALSE, FALSE, &ctx)), printf(", ");
            put_bytes(backup, n > 16 ? 16 : (int)n);
            P("; past the end", BackupSeek(h, 0, 1, &low, &high, &ctx)), printf(", went as far as the block's end %d", low + n + 4 + into[i] == s.Size.QuadPart);
            P("; the next header", BackupRead(h, (BYTE *)&s, 20, &n, FALSE, FALSE, &ctx)), printf(", %lu bytes", n);
            if (n == 20) printf(", stream %lu, size %lld", s.dwStreamId, s.Size.QuadPart);
        }
        printf("\n");
        BackupRead(h, NULL, 0, NULL, TRUE, FALSE, &ctx);
        CloseHandle(h);
    }
}
/// Writes `into` bytes of a sparse block's offset and data, seeks 4 more, and
/// writes the rest.
static void sought_writing(void) {
    static const DWORD into[] = {0, 2, 4, 6, 8, 10};
    for (int i = 0; i < COUNT(into); i++) {
        HANDLE h = made("written", "");
        BYTE block[20 + 8 + 8] = {0};
        WIN32_STREAM_ID s = {BACKUP_SPARSE_BLOCK, STREAM_SPARSE_ATTRIBUTE, {{16}}, 0, {0}};
        LONGLONG offset = 0x20000;
        void *ctx = NULL;
        DWORD put = 0, low = 0x77, high = 0x77, got = 0;
        char b[8] = {0};
        memcpy(block, &s, 20), memcpy(block + 20, &offset, 8), memcpy(block + 28, "abcdefgh", 8);
        printf("%lu bytes into a block:", into[i]);
        P(" BackupWrite", BackupWrite(h, block, 20 + into[i], &put, FALSE, FALSE, &ctx)), printf(", %lu;", put);
        P(" BackupSeek of 4", BackupSeek(h, 4, 0, &low, &high, &ctx)), printf(", went %lx %lx;", low, high);
        put = 0;
        P(" the rest", BackupWrite(h, block + 24 + into[i], 12 - into[i], &put, FALSE, FALSE, &ctx)), printf(", %lu;", put);
        BackupWrite(h, NULL, 0, NULL, TRUE, FALSE, &ctx);
        printf(" the size %lx", GetFileSize(h, NULL));
        SetFilePointer(h, -8, NULL, FILE_END);
        ReadFile(h, b, 8, &got, NULL);
        printf(", the last "), put_bytes(b, (int)got), printf("\n");
        CloseHandle(h);
    }
}
static void streams(void) {
    void (*const parts[])(void) = {every_stream, empty_ones, sought_reading, sought_writing};
    parts[which]();
}

// ---------------------------------------------------------------- kernel32, D1305

static void put_result_name(const char *what, const WCHAR *w, DWORD n) {
    printf(", size %lu, %s ", n, what), put_w(w, -1), printf("\n");
}
static void names(void) {
    static const WCHAR *const hosts[] = {L"abc", L"abc.def", L"", L"x y", L"\x00e4", L"-x", L"x-", L"-", L"a_b", L"a*b", L"a:b", L" abc", L"abc ", L".", L"abc.", L"123", L"\x03b1", L"\x3042", L"sixteen-letters-", L"\x00df"};
    WCHAR w[64];
    char a[64], from[40];
    for (int i = 0; i < COUNT(hosts); i++) {
        DWORD n = 60, m = 60;
        wcscpy(w, L"untouched"), strcpy(a, "untouched");
        put_w(hosts[i], -1);
        P(" W", DnsHostnameToComputerNameW(hosts[i], w, &n)), put_result_name("name", w, n);
        WideCharToMultiByte(CP_ACP, 0, hosts[i], -1, from, 40, NULL, NULL);
        P("    A", DnsHostnameToComputerNameA(from, a, &m)), printf(", size %lu, name ", m), put_a(a, -1), printf("\n");
    }
    DWORD n = 60;
    PL("DnsHostnameToComputerName of NULL", DnsHostnameToComputerNameW(NULL, w, &n));
    PL("without a size", DnsHostnameToComputerNameW(L"abc", w, NULL));
    n = 60;
    P("without a buffer", DnsHostnameToComputerNameW(L"abc", NULL, &n)), printf(", size %lu\n", n);
    n = 0;
    P("without a buffer, 0 of it", DnsHostnameToComputerNameW(L"abc", NULL, &n)), printf(", size %lu\n", n);

    WCHAR own[300];
    DWORD len = 300;
    GetComputerNameW(own, &len);
    PL("GetComputerNameW without a size", GetComputerNameW(own, NULL));
    PL("GetComputerNameA without a size", GetComputerNameA(a, NULL));
    PL("GetComputerNameW without both", GetComputerNameW(NULL, NULL));
    for (DWORD size = 0; size < 61; size += 60) {
        n = size;
        P("GetComputerNameW without a buffer", GetComputerNameW(NULL, &n)), printf(", size of %lu %s\n", size, n == size ? "left" : n == len ? "is the length" : n == len + 1 ? "is the length and one" : "is another");
        n = size;
        P("GetComputerNameA without a buffer", GetComputerNameA(NULL, &n)), printf(", size of %lu %s\n", size, n == size ? "left" : n == len ? "is the length" : n == len + 1 ? "is the length and one" : "is another");
    }
    for (int f = 0; f < 4; f++) {
        COMPUTER_NAME_FORMAT format = (COMPUTER_NAME_FORMAT)f;
        len = 300;
        GetComputerNameExW(format, own, &len);
        printf("format %d%s:", f, len ? "" : ", a name of nothing");
        P(" without a size W", GetComputerNameExW(format, own, NULL));
        PL(", A", GetComputerNameExA(format, a, NULL));
        n = 300;
        P("  without a buffer W", GetComputerNameExW(format, NULL, &n)), printf(", size %s;", n == 300 ? "left" : n == len ? "is the length" : n == len + 1 ? "is the length and one" : "is another");
        n = 300;
        P(" A", GetComputerNameExA(format, NULL, &n)), printf(", size %s\n", n == 300 ? "left" : n == len ? "is the length" : n == len + 1 ? "is the length and one" : "is another");
    }
}

static void put_dcb(const DCB *d) {
    printf("  baud %lu, %d bits, parity %d %d, stop %d, dtr %d, rts %d, cts %d, dsr %d, sensitive %d, xout %d, xin %d, length %lu\n", d->BaudRate, d->ByteSize, d->Parity, d->fParity, d->StopBits, d->fDtrControl, d->fRtsControl,
        d->fOutxCtsFlow, d->fOutxDsrFlow, d->fDsrSensitivity, d->fOutX, d->fInX, d->DCBlength);
}
static void dcb(void) {
    static const char *const texts[] = {"baud=19", "baud=96", "baud=11", "baud=1", "baud=115", "baud=9600", "9600", "9600,n", "9600,e", "9600,n,8", "9600,n,8,1", "9600,n,8,1,x", "9600,n,8,1,p", "19,n,8,1", "COM1:", "COM1", "COM1: 9600,n,8,1", "COM1:9600,n,8,1", "COM1: baud=9600",
        "  9600,n,8,1", "  baud=9600", "baud=9600  ", "baud = 9600", "BAUD=9600 PARITY=E", "parity=e", "data=7", "stop=1.5", "9600,n,8,1.5", "110,n,8", "baud=110 stop=1", "dtr=on", "dtr=off", "dtr=hs", "rts=on", "rts=off", "rts=hs", "rts=tg", "octs=on", "odsr=on", "idsr=on", "xon=on", "xon=off",
        "to=on", "9600,n,8,1 dtr=off", "baud=9600 baud=1200", "data=9", "data=4", "9600,,8,1", "9600,n,8,1,", ""};
    for (int i = 0; i < COUNT(texts); i++)
        for (int k = 0; k < 2; k++) {
            DCB d;
            // First everything 0, then flow control of every kind and 1.5 stop bits.
            memset(&d, 0, sizeof d);
            d.DCBlength = sizeof d;
            if (k) d.BaudRate = 300, d.ByteSize = 5, d.Parity = MARKPARITY, d.fParity = 1, d.StopBits = ONE5STOPBITS, d.fDtrControl = DTR_CONTROL_HANDSHAKE, d.fRtsControl = RTS_CONTROL_TOGGLE, d.fOutxCtsFlow = d.fOutxDsrFlow = d.fDsrSensitivity = d.fOutX = d.fInX = 1;
            if (!k) put_a(texts[i], -1);
            P(k ? "  set before" : " cleared before", BuildCommDCBA(texts[i], &d)), printf("\n");
            put_dcb(&d);
        }
    DCB d;
    memset(&d, 0, sizeof d);
    PL("a length of 0", BuildCommDCBA("9600,n,8,1", &d));
    put_dcb(&d);
    PL("no text", BuildCommDCBA(NULL, &d));
    PL("no DCB", BuildCommDCBA("9600,n,8,1", NULL));
}

static BYTE image[0x400];
/// What GetBinaryType says of the first `size` bytes of `image` as a file.
static void put_binary(const char *name, const char *what, DWORD size) {
    DWORD n, type = 0x77;
    HANDLE h = CreateFileA(name, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(h, image, size, &n, NULL);
    CloseHandle(h);
    printf("%s, %s", name, what);
    P("", GetBinaryTypeA(name, &type)), printf(", type %lx\n", type);
    DeleteFileA(name);
}
/// A DOS header and, at 0x80, `sign`.
static void mz(const char *sign) {
    memset(image, 0, sizeof image);
    IMAGE_DOS_HEADER *d = (void *)image;
    d->e_magic = IMAGE_DOS_SIGNATURE, d->e_cblp = 0x90, d->e_cp = 3, d->e_cparhdr = 4, d->e_maxalloc = 0xFFFF, d->e_sp = 0xB8, d->e_lfarlc = 0x40;
    if (*sign) d->e_lfanew = 0x80, memcpy(image + 0x80, sign, 2);
}
static void pe(WORD machine, int plus, WORD more) {
    mz("PE");
    IMAGE_FILE_HEADER *f = (void *)(image + 0x84);
    BYTE *o = (BYTE *)(f + 1);
    f->Machine = machine, f->NumberOfSections = 1, f->Characteristics = IMAGE_FILE_EXECUTABLE_IMAGE | more;
#define HEADER(type, magic)                                                                                                                                                                                                    \
    {                                                                                                                                                                                                                          \
        type *h = (void *)o;                                                                                                                                                                                                   \
        f->SizeOfOptionalHeader = sizeof *h, h->Magic = magic, h->SizeOfCode = 0x200, h->AddressOfEntryPoint = 0x1000, h->BaseOfCode = 0x1000, h->ImageBase = 0x400000, h->SectionAlignment = 0x1000, h->FileAlignment = 0x200, \
        h->MajorOperatingSystemVersion = 6, h->MajorSubsystemVersion = 6, h->SizeOfImage = 0x2000, h->SizeOfHeaders = 0x200, h->Subsystem = IMAGE_SUBSYSTEM_WINDOWS_CUI, h->NumberOfRvaAndSizes = 16;                             \
    }
    if (plus) HEADER(IMAGE_OPTIONAL_HEADER64, IMAGE_NT_OPTIONAL_HDR64_MAGIC) else HEADER(IMAGE_OPTIONAL_HEADER32, IMAGE_NT_OPTIONAL_HDR32_MAGIC)
    IMAGE_SECTION_HEADER *s = (void *)(o + f->SizeOfOptionalHeader);
    memcpy(s->Name, ".text", 5);
    s->Misc.VirtualSize = 0x10, s->VirtualAddress = 0x1000, s->SizeOfRawData = 0x200, s->PointerToRawData = 0x200, s->Characteristics = IMAGE_SCN_CNT_CODE | IMAGE_SCN_MEM_EXECUTE | IMAGE_SCN_MEM_READ;
    image[0x200] = 0xC3;
}
static void binaries(void) {
    static const struct {
        WORD machine, plus, more;
        const char *what;
    } kinds[] = {{0x14C, 0, 0, "PE of x86"}, {0x14C, 0, IMAGE_FILE_DLL, "DLL of x86"}, {0x8664, 1, 0, "PE of x64"}, {0x8664, 1, IMAGE_FILE_DLL, "DLL of x64"}, {0xAA64, 1, 0, "PE of arm64"}, {0x1C4, 0, 0, "PE of arm"}, {0x200, 1, 0, "PE of ia64"}, {0x8664, 0, 0, "PE of x64 with the 32-bit header"}, {0, 0, 0, "PE of no machine"}};
    DWORD type = 0x77;
    memcpy(image, "MZ", 2);
    put_binary("two.exe", "MZ alone", 2);
    put_binary("two.com", "MZ alone", 2);
    put_binary("empty.exe", "empty", 0);
    put_binary("empty.com", "empty", 0);
    put_binary("empty.pif", "empty", 0);
    put_binary("empty.txt", "empty", 0);
    image[0] = 0xC3;
    put_binary("ret.com", "one byte", 1);
    put_binary("ret.exe", "one byte", 1);
    put_binary("ret.COM", "one byte", 1);
    put_binary("ret.bat", "one byte", 1);
    mz("");
    put_binary("dos.exe", "a DOS header", 0x40);
    put_binary("dos.exe", "a DOS header and more", 0x400);
    put_binary("dos.txt", "a DOS header and more", 0x400);
    mz("PE"), ((IMAGE_DOS_HEADER *)(void *)image)->e_lfanew = 0x4000;
    put_binary("far.exe", "a second header past the end", 0x400);
    for (BYTE system = 0; system < 6; system++) {
        char what[40];
        mz("NE"), image[0x80 + 0x36] = system;
        sprintf(what, "NE of system %d", system);
        put_binary("ne.exe", what, 0x400);
    }
    mz("NE"), image[0x80 + 0x36] = 2, image[0x80 + 0x0D] = 0x80;
    put_binary("ne.dll", "NE, a library", 0x400);
    for (BYTE system = 0; system < 5; system++) {
        char what[40];
        mz("LE"), image[0x80 + 8] = 2, image[0x80 + 10] = system;
        sprintf(what, "LE of system %d", system);
        put_binary("le.exe", what, 0x400);
        image[0x81] = 'X', what[1] = 'X';
        put_binary("lx.exe", what, 0x400);
    }
    for (int i = 0; i < COUNT(kinds); i++) {
        pe(kinds[i].machine, kinds[i].plus, kinds[i].more);
        put_binary("pe.exe", kinds[i].what, 0x400);
    }
    pe(0x14C, 0, 0);
    put_binary("pe.exe", "PE of x86 cut after its headers", 0x200);
    PL("a name of NULL", GetBinaryTypeA(NULL, &type));
    PL("a name of nothing", GetBinaryTypeA("", &type));
    PL("a file that is not there", GetBinaryTypeA("none.exe", &type));
    PL("a folder", GetBinaryTypeA(".", &type));
    char own[MAX_PATH];
    GetModuleFileNameA(NULL, own, sizeof own);
    P("the program itself", GetBinaryTypeA(own, &type)), printf(", type %lx\n", type);
    PL("the program itself, no type asked for", GetBinaryTypeA(own, NULL));
}

F(HRESULT WINAPI, WerRegisterMemoryBlock, (void *, DWORD));
F(HRESULT WINAPI, WerUnregisterMemoryBlock, (void *));
F(HRESULT WINAPI, WerRegisterFile, (const WCHAR *, int, DWORD));
F(HRESULT WINAPI, WerUnregisterFile, (const WCHAR *));
F(HRESULT WINAPI, RegisterApplicationRestart, (const WCHAR *, DWORD));
F(HRESULT WINAPI, UnregisterApplicationRestart, (void));
F(HRESULT WINAPI, GetApplicationRestartSettings, (HANDLE, WCHAR *, DWORD *, DWORD *));

/// Registers up to 1100 blocks or files, prints how many went, and takes them back.
static int many(const char *what, HRESULT (*one)(int), HRESULT (*back)(int)) {
    HRESULT r = S_OK, last = S_OK;
    int n = 0, gone = 0;
    while (n < 1100 && SUCCEEDED(r = one(n))) n++;
    printf("%s: %d, then %lx", what, n, n < 1100 ? r : 0);
    for (int i = 0; back && i < n; i++) SUCCEEDED(r = back(i)) ? gone++ : (last = r);
    if (back) printf("; taken back %d, the last refusal %lx", gone, last);
    printf("\n");
    return n;
}
static BYTE some[70000];
static WCHAR here[MAX_PATH + 40];
static const WCHAR *numbered(int i) {
    static WCHAR w[MAX_PATH + 60];
    swprintf(w, MAX_PATH + 60, L"%ls\\f%d", here, i);
    return w;
}
static HRESULT block(int i) { return pWerRegisterMemoryBlock(some + i, 1); }
static HRESULT block_back(int i) { return pWerUnregisterMemoryBlock(some + i); }
static HRESULT same_block(int i) { return (void)i, pWerRegisterMemoryBlock(some, 1); }
static HRESULT file(int i) { return pWerRegisterFile(numbered(i), 2, 0); }
static HRESULT file_back(int i) { return pWerUnregisterFile(numbered(i)); }

static void limits(void) {
    static const DWORD sizes[] = {0, 1, 0xFFFF, 0x10000, 0x10001, 0x7FFFFFFF};
    if (!HAS(k32, WerRegisterMemoryBlock) || !HAS(k32, WerUnregisterMemoryBlock) || !HAS(k32, WerRegisterFile) || !HAS(k32, WerUnregisterFile)) return;
    GetCurrentDirectoryW(MAX_PATH, here);
    if (which == 0) {
        for (int i = 0; i < COUNT(sizes); i++) {
            printf("a block of %lx", sizes[i]);
            X("", pWerRegisterMemoryBlock(some, sizes[i])), XL(", taken back", pWerUnregisterMemoryBlock(some));
        }
        XL("a block at 0", pWerRegisterMemoryBlock(NULL, 1));
        void *reserved = VirtualAlloc(NULL, 4096, MEM_RESERVE, PAGE_READWRITE);
        X("a block that is only reserved", pWerRegisterMemoryBlock(reserved, 1)), XL(", taken back", pWerUnregisterMemoryBlock(reserved));
        XL("one that is not registered taken back", pWerUnregisterMemoryBlock(some + 5));
        X("one twice", pWerRegisterMemoryBlock(some, 1));
        X("", pWerRegisterMemoryBlock(some, 2));
        X(", taken back", pWerUnregisterMemoryBlock(some)), XL("", pWerUnregisterMemoryBlock(some));
        many("blocks", block, block_back);
        many("the same block", same_block, NULL);
    } else if (which == 1) {
        static const int lengths[] = {200, 258, 259, 260, 261, 300};
        CloseHandle(CreateFileW(numbered(0), GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
        for (int type = 0; type < 6; type++) {
            printf("a file of type %d", type);
            X("", pWerRegisterFile(numbered(0), type, 0)), XL(", taken back", pWerUnregisterFile(numbered(0)));
        }
        for (DWORD flags = 1; flags < 0x20; flags *= 2) {
            printf("a file with the flags %lx", flags);
            X("", pWerRegisterFile(numbered(0), 2, flags)), XL(", taken back", pWerUnregisterFile(numbered(0)));
        }
        XL("a file of NULL", pWerRegisterFile(NULL, 2, 0));
        XL("a file of no name", pWerRegisterFile(L"", 2, 0));
        X("a file that is not there", pWerRegisterFile(numbered(1), 2, 0)), XL(", taken back", pWerUnregisterFile(numbered(1)));
        X("a file by its name alone", pWerRegisterFile(L"f0", 2, 0)), (void)X(", taken back by its path", pWerUnregisterFile(numbered(0))), XL(", by its name", pWerUnregisterFile(L"f0"));
        X("a file twice", pWerRegisterFile(numbered(0), 2, 0));
        X("", pWerRegisterFile(numbered(0), 2, 0));
        X(", taken back", pWerUnregisterFile(numbered(0))), XL("", pWerUnregisterFile(numbered(0)));
        for (int i = 0; i < COUNT(lengths); i++) {
            WCHAR w[320];
            wcscpy(w, L"C:\\");
            for (int k = 3; k < lengths[i]; k++) w[k] = k % 100 ? 'n' : '\\';
            w[lengths[i]] = 0;
            printf("a path of %d characters", lengths[i]);
            X("", pWerRegisterFile(w, 2, 0)), XL(", taken back", pWerUnregisterFile(w));
        }
        many("files", file, file_back);
        many("files that stay", file, NULL);
        many("blocks beside them", block, block_back);
    } else {
        static WCHAR line[1100], got[1100];
        static const int lengths[] = {0, 1, 1022, 1023, 1024, 1025, 1099};
        DWORD n, flags;
        if (!HAS(k32, RegisterApplicationRestart) || !HAS(k32, UnregisterApplicationRestart) || !HAS(k32, GetApplicationRestartSettings)) return;
        XL("taken back before", pUnregisterApplicationRestart());
        n = 1100;
        X("asked before", pGetApplicationRestartSettings(GetCurrentProcess(), got, &n, &flags)), printf(", size %lu\n", n);
        for (int i = 0; i < COUNT(lengths); i++) {
            for (int k = 0; k < lengths[i]; k++) line[k] = 'a';
            line[lengths[i]] = 0;
            printf("a line of %d", lengths[i]);
            X("", pRegisterApplicationRestart(line, 0));
            n = 1100, flags = 0x77, got[0] = 0;
            X(", asked", pGetApplicationRestartSettings(GetCurrentProcess(), got, &n, &flags)), printf(", size %lu, length %d, flags %lx\n", n, (int)wcslen(got), flags);
        }
        X("no line", pRegisterApplicationRestart(NULL, 0));
        n = 1100, got[0] = 'x', got[1] = 0;
        X(", asked", pGetApplicationRestartSettings(GetCurrentProcess(), got, &n, &flags)), printf(", size %lu, ", n), put_w(got, -1), printf("\n");
        for (DWORD f = 1; f < 0x100; f *= 2) {
            printf("the flags %lx", f);
            X("", pRegisterApplicationRestart(L"again", f));
            n = 1100, flags = 0x77;
            X(", asked", pGetApplicationRestartSettings(GetCurrentProcess(), got, &n, &flags)), printf(", flags %lx\n", flags);
        }
        XL("again", pRegisterApplicationRestart(L"again", 0));
        for (DWORD size = 0; size < 8; size++) {
            n = size, flags = 0x77, got[0] = 'x';
            printf("room for %lu of \"again\"", size);
            X("", pGetApplicationRestartSettings(GetCurrentProcess(), got, &n, &flags)), printf(", size %lu, flags %lx, the first %x\n", n, flags, got[0]);
        }
        n = 0;
        X("no buffer", pGetApplicationRestartSettings(GetCurrentProcess(), NULL, &n, NULL)), printf(", size %lu\n", n);
        XL("no process", pGetApplicationRestartSettings(NULL, got, &n, NULL));
        X("taken back", pUnregisterApplicationRestart()), XL(", once more", pUnregisterApplicationRestart());
    }
}

int main(int argc, char **argv) {
    static const Section s[] = {{"address", address}, {"element", element}, {"oem", oem}, {"sha", sha}, {"priority", priority}, {"namespace", name_space}, {"numbers", numbers, 2},
        {"digits", digits, 2}, {"lines", lines, 4}, {"calendars", calendars}, {"widths", widths}, {"edges", edges}, {"stock", stock}, {"sets", sets}, {"arrays", arrays},
        {"missing", missing_file}, {"patterns", patterns}, {"blocks", blocks}, {"redim", redim, 5},
        {"volumes", volumes}, {"expanded", expanded}, {"mailslots", mailslots}, {"streams", streams, 4},
        {"names", names}, {"dcb", dcb}, {"binaries", binaries}, {"limits", limits, 3}};
    return main_of("m11_waves_open_probe", s, COUNT(s), argc, argv);
}
