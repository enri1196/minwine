// level: crt
// link: advapi32
// cflags: -fms-extensions
//
// M11, D1448: kernelbase's functions for locales and texts, where a text changes while it
// is read, where a text is long and where a pointer is bad. Both widths (the 32-bit
// program, m11_wow64_kernelbase_text.c, includes this file).
//
// Asked of Windows too:
//   check T-picture   a picture that grows while a date, a time or a duration is written
//   check T-twice     a time that changes while GetTimeFormatA and GetDateFormatA read it
//   check T-utf8      bytes that change while they are read as UTF-8
//   check T-fold      a text that grows while FoldStringW normalizes it
//   check T-long      lstrcmpA and lstrcmpiA of long texts
//   check T-lstr, T-pages, T-types, T-map, T-sort, T-locale, T-formats
//   check T-items, T-names, T-marks, T-page
//                     what the functions say of odd arguments, and what they write
//   check T-answers   what they say where minwine said something else before D1448
//   check T-flags     how pairs of texts compare under each flag
//   check T-words     more words, their keys and orders: scripts, digits, controls, long texts
//   check T-weights   a sum of the sort keys of every 16 units under each flag
//   check T-units     what becomes of each unit, and of each byte of a code page
// minwine's own:
//   check T-moving    a text whose units change all the time and that ends its page
//   check L-text      what stays open or allocated when a pointer is bad
#include "edges.h"

static volatile LONG stop;
#define EN 0x409
#define UNSET 0xEEEE

// ------------------------------------------------------------ what changes meanwhile

static WCHAR picture_w[80];
static WCHAR unit_of_picture;
// The picture is one letter, and then seventy.
static DWORD WINAPI grows(void *p) {
    (void)p;
    while (!stop) {
        picture_w[1] = 0;
        for (volatile int i = 0; i < 40; i++)
            ;
        picture_w[1] = unit_of_picture;
        for (volatile int i = 0; i < 40; i++)
            ;
    }
    return 0;
}
static int into(int which, WCHAR *out, int room) {
    SYSTEMTIME st = {2024, 2, 4, 1, 1, 2, 3, 4};
    switch (which) {
    case 0: return GetDateFormatW(EN, 0, &st, picture_w, out, room);
    case 1: return GetDateFormatEx(L"en-US", 0, &st, picture_w, out, room, NULL);
    case 2: return GetTimeFormatW(EN, 0, &st, picture_w, out, room);
    case 3: return GetTimeFormatEx(L"en-US", 0, &st, picture_w, out, room);
    default: return GetDurationFormatEx(L"en-US", 0, NULL, 20000000, picture_w, out, room);
    }
}
static void t_picture(void) {
    static const char *const names[] = {"GetDateFormatW", "GetDateFormatEx", "GetTimeFormatW", "GetTimeFormatEx", "GetDurationFormatEx"};
    for (int which = 0; which < 5; which++) {
        WCHAR out[200];
        int n = 0, past = 0;
        // A letter that stands for itself, so that the text is as long as the picture.
        unit_of_picture = '-';
        for (int i = 0; i < 70; i++)
            picture_w[i] = '-';
        stop = 0;
        HANDLE t = run(grows, NULL);
        for (DWORD end = GetTickCount() + 700; GetTickCount() < end; n++) {
            for (int i = 0; i < 200; i++)
                out[i] = UNSET;
            into(which, out, 10);
            past += out[10] != UNSET;
        }
        stop = 1;
        join(t);
        if (past)
            printf("  %s: %d of %d calls wrote past the room\n", names[which], past, n);
        check(!past, "T-picture");
    }
}

static SYSTEMTIME moment;
static DWORD WINAPI passes(void *p) {
    (void)p;
    while (!stop) {
        moment.wHour = 9, moment.wDay = 9;
        for (volatile int i = 0; i < 40; i++)
            ;
        moment.wHour = 10, moment.wDay = 10;
        for (volatile int i = 0; i < 40; i++)
            ;
    }
    return 0;
}
static void t_twice(void) {
    char out[80];
    int none = 0;
    GetLocalTime(&moment);
    moment.wMonth = 1;
    stop = 0;
    HANDLE t = run(passes, NULL);
    for (int i = 0; i < 100000; i++) {
        none += !GetTimeFormatA(EN, 0, &moment, "H:mm", out, 80);
        none += !GetDateFormatA(EN, 0, &moment, "d MMM", out, 80);
    }
    stop = 1;
    join(t);
    if (none)
        printf("  %d of 200000 calls gave nothing\n", none);
    check(!none, "T-twice");
}

static char *shared_a;
#define SHARED 3000
static DWORD WINAPI turns(void *p) {
    static char euros[SHARED];
    (void)p;
    for (int i = 0; i < SHARED; i++)
        euros[i] = "\xE2\x82\xAC"[i % 3];
    while (!stop) {
        memcpy(shared_a, euros, SHARED);
        for (volatile int i = 0; i < 2000; i++)
            ;
        memset(shared_a, 'x', SHARED);
        for (volatile int i = 0; i < 2000; i++)
            ;
    }
    return 0;
}
static void t_utf8_child(void) {
    static const char *const names[] = {"CompareStringA", "LCMapStringA", "FoldStringA", "MultiByteToWideChar"};
    static char out[4 * SHARED];
    static WCHAR wide[SHARED];
    check(GetACP() == CP_UTF8, "the code page");
    shared_a = VirtualAlloc(NULL, 8192, MEM_COMMIT, PAGE_READWRITE);
    HANDLE t = run(turns, NULL);
    for (int which = 0; which < 4; which++) {
        int bad = 0;
        for (int i = 0; i < 4000 && !bad; i++) {
            switch (which) {
            case 0: CompareStringA(EN, LOCALE_USE_CP_ACP, shared_a, SHARED, "x", 1); break;
            case 1: LCMapStringA(EN, LOCALE_USE_CP_ACP | LCMAP_UPPERCASE, shared_a, SHARED, out, sizeof out); break;
            case 2: FoldStringA(MAP_FOLDDIGITS, shared_a, SHARED, out, sizeof out); break;
            case 3: MultiByteToWideChar(CP_UTF8, 0, shared_a, SHARED, wide, SHARED); break;
            }
            bad = i % 20 == 0 && !HeapValidate(GetProcessHeap(), 0, NULL);
        }
        if (bad)
            printf("  %s: the heap is destroyed\n", names[which]);
        check(!bad, "T-utf8");
        if (bad)
            break;
    }
    stop = 1;
    join(t);
}
static void t_utf8(void) { in_utf8("T-utf8-child", "T-utf8"); }

static WCHAR folds[200];
static DWORD WINAPI accents(void *p) {
    (void)p;
    while (!stop) {
        for (int i = 0; i < 200; i++)
            folds[i] = 0xE9;
        for (int i = 0; i < 200; i++)
            folds[i] = 'e';
    }
    return 0;
}
static void t_fold(void) {
    WCHAR out[1000];
    int none = 0;
    stop = 0;
    HANDLE t = run(accents, NULL);
    for (int i = 0; i < 30000; i++)
        none += !FoldStringW(MAP_COMPOSITE, folds, 200, out, 1000);
    stop = 1;
    join(t);
    if (none)
        printf("  %d of 30000 calls gave nothing\n", none);
    check(!none, "T-fold");
}

// ------------------------------------------------------------ long texts

static void t_long(void) {
    static char a[3000], b[3000];
    memset(a, 'x', 2999), memset(b, 'x', 2999);
    check(lstrcmpA(a, b) == 0 && lstrcmpiA(a, b) == 0, "T-long equal");
    b[2000] = 'y';
    check(lstrcmpA(a, b) == -1 && lstrcmpA(b, a) == 1, "T-long lstrcmpA");
    check(lstrcmpiA(a, b) == -1 && lstrcmpiA(b, a) == 1, "T-long lstrcmpiA");
}

// ------------------------------------------------------------ answers

static WCHAR w_out[64];
static char a_out[64];
static void unset(void) {
    memset(w_out, 0xEE, sizeof w_out);
    memset(a_out, 0xEE, sizeof a_out);
}
// What a call wrote: its units, `-` where nothing is.
static void wrote_w(int n) {
    printf(" [");
    for (int i = 0; i < n; i++)
        if (w_out[i] == UNSET)
            printf("-");
        else if (w_out[i] >= 0x20 && w_out[i] < 0x7F)
            printf("%c", w_out[i]);
        else
            printf("<%X>", w_out[i]);
    printf("]\n");
}
static void wrote_a(int n) {
    printf(" [");
    for (int i = 0; i < n; i++)
        if ((BYTE)a_out[i] == 0xEE)
            printf("-");
        else if ((BYTE)a_out[i] >= 0x20 && (BYTE)a_out[i] < 0x7F)
            printf("%c", a_out[i]);
        else
            printf("<%X>", (BYTE)a_out[i]);
    printf("]\n");
}
#define SAID(call)                                                            \
    DWORD c_ = 0;                                                             \
    volatile int r_ = 0;                                                      \
    unset();                                                                  \
    SetLastError(777);                                                        \
    FAULT_CODE(c_, r_ = (int)(call));                                         \
    DWORD e_ = GetLastError();                                                \
    if (c_)                                                                   \
        printf("%s: exception 0x%lX", #call, c_);                             \
    else                                                                      \
        printf("%s: %d, error %lu", #call, r_, e_);
#define W(n, call) do { SAID(call) wrote_w(n); } while (0)
#define A(n, call) do { SAID(call) wrote_a(n); } while (0)
#define N(call) do { SAID(call) printf("\n"); } while (0)
#define NOWHERE_W ((WCHAR *)nowhere)
#define NOWHERE_A ((char *)nowhere)

static void ask_lstr(void) {
    N(lstrlenW(NOWHERE_W));
    N(lstrlenA(NOWHERE_A));
    N(lstrcmpW(NOWHERE_W, L"a"));
    N(lstrcmpW(L"a", NOWHERE_W));
    N(lstrcmpiW(NOWHERE_W, L"a"));
    N(lstrcmpA(NOWHERE_A, "a"));
    N(lstrcmpiA("a", NOWHERE_A));
    N(lstrcmpW(NULL, NULL));
    N(lstrcmpW(NULL, L""));
    N(lstrcmpiA("", NULL));
    W(4, lstrcpyW(w_out, NOWHERE_W) != 0);
    W(4, lstrcpyW(w_out, NULL) != 0);
    N(lstrcpyW(NOWHERE_W, L"ab") != 0);
    N(lstrcpyW(NULL, L"ab") != 0);
    A(4, lstrcpyA(a_out, NOWHERE_A) != 0);
    A(4, lstrcpyA(a_out, NULL) != 0);
    N(lstrcpyA(NOWHERE_A, "ab") != 0);
    W(4, lstrcpynW(w_out, NOWHERE_W, 4) != 0);
    W(4, lstrcpynW(w_out, NULL, 4) != 0);
    W(4, lstrcpynW(w_out, L"abcdef", 3) != 0);
    W(4, lstrcpynW(w_out, L"abcdef", 1) != 0);
    W(4, lstrcpynW(w_out, L"abcdef", 0) != 0);
    W(4, lstrcpynW(w_out, L"abcdef", -1) != 0);
    A(4, lstrcpynA(a_out, NOWHERE_A, 4) != 0);
    A(4, lstrcpynA(a_out, "abcdef", 3) != 0);
    A(4, lstrcpynA(a_out, "abcdef", 0) != 0);
    N(lstrcatW(NOWHERE_W, L"a") != 0);
    N(lstrcatA(NOWHERE_A, "a") != 0);
    N(lstrcatW(NULL, L"a") != 0);
    static const WCHAR *const pairs[][2] = {
        {L"a", L"B"},     {L"A", L"b"},  {L"a", L"A"},         {L"A", L"a"},         {L"_", L"!"},     {L"co-op", L"coop"},
        {L"co-op", L"co_op"}, {L"\xE9", L"f"}, {L"\xE9", L"e"}, {L"\xDF", L"ss"},   {L"\x3042", L"\x30A2"}, {L"a b", L"ab"},
        {L"1", L"10"},    {L"2", L"10"}, {L"", L"a"},          {L"-a", L"b"},        {L"'a", L"a"},    {L"\xC4", L"\xE4"},
        {L"I", L"i"},     {L"\x130", L"i"}, {L"\xFF21", L"A"}, {L"\x3B1", L"\x391"}, {L"e\x301", L"\xE9"}, {L"\x200D", L""},
    };
    for (int i = 0; i < (int)(sizeof pairs / sizeof *pairs); i++) {
        const WCHAR *a = pairs[i][0], *b = pairs[i][1];
        printf("pair %d: lstrcmpW %d %d, lstrcmpiW %d %d\n", i, lstrcmpW(a, b), lstrcmpW(b, a), lstrcmpiW(a, b), lstrcmpiW(b, a));
    }
    static const char *const pairs_a[][2] = {{"a", "B"}, {"_", "!"}, {"\xE9", "f"}, {"\xDF", "ss"}, {"co-op", "coop"}, {"\xC4", "\xE4"}};
    for (int i = 0; i < (int)(sizeof pairs_a / sizeof *pairs_a); i++) {
        const char *a = pairs_a[i][0], *b = pairs_a[i][1];
        printf("pair %d: lstrcmpA %d %d, lstrcmpiA %d %d\n", i, lstrcmpA(a, b), lstrcmpA(b, a), lstrcmpiA(a, b), lstrcmpiA(b, a));
    }
}

static void ask_pages(void) {
    static const DWORD pages[] = {CP_ACP, CP_OEMCP, CP_MACCP, CP_THREAD_ACP, CP_SYMBOL, 437, 1252, 20127, 28591, CP_UTF7, CP_UTF8, 1200, 12345};
    for (int i = 0; i < 13; i++) {
        CPINFOEXA a;
        CPINFOEXW w;
        printf("page %lu: valid %d,", pages[i], IsValidCodePage(pages[i]));
        memset(&a, 0xEE, sizeof a), memset(&w, 0xEE, sizeof w);
        SetLastError(777);
        BOOL r = GetCPInfoExA(pages[i], 0, &a);
        printf(" A %d error %lu", r, GetLastError());
        if (r)
            printf(" max %u default %02X%02X lead %02X%02X unicode %04X page %u name \"%s\"", a.MaxCharSize, a.DefaultChar[0], a.DefaultChar[1],
                   a.LeadByte[0], a.LeadByte[1], a.UnicodeDefaultChar, a.CodePage, a.CodePageName);
        SetLastError(777);
        r = GetCPInfoExW(pages[i], 0, &w);
        printf(", W %d error %lu", r, GetLastError());
        if (r)
            printf(" name \"%ls\", its end %04X", w.CodePageName, w.CodePageName[MAX_PATH - 1]);
        printf("\n");
        for (DWORD flags = 1; flags <= 0x400; flags <<= 1) {
            WCHAR to[8];
            char b[8];
            BOOL used;
            SetLastError(777);
            int n = MultiByteToWideChar(pages[i], flags, "ab", 2, to, 8);
            DWORD e = GetLastError();
            SetLastError(777);
            int m = WideCharToMultiByte(pages[i], flags, L"ab", 2, b, 8, NULL, NULL);
            DWORD f = GetLastError();
            SetLastError(777);
            int o = WideCharToMultiByte(pages[i], flags, L"ab", 2, b, 8, "x", &used);
            printf("page %lu, flags %lX: %d error %lu, %d error %lu, %d error %lu\n", pages[i], flags, n, e, m, f, o, GetLastError());
        }
    }
    N(GetCPInfoExW(1252, 1, (CPINFOEXW *)w_out));
    N(GetCPInfo(1252, (CPINFO *)nowhere));
    N(GetCPInfo(1252, NULL));
    N(GetCPInfoExW(1252, 0, NULL));
    N(GetCPInfoExA(1252, 0, (CPINFOEXA *)nowhere));
    BOOL used = 7;
    W(6, MultiByteToWideChar(1252, 0, "abcd", 4, w_out, 2));
    W(6, MultiByteToWideChar(1252, 0, "abcd", -1, w_out, 4));
    W(6, MultiByteToWideChar(437, 0, "abcd", 4, w_out, 2));
    W(6, MultiByteToWideChar(20127, 0, "a\x80\xE9", 3, w_out, 4));
    W(6, MultiByteToWideChar(20127, MB_ERR_INVALID_CHARS, "a\x80\xE9", 3, w_out, 4));
    W(6, MultiByteToWideChar(1252, MB_ERR_INVALID_CHARS, "a\x81\x9D", 3, w_out, 4));
    W(6, MultiByteToWideChar(1252, 0, "a\x81\x9D", 3, w_out, 4));
    W(6, MultiByteToWideChar(CP_UTF8, 0, "abcd", 4, w_out, 2));
    W(6, MultiByteToWideChar(CP_UTF8, 0, "ab\xE2\x82\xAC""d", 6, w_out, 2));
    W(6, MultiByteToWideChar(CP_UTF8, 0, "a\xF0\x9F\x98\x80", 5, w_out, 2));
    W(6, MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, "ab\xFF""d", 4, w_out, 5));
    W(6, MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, "abc\xFF""d", 5, w_out, 2));
    W(6, MultiByteToWideChar(CP_UTF8, 0, "abcd", -2, w_out, 6));
    W(6, MultiByteToWideChar(CP_UTF8, 0, "abcd", 0, w_out, 6));
    W(6, MultiByteToWideChar(CP_UTF8, 0, "abcd", 4, w_out, -1));
    W(6, MultiByteToWideChar(12345, 0, "abcd", 0, w_out, -1));
    W(6, MultiByteToWideChar(CP_UTF8, 0x100, "abcd", 0, w_out, -1));
    N(MultiByteToWideChar(CP_UTF8, 0, "abcd", 4, NULL, 6));
    N(MultiByteToWideChar(CP_UTF8, 0, "abcd", 4, NOWHERE_W, 6));
    N(MultiByteToWideChar(1252, 0, "abcd", 4, NOWHERE_W, 6));
    N(MultiByteToWideChar(1252, 0, NOWHERE_A, 4, w_out, 6));
    N(MultiByteToWideChar(1252, 0, NOWHERE_A, 4, NULL, 0));
    N(MultiByteToWideChar(1252, 0, NOWHERE_A, -1, NULL, 0));
    N(MultiByteToWideChar(CP_UTF8, 0, NOWHERE_A, 4, w_out, 6));
    memcpy(a_out, "abcd", 5);
    N(MultiByteToWideChar(1252, 0, (char *)w_out, 4, w_out, 6));
    A(6, WideCharToMultiByte(1252, 0, L"abcd", 4, a_out, 2, NULL, NULL));
    A(6, WideCharToMultiByte(1252, 0, L"a\x3042" L"cd", 4, a_out, 2, NULL, &used));
    printf("used %d\n", used), used = 7;
    A(6, WideCharToMultiByte(1252, 0, L"a\x3042" L"cd", 4, NULL, 0, NULL, &used));
    printf("used %d\n", used), used = 7;
    A(6, WideCharToMultiByte(1252, 0, L"a\x3042" L"cd", 4, a_out, 6, "\0", &used));
    printf("used %d\n", used), used = 7;
    A(6, WideCharToMultiByte(1252, 0, L"abcd", 4, a_out, 6, NOWHERE_A, &used));
    A(6, WideCharToMultiByte(1252, 0, L"abcd", 4, a_out, 6, NULL, (BOOL *)nowhere));
    A(6, WideCharToMultiByte(1252, 0, L"\xD83D\xDE00z", 3, a_out, 6, NULL, NULL));
    A(6, WideCharToMultiByte(20127, 0, L"a\xE9z", 3, a_out, 6, NULL, NULL));
    A(6, WideCharToMultiByte(20127, WC_NO_BEST_FIT_CHARS, L"a\xE9z", 3, a_out, 6, NULL, NULL));
    A(6, WideCharToMultiByte(CP_UTF8, 0, L"abcd", 4, a_out, 2, NULL, NULL));
    A(6, WideCharToMultiByte(CP_UTF8, 0, L"a\x20AC" L"b", 3, a_out, 3, NULL, NULL));
    A(6, WideCharToMultiByte(CP_UTF8, 0, L"a\xD83Dz", 3, a_out, 6, NULL, NULL));
    A(6, WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, L"a\xD83Dz", 3, a_out, 6, NULL, NULL));
    A(6, WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, L"ab\xD83Dz", 4, a_out, 1, NULL, NULL));
    A(6, WideCharToMultiByte(CP_UTF8, 0, L"abcd", 4, a_out, 6, "x", NULL));
    A(6, WideCharToMultiByte(CP_UTF8, 0, L"abcd", 4, a_out, 6, NULL, &used));
    A(6, WideCharToMultiByte(CP_UTF8, 0x40, L"abcd", 4, a_out, 6, "x", NULL));
    A(6, WideCharToMultiByte(1252, 0, L"abcd", -2, a_out, 6, NULL, NULL));
    N(WideCharToMultiByte(1252, 0, L"abcd", 4, NOWHERE_A, 6, NULL, NULL));
    N(WideCharToMultiByte(1252, 0, NOWHERE_W, 4, a_out, 6, NULL, NULL));
    N(WideCharToMultiByte(1252, 0, NOWHERE_W, 4, NULL, 0, NULL, NULL));
    // What run B34 left open.
    used = 7;
    A(6, WideCharToMultiByte(CP_UTF8, 0, L"abcd", 4, a_out, 6, NULL, &used));
    printf("used %d\n", used), used = 7;
    A(6, WideCharToMultiByte(CP_UTF8, 0, L"a\xD83Dz", 3, a_out, 6, NULL, &used));
    printf("used %d\n", used), used = 7;
    A(6, WideCharToMultiByte(CP_UTF8, 0, L"a\xD83Dz", 3, a_out, 6, "x", &used));
    printf("used %d\n", used), used = 7;
    A(6, WideCharToMultiByte(CP_UTF8, 0, L"abcd", 4, a_out, 2, NULL, &used));
    printf("used %d\n", used), used = 7;
    A(6, WideCharToMultiByte(CP_UTF8, 0, L"abcd", 4, NULL, 0, NULL, &used));
    printf("used %d\n", used), used = 7;
    A(6, WideCharToMultiByte(1252, 0, L"ab\x3042", 3, a_out, 2, NULL, &used));
    printf("used %d, by a character that does not fit\n", used), used = 7;
    A(6, WideCharToMultiByte(1252, 0, L"abcd", 0, a_out, 6, NULL, &used));
    printf("used %d, by an error\n", used);
    A(6, WideCharToMultiByte(CP_UTF8, 0, L"abcd", 4, a_out, 6, NOWHERE_A, NULL));
    A(6, WideCharToMultiByte(CP_UTF8, 0, L"abcd", 4, a_out, 6, NULL, (BOOL *)nowhere));
    memcpy(a_out, "abcd", 5);
    N(MultiByteToWideChar(1252, 0, a_out, 4, (WCHAR *)a_out, 0));
    N(WideCharToMultiByte(1252, 0, w_out, 4, (char *)w_out, 0, NULL, NULL));
    N(WideCharToMultiByte(1252, 0, w_out, 4, (char *)w_out, 6, NULL, NULL));
    N(IsValidCodePage(12345));
    N(GetACP());
    N(GetOEMCP());
    CPINFOEXA tail;
    memset(&tail, 0xEE, sizeof tail);
    GetCPInfoExA(1252, 0, &tail);
    printf("GetCPInfoExA: behind the name %02X, at its end %02X\n", (BYTE)tail.CodePageName[60], (BYTE)tail.CodePageName[MAX_PATH - 1]);
}

static void ask_types(void) {
    W(4, GetStringTypeW(CT_CTYPE1, L"a1 ", 3, w_out));
    W(6, GetStringTypeW(CT_CTYPE1, L"a1 ", -1, w_out));
    W(6, GetStringTypeW(CT_CTYPE1, L"a1 ", -2, w_out));
    W(4, GetStringTypeW(CT_CTYPE1, L"a1 ", 0, w_out));
    W(4, GetStringTypeW(CT_CTYPE2, L"a1 ", 0, w_out));
    W(4, GetStringTypeW(CT_CTYPE3, L"a1 ", 0, w_out));
    W(4, GetStringTypeW(3, L"a1 ", 3, w_out));
    W(4, GetStringTypeW(0, L"a1 ", 3, w_out));
    W(4, GetStringTypeW(3, L"a1 ", 0, w_out));
    N(GetStringTypeW(CT_CTYPE1, NULL, 3, w_out));
    N(GetStringTypeW(CT_CTYPE1, L"a1 ", 3, NULL));
    N(GetStringTypeW(CT_CTYPE1, w_out, 3, w_out));
    N(GetStringTypeW(CT_CTYPE1, NOWHERE_W, 3, w_out));
    N(GetStringTypeW(CT_CTYPE1, L"a1 ", 3, NOWHERE_W));
    W(4, GetStringTypeA(EN, CT_CTYPE1, "a1 ", 3, w_out));
    W(4, GetStringTypeA(EN, CT_CTYPE1, "a1 ", 0, w_out));
    W(4, GetStringTypeA(0x12345, CT_CTYPE1, "a1 ", 3, w_out));
    N(GetStringTypeA(EN, CT_CTYPE1, NOWHERE_A, 3, w_out));
    N(GetStringTypeA(EN, CT_CTYPE1, "a1 ", 3, NOWHERE_W));
    W(4, GetStringTypeExW(0x12345, CT_CTYPE1, L"a1 ", 3, w_out));
    W(4, GetStringTypeExA(EN, CT_CTYPE1, "a1 ", 3, w_out));
}

static void ask_map(void) {
    W(6, LCMapStringW(EN, LCMAP_UPPERCASE, L"abcd", 4, w_out, 2));
    W(6, LCMapStringW(EN, LCMAP_UPPERCASE, L"abcd", 4, NULL, 0));
    W(6, LCMapStringW(EN, LCMAP_UPPERCASE, L"abcd", -1, w_out, 6));
    W(6, LCMapStringW(EN, LCMAP_UPPERCASE, L"abcd", -2, w_out, 6));
    W(6, LCMapStringW(EN, LCMAP_UPPERCASE, L"abcd", 0, w_out, 6));
    W(6, LCMapStringW(EN, LCMAP_UPPERCASE, L"abcd", 4, w_out, -1));
    W(6, LCMapStringW(EN, LCMAP_UPPERCASE, L"abcd", 4, NULL, 6));
    W(6, LCMapStringW(EN, 0, L"abcd", 4, w_out, 6));
    W(6, LCMapStringW(EN, LCMAP_LINGUISTIC_CASING, L"abcd", 4, w_out, 6));
    W(6, LCMapStringW(EN, LCMAP_TITLECASE, L"ab cd", 5, w_out, 6));
    W(6, LCMapStringW(EN, LCMAP_FULLWIDTH, L"ab", 2, w_out, 6));
    W(6, LCMapStringW(EN, LCMAP_FULLWIDTH | LCMAP_UPPERCASE, L"ab", 2, w_out, 6));
    W(6, LCMapStringW(EN, LCMAP_HALFWIDTH, L"\xFF21\xFF22", 2, w_out, 6));
    W(6, LCMapStringW(EN, LCMAP_HALFWIDTH | LCMAP_FULLWIDTH, L"ab", 2, w_out, 6));
    W(6, LCMapStringW(EN, LCMAP_HIRAGANA, L"\x30A2", 1, w_out, 6));
    W(6, LCMapStringW(EN, LCMAP_KATAKANA, L"\x3042", 1, w_out, 6));
    W(6, LCMapStringW(EN, NORM_IGNORECASE, L"aB", 2, w_out, 6));
    W(6, LCMapStringW(EN, NORM_IGNORENONSPACE, L"a\x301" L"b\xE9", 4, w_out, 6));
    W(6, LCMapStringW(EN, NORM_IGNORESYMBOLS, L"a-b_c", 5, w_out, 6));
    W(6, LCMapStringW(EN, NORM_IGNORESYMBOLS | LCMAP_UPPERCASE, L"a-b_c", 5, w_out, 6));
    W(6, LCMapStringW(EN, LCMAP_UPPERCASE | LCMAP_BYTEREV, L"ab", 2, w_out, 6));
    W(6, LCMapStringW(EN, LCMAP_BYTEREV, L"ab", 2, w_out, 6));
    W(6, LCMapStringW(EN, LCMAP_SORTHANDLE, L"ab", 2, w_out, 6));
    W(6, LCMapStringW(EN, LCMAP_HASH, L"ab", 2, w_out, 6));
    W(6, LCMapStringW(EN, LCMAP_SORTKEY | LCMAP_UPPERCASE, L"ab", 2, w_out, 6));
    W(6, LCMapStringW(0x12345, LCMAP_UPPERCASE, L"ab", 2, w_out, 6));
    W(6, LCMapStringW(0x407, LCMAP_UPPERCASE, L"ab", 2, w_out, 6));
    W(6, LCMapStringW(LOCALE_INVARIANT, LCMAP_UPPERCASE, L"\xE9\xDF", 2, w_out, 6));
    W(6, LCMapStringEx(L"en-US", LCMAP_UPPERCASE, L"\xD801\xDC28\xD801\xDC4F", 4, w_out, 6, NULL, NULL, 0));
    W(6, LCMapStringEx(L"en-US", LCMAP_LOWERCASE, L"\xD801\xDC00\xD801\xDC27", 4, w_out, 6, NULL, NULL, 0));
    W(6, LCMapStringEx(L"", LCMAP_UPPERCASE, L"\xD801\xDC28", 2, w_out, 6, NULL, NULL, 0));
    W(6, LCMapStringEx(L"en-US", LCMAP_UPPERCASE | LCMAP_LINGUISTIC_CASING, L"\xD801\xDC28i\xDF", 4, w_out, 6, NULL, NULL, 0));
    W(6, LCMapStringEx(L"en-US", LCMAP_UPPERCASE, L"\xD83A\xDD22\xD803\xDCC0", 4, w_out, 6, NULL, NULL, 0));
    W(6, LCMapStringEx(L"en", LCMAP_UPPERCASE, L"ab", 2, w_out, 6, NULL, NULL, 0));
    W(6, LCMapStringEx(L"EN-us", LCMAP_UPPERCASE, L"ab", 2, w_out, 6, NULL, NULL, 0));
    W(6, LCMapStringEx(L"xx-YY", LCMAP_UPPERCASE, L"ab", 2, w_out, 6, NULL, NULL, 0));
    W(6, LCMapStringEx(L"no locale", LCMAP_UPPERCASE, L"ab", 2, w_out, 6, NULL, NULL, 0));
    W(6, LCMapStringEx(L"en-US", LCMAP_UPPERCASE, L"ab", 2, w_out, 6, NULL, nowhere, 0));
    W(6, LCMapStringEx(L"en-US", LCMAP_UPPERCASE, L"ab", 2, w_out, 6, NULL, NULL, 1));
    W(6, LCMapStringEx(L"en-US", LCMAP_UPPERCASE, L"ab", 2, w_out, 6, (NLSVERSIONINFO *)nowhere, NULL, 0));
    N(LCMapStringW(EN, LCMAP_UPPERCASE, NULL, 2, w_out, 6));
    N(LCMapStringW(EN, LCMAP_UPPERCASE, NOWHERE_W, 2, w_out, 6));
    N(LCMapStringW(EN, LCMAP_UPPERCASE, L"ab", 2, NOWHERE_W, 6));
    N(LCMapStringEx(NOWHERE_W, LCMAP_UPPERCASE, L"ab", 2, w_out, 6, NULL, NULL, 0));
    A(6, LCMapStringA(EN, LCMAP_UPPERCASE, "abcd", 4, a_out, 2));
    A(6, LCMapStringA(EN, LCMAP_UPPERCASE, "a\xE9\xFF", 3, a_out, 6));
    A(6, LCMapStringA(EN, LCMAP_UPPERCASE, "abcd", 0, a_out, 6));
    A(6, LCMapStringA(0x12345, LCMAP_UPPERCASE, "abcd", 4, a_out, 6));
    A(6, LCMapStringA(EN, 0, "abcd", 4, a_out, 6));
    // The text in its own place, and one unit further.
    lstrcpyW(w_out, L"abcdef");
    SetLastError(777);
    int r = LCMapStringW(EN, LCMAP_UPPERCASE, w_out, 6, w_out, 6);
    printf("in place: %d, error %lu", r, GetLastError()), wrote_w(6);
    lstrcpyW(w_out, L"abcdef");
    SetLastError(777), r = LCMapStringW(EN, LCMAP_UPPERCASE, w_out, 6, w_out + 1, 6);
    printf("one further: %d, error %lu", r, GetLastError()), wrote_w(8);
    lstrcpyW(w_out, L"abcdef");
    SetLastError(777), r = LCMapStringW(EN, LCMAP_FULLWIDTH, w_out, 6, w_out, 6);
    printf("in place, wide: %d, error %lu", r, GetLastError()), wrote_w(6);
}

// What becomes of every unit, and which bytes of the code pages are which units and back.
static void ask_units(void) {
    static const struct {
        DWORD flags;
        const char *name;
    } maps[] = {{LCMAP_UPPERCASE, "upper"},
                {LCMAP_LOWERCASE, "lower"},
                {LCMAP_UPPERCASE | LCMAP_LINGUISTIC_CASING, "upper, linguistic"},
                {LCMAP_LOWERCASE | LCMAP_LINGUISTIC_CASING, "lower, linguistic"},
                {LCMAP_TITLECASE, "title"},
                {LCMAP_FULLWIDTH, "full"},
                {LCMAP_HALFWIDTH, "half"},
                {LCMAP_HIRAGANA, "hiragana"},
                {LCMAP_KATAKANA, "katakana"}};
    static const WCHAR *const names[] = {L"en-US", L""};
    for (int l = 0; l < 2; l++)
        for (int m = 0; m < 9; m++) {
            int all = 0;
            printf("units, %ls, %s:", names[l], maps[m].name);
            for (int c = 1; c < 0x10000; c++) {
                WCHAR from = c, to[8];
                int n = LCMapStringEx(names[l], maps[m].flags, &from, 1, to, 8, NULL, NULL, 0);
                if (n == 1 && to[0] == from)
                    continue;
                if (!n) {
                    printf(" %04X fails with %lu", c, GetLastError());
                    break;
                }
                printf(" %04X", c), all++;
                for (int i = 0; i < n; i++)
                    printf("%c%04X", i ? '+' : '>', to[i]);
            }
            printf("; %d\n", all);
        }
    printf("units, not equal to their capital without the case:");
    for (int c = 0; c < 0x10000; c++) {
        WCHAR a = c, b = c;
        LCMapStringEx(L"", LCMAP_UPPERCASE, &a, 1, &b, 1, NULL, NULL, 0);
        if (CompareStringOrdinal(&a, 1, &b, 1, TRUE) != CSTR_EQUAL)
            printf(" %04X", c);
    }
    printf("\n");
    static const UINT pages[] = {1252, 437, 20127, 28591, 10000};
    for (int p = 0; p < 5; p++) {
        printf("bytes of %u:", pages[p]);
        for (int c = 0; c < 256; c++) {
            char b = c;
            WCHAR w = 0xEEEE;
            MultiByteToWideChar(pages[p], 0, &b, 1, &w, 1);
            if (w != c)
                printf(" %02X>%04X", c, w);
        }
        printf("\nunits in %u:", pages[p]);
        for (int c = 0; c < 0x10000; c++) {
            WCHAR w = c, back = 0;
            char b = 0;
            BOOL lost = FALSE;
            int n = WideCharToMultiByte(pages[p], 0, &w, 1, &b, 1, NULL, &lost);
            if (n == 1 && !lost && MultiByteToWideChar(pages[p], 0, &b, 1, &back, 1) == 1 && back != w)
                printf(" %04X>%02X", c, (BYTE)b);
        }
        printf("\n");
    }
}

static const struct {
    DWORD flags;
    const char *name;
} compares[] = {
    {0, "0"},
    {NORM_IGNORECASE, "NORM_IGNORECASE"},
    {NORM_IGNORENONSPACE, "NORM_IGNORENONSPACE"},
    {NORM_IGNORESYMBOLS, "NORM_IGNORESYMBOLS"},
    {NORM_IGNOREKANATYPE, "NORM_IGNOREKANATYPE"},
    {NORM_IGNOREWIDTH, "NORM_IGNOREWIDTH"},
    {SORT_STRINGSORT, "SORT_STRINGSORT"},
    {SORT_DIGITSASNUMBERS, "SORT_DIGITSASNUMBERS"},
    {LINGUISTIC_IGNORECASE, "LINGUISTIC_IGNORECASE"},
    {LINGUISTIC_IGNOREDIACRITIC, "LINGUISTIC_IGNOREDIACRITIC"},
    {NORM_LINGUISTIC_CASING, "NORM_LINGUISTIC_CASING"},
    {NORM_IGNORECASE | NORM_IGNORENONSPACE | NORM_IGNOREKANATYPE | NORM_IGNOREWIDTH, "all but symbols"},
    {NORM_IGNORECASE | SORT_DIGITSASNUMBERS, "the case and digits"},
};
static const WCHAR *const words[] = {
    L"a", L"A", L"b", L"\xE1", L"a\x301", L"\xC1", L"_", L"!", L"$", L"-", L"'", L" ", L"", L"co-op", L"coop", L"co_op", L"CO-OP",
    L"\xDF", L"ss", L"SS", L"\xC6", L"ae", L"AE", L"\x3042", L"\x30A2", L"\xFF71", L"\xFF21", L"\xFF41", L"1", L"01", L"2", L"10",
    L"a2", L"a10", L"file 9", L"file 10", L"\x660", L"\xBC", L"I", L"i", L"\x130", L"\x131", L"\x3B1", L"\x391", L"\x3AC", L"\x436",
    L"\x416", L"\x4E2D", L"\xAC00", L"\x200D", L"\xAD", L"\xFFFE", L"\xD83D\xDE00", L"a\0b", L"it's", L"its", L"a b", L"ab",
    L"\x301", L"\x2460", L"\x20AC", L"\xBD",
};
#define WORDS (int)(sizeof words / sizeof *words)
// The sort keys with each flag, and how the words compare: a letter for each pair.
static void ask_sort(void) {
    for (int f = 0; f < (int)(sizeof compares / sizeof *compares); f++) {
        for (int i = 0; i < WORDS; i++) {
            BYTE key[200];
            SetLastError(777);
            int n = LCMapStringW(EN, LCMAP_SORTKEY | compares[f].flags, words[i], -1, (WCHAR *)key, sizeof key);
            if (!n) {
                printf("key, %s, word %d: error %lu\n", compares[f].name, i, GetLastError());
                break;
            }
            printf("key, %s, word %d:", compares[f].name, i);
            for (int k = 0; k < n; k++)
                printf(" %02X", key[k]);
            printf("\n");
        }
        for (int invariant = 0; invariant < 2; invariant++) {
            printf("order, %s%s:", compares[f].name, invariant ? ", invariant" : "");
            for (int i = 0; i < WORDS; i++) {
                printf(" ");
                for (int k = 0; k < WORDS; k++)
                    printf("%c", "0<=>"[CompareStringW(invariant ? LOCALE_INVARIANT : EN, compares[f].flags, words[i], -1, words[k], -1) & 3]);
            }
            printf("\n");
        }
    }
    N(CompareStringW(EN, 0, L"a", 0, L"b", 0));
    N(CompareStringW(EN, 0, L"ab", 1, L"ac", 1));
    N(CompareStringW(EN, 0, L"a\0b", 3, L"a\0c", 3));
    N(CompareStringW(EN, 0, L"a\0", 2, L"a", 1));
    N(CompareStringW(EN, 0, L"ab", -2, L"ab", -1));
    N(CompareStringW(EN, 0, NULL, 0, L"a", 1));
    N(CompareStringW(EN, 0x100, L"a", 1, L"a", 1));
    N(CompareStringW(0x12345, 0, L"a", 1, L"a", 1));
    N(CompareStringW(0x12345, 0x100, L"a", 1, L"a", 1));
    N(CompareStringW(EN, 0, NOWHERE_W, 1, L"a", 1));
    N(CompareStringA(EN, 0, "a", 0, "b", 0));
    N(CompareStringA(EN, 0, "\xDF", 1, "ss", 2));
    N(CompareStringA(EN, 0x100, "a", 1, "b", 1));
    N(CompareStringA(EN, 0, "a", 1, NOWHERE_A, 1));
    N(CompareStringOrdinal(L"a", 1, L"B", 1, FALSE));
    N(CompareStringOrdinal(L"a", 1, L"B", 1, TRUE));
    N(CompareStringOrdinal(L"\xE9", 1, L"\xC9", 1, TRUE));
    N(CompareStringOrdinal(L"\x10D0", 1, L"\x1C90", 1, TRUE));
    N(CompareStringOrdinal(L"a", -2, L"a", -1, TRUE));
    N(CompareStringOrdinal(NULL, 0, L"a", 1, TRUE));
    N(CompareStringOrdinal(NOWHERE_W, 1, L"a", 1, TRUE));
}

static BOOL CALLBACK locale_name(WCHAR *name) {
    printf(" %ls", name);
    return TRUE;
}
static void ask_locale(void) {
    static const struct {
        DWORD type;
        int room;
    } items[] = {{LOCALE_SDECIMAL, 0},        {LOCALE_SDECIMAL, 1},          {LOCALE_SDECIMAL, 2},        {LOCALE_SDECIMAL, -1},
                 {LOCALE_SSHORTDATE, 4},      {LOCALE_SENGCOUNTRY, 4},       {LOCALE_IDIGITS, 1},         {0x0FFF, 10},
                 {0, 10},                     {LOCALE_IDIGITS | LOCALE_RETURN_NUMBER, 0}, {LOCALE_IDIGITS | LOCALE_RETURN_NUMBER, 1},
                 {LOCALE_IDIGITS | LOCALE_RETURN_NUMBER, 2}, {LOCALE_IDIGITS | LOCALE_RETURN_NUMBER, 4},
                 {LOCALE_SDECIMAL | LOCALE_RETURN_NUMBER, 4}, {LOCALE_SMONTHNAME1 | LOCALE_RETURN_GENITIVE_NAMES, 20},
                 {LOCALE_SDECIMAL | LOCALE_RETURN_GENITIVE_NAMES, 20}};
    static const LCID locales[] = {EN, LOCALE_INVARIANT, 0x12345};
    for (int l = 0; l < 3; l++)
        for (int i = 0; i < (int)(sizeof items / sizeof *items); i++) {
            printf("locale %lX, item %lX, room %d: ", locales[l], items[i].type, items[i].room);
            W(10, GetLocaleInfoW(locales[l], items[i].type, w_out, items[i].room));
            printf("locale %lX, item %lX, room %d: ", locales[l], items[i].type, items[i].room);
            A(10, GetLocaleInfoA(locales[l], items[i].type, a_out, items[i].room));
        }
    N(GetLocaleInfoW(EN, LOCALE_SDECIMAL, NULL, 4));
    N(GetLocaleInfoW(EN, LOCALE_SDECIMAL, NOWHERE_W, 4));
    N(GetLocaleInfoW(EN, LOCALE_SDECIMAL, NOWHERE_W, 0));
    W(8, GetLocaleInfoEx(L"no locale", LOCALE_SDECIMAL, w_out, 4));
    W(8, GetLocaleInfoEx(L"en", LOCALE_SNAME, w_out, 8));
    W(8, GetLocaleInfoEx(L"EN-us", LOCALE_SNAME, w_out, 8));
    W(8, GetLocaleInfoEx(NULL, LOCALE_SNAME, w_out, 8));
    W(8, GetUserDefaultLocaleName(w_out, 0));
    W(8, GetUserDefaultLocaleName(w_out, 3));
    W(8, GetUserDefaultLocaleName(w_out, -1));
    W(8, GetUserDefaultLocaleName(NULL, 8));
    W(8, GetSystemDefaultLocaleName(w_out, 0));
    W(8, GetSystemDefaultLocaleName(w_out, 3));
    W(8, GetSystemDefaultLocaleName(NULL, 8));
    W(8, LCIDToLocaleName(EN, w_out, 3, 0));
    W(8, LCIDToLocaleName(EN, w_out, -1, 0));
    W(8, LCIDToLocaleName(EN, NULL, 8, 0));
    W(8, LCIDToLocaleName(LOCALE_INVARIANT, w_out, 8, 0));
    W(8, LCIDToLocaleName(0x12345, w_out, 8, 0));
    W(8, LCIDToLocaleName(EN, w_out, 8, 0x1234));
    N(LocaleNameToLCID(L"en-US", 0x1234));
    N(LocaleNameToLCID(L"en", 0));
    N(LocaleNameToLCID(L"en", LOCALE_ALLOW_NEUTRAL_NAMES));
    N(LocaleNameToLCID(L"no locale", 0));
    N(LocaleNameToLCID(NOWHERE_W, 0));
    N(IsValidLocaleName(NULL));
    N(IsValidLocaleName(L"en"));
    N(IsValidLocaleName(L"no locale"));
    N(IsValidLocaleName(LOCALE_NAME_SYSTEM_DEFAULT));
    N(IsValidLocale(EN, 0));
    N(IsValidLocale(EN, 3));
    N(IsValidLocale(EN, 4));
    N(IsValidLocale(LOCALE_INVARIANT, LCID_INSTALLED));
    N(IsValidLocale(LOCALE_USER_DEFAULT, LCID_INSTALLED));
    N(IsValidLocale(9, LCID_INSTALLED));
    N(IsValidLocale(0x12345, LCID_INSTALLED));
    LCID was = GetThreadLocale();
    static const LCID threads[] = {0, 9, 0x400, 0x800, 0xC00, 0x1000, 0x7F, 0x409, 0x12345, 0x10407};
    for (int i = 0; i < 10; i++) {
        SetLastError(777);
        BOOL r = SetThreadLocale(threads[i]);
        printf("SetThreadLocale(%lX): %d, error %lu, then %lX\n", threads[i], r, GetLastError(), GetThreadLocale());
        SetThreadLocale(was);
    }
    N(EnumSystemLocalesW(NULL, 0));
    N(EnumSystemLocalesW(locale_name, 8));
    N(EnumSystemLocalesW(locale_name, 3));
    N(EnumSystemLocalesW(locale_name, LCID_ALTERNATE_SORTS) & 1);
    W(8, ResolveLocaleName(L"en", w_out, 3));
    W(8, ResolveLocaleName(L"en", w_out, -1));
    W(8, ResolveLocaleName(L"en", NULL, 3));
    W(8, ResolveLocaleName(L"no locale", w_out, 8));
    N(ResolveLocaleName(NOWHERE_W, w_out, 8));
}

static void ask_formats(void) {
    SYSTEMTIME st = {2024, 2, 4, 1, 13, 2, 3, 4}, bad = {2024, 13, 4, 1, 25, 2, 3, 4};
    W(8, GetDateFormatW(EN, 0, &st, L"dMMM", w_out, 3));
    W(8, GetDateFormatW(EN, 0, &st, L"dMMM", w_out, 0));
    W(8, GetDateFormatW(EN, 0, &st, L"dMMM", w_out, -1));
    W(8, GetDateFormatW(EN, 0, &st, L"dMMM", NULL, 8));
    W(8, GetDateFormatW(EN, 0, &st, L"", w_out, 8));
    W(8, GetDateFormatW(EN, 0, &bad, L"d", w_out, 8));
    W(8, GetDateFormatW(0x12345, 0x4000, &bad, L"d", w_out, 8));
    W(8, GetDateFormatW(EN, 0x4000, &bad, L"d", w_out, 8));
    W(8, GetDateFormatW(EN, LOCALE_NOUSEROVERRIDE, &st, L"d", w_out, 8));
    W(12, GetDateFormatW(EN, DATE_LTRREADING, &st, L"d", w_out, 12));
    W(12, GetDateFormatW(EN, DATE_LTRREADING, &st, NULL, w_out, 16));
    N(GetDateFormatW(EN, 0, (SYSTEMTIME *)nowhere, L"d", w_out, 8));
    N(GetDateFormatW(EN, 0, &st, NOWHERE_W, w_out, 8));
    N(GetDateFormatW(EN, 0, &st, L"d", NOWHERE_W, 8));
    N(GetDateFormatW(EN, 0, &st, L"dddd", NOWHERE_W, 3));
    A(8, GetDateFormatA(EN, 0, &st, "dMMM", a_out, 3));
    A(8, GetDateFormatA(EN, 0, &st, "dMMM", a_out, 0));
    A(8, GetDateFormatA(EN, 0, &bad, "d", a_out, 8));
    N(GetDateFormatA(EN, 0, &st, NOWHERE_A, a_out, 8));
    N(GetDateFormatA(EN, 0, &st, "d", NOWHERE_A, 8));
    W(8, GetTimeFormatW(EN, 0, &st, L"H:mm", w_out, 3));
    W(8, GetTimeFormatW(EN, 0, &bad, L"H:mm", w_out, 8));
    W(8, GetTimeFormatW(EN, 0, &st, L"", w_out, 8));
    W(8, GetTimeFormatW(EN, 0x4000, &bad, L"H", w_out, 8));
    A(8, GetTimeFormatA(EN, 0, &st, "H:mm", a_out, 3));
    N(GetTimeFormatW(EN, 0, &st, L"H", NOWHERE_W, 8));
    N(GetTimeFormatA(EN, 0, &st, "H", NOWHERE_A, 8));
    W(8, GetNumberFormatW(EN, 0, L"1234.5", NULL, w_out, 3));
    W(12, GetNumberFormatW(EN, 0, L"1234.5", NULL, w_out, 12));
    W(12, GetNumberFormatW(EN, 0, L"", NULL, w_out, 12));
    W(12, GetNumberFormatW(EN, 0, L"-", NULL, w_out, 12));
    W(12, GetNumberFormatW(EN, 0, L"1a", NULL, w_out, 12));
    W(12, GetCurrencyFormatW(EN, 0, L"-1234.5", NULL, w_out, 4));
    N(GetNumberFormatW(EN, 0, NOWHERE_W, NULL, w_out, 12));
    N(GetNumberFormatW(EN, 0, L"1", (NUMBERFMTW *)nowhere, w_out, 12));
    N(GetNumberFormatW(EN, 0, L"1", NULL, NOWHERE_W, 12));
    W(8, GetDurationFormatEx(L"en-US", 0, NULL, 36000000000, L"h:mm", w_out, 3));
    W(8, GetCalendarInfoW(EN, 1, 0x38, w_out, 3, NULL));
    W(8, FoldStringW(MAP_FOLDDIGITS, L"\x661\x662z", 3, w_out, 2));
    W(8, FoldStringW(MAP_FOLDDIGITS, L"\x661\x662z", 3, w_out, 0));
    W(8, FoldStringW(MAP_COMPOSITE, L"\xE9", 1, w_out, 1));
    N(FoldStringW(MAP_COMPOSITE, NOWHERE_W, 1, w_out, 4));
    N(FoldStringW(MAP_COMPOSITE, L"\xE9", 1, NOWHERE_W, 4));
    N(FoldStringA(MAP_COMPOSITE, "\xE9", 1, NOWHERE_A, 4));
    W(8, NormalizeString(NormalizationD, L"\xE9", 1, w_out, 1));
    W(8, NormalizeString(NormalizationD, L"\xE9", 1, w_out, 4));
    int found = 77;
    N(FindNLSString(EN, FIND_FROMSTART, L"abcABC", -1, L"C", -1, &found));
    printf("found %d\n", found), found = 77;
    N(FindNLSString(EN, FIND_FROMSTART, L"abc", -1, L"x", -1, &found));
    printf("found %d\n", found), found = 77;
    N(FindNLSString(EN, FIND_FROMSTART, L"abc", -2, L"x", -1, &found));
    N(FindNLSString(EN, FIND_FROMSTART, L"abc", 3, L"b", 1, (int *)nowhere));
    N(FindStringOrdinal(FIND_FROMSTART, L"abc", 3, L"B", 1, TRUE));
    N(FindStringOrdinal(FIND_FROMSTART, L"abc", 0, L"B", 1, TRUE));
    N(FindStringOrdinal(FIND_FROMSTART, L"abc", 3, L"B", 0, TRUE));
    N(FindStringOrdinal(FIND_FROMSTART, NOWHERE_W, 3, L"B", 1, TRUE));
    W(8, GetGeoInfoW(244, GEO_ISO2, w_out, 2, 0));
    W(8, GetUserDefaultGeoName(w_out, 2));
    W(8, GetGeoInfoEx((WCHAR *)L"US", GEO_ISO3, w_out, 2));
    N(GetGeoInfoEx(NOWHERE_W, GEO_ISO3, w_out, 8));
}

// Every item of a locale, as the W form gives it.
static void ask_items(void) {
    static const LCID locales[] = {EN, LOCALE_INVARIANT, 9};
    for (int l = 0; l < 3; l++)
        for (DWORD item = 1; item < 0x1020; item = item == 0x7F ? 0x1000 : item + 1) {
            WCHAR text[300] = {0};
            // LOCALE_FONTSIGNATURE is no text.
            if (item == 0x58)
                continue;
            SetLastError(777);
            int n = GetLocaleInfoW(locales[l], item, text, 300);
            printf("%lX, %lX: %d, ", locales[l], item, n);
            if (!n)
                printf("error %lu", GetLastError());
            for (int i = 0; i + 1 < n; i++)
                printf(text[i] >= 0x20 && text[i] < 0x7F ? "%c" : "<%X>", text[i]);
            printf("\n");
        }
}

// Which names and numbers each function takes for a locale.
static void ask_names(void) {
    static const WCHAR *const names[] = {
        L"en-US", L"EN-us", L"en_US", L"en", L"eng", L"", L"!x-sys-default-locale", L"de-DE", L"de", L"tr-TR", L"xx", L"xx-YY", L"xx-YYYY", L"zz-ZZ-zz",
        L"x", L"1", L"a-b", L"en-", L"-en", L"en--US", L"en-US-", L"en-US-x-minwine", L"x-IV", L"i-klingon", L"no locale", L"en-US ", L"abcdefgh",
        L"abcdefghi", L"abcdefgh-ijklmnop", L"en-US_phoneb", L"de-DE_phoneb", L"\xE9n"};
    SYSTEMTIME st = {2024, 2, 4, 1, 13, 2, 3, 4};
    for (int i = 0; i < (int)(sizeof names / sizeof *names); i++) {
        const WCHAR *name = names[i];
        printf("name %d: valid %d", i, IsValidLocaleName(name));
#define TOLD(what, call)                                                          \
    do {                                                                          \
        memset(w_out, 0, sizeof w_out), SetLastError(777);                        \
        int n = (int)(call);                                                      \
        printf(", " what " %d", n);                                               \
        if (GetLastError() != 777)                                                \
            printf(" (%lu)", GetLastError());                                     \
        for (int k = 0; w_out[k]; k++)                                            \
            printf(w_out[k] >= 0x20 && w_out[k] < 0x7F ? "%s%c" : "%s<%X>", k ? "" : " ", w_out[k]); \
    } while (0)
        TOLD("lcid", LocaleNameToLCID(name, 0));
        TOLD("neutral", LocaleNameToLCID(name, LOCALE_ALLOW_NEUTRAL_NAMES));
        TOLD("resolved", ResolveLocaleName(name, w_out, 60));
        TOLD("name", GetLocaleInfoEx(name, LOCALE_SNAME, w_out, 60));
        TOLD("mapped", LCMapStringEx(name, LCMAP_UPPERCASE, L"i", 1, w_out, 1, NULL, NULL, 0));
        TOLD("linguistic", LCMapStringEx(name, LCMAP_UPPERCASE | LCMAP_LINGUISTIC_CASING, L"i", 1, w_out, 1, NULL, NULL, 0));
        TOLD("compared", CompareStringEx(name, 0, L"a", 1, L"B", 1, NULL, NULL, 0));
        TOLD("found", FindNLSStringEx(name, FIND_FROMSTART, L"ab", 2, L"b", 1, NULL, NULL, NULL, 0));
        TOLD("date", GetDateFormatEx(name, 0, &st, L"d/M MMMM", w_out, 60, NULL));
        TOLD("time", GetTimeFormatEx(name, 0, &st, L"h:mm tt", w_out, 60));
        TOLD("number", GetNumberFormatEx(name, 0, L"1234.5", NULL, w_out, 60));
        printf("\n");
    }
    // The numbers, as ranges.
    for (int what = 0; what < 4; what++) {
        static const char *const whats[] = {"IsValidLocale", "LCMapStringW", "LCMapStringW gives a dotted capital", "GetLocaleInfoW"};
        printf("%s:", whats[what]);
        int from = -1;
        for (int lcid = 0; lcid <= 0x10000; lcid++) {
            WCHAR to = 0;
            BOOL yes = FALSE;
            if (lcid < 0x10000)
                switch (what) {
                case 0: yes = IsValidLocale(lcid, LCID_INSTALLED); break;
                case 1: yes = LCMapStringW(lcid, LCMAP_UPPERCASE, L"i", 1, &to, 1); break;
                case 2: yes = LCMapStringW(lcid, LCMAP_UPPERCASE | LCMAP_LINGUISTIC_CASING, L"i", 1, &to, 1) && to == 0x130; break;
                case 3: yes = GetLocaleInfoW(lcid, LOCALE_SNAME, NULL, 0) != 0; break;
                }
            if (yes && from < 0)
                from = lcid;
            if (!yes && from >= 0) {
                printf(from == lcid - 1 ? " %X" : " %X-%X", from, lcid - 1);
                from = -1;
            }
        }
        printf("\n");
    }
    for (int i = 0; i < 6; i++) {
        static const LCID lcids[] = {9, 0x7, 0xC00, 0x1000, 0x1400, 0x10407};
        printf("%lX:", lcids[i]);
        TOLD("name", LCIDToLocaleName(lcids[i], w_out, 60, 0));
        TOLD("neutral name", LCIDToLocaleName(lcids[i], w_out, 60, LOCALE_ALLOW_NEUTRAL_NAMES));
        TOLD("SNAME", GetLocaleInfoW(lcids[i], LOCALE_SNAME, w_out, 60));
        TOLD("compared", CompareStringW(lcids[i], 0, L"a", 1, L"B", 1));
        TOLD("date", GetDateFormatW(lcids[i], 0, &st, NULL, w_out, 60));
        printf("\n");
    }
}

// The A forms where the process' code page is UTF-8, and room that ends inside a character.
static void t_page_child(void) {
    SYSTEMTIME st = {2024, 2, 4, 1, 13, 2, 3, 4};
    static const DWORD pages[] = {0, LOCALE_USE_CP_ACP};
    check(GetACP() == CP_UTF8, "the code page");
    for (int p = 0; p < 2; p++)
        for (int room = 0; room < 6; room++) {
            printf("flags %lX, room %d: ", pages[p], room);
            A(8, GetDateFormatA(EN, pages[p], &st, "'a\xC3\xA9'd", a_out, room));
            printf("flags %lX, room %d: ", pages[p], room);
            A(8, GetTimeFormatA(EN, pages[p], &st, "'a\xC3\xA9'H", a_out, room));
            printf("flags %lX, room %d: ", pages[p], room);
            A(8, LCMapStringA(EN, pages[p] | LCMAP_UPPERCASE, "a\xC3\xA9z", 4, a_out, room));
        }
    for (int room = 0; room < 6; room++) {
        A(8, FoldStringA(MAP_FOLDDIGITS, "a\xC3\xA9z", 4, a_out, room));
        A(8, FoldStringA(MAP_COMPOSITE, "\xC3\xA9z", 3, a_out, room));
    }
    W(8, GetStringTypeA(EN, CT_CTYPE1, "a\xC3\xA9z", 4, w_out));
    W(8, GetStringTypeA(LOCALE_INVARIANT, CT_CTYPE1, "a\xC3\xA9z", 4, w_out));
    W(8, GetStringTypeA(EN, CT_CTYPE1, "a\xC3\xA9z", -1, w_out));
    N(CompareStringA(EN, 0, "\xC3\xA9", 2, "\xC3\x89", 2));
    N(CompareStringA(EN, LOCALE_USE_CP_ACP | NORM_IGNORECASE, "\xC3\xA9", 2, "\xC3\x89", 2));
    N(CompareStringA(EN, NORM_IGNORECASE, "\xC3\xA9", 2, "\xC3\x89", 2));
    N(lstrcmpiA("\xC3\xA9", "\xC3\x89"));
    A(8, lstrcpynA(a_out, "a\xC3\xA9z", 3) != 0);
}
static void t_page(void) { in_utf8("T-page-child", "T-page"); }

// Reading marks and layouts.
static void ask_marks(void) {
    SYSTEMTIME st = {2024, 2, 4, 1, 13, 2, 3, 4};
    static const DWORD marks[] = {DATE_LTRREADING, DATE_RTLREADING, 0x40, DATE_LTRREADING | DATE_RTLREADING, DATE_LTRREADING | 0x40};
    static const DWORD kinds[] = {0, DATE_SHORTDATE, DATE_LONGDATE, DATE_YEARMONTH, 0x80, DATE_USE_ALT_CALENDAR};
    static const WCHAR *const pictures[] = {NULL, L"dd'd'MMM gg y", L"'only text'"};
    static const LCID locales[] = {EN, LOCALE_INVARIANT};
    for (int l = 0; l < 2; l++)
        for (int m = 0; m < 5; m++)
            for (int k = 0; k < 6; k++)
                for (int i = 0; i < 3; i++) {
                    printf("%lX, %lX, %lX, %d: ", locales[l], marks[m], kinds[k], i);
                    W(40, GetDateFormatW(locales[l], marks[m] | kinds[k], &st, pictures[i], w_out, 60));
                }
}

// What a part says goes out in large pieces: it is much.
#define ANSWERS(part, ask) \
    static void part(void) { setvbuf(stdout, NULL, _IOFBF, 1 << 16), ask(); }
ANSWERS(t_lstr, ask_lstr)
ANSWERS(t_pages, ask_pages)
ANSWERS(t_types, ask_types)
ANSWERS(t_map, ask_map)
ANSWERS(t_sort, ask_sort)
ANSWERS(t_locale, ask_locale)
ANSWERS(t_formats, ask_formats)
ANSWERS(t_units, ask_units)
ANSWERS(t_items, ask_items)
ANSWERS(t_names, ask_names)
ANSWERS(t_marks, ask_marks)

// ------------------------------------------------------------ answers that were others

enum { FAULTS = -7777 };
#define SAYS(want, error, call)                                                                             \
    do {                                                                                                    \
        DWORD c_ = 0;                                                                                       \
        volatile int r_ = FAULTS;                                                                           \
        SetLastError(777);                                                                                  \
        FAULT_CODE(c_, r_ = (int)(call));                                                                   \
        DWORD e_ = GetLastError();                                                                          \
        if (r_ != (want) || (!c_ && e_ != (error)))                                                         \
            printf("  %s: %d, error %lu, exception 0x%lX\n", #call, r_, e_, c_);                            \
        check(r_ == (want) && (c_ || e_ == (error)), "T-answers");                                          \
    } while (0)
// The same, and `n` units or bytes that it wrote, a NUL and what was there before among them.
#define WRITES_W(want, error, n, text, call) \
    do { unset(); SAYS(want, error, call); check(!memcmp(w_out, text, 2 * (n)), "T-answers, the text: " #call); } while (0)
#define WRITES_A(want, error, n, text, call) \
    do { unset(); SAYS(want, error, call); check(!memcmp(a_out, text, n), "T-answers, the text: " #call); } while (0)

// What runs B34 to B37 say where kernelbase said something else before D1448.
static void t_answers(void) {
#ifdef _WIN64
    const int nowhere_is = 0; // The 64-bit functions catch the fault.
#else
    const int nowhere_is = FAULTS;
#endif
    SAYS(nowhere_is, 777, lstrlenW(NOWHERE_W));
    SAYS(nowhere_is, 777, lstrlenA(NOWHERE_A));
    SAYS(0, 777, lstrlenW(NULL));
    WRITES_W(nowhere_is, 777, 2, L"\xEEEE\xEEEE", lstrcpyW(w_out, NOWHERE_W) != 0);
    WRITES_W(nowhere_is, 777, 2, L"\xEEEE\xEEEE", lstrcpyW(w_out, NULL) != 0);
    WRITES_A(nowhere_is, 777, 2, "\xEE\xEE", lstrcpyA(a_out, NOWHERE_A) != 0);
    SAYS(nowhere_is, 777, lstrcpynW(NOWHERE_W, L"ab", 2) != 0);
    SAYS(nowhere_is, 777, lstrcatA(NOWHERE_A, "a") != 0);
    SAYS(FAULTS, 0, lstrcmpW(NOWHERE_W, L"a"));
    SAYS(0, 87, lstrcmpW(NULL, NULL));
    SAYS(-1, 87, lstrcmpW(NULL, L""));
    SAYS(1, 87, lstrcmpiA("", NULL));
    WRITES_W(1, 777, 2, L"\xEEEE\xEEEE", lstrcpynW(w_out, L"abcdef", 0) != 0);
    WRITES_W(1, 777, 7, L"abcdef", lstrcpynW(w_out, L"abcdef", -1) != 0);
    SAYS(1, 777, lstrcmpW(L"_", L"!"));
    SAYS(0, 777, lstrcmpW(L"\xDF", L"ss"));
    SAYS(1, 777, lstrcmpA("_", "!"));
    // Code pages.
    WRITES_W(0, 122, 3, L"ab\xEEEE", MultiByteToWideChar(1252, 0, "abcd", 4, w_out, 2));
    WRITES_W(0, 1113, 5, L"ab\xFFFD" L"d\xEEEE", MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, "ab\xFF" "d", 4, w_out, 5));
    SAYS(0, 1004, MultiByteToWideChar(1252, 0x100, "ab", 2, w_out, 8));
    SAYS(4, 777, MultiByteToWideChar(1252, 0, NOWHERE_A, 4, NULL, 0));
    WRITES_A(0, 122, 3, "ab\xEE", WideCharToMultiByte(1252, 0, L"abcd", 4, a_out, 2, NULL, NULL));
    WRITES_A(0, 122, 2, "a\xEE", WideCharToMultiByte(CP_UTF8, 0, L"a\x20AC" L"b", 3, a_out, 3, NULL, NULL));
    BOOL used = 7;
    SAYS(5, 777, WideCharToMultiByte(CP_UTF8, 0, L"a\xD83Dz", 3, a_out, 6, "x", &used));
    check(used == 1, "T-answers a character of UTF-8's own was used"), used = 7;
    SAYS(0, 122, WideCharToMultiByte(CP_UTF8, 0, L"abcd", 4, a_out, 2, NULL, &used));
    check(used == 7, "T-answers it is not said of a part");
    SAYS(4, 777, WideCharToMultiByte(CP_UTF8, 0, L"abcd", 4, a_out, 6, NOWHERE_A, NULL));
    SAYS(4, 777, WideCharToMultiByte(1252, 0, w_out, 4, (char *)w_out, 0, NULL, NULL));
    SAYS(0, 87, WideCharToMultiByte(1252, 0, w_out, 4, (char *)w_out, 6, NULL, NULL));
    SAYS(0, 777, IsValidCodePage(12345));
    CPINFOEXA page;
    memset(&page, 0xEE, sizeof page);
    check(GetCPInfoExA(437, 0, &page), "T-answers page 437"); // The last error is 0 or as before (run B37).
    check(!strcmp(page.CodePageName, "437   (OEM - United States)"), "T-answers the name of page 437");
    check((BYTE)page.CodePageName[MAX_PATH - 1] == 0xEE, "T-answers nothing is written behind a name");
    // Locales, dates and numbers.
    SAYS(0, 87, CompareStringOrdinal(L"a", -2, L"a", -1, TRUE));
    SAYS(3, 777, CompareStringW(LOCALE_INVARIANT, 0, L"_", -1, L"!", -1));
    SAYS(2, 777, CompareStringA(EN, 0, "\xDF", 1, "ss", 2));
    WRITES_W(5, 777, 5, L"0.00", GetNumberFormatW(EN, 0, L"", NULL, w_out, 12));
    WRITES_W(1, 777, 1, L"", GetLocaleInfoW(LOCALE_INVARIANT, LOCALE_SNAME, w_out, 20));
    WRITES_W(12, 777, 12, L"\x200E" L"2/\x200E" L"1/\x200E" L"2024", GetDateFormatW(EN, DATE_LTRREADING, &(SYSTEMTIME){2024, 2, 4, 1}, NULL, w_out, 20));
    WRITES_A(0, 122, 2, ".\xEE", GetLocaleInfoA(EN, LOCALE_SDECIMAL, a_out, 1));
    WRITES_W(0, 122, 2, L"\xEEEE\xEEEE", LCMapStringW(EN, LCMAP_UPPERCASE, L"abcd", 4, w_out, 2));
    // What run B37 says of the random calls.
    SAYS(0, 87, LCMapStringW(EN, 0x80000000, NULL, 1, w_out, 2));
    SAYS(0, 1004, LCMapStringW(EN, LCMAP_SORTKEY | LCMAP_UPPERCASE, L"ab", 2, w_out, 8));
    SAYS(0, 1004, LCMapStringW(EN, NORM_IGNORECASE, L"ab", 2, w_out, 8));
    SAYS(0, 1004, LCMapStringA(EN, LCMAP_LOWERCASE | LCMAP_UPPERCASE, "ab", 2, a_out, 8));
    // A letter newer than Windows' table, one whose capital is another, and one of each case.
    WRITES_W(4, 777, 5, L"\x13A0\x2126za\xEEEE", LCMapStringW(EN, LCMAP_LOWERCASE, L"\x13A0\x2126Za", 4, w_out, 8));
    SAYS(2, 777, CompareStringW(EN, 0x10000000, L"a", 1, L"a", 1));
    SAYS(1, 777, CompareStringW(EN, 0x10000000 | NORM_IGNORECASE, L"A", 1, L"b", 1));
    SAYS(0, 1004, CompareStringA(EN, SORT_DIGITSASNUMBERS, "a", 1, "a", 1));
    int found = 7;
    SAYS(0, 777, FindNLSStringEx(L"en-US", FIND_FROMSTART, L"ab", 2, L"b", 0, &found, NULL, NULL, 0));
    check(found == 0, "T-answers nothing is found"), found = 7;
    SAYS(2, 777, FindNLSStringEx(L"en-US", FIND_FROMEND, L"ab", 2, L"b", 0, &found, NULL, NULL, 0));
    SAYS(-1, 0, FindNLSStringEx(L"en-US", FIND_FROMSTART, L"ab", 0, L"b", 1, NULL, NULL, NULL, 0));
    SAYS(-1, 1004, FindNLSStringEx(L"en-US", FIND_FROMSTART | SORT_STRINGSORT, L"ab", 2, L"b", 1, NULL, NULL, NULL, 0));
    SAYS(-1, 1004, FindNLSStringEx(L"en-US", FIND_FROMSTART | SORT_DIGITSASNUMBERS, L"ab", 2, L"b", 1, NULL, NULL, NULL, 0));
    SAYS(0, 1004, MultiByteToWideChar(1252, MB_PRECOMPOSED | MB_COMPOSITE, "ab", 2, w_out, 8));
    SAYS(2, 777, MultiByteToWideChar(CP_UTF8, MB_PRECOMPOSED | MB_COMPOSITE, "ab", 2, w_out, 8));
    SAYS(2, 777, WideCharToMultiByte(1252, WC_COMPOSITECHECK | WC_SEPCHARS, L"ab", 2, a_out, 8, NULL, NULL));
    SAYS(0, 1004, WideCharToMultiByte(1252, WC_SEPCHARS, L"ab", 2, a_out, 8, NULL, NULL));
    check(GetCPInfoExA(CP_UTF8, 1, &page), "T-answers UTF-8 takes any flags");
    BYTE info[sizeof(CPINFO) + 2];
    memset(info, 0xEE, sizeof info);
    check(GetCPInfo(437, (CPINFO *)info) && info[17] == 0 && info[18] == 0xEE && info[19] == 0xEE,
          "T-answers GetCPInfo writes 18 bytes");
    const SYSTEMTIME day = {2024, 2, 4, 1};
    SAYS(0, 1004, GetDateFormatA(EN, DATE_RTLREADING, &day, NULL, a_out, 20));
    SAYS(0, 87, GetDurationFormatEx(L"en-US", 1, &day, 5, NULL, w_out, 20));
    SAYS(0, 1004, GetLocaleInfoA(EN, 0x7D, a_out, 20));
    NUMBERFMTW whole = {0, 0, 3, (WCHAR *)L"", (WCHAR *)L",", 1};
    WRITES_W(6, 777, 6, L"1,234", GetNumberFormatW(EN, 0, L"1234.1", &whole, w_out, 12));
    WRITES_W(2, 777, 2, L"0", GetNumberFormatW(EN, 0, L"0.005", &whole, w_out, 12));
    SAYS(6, 777, ResolveLocaleName(L"en-US", w_out, 0));
    WRITES_W(0, 122, 2, L"\0\xEEEE", ResolveLocaleName(L"", w_out, -1));
    WRITES_W(24, 777, 25, L"Process Default Language", VerLanguageNameW(0x400, w_out, 40));
    WRITES_W(0, 122, 6, L"Latn;\xEEEE", GetStringScripts(0, L"abiE1\xC6", -1, w_out, 5));
    WRITES_W(0, 122, 4, L"Zy\0\xEEEE", GetStringScripts(1, L".b2", -1, w_out, 3));
    SAYS(0, 87, GetStringScripts(0, L"ab", -2, w_out, 5));
    SAYS(0, 87, IsNLSDefinedString(COMPARE_STRING, 1, NULL, NULL, 1));
    NLSVERSIONINFO any = {.dwNLSVersionInfoSize = sizeof any};
    SAYS(1, 777, IsNLSDefinedString(COMPARE_STRING, 0, &any, L"ab", 2));
    check(IsValidNLSVersion(COMPARE_STRING, L"en-US", (NLSVERSIONINFOEX *)&any), "T-answers version 0 is the current one");
    check(NormalizeString(NormalizationC, L"b92I% ", -1, NULL, 8) == 21, "T-answers the size with NULL");
}

// ------------------------------------------------------------ the order under each flag

// How two texts compare under the flags of `compares` in their order, those with
// SORT_DIGITSASNUMBERS left out: run B34, a pair for each pattern of answers it has. Where a `?`
// stands Windows' answer contradicts its own sort keys.
static const struct {
    const WCHAR *a, *b;
    const char *orders;
} ordered[] = {
    {L"_", L"!", ">>>=>>>>>>>"},
    {L"\xDF", L"ss", "==========="},
    {L"co-op", L"coop", ">>>=>><>>>>"},
    {L"co-op", L"co_op", ">>>=>><>>>>"},
    {L"a", L"A", "<=<<<<<=<<="},
    {L"a", L"\xE1", "<<=<<<<<=<="},
    {L"a\x301", L"\xE1", "==========="},
    {L"\x3042", L"\x30A2", ">>>>=>>>>>="},
    {L"\x30A2", L"\xFF71", ">>>>>=>>>>="},
    {L"A", L"\xFF21", "<<<<<=<=<<="},
    {L"\x3B1", L"\x391", "<=<<<<<=<<="},
    {L"I", L"\x130", "<<=<<<<<=<="},
    {L"-", L"'", ">>>=>>>>>>>"},
    {L"it's", L"its", ">>>=>><>>>>"},
    {L"a b", L"ab", "<<<=<<<<<<<"},
    {L"2", L"10", ">>>>>>>>>>>"},
    {L"1", L"\x2460", "<<<<<<<=<<="},
    {L"A", L"\xE1", "<<><<<<<><="},
    {L"a2", L"a b", ">>><>>>>>>>"},
    {L"a", L"\xC1", "<<<<<<<<<<="},
    {L"-", L"\x301", "<<><<<?<><>"},
    {L"coop", L"CO-OP", "<<<<<<><<<<"},
    {L"A", L"\xFF41", "><>>>>>=>>="},
};
static int sign(int n) { return (n > 0) - (n < 0); }
static void t_flags(void) {
    for (int i = 0; i < (int)(sizeof ordered / sizeof *ordered); i++) {
        const WCHAR *a = ordered[i].a, *b = ordered[i].b;
        char narrow[2][8] = {{0}};
        int latin = 1;
        for (int k = 0; a[k]; k++) narrow[0][k] = (char)a[k], latin &= a[k] < 0x100;
        for (int k = 0; b[k]; k++) narrow[1][k] = (char)b[k], latin &= b[k] < 0x100;
        const char *want = ordered[i].orders;
        for (int f = 0; f < (int)(sizeof compares / sizeof *compares); f++) {
            const DWORD flags = compares[f].flags;
            if (flags & SORT_DIGITSASNUMBERS || *want++ == '?') continue;
            const int order = want[-1] == '<' ? CSTR_LESS_THAN : want[-1] == '=' ? CSTR_EQUAL : CSTR_GREATER_THAN;
            const int got[] = {CompareStringW(EN, flags, a, -1, b, -1), 4 - CompareStringW(LOCALE_INVARIANT, flags, b, -1, a, -1),
                               CompareStringEx(L"en-US", flags, a, -1, b, -1, NULL, NULL, 0),
                               latin ? CompareStringA(EN, flags, narrow[0], -1, narrow[1], -1) : order};
            for (int k = 0; k < 4; k++) {
                if (got[k] != order) printf("  pair %d, %s, form %d: %d, not %d\n", i, compares[f].name, k, got[k], order);
                check(got[k] == order, "T-flags CompareString");
            }
            if (flags > NORM_IGNORECASE) continue;
            const int l = sign(flags ? lstrcmpiW(a, b) : lstrcmpW(a, b)) + 2;
            const int n = latin ? sign(flags ? lstrcmpiA(narrow[0], narrow[1]) : lstrcmpA(narrow[0], narrow[1])) + 2 : order;
            if (l != order || n != order) printf("  pair %d, lstrcmp%s: W %d, A %d, not %d\n", i, flags ? "i" : "", l, n, order);
            check(l == order && n == order, "T-flags lstrcmp");
        }
    }
}

// ------------------------------------------------------------ more of the order

#define LONG_ONE L"C:\\Program Files (x86)\\Some Company\\Some Game\\Content\\Textures\\Environment\\Rocks\\"
static const WCHAR *const more[] = {
    L"file1", L"File2", L"FILE10", L"file01", L"file_1", L"file-1", L"file 1", L"file.1", L"v1.2.3", L"V1.2.10", L"1a", L"1A",
    L"I", L"i", L"\x130", L"\x131", L"i\x307", L"I\x307", L"TITLE", L"t\x130tle", L"t\x131tle",
    L"\x1", L"\x2", L"\t", L"\n", L"a\tb", L"A B", L"a\x1" L"b", L"\x7F", L"\x85", L"\xA0", L"\x2003",
    L"\x3C3", L"\x3C2", L"\x3A3", L"\x3AC\x3BD", L"\x386\x39D", L"\x439", L"\x419", L"\x438\x306", L"\x5D0", L"\x5D0\x5B0", L"\x627", L"\x622",
    L"\x627\x653", L"\x905", L"\x915\x94D", L"\xE01", L"\xE40\xE01", L"\xE01\xE40", L"\x10D0", L"\x1C90", L"\x531", L"\x561",
    L"\x304B", L"\x304C", L"\x304B\x3099", L"\x30AB", L"\xFF76", L"\xFF76\xFF9E", L"\x30FC", L"\x30AB\x30FC", L"\x30AB\x30A2", L"\x309D", L"\x304B\x309D", L"\x3041", L"\x3042",
    L"\x3042\x30A2\xFF71", L"\x30A2\x3042\xFF71", L"\x4E00", L"\x4E8C", L"\x3400", L"\xD840\xDC00", L"\xAC01", L"\x1100\x1161", L"\x3131", L"\xF900", L"\x8C48",
    L"-", L"--", L"-a-b", L"a--b", L"a-b-", L"a'-b", L"a-'b", L"co-op-s", L"coop-s", L"\xFF0D", L"\xFF07", L"\x2010", L"\x2019", L"\xAD",
    L"\xFB01", L"fi", L"FI", L"\x1C4", L"\x1C5", L"\x1C6", L"d\x17E", L"\x149", L"\x2BCn", L"\xBD", L"1\x2044\x32", L"\x2167", L"viii", L"\x33A1", L"\x2122", L"tm",
    L"e\x301\x323", L"e\x323\x301", L"\x1EB9\x301", L"\x301" L"e", L"a\x301\x301", L"\xD834\xDD5E", L"\xE9\xE9", L"e\xE9", L"\xE9" L"e",
    LONG_ONE L"a.dds", LONG_ONE L"A.DDS", LONG_ONE L"b.dds", L"C:/Program Files (x86)/Some Company", L"\x40", L"~", L"[", L"^", L"\x60", L"+", L"<", L"=", L"|",
};
#define MORE (int)(sizeof more / sizeof *more)
// Asked of the 64-bit functions alone: T-flags shows that the others say the same.
#ifdef _WIN64
static void ask_words(void) {
    static const DWORD flags[] = {0, NORM_IGNORECASE, NORM_IGNORENONSPACE, NORM_IGNORESYMBOLS, NORM_IGNOREKANATYPE, NORM_IGNOREWIDTH, SORT_STRINGSORT, LINGUISTIC_IGNORECASE,
                                  LINGUISTIC_IGNOREDIACRITIC, NORM_IGNORECASE | NORM_IGNOREKANATYPE | NORM_IGNOREWIDTH, NORM_IGNORECASE | NORM_IGNORESYMBOLS, NORM_IGNORECASE | SORT_STRINGSORT};
    for (int f = 0; f < 12; f++) {
        for (int i = 0; i < MORE; i++) {
            static BYTE key[2000];
            const int n = LCMapStringW(EN, LCMAP_SORTKEY | flags[f], more[i], -1, (WCHAR *)key, sizeof key);
            printf("key, %lX, word %d:", flags[f], i);
            for (int k = 0; k < n; k++) printf(" %02X", key[k]);
            printf("\n");
        }
        printf("order, %lX:", flags[f]);
        for (int i = 0; i < MORE; i++) {
            printf(" ");
            for (int k = 0; k < MORE; k++) printf("%c", "0<=>"[CompareStringW(EN, flags[f], more[i], -1, more[k], -1) & 3]);
        }
        printf("\n");
    }
    for (int i = 0; i < MORE; i++) {
        printf("lstrcmpi %d:", i);
        for (int k = 0; k < MORE; k++) printf("%c", "<=>"[(lstrcmpiW(more[i], more[k]) & 3) == 3 ? 0 : lstrcmpiW(more[i], more[k]) + 1]);
        printf("\n");
    }
}
// FNV of the keys, their lengths and bytes; `-` where every key is empty.
static void ask_weights(void) {
    for (int f = 0; f < (int)(sizeof compares / sizeof *compares); f++) {
        printf("weights, %s:", compares[f].name);
        for (unsigned start = 0; start < 0x10000; start += 16) {
            DWORD sum = 2166136261u, filled = 0;
            for (unsigned u = start; u < start + 16; u++) {
                const WCHAR unit = (WCHAR)u;
                BYTE key[200];
                const int n = LCMapStringW(EN, LCMAP_SORTKEY | compares[f].flags, &unit, 1, (WCHAR *)key, sizeof key);
                filled |= n > 5;
                sum = (sum ^ (DWORD)n) * 16777619u;
                for (int k = 0; k < n; k++) sum = (sum ^ key[k]) * 16777619u;
            }
            if (start % 0x400 == 0) printf("\n%04X", start);
            printf(filled ? " %04lX" : " -", (sum ^ sum >> 16) & 0xFFFF);
        }
        printf("\n");
    }
}
ANSWERS(t_words, ask_words)
ANSWERS(t_weights, ask_weights)
#else
static void t_words(void) { check(sizeof more / sizeof *more > 0, "T-words"); }
static void t_weights(void) {}
#endif

// ------------------------------------------------------------ a text that never rests

// Each unit of `moving` changes all the time, but for the NUL behind the last, which ends its page.
#define MOVING 60
static WCHAR *moving;
static DWORD WINAPI moves(void *p) {
    static const WCHAR units[] = L"aA\xE1" L"b-'\x301\x3042\x304B\x3099\x30FC\xFF71\xDF\x1C4\xD801\xDC28\xAD 10_\xFB01\x200D";
    (void)p;
    for (unsigned n = 1; !stop; n = n * 1103515245 + 12345)
        moving[(n >> 8) % MOVING] = units[(n >> 16) % (sizeof units / sizeof *units - 1)];
    return 0;
}
static void read_moving(int i) {
    WCHAR out[4 * MOVING];
    WORD types[MOVING];
    const DWORD flags = compares[i / 8 % (sizeof compares / sizeof *compares)].flags;
    switch (i % 8) {
    case 0: CompareStringW(EN, flags, moving, MOVING, L"a-b'\x304C\x30FC\xC1", 7); break;
    case 1: CompareStringW(EN, flags, moving, -1, moving, MOVING - 1); break;
    case 2: lstrcmpiW(moving, moving + 1); break;
    case 3: FindNLSString(EN, FIND_FROMSTART | (flags & NORM_IGNORECASE), moving, MOVING, moving + 7, 2, NULL); break;
    case 4: LCMapStringW(EN, LCMAP_LOWERCASE | LCMAP_LINGUISTIC_CASING, moving, MOVING, out, MOVING); break;
    case 5: FoldStringW(MAP_FOLDCZONE | MAP_FOLDDIGITS, moving, MOVING, out, 4 * MOVING); break;
    case 6: GetStringTypeW(CT_CTYPE1, moving, MOVING, types); break;
    case 7: GetStringScripts(0, moving, MOVING, out, 4 * MOVING), CompareStringOrdinal(moving, -1, moving + 1, MOVING - 1, TRUE); break;
    }
}
static void t_moving(void) {
    DWORD old, code = 0;
    BYTE *pages = VirtualAlloc(NULL, 8192, MEM_COMMIT, PAGE_READWRITE);
    VirtualProtect(pages + 4096, 4096, PAGE_NOACCESS, &old);
    moving = (WCHAR *)(pages + 4096) - MOVING - 1;
    for (int i = 0; i < MOVING; i++) moving[i] = 'a';
    stop = 0;
    HANDLE t = run(moves, NULL);
    int n = 0;
    for (DWORD end = GetTickCount() + 6000; !code && GetTickCount() < end; n++) code = guarded(read_moving, n);
    stop = 1;
    join(t);
    if (code) printf("  call %d raises 0x%lX\n", n, code);
    check(!code && n > 1000, "T-moving");
}

// ------------------------------------------------------------ bad pointers

static void bad_call(int which) {
    SYSTEMTIME st = {2024, 2, 4, 1, 1, 2, 3, 4};
    char out[40];
    WCHAR wide[40];
    switch (which) {
    case 0: CompareStringA(EN, 0, "text", -1, NOWHERE_A, 4); break;
    case 1: LCMapStringA(EN, LCMAP_UPPERCASE, "text", -1, NOWHERE_A, 9); break;
    case 2: GetStringTypeA(EN, CT_CTYPE1, "text", 4, NOWHERE_W); break;
    case 3: GetDateFormatA(EN, 0, &st, "d", NOWHERE_A, 9); break;
    case 4: GetTimeFormatA(EN, 0, &st, "h", NOWHERE_A, 9); break;
    case 5: GetDateFormatA(EN, 0, (SYSTEMTIME *)nowhere, "d", out, 9); break;
    case 6: FoldStringW(MAP_COMPOSITE, L"\xE9", 1, NOWHERE_W, 9); break;
    case 7: FoldStringA(MAP_COMPOSITE, "\xE9", 1, NOWHERE_A, 9); break;
    case 8: GetTimeFormatW(EN, 0, &st, NULL, NOWHERE_W, 20); break;
    case 9: GetNumberFormatW(EN, 0, NOWHERE_W, NULL, wide, 20); break;
    case 10: GetNumberFormatW(EN, 0, L"1", NULL, NOWHERE_W, 20); break;
    case 11: GetCurrencyFormatW(EN, 0, NOWHERE_W, NULL, wide, 20); break;
    case 12: GetCurrencyFormatW(EN, 0, L"1", NULL, NOWHERE_W, 20); break;
    case 13: GetDateFormatW(EN, 0, &st, NULL, NOWHERE_W, 20); break;
    case 14: GetCalendarInfoW(EN, 1, CAL_SSHORTDATE, NOWHERE_W, 20, NULL); break;
    case 15: SetLocaleInfoW(EN, LOCALE_SDATE, NOWHERE_W); break;
    case 16: GetLocaleInfoW(EN, LOCALE_SSHORTDATE, NOWHERE_W, 20); break;
    case 17: GetLocaleInfoA(EN, LOCALE_SSHORTDATE, NOWHERE_A, 20); break;
    case 18: lstrcmpA("text", NOWHERE_A); break;
    case 19: GetStringScripts(0, L"text", 4, NOWHERE_W, 20); break;
    }
}
static void l_text(void) {
    static const char *const names[] = {
        "CompareStringA", "LCMapStringA", "GetStringTypeA", "GetDateFormatA", "GetTimeFormatA", "GetDateFormatA (the date)", "FoldStringW",
        "FoldStringA", "GetTimeFormatW", "GetNumberFormatW (the value)", "GetNumberFormatW", "GetCurrencyFormatW (the value)",
        "GetCurrencyFormatW", "GetDateFormatW", "GetCalendarInfoW", "SetLocaleInfoW", "GetLocaleInfoW", "GetLocaleInfoA", "lstrcmpA",
        "GetStringScripts"};
    // So that the user has a key of changes.
    HKEY k;
    RegCreateKeyExW(HKEY_CURRENT_USER, L"Control Panel\\International", 0, NULL, 0, KEY_READ, NULL, &k, NULL);
    RegCloseKey(k);
    for (int i = 0; i < (int)(sizeof names / sizeof *names); i++)
        leaves("L-text", names[i], bad_call, i);
}

static const struct part parts[] = {
    {"T-picture", t_picture, ASKED}, {"T-twice", t_twice, ASKED}, {"T-utf8", t_utf8, ASKED},       {"T-utf8-child", t_utf8_child, INNER},
    {"T-fold", t_fold, ASKED},       {"T-long", t_long, ASKED},   {"T-lstr", t_lstr, ASKED},     {"T-pages", t_pages, ASKED},
    {"T-types", t_types, ASKED},     {"T-map", t_map, ASKED},     {"T-sort", t_sort, ASKED},       {"T-locale", t_locale, ASKED},
    {"T-formats", t_formats, ASKED}, {"T-units", t_units, ASKED}, {"T-items", t_items, ASKED},   {"T-names", t_names, ASKED},
    {"T-marks", t_marks, ASKED},     {"T-page", t_page, ASKED},   {"T-page-child", t_page_child, INNER},
    {"T-answers", t_answers, ASKED}, {"T-flags", t_flags, ASKED},  {"T-words", t_words, ASKED},
    {"T-weights", t_weights, ASKED}, {"T-moving", t_moving, OWN}, {"L-text", l_text, OWN},
};
EDGES("m11_kernelbase_text", parts)
