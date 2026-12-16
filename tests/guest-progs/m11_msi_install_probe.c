// level: crt
// link: msi advapi32 shell32 ole32 uuid
//
// M11, installer slice 3d (D921, D925): a native-Windows observation probe
// of what Windows Installer does with tests/fixtures/msi/install.msi, which
// `cargo test -p msi-package fixtures` builds. The workflow copies the
// package beside this program as m11_msi_install.msi. Observation only: it
// holds no expected values and makes no verdict.
//
//   session.*   MsiOpenPackage on the package: system and folder properties,
//               then FindRelatedProducts, AppSearch, LaunchConditions and
//               costing by MsiDoAction, the target paths and the states
//   install1.*  MsiInstallProduct with no properties: the registry and
//               file changes, the product queries, the cached package, the
//               actions and script operations of its log
//   repeat.*    the same call again on the installed product
//   msiexec_x.* msiexec /x {ProductCode} /quiet: the changes and what is
//               left of the first install
//   fail.*      FAIL=1: a file missing from the cabinet fails the script
//   stop.*      STOP=1: an error custom action (type 19) after InstallFiles
//   block.*     BLOCK=1: the launch condition
//   addlocal.*  msiexec /i ADDLOCAL=ALL /qn, then msiexec /x <package> /qn
//   errors.*    a missing package, a NULL path, an unknown product
//
// Registry and file changes print as "+" and "-" lines of a sorted
// snapshot diff. Paths, SIDs, user and machine names and today's date are
// replaced by <TOKENS>; the installer cache's random file names by
// <cached>. No address, pid, path, SID, user or machine name is printed.
// The INSTALLPROPERTY_* names as wide strings.
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <msi.h>
#include <msiquery.h>
#include <shlobj.h>
#include <sddl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

#define PRODUCT L"{4D696E77-696E-4500-8000-000000000001}"
#define UPGRADE L"{4D696E77-696E-4500-8000-0000000000FF}"

static WCHAR exe_dir[MAX_PATH];
static WCHAR package[MAX_PATH];

// ---- text --------------------------------------------------------------

/// UTF-8 of a wide string, in one of four rotating buffers.
static const char *u8(const WCHAR *w) {
    static char bufs[4][8192];
    static int next;
    char *b = bufs[next++ & 3];
    if (!w) {
        strcpy(b, "<null>");
        return b;
    }
    if (!WideCharToMultiByte(CP_UTF8, 0, w, -1, b, sizeof bufs[0], NULL, NULL))
        strcpy(b, "<too long>");
    return b;
}

struct token {
    WCHAR from[MAX_PATH * 2];
    const WCHAR *to;
};
static struct token tokens[24];
static int ntokens;

static void add_token(const WCHAR *from, const WCHAR *to) {
    size_t n = wcslen(from);
    if (n == 0 || ntokens == 24)
        return;
    wcscpy(tokens[ntokens].from, from);
    // Folders are matched without their trailing backslash.
    if (n > 3 && tokens[ntokens].from[n - 1] == L'\\')
        tokens[ntokens].from[n - 1] = 0;
    tokens[ntokens].to = to;
    ntokens++;
}

static int by_length(const void *a, const void *b) {
    return (int)wcslen(((const struct token *)b)->from) - (int)wcslen(((const struct token *)a)->from);
}

static void folder_token(REFKNOWNFOLDERID id, const WCHAR *to) {
    PWSTR p = NULL;
    if (SUCCEEDED(SHGetKnownFolderPath(id, 0, NULL, &p)))
        add_token(p, to);
    CoTaskMemFree(p);
}

static void setup_tokens(void) {
    WCHAR b[MAX_PATH * 2];
    DWORD n;
    add_token(exe_dir, L"<SRC>");
    if (GetWindowsDirectoryW(b, MAX_PATH))
        add_token(b, L"<WIN>");
    if (GetSystemDirectoryW(b, MAX_PATH))
        add_token(b, L"<SYS>");
    if (GetSystemWow64DirectoryW(b, MAX_PATH))
        add_token(b, L"<SYSWOW64>");
    if (GetTempPathW(MAX_PATH, b)) {
        add_token(b, L"<TEMP>");
        WCHAR l[MAX_PATH * 2];
        if (GetLongPathNameW(b, l, MAX_PATH * 2))
            add_token(l, L"<TEMP>");
    }
    folder_token(&FOLDERID_ProgramFiles, L"<PF>");
    folder_token(&FOLDERID_ProgramFilesX86, L"<PF86>");
    folder_token(&FOLDERID_ProgramData, L"<PD>");
    folder_token(&FOLDERID_Profile, L"<PROFILE>");
    n = MAX_PATH;
    if (GetComputerNameW(b, &n))
        add_token(b, L"<COMPUTER>");
    n = MAX_PATH;
    if (GetUserNameW(b, &n))
        add_token(b, L"<USER>");
    HANDLE tok;
    if (OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &tok)) {
        BYTE buf[256];
        DWORD len;
        if (GetTokenInformation(tok, TokenUser, buf, sizeof buf, &len)) {
            LPWSTR sid = NULL;
            if (ConvertSidToStringSidW(((TOKEN_USER *)buf)->User.Sid, &sid)) {
                add_token(sid, L"<SID>");
                LocalFree(sid);
            }
        }
        CloseHandle(tok);
    }
    SYSTEMTIME now;
    GetLocalTime(&now);
    swprintf(b, MAX_PATH, L"%04u%02u%02u", now.wYear, now.wMonth, now.wDay);
    add_token(b, L"<TODAY>");
    qsort(tokens, ntokens, sizeof tokens[0], by_length);
}

/// `in` with each token replaced (case-insensitive), and the installer
/// cache's random file names (<WIN>\Installer\<hex>.msi) made <cached>.
static void normalize(const WCHAR *in, WCHAR *out, size_t cap) {
    size_t o = 0;
    while (*in && o + 1 < cap) {
        int hit = 0;
        for (int t = 0; t < ntokens; t++) {
            size_t n = wcslen(tokens[t].from);
            if (_wcsnicmp(in, tokens[t].from, n) == 0) {
                size_t m = wcslen(tokens[t].to);
                if (o + m + 1 >= cap)
                    break;
                wcscpy(out + o, tokens[t].to);
                o += m;
                in += n;
                hit = 1;
                break;
            }
        }
        if (!hit)
            out[o++] = *in++;
    }
    out[o] = 0;
    const WCHAR *mark = L"<WIN>\\Installer\\";
    WCHAR *at = wcsstr(out, mark);
    while (at) {
        WCHAR *name = at + wcslen(mark), *p = name;
        while (iswxdigit(*p))
            p++;
        if (p > name && _wcsnicmp(p, L".msi", 4) == 0) {
            WCHAR rest[4096];
            wcsncpy(rest, p, 4095);
            rest[4095] = 0;
            swprintf(name, cap - (size_t)(name - out), L"<cached>%ls", rest);
        }
        at = wcsstr(name, mark);
    }
}

static const char *norm8(const WCHAR *w) {
    static WCHAR b[4][4096];
    static int next;
    WCHAR *o = b[next++ & 3];
    if (!w)
        return "<null>";
    normalize(w, o, 4096);
    return u8(o);
}

// ---- snapshots ---------------------------------------------------------

struct snap {
    WCHAR **lines;
    int count, cap;
};

static void snap_add(struct snap *s, const WCHAR *line) {
    if (s->count == s->cap) {
        s->cap = s->cap ? s->cap * 2 : 1024;
        s->lines = realloc(s->lines, sizeof(WCHAR *) * s->cap);
    }
    WCHAR n[8192];
    normalize(line, n, 8192);
    s->lines[s->count++] = _wcsdup(n);
}

static int cmp_lines(const void *a, const void *b) {
    return wcscmp(*(WCHAR *const *)a, *(WCHAR *const *)b);
}

static void snap_free(struct snap *s) {
    for (int i = 0; i < s->count; i++)
        free(s->lines[i]);
    free(s->lines);
    s->lines = NULL;
    s->count = s->cap = 0;
}

/// A value's data as text: strings as they are, DWORD/QWORD in decimal,
/// MULTI_SZ joined by '|', anything else as hex.
static void value_text(DWORD type, const BYTE *data, DWORD size, WCHAR *out, size_t cap) {
    out[0] = 0;
    if (type == REG_SZ || type == REG_EXPAND_SZ) {
        size_t n = size / 2;
        if (n >= cap)
            n = cap - 1;
        memcpy(out, data, n * 2);
        out[n] = 0;
        return;
    }
    if (type == REG_DWORD && size == 4) {
        swprintf(out, cap, L"%lu", (unsigned long)*(const DWORD *)data);
        return;
    }
    if (type == REG_QWORD && size == 8) {
        swprintf(out, cap, L"%llu", *(const unsigned long long *)data);
        return;
    }
    if (type == REG_MULTI_SZ) {
        size_t n = size / 2, o = 0;
        const WCHAR *w = (const WCHAR *)data;
        for (size_t i = 0; i < n && o + 2 < cap; i++)
            out[o++] = w[i] ? w[i] : L'|';
        out[o] = 0;
        return;
    }
    size_t o = 0;
    for (DWORD i = 0; i < size && i < 64 && o + 3 < cap; i++)
        o += swprintf(out + o, cap - o, L"%02x", data[i]);
    if (size > 64)
        swprintf(out + o, cap - o, L"...(%lu bytes)", (unsigned long)size);
}

static void snap_key(struct snap *s, HKEY root, const WCHAR *label, const WCHAR *path, REGSAM view, int depth) {
    HKEY k;
    if (RegOpenKeyExW(root, path, 0, KEY_READ | view, &k) != ERROR_SUCCESS)
        return;
    WCHAR line[8192];
    swprintf(line, 8192, L"%ls\\%ls", label, path);
    snap_add(s, line);
    static WCHAR name[16384];
    static BYTE data[65536];
    static WCHAR text[8192];
    for (DWORD i = 0;; i++) {
        DWORD nn = 16384, ds = sizeof data, type;
        LONG r = RegEnumValueW(k, i, name, &nn, NULL, &type, data, &ds);
        if (r == ERROR_NO_MORE_ITEMS)
            break;
        if (r != ERROR_SUCCESS)
            continue;
        value_text(type, data, ds, text, 8192);
        swprintf(line, 8192, L"%ls\\%ls :: %ls (%lu) = %ls", label, path, nn ? name : L"@", (unsigned long)type, text);
        snap_add(s, line);
    }
    if (depth < 16) {
        WCHAR *sub = malloc(sizeof(WCHAR) * 16384);
        for (DWORD i = 0;; i++) {
            DWORD nn = 256;
            WCHAR child[256];
            if (RegEnumKeyExW(k, i, child, &nn, NULL, NULL, NULL, NULL) != ERROR_SUCCESS)
                break;
            swprintf(sub, 16384, L"%ls\\%ls", path, child);
            snap_key(s, root, label, sub, view, depth + 1);
        }
        free(sub);
    }
    RegCloseKey(k);
}

static void snap_dir(struct snap *s, const WCHAR *dir, int recurse, int depth) {
    WCHAR pattern[MAX_PATH * 2], line[8192];
    swprintf(pattern, MAX_PATH * 2, L"%ls\\*", dir);
    WIN32_FIND_DATAW fd;
    HANDLE h = FindFirstFileW(pattern, &fd);
    if (h == INVALID_HANDLE_VALUE)
        return;
    do {
        if (!wcscmp(fd.cFileName, L".") || !wcscmp(fd.cFileName, L".."))
            continue;
        WCHAR path[MAX_PATH * 2];
        swprintf(path, MAX_PATH * 2, L"%ls\\%ls", dir, fd.cFileName);
        if (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) {
            swprintf(line, 8192, L"file %ls\\ (dir)", path);
            snap_add(s, line);
            if (recurse && depth < 8)
                snap_dir(s, path, recurse, depth + 1);
        } else {
            SYSTEMTIME st;
            FileTimeToSystemTime(&fd.ftLastWriteTime, &st);
            swprintf(line, 8192, L"file %ls size %llu attrs 0x%lx written %04u-%02u-%02u %02u:%02u:%02u", path,
                     ((unsigned long long)fd.nFileSizeHigh << 32) | fd.nFileSizeLow, (unsigned long)fd.dwFileAttributes,
                     st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond);
            snap_add(s, line);
        }
    } while (FindNextFileW(h, &fd));
    FindClose(h);
}

static void take(struct snap *s) {
    static const struct {
        HKEY root;
        const WCHAR *label, *path;
        REGSAM view;
    } keys[] = {
        {HKEY_LOCAL_MACHINE, L"HKLM64", L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Installer", KEY_WOW64_64KEY},
        {HKEY_LOCAL_MACHINE, L"HKLM64", L"SOFTWARE\\Classes\\Installer", KEY_WOW64_64KEY},
        {HKEY_LOCAL_MACHINE, L"HKLM64", L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall", KEY_WOW64_64KEY},
        {HKEY_LOCAL_MACHINE, L"HKLM32", L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall", KEY_WOW64_32KEY},
        {HKEY_LOCAL_MACHINE, L"HKLM64", L"SOFTWARE\\MinwineFixture", KEY_WOW64_64KEY},
        {HKEY_LOCAL_MACHINE, L"HKLM32", L"SOFTWARE\\MinwineFixture", KEY_WOW64_32KEY},
        {HKEY_CURRENT_USER, L"HKCU", L"Software\\Microsoft\\Installer", 0},
        {HKEY_CURRENT_USER, L"HKCU", L"Software\\MinwineFixture", 0},
    };
    for (size_t i = 0; i < sizeof keys / sizeof keys[0]; i++)
        snap_key(s, keys[i].root, keys[i].label, keys[i].path, keys[i].view, 0);
    WCHAR b[MAX_PATH * 2];
    PWSTR pf = NULL;
    if (SUCCEEDED(SHGetKnownFolderPath(&FOLDERID_ProgramFiles, 0, NULL, &pf))) {
        swprintf(b, MAX_PATH * 2, L"%ls\\Minwine Fixture", pf);
        snap_dir(s, b, 1, 0);
        swprintf(b, MAX_PATH * 2, L"%ls\\MinFix", pf);
        snap_dir(s, b, 1, 0);
    }
    CoTaskMemFree(pf);
    if (GetWindowsDirectoryW(b, MAX_PATH)) {
        wcscat(b, L"\\Installer");
        snap_dir(s, b, 0, 0);
    }
    qsort(s->lines, s->count, sizeof s->lines[0], cmp_lines);
}

static void diff(const char *section, const struct snap *a, const struct snap *b) {
    int i = 0, j = 0, changes = 0;
    while (i < a->count || j < b->count) {
        int c = i == a->count ? 1 : j == b->count ? -1 : wcscmp(a->lines[i], b->lines[j]);
        if (c == 0) {
            i++, j++;
        } else if (c < 0) {
            printf("%s.diff - %s\n", section, u8(a->lines[i++]));
            changes++;
        } else {
            printf("%s.diff + %s\n", section, u8(b->lines[j++]));
            changes++;
        }
    }
    printf("%s.diff.changes %d\n", section, changes);
}

// ---- the log -----------------------------------------------------------

static const char *const LOG_PROPERTIES[] = {
    "VersionNT", "VersionNT64", "WindowsBuild", "ServicePackLevel", "MsiNTProductType", "Msix64", "MsiAMD64",
    "Intel", "ALLUSERS", "Privileged", "AdminUser", "Installed", "ProductState", "INSTALLLEVEL", "UILevel",
    "ACTION", "EXECUTEACTION", "EXECUTEMODE", "ADDLOCAL", "REMOVE", "Preselected", "ROOTDRIVE", "TARGETDIR",
    "SourceDir", "SOURCEDIR", "INSTALLDIR", "DATADIR", "ProgramFiles64Folder", "ARCH", "MAJOR", "RELATED",
    "GREETING", "ProductToBeRegistered", "ClientUILevel", "CostingComplete", "OutOfDiskSpace", "PrimaryFolder",
    "ProductCode", "PackageCode", "ProductLanguage", "VersionMsi", "MsiRunningElevated", "UpgradeCode",
    "SecureCustomProperties", "UPGRADINGPRODUCTCODE", "REINSTALL", "REINSTALLMODE", "CURRENTDIRECTORY",
    "OriginalDatabase", "DATABASE", "MsiLogFileLocation", "MsiLogging", "ClientProcessId", NULL,
};

static void print_log_line(const char *section, char *line) {
    char *p;
    if ((p = strstr(line, "Action start ")) || (p = strstr(line, "Action ended "))) {
        // "Action start 12:34:56: Name." -> "Action start Name."
        char *colon = strstr(p + 13, ": ");
        printf("%s.log %.13s%s\n", section, p, colon ? colon + 2 : p + 13);
    } else if ((p = strstr(line, "Executing op: "))) {
        char *paren = strchr(p, '(');
        if (paren)
            *paren = 0;
        printf("%s.log op %s\n", section, p + 14);
    } else if ((p = strstr(line, "Property(")) && strstr(p, "): ")) {
        char side = p[9], *name = strstr(p, "): ") + 3, *eq = strstr(name, " = ");
        if (!eq)
            return;
        *eq = 0;
        for (int i = 0; LOG_PROPERTIES[i]; i++) {
            if (strcmp(name, LOG_PROPERTIES[i]) == 0) {
                WCHAR w[8192];
                MultiByteToWideChar(CP_UTF8, 0, eq + 3, -1, w, 8192);
                printf("%s.log property(%c) %s = %s\n", section, side, name, norm8(w));
            }
        }
    } else if (strstr(line, "Note: 1: ") || strstr(line, "Error ") || strstr(line, "Return value 3")) {
        WCHAR w[8192];
        MultiByteToWideChar(CP_UTF8, 0, line, -1, w, 8192);
        const char *t = norm8(w);
        // Drop the "MSI (s) (xx:yy) [hh:mm:ss:mmm]: " prefix.
        const char *body = strstr(t, "]: ");
        printf("%s.log note %s\n", section, body ? body + 3 : t);
    }
}

/// The log's actions, their results, its script operations (names only),
/// the allowed properties and the notes and errors, normalized. The log is
/// ANSI, or UTF-16 with a byte-order mark; either is read as UTF-8 here.
static void print_log(const char *section, const WCHAR *path) {
    HANDLE f = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) {
        printf("%s.log missing\n", section);
        return;
    }
    LARGE_INTEGER size = {0};
    GetFileSizeEx(f, &size);
    DWORD n = (DWORD)size.QuadPart, got = 0;
    char *raw = malloc(n + 2);
    ReadFile(f, raw, n, &got, NULL);
    CloseHandle(f);
    raw[got] = raw[got + 1] = 0;
    char *text = raw;
    int wide = got >= 2 && (BYTE)raw[0] == 0xFF && (BYTE)raw[1] == 0xFE;
    printf("%s.log encoding %s\n", section, wide ? "utf-16" : "ansi");
    if (wide) {
        int units = (int)(got - 2) / 2;
        WCHAR *w = malloc(sizeof(WCHAR) * (units + 1));
        memcpy(w, raw + 2, sizeof(WCHAR) * units);
        w[units] = 0;
        int len = WideCharToMultiByte(CP_UTF8, 0, w, units + 1, NULL, 0, NULL, NULL);
        text = malloc(len + 1);
        WideCharToMultiByte(CP_UTF8, 0, w, units + 1, text, len, NULL, NULL);
        free(w);
    } else {
        int units = MultiByteToWideChar(CP_ACP, 0, raw, (int)got + 1, NULL, 0);
        WCHAR *w = malloc(sizeof(WCHAR) * (units + 1));
        MultiByteToWideChar(CP_ACP, 0, raw, (int)got + 1, w, units);
        int len = WideCharToMultiByte(CP_UTF8, 0, w, units, NULL, 0, NULL, NULL);
        text = malloc(len + 1);
        WideCharToMultiByte(CP_UTF8, 0, w, units, text, len, NULL, NULL);
        free(w);
    }
    for (char *line = text; line && *line;) {
        char *next = strpbrk(line, "\r\n");
        if (next) {
            *next++ = 0;
            while (*next == '\r' || *next == '\n')
                next++;
        }
        print_log_line(section, line);
        line = next;
    }
    free(text);
    free(raw);
}

// ---- the session -------------------------------------------------------

static void property(MSIHANDLE h, const char *section, const WCHAR *name) {
    WCHAR v[4096];
    DWORD n = 4096;
    UINT r = MsiGetPropertyW(h, name, v, &n);
    if (r != ERROR_SUCCESS)
        printf("%s.property %s error %u\n", section, u8(name), r);
    else
        printf("%s.property %s = %s\n", section, u8(name), norm8(v));
}

static const WCHAR *const SESSION_PROPERTIES[] = {
    L"VersionNT", L"VersionNT64", L"WindowsBuild", L"ServicePackLevel", L"ServicePackLevelMinor",
    L"MsiNTProductType", L"Msix64", L"MsiAMD64", L"Intel", L"Intel64", L"ALLUSERS", L"MSIINSTALLPERUSER",
    L"Privileged", L"AdminUser", L"Installed", L"ProductState", L"INSTALLLEVEL", L"UILevel", L"VersionMsi",
    L"ProductCode", L"ProductName", L"ProductLanguage", L"SystemLanguageID", L"UserLanguageID", L"TerminalServer",
    L"ROOTDRIVE", L"TARGETDIR", L"SourceDir", L"SOURCEDIR", L"OriginalDatabase", L"DATABASE", L"PackageCode",
    L"MsiRunningElevated", L"Preselected", L"ACTION", L"EXECUTEACTION", L"ARCH", L"MAJOR", L"RELATED",
    L"GREETING", L"ProgramFiles64Folder", L"ProgramFilesFolder", L"CommonFiles64Folder", L"CommonFilesFolder",
    L"System64Folder", L"SystemFolder", L"System16Folder", L"WindowsFolder", L"WindowsVolume", L"TempFolder",
    L"AppDataFolder", L"LocalAppDataFolder", L"CommonAppDataFolder", L"PersonalFolder", L"DesktopFolder",
    L"StartMenuFolder", L"ProgramMenuFolder", L"StartupFolder", L"FontsFolder", L"FavoritesFolder",
    L"SendToFolder", L"TemplateFolder", L"NetHoodFolder", L"PrintHoodFolder", L"RecentFolder", L"MyPicturesFolder",
    L"AdminToolsFolder", L"CommonAppDataFolder", L"MsiLogFileLocation", L"INSTALLDIR", L"DATADIR", NULL,
};

static const WCHAR *const FEATURES[] = {L"Main", L"Extra", NULL};
static const WCHAR *const COMPONENTS[] = {L"Core", L"Legacy", L"Data", L"Broken", L"Extra", L"LegacyFile", NULL};

static void session(void) {
    MSIHANDLE h = 0;
    UINT r = MsiOpenPackageW(package, &h);
    printf("session.open %u\n", r);
    if (r != ERROR_SUCCESS)
        return;
    for (int i = 0; SESSION_PROPERTIES[i]; i++)
        property(h, "session.initial", SESSION_PROPERTIES[i]);
    static const WCHAR *const actions[] = {L"FindRelatedProducts", L"AppSearch", L"LaunchConditions",
                                           L"CostInitialize", L"FileCost", L"CostFinalize", NULL};
    for (int i = 0; actions[i]; i++)
        printf("session.action %s %u\n", u8(actions[i]), MsiDoActionW(h, actions[i]));
    for (int i = 0; SESSION_PROPERTIES[i]; i++)
        property(h, "session.costed", SESSION_PROPERTIES[i]);
    static const WCHAR *const dirs[] = {L"TARGETDIR", L"ProgramFiles64Folder", L"INSTALLDIR", L"DATADIR", NULL};
    for (int i = 0; dirs[i]; i++) {
        WCHAR p[4096];
        DWORD n = 4096;
        r = MsiGetTargetPathW(h, dirs[i], p, &n);
        printf("session.target %s %u %s\n", u8(dirs[i]), r, r ? "" : norm8(p));
    }
    for (int i = 0; FEATURES[i]; i++) {
        INSTALLSTATE inst = 99, act = 99;
        r = MsiGetFeatureStateW(h, FEATURES[i], &inst, &act);
        printf("session.feature %s %u installed %d action %d\n", u8(FEATURES[i]), r, inst, act);
    }
    for (int i = 0; COMPONENTS[i]; i++) {
        INSTALLSTATE inst = 99, act = 99;
        r = MsiGetComponentStateW(h, COMPONENTS[i], &inst, &act);
        printf("session.component %s %u installed %d action %d\n", u8(COMPONENTS[i]), r, inst, act);
    }
    static const WCHAR *const conds[] = {L"VersionNT64", L"BLOCK", L"&Main = 3", L"$Core = 3", L"?Core = 2",
                                         L"!Main = 2", L"&Extra = 3", L"$Broken = 3", L"NOT Installed", NULL};
    for (int i = 0; conds[i]; i++)
        printf("session.condition %s %d\n", u8(conds[i]), (int)MsiEvaluateConditionW(h, conds[i]));
    MSIHANDLE rec = MsiCreateRecord(1);
    MsiRecordSetStringW(rec, 0, L"[ProductName]|[#app.txt]|[$Core]|[!readme.txt]|[%PROCESSOR_ARCHITECTURE]|[\\[]|[~]");
    WCHAR f[4096];
    DWORD n = 4096;
    r = MsiFormatRecordW(h, rec, f, &n);
    printf("session.format %u %s\n", r, r ? "" : norm8(f));
    MsiCloseHandle(rec);
    MsiCloseHandle(h);
}

// ---- product queries ---------------------------------------------------

static void product_queries(const char *section) {
    printf("%s.state %d\n", section, (int)MsiQueryProductStateW(PRODUCT));
    static const WCHAR *const props[] = {
        INSTALLPROPERTY_VERSIONSTRING, INSTALLPROPERTY_INSTALLEDPRODUCTNAME, INSTALLPROPERTY_PUBLISHER,
        INSTALLPROPERTY_INSTALLDATE, INSTALLPROPERTY_INSTALLLOCATION, INSTALLPROPERTY_INSTALLSOURCE,
        INSTALLPROPERTY_LOCALPACKAGE, INSTALLPROPERTY_LANGUAGE, INSTALLPROPERTY_VERSION, INSTALLPROPERTY_ASSIGNMENTTYPE,
        INSTALLPROPERTY_PACKAGECODE, INSTALLPROPERTY_PACKAGENAME, INSTALLPROPERTY_PRODUCTID, INSTALLPROPERTY_REGCOMPANY,
        INSTALLPROPERTY_REGOWNER, INSTALLPROPERTY_TRANSFORMS, INSTALLPROPERTY_INSTANCETYPE,
        INSTALLPROPERTY_PRODUCTNAME, INSTALLPROPERTY_LASTUSEDSOURCE, INSTALLPROPERTY_LASTUSEDTYPE,
        INSTALLPROPERTY_MEDIAPACKAGEPATH, INSTALLPROPERTY_DISKPROMPT, INSTALLPROPERTY_HELPLINK,
        INSTALLPROPERTY_URLINFOABOUT, INSTALLPROPERTY_VERSIONMAJOR, INSTALLPROPERTY_VERSIONMINOR, NULL,
    };
    for (int i = 0; props[i]; i++) {
        WCHAR v[4096];
        DWORD n = 4096;
        UINT r = MsiGetProductInfoW(PRODUCT, props[i], v, &n);
        printf("%s.info %s %u %s\n", section, u8(props[i]), r, r ? "" : norm8(v));
    }
    for (int i = 0; FEATURES[i]; i++)
        printf("%s.feature %s %d\n", section, u8(FEATURES[i]), (int)MsiQueryFeatureStateW(PRODUCT, FEATURES[i]));
    for (int c = 0xC1; c <= 0xC6; c++) {
        WCHAR guid[64], p[4096], owner[64];
        DWORD n = 4096;
        swprintf(guid, 64, L"{4D696E77-696E-4500-8000-0000000000%02X}", c);
        INSTALLSTATE s = MsiGetComponentPathW(PRODUCT, guid, p, &n);
        printf("%s.component %02X path %d %s\n", section, c, (int)s, s == INSTALLSTATE_LOCAL ? norm8(p) : "");
        n = 4096;
        s = MsiLocateComponentW(guid, p, &n);
        printf("%s.component %02X locate %d\n", section, c, (int)s);
        UINT r = MsiGetProductCodeW(guid, owner);
        printf("%s.component %02X product %u %s\n", section, c, r, r ? "" : u8(owner));
    }
    for (DWORD i = 0; i < 4; i++) {
        WCHAR code[64];
        UINT r = MsiEnumRelatedProductsW(UPGRADE, 0, i, code);
        printf("%s.related %lu %u %s\n", section, (unsigned long)i, r, r ? "" : u8(code));
        if (r)
            break;
    }
    int found = 0;
    for (DWORD i = 0;; i++) {
        WCHAR code[64];
        if (MsiEnumProductsW(i, code) != ERROR_SUCCESS)
            break;
        if (!_wcsicmp(code, PRODUCT))
            found = 1;
    }
    printf("%s.enum_products_has_it %d\n", section, found);
    for (DWORD i = 0; i < 4; i++) {
        WCHAR feature[64], parent[64];
        UINT r = MsiEnumFeaturesW(PRODUCT, i, feature, parent);
        printf("%s.enum_feature %lu %u %s %s\n", section, (unsigned long)i, r, r ? "" : u8(feature), r ? "" : u8(parent));
        if (r)
            break;
    }
    WCHAR local[4096];
    DWORD n = 4096;
    if (MsiGetProductInfoW(PRODUCT, INSTALLPROPERTY_LOCALPACKAGE, local, &n) == ERROR_SUCCESS) {
        HANDLE a = CreateFileW(local, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
        HANDLE b = CreateFileW(package, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
        LARGE_INTEGER sa = {0}, sb = {0};
        GetFileSizeEx(a, &sa);
        GetFileSizeEx(b, &sb);
        int same = sa.QuadPart == sb.QuadPart;
        static BYTE ba[1 << 16], bb[1 << 16];
        DWORD ra, rb;
        while (same && ReadFile(a, ba, sizeof ba, &ra, NULL) && ReadFile(b, bb, sizeof bb, &rb, NULL) && ra) {
            same = ra == rb && !memcmp(ba, bb, ra);
        }
        printf("%s.cached_package size %lld source %lld same_bytes %d\n", section, sa.QuadPart, sb.QuadPart, same);
        CloseHandle(a);
        CloseHandle(b);
    }
}

// ---- runs --------------------------------------------------------------

static UINT install(const char *section, const WCHAR *command_line) {
    WCHAR log[MAX_PATH * 2];
    swprintf(log, MAX_PATH * 2, L"%ls\\%hs.log", exe_dir, section);
    MsiEnableLogW(INSTALLLOGMODE_VERBOSE | INSTALLLOGMODE_ACTIONSTART | INSTALLLOGMODE_ACTIONDATA |
                      INSTALLLOGMODE_INFO | INSTALLLOGMODE_WARNING | INSTALLLOGMODE_ERROR |
                      INSTALLLOGMODE_PROPERTYDUMP | INSTALLLOGMODE_COMMONDATA | INSTALLLOGMODE_USER,
                  log, 0);
    UINT r = MsiInstallProductW(package, command_line);
    printf("%s.result %u\n", section, r);
    MsiEnableLogW(0, NULL, 0);
    print_log(section, log);
    return r;
}

/// msiexec with `args` (the package is %P%), waited for; its exit code.
static DWORD msiexec(const char *section, const WCHAR *args) {
    WCHAR cmd[4096], log[MAX_PATH * 2], expanded[2048];
    swprintf(log, MAX_PATH * 2, L"%ls\\%hs.log", exe_dir, section);
    const WCHAR *p = wcsstr(args, L"%P%");
    if (p)
        swprintf(expanded, 2048, L"%.*ls\"%ls\"%ls", (int)(p - args), args, package, p + 3);
    else
        wcscpy(expanded, args);
    swprintf(cmd, 4096, L"msiexec.exe %ls /l*v \"%ls\"", expanded, log);
    STARTUPINFOW si = {sizeof si};
    PROCESS_INFORMATION pi;
    if (!CreateProcessW(NULL, cmd, NULL, NULL, FALSE, 0, NULL, exe_dir, &si, &pi)) {
        printf("%s.msiexec start-error %lu\n", section, GetLastError());
        return (DWORD)-1;
    }
    DWORD code = (DWORD)-2;
    if (WaitForSingleObject(pi.hProcess, 240000) == WAIT_OBJECT_0)
        GetExitCodeProcess(pi.hProcess, &code);
    else
        TerminateProcess(pi.hProcess, 1);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    printf("%s.exit %lu\n", section, (unsigned long)code);
    print_log(section, log);
    return code;
}

int main(void) {
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    GetModuleFileNameW(NULL, exe_dir, MAX_PATH);
    *wcsrchr(exe_dir, L'\\') = 0;
    swprintf(package, MAX_PATH, L"%ls\\m11_msi_install.msi", exe_dir);
    if (GetFileAttributesW(package) == INVALID_FILE_ATTRIBUTES) {
        printf("package missing\n");
        return 1;
    }
    setup_tokens();
    printf("tokens %d\n", ntokens);
    MsiSetInternalUI(INSTALLUILEVEL_NONE, NULL);

    struct snap s0 = {0}, s1 = {0}, s2 = {0};
    printf("before.state %d\n", (int)MsiQueryProductStateW(PRODUCT));
    session();
    take(&s0);

    install("install1", L"");
    take(&s1);
    diff("install1", &s0, &s1);
    product_queries("install1");

    install("repeat", L"");
    take(&s2);
    diff("repeat", &s1, &s2);
    snap_free(&s1);

    WCHAR args[256];
    swprintf(args, 256, L"/x %ls /quiet", PRODUCT);
    msiexec("msiexec_x", args);
    take(&s1);
    diff("msiexec_x", &s2, &s1);
    diff("msiexec_x.left", &s0, &s1);
    printf("msiexec_x.state %d\n", (int)MsiQueryProductStateW(PRODUCT));
    snap_free(&s2);

    static const struct {
        const char *section;
        const WCHAR *line;
    } failing[] = {{"fail", L"FAIL=1"}, {"stop", L"STOP=1"}, {"block", L"BLOCK=1"}};
    for (size_t i = 0; i < sizeof failing / sizeof failing[0]; i++) {
        install(failing[i].section, failing[i].line);
        take(&s2);
        char name[64];
        snprintf(name, sizeof name, "%s", failing[i].section);
        diff(name, &s1, &s2);
        printf("%s.state %d\n", failing[i].section, (int)MsiQueryProductStateW(PRODUCT));
        snap_free(&s2);
    }

    msiexec("addlocal", L"/i %P% ADDLOCAL=ALL /qn");
    take(&s2);
    diff("addlocal", &s1, &s2);
    product_queries("addlocal");
    snap_free(&s2);
    msiexec("addlocal_x", L"/x %P% /qn");
    take(&s2);
    diff("addlocal_x.left", &s0, &s2);
    snap_free(&s2);

    WCHAR missing[MAX_PATH];
    swprintf(missing, MAX_PATH, L"%ls\\missing.msi", exe_dir);
    printf("errors.missing_package %u\n", MsiInstallProductW(missing, L""));
    printf("errors.null_package %u\n", MsiInstallProductW(NULL, L""));
    printf("errors.unknown_product_state %d\n", (int)MsiQueryProductStateW(L"{00000000-0000-0000-0000-000000000000}"));
    printf("errors.bad_product_state %d\n", (int)MsiQueryProductStateW(L"bogus"));
    printf("errors.configure_absent %u\n", MsiConfigureProductW(PRODUCT, INSTALLLEVEL_DEFAULT, INSTALLSTATE_ABSENT));
    swprintf(args, 256, L"/x %ls /qn", PRODUCT);
    msiexec("errors.msiexec_x_absent", args);
    msiexec("errors.msiexec_i_missing", L"/i missing.msi /qn");
    printf("END\n");
    snap_free(&s0);
    snap_free(&s1);
    return 0;
}
