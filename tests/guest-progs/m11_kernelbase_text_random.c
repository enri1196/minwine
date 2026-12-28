// level: crt
// link: advapi32, version
// cflags: -fms-extensions -Wno-unused-function
//
// M11, D1448: random calls of kernelbase's functions for locales and texts, one readable
// line for each answer: `<number> [W|A] <function>(<arguments>: <answer> e<last error> [<text>]`.
// The same seed makes the same calls everywhere, so the answers of Windows, of the DLL before
// and of the new one can be compared line by line. Without arguments: 1,500 calls of each group.
//   m11_kernelbase_text_random [seed] [calls] [cmp|map|page|form|misc|all]
#include "edges.h"
static unsigned long long rs;
static unsigned r(void) {
    rs = rs * 6364136223846793005ull + 1442695040888963407ull;
    return (unsigned)(rs >> 33);
}
static unsigned below(unsigned n) { return r() % n; }
#define PICK(a) (a)[below(sizeof(a) / sizeof *(a))]
#define P(...) printf(__VA_ARGS__)

// Where a call writes, and what it changed there.
static BYTE out[70000];
static WCHAR *const wo = (WCHAR *)out;
static char *const ao = (char *)out;
static void clear(void) { memset(out, 7, sizeof out); }
static void unit(unsigned c) {
    if (c >= 32 && c < 127) P("%c", c);
    else if (!c) P("|");
    else P("{%x}", c);
}
static void left(int wide) {
    int n = sizeof out;
    while (n && out[n - 1] == 7) n--;
    if (!n) {
        P(" -");
        return;
    }
    P(" [");
    for (int i = 0; i < (wide ? (n + 1) / 2 : n) && i < 700; i++) unit(wide ? wo[i] : (BYTE)ao[i]);
    P("]");
}
static void hex(const void *p, int n) {
    const BYTE *b = p;
    P(" ");
    while (n--) P("%02x", *b++);
}
static void sw(const WCHAR *w, int n) {
    if (!w) {
        P("NULL");
        return;
    }
    P("\"");
    for (int i = 0; i < n; i++)
        if (w[i]) unit(w[i]);
        else P("{0}");
    P("\"");
}
static void sa(const char *a, int n) {
    if (!a) {
        P("NULL");
        return;
    }
    P("\"");
    for (int i = 0; i < n; i++) unit((BYTE)a[i]);
    P("\"");
}
static void w2(const WCHAR *w) { sw(w, w ? (int)wcslen(w) : 0); }

// A call: its answer, the last error and what it raised.
static DWORD_PTR a_;
static DWORD e_, c_;
#define CALL(x)                                                                                                                                      \
    do {                                                                                                                                             \
        c_ = 0;                                                                                                                                      \
        a_ = 0;                                                                                                                                      \
        SetLastError(777);                                                                                                                           \
        FAULT_CODE(c_, a_ = (DWORD_PTR)(x));                                                                                                         \
        e_ = GetLastError();                                                                                                                         \
    } while (0)
static void narrow(char *a, const WCHAR *w, int n) { WideCharToMultiByte(CP_ACP, 0, w, -1, a, n, NULL, NULL); }

// kernelbase's own, which not every import library has.
static int(WINAPI *p_NormalizeString)(int, const WCHAR *, int, WCHAR *, int);
static BOOL(WINAPI *p_IsNormalizedString)(int, const WCHAR *, int);
static int(WINAPI *p_IdnToAscii)(DWORD, const WCHAR *, int, WCHAR *, int);
static int(WINAPI *p_IdnToUnicode)(DWORD, const WCHAR *, int, WCHAR *, int);
static int(WINAPI *p_IdnToNameprepUnicode)(DWORD, const WCHAR *, int, WCHAR *, int);
static int(WINAPI *p_GetStringScripts)(DWORD, const WCHAR *, int, WCHAR *, int);
static BOOL(WINAPI *p_VerifyScripts)(DWORD, const WCHAR *, int, const WCHAR *, int);
static int load(void) {
    const HMODULE k = GetModuleHandleW(L"kernelbase.dll");
    p_NormalizeString = (void *)GetProcAddress(k, "NormalizeString");
    p_IsNormalizedString = (void *)GetProcAddress(k, "IsNormalizedString");
    p_IdnToAscii = (void *)GetProcAddress(k, "IdnToAscii");
    p_IdnToUnicode = (void *)GetProcAddress(k, "IdnToUnicode");
    p_IdnToNameprepUnicode = (void *)GetProcAddress(k, "IdnToNameprepUnicode");
    p_GetStringScripts = (void *)GetProcAddress(k, "GetStringScripts");
    p_VerifyScripts = (void *)GetProcAddress(k, "VerifyScripts");
    return p_NormalizeString && p_IsNormalizedString && p_IdnToAscii && p_IdnToUnicode && p_IdnToNameprepUnicode && p_GetStringScripts &&
           p_VerifyScripts;
}

static const WCHAR U[] = {'a',    'A',    'b',    'B',    'e',   'E',   'f',    'i',    'I',    'z',    '0',    '1',    '2',    '9',
                          '.',    ',',    '-',    '_',    '\'',  ' ',   '/',    '%',    0xE9,   0xC9,   0xDF,   0xC6,   0xE0,   0x20AC,
                          0x301,  0x300,  0x3B1,  0x391,  0x436, 0x416, 0x3042, 0x30A2, 0xFF71, 0xFF21, 0x4E2D, 0xAC00, 0x200D, 0xAD,
                          0xD83D, 0xDE00, 0xD800, 0xFB01, 0x130, 0x131, 0x2126, 0x1F70, 0x9,    0x1,    0xFFFE, 0x660,  0xBD,   0x0};
static WCHAR *tw(int *n, int most) {
    static WCHAR b[6][300];
    static int at;
    WCHAR *w = b[at++ % 6];
    int m = below(5) ? below(most > 9 ? 9 : most) : below(most);
    int plain = below(2);
    for (int i = 0; i < m; i++) w[i] = plain ? U[below(26)] : PICK(U);
    w[m] = 0;
    if (n) *n = m;
    return w;
}
static char *ta(int *n, int most) {
    static char b[6][300];
    static int at;
    char *a = b[at++ % 6];
    int m = below(5) ? below(most > 9 ? 9 : most) : below(most);
    int kind = below(3);
    static const char *const Q[] = {"\xC3\xA9", "\xE2\x82\xAC", "\xF0\x9F\x98\x80", "a", "B", "1", "\xE4\xB8\xAD"};
    int k = 0;
    while (k < m) {
        if (kind == 0) a[k++] = (char)(32 + below(95));
        else if (kind == 1) a[k++] = (char)(1 + below(255));
        else {
            const char *q = PICK(Q);
            while (*q && k < m) a[k++] = *q++;
        }
    }
    a[m] = 0;
    if (n) *n = m;
    return a;
}
static int cnt(int n) {
    int k = below(12);
    return k < 5 ? -1 : k == 5 ? -2 : k == 6 ? 0 : k == 7 ? n + 1 : k == 8 && n ? n - 1 : n;
}
static int rm(void) {
    int k = below(10);
    return k < 5 ? 300 : k == 5 ? 0 : k == 6 ? -1 : below(12);
}
static LCID lc(void) {
    return PICK(((LCID[]){0x409, 0x409, 0x409, 0x409, 0x7F, 0, 0x400, 0x800, 0x407, 0x411, 0x410, 0x1234, 0x10407, 0x41F, 0x1000, 0xC00}));
}
static const WCHAR *ln(void) {
    return PICK(((const WCHAR *[]){L"en-US", L"en-US", L"EN-us", L"", NULL, L"de-DE", L"it-IT", L"ja-JP", L"xx-YY", L"en", L"!x-sys-default-locale",
                                   L"tr-TR", L"qps-ploc", L"a b", L"de-DE_phoneb"}));
}
static UINT cp(void) {
    return PICK(((UINT[]){1252, 1252, 437, 850, 65001, 65001, 0, 1, 2, 3, 932, 936, 949, 950, 1251, 65000, 12345, 20127, 28591, 42}));
}

#define ANS()                                                                                                                                        \
    do {                                                                                                                                             \
        if (c_) P(": exception %lx", c_);                                                                                                            \
        else P(": %d e%lu", (int)a_, e_);                                                                                                            \
    } while (0)
static void cmp_(int i) {
    int op = below(12), n, m;
    clear();
    P("%d %d ", i, op);
    const WCHAR *a = tw(&n, 40), *b = below(4) ? tw(&m, 40) : (m = n, a);
    if (!below(3)) {
        WCHAR *c = tw(NULL, 2);
        wcscpy(c, a);
        m = n;
        if (n) {
            int k = below(n);
            c[k] = below(2) ? c[k] ^ 0x20 : PICK(U);
            if (!c[k]) c[k] = 'q';
        }
        b = c;
    }
    DWORD f = PICK(
        ((DWORD[]){0, 0, 1, 1, 2, 4, 0x10, 0x20, 0x1000, 8, 9, 0x10000, 0x20000, 0x30003, 0x8000000, 0x10000000, 0x100, 0x40000, 3, 0x40000001}));
    int ca = cnt(n), cb = cnt(m);
    if (!below(30)) a = NULL;
    if (!below(40)) b = NULL;
    char aa[900], ab[900];
    if (a) narrow(aa, a, 900);
    if (b) narrow(ab, b, 900);
    LCID l = lc();
    const WCHAR *nm = ln();
    int found = -9;
    DWORD ff = f | PICK(((DWORD[]){0x100000, 0x200000, 0x400000, 0x800000, 0}));
#define AB() sw(a, a ? n : 0), P(","), sw(b, b ? m : 0)
    switch (op) {
    case 0:
    case 1:
        P("CompareStringW(%lx,%lx,%d,%d,", l, f, ca, cb);
        AB();
        CALL(CompareStringW(l, f, a, ca, b, cb));
        ANS();
        break;
    case 2:
        P("CompareStringEx(%ls,%lx,%d,%d,", nm ? nm : L"NULL", f, ca, cb);
        AB();
        CALL(CompareStringEx(nm, f, a, ca, b, cb, NULL, NULL, 0));
        ANS();
        break;
    case 3:
        P("CompareStringA(%lx,%lx,%d,%d,", l, f, ca < 0 ? -1 : 2, cb < 0 ? -1 : 1);
        AB();
        CALL(CompareStringA(l, f, a ? aa : NULL, ca < 0 ? ca : 2, b ? ab : NULL, cb < 0 ? cb : 1));
        ANS();
        break;
    case 4:
        P("CompareStringOrdinal(%d,%d,", ca, cb);
        AB();
        {
            int ig = below(2);
            P(",%d", ig);
            CALL(CompareStringOrdinal(a, ca, b, cb, ig));
        }
        ANS();
        break;
    case 5:
        P("lstrcmpW(");
        AB();
        CALL(lstrcmpW(a, b));
        ANS();
        break;
    case 6:
        P("lstrcmpiW(");
        AB();
        CALL(lstrcmpiW(a, b));
        ANS();
        break;
    case 7: {
        int ig = below(2);
        P("lstrcmp%sA(", ig ? "i" : "");
        AB();
        CALL(ig ? lstrcmpiA(a ? aa : NULL, b ? ab : NULL) : lstrcmpA(a ? aa : NULL, b ? ab : NULL));
        ANS();
    } break;
    case 8:
    case 9: {
        if (b && m > 2) cb = below(3);
        P("FindNLSStringEx(%ls,%lx,%d,%d,", nm ? nm : L"NULL", ff, ca, cb);
        AB();
        CALL(FindNLSStringEx(nm, ff, a, ca, b, cb, &found, NULL, NULL, 0));
        ANS();
        P(" len %d", found);
    } break;
    case 10:
        P("FindNLSString(%lx,%lx,%d,%d,", l, ff, ca, cb);
        AB();
        CALL(FindNLSString(l, ff, a, ca, b, cb, below(9) ? &found : NULL));
        ANS();
        P(" len %d", found);
        break;
    case 11: {
        DWORD o = PICK(((DWORD[]){0x400000, 0x800000, 0x100000, 0x200000, 0, 5}));
        int ig = below(2);
        P("FindStringOrdinal(%lx,%d,%d,%d,", o, ca, cb, ig);
        AB();
        CALL(FindStringOrdinal(o, a, ca, b, cb, ig));
        ANS();
    } break;
    }
    P("\n");
}
static void map_(int i) {
    int op = below(10), n;
    clear();
    P("%d %d ", i, op);
    const WCHAR *a = tw(&n, 60);
    int c = cnt(n), z = rm();
    LCID l = lc();
    const WCHAR *nm = ln();
    int an;
    const char *x = ta(&an, 60);
    int ac = cnt(an);
    void *o = below(12) ? out : NULL;
    DWORD f = PICK(((DWORD[]){0x100,    0x200,    0x100,     0x200,     0x400, 0x600, 0x1000200, 0x1000100, 0x100000, 0x200000,
                              0x400000, 0x800000, 0x2000000, 0x4000000, 0x300, 0,     0x401,     0x800,     1,        0x80000000}));
    DWORD fo = PICK(((DWORD[]){0x20, 0x40, 0x10, 0x80, 0x2000, 0, 0x60, 0x30, 0x90, 0x1000})), ct = PICK(((DWORD[]){1, 2, 4, 1, 3, 0, 8}));
    if (!below(40)) a = NULL;
    if (!below(40)) x = NULL;
#define OW(k)                                                                                                                                        \
    do {                                                                                                                                             \
        if (c_) P(": exception %lx", c_);                                                                                                            \
        else {                                                                                                                                       \
            P(": %d e%lu", (int)a_, e_);                                                                                                             \
            left(k);                                                                                                                                 \
        }                                                                                                                                            \
    } while (0)
    switch (op) {
    case 0:
    case 1:
        P("LCMapStringW(%lx,%lx,%d,%d%s,", l, f, c, z, o ? "" : ",NULL");
        sw(a, a ? n : 0);
        CALL(LCMapStringW(l, f, a, c, o, z));
        OW(!(f & 0x400));
        break;
    case 2:
        P("LCMapStringEx(%ls,%lx,%d,%d%s,", nm ? nm : L"NULL", f, c, z, o ? "" : ",NULL");
        sw(a, a ? n : 0);
        CALL(LCMapStringEx(nm, f, a, c, o, z, NULL, NULL, 0));
        OW(!(f & 0x400));
        break;
    case 3:
        P("LCMapStringA(%lx,%lx,%d,%d%s,", l, f, ac, z, o ? "" : ",NULL");
        sa(x, x ? an : 0);
        CALL(LCMapStringA(l, f, x, ac, o, z));
        OW(0);
        break;
    case 4:
        P("FoldStringW(%lx,%d,%d%s,", fo, c, z, o ? "" : ",NULL");
        sw(a, a ? n : 0);
        CALL(FoldStringW(fo, a, c, o, z));
        OW(1);
        break;
    case 5:
        P("FoldStringA(%lx,%d,%d%s,", fo, ac, z, o ? "" : ",NULL");
        sa(x, x ? an : 0);
        CALL(FoldStringA(fo, x, ac, o, z));
        OW(0);
        break;
    case 6:
        P("GetStringTypeW(%lx,%d,", ct, c);
        sw(a, a ? n : 0);
        CALL(GetStringTypeW(ct, a, c, (WORD *)out));
        OW(1);
        break;
    case 7:
        P("GetStringTypeA(%lx,%lx,%d,", l, ct, ac);
        sa(x, x ? an : 0);
        CALL(GetStringTypeA(l, ct, x, ac, (WORD *)out));
        OW(1);
        break;
    case 8: {
        int nf = PICK(((int[]){1, 2, 5, 6, 0, 7}));
        P("NormalizeString(%d,%d,%d%s,", nf, c, z, o ? "" : ",NULL");
        sw(a, a ? n : 0);
        CALL(p_NormalizeString(nf, a, c, o, z));
        OW(1);
        if (a) {
            CALL(p_IsNormalizedString(nf, a, c));
            ANS();
        }
    } break;
    case 9:
        P("GetStringTypeExW(%lx,%lx,%d,", l, ct, c);
        sw(a, a ? n : 0);
        CALL(GetStringTypeExW(l, ct, a, c, (WORD *)out));
        OW(1);
        break;
    }
    P("\n");
}
static void page(int i) {
    int op = below(9), n, an;
    clear();
    P("%d %d ", i, op);
    UINT p = cp();
    const WCHAR *a = tw(&n, 60);
    const char *x = ta(&an, 60);
    int c = cnt(n), ac = cnt(an), z = rm();
    void *o = below(12) ? out : NULL;
    if (!below(40)) a = NULL;
    if (!below(40)) x = NULL;
    BOOL used = 7;
    switch (op) {
    case 0:
    case 1:
    case 2: {
        DWORD f = PICK(((DWORD[]){0, 0, 0, 1, 2, 4, 8, 9, 0x100, 3}));
        P("MultiByteToWideChar(%u,%lx,%d,%d%s,", p, f, ac, z, o ? "" : ",NULL");
        sa(x, x ? an : 0);
        CALL(MultiByteToWideChar(p, f, x, ac, o, z));
        OW(1);
    } break;
    case 3:
    case 4:
    case 5: {
        DWORD f = PICK(((DWORD[]){0, 0, 0, 0x400, 0x80, 0x200, 0x220, 0x240, 0x210, 0x100, 1}));
        const char *d = PICK(((const char *[]){NULL, NULL, "x", "", "\x81\x40"}));
        BOOL *u = below(3) ? NULL : &used;
        P("WideCharToMultiByte(%u,%lx,%d,%d%s,%s,%s,", p, f, c, z, o ? "" : ",NULL",
          d ? *d == 'x' ? "x"
              : *d      ? "two"
                        : "empty"
            : "NULL",
          u ? "used" : "-");
        sw(a, a ? n : 0);
        CALL(WideCharToMultiByte(p, f, a, c, o, z, d, u));
        OW(0);
        P(" used %d", used);
    } break;
    case 6: {
        CPINFO q;
        memset(&q, 7, sizeof q);
        P("GetCPInfo(%u)", p);
        CALL(GetCPInfo(p, &q));
        ANS();
        hex(&q, sizeof q);
        CALL(IsValidCodePage(p));
        ANS();
        CALL(IsDBCSLeadByteEx(p, (BYTE)(0x60 + below(160))));
        ANS();
    } break;
    case 7: {
        int w = below(2);
        DWORD f = below(6) ? 0 : 1;
        P("GetCPInfoEx%c(%u,%lx)", w ? 'W' : 'A', p, f);
        CALL(w ? GetCPInfoExW(p, f, (CPINFOEXW *)out) : GetCPInfoExA(p, f, (CPINFOEXA *)out));
        ANS();
        hex(out, 24);
        if (a_) w ? w2(((CPINFOEXW *)out)->CodePageName) : P(" %s", ((CPINFOEXA *)out)->CodePageName);
    } break;
    case 8: {
        BYTE b = (BYTE)r();
        P("IsDBCSLeadByte(%x) ACP %u OEM %u", b, GetACP(), GetOEMCP());
        CALL(IsDBCSLeadByte(b));
        ANS();
    } break;
    }
    P("\n");
}
static SYSTEMTIME *st(void) {
    static SYSTEMTIME s;
    s = (SYSTEMTIME){1601 + below(600), 1 + below(12), below(7), 1 + below(28), below(24), below(60), below(60), below(1000)};
    if (!below(9)) ((WORD *)&s)[below(8)] = (WORD)below(100);
    if (!below(12)) s.wDay = 29 + below(4);
    return &s;
}
static const WCHAR *num(void) {
    return PICK(((const WCHAR *[]){
        L"0", L"1",   L"-1",  L"1234567.891", L"-1234567.5", L"0.005", L"-0.004", L".5", L"5.", L"",
        L"-", L"abc", L"1e5", L"00012",       L"999.999",    L"--1",   L"1.2.3",  L" 1", L"+1", L"123456789012345678901234567890.123456789"}));
}
static void form(int i) {
    int op = below(13), w = below(2), z = rm();
    clear();
    P("%d %c %d ", i, w ? 'W' : 'A', op);
    LCID l = lc();
    const WCHAR *nm = ln();
    void *o = below(12) ? out : NULL;
    SYSTEMTIME *s = below(12) ? st() : NULL;
    char pa[200], na[100];
#define ST()                                                                                                                                         \
    do {                                                                                                                                             \
        if (s) P("%d-%d-%d %d:%d:%d.%d(%d)", s->wYear, s->wMonth, s->wDay, s->wHour, s->wMinute, s->wSecond, s->wMilliseconds, s->wDayOfWeek);       \
        else P("now");                                                                                                                               \
    } while (0)
    static const WCHAR *const DP[] = {NULL,
                                      NULL,
                                      L"d",
                                      L"dd/MM/yyyy",
                                      L"dddd d MMMM yyyy",
                                      L"ddd MMM y",
                                      L"yy",
                                      L"yyyyy",
                                      L"gg",
                                      L"'it''s' d",
                                      L"'open d",
                                      L"",
                                      L"MMMMM",
                                      L"ddddd",
                                      L"H d",
                                      L"d MMMM",
                                      L"%d",
                                      L"\x4e2d"
                                      L"d\xe9"},
                              *const TP[] = {NULL,  NULL, L"h",   L"HH:mm:ss", L"hh:mm:ss tt", L"t",   L"ttt",    L"H'h'm",
                                             L"'x", L"",  L"hhh", L"s ss sss", L"d h",         L"mmm", L"'a''b'h"};
    static const WCHAR *const VP[] = {NULL, L"h:mm:ss", L"d hh", L"f", L"fff", L"ffffffffff", L"m's'", L"s.fff", L"'x' h", L"", L"hhmm"};
    const WCHAR *dp = PICK(DP), *tp = PICK(TP), *vp = PICK(VP), *nu = num();
    if (!below(30)) nu = NULL;
    switch (op) {
    case 0:
    case 1: {
        DWORD f = dp && below(4) ? 0 : PICK(((DWORD[]){0, 1, 2, 4, 8, 0x10, 0x20, 0x40, 0x80, 0x10, 3, 0x80000000, 0x40000000, 0x100}));
        if (!s) s = st();
        P("GetDateFormat(%lx,%lx,%d%s,", l, f, z, o ? "" : ",NULL");
        w2(dp);
        P(") ");
        ST();
        if (dp) narrow(pa, dp, 200);
        CALL(w ? GetDateFormatW(l, f, s, dp, o, z) : GetDateFormatA(l, f, s, dp ? pa : NULL, o, z));
        OW(w);
    } break;
    case 2: {
        if (!s) s = st();
        DWORD f = PICK(((DWORD[]){0, 1, 2, 8, 0x10}));
        P("GetDateFormatEx(%ls,%lx,%d,", nm ? nm : L"NULL", f, z);
        w2(dp);
        P(") ");
        ST();
        CALL(GetDateFormatEx(nm, f, s, dp, o, z, NULL));
        OW(1);
    } break;
    case 3:
    case 4: {
        DWORD f = PICK(((DWORD[]){0, 0, 1, 2, 4, 8, 0xC, 0x80000000, 0x40000000, 0x100, 6}));
        if (!s) s = st();
        P("GetTimeFormat(%lx,%lx,%d%s,", l, f, z, o ? "" : ",NULL");
        w2(tp);
        P(") ");
        ST();
        if (tp) narrow(pa, tp, 200);
        CALL(w ? GetTimeFormatW(l, f, s, tp, o, z) : GetTimeFormatA(l, f, s, tp ? pa : NULL, o, z));
        OW(w);
    } break;
    case 5:
    case 6:
    case 7:
    case 8: {
        int cur = op > 6;
        NUMBERFMTW q = {below(6), below(2), PICK(((UINT[]){0, 3, 32, 30, 1, 9, 10, 100})), L",", L".", below(6)};
        CURRENCYFMTW k = {q.NumDigits, q.LeadingZero, q.Grouping, L",", L".", below(18), below(5), L"$"};
        NUMBERFMTA qa = {q.NumDigits, q.LeadingZero, q.Grouping, ",", ".", q.NegativeOrder};
        CURRENCYFMTA ka_ = {k.NumDigits, k.LeadingZero, k.Grouping, ",", ".", k.NegativeOrder, k.PositiveOrder, "$"};
        if (!below(9)) q.lpDecimalSep = k.lpDecimalSep = L"", qa.lpDecimalSep = ka_.lpDecimalSep = "";
        if (!below(15)) q.lpThousandSep = NULL, qa.lpThousandSep = NULL;
        int own = below(2);
        DWORD f = below(9) ? 0 : PICK(((DWORD[]){0x80000000, 1}));
        if (nu) narrow(na, nu, 100);
        P("Get%sFormat(%lx,%lx,%d%s,", cur ? "Currency" : "Number", l, f, z, o ? "" : ",NULL");
        w2(nu);
        if (own)
            cur ? P(",{%u %u %u %u %u}", k.NumDigits, k.LeadingZero, k.Grouping, k.NegativeOrder, k.PositiveOrder)
                : P(",{%u %u %u %u}", q.NumDigits, q.LeadingZero, q.Grouping, q.NegativeOrder);
        if (cur) CALL(w ? GetCurrencyFormatW(l, f, nu, own ? &k : NULL, o, z) : GetCurrencyFormatA(l, f, nu ? na : NULL, own ? &ka_ : NULL, o, z));
        else CALL(w ? GetNumberFormatW(l, f, nu, own ? &q : NULL, o, z) : GetNumberFormatA(l, f, nu ? na : NULL, own ? &qa : NULL, o, z));
        OW(w);
    } break;
    case 9: {
        ULONGLONG d = (ULONGLONG)r() * below(100000);
        DWORD f = below(5) ? 0 : 1;
        P("GetDurationFormat(%lx,%lx,%d,", l, f, z);
        w2(vp);
        P(") ");
        if (s) ST();
        else P("%llu", d);
        CALL(GetDurationFormat(l, f, s, d, vp, o, z));
        OW(1);
        CALL(GetDurationFormatEx(nm, f, s, d, vp, o, z));
        ANS();
    } break;
    case 10: {
        DWORD t = below(90) | (below(9) ? 0 : 0x20000000), c = PICK(((DWORD[]){1, 1, 2, 3, 12, 99, 0xFFFFFFFF})), v = 9;
        int num_ = !(t >> 29) ? 0 : 1;
        P("GetCalendarInfo(%lx,%lx,%lx,%d%s)", l, c, t, z, o ? "" : ",NULL");
        CALL(w ? GetCalendarInfoW(l, c, t, num_ ? NULL : o, num_ ? 0 : z, num_ ? &v : NULL)
               : GetCalendarInfoA(l, c, t, num_ ? NULL : o, num_ ? 0 : z, num_ ? &v : NULL));
        OW(w);
        P(" %lu", v);
    } break;
    case 11:
    case 12: {
        DWORD t = PICK(((DWORD[]){below(0x100), below(0x100), 0x1000 + below(0x100), below(0x80), 0x5C, 0x59})) |
                  (below(6) ? 0 : PICK(((DWORD[]){0x20000000, 0x80000000, 0x40000000, 0x10000000})));
        if ((t & 0x20000000) && z > 4) z = below(4);
        P("GetLocaleInfo%s(%lx,%d%s,", op == 12 ? "Ex" : "", t, z, o ? "" : ",NULL");
        if (op == 12) {
            P("%ls)", nm ? nm : L"NULL");
            CALL(GetLocaleInfoEx(nm, t, o, z));
            OW(1);
        } else {
            P("%lx)", l);
            CALL(w ? GetLocaleInfoW(l, t, o, z) : GetLocaleInfoA(l, t, o, z));
            OW(w);
        }
    } break;
    }
    P("\n");
}
static int seen_;
static BOOL CALLBACK ew(WCHAR *w) {
    if (seen_++ < 40) P(" "), w2(w);
    return seen_ < 60;
}
static BOOL CALLBACK ea(char *a) {
    if (seen_++ < 40) P(" %s", a);
    return seen_ < 60;
}
static BOOL CALLBACK ex(WCHAR *w, DWORD f, LPARAM p) {
    if (seen_++ < 40) P(" "), w2(w), P("/%lx", f);
    (void)p;
    return seen_ < 60;
}
static void misc(int i) {
    int op = below(26), n, w = below(2);
    clear();
    P("%d %c %d ", i, w ? 'W' : 'A', op);
    int z = rm();
    LCID l = lc();
    const WCHAR *nm = ln();
    const WCHAR *a = tw(&n, 60);
    int an;
    const char *x = ta(&an, 60);
    void *o = below(12) ? out : NULL;
    const WCHAR *oa = a;
    const char *ox = x;
    if (!below(20)) a = NULL, x = NULL;
    DWORD f = PICK(((DWORD[]){0, 0, 1, 2, 3, 0x8000000, 0x10}));
    static const WCHAR *const DN[] = {L"example.com",
                                      L"b\xfc"
                                      L"cher.de",
                                      L"xn--bcher-kva.de",
                                      L"\x4e2d\x56fd.cn",
                                      L"a..b",
                                      L"",
                                      L"-a.com",
                                      L"a_b.c",
                                      L"EXAMPLE.Com.",
                                      L"a b.c",
                                      L"\xD83D\xDE00.x",
                                      L"\xDF.de",
                                      L"xn--.x"};
    switch (op) {
    case 0:
        P("LocaleNameToLCID(%ls,%lx)", nm ? nm : L"NULL", f);
        CALL(LocaleNameToLCID(nm, f));
        ANS();
        break;
    case 1:
        P("LCIDToLocaleName(%lx,%lx,%d)", l, f, z);
        CALL(LCIDToLocaleName(l, o, z, f));
        OW(1);
        break;
    case 2:
        P("ResolveLocaleName(%ls,%d)", nm ? nm : L"NULL", z);
        CALL(ResolveLocaleName(nm, o, z));
        OW(1);
        break;
    case 3:
        P("IsValidLocale(%lx)", l);
        CALL(IsValidLocale(l, 1 + below(2)));
        ANS();
        CALL(IsValidLocaleName(nm));
        P(" %ls", nm ? nm : L"NULL");
        ANS();
        CALL(ConvertDefaultLocale(l));
        ANS();
        break;
    case 4:
        P("GetUser/System %d", z);
        CALL(below(2) ? GetUserDefaultLocaleName(o, z) : GetSystemDefaultLocaleName(o, z));
        OW(1);
        P(" %lx %lx %x %x %lx", GetUserDefaultLCID(), GetSystemDefaultLCID(), GetUserDefaultLangID(), GetSystemDefaultLangID(), GetThreadLocale());
        break;
    case 5: {
        P("SetThreadLocale(%lx)", l);
        CALL(SetThreadLocale(l));
        ANS();
        P(" %lx", GetThreadLocale());
        SetThreadLocale(0x409);
    } break;
    case 6: {
        GEOID g = PICK(((GEOID[]){244, 118, 94, 0, 9999, 122, 10026358, 39070, 1}));
        GEOTYPE t = below(20);
        P("GetGeoInfo(%ld,%lu,%d)", g, t, z);
        CALL(w ? GetGeoInfoW(g, t, o, z, below(3) ? 0x409 : 0) : GetGeoInfoA(g, t, o, z, 0x409));
        OW(w);
    } break;
    case 7: {
        const WCHAR *g = PICK(((const WCHAR *[]){L"US", L"IT", L"it", L"XX", L"419", L"001", L"", NULL, L"USA"}));
        GEOTYPE t = below(20);
        P("GetGeoInfoEx(%ls,%lu,%d)", g ? g : L"NULL", t, z);
        CALL(GetGeoInfoEx((PWSTR)g, t, o, z));
        OW(1);
    } break;
    case 8: {
        P("GetUserGeoID");
        CALL(GetUserGeoID(PICK(((GEOCLASS[]){16, 14, 0}))));
        ANS();
        CALL(GetUserDefaultGeoName(o, z));
        OW(1);
    } break;
    case 9:
    case 10: {
        const WCHAR *d = PICK(DN);
        DWORD q = below(4);
        P("Idn%d(%lx,%d,", op, q, z);
        w2(d);
        int c = below(4) ? -1 : (int)wcslen(d);
        CALL(op == 9 ? p_IdnToAscii(q, d, c, o, z) : p_IdnToUnicode(q, d, c, o, z));
        OW(1);
        CALL(p_IdnToNameprepUnicode(q, d, c, o, z));
        OW(1);
    } break;
    case 11: {
        int c = cnt(n);
        P("GetStringScripts(%lx,%d,%d,", f & 1, c, z);
        sw(a, a ? n : 0);
        CALL(p_GetStringScripts(f & 1, a, c, o, z));
        OW(1);
    } break;
    case 12: {
        const WCHAR *s1 = PICK(((const WCHAR *[]){L"Latn;", L"Latn;Grek;", L"", L"Zyyy;Latn;", L"latn;", L"Latn", NULL})),
                    *s2 = PICK(((const WCHAR *[]){L"Latn;", L"Grek;", L"", L"Latn;Cyrl;"}));
        P("VerifyScripts(%lx,", f & 1);
        w2(s1);
        w2(s2);
        CALL(p_VerifyScripts(f & 1, s1, below(5) ? -1 : 3, s2, -1));
        ANS();
    } break;
    case 13: {
        int c = below(6) ? (int)below(12) : -1;
        P("lstrcpyn(%d,", c);
        w ? sw(a, a ? n : 0) : sa(x, x ? an : 0);
        CALL((w ? (void *)lstrcpynW(o, a, c) : (void *)lstrcpynA(o, x, c)) == o);
        OW(w);
    } break;
    case 14: {
        P("lstrcpy(");
        w ? sw(a, a ? n : 0) : sa(x, x ? an : 0);
        CALL((w ? (void *)lstrcpyW(o, a) : (void *)lstrcpyA(o, x)) == o);
        OW(w);
    } break;
    case 15: {
        P("lstrcat(");
        w ? sw(a, a ? n : 0) : sa(x, x ? an : 0);
        w ? (void)wcscpy(wo, L"head") : (void)strcpy(ao, "head");
        CALL((w ? (void *)lstrcatW(o, a) : (void *)lstrcatA(o, x)) == o);
        OW(w);
    } break;
    case 16:
        P("lstrlen(");
        w ? sw(a, a ? n : 0) : sa(x, x ? an : 0);
        CALL(w ? lstrlenW(a) : lstrlenA(x));
        ANS();
        break;
    case 17: {
        NLSVERSIONINFOEX v;
        memset(&v, 7, sizeof v);
        v.dwNLSVersionInfoSize = PICK(((DWORD[]){sizeof v, sizeof(NLSVERSIONINFO), 12, 0, sizeof v}));
        int k = below(3);
        DWORD fn = below(4) ? 1 : 2;
        P("GetNLSVersion%s(%lx,%lx,%lu)", k ? "Ex" : "", fn, l, v.dwNLSVersionInfoSize);
        CALL(k ? GetNLSVersionEx(fn, nm, &v) : GetNLSVersion(fn, l, (NLSVERSIONINFO *)&v));
        ANS();
        hex(&v, sizeof v);
    } break;
    case 18: {
        P("IsNLSDefinedString(%lx,", f);
        sw(a, a ? n : 0);
        NLSVERSIONINFO v = {sizeof v};
        CALL(IsNLSDefinedString(1, f, &v, a, cnt(n)));
        ANS();
        CALL(IsValidNLSVersion(1, nm, (NLSVERSIONINFOEX *)&v));
        ANS();
    } break;
    case 19: {
        seen_ = 0;
        DWORD k = PICK(((DWORD[]){1, 2, 3, 0, 4, 8}));
        int which = below(5);
        P("Enum %d %lx %lx", which, k, l);
        CALL(which == 0   ? w ? EnumSystemLocalesW(ew, k) : EnumSystemLocalesA(ea, k)
             : which == 1 ? w ? EnumDateFormatsW(ew, l, k) : EnumDateFormatsA(ea, l, k)
             : which == 2 ? w ? EnumTimeFormatsW(ew, l, k) : EnumTimeFormatsA(ea, l, k)
             : which == 3 ? w ? EnumCalendarInfoW(ew, l, 0xFFFFFFFF, k) : EnumCalendarInfoA(ea, l, 1, k)
                          : EnumSystemLocalesEx(ex, k, 0, NULL));
        ANS();
        P(" n%d", seen_);
    } break;
    case 20: {
        P("LCIDs ");
        for (int k = 0; k < 4; k++) {
            LCID q = below(3) ? 0x400 + below(0x100) : r() & 0xFFFFF;
            CALL(IsValidLocale(q, 1));
            P(" %lx", q);
            ANS();
        }
    } break;
    case 21: {
        WORD lg = PICK(((WORD[]){0x409, 0x410, 0, 0x1234, 0x400}));
        P("VerLanguageName(%x,%d)", lg, z < 0 ? 5 : z);
        CALL(w ? VerLanguageNameW(lg, o, z < 0 ? 5 : z) : VerLanguageNameA(lg, o, z < 0 ? 5 : z));
        OW(w);
    } break;
    case 22: {
        ULONG q = 9, s = PICK(((ULONG[]){0, 100, 100, 3}));
        DWORD k = PICK(((DWORD[]){8, 4, 0, 0x18, 0x34}));
        int which = below(4);
        P("UILanguages %d %lx %lu", which, k, s);
        CALL(which == 0   ? GetThreadPreferredUILanguages(k, &q, s ? wo : NULL, &s)
             : which == 1 ? GetUserPreferredUILanguages(k & 0xF, &q, s ? wo : NULL, &s)
             : which == 2 ? GetSystemPreferredUILanguages(k & 0xF, &q, s ? wo : NULL, &s)
                          : GetProcessPreferredUILanguages(k & 0xF, &q, s ? wo : NULL, &s));
        OW(1);
        P(" q%lu s%lu", q, s);
    } break;
    case 23: {
        DWORD t = PICK(((DWORD[]){0x1F, 0x1D, 0xE, 0x20, 5, 0x1003}));
        const WCHAR *v = PICK(((const WCHAR *[]){L"dd.MM.yyyy", L"-", L".", L"", L"abcdefgh", NULL}));
        P("SetLocaleInfo(%lx,%lx,", l, t);
        w2(v);
        char na[50];
        if (v) narrow(na, v, 50);
        WCHAR was[90] = L"";
        GetLocaleInfoW(0x400, t, was, 90);
        CALL(w ? SetLocaleInfoW(l, t, v) : SetLocaleInfoA(l, t, v ? na : NULL));
        ANS();
        WCHAR q[90] = L"";
        GetLocaleInfoW(0x400, t, q, 90);
        w2(q);
        if (wcscmp(was, q)) SetLocaleInfoW(0x400, t, was);
    } break;
    case 24: {
        P("IsReadingRTL/IsTextUnicode(");
        sw(oa, n);
        int fl = PICK(((int[]){0xF, 0xFFFF, 1, 2, 0xF0, 0xF000}));
        BOOL q;
        (void)q;
        CALL(IsTextUnicode(oa, 2 * n, below(2) ? &fl : NULL));
        ANS();
        P(" %x", fl);
        (void)ox;
    } break;
    case 25: {
        P("CharNext/ordinal");
        CALL(GetNumberFormatEx(nm, 0, num(), NULL, o, z));
        OW(1);
        CALL(GetCurrencyFormatEx(nm, 0, num(), NULL, o, z));
        OW(1);
        CALL(GetTimeFormatEx(nm, 8, st(), NULL, o, z));
        OW(1);
        CALL(GetCalendarInfoEx(nm, 1, NULL, below(60), o, z, NULL));
        OW(1);
    } break;
    }
    P("\n");
}
int main(int argc, char **argv) {
    const unsigned seed = argc > 1 ? strtoul(argv[1], NULL, 10) : 1;
    const int n = argc > 2 ? (int)strtoul(argv[2], NULL, 10) : 1500;
    if (!load()) return 1;
    setvbuf(stdout, NULL, _IOFBF, 1 << 16);
    static const struct {
        const char *n;
        void (*f)(int);
    } G[] = {{"cmp", cmp_}, {"map", map_}, {"page", page}, {"form", form}, {"misc", misc}};
    for (unsigned g = 0; g < sizeof G / sizeof *G; g++) {
        if (argc > 3 && strcmp(argv[3], "all") && strcmp(argv[3], G[g].n)) continue;
        rs = seed * 1000003ull + g;
        for (int i = 0; i < n; i++) {
            unsigned long long at = rs;
            G[g].f(i);
            rs = at * 6364136223846793005ull + 99991;
        }
    }
    P("done\n");
    return 0;
}
