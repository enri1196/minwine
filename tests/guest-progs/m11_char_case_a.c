// level: crt
// link: user32
//
// D1187: CharUpperA, CharLowerA, CharUpperBuffA and CharLowerBuffA. ASCII, a
// single character in the pointer, and the results are Microsoft's
// documentation's; the letters above 0x7F are code page 1252's, checked only
// where the process code page is 1252, and one letter without a one-byte
// partner stays (inferred: no Windows run asked).
#include <stdio.h>
#include <string.h>
#include <windows.h>

static int bad;

static void check(const char *name, int ok)
{
    printf("%s: %s\n", name, ok ? "yes" : "NO");
    bad |= !ok;
}

static DWORD_PTR one(char *(WINAPI *f)(char *), unsigned char c)
{
    return (DWORD_PTR)f((char *)(DWORD_PTR)c);
}

int main(void)
{
    char s[] = "Setup.EXE /Silent 09[]{}@`";
    check("lower returns its argument", CharLowerA(s) == s);
    check("lower string", !strcmp(s, "setup.exe /silent 09[]{}@`"));
    check("upper returns its argument", CharUpperA(s) == s);
    check("upper string", !strcmp(s, "SETUP.EXE /SILENT 09[]{}@`"));
    char e[] = "";
    check("empty string", CharLowerA(e) == e && !e[0]);
    check("one character", one(CharLowerA, 'Q') == 'q' && one(CharUpperA, 'q') == 'Q' && one(CharUpperA, '7') == '7');

    char b[] = "ABC\0DEF";
    check("buffer length returned", CharLowerBuffA(b, 6) == 6);
    check("buffer through a NUL, no further", !memcmp(b, "abc\0deF", 8));
    check("upper buffer", CharUpperBuffA(b, 2) == 2 && !memcmp(b, "ABc\0deF", 8));
    check("empty buffer", CharUpperBuffA(b, 0) == 0 && !memcmp(b, "ABc\0deF", 8));

    int w = 1;
    if (GetACP() == 1252) {
        char l[] = "\xC9T\xC9 \xD8";
        CharLowerA(l);
        w = !strcmp(l, "\xE9t\xE9 \xF8");
        w &= one(CharUpperA, 0xFF) == 0x9F && one(CharLowerA, 0x8A) == 0x9A;
        w &= one(CharUpperA, 0xDF) == 0xDF;
    } else {
        char l[] = "\xC3\x89T";
        CharLowerA(l);
        w = !strcmp(l, "\xC3\xA9t");
    }
    check("letters above 0x7F", w);
    return bad;
}
