// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 22 (D325 to D327): known folders and the path helpers,
// self-checking. It runs the native probe (m9_shell_probe.exe, beside it)
// in its fixture mode twice in the same prefix, the first run in a fresh
// one (what a new profile has), the second where the first left its
// folders and registry values (an existing profile), and compares every
// line each run prints with the line of the same name native run r2
// printed on Windows Server 2025 (build 10.0.26100.33674; run
// 43854294468, built from 87bea31), embedded unedited from
// docs/m9-evidence/task22-shell-probe-r2-windows/m9_shell_probe-stdout.txt.
// So every expected value is one a native run printed. Lines follow a
// stated rule instead of an exact match where Task 22 differs on purpose:
// - SKIP: the registry and layout dumps (the fixture mode does not print
//   them); functions D325 leaves missing (the ID-list and shell-item
//   functions, PathAlloc*, the imported-only names) and the export layout
//   (D325: shlwapi forwards to kernelbase); Windows' per-process cache of
//   known-folder answers (D326 keeps none); library files and desktop.ini
//   (D326 makes neither); NULL-pointer faults (minwine answers
//   E_INVALIDARG); OpenProcessToken (no token objects yet); void results;
//   GetFileAttributes answers for device, UNC and malformed names
//   (kernelbase's, outside Task 22);
// - EXPORT: the function resolves exactly when it does natively;
// - DIR: an attribute value compared only for FILE_ATTRIBUTE_DIRECTORY
//   (D326 sets no read-only attribute);
// - PROFILE: C:\Users\<name> (not Public or Default) read as the profile
//   (the ANSI forms print the profile path as it is).
// The conformance harness gives the guest USERPROFILE=C:\work; the fixture
// first sets USERPROFILE, APPDATA and LOCALAPPDATA from the profile, as a
// logon would, so the probe expands User Shell Folders as on Windows.
// Output: "FAIL <run> <line> | want <r2 line>" for a difference, "<run>
// <family>: ok|fail" per family, "m9 known folders: pass|fail"; the exit
// code is the failures (at most 255).

#include "k32.h"

#define SKIP 1
#define EXPORT 2
#define DIR 3
#define PROFILE 4

static const struct {
    const char *prefix;
    int rule;
} RULES[] = {
    // The dumps the fixture mode leaves out.
    {"fd-", SKIP},
    {"hkcu-usf-", SKIP},
    {"hkcu-sf-", SKIP},
    {"hklm-usf-", SKIP},
    {"hklm-sf-", SKIP},
    {"hku-default-usf-", SKIP},
    {"profilelist-", SKIP},
    {"layout-", SKIP},
    {"begin-registry", SKIP},
    {"begin-layout", SKIP},
    // Functions D325 leaves missing, then the export layout.
    {"shell32-SHGetKnownFolderIDList ", SKIP},
    {"shell32-SHGetKnownFolderItem ", SKIP},
    {"shell32-SHGetFolderLocation ", SKIP},
    {"shell32-SHGetSpecialFolderLocation ", SKIP},
    {"shell32-SHGetPathFromIDList", SKIP},
    {"shell32-ILFree ", SKIP},
    {"shell32-ILGetSize ", SKIP},
    {"shell32-SHGetMalloc ", SKIP},
    {"shell32-SHGetFolderPathAndSubDirW ", SKIP},
    {"shell32-SHCreateDirectoryExW ", SKIP},
    {"shell32-SHFree ", SKIP},
    {"shell32-SHAlloc ", SKIP},
    {"shell32-SHGetFolderPathEx ", SKIP},
    {"shlwapi-PathStripPathW ", SKIP},
    {"shlwapi-PathMatchSpecW ", SKIP},
    {"shlwapi-PathIsNetworkPathW ", SKIP},
    {"shlwapi-PathCompactPathExW ", SKIP},
    {"shlwapi-PathCreateFromUrlW ", SKIP},
    {"shlwapi-SHLoadIndirectString ", SKIP}, // Task 41's (D327)
    {"kernelbase-PathStripPathW ", SKIP},
    {"kernelbase-PathMatchSpecW ", SKIP},
    {"kernelbase-PathCreateFromUrlW ", SKIP},
    {"kernelbase-SHLoadIndirectString ", SKIP},
    {"kernelbase-PathAlloc", SKIP},
    {"apiset-path-PathAlloc", SKIP},
    {"apiset-shlwapi-PathStripPathW ", SKIP},
    {"apiset-shlwapi-PathMatchSpecW ", SKIP},
    {"apiset-shlwapi-PathCreateFromUrlW ", SKIP},
    {"apiset-shlwapi-SHLoadIndirectString ", SKIP},
    {"shell32-", EXPORT},
    {"shlwapi-", EXPORT},
    {"kernelbase-PathGetDriveNumber-same-as-shlwapi", SKIP},
    {"kernelbase-", EXPORT},
    {"kernel32-", EXPORT},
    {"apiset-", EXPORT},
    // ID lists and shell items: not exported (D325).
    {"kf-idlist", SKIP},
    {"kf-item", SKIP},
    {"csidl-location-", SKIP},
    {"csidl-speciallocation-", SKIP},
    {"PathAllocCanonicalize-", SKIP},
    {"PathAllocCombine-", SKIP},
    // Library files are not made (D326).
    {"kf-DocumentsLibrary ", SKIP},
    {"kf-MusicLibrary ", SKIP},
    {"kf-PicturesLibrary ", SKIP},
    {"kf-VideosLibrary ", SKIP},
    {"kf-RecordedTVLibrary ", SKIP},
    // No token objects; NULL pointers answered, not faulted (D326).
    {"kf-owntoken", SKIP},
    {"kf-null-out", SKIP},
    {"kf-null-id", SKIP},
    {"redirect-set-null", SKIP},
    // desktop.ini and the read-only attribute are not made (D326).
    {"redirect-playlists-ini ", SKIP},
    {"redirect-target-ini ", SKIP},
    {"redirect-target-after-csidl-create-ini ", SKIP},
    {"redirect-create-init-ini ", SKIP},
    {"redirect-tree ", SKIP},
    {"redirect-target-after-child ", DIR},
    {"redirect-playlists-dir ", DIR},
    {"redirect-target-after-create ", DIR},
    {"redirect-target-after-csidl-create ", DIR},
    {"redirect-target-after-special-create ", DIR},
    {"redirect-deep-after ", DIR},
    {"persist-check-dir ", DIR},
    // Windows' per-process cache of answers (D326 keeps none): a value
    // written to the registry directly, and the environment of a later
    // lookup, show at once in minwine.
    {"redirect-direct-expand ", SKIP},
    {"redirect-direct-sz ", SKIP},
    {"redirect-direct-sz-csidl-", SKIP},
    {"redirect-usf-final ", SKIP},
    {"env-bogus-localappdata ", SKIP},
    {"env-bogus-desktop ", SKIP},
    {"env-bogus-music ", SKIP},
    {"env-restored-", SKIP},
    {"env-bogus-appdata ", SKIP},
    // A void function's register.
    {"PathRemoveExtensionW-null ", SKIP},
    {"PathRemoveExtensionA-null ", SKIP},
    // GetFileAttributes for a file name with a trailing separator, a
    // volume device, a UNC share, an empty name, NUL and CON: kernelbase's
    // answers, outside Task 22.
    {"PathFileExistsW-5 ", SKIP},
    {"PathFileExistsW-15 ", SKIP},
    {"PathFileExistsW-17 ", SKIP},
    {"PathFileExistsW-18 ", SKIP},
    {"PathFileExistsW-19 ", SKIP},
    {"PathFileExistsW-20 ", SKIP},
    {"PathFileExistsA-5 ", SKIP},
    {"PathFileExistsA-15 ", SKIP},
    {"PathFileExistsA-17 ", SKIP},
    {"PathFileExistsA-18 ", SKIP},
    {"PathFileExistsA-19 ", SKIP},
    {"PathFileExistsA-20 ", SKIP},
    {"PathIsDirectoryW-5 ", SKIP},
    {"PathIsDirectoryW-15 ", SKIP},
    {"PathIsDirectoryW-17 ", SKIP},
    {"PathIsDirectoryW-18 ", SKIP},
    {"PathIsDirectoryW-19 ", SKIP},
    {"PathIsDirectoryW-20 ", SKIP},
    {"PathIsDirectoryA-5 ", SKIP},
    {"PathIsDirectoryA-15 ", SKIP},
    {"PathIsDirectoryA-17 ", SKIP},
    {"PathIsDirectoryA-18 ", SKIP},
    {"PathIsDirectoryA-19 ", SKIP},
    {"PathIsDirectoryA-20 ", SKIP},
    // The ANSI forms print the profile itself.
    {"csidl-a-", PROFILE},
    {"csidl-special-a-", PROFILE},
    {0, 0},
};

/// Native run r2's stdout, unedited.
static const char NATIVE[] = {
#embed "../../docs/m9-evidence/task22-shell-probe-r2-windows/m9_shell_probe-stdout.txt"
    , 0};

static int failures, family_failures;
static char family_name[64];
static const char *run_name;

static unsigned slen(const char *s) {
    unsigned n = 0;
    while (s[n])
        n++;
    return n;
}

/// The key of a line: the text after "observe " up to the next space.
static unsigned key_at(const char *s, unsigned n, unsigned *start) {
    unsigned i = 0;
    const char *o = "observe ";
    while (o[i] && i < n && s[i] == o[i])
        i++;
    if (o[i]) {
        *start = 0;
        return 0;
    }
    *start = i;
    unsigned k = i;
    while (k < n && s[k] != ' ')
        k++;
    return k - i;
}

static int rule_of(const char *line, unsigned n) {
    unsigned st;
    unsigned kn = key_at(line, n, &st);
    if (!kn)
        return 0;
    for (int r = 0; RULES[r].prefix; r++) {
        const char *p = RULES[r].prefix;
        unsigned i = 0;
        while (p[i] && st + i < n && line[st + i] == p[i])
            i++;
        if (!p[i])
            return RULES[r].rule;
        // A prefix ending in a space also matches the key at the end.
        if (p[i] == ' ' && !p[i + 1] && st + i == n)
            return RULES[r].rule;
    }
    return 0;
}

/// `C:\Users\<name>` (not Public or Default) as `%P%`, into `out`.
static unsigned profile_normal(const char *s, unsigned n, char *out, unsigned cap) {
    unsigned o = 0;
    for (unsigned i = 0; i < n && o + 4 < cap;) {
        const char *u = "C:\\Users\\";
        unsigned k = 0;
        while (u[k] && i + k < n && s[i + k] == u[k])
            k++;
        if (!u[k]) {
            unsigned e = i + k;
            while (e < n && s[e] != '\\' && s[e] != ']')
                e++;
            unsigned m = e - (i + k);
            int keep = (m == 6 && s[i + k] == 'P' && s[i + k + 1] == 'u') ||
                       (m == 7 && s[i + k] == 'D' && s[i + k + 1] == 'e');
            if (!keep) {
                out[o++] = '%';
                out[o++] = 'P';
                out[o++] = '%';
                i = e;
                continue;
            }
        }
        out[o++] = s[i++];
    }
    return o;
}

static int same_n(const char *a, unsigned an, const char *b, unsigned bn) {
    if (an != bn)
        return 0;
    for (unsigned i = 0; i < an; i++)
        if (a[i] != b[i])
            return 0;
    return 1;
}

/// The value after the key.
static const char *value_of(const char *s, unsigned n, unsigned *vn) {
    unsigned st;
    unsigned kn = key_at(s, n, &st);
    unsigned v = st + kn + (st + kn < n ? 1 : 0);
    *vn = n - v;
    return s + v;
}

static unsigned long long hexval(const char *s, unsigned n) {
    unsigned long long v = 0;
    unsigned i = (n > 1 && s[0] == '0' && s[1] == 'x') ? 2 : 0;
    for (; i < n; i++) {
        char c = s[i];
        int d = c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : -1;
        if (d < 0)
            break;
        v = v * 16 + (unsigned)d;
    }
    return v;
}

static int matches(const char *got, unsigned gn, const char *want, unsigned wn, int rule) {
    if (rule == 0)
        return same_n(got, gn, want, wn);
    unsigned gv, wv;
    const char *g = value_of(got, gn, &gv);
    const char *w = value_of(want, wn, &wv);
    if (rule == EXPORT) {
        int gm = gv >= 7 && same_n(g, 7, "missing", 7);
        int wm = wv >= 7 && same_n(w, 7, "missing", 7);
        return gm == wm;
    }
    if (rule == DIR) {
        int gd = !(gv >= 4 && same_n(g, 4, "none", 4)) && (hexval(g, gv) & 0x10);
        int wd = !(wv >= 4 && same_n(w, 4, "none", 4)) && (hexval(w, wv) & 0x10);
        return gd == wd;
    }
    if (rule == PROFILE) {
        static char a[2048], b[2048];
        unsigned an = profile_normal(got, gn, a, sizeof a);
        unsigned bn = profile_normal(want, wn, b, sizeof b);
        return same_n(a, an, b, bn);
    }
    return 1;
}

static void end_family(void) {
    if (family_name[0]) {
        out(run_name);
        out(" ");
        out(family_name);
        out(family_failures ? ": fail\n" : ": ok\n");
    }
    family_failures = 0;
    family_name[0] = 0;
}

static char got[1 << 21];
static unsigned got_n;

/// Run the probe beside this exe in fixture mode; its output into `got`.
static DWORD run_probe(void) {
    static WCHAR cmd[MAX_PATH + 32];
    WCHAR *d = cmd;
    *d++ = '"';
    DWORD n = GetModuleFileNameW(0, d, MAX_PATH);
    while (n && d[n - 1] != '\\')
        n--;
    const WCHAR *probe = L"m9_shell_probe.exe\" fixture";
    for (unsigned i = 0; probe[i]; i++)
        d[n++] = probe[i];
    d[n] = 0;
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    HANDLE rd, wr;
    if (!CreatePipe(&rd, &wr, &sa, 0))
        return 0xFFFFFFF0;
    SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0);
    STARTUPINFOW si;
    for (unsigned i = 0; i < sizeof si; i++)
        ((char *)&si)[i] = 0;
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = wr;
    si.hStdError = wr;
    PROCESS_INFORMATION pi;
    if (!CreateProcessW(0, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi)) {
        CloseHandle(rd);
        CloseHandle(wr);
        return 0xFFFFFFF1;
    }
    CloseHandle(wr);
    got_n = 0;
    for (;;) {
        DWORD r = 0;
        if (!ReadFile(rd, got + got_n, sizeof got - got_n - 1, &r, 0) || r == 0)
            break;
        got_n += r;
        if (got_n >= sizeof got - 1)
            break;
    }
    CloseHandle(rd);
    WaitForSingleObject(pi.hProcess, INFINITE);
    DWORD code = 1;
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    return code;
}

/// The next line of `s` from `*at`: its start and length (without CR).
static int next_line(const char *s, unsigned n, unsigned *at, const char **line, unsigned *ln) {
    if (*at >= n)
        return 0;
    unsigned i = *at, j = i;
    while (j < n && s[j] != '\n')
        j++;
    unsigned e = j;
    if (e > i && s[e - 1] == '\r')
        e--;
    *line = s + i;
    *ln = e - i;
    *at = j + 1;
    return 1;
}

/// Compare one probe run with the native lines.
static void compare(const char *name) {
    run_name = name;
    unsigned nn = slen(NATIVE);
    unsigned at = 0, cursor = 0;
    const char *x;
    unsigned xn;
    int dumped_family = 0;
    while (next_line(NATIVE, nn, &at, &x, &xn)) {
        if (xn == 0)
            continue;
        unsigned xs;
        unsigned xk = key_at(x, xn, &xs);
        if (!xk)
            continue;
        if (xk > 6 && same_n(x + xs, 6, "begin-", 6)) {
            end_family();
            unsigned k = 0;
            for (unsigned i = xs + 6; i < xs + xk && k < 60; i++)
                family_name[k++] = x[i];
            family_name[k] = 0;
            dumped_family = same_n(family_name, k, "registry", 8) || same_n(family_name, k, "layout", 6);
            if (dumped_family)
                family_name[0] = 0;
            continue;
        }
        if (dumped_family)
            continue;
        int rule = rule_of(x, xn);
        if (rule == SKIP)
            continue;
        // The line of the same key, searched from where the last one was
        // found (the runs print in the same order), then from the start.
        const char *g = 0;
        unsigned gl = 0;
        for (int pass = 0; pass < 2 && !g; pass++) {
            unsigned p = pass ? 0 : cursor;
            unsigned stop = pass ? cursor : got_n;
            const char *l;
            unsigned ln;
            while (p < stop && next_line(got, got_n, &p, &l, &ln)) {
                unsigned ls;
                unsigned lk = key_at(l, ln, &ls);
                if (lk == xk && same_n(l + ls, lk, x + xs, xk)) {
                    g = l;
                    gl = ln;
                    cursor = p;
                    break;
                }
            }
        }
        if (!g || !matches(g, gl, x, xn, rule)) {
            failures++;
            family_failures++;
            out("FAIL ");
            out(name);
            out(" ");
            if (g)
                out_n(g, gl);
            else
                out("(missing)");
            out(" | want ");
            out_n(x, xn);
            out("\n");
        }
    }
    end_family();
}

/// USERPROFILE, APPDATA and LOCALAPPDATA from the user's profile.
static void logon_environment(void) {
    typedef HRESULT(WINAPI * kfpath_fn)(const GUID *, DWORD, HANDLE, PWSTR *);
    static const GUID FOLDERID_PROFILE = {0x5E6C858F, 0x0E22, 0x4760, {0x9A, 0xFE, 0xEA, 0x33, 0x17, 0xB6, 0x71, 0x73}};
    HMODULE m = LoadLibraryW(L"shell32.dll");
    kfpath_fn f = m ? (kfpath_fn)(void *)GetProcAddress(m, "SHGetKnownFolderPath") : 0;
    PWSTR p = 0;
    if (!f || f(&FOLDERID_PROFILE, 0x4000, 0, &p) != 0 || !p) {
        out("FAIL logon-environment no profile\n");
        failures++;
        return;
    }
    static WCHAR v[MAX_PATH + 32];
    unsigned n = 0;
    while (p[n] && n < MAX_PATH) {
        v[n] = p[n];
        n++;
    }
    v[n] = 0;
    SetEnvironmentVariableW(L"USERPROFILE", v);
    const WCHAR *roam = L"\\AppData\\Roaming", *local = L"\\AppData\\Local";
    unsigned k = 0;
    for (; roam[k]; k++)
        v[n + k] = roam[k];
    v[n + k] = 0;
    SetEnvironmentVariableW(L"APPDATA", v);
    for (k = 0; local[k]; k++)
        v[n + k] = local[k];
    v[n + k] = 0;
    SetEnvironmentVariableW(L"LOCALAPPDATA", v);
    const WCHAR *temp = L"\\AppData\\Local\\Temp";
    for (k = 0; temp[k]; k++)
        v[n + k] = temp[k];
    v[n + k] = 0;
    SetEnvironmentVariableW(L"TEMP", v);
    SetEnvironmentVariableW(L"TMP", v);
}

/// What the probe's redirect family leaves (natively too, run r2): its
/// Playlists value, Public Music's, and on Windows My Music as the
/// REG_DWORD the probe wrote (Windows' cache skips the probe's final
/// restore, D326), restored to a new profile's.
static void restore_registry(void) {
    typedef LONG(WINAPI * open_fn)(HKEY, LPCWSTR, DWORD, REGSAM, HKEY *);
    typedef LONG(WINAPI * set_fn)(HKEY, LPCWSTR, DWORD, DWORD, const BYTE *, DWORD);
    typedef LONG(WINAPI * del_fn)(HKEY, LPCWSTR);
    typedef LONG(WINAPI * close_fn)(HKEY);
    HMODULE a = LoadLibraryW(L"advapi32.dll");
    open_fn ro = a ? (open_fn)(void *)GetProcAddress(a, "RegOpenKeyExW") : 0;
    set_fn rs = a ? (set_fn)(void *)GetProcAddress(a, "RegSetValueExW") : 0;
    del_fn rd = a ? (del_fn)(void *)GetProcAddress(a, "RegDeleteValueW") : 0;
    close_fn rc = a ? (close_fn)(void *)GetProcAddress(a, "RegCloseKey") : 0;
    if (!ro || !rs || !rd || !rc) {
        out("FAIL restore-registry missing\n");
        failures++;
        return;
    }
    const WCHAR *k = L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders";
    const WCHAR *sf = L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Shell Folders";
    HKEY h;
    for (int i = 0; i < 2; i++)
        if (ro(HKEY_CURRENT_USER, i ? sf : k, 0, KEY_ALL_ACCESS, &h) == 0) {
            rd(h, L"{DE92C1C7-837F-4F69-A3BB-86E631204A23}");
            rc(h);
        }
    static WCHAR music[MAX_PATH + 16];
    DWORD n = GetEnvironmentVariableW(L"USERPROFILE", music, MAX_PATH);
    const WCHAR *m = L"\\Music", *um = L"%USERPROFILE%\\Music";
    for (unsigned i = 0; m[i] && n; i++)
        music[n++] = m[i];
    music[n] = 0;
    if (n && ro(HKEY_CURRENT_USER, k, 0, KEY_ALL_ACCESS, &h) == 0) {
        rs(h, L"My Music", 0, REG_EXPAND_SZ, (const BYTE *)um, 2 * 20);
        rc(h);
    }
    if (n && ro(HKEY_CURRENT_USER, sf, 0, KEY_ALL_ACCESS, &h) == 0) {
        rs(h, L"My Music", 0, REG_SZ, (const BYTE *)music, 2 * (n + 1));
        rc(h);
    }
    const WCHAR *mv = L"%PUBLIC%\\Music", *sv = L"C:\\Users\\Public\\Music";
    if (ro(HKEY_LOCAL_MACHINE, k, 0, KEY_ALL_ACCESS, &h) == 0) {
        rs(h, L"CommonMusic", 0, REG_EXPAND_SZ, (const BYTE *)mv, 2 * 15);
        rc(h);
    }
    if (ro(HKEY_LOCAL_MACHINE, sf, 0, KEY_ALL_ACCESS, &h) == 0) {
        rs(h, L"CommonMusic", 0, REG_SZ, (const BYTE *)sv, 2 * 23);
        rc(h);
    }
}

void entry(void) {
    logon_environment();
    DWORD code = run_probe();
    if (code != 0) {
        failures++;
        out("FAIL fresh probe-exit ");
        hex(code);
        out(" | want 0x0\n");
    }
    compare("fresh");
    restore_registry();
    code = run_probe();
    if (code != 0) {
        failures++;
        out("FAIL existing probe-exit ");
        hex(code);
        out(" | want 0x0\n");
    }
    compare("existing");
    restore_registry();
    out(failures ? "m9 known folders: fail\n" : "m9 known folders: pass\n");
    ExitProcess((UINT)(failures > 255 ? 255 : failures));
}
