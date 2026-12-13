// level: kernel32-only
// link: user32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11, The Last of Us Part I (D862): the KERNEL32 functions Microsoft's
// mfc140u.dll imports statically that minwine lacked
// (docs/m11-evidence/vc-redist/mfc140u-missing-imports.tsv), with the
// rest of their families.
//
// - win.ini (D862): GetProfile* and WriteProfile* are the private-profile
//   functions on win.ini (Learn). A missing key is the default; a written
//   key reads back through the Int, String and Section forms (W and A);
//   writing a NULL key deletes the section. The section name is the
//   program's own, which Learn's IniFileMapping does not redirect.
// - Atoms (D862), each against Learn: adding a string twice gives one atom
//   counted twice, whatever the case, and the first case is the name;
//   "#1234" and MAKEINTATOM(n) for n in 1 to 0xBFFF are integer atoms,
//   named "#n"; "#0", "#49152" and MAKEINTATOM(0xC000) fail; deleting an
//   integer atom does nothing and returns 0; a string of 256 characters
//   fails; the local table (AddAtom) and the global one (GlobalAddAtom)
//   are separate. Inferred (Learn names no code): a name that is no atom is
//   ERROR_FILE_NOT_FOUND, and deleting a deleted atom returns the atom.
// - Window properties' names are global atoms (focus probe run r3,
//   prop-get-by-atom, prop-set-atom, prop-get-atom-by-name; D378).
// - GetThreadLocale is the user's default LCID on the main thread and on a
//   new one (run r3 thread-locale 0x409, GetUserDefaultLCID 0x409);
//   SetThreadLocale(LOCALE_USER_DEFAULT) is TRUE and leaves that LCID
//   (inferred: Learn does not say what is stored for the default).
//
// Self-checking (D49, oracle = no): the inferred codes and the per-process
// global table (Windows keeps one per window station) are minwine's
// answers, and no native run has been made. Prints a named line per check,
// "FAIL <name> got <value> want <value>" for each difference, then
// "m11 mfc kernel32: pass|fail", and exits with the failure count. Prints
// no atom value of a string atom, no address and no host path.

#include "k32.h"

/// MAKEINTATOM for the W functions (the SDK macro is TCHAR's).
#define INTATOMW(n) ((LPCWSTR)(ULONG_PTR)(WORD)(n))

static int failures;

static void expect(const char *name, long long got, long long want) {
    out(name);
    out(" ");
    dec(got);
    out("\n");
    if (got != want) {
        failures++;
        out("FAIL ");
        out(name);
        out(" got ");
        dec(got);
        out(" want ");
        dec(want);
        out("\n");
    }
}

static int same_w(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

static int same_a(const char *a, const char *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

// ------------------------------------------------------------ win.ini

#define SECTION L"M11MfcProbe"

static void profile(void) {
    WCHAR w[64];
    char a[64];
    expect("profile-int-missing", GetProfileIntW(SECTION, L"Missing", 42), 42);
    expect("profile-int-missing-a", (int)GetProfileIntA("M11MfcProbe", "Missing", -7), -7);
    expect("profile-string-missing", GetProfileStringW(SECTION, L"Missing", L"dflt", w, 64), 4);
    expect("profile-string-missing-text", same_w(w, L"dflt"), 1);
    expect("profile-section-missing", GetProfileSectionW(SECTION, w, 64), 0);

    expect("profile-write", WriteProfileStringW(SECTION, L"Key", L"17"), 1);
    expect("profile-int-written", GetProfileIntW(SECTION, L"key", 42), 17);
    expect("profile-string-written", GetProfileStringW(SECTION, L"Key", L"dflt", w, 64), 2);
    expect("profile-string-written-text", same_w(w, L"17"), 1);
    expect("profile-write-a", WriteProfileStringA("M11MfcProbe", "Other", "0x20"), 1);
    expect("profile-int-written-a", GetProfileIntA("M11MfcProbe", "Other", 0), 32);
    expect("profile-string-written-a", GetProfileStringA("M11MfcProbe", "Other", "", a, 64), 4);
    expect("profile-string-written-a-text", same_a(a, "0x20"), 1);
    // The section's lines, double-NUL terminated: "Key=17\0Other=0x20\0\0".
    expect("profile-section", GetProfileSectionW(SECTION, w, 64), 18);
    expect("profile-section-text", same_w(w, L"Key=17") && same_w(w + 7, L"Other=0x20") && w[18] == 0, 1);
    expect("profile-write-section", WriteProfileSectionW(SECTION, L"Only=5\0"), 1);
    expect("profile-section-replaced", GetProfileIntW(SECTION, L"Key", 42), 42);
    expect("profile-section-replaced-only", GetProfileIntW(SECTION, L"Only", 0), 5);
    expect("profile-section-a", GetProfileSectionA("M11MfcProbe", a, 64), 7);
    expect("profile-write-section-a", WriteProfileSectionA("M11MfcProbe", "Only=6\0"), 1);
    expect("profile-section-a-only", GetProfileIntA("M11MfcProbe", "Only", 0), 6);
    expect("profile-delete-section", WriteProfileStringW(SECTION, NULL, NULL), 1);
    expect("profile-deleted", GetProfileIntW(SECTION, L"Only", 42), 42);
}

// ------------------------------------------------------------ atoms

static void global_atoms(void) {
    WCHAR w[64];
    char a[64];
    ATOM g = GlobalAddAtomW(L"M11MfcGlobal");
    expect("global-add-string-atom", g >= 0xC000, 1);
    expect("global-add-again-other-case", GlobalAddAtomW(L"m11mfcglobal") == g, 1);
    expect("global-find", GlobalFindAtomW(L"M11MFCGLOBAL") == g, 1);
    expect("global-find-a", GlobalFindAtomA("m11MfcGlobal") == g, 1);
    expect("global-add-a", GlobalAddAtomA("M11MFCGLOBAL") == g, 1);
    expect("global-name", GlobalGetAtomNameW(g, w, 64), 12);
    expect("global-name-first-case", same_w(w, L"M11MfcGlobal"), 1);
    expect("global-name-a", GlobalGetAtomNameA(g, a, 64), 12);
    expect("global-name-a-text", same_a(a, "M11MfcGlobal"), 1);
    expect("global-not-local", FindAtomW(L"M11MfcGlobal"), 0);
    // Three references: two deletes keep it, the third removes it.
    expect("global-delete-1", GlobalDeleteAtom(g), 0);
    expect("global-delete-2", GlobalDeleteAtom(g), 0);
    expect("global-still-found", GlobalFindAtomW(L"M11MfcGlobal") == g, 1);
    expect("global-delete-3", GlobalDeleteAtom(g), 0);
    SetLastError(0);
    expect("global-gone", GlobalFindAtomW(L"M11MfcGlobal"), 0);
    expect("global-gone-error", GetLastError(), ERROR_FILE_NOT_FOUND);
    expect("global-delete-stale", GlobalDeleteAtom(g) == g, 1);

    expect("int-hash", GlobalAddAtomW(L"#1234"), 1234);
    expect("int-hash-a", GlobalAddAtomA("#77"), 77);
    expect("int-makeintatom", GlobalAddAtomW(INTATOMW(0x20)), 0x20);
    expect("int-find-hash", GlobalFindAtomW(L"#1234"), 1234);
    expect("int-name", GlobalGetAtomNameW(1234, w, 64), 5);
    expect("int-name-text", same_w(w, L"#1234"), 1);
    expect("int-name-a", GlobalGetAtomNameA(0xBFFF, a, 64), 6);
    expect("int-name-a-text", same_a(a, "#49151"), 1);
    expect("int-delete", GlobalDeleteAtom(1234), 0);
    expect("int-hash-zero", GlobalAddAtomW(L"#0"), 0);
    expect("int-hash-too-big", GlobalAddAtomW(L"#49152"), 0);
    expect("int-makeintatom-too-big", GlobalAddAtomW(INTATOMW(0xC000)), 0);

    WCHAR longname[257];
    for (int i = 0; i < 256; i++)
        longname[i] = 'x';
    longname[256] = 0;
    expect("global-add-256-chars", GlobalAddAtomW(longname), 0);
}

static void local_atoms(void) {
    WCHAR w[64];
    char a[64];
    ATOM l = AddAtomW(L"M11MfcLocal");
    expect("local-add-string-atom", l >= 0xC000, 1);
    expect("local-not-global", GlobalFindAtomW(L"M11MfcLocal"), 0);
    expect("local-find", FindAtomW(L"m11mfclocal") == l, 1);
    expect("local-find-a", FindAtomA("M11MFCLOCAL") == l, 1);
    expect("local-add-a", AddAtomA("m11MfcLocal") == l, 1);
    expect("local-name", GetAtomNameW(l, w, 64), 11);
    expect("local-name-text", same_w(w, L"M11MfcLocal"), 1);
    expect("local-name-a", GetAtomNameA(l, a, 64), 11);
    expect("local-name-a-text", same_a(a, "M11MfcLocal"), 1);
    expect("local-int-hash", AddAtomA("#4660"), 4660);
    expect("local-int-name", GetAtomNameW(4660, w, 64), 5);
    expect("local-int-name-text", same_w(w, L"#4660"), 1);
    expect("local-delete-1", DeleteAtom(l), 0);
    expect("local-delete-2", DeleteAtom(l), 0);
    expect("local-gone", FindAtomW(L"M11MfcLocal"), 0);
    expect("local-name-gone", GetAtomNameW(l, w, 64), 0);
    expect("local-delete-stale", DeleteAtom(l) == l, 1);
}

// ------------------------------------------------------------ properties

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    return DefWindowProcW(h, m, wp, lp);
}

static void properties(void) {
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"m11_mfc_kernel32";
    expect("prop-class", RegisterClassW(&wc) != 0, 1);
    HWND h = CreateWindowExW(0, L"m11_mfc_kernel32", L"", 0, 0, 0, 10, 10, HWND_MESSAGE, NULL, wc.hInstance, NULL);
    expect("prop-window", h != NULL, 1);
    // A property's name is a global atom (r3 prop-get-by-atom).
    expect("prop-set-name", SetPropW(h, L"M11MfcProp", (HANDLE)12345), 1);
    ATOM p = GlobalFindAtomW(L"M11MfcProp");
    expect("prop-name-is-global-atom", p >= 0xC000, 1);
    expect("prop-get-by-atom", (LONG_PTR)GetPropW(h, INTATOMW(p)), 12345);
    // An atom GlobalAddAtom made names a property (r3 prop-set-atom,
    // prop-get-atom-by-name).
    ATOM q = GlobalAddAtomW(L"M11MfcAtomProp");
    expect("prop-set-atom", SetPropW(h, INTATOMW(q), (HANDLE)9), 1);
    expect("prop-get-atom-by-name", (LONG_PTR)GetPropW(h, L"M11MfcAtomProp"), 9);
    expect("prop-remove-atom", (LONG_PTR)RemovePropW(h, INTATOMW(q)), 9);
    expect("prop-delete-atom", GlobalDeleteAtom(q), 0);
    expect("prop-remove-name", (LONG_PTR)RemovePropW(h, L"M11MfcProp"), 12345);
    DestroyWindow(h);
}

// ------------------------------------------------------------ thread locale

static LCID other_thread_locale;

static DWORD WINAPI locale_thread(void *arg) {
    (void)arg;
    other_thread_locale = GetThreadLocale();
    return 0;
}

static void thread_locale(void) {
    LCID user = GetUserDefaultLCID();
    expect("thread-locale-user-default", GetThreadLocale() == user, 1);
    HANDLE t = CreateThread(NULL, 0, locale_thread, NULL, 0, NULL);
    expect("thread-locale-thread", t != NULL, 1);
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    expect("thread-locale-new-thread", other_thread_locale == user, 1);
    expect("thread-locale-set-user-default", SetThreadLocale(LOCALE_USER_DEFAULT), 1);
    expect("thread-locale-after-set-default", GetThreadLocale() == user, 1);
    expect("thread-locale-set-user", SetThreadLocale(user), 1);
    expect("thread-locale-after-set", GetThreadLocale() == user, 1);
}

void entry(void) {
    profile();
    global_atoms();
    local_atoms();
    properties();
    thread_locale();
    out(failures ? "m11 mfc kernel32: fail\n" : "m11 mfc kernel32: pass\n");
    ExitProcess(failures > 255 ? 255 : failures);
}
