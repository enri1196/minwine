// level: crt
// link: user32
// cflags: -fms-extensions
//
// The questions that the runs C41 to C43 leave open (D1467): what wnsprintf makes of the
// rest of its formats, how a pattern ends at the end of a name and which letters are the
// same to it, and how a time of today reads. It only prints.
#ifndef WIDE
#include "m11_shlwapi_ask.h"

#define WIDE 0
#include "m11_shlwapi_probe5.c"
#undef WIDE
#define WIDE 1
#include "m11_shlwapi_probe5.c"
#undef WIDE

static void letters(void) {
    F(BOOL, PathMatchSpecW, (LPCWSTR, LPCWSTR));
    F(BOOL, PathMatchSpecA, (LPCSTR, LPCSTR));
    static const WCHAR pairs[][2] = {{0xE9, 0xC9}, {0xE9, 'e'}, {0x3B1, 0x391}, {0x3C2, 0x3A3}, {0x3C3, 0x3C2}, {0x131, 'I'}, {0x130, 'i'}, {0xFF, 0x178}, {0xB5, 0x39C}, {0x17F, 's'}, {0x1C5, 0x1C4}, {0xDF, 0x1E9E}, {0xFF41, 0xFF21}, {0x434, 0x414}, {0xAD, 0}, {0x2D, 0xAD}, {0x20AC, 0x20AC}, {0x10D0, 0x1C90}};
    printf("the same letter:");
    for (int i = 0; i < 18; i++) {
        WCHAR a[4] = {'x', pairs[i][0], 'y', 0}, b[4] = {'X', pairs[i][1], 'Y', 0};
        printf(" %d%d", pPathMatchSpecW(a, b), pPathMatchSpecW(b, a));
    }
    printf("\nthe same byte:");
    for (int c = 0x80; c < 0x100; c++) {
        for (int d = c + 1; d < 0x100; d++) {
            char a[2] = {(char)c, 0}, b[2] = {(char)d, 0};
            if (pPathMatchSpecA(a, b)) printf(" %x=%x", c, d);
        }
    }
    printf("\nthe same letter below U+3000, by hundreds:");
    int in = 0;
    for (int c = 0x80; c < 0x3000; c++) {
        WCHAR a[2] = {(WCHAR)c, 0}, b[2] = {(WCHAR)(ULONG_PTR)CharUpperW((LPWSTR)(ULONG_PTR)c), 0}, l[2] = {(WCHAR)(ULONG_PTR)CharLowerW((LPWSTR)(ULONG_PTR)c), 0};
        in += !pPathMatchSpecW(a, b) + 16 * !pPathMatchSpecW(a, l);
        if (c % 0x100 == 0xFF) printf(" %d", in), in = 0;
    }
    printf("\n");
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    shl = LoadLibraryW(L"shlwapi.dll");
    PART(printsA), PART(printsW);
    PART(endsA), PART(endsW);
    PART(letters);
    PART(todayA), PART(todayW);
    printf("end\n");
    return 0;
}
#else
#include "m11_shlwapi_ask.h"

#define PRINT(format, ...)                                                                                             \
    ({                                                                                                                 \
        for (int i_ = 0; i_ < 40; i_++) b[i_] = '~';                                                                   \
        printf("%s:", format), ASK(p(b, 40, T_(format), ##__VA_ARGS__));                                               \
        int n_ = 0;                                                                                                    \
        while (n_ < 40 && b[n_]) n_++;                                                                                 \
        SHOW(b, n_ < 38 ? n_ + 2 : 40), printf("\n");                                                                  \
    })

static void NAME(prints)(void) {
    int(__cdecl * p)(T *, int, const T *, ...) = (void *)GetProcAddress(shl, WIDE ? "wnsprintfW" : "wnsprintfA");
    static T b[60];
    const T *text = T_("text");
    const WCHAR *wide = L"wide";
    const char *narrow = "narrow";
    LONGLONG big = -5, large = 0x123456789ALL;
    PRINT("%+5d|%+05d|%-+5d|%+d|", 42, 42, 42, -42);
    PRINT("% 5d|% 05d|% -5d|% d|", 42, 42, 42, -42);
    PRINT("%+ d|% +d|%+u|% u|%+x|", 42, 42, 42, 42, 42);
    PRINT("%.3x|%8.3d|%08.3d|%-8.3d|%.3d|", 5, 5, 5, 5, -5);
    PRINT("%#x|%#o|%#o|%#X|%#d|", 0, 0, 8, 0, 5);
    PRINT("%#08x|%-#8x|%#8x|%#.4x|", 0xAB, 0xAB, 0xAB, 0xAB);
    PRINT("%I64d|%I64u|%I64x|", big, big, large);
    PRINT("%I64i|%I64o|%I64X|", big, big, large);
    PRINT("%lld|%llu|%Ld|", big, big, 5);
    PRINT("%zd|%zu|", (SIZE_T)5, (SIZE_T)6);
    PRINT("%td|%d|", (SIZE_T)5, 6);
    PRINT("%jd|%d|", 5, 6);
    PRINT("%hhd|%hhu|%hhx|", 0x1FF, 0x1FF, 0x1FF);
    PRINT("%hd|%hu|%hx|%ho|%hi|", -1, -1, -1, 8, 0x18000);
    PRINT("%Id|%Iu|%Io|", (SIZE_T)-5, (SIZE_T)6, (SIZE_T)8);
    PRINT("%I|%d|", 5, 6);
    PRINT("%I6d|%d|", 5, 6);
    PRINT("%I3x|%d|", 5, 6);
    PRINT("%wd|%wx|", -5, 0xAB);
    PRINT("%*d|%-*d|%*d|", 5, 42, 5, 42, -5, 42);
    PRINT("%.*d|%.*d|%*.*d|", 4, 42, -4, 42, 6, 4, 42);
    PRINT("%.d|%5.d|%.0x|%.0d|%#.0x|", 0, 0, 0, 7, 0);
    PRINT("%.s|%.0s|%5.1s|%-5.2s|", text, text, text, text);
    PRINT("%05s|%-05s|%.*s|%.*s|", text, text, 2, text, -1, text);
    PRINT("%5c|%-5c|%05c|%.0c|", 'x', 'y', 'z', 'w');
    PRINT("%hc|%lc|%wc|", 'x', 'y', 'z');
    PRINT("%5C|%hC|%lC|", 'x', 'y', 'z');
    PRINT("%ws|%ls|%lS|%wS|", wide, wide, wide, wide);
    PRINT("%hs|%hS|%5hs|%.2hs|", narrow, narrow, narrow, narrow);
    PRINT("%Ls|", text);
    PRINT("%lls|", wide);
    PRINT("%S|%.2S|%10S|", WIDE ? (void *)narrow : (void *)wide, WIDE ? (void *)narrow : (void *)wide, WIDE ? (void *)narrow : (void *)wide);
    PRINT("%5p|%-20p|", (void *)0xABCD, (void *)0xABCD);
    PRINT("%#p|%020p|", (void *)0xABCD, (void *)0xABCD);
    PRINT("%.3p|%hp|%d|", (void *)0xABCD, (void *)0xABCD, 7);
    PRINT("%P|%d|", 5, 6);
    PRINT("%f|%d|", 5, 6);
    PRINT("%5.2f|%d|", 5, 6);
    PRINT("%g|%G|%a|%A|%d|", 5, 6, 7, 8, 9);
    PRINT("%E|%F|%Z|%d|", 5, 6, 7, 8);
    PRINT("%k|%v|%y|%d|", 5, 6, 7, 8);
    PRINT("%U|%D|%O|%d|", 5, 6, 7, 8);
    PRINT("%5q|%-5q|%d|", 5, 6);
    PRINT("%'d|%d|", 5, 6);
    PRINT("% |%d|", 5, 6);
    PRINT("%-|%d|", 5, 6);
    PRINT("%5|%d|", 5, 6);
    PRINT("%.|%d|", 5, 6);
    PRINT("%l|%d|", 5, 6);
    PRINT("%h|%d|", 5, 6);
    PRINT("%-%|%05%|%d|", 5, 6);
    PRINT("%0-5d|%-05d|%00005d|", 42, 42, 42);
    PRINT("%5-d|%d|", 5, 6);
    PRINT("%5+d|%d|", 5, 6);
    PRINT("%1$d|%d|", 5, 6);
    PRINT("%lhd|%hld|", 0x12345, 0x12345);
    PRINT("%500d|", 5);
    PRINT("%.500d|", 5);
    PRINT("%.30d|", 5);
    PRINT("%c%c|", 0xE9, 0x20AC);
    PRINT("%C%C|", 0xE9, 0x20AC);
    PRINT("%s|%5s|%.3s|", NULL, NULL, NULL);
    PRINT("%S|%hs|%ls|", NULL, NULL, NULL);
    PRINT("a%5", 5);
    PRINT("a%l", 5);
    PRINT("a%.", 5);
    PRINT("%s", BAD);
    PRINT("ab%s", BAD);
    PRINT("%.0s|", BAD);
    PRINT("%lc|%S|", 0x4E00, WIDE ? (void *)"\x81\xE9" : (void *)L"\x4E00\xE9");
}

static void NAME(ends)(void) {
    FT(BOOL, PathMatchSpec, (const T *, const T *));
    static const T *const files[] = {T_(""), T_("a"), T_("ab"), T_("a."), T_("a.b"), T_("."), T_(".a"), T_("..")};
    static const T *const specs[] = {T_("?."), T_("?.a"), T_("?.*"), T_("?.??"), T_("??.?"), T_("a?."), T_("a?.b"), T_("a?.?"), T_("a??.?"), T_("??"), T_("???"), T_("?*"), T_("?**"), T_("*?"), T_("*."), T_("*.?"), T_("*.??"), T_("?;x"), T_("?.;x"), T_("??;x"), T_("*.*?"), T_("*.**"), T_("**.*"), T_(" *.*"), T_("*.*;"), T_("x;*.*"), T_("*;x"), T_("*x"), T_("***"), T_(". "), T_("a.?.?"), T_("?.?.?"), T_("?a?"), T_("? "), T_("?\\"), T_("?:")};
    for (int s = 0; s < 36; s++) {
        printf("end %d:", s);
        for (int f = 0; f < 8; f++) printf(" %d", pPathMatchSpec(files[f], specs[s]));
        printf("\n");
    }
}

/// Times before and after now, some of today.
static void NAME(today)(void) {
    FT(int, SHFormatDateTime, (const FILETIME *, DWORD *, T *, UINT));
    static const int seconds[] = {0, 5, 29, 31, 59, 61, 89, 91, 119, 121, 1799, 1801, 3541, 3569, 3571, 3599, 3601, 3661, 5399, 5401, 7199, 7201, 7259, 10799, 10801, 14399, 14401, 18001, 28801, -5, -59, -61, -119, -121, -3599, -3601, -7201, -14401};
    static const DWORD flags[] = {0x11, 0x13, 0x15, 0x18, 0x1A, 0x1C, 0x111, 0x211, 0x215, 0x411, 0x415};
    SYSTEMTIME st;
    GetLocalTime(&st);
    printf("it is %02d:%02d\n", st.wHour, st.wMinute);
    T b[120];
    for (int i = 0; i < 38; i++) {
        FILETIME now;
        GetSystemTimeAsFileTime(&now);
        ULARGE_INTEGER u = {.LowPart = now.dwLowDateTime, .HighPart = now.dwHighDateTime};
        u.QuadPart -= seconds[i] * 10000000LL - 1000000;
        FILETIME then = {.dwLowDateTime = u.LowPart, .dwHighDateTime = u.HighPart};
        for (int k = 0; k < 11; k++) {
            if (k > 5 && i % 7 != 3) continue;
            DWORD f = flags[k];
            for (int n = 0; n < 119; n++) b[n] = '~';
            b[119] = 0;
            printf("%d s ago, flags %lx:", seconds[i], f), ASK(pSHFormatDateTime(&then, &f, b, 100));
            int n = 0;
            while (b[n]) n++;
            SHOW(b, n), printf("\n");
        }
    }
}
#endif
