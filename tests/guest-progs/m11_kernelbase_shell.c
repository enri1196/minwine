// level: crt
// link: shlwapi
// cflags: -fms-extensions
//
// M11, D1450: kernelbase's functions for paths, addresses and patterns. Both widths (the
// 32-bit program, m11_wow64_kernelbase_shell.c, includes this file).
//
// Asked of Windows too:
//   check S-match   PathMatchSpecEx of every short pattern, under each of its flags
#include "edges.h"
#include <shlwapi.h>

// A bit for each name, the first name the lowest: which of them match.
static const WCHAR *const names[] = {L"", L"a", L"ab", L"a.", L"a.b", L".", L".a", L"..", L" a", L"a ", L";", L"a;b", L"aa.a", L"a.a.a", L"A", L"\xE9"};
static void s_match(void) {
    static const WCHAR signs[] = L"a.*? ;";
    static const DWORD flags[] = {PMSF_NORMAL, PMSF_MULTIPLE, PMSF_DONT_STRIP_SPACES, PMSF_MULTIPLE | PMSF_DONT_STRIP_SPACES};
    setvbuf(stdout, NULL, _IOFBF, 1 << 16);
    for (int f = 0; f < 4; f++) {
        for (int length = 0, all = 1; length < 5; length++, all *= 6) {
            printf("flags %lX, length %d:", flags[f], length);
            for (int i = 0; i < all; i++) {
                WCHAR spec[8] = {0};
                char narrow[8] = {0};
                for (int k = 0, rest = i; k < length; k++, rest /= 6) spec[k] = signs[rest % 6], narrow[k] = (char)spec[k];
                unsigned wide = 0, bytes = 0;
                for (int n = 0; n < 16; n++) {
                    const char name[8] = {(char)names[n][0], names[n][0] ? (char)names[n][1] : 0, names[n][0] && names[n][1] ? (char)names[n][2] : 0,
                                          lstrlenW(names[n]) > 3 ? (char)names[n][3] : 0, lstrlenW(names[n]) > 4 ? (char)names[n][4] : 0};
                    wide |= (unsigned)(PathMatchSpecExW(names[n], spec, flags[f]) == S_OK) << n;
                    bytes |= (unsigned)(PathMatchSpecExA(name, narrow, flags[f]) == S_OK) << n;
                }
                printf(" %x", wide);
                if (bytes != wide) printf("/%x", bytes);
            }
            printf("\n");
        }
    }
    static const WCHAR *const odd[][2] = {{L"\xE9", L"\xC9"}, {L"\x436", L"\x416"}, {L"\x3C3", L"\x3C2"}, {L"\xDF", L"ss"}, {L"i", L"\x130"}, {L"\xFF21", L"\xFF41"}, {L"a", L"\xFF41"}, {L"abc", L"A*C"}};
    for (int i = 0; i < 8; i++)
        for (int f = 0; f < 6; f++) {
            static const DWORD more[] = {0, 1, 0x10000, 2, 0x10002, 0x80000000};
            SetLastError(777);
            printf("odd %d, flags %lX: %lX", i, more[f], PathMatchSpecExW(odd[i][0], odd[i][1], more[f]));
            printf(", %lu\n", GetLastError());
        }
    DWORD code[3] = {0};
    volatile HRESULT said[3] = {7, 7, 7};
    FAULT_CODE(code[0], said[0] = PathMatchSpecExW(NULL, L"*", 0));
    FAULT_CODE(code[1], said[1] = PathMatchSpecExW(L"a", NULL, 0));
    FAULT_CODE(code[2], said[2] = PathMatchSpecExA(NULL, NULL, 1));
    for (int i = 0; i < 3; i++) printf("NULL %d: %lX, exception %lX\n", i, said[i], code[i]);
}

static const struct part parts[] = {{"S-match", s_match, ASKED}};
EDGES("m11_kernelbase_shell", parts)
