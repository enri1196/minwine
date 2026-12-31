// level: crt
// cflags: -fms-extensions -Wno-unused-function
//
// M11, D1450: random calls of kernelbase's functions for paths, strings and addresses, one
// readable line for each answer:
//   <number> <function>(<arguments>): <answer> e<last error> [<buffers that were written>]
// The same seed makes the same calls everywhere, so the answers of Windows, of the DLL before
// and of the new one can be compared line by line. Without arguments: 60 calls of each function
// in each of its forms.
//   m11_kernelbase_shell_random [seed] [calls] [function]
#include "edges.h"
static unsigned long long rs;
static unsigned r(void) {
    rs = rs * 6364136223846793005ull + 1442695040888963407ull;
    return (unsigned)(rs >> 33);
}
static unsigned below(unsigned n) { return r() % n; }
#define PICK(a) (a)[below(sizeof(a) / sizeof *(a))]
#define P(...) printf(__VA_ARGS__)

static void unit(unsigned c) {
    if (c >= 32 && c < 127) P("%c", c);
    else P("{%x}", c);
}

// ------------------------------------------------------------ texts
static const WCHAR *const PATHS[] = {L"C:", L"c:", L"\\", L"\\", L"\\", L"\\\\", L"/", L".", L"..", L" ", L"a", L"B", L"a.b", L".txt", L"\\\\?\\", L"UNC\\", L"\\\\?\\Volume{01234567-89ab-cdef-0123-456789abcdef}",
                                     L"\"", L":", L"1:", L"\xE9", L"\xC9", L"srv\\share", L",", L"-7", L"12", L";", L"abcdefgh", L"C:\\", L"\\\\?\\C:\\", L"windows"};
static const WCHAR *const URLS[] = {L"http:", L"HTTP://", L"http://", L"https://", L"file:", L"file://", L"file:///", L"mailto:", L"ftp://", L"about:", L"abc:", L"javascript:", L"a", L"b.c", L"/", L"/", L"//", L"?", L"#",
                                    L"%20", L"%41", L"%2f", L"%", L"%e9", L"..", L".", L"../", L"./", L"@", L":80", L"C:", L"C|", L" ", L"\\", L"www.", L"\xE9", L"&", L"\t", L"=", L"C:\\a", L"\\\\s\\t", L"localhost", L"<", L"X"};
static const WCHAR *const WORDS[] = {L"a", L"A", L"b", L"B", L"ab", L"aB", L" ", L"  ", L"\t", L"1", L"0", L"10", L"0x", L"x", L"F", L"-", L"+", L"\xE9", L"\xC9", L"\xDF", L"\xB5", L"\xFF", L".", L"9999999999", L"\xD7"};
static WCHAR store[8][1400];
static char store_a[8][1400];
static int used;
static const void *bytes_of(const WCHAR *w) {
    char *a = store_a[used++ % 8];
    int i = 0;
    do a[i] = (char)w[i];
    while (w[i++]);
    return a;
}
// A text of the kind 'p', 'u' or 's', in the width that is asked.
static const void *text(char kind, int wide, int most) {
    WCHAR *w = store[used++ % 8];
    *w = 0;
    if (!below(30)) {
        // About as long as a path may be.
        if (below(2)) wcscpy(w, L"C:\\");
        for (int n = (int)wcslen(w), all = 250 + below(14); n < all; n++) w[n] = below(9) ? 'x' : below(3) ? '.' : '\\', w[n + 1] = 0;
    }
    for (int n = below(most + 1); n > 0; n--) wcscat(w, kind == 'p' ? PICK(PATHS) : kind == 'u' ? PICK(URLS) : PICK(WORDS));
    return wide ? w : bytes_of(w);
}
static int length(const void *t, int wide) { return wide ? (int)wcslen(t) : (int)strlen(t); }
static void show(const void *t, int wide) {
    P("\"");
    for (int i = 0, n = length(t, wide); i < n; i++) unit(wide ? ((const WCHAR *)t)[i] : ((const BYTE *)t)[i]);
    P("\"");
}

// ------------------------------------------------------------ the functions
//
// What a function gives: p a pointer, b a number, h an HRESULT, v nothing.
// What it takes: P U S a text of the program's (a path, an address, a word); p u s one that is
// changed in place; o room for an answer; n where its size is; N a size; k a size for PathCch;
// c a character; e a place in the text before it; i j a number of 4 or 8 bytes that is answered;
// x a pointer that is answered; d the number 0 or 1; f one of `flags`.
static const struct function {
    const char *name, *form;
    int forms; // 1: W alone, without a letter; 2: W alone; 3: A and W
    DWORD flags[14];
    int all;
} F[] = {
#define FLAGS(...) {__VA_ARGS__}, sizeof((DWORD[]){__VA_ARGS__}) / 4
#define NONE {0}, 1
    {"PathAddBackslash", "pp", 3, NONE}, {"PathRemoveBackslash", "pp", 3, NONE}, {"PathRemoveExtension", "vp", 3, NONE},
    {"PathRemoveFileSpec", "bp", 3, NONE}, {"PathStripToRoot", "bp", 3, NONE}, {"PathStripPath", "vp", 3, NONE},
    {"PathUnquoteSpaces", "bp", 3, NONE}, {"PathQuoteSpaces", "bp", 3, NONE}, {"PathFindExtension", "pP", 3, NONE},
    {"PathFindFileName", "pP", 3, NONE}, {"PathSkipRoot", "pP", 3, NONE}, {"PathGetDriveNumber", "bP", 3, NONE},
    {"PathIsRelative", "bP", 3, NONE}, {"PathIsRoot", "bP", 3, NONE}, {"PathIsUNC", "bP", 3, NONE}, {"PathAddExtension", "bpP", 3, NONE},
    {"PathRenameExtension", "bpP", 3, NONE}, {"PathAppend", "bpP", 3, NONE}, {"PathCanonicalize", "boP", 3, NONE},
    {"PathCombine", "poPP", 3, NONE}, {"PathCommonPrefix", "bPPo", 3, NONE}, {"PathIsPrefix", "bPP", 3, NONE},
    {"PathIsSameRoot", "bPP", 3, NONE}, {"PathRelativePathTo", "boPfPf", 3, FLAGS(0, 0x10, 0x20)}, {"PathFindNextComponent", "pP", 3, NONE},
    {"PathGetArgs", "pP", 3, NONE}, {"PathIsFileSpec", "bP", 3, NONE}, {"PathIsLFNFileSpec", "bP", 3, NONE},
    {"PathIsUNCServer", "bP", 3, NONE}, {"PathIsUNCServerShare", "bP", 3, NONE}, {"PathParseIconLocation", "bp", 3, NONE},
    {"PathIsURL", "bU", 3, NONE},
    {"PathCchSkipRoot", "hPx", 1, NONE}, {"PathCchIsRoot", "bP", 1, NONE}, {"PathCchAddBackslash", "hpk", 1, NONE},
    {"PathCchAddBackslashEx", "hpkxy", 1, NONE}, {"PathCchRemoveBackslash", "hpk", 1, NONE}, {"PathCchRemoveBackslashEx", "hpkxy", 1, NONE},
    {"PathCchFindExtension", "hPkx", 1, NONE}, {"PathCchAddExtension", "hpkP", 1, NONE}, {"PathCchRenameExtension", "hpkP", 1, NONE},
    {"PathCchRemoveExtension", "hpk", 1, NONE}, {"PathCchRemoveFileSpec", "hpk", 1, NONE}, {"PathCchStripPrefix", "hpk", 1, NONE},
    {"PathCchStripToRoot", "hpk", 1, NONE}, {"PathCchCanonicalize", "hokP", 1, NONE},
    {"PathCchCanonicalizeEx", "hokPf", 1, FLAGS(0, 1, 3, 5, 8, 0x10, 0x20, 0x40, 0x61, 2, 0x11, 0x80, 0x78)}, {"PathCchCombine", "hokPP", 1, NONE},
    {"PathCchCombineEx", "hokPPf", 1, FLAGS(0, 1, 3, 5, 8, 0x10, 0x20, 0x40, 0x61, 2, 0x11, 0x80, 0x78)}, {"PathCchAppend", "hpkP", 1, NONE},
    {"PathCchAppendEx", "hpkPf", 1, FLAGS(0, 1, 3, 5, 8, 0x10, 0x20, 0x40, 0x61, 2, 0x11, 0x80, 0x78)},
    {"StrChr", "pSc", 3, NONE}, {"StrChrI", "pSc", 3, NONE}, {"StrRChr", "pSec", 3, NONE}, {"StrRChrI", "pSec", 3, NONE}, {"StrStr", "pSS", 3, NONE},
    {"StrStrI", "pSS", 3, NONE}, {"StrRStrI", "pSeS", 3, NONE}, {"StrSpn", "bSS", 3, NONE}, {"StrCSpn", "bSS", 3, NONE}, {"StrCSpnI", "bSS", 3, NONE},
    {"StrPBrk", "pSS", 3, NONE}, {"StrDup", "SS", 3, NONE}, {"StrCatBuff", "psSN", 3, NONE}, {"StrTrim", "bsS", 3, NONE}, {"StrToInt", "bS", 3, NONE},
    {"StrToIntEx", "bSfi", 3, FLAGS(0, 1, 2, 3)}, {"StrToInt64Ex", "bSfj", 3, FLAGS(0, 1, 2, 3)}, {"StrCmpN", "bSSN", 3, NONE},
    {"StrCmpNI", "bSSN", 3, NONE}, {"StrIsIntlEqual", "bdSSN", 3, NONE}, {"StrCmpC", "bSS", 3, NONE}, {"StrCmpIC", "bSS", 3, NONE},
    {"StrCmpNC", "bSSN", 3, NONE}, {"StrCmpNIC", "bSSN", 3, NONE}, {"StrChrN", "pScN", 2, NONE}, {"StrChrNI", "pScN", 2, NONE},
    {"StrStrN", "pSSN", 2, NONE}, {"StrStrNI", "pSSN", 2, NONE}, {"StrCmp", "bSS", 2, NONE}, {"StrCmpI", "bSS", 2, NONE},
    {"StrCmpLogical", "bSS", 2, NONE}, {"StrCpyN", "poSN", 2, NONE}, {"StrCatChain", "bsNNS", 2, NONE},
    {"UrlEscape", "hUonf", 3, FLAGS(0, 0x4000000, 0x1000, 0x2000, 0x3000, 0x40000, 0x80000, 0x2000000, 0x42000, 0x6000000)},
    {"UrlCanonicalize", "hUonf", 3, FLAGS(0, 0, 0x8000000, 0x10000000, 0x20000000, 0x4000000, 0x40000000, 0x20001000, 0x20040000, 0x2000000, 0x6000000, 0x10040000)},
    {"UrlCombine", "hUUonf", 3, FLAGS(0, 0, 0x8000000, 0x10000000, 0x20000000, 0x4000000, 0x40000000, 0x2000000, 0x6000000)},
    {"UrlCreateFromPath", "hPonf", 3, NONE}, {"PathCreateFromUrl", "hUonf", 3, NONE},
    {"UrlUnescape", "hUonf", 3, FLAGS(0, 0, 0x2000000, 0x40000, 0x2040000)}, {"UrlUnescape", "hu00f", 3, FLAGS(0x100000, 0x2100000, 0x140000)},
    {"UrlApplyScheme", "hUonf", 3, FLAGS(1, 2, 4, 8, 7, 9, 0xF, 0)}, {"UrlGetPart", "hUonff", 3, FLAGS(0, 1, 2, 3, 4, 5, 6, 7, 1, 0x80000000)},
    {"UrlGetLocation", "pU", 3, NONE}, {"UrlCompare", "bUUd", 3, NONE}, {"UrlHash", "hUoN", 3, NONE},
    {"UrlIs", "bUf", 3, FLAGS(0, 1, 2, 3, 4, 5, 6, 7, 99)}, {"UrlIsNoHistory", "bU", 3, NONE}, {"UrlIsOpaque", "bU", 3, NONE},
    {"UrlFixup", "hUoN", 2, NONE}, {"PathCreateFromUrlAlloc", "hUxf", 1, FLAGS(0, 0, 1)},
};

static BYTE room[2][70000];
static ULONG_PTR numbers[8];

static void buffer(int at, int wide) {
    int n = sizeof room[at];
    while (n && room[at][n - 1] == 7) n--;
    P(" [");
    for (int i = 0; i < (wide ? (n + 1) / 2 : n) && i < 1200; i++) unit(wide ? ((WCHAR *)room[at])[i] : room[at][i]);
    P("]");
}
static int size_of_room(int n) { return PICK(((int[]){0, 1, 2, 3, n, n + 1, n + 2, 7, 12, 260, 300, 1000, 1000, 1000})); }

static void one(int number, const struct function *f, int wide, FARPROC p) {
    ULONG_PTR a[7] = {0};
    void *bases[7] = {0};
    int n = 0, last = 0, rooms = 0;
    memset(room, 7, 4000);
    memset(room[1], 7, 4000);
    P("%d %s%s(", number, f->name, f->forms == 1 ? "" : wide ? "W" : "A");
    for (const char *k = f->form + 1; *k; k++, n++) {
        const char lower = *k | 0x20;
        if (n) P(",");
        if (strchr("PUSpus", *k)) {
            if (!below(40)) {
                P("NULL");
                last = 0;
                continue;
            }
            const void *t = text(lower, wide, 5);
            last = length(t, wide);
            show(t, wide);
            if (*k == lower) {
                memcpy(room[rooms], t, (size_t)(last + 1) << wide);
                t = room[rooms++];
            }
            a[n] = (ULONG_PTR)t;
        } else switch (*k) {
            case 'o':
                if (below(40)) a[n] = (ULONG_PTR)room[rooms++], P("out");
                else P("NULL");
                break;
            case 'n':
                numbers[n] = size_of_room(last);
                if (below(40)) a[n] = (ULONG_PTR)&numbers[n], P("&%lu", (DWORD)numbers[n]);
                else P("NULL");
                break;
            case 'N': a[n] = below(20) ? (DWORD)size_of_room(last) : (DWORD)-1, P("%ld", (long)a[n]); break;
            case 'k': a[n] = below(4) ? 260 : PICK(((DWORD[]){0, 1, 2, 3, 5, 10, 300, 0x7FFF, 0x8000, 0x8001, last + 1, last + 2, last + 3})), P("%lu", (DWORD)a[n]); break;
            case 'c': {
                const WCHAR c = PICK(WORDS)[0];
                a[n] = below(20) ? wide ? c : (BYTE)c : 0;
                P("'"), unit((unsigned)a[n]), P("'");
            } break;
            case 'e':
                if (below(4) && a[n - 1]) {
                    int at = below(last + 1);
                    a[n] = a[n - 1] + ((ULONG_PTR)at << wide), P("+%d", at);
                } else P("NULL");
                break;
            case 'i': case 'j': case 'x': case 'y':
                numbers[n] = 777;
                if (below(30)) a[n] = (ULONG_PTR)&numbers[n], P("&");
                else P("NULL");
                break;
            case 'd': a[n] = below(2), P("%lu", (DWORD)a[n]); break;
            case 'f': a[n] = f->flags[below(f->all)], P("%lx", (DWORD)a[n]); break;
            default: P("NULL"); break;
        }
        bases[n] = (void *)a[n];
    }
    static LONGLONG big;
    big = 777;
    const char *j = strchr(f->form, 'j');
    if (j && a[j - f->form - 1]) a[j - f->form - 1] = (ULONG_PTR)&big;
    DWORD code = 0, error;
    volatile ULONG_PTR said = 0;
    SetLastError(777);
#define T(...) FAULT_CODE(code, said = ((ULONG_PTR(WINAPI *)(__VA_ARGS__))(void *)p)
#define U ULONG_PTR
    switch (n) {
    case 1: T(U)(a[0])); break;
    case 2: T(U, U)(a[0], a[1])); break;
    case 3: T(U, U, U)(a[0], a[1], a[2])); break;
    case 4: T(U, U, U, U)(a[0], a[1], a[2], a[3])); break;
    case 5: T(U, U, U, U, U)(a[0], a[1], a[2], a[3], a[4])); break;
    case 6: T(U, U, U, U, U, U)(a[0], a[1], a[2], a[3], a[4], a[5])); break;
    }
    error = GetLastError();
    P("): ");
    if (code) {
        P("exception %lx\n", code);
        return;
    }
    // A pointer as the argument that it points into.
#define PLACE(v)                                                                                                       \
    do {                                                                                                               \
        const ULONG_PTR v_ = (v);                                                                                      \
        int hit = 0;                                                                                                   \
        if (!v_) P("NULL"), hit = 1;                                                                                   \
        for (int i = 0; i < n && !hit; i++)                                                                            \
            if (bases[i] && v_ >= (ULONG_PTR)bases[i] && v_ - (ULONG_PTR)bases[i] < 2800 && strchr("PUSpuso", f->form[i + 1])) \
                P("arg%d+%d", i, (int)((v_ - (ULONG_PTR)bases[i]) >> wide)), hit = 1;                                  \
        if (!hit) P("elsewhere");                                                                                      \
    } while (0)
    switch (f->form[0]) {
    case 'p': PLACE(said); break;
    case 'b': P("%d", (int)said); break;
    case 'h': P("%lx", (DWORD)said); break;
    case 'S':
        if (said) show((void *)said, wide), P(" of %d", (int)LocalSize((HLOCAL)said)), LocalFree((HLOCAL)said);
        else P("NULL");
        break;
    default: P("void"); break;
    }
    P(" e%lu", error);
    for (int i = 0; i < n; i++)
        switch (f->form[i + 1]) {
        case 'n': case 'i': case 'y':
            if (a[i]) P(" %ld", (long)numbers[i]);
            break;
        case 'j':
            if (a[i]) P(" %lld", big);
            break;
        case 'x':
            if (!a[i]) break;
            P(" ");
            if (numbers[i] == 777) P("untouched");
            else if (!strcmp(f->name, "PathCreateFromUrlAlloc") && numbers[i]) show((void *)numbers[i], 1), LocalFree((HLOCAL)numbers[i]);
            else PLACE(numbers[i]);
            break;
        }
    for (int i = 0; i < rooms; i++) buffer(i, wide && strcmp(f->name, "UrlHash"));
    P("\n");
}

#ifndef SEED
#define SEED 1
#define CALLS 60
#endif

int main(int argc, char **argv) {
    const unsigned seed = argc > 1 ? strtoul(argv[1], NULL, 10) : SEED;
    const int calls = argc > 2 ? (int)strtoul(argv[2], NULL, 10) : CALLS;
    const HMODULE k = GetModuleHandleW(L"kernelbase.dll"), other = LoadLibraryW(L"shlwapi.dll");
    setvbuf(stdout, NULL, _IOFBF, 1 << 16);
    memset(room, 7, sizeof room);
    int number = 0;
    for (unsigned i = 0; i < sizeof F / sizeof *F; i++)
        for (int wide = 1; wide >= 0; wide--) {
            char name[60];
            if (!wide && F[i].forms != 3) continue;
            sprintf(name, "%s%s", F[i].name, F[i].forms == 1 ? "" : wide ? "W" : "A");
            FARPROC p = GetProcAddress(k, name);
            const char *from = "";
            if (!p) p = GetProcAddress(other, name), from = " (of shlwapi)";
            if (argc > 3 && strcmp(argv[3], F[i].name) && strcmp(argv[3], name)) continue;
            P("== %s%s\n", name, p ? from : " is not there");
            rs = (seed * 1000003ull + i) * 2 + wide;
            for (int c = 0; p && c < calls; c++) {
                const unsigned long long at = rs;
                one(number++, &F[i], wide, p);
                rs = at * 6364136223846793005ull + 99991;
            }
        }
    P("done\n");
    return 0;
}
