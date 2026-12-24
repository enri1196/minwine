// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11: kernel32's 16-bit file functions (_lopen, _lcreat, _lread, _lwrite,
// _hread, _hwrite, _llseek, _lclose) and the profile structures
// (GetPrivateProfileStruct, WritePrivateProfileStruct). It removes what it
// writes.

#include "k32.h"

static int is(const char *p, const char *want, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        if (p[i] != want[i])
            return 0;
    return 1;
}

static void number(const char *label, long long v) {
    out(label);
    out(" ");
    dec(v);
    out("\n");
}

static void files(void) {
    char b[16];
    SetLastError(0);
    result("_lopen of no file", _lopen("kl_file.txt", OF_READ) != HFILE_ERROR);
    HFILE h = _lcreat("kl_file.txt", 0);
    check("_lcreat", h != HFILE_ERROR);
    number("_lwrite", _lwrite(h, "0123456789", 10));
    number("_llseek to 4", _llseek(h, 4, 0));
    number("_lread 3", _lread(h, b, 3));
    check("the bytes at 4", is(b, "456", 3));
    number("_llseek by -2", _llseek(h, -2, 1));
    number("_hwrite", _hwrite(h, "AB", 2));
    number("_llseek to the end", _llseek(h, 0, 2));
    number("_lread at the end", _lread(h, b, 3));
    SetLastError(0);
    number("_llseek before the start", _llseek(h, -1, 0));
    number("  error", GetLastError());
    number("_llseek to 8", _llseek(h, 8, 0));
    number("_lwrite of nothing", _lwrite(h, b, 0));
    number("  the file's size", _llseek(h, 0, 2));
    number("_lclose", _lclose(h));
    SetLastError(0);
    number("_lclose again", _lclose(h));
    number("  error", GetLastError());
    SetLastError(0);
    number("_lread of a closed file", (int)_lread(h, b, 1));
    number("  error", GetLastError());

    h = _lopen("kl_file.txt", OF_READ | OF_SHARE_DENY_WRITE);
    check("_lopen", h != HFILE_ERROR);
    number("_hread", _hread(h, b, 16));
    check("the bytes", is(b, "01234AB7", 8));
    SetLastError(0);
    number("_lwrite of a read-only open", (int)_lwrite(h, "x", 1));
    number("  error", GetLastError());
    SetLastError(0);
    result("_lopen for writing while denied", _lopen("kl_file.txt", OF_WRITE) != HFILE_ERROR);
    HFILE r = _lopen("kl_file.txt", OF_READ);
    check("_lopen for reading", r != HFILE_ERROR);
    _lclose(r);
    _lclose(h);
    h = _lcreat("kl_file.txt", 0);
    number("_lcreat empties the file", _llseek(h, 0, 2));
    _lclose(h);
    check("deleted", DeleteFileA("kl_file.txt"));
    h = _lcreat("kl_ro.txt", 1);
    _lclose(h);
    check("_lcreat read-only", GetFileAttributesA("kl_ro.txt") & FILE_ATTRIBUTE_READONLY);
    SetFileAttributesA("kl_ro.txt", FILE_ATTRIBUTE_NORMAL);
    check("deleted", DeleteFileA("kl_ro.txt"));
}

static void structs(void) {
    char ini[MAX_PATH], text[64];
    WCHAR ini_w[MAX_PATH];
    DWORD n = GetFullPathNameA("kl_prof.ini", MAX_PATH, ini, 0);
    check("path", n && GetFullPathNameW(L"kl_prof.ini", MAX_PATH, ini_w, 0));
    const unsigned char data[5] = {1, 0xAB, 0xFF, 0, 0x42};
    unsigned char back[5] = {9, 9, 9, 9, 9};
    check("WritePrivateProfileStructW", WritePrivateProfileStructW(L"s", L"k", (void *)data, 5, ini_w));
    GetPrivateProfileStringA("s", "k", "", text, sizeof text, ini);
    str("  its text", text);
    check("GetPrivateProfileStructA", GetPrivateProfileStructA("S", "K", back, 5, ini));
    check("  its bytes", is((char *)back, (const char *)data, 5));
    check("WritePrivateProfileStructA", WritePrivateProfileStructA("s", "a", (void *)data, 2, ini));
    back[0] = back[1] = 9;
    check("GetPrivateProfileStructW", GetPrivateProfileStructW(L"s", L"a", back, 2, ini_w));
    check("  its bytes", is((char *)back, (const char *)data, 2));
    check("another size", GetPrivateProfileStructA("s", "k", back, 4, ini));
    check("no such key", GetPrivateProfileStructA("s", "none", back, 5, ini));
    WritePrivateProfileStringA("s", "bad", "01ABFF0042EE", ini);
    check("a wrong checksum", GetPrivateProfileStructA("s", "bad", back, 5, ini));
    check("a NULL struct", WritePrivateProfileStructA("s", "k", 0, 0, ini));
    number("  deletes the key", GetPrivateProfileStringA("s", "k", "", text, sizeof text, ini));
    check("a NULL key", WritePrivateProfileStructA("s", 0, 0, 0, ini));
    number("  deletes the section", GetPrivateProfileStringA("s", "a", "", text, sizeof text, ini));
    check("deleted", DeleteFileA(ini));
}

void entry(void) {
    files();
    structs();
    ExitProcess(0);
}
