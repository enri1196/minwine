// level: crt
//
// M11 (D1328): msvcrt's directories, paths, names of files and temporary names
// against Wine's (tests/conformance/m11_b_p19a_names).
//
// Not here, but in m11_b_p19a_names_learn: _getdiskfree, bad arguments, a
// variable that is not defined, buffers
// that are too small, and the letters of the names tmpnam makes.
#define MORE \
    X(int, _wmkdir, (W)) X(int, _wrmdir, (W)) X(int, _wchdir, (W)) \
    X(wchar_t *, _wgetcwd, (wchar_t *, int)) \
    X(char *, _getdcwd, (int, char *, int)) X(wchar_t *, _wgetdcwd, (int, wchar_t *, int)) \
    X(int, _getdrive, (void)) X(int, _chdrive, (int)) \
    X(wchar_t *, _wfullpath, (wchar_t *, W, size_t)) \
    X(void, _splitpath, (S, char *, char *, char *, char *)) \
    X(errno_t, _splitpath_s, (S, char *, size_t, char *, size_t, char *, size_t, char *, size_t)) \
    X(void, _wsplitpath, (W, wchar_t *, wchar_t *, wchar_t *, wchar_t *)) \
    X(errno_t, _wsplitpath_s, (W, wchar_t *, size_t, wchar_t *, size_t, wchar_t *, size_t, wchar_t *, size_t)) \
    X(void, _makepath, (char *, S, S, S, S)) X(errno_t, _makepath_s, (char *, size_t, S, S, S, S)) \
    X(void, _wmakepath, (wchar_t *, W, W, W, W)) X(errno_t, _wmakepath_s, (wchar_t *, size_t, W, W, W, W)) \
    X(void, _searchenv, (S, S, char *)) X(errno_t, _searchenv_s, (S, S, char *, size_t)) \
    X(void, _wsearchenv, (W, W, wchar_t *)) X(errno_t, _wsearchenv_s, (W, W, wchar_t *, size_t)) \
    X(int, _putenv, (S)) \
    X(int, _waccess, (W, int)) X(int, _wchmod, (W, int)) X(int, _wunlink, (W)) X(int, _wremove, (W)) \
    X(int, _wrename, (W, W)) \
    X(char *, _mktemp, (char *)) X(wchar_t *, _wmktemp, (wchar_t *)) \
    X(wchar_t *, _wtempnam, (W, W)) X(void, free, (void *))
#include "m11_b_p19a.h"

#define SHOW(call) { int r = ERR(call); printf(#call ": %d %s\n", r, errname()); }

// `p` without the program's own directory in front of it.
static const char *inside(const wchar_t *p) {
    size_t n = wcslen(here);
    if (!p) return "NULL";
    if (_wcsnicmp(p, here, n)) return "(elsewhere)";
    return units(p + n, (int)wcslen(p + n));
}
static const char *narrow_inside(const char *p) {
    wchar_t w[MAX_PATH];
    MultiByteToWideChar(CP_ACP, 0, p, -1, w, MAX_PATH);
    return inside(w);
}

static wchar_t w[MAX_PATH];
static char b[MAX_PATH];

static void directories(void) {
    SHOW(p__wmkdir(L"sub"))
    SHOW(p__wmkdir(L"sub"))
    SHOW(p__wmkdir(L"none\\sub"))
    SHOW(p__wchdir(L"sub"))
    wchar_t *p = p__wgetcwd(w, MAX_PATH);
    printf("_wgetcwd: %d %s", p == w, inside(w));
    p = p__wgetcwd(NULL, 0);
    printf(", its own %s\n", inside(p));
    p_free(p);
    p = p__wgetdcwd(0, w, MAX_PATH);
    char *q = p__getdcwd(0, b, MAX_PATH);
    printf("_wgetdcwd: %d %s, _getdcwd %d %s", p == w, inside(w), q == b, narrow_inside(b));
    q = p__getdcwd(p__getdrive(), NULL, 0);
    printf(", its own %s\n", narrow_inside(q));
    p_free(q);
    int d = p__getdrive();
    printf("_getdrive: %d, _chdrive %d", d == towupper(here[0]) - L'A' + 1, p__chdrive(d));
    printf(" %d", p__getdrive() == d);
    printf(", %d\n", p__chdrive(27));
    p = p__wfullpath(w, L"..\\x\\.\\y\\..\\z.txt", MAX_PATH);
    printf("_wfullpath: %d %s", p == w, inside(w));
    p = p__wfullpath(NULL, L"q", 0);
    printf(", its own %s", inside(p));
    p_free(p);
    p = p__wfullpath(NULL, L"", 0);
    printf(", of \"\" %s\n", inside(p));
    p_free(p);
    SHOW(p__wchdir(L".."))
    SHOW(p__wchdir(L"none"))
    SHOW(p__wrmdir(L"sub"))
    SHOW(p__wrmdir(L"sub"))
}

static void split(const char *path) {
    char part[4][40];
    wchar_t wide[4][40], source[80];
    FILL(part), FILL(wide);
    MultiByteToWideChar(CP_ACP, 0, path, -1, source, 80);
    p__splitpath(path, part[0], part[1], part[2], part[3]);
    p__wsplitpath(source, wide[0], wide[1], wide[2], wide[3]);
    printf("%s: [%s] [%s] [%s] [%s]", path, part[0], part[1], part[2], part[3]);
    for (int i = 0; i < 4; i++) {
        char same[40];
        WideCharToMultiByte(CP_ACP, 0, wide[i], -1, same, 40, NULL, NULL);
        if (strcmp(same, part[i])) printf(" wide DIFFERS %s", same);
    }
    FILL(part), FILL(wide);
    int r = p__splitpath_s(path, part[0], 3, part[1], 40, part[2], 40, part[3], 40);
    int s = p__wsplitpath_s(source, wide[0], 3, wide[1], 40, wide[2], 40, wide[3], 40);
    printf(" %d %d", r, s);
    p__splitpath(path, NULL, NULL, part[2], NULL);
    r = p__splitpath_s(path, NULL, 0, NULL, 0, NULL, 0, part[3], 40);
    printf(" some %s %d %s\n", part[2], r, part[3]);
}

static void make(const char *drive, const char *dir, const char *name, const char *ext) {
    wchar_t v[4][40];
    const char *part[4] = {drive, dir, name, ext};
    const wchar_t *u[4];
    for (int i = 0; i < 4; i++) {
        if (part[i]) MultiByteToWideChar(CP_ACP, 0, part[i], -1, v[i], 40);
        u[i] = part[i] ? v[i] : NULL;
    }
    p__makepath(b, drive, dir, name, ext);
    printf("%s", b);
    int r = p__makepath_s(b, MAX_PATH, drive, dir, name, ext);
    printf(" %d %s", r, b);
    p__wmakepath(w, u[0], u[1], u[2], u[3]);
    printf(" %s", units(w, (int)wcslen(w)));
    r = p__wmakepath_s(w, MAX_PATH, u[0], u[1], u[2], u[3]);
    printf(" %d %s\n", r, units(w, (int)wcslen(w)));
}

static void paths(void) {
    split("C:\\some\\dir.x\\name.tar.gz");
    split("name");
    split("\\only\\dir\\");
    split("d:relative/slash.c");
    split(".hidden");
    split("");
    split("\\\\server\\share\\f.x");
    make("C:", "\\dir\\", "name", ".ext");
    make("C", "dir", "name", "ext");
    make(NULL, "a/b", "n", NULL);
    make("", "", "", "");
    make("d", NULL, NULL, "x");
}

static void searching(void) {
    CreateDirectoryA("one", NULL), CreateDirectoryA("two", NULL);
    TEXT_FILE("two\\found.txt", ""), TEXT_FILE("here.txt", "");
    char set[3 * MAX_PATH], dir[MAX_PATH];
    WideCharToMultiByte(CP_ACP, 0, here, -1, dir, MAX_PATH, NULL, NULL);
    sprintf(set, "P19A=%s\\one;%s\\two", dir, dir);
    p__putenv(set);
    FILL(b), FILL(w);
    p__searchenv("found.txt", "P19A", b);
    p__wsearchenv(L"found.txt", L"P19A", w);
    printf("_searchenv: %s, wide %s\n", narrow_inside(b), inside(w));
    p__searchenv("here.txt", "P19A", b);
    p__wsearchenv(L"here.txt", L"P19A", w);
    printf("the current directory: %s, wide %s\n", narrow_inside(b), inside(w));
    int r = p__searchenv_s("found.txt", "P19A", b, MAX_PATH), s = p__wsearchenv_s(L"found.txt", L"P19A", w, MAX_PATH);
    printf("_searchenv_s: %d %s, wide %d %s\n", r, narrow_inside(b), s, inside(w));
    r = ERR(p__searchenv_s("none.txt", "P19A", b, MAX_PATH));
    printf("nothing: %d %s '%s'", r, errname(), b);
    r = ERR(p__wsearchenv_s(L"none.txt", L"P19A", w, MAX_PATH));
    printf(", wide %d %s %d\n", r, errname(), w[0]);
    p__putenv("P19A=");
    DeleteFileA("two\\found.txt"), DeleteFileA("here.txt");
    RemoveDirectoryA("one"), RemoveDirectoryA("two");
}

static void files(void) {
    TEXT_FILE("a", "x");
    SHOW(p__waccess(L"a", 0))
    SHOW(p__waccess(L"a", 6))
    SHOW(p__wchmod(L"a", _S_IREAD))
    SHOW(p__waccess(L"a", 2))
    SHOW(p__waccess(L"a", 4))
    SHOW(p__wchmod(L"a", _S_IREAD | _S_IWRITE))
    SHOW(p__waccess(L"none", 0))
    SHOW(p__wchmod(L"none", _S_IREAD))
    SHOW(p__wrename(L"a", L"b"))
    SHOW(p__wrename(L"a", L"c"))
    TEXT_FILE("a", "y");
    SHOW(p__wrename(L"a", L"b"))
    SHOW(p__wunlink(L"a"))
    SHOW(p__wunlink(L"a"))
    SHOW(p__wremove(L"b"))
    SHOW(p__wremove(L"b"))
    CreateDirectoryA("d", NULL);
    SHOW(p__wunlink(L"d"))
    SHOW(p__wrename(L"d", L"e"))
    SHOW(p__wrmdir(L"e"))
}

static void temporary(void) {
    char t[] = "tXXXXXX", u[] = "tXXXXXX";
    wchar_t v[] = L"vXXXXXX";
    char *p = p__mktemp(t);
    printf("_mktemp: %d %d %c%c", p == t, (int)strlen(t), t[0], t[1]);
    int digits = 0;
    for (int i = 2; i < 7; i++) digits += t[i] >= '0' && t[i] <= '9';
    TEXT_FILE("dummy", "");
    spill(t, "", 0);
    p = p__mktemp(u);
    printf(" and %d digits, the next %c%c\n", digits, u[0], u[1]);
    wchar_t *q = p__wmktemp(v);
    printf("_wmktemp: %d %s\n", q == v, units(v, 2));
    DeleteFileA(t), DeleteFileA("dummy");
    p__putenv("TMP=");
    q = p__wtempnam(here, L"pre");
    wchar_t *r = p__wtempnam(here, L"pre");
    printf("_wtempnam: %d", wcsncmp(q + wcslen(here), L"\\pre", 4) == 0 && !wcsncmp(q, here, wcslen(here)));
    printf(" new %d, not made %d\n", wcscmp(q, r) != 0, GetFileAttributesW(q) == INVALID_FILE_ATTRIBUTES);
    p_free(q), p_free(r);
}

int main(void) {
    if (!begin(L"names")) return end(1);
    directories();
    paths();
    searching();
    files();
    temporary();
    return end(0);
}
