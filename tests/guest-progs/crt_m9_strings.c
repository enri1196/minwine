// level: crt
//
// M9 Task 46 (D435): the CRT functions Chocolate Doom and its SDL2 import
// that M8 left out: _strrev, _strlwr, _strupr (SDL2.dll), _ismbblead,
// __p__acmdln and _wrename (chocolate-doom.exe), in the "C" locale and the
// startup multibyte code page. Relations only; _ismbblead as nonzero or
// not (msvcrt returns the mask, UCRT 1).
#include <errno.h>
#include <io.h>
#include <mbctype.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>

extern char **__cdecl __p__acmdln(void);

static char *(*volatile p_strrev)(char *) = _strrev;
static char *(*volatile p_strlwr)(char *) = _strlwr;
static char *(*volatile p_strupr)(char *) = _strupr;

static void edit(const char *name, char *(*f)(char *), const char *in) {
    char buf[64];
    strcpy(buf, in);
    char *r = f(buf);
    printf("%s(\"%s\") = \"%s\" same-pointer=%s\n", name, in, buf, r == buf ? "yes" : "no");
}

static void rename_case(const wchar_t *from, const wchar_t *to, const char *what) {
    errno = 0;
    int r = _wrename(from, to);
    printf("_wrename %s = %d errno=%d\n", what, r, r ? errno : 0);
}

static int exists(const wchar_t *p) { return GetFileAttributesW(p) != INVALID_FILE_ATTRIBUTES; }

static void make(const wchar_t *p, const char *text) {
    FILE *f = _wfopen(p, L"wb");
    fputs(text, f);
    fclose(f);
}

int main(void) {
    edit("_strrev", p_strrev, "");
    edit("_strrev", p_strrev, "a");
    edit("_strrev", p_strrev, "ab");
    edit("_strrev", p_strrev, "abcde");
    edit("_strlwr", p_strlwr, "MiXeD 123 ABC_Z@[");
    edit("_strupr", p_strupr, "MiXeD 123 abc_z`{");
    char high[] = "\xc0\xe9Q";
    p_strlwr(high);
    printf("_strlwr high bytes = %02x %02x %02x\n", (unsigned char)high[0], (unsigned char)high[1],
           (unsigned char)high[2]);

    for (unsigned c = 0x7e; c <= 0x82; c++)
        printf("_ismbblead(0x%x) nonzero=%s\n", c, _ismbblead(c) ? "yes" : "no");
    printf("_ismbblead(0xe0) nonzero=%s\n", _ismbblead(0xe0) ? "yes" : "no");

    char **acmd = __p__acmdln();
    printf("__p__acmdln stable=%s\n", __p__acmdln() == acmd ? "yes" : "no");
    printf("_acmdln matches GetCommandLineA=%s\n", *acmd && strcmp(*acmd, GetCommandLineA()) == 0 ? "yes" : "no");

    DeleteFileW(L"m9ren_a.txt");
    DeleteFileW(L"m9ren_b.txt");
    DeleteFileW(L"m9ren_c.txt");
    make(L"m9ren_a.txt", "one");
    rename_case(L"m9ren_a.txt", L"m9ren_b.txt", "to-new");
    printf("after: a=%d b=%d\n", exists(L"m9ren_a.txt"), exists(L"m9ren_b.txt"));
    make(L"m9ren_c.txt", "two");
    rename_case(L"m9ren_b.txt", L"m9ren_c.txt", "onto-existing");
    printf("after: b=%d c=%d\n", exists(L"m9ren_b.txt"), exists(L"m9ren_c.txt"));
    rename_case(L"m9ren_missing.txt", L"m9ren_d.txt", "missing-source");
    rename_case(L"m9ren_b.txt", L"m9ren_nodir\\x.txt", "missing-directory");
    DeleteFileW(L"m9ren_b.txt");
    DeleteFileW(L"m9ren_c.txt");
    return 0;
}
