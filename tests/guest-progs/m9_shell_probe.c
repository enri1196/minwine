// level: kernel32-only
// link: ntdll advapi32 ole32
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 22: an observation-only probe of known folders and the shell
// path helpers on native Windows. No verdict and no golden: every line is
// "observe <name> <value...>" and the program exits 0. HRESULTs are hex.
// Strings are printed in brackets, with the user's profile replaced by
// %P%, the probe's scratch directory by %T% and other units than
// printable ASCII as \uXXXX, so a line does not depend on the user name.
//
// Every shell32, shlwapi, kernelbase and API-set function is resolved at
// run time, so the probe also runs where one is missing (it prints
// "missing"). Families, each in its own thread, at most 60 s (regprobe.h):
// - exports: which DLL each function resolves to, and the forwarder text
//   of shlwapi's, shell32's and kernelbase's export entries;
// - registry: FolderDescriptions, User Shell Folders, Shell Folders and
//   ProfileList (native evidence for the folder table);
// - layout: the directories of the default profile, the user's profile,
//   Public and the Start menu, with their attributes and desktop.ini;
// - known: SHGetKnownFolderPath for every FOLDERID, with each flag, its
//   allocation's owner and size, the token forms and bad arguments;
//   SHGetKnownFolderIDList's ID list shape; SHGetKnownFolderItem's path;
// - csidl: SHGetFolderPathW/A, SHGetSpecialFolderPathW/A,
//   SHGetFolderLocation, SHGetSpecialFolderLocation for CSIDL 0 to 0x3f;
// - redirect: SHSetKnownFolderPath, the registry values it writes, and
//   what queries and KF_FLAG_CREATE do with a missing folder (restored);
// - env: whether the process environment changes the answers;
// - persist: a redirection and a creation in one process, read back by a
//   second process (the "existing profile" case);
// - pathw, patha: the shlwapi Path* helpers, exact outputs and writes;
// - pathcch: the PathCch* functions, buffer sizes and flags.
// "<exe> fixture" leaves out the families that dump machine state
// (registry, layout); "<exe> persist-set" and "persist-check" are the
// child processes of the persist family.

#include "regprobe.h"
#include <initguid.h>
#include <knownfolders.h>

#pragma clang diagnostic ignored "-Wunused-function"
#pragma clang diagnostic ignored "-Wcast-function-type-mismatch"
#pragma clang diagnostic ignored "-Wcast-function-type"

static int fixture_mode;

// ------------------------------------------------------------ modules and symbols

static HMODULE m_shell32, m_shlwapi, m_kernelbase, m_kernel32, m_pathset, m_shlset;

static FARPROC sym(HMODULE m, const char *n) {
    return m ? GetProcAddress(m, n) : 0;
}

#define SH(n) sym(m_shell32, n)
#define SW(n) sym(m_shlwapi, n)

typedef HRESULT(WINAPI *kfpath_fn)(const GUID *, DWORD, HANDLE, PWSTR *);
typedef HRESULT(WINAPI *kfidl_fn)(const GUID *, DWORD, HANDLE, void **);
typedef HRESULT(WINAPI *kfitem_fn)(const GUID *, DWORD, HANDLE, const GUID *, void **);
typedef HRESULT(WINAPI *kfset_fn)(const GUID *, DWORD, HANDLE, PCWSTR);
typedef HRESULT(WINAPI *fpathw_fn)(HWND, int, HANDLE, DWORD, LPWSTR);
typedef HRESULT(WINAPI *fpatha_fn)(HWND, int, HANDLE, DWORD, LPSTR);
typedef BOOL(WINAPI *spathw_fn)(HWND, LPWSTR, int, BOOL);
typedef BOOL(WINAPI *spatha_fn)(HWND, LPSTR, int, BOOL);
typedef HRESULT(WINAPI *floc_fn)(HWND, int, HANDLE, DWORD, void **);
typedef HRESULT(WINAPI *sloc_fn)(HWND, int, void **);
typedef BOOL(WINAPI *idlpath_fn)(const void *, LPWSTR);

// ------------------------------------------------------------ output

static WCHAR prof[MAX_PATH];   // %P%
static WCHAR scratch[MAX_PATH]; // %T%
static unsigned prof_n, scratch_n;

static WCHAR up(WCHAR c) {
    return (c >= 'a' && c <= 'z') ? (WCHAR)(c - 32) : c;
}

/// Does `s` start with root `r` (n units, case-insensitive) at a component boundary?
static int at_root(const WCHAR *s, const WCHAR *r, unsigned n) {
    if (n == 0)
        return 0;
    for (unsigned i = 0; i < n; i++)
        if (up(s[i]) != up(r[i]))
            return 0;
    return s[n] == 0 || s[n] == '\\';
}

/// `n` units of `s` in brackets, the roots replaced.
static void put_path_n(const WCHAR *s, unsigned n) {
    static const char d[] = "0123456789abcdef";
    out("[");
    unsigned i = 0;
    if (n >= scratch_n && at_root(s, scratch, scratch_n)) {
        out("%T%");
        i = scratch_n;
    } else if (n >= prof_n && at_root(s, prof, prof_n)) {
        out("%P%");
        i = prof_n;
    }
    for (; i < n; i++) {
        WCHAR c = s[i];
        if (c >= 0x20 && c < 0x7f) {
            char ch = (char)c;
            out_n(&ch, 1);
        } else {
            char t[6] = {'\\', 'u', d[(c >> 12) & 15], d[(c >> 8) & 15], d[(c >> 4) & 15], d[c & 15]};
            out_n(t, 6);
        }
    }
    out("]");
}

static void put_path(const WCHAR *s) {
    if (!s) {
        out("null");
        return;
    }
    put_path_n(s, wlen(s));
}

static void put_astr(const char *s) {
    static const char d[] = "0123456789abcdef";
    if (!s) {
        out("null");
        return;
    }
    out("[");
    for (unsigned i = 0; s[i]; i++) {
        unsigned char c = (unsigned char)s[i];
        if (c >= 0x20 && c < 0x7f) {
            out_n((const char *)&c, 1);
        } else {
            char t[4] = {'\\', 'x', d[c >> 4], d[c & 15]};
            out_n(t, 4);
        }
    }
    out("]");
}

static void obs_s(const char *a, const char *b, const char *v) {
    head(a, b);
    out(v);
    out("\n");
}

static void obs_path(const char *a, const char *b, const WCHAR *s) {
    head(a, b);
    put_path(s);
    out("\n");
}

static void sp(void) {
    out(" ");
}

static WCHAR *wcpy(WCHAR *d, const WCHAR *s) {
    while ((*d = *s))
        d++, s++;
    return d;
}

static int weq(const WCHAR *a, const WCHAR *b) {
    while (*a && up(*a) == up(*b))
        a++, b++;
    return up(*a) == up(*b);
}

static unsigned slen(const char *s) {
    unsigned n = 0;
    while (s[n])
        n++;
    return n;
}

static void acpy(char *d, const char *s) {
    while ((*d++ = *s++))
        ;
}

/// ASCII `s` widened into `d`.
static void widen(WCHAR *d, const char *s) {
    while ((*d++ = (unsigned char)*s++))
        ;
}

static void name2(char *d, const char *a, const char *b) {
    while (*a)
        *d++ = *a++;
    *d++ = '-';
    while (*b)
        *d++ = *b++;
    *d = 0;
}

// ------------------------------------------------------------ the module of an address

static void put_module_of(const void *p) {
    HMODULE m = 0;
    if (!p) {
        out("missing");
        return;
    }
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                            (LPCWSTR)p, &m)) {
        out("unknown");
        return;
    }
    WCHAR n[MAX_PATH];
    DWORD k = GetModuleFileNameW(m, n, MAX_PATH);
    unsigned s = k;
    while (s && n[s - 1] != '\\')
        s--;
    for (unsigned i = s; i < k; i++) {
        char c = (char)(n[i] >= 'A' && n[i] <= 'Z' ? n[i] + 32 : n[i]);
        out_n(&c, 1);
    }
}

/// The forwarder text of export `name` of module `m`, or "code" for an
/// exported function, "absent" for no such export.
static void put_export_kind(HMODULE m, const char *name) {
    if (!m) {
        out("nomodule");
        return;
    }
    unsigned char *b = (unsigned char *)m;
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(b + ((IMAGE_DOS_HEADER *)b)->e_lfanew);
    IMAGE_DATA_DIRECTORY dd = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
    if (!dd.VirtualAddress) {
        out("absent");
        return;
    }
    IMAGE_EXPORT_DIRECTORY *ed = (IMAGE_EXPORT_DIRECTORY *)(b + dd.VirtualAddress);
    DWORD *names = (DWORD *)(b + ed->AddressOfNames);
    WORD *ords = (WORD *)(b + ed->AddressOfNameOrdinals);
    DWORD *funcs = (DWORD *)(b + ed->AddressOfFunctions);
    for (DWORD i = 0; i < ed->NumberOfNames; i++) {
        const char *n = (const char *)(b + names[i]);
        if (!same(n, name))
            continue;
        DWORD rva = funcs[ords[i]];
        if (rva >= dd.VirtualAddress && rva < dd.VirtualAddress + dd.Size) {
            out("fwd=");
            out((const char *)(b + rva));
        } else {
            out("code ord=");
            dec(ords[i] + ed->Base);
        }
        return;
    }
    out("absent");
}

// ------------------------------------------------------------ the names

static const char *SHELL32_NAMES[] = {
    "SHGetKnownFolderPath",  "SHGetKnownFolderIDList", "SHGetKnownFolderItem",    "SHSetKnownFolderPath",
    "SHGetFolderPathA",      "SHGetFolderPathW",       "SHGetFolderLocation",     "SHGetSpecialFolderPathA",
    "SHGetSpecialFolderPathW", "SHGetSpecialFolderLocation", "SHGetPathFromIDListW", "SHGetPathFromIDListA",
    "SHGetPathFromIDListEx", "ILFree",                 "ILGetSize",               "SHGetMalloc",
    "SHGetFolderPathAndSubDirW", "SHCreateDirectoryExW", "SHFree",                "SHAlloc",
    "SHGetFolderPathEx",     "SHGetUserProfileDirectory", 0,
};

static const char *PATH_NAMES[] = {
    "PathAddBackslashA",   "PathAddBackslashW",    "PathAddExtensionA",    "PathAddExtensionW",
    "PathAppendA",         "PathAppendW",          "PathCanonicalizeA",    "PathCanonicalizeW",
    "PathCombineA",        "PathCombineW",         "PathFileExistsA",      "PathFileExistsW",
    "PathFindExtensionA",  "PathFindExtensionW",   "PathFindFileNameA",    "PathFindFileNameW",
    "PathGetDriveNumberA", "PathGetDriveNumberW",  "PathIsDirectoryA",     "PathIsDirectoryW",
    "PathIsRelativeA",     "PathIsRelativeW",      "PathIsRootA",          "PathIsRootW",
    "PathIsUNCA",          "PathIsUNCW",           "PathQuoteSpacesA",     "PathQuoteSpacesW",
    "PathRemoveBackslashA", "PathRemoveBackslashW", "PathRemoveExtensionA", "PathRemoveExtensionW",
    "PathRemoveFileSpecA", "PathRemoveFileSpecW",  "PathRenameExtensionA", "PathRenameExtensionW",
    "PathSkipRootA",       "PathSkipRootW",        "PathStripToRootA",     "PathStripToRootW",
    "PathUnquoteSpacesA",  "PathUnquoteSpacesW",   "PathStripPathW",       "PathMatchSpecW",
    "PathIsNetworkPathW",  "PathCompactPathExW",   "PathCreateFromUrlW",   "SHLoadIndirectString",
    0,
};

static const char *PATHCCH_NAMES[] = {
    "PathCchAddBackslash",    "PathCchAddBackslashEx",    "PathCchAddExtension", "PathCchAppend",
    "PathCchAppendEx",        "PathCchCanonicalize",      "PathCchCanonicalizeEx", "PathCchCombine",
    "PathCchCombineEx",       "PathCchFindExtension",     "PathCchIsRoot",       "PathCchRemoveBackslash",
    "PathCchRemoveBackslashEx", "PathCchRemoveExtension", "PathCchRemoveFileSpec", "PathCchRenameExtension",
    "PathCchSkipRoot",        "PathCchStripPrefix",       "PathCchStripToRoot",  "PathAllocCombine",
    "PathAllocCanonicalize",  0,
};

static void export_line(const char *fam, const char *name, HMODULE m) {
    char n[96];
    name2(n, fam, name);
    head(n, "");
    put_module_of(sym(m, name));
    sp();
    put_export_kind(m, name);
    out("\n");
}

static void family_exports(void) {
    for (unsigned i = 0; SHELL32_NAMES[i]; i++)
        export_line("shell32", SHELL32_NAMES[i], m_shell32);
    for (unsigned i = 0; PATH_NAMES[i]; i++) {
        export_line("shlwapi", PATH_NAMES[i], m_shlwapi);
        export_line("kernelbase", PATH_NAMES[i], m_kernelbase);
        export_line("kernel32", PATH_NAMES[i], m_kernel32);
        export_line("apiset-shlwapi", PATH_NAMES[i], m_shlset);
    }
    for (unsigned i = 0; PATHCCH_NAMES[i]; i++) {
        export_line("kernelbase", PATHCCH_NAMES[i], m_kernelbase);
        export_line("apiset-path", PATHCCH_NAMES[i], m_pathset);
        export_line("shlwapi", PATHCCH_NAMES[i], m_shlwapi);
    }
}

// ------------------------------------------------------------ registry dumps

/// Every value of `k`: name type [data] (strings as text, else hex).
static void dump_values(const char *a, const char *b, HKEY k) {
    for (DWORD i = 0;; i++) {
        DWORD n = 512, t = 0, sz = sizeof big;
        LONG r = RegEnumValueW(k, i, wbuf, &n, 0, &t, big, &sz);
        if (r != 0)
            break;
        char nm[160];
        name2(nm, a, b);
        head(nm, "");
        out("[");
        put_name(wbuf, n);
        out("] ");
        dec(t);
        sp();
        if (t == REG_SZ || t == REG_EXPAND_SZ) {
            unsigned u = sz / 2;
            while (u && ((WCHAR *)big)[u - 1] == 0)
                u--;
            put_path_n((WCHAR *)big, u);
        } else {
            put_bytes(big, sz);
        }
        out("\n");
    }
}

static void dump_key(const char *a, HKEY root, const WCHAR *path) {
    HKEY k = 0;
    LONG r = RegOpenKeyExW(root, path, 0, KEY_READ, &k);
    if (r != 0) {
        obs(a, "open", r);
        return;
    }
    dump_values(a, "", k);
    RegCloseKey(k);
}

static void family_registry(void) {
    const WCHAR *fd = L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\FolderDescriptions";
    HKEY k = 0;
    if (RegOpenKeyExW(HKEY_LOCAL_MACHINE, fd, 0, KEY_READ, &k) == 0) {
        for (DWORD i = 0;; i++) {
            WCHAR sub[128];
            DWORD n = 128;
            if (RegEnumKeyExW(k, i, sub, &n, 0, 0, 0, 0) != 0)
                break;
            HKEY s = 0;
            if (RegOpenKeyExW(k, sub, 0, KEY_READ, &s) != 0)
                continue;
            char tag[96] = "fd-";
            for (unsigned j = 0; j < n && j < 80; j++)
                tag[3 + j] = (char)sub[j];
            tag[3 + (n < 80 ? n : 80)] = 0;
            dump_values(tag, "", s);
            RegCloseKey(s);
        }
        RegCloseKey(k);
    }
    dump_key("hkcu-usf", HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders");
    dump_key("hkcu-sf", HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Shell Folders");
    dump_key("hklm-usf", HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders");
    dump_key("hklm-sf", HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Shell Folders");
    dump_key("profilelist", HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\ProfileList");
    dump_key("hku-default-usf", HKEY_USERS,
             L".DEFAULT\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders");
}

// ------------------------------------------------------------ layout

static void tree(const char *tag, WCHAR *path, unsigned n, int depth) {
    WIN32_FIND_DATAW fdw;
    wcpy(path + n, L"\\*");
    HANDLE h = FindFirstFileW(path, &fdw);
    path[n] = 0;
    if (h == INVALID_HANDLE_VALUE)
        return;
    do {
        if (fdw.cFileName[0] == '.' && (!fdw.cFileName[1] || (fdw.cFileName[1] == '.' && !fdw.cFileName[2])))
            continue;
        int dir = (fdw.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0;
        if (!dir && !weq(fdw.cFileName, L"desktop.ini"))
            continue;
        path[n] = '\\';
        WCHAR *e = wcpy(path + n + 1, fdw.cFileName);
        unsigned m = (unsigned)(e - path);
        head(tag, "");
        put_path_n(path, m);
        out(dir ? " dir " : " file ");
        hex(fdw.dwFileAttributes & (FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM |
                                    FILE_ATTRIBUTE_REPARSE_POINT));
        out("\n");
        if (dir && depth > 1 && !(fdw.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT))
            tree(tag, path, m, depth - 1);
        path[n] = 0;
    } while (FindNextFileW(h, &fdw));
    FindClose(h);
}

static void walk(const char *tag, const WCHAR *root, int depth) {
    static WCHAR p[4096];
    unsigned n = (unsigned)(wcpy(p, root) - p);
    tree(tag, p, n, depth);
}

static void family_layout(void) {
    walk("layout-default", L"C:\\Users\\Default", 3);
    walk("layout-profile", prof, 2);
    walk("layout-public", L"C:\\Users\\Public", 2);
    walk("layout-programdata", L"C:\\ProgramData\\Microsoft\\Windows\\Start Menu", 2);
    walk("layout-users", L"C:\\Users", 1);
    walk("layout-root", L"C:", 1);
}

// ------------------------------------------------------------ known folders

#define KF(n) {#n, &FOLDERID_##n}
static const struct {
    const char *name;
    const GUID *id;
} KFS[] = {
    KF(AccountPictures), KF(AddNewPrograms), KF(AdminTools), KF(AllAppMods), KF(AppCaptures), KF(AppDataDesktop),
    KF(AppDataDocuments), KF(AppDataFavorites), KF(AppDataProgramData), KF(AppsFolder), KF(ApplicationShortcuts),
    KF(AppUpdates), KF(CameraRoll), KF(CameraRollLibrary), KF(CDBurning), KF(ChangeRemovePrograms),
    KF(CommonAdminTools), KF(CommonOEMLinks), KF(CommonPrograms), KF(CommonStartMenu), KF(CommonStartMenuPlaces),
    KF(CommonStartup), KF(CommonTemplates), KF(ComputerFolder), KF(ConflictFolder), KF(ConnectionsFolder),
    KF(Contacts), KF(ControlPanelFolder), KF(Cookies), KF(CurrentAppMods), KF(Desktop), KF(DevelopmentFiles),
    KF(Device), KF(DeviceMetadataStore), KF(Documents), KF(DocumentsLibrary), KF(Downloads), KF(Favorites),
    KF(Fonts), KF(Games), KF(GameTasks), KF(History), KF(HomeGroup), KF(HomeGroupCurrentUser),
    KF(ImplicitAppShortcuts), KF(InternetCache), KF(InternetFolder), KF(Libraries), KF(Links), KF(LocalAppData),
    KF(LocalAppDataLow), KF(LocalDocuments), KF(LocalDownloads), KF(LocalizedResourcesDir), KF(LocalMusic),
    KF(LocalPictures), KF(LocalStorage), KF(LocalVideos), KF(Music), KF(MusicLibrary), KF(NetHood),
    KF(NetworkFolder), KF(Objects3D), KF(OneDrive), KF(OriginalImages), KF(PhotoAlbums), KF(Pictures),
    KF(PicturesLibrary), KF(Playlists), KF(PrintHood), KF(PrintersFolder), KF(Profile), KF(ProgramData),
    KF(ProgramFiles), KF(ProgramFilesX64), KF(ProgramFilesX86), KF(ProgramFilesCommon), KF(ProgramFilesCommonX64),
    KF(ProgramFilesCommonX86), KF(Programs), KF(Public), KF(PublicDesktop), KF(PublicDocuments),
    KF(PublicDownloads), KF(PublicGameTasks), KF(PublicLibraries), KF(PublicMusic), KF(PublicPictures),
    KF(PublicRingtones), KF(PublicUserTiles), KF(PublicVideos), KF(QuickLaunch), KF(Recent), KF(RecordedCalls),
    KF(RecordedTVLibrary), KF(RecycleBinFolder), KF(ResourceDir), KF(RetailDemo), KF(Ringtones),
    KF(RoamingAppData), KF(RoamingTiles), KF(RoamedTileImages), KF(SampleMusic), KF(SamplePictures),
    KF(SamplePlaylists), KF(SampleVideos), KF(SavedGames), KF(SavedPictures), KF(SavedPicturesLibrary),
    KF(SavedSearches), KF(Screenshots), KF(SEARCH_MAPI), KF(SEARCH_CSC), KF(SearchHistory), KF(SearchHome),
    KF(SearchTemplates), KF(SendTo), KF(SidebarDefaultParts), KF(SidebarParts), KF(SkyDrive),
    KF(SkyDriveCameraRoll), KF(SkyDriveDocuments), KF(SkyDriveMusic), KF(SkyDrivePictures), KF(StartMenu),
    KF(StartMenuAllPrograms), KF(Startup), KF(SyncManagerFolder), KF(SyncResultsFolder), KF(SyncSetupFolder),
    KF(System), KF(SystemX86), KF(Templates), KF(UserPinned), KF(UserProfiles), KF(UserProgramFiles),
    KF(UserProgramFilesCommon), KF(UsersFiles), KF(UsersLibraries), KF(Videos), KF(VideosLibrary), KF(Windows),
};
#define NKF (sizeof KFS / sizeof KFS[0])

// KF_FLAG_*
#define KFF_SIMPLE_IDLIST 0x00000100
#define KFF_NOT_PARENT_RELATIVE 0x00000200
#define KFF_DEFAULT_PATH 0x00000400
#define KFF_INIT 0x00000800
#define KFF_NO_ALIAS 0x00001000
#define KFF_DONT_UNEXPAND 0x00002000
#define KFF_DONT_VERIFY 0x00004000
#define KFF_CREATE 0x00008000
#define KFF_NO_APPCONTAINER_REDIRECTION 0x00010000
#define KFF_ALIAS_ONLY 0x80000000

static IMalloc *malloc_;

/// One SHGetKnownFolderPath call: hr, path and the allocation's facts.
static void kf_call(const char *a, const char *b, const GUID *id, DWORD flags, HANDLE tok) {
    kfpath_fn f = (kfpath_fn)SH("SHGetKnownFolderPath");
    head(a, b);
    if (!f) {
        out("missing\n");
        return;
    }
    PWSTR p = (PWSTR)(ULONG_PTR)0x1234;
    HRESULT hr = f(id, flags, tok, &p);
    hex((unsigned)hr);
    sp();
    if (p == (PWSTR)(ULONG_PTR)0x1234) {
        out("untouched");
    } else if (!p) {
        out("null");
    } else {
        put_path(p);
        if (malloc_) {
            SIZE_T sz = malloc_->lpVtbl->GetSize(malloc_, p);
            int did = malloc_->lpVtbl->DidAlloc(malloc_, p);
            out(" alloc-extra=");
            dec((long long)sz - 2 * ((long long)wlen(p) + 1));
            out(" didalloc=");
            dec(did);
        }
        CoTaskMemFree(p);
    }
    out("\n");
}

/// An ID list's shape: items, each "cb:type", and the terminator.
static void put_idl(const void *pidl) {
    const unsigned char *p = (const unsigned char *)pidl;
    unsigned items = 0, total = 0;
    out("items:");
    for (;;) {
        USHORT cb = *(const USHORT *)(p + total);
        if (cb == 0)
            break;
        out(" ");
        dec(cb);
        out(":");
        hex(cb > 2 ? p[total + 2] : 0);
        total += cb;
        if (++items > 64)
            break;
    }
    out(" size=");
    dec(total + 2);
}

static void idl_call(const char *a, const char *b, const GUID *id, DWORD flags) {
    kfidl_fn f = (kfidl_fn)SH("SHGetKnownFolderIDList");
    idlpath_fn g = (idlpath_fn)SH("SHGetPathFromIDListW");
    head(a, b);
    if (!f) {
        out("missing\n");
        return;
    }
    void *pidl = (void *)(ULONG_PTR)0x1234;
    HRESULT hr = f(id, flags, 0, &pidl);
    hex((unsigned)hr);
    sp();
    if (pidl == (void *)(ULONG_PTR)0x1234) {
        out("untouched");
    } else if (!pidl) {
        out("null");
    } else {
        put_idl(pidl);
        if (g) {
            WCHAR w[MAX_PATH];
            w[0] = 0x55;
            BOOL ok = g(pidl, w);
            out(" path=");
            dec(ok);
            sp();
            put_path(ok ? w : (w[0] == 0 ? L"" : L"?"));
        }
        if (malloc_) {
            out(" didalloc=");
            dec(malloc_->lpVtbl->DidAlloc(malloc_, pidl));
        }
        CoTaskMemFree(pidl);
    }
    out("\n");
}

static const GUID IID_IShellItem_ = {0x43826d1e, 0xe718, 0x42ee, {0xbc, 0x55, 0xa1, 0xe2, 0x61, 0xc3, 0x7b, 0xfe}};
static const GUID IID_IUnknown_ = {0, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};

static void item_call(const char *a, const char *b, const GUID *id, DWORD flags) {
    kfitem_fn f = (kfitem_fn)SH("SHGetKnownFolderItem");
    head(a, b);
    if (!f) {
        out("missing\n");
        return;
    }
    void *o = (void *)(ULONG_PTR)0x1234;
    HRESULT hr = f(id, flags, 0, &IID_IShellItem_, &o);
    hex((unsigned)hr);
    sp();
    if (o == (void *)(ULONG_PTR)0x1234) {
        out("untouched");
    } else if (!o) {
        out("null");
    } else {
        void **vt = *(void ***)o;
        // IShellItem::GetDisplayName(SIGDN_FILESYSPATH = 0x80058000)
        PWSTR s = 0;
        HRESULT h2 = ((HRESULT(WINAPI *)(void *, DWORD, PWSTR *))vt[5])(o, 0x80058000, &s);
        out("fspath=");
        hex((unsigned)h2);
        sp();
        put_path(s);
        if (s)
            CoTaskMemFree(s);
        ((ULONG(WINAPI *)(void *))vt[2])(o);
    }
    out("\n");
}

static const GUID BOGUS_ID = {0x12345678, 0x1234, 0x5678, {1, 2, 3, 4, 5, 6, 7, 8}};

static void family_known(void) {
    for (unsigned i = 0; i < NKF; i++) {
        const char *n = KFS[i].name;
        const GUID *id = KFS[i].id;
        kf_call("kf", n, id, 0, 0);
        kf_call("kf-dontverify", n, id, KFF_DONT_VERIFY, 0);
        kf_call("kf-default", n, id, KFF_DEFAULT_PATH | KFF_DONT_VERIFY, 0);
        kf_call("kf-noalias", n, id, KFF_NO_ALIAS | KFF_DONT_VERIFY, 0);
        kf_call("kf-dontunexpand", n, id, KFF_DONT_UNEXPAND | KFF_DONT_VERIFY, 0);
        kf_call("kf-notparent", n, id, KFF_NOT_PARENT_RELATIVE | KFF_DONT_VERIFY, 0);
        kf_call("kf-defaultuser", n, id, KFF_DONT_VERIFY, (HANDLE)(LONG_PTR)-1);
        idl_call("kf-idlist", n, id, 0);
        item_call("kf-item", n, id, 0);
    }
    // Every documented flag, one at a time, and undefined bits.
    static const DWORD FL[] = {KFF_SIMPLE_IDLIST, KFF_INIT, KFF_CREATE, KFF_NO_APPCONTAINER_REDIRECTION,
                               KFF_ALIAS_ONLY, 0x1, 0x10, 0x80, 0x00020000, 0x00100000, 0x40000000};
    for (unsigned i = 0; i < sizeof FL / sizeof FL[0]; i++) {
        char t[16] = "flag-";
        char *e = t + 5;
        static const char d[] = "0123456789abcdef";
        for (int s = 28; s >= 0; s -= 4)
            *e++ = d[(FL[i] >> s) & 15];
        *e = 0;
        kf_call("kf-roaming", t, &FOLDERID_RoamingAppData, FL[i], 0);
        kf_call("kf-computer", t, &FOLDERID_ComputerFolder, FL[i], 0);
    }
    kf_call("kf-bogus", "", &BOGUS_ID, 0, 0);
    kf_call("kf-bogus", "dontverify", &BOGUS_ID, KFF_DONT_VERIFY, 0);
    kf_call("kf-badtoken", "", &FOLDERID_RoamingAppData, 0, (HANDLE)(ULONG_PTR)0x1230);
    kf_call("kf-badtoken", "common", &FOLDERID_ProgramData, 0, (HANDLE)(ULONG_PTR)0x1230);
    HANDLE tok = 0;
    typedef BOOL(WINAPI * opt_fn)(HANDLE, DWORD, HANDLE *);
    opt_fn opt = (opt_fn)sym(GetModuleHandleW(L"advapi32.dll"), "OpenProcessToken");
    if (!opt) {
        obs_s("kf-owntoken", "", "missing");
    } else if (opt(GetCurrentProcess(), TOKEN_QUERY | TOKEN_IMPERSONATE | TOKEN_DUPLICATE, &tok)) {
        kf_call("kf-owntoken", "", &FOLDERID_RoamingAppData, 0, tok);
        CloseHandle(tok);
    } else {
        obs("kf-owntoken", "open", GetLastError());
    }
    kfpath_fn f = (kfpath_fn)SH("SHGetKnownFolderPath");
    if (f) {
        __try {
            obs_hex("kf-null-out", "", (unsigned)f(&FOLDERID_RoamingAppData, 0, 0, 0));
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("kf-null-out", "exception", GetExceptionCode());
        }
        __try {
            PWSTR p = (PWSTR)(ULONG_PTR)0x1234;
            HRESULT hr = f(0, 0, 0, &p);
            head("kf-null-id", "");
            hex((unsigned)hr);
            out(p == 0 ? " null\n" : " set\n");
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("kf-null-id", "exception", GetExceptionCode());
        }
        // Ownership: the string is the caller's: CoTaskMemRealloc grows it.
        PWSTR p = 0;
        if (f(&FOLDERID_RoamingAppData, 0, 0, &p) == 0 && p) {
            PWSTR q = (PWSTR)CoTaskMemRealloc(p, 4096);
            obs("kf-owner-realloc", "", q != 0);
            CoTaskMemFree(q ? q : p);
        }
        // Two calls return two allocations.
        PWSTR p1 = 0, p2 = 0;
        f(&FOLDERID_RoamingAppData, 0, 0, &p1);
        f(&FOLDERID_RoamingAppData, 0, 0, &p2);
        obs("kf-two-allocations", "", p1 && p2 && p1 != p2);
        CoTaskMemFree(p1);
        CoTaskMemFree(p2);
    }
    kfidl_fn g = (kfidl_fn)SH("SHGetKnownFolderIDList");
    if (g) {
        __try {
            obs_hex("kf-idlist-null-out", "", (unsigned)g(&FOLDERID_RoamingAppData, 0, 0, 0));
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("kf-idlist-null-out", "exception", GetExceptionCode());
        }
    }
    idl_call("kf-idlist-bogus", "", &BOGUS_ID, 0);
    item_call("kf-item-bogus", "", &BOGUS_ID, 0);
    kfitem_fn h = (kfitem_fn)SH("SHGetKnownFolderItem");
    if (h) {
        void *o = (void *)(ULONG_PTR)0x1234;
        HRESULT hr = h(&FOLDERID_RoamingAppData, 0, 0, &IID_IUnknown_, &o);
        head("kf-item-iunknown", "");
        hex((unsigned)hr);
        out(o && o != (void *)(ULONG_PTR)0x1234 ? " object\n" : " none\n");
        if (hr == 0 && o)
            ((ULONG(WINAPI *)(void *))(*(void ***)o)[2])(o);
        o = (void *)(ULONG_PTR)0x1234;
        hr = h(&FOLDERID_RoamingAppData, 0, 0, &BOGUS_ID, &o);
        head("kf-item-bogus-iid", "");
        hex((unsigned)hr);
        out(o == 0 ? " null\n" : o == (void *)(ULONG_PTR)0x1234 ? " untouched\n" : " set\n");
    }
}

// ------------------------------------------------------------ CSIDL

static void csidl_name(char *t, const char *p, int c) {
    static const char d[] = "0123456789abcdef";
    acpy(t, p);
    t += slen(t);
    *t++ = '-';
    *t++ = d[(c >> 12) & 15];
    *t++ = d[(c >> 8) & 15];
    *t++ = d[(c >> 4) & 15];
    *t++ = d[c & 15];
    *t = 0;
}

static void csidl_w(int c, DWORD type, const char *tag) {
    fpathw_fn f = (fpathw_fn)SH("SHGetFolderPathW");
    char t[48];
    csidl_name(t, tag, c);
    head(t, "");
    if (!f) {
        out("missing\n");
        return;
    }
    WCHAR w[MAX_PATH + 8];
    for (unsigned i = 0; i < MAX_PATH + 8; i++)
        w[i] = 0x5555;
    HRESULT hr = f(0, c, 0, type, w);
    hex((unsigned)hr);
    sp();
    unsigned n = 0;
    while (n < MAX_PATH + 8 && w[n] != 0 && w[n] != 0x5555)
        n++;
    if (n == 0 && w[0] == 0x5555)
        out("untouched");
    else if (n < MAX_PATH + 8 && w[n] == 0)
        put_path_n(w, n);
    else
        out("unterminated");
    unsigned dirty = 0;
    for (unsigned i = n + 1; i < MAX_PATH + 8; i++)
        if (w[i] != 0x5555)
            dirty = i + 1 - (n + 1);
    out(" tail=");
    dec(dirty);
    out("\n");
}

static void family_csidl(void) {
    for (int c = 0; c < 0x40; c++) {
        csidl_w(c, 0, "csidl");
        csidl_w(c, 1, "csidl-default");
        csidl_w(c | 0x4000, 0, "csidl-dontverify");
        csidl_w(c | 0x2000, 0, "csidl-nounexpand");
        csidl_w(c | 0x1000, 0, "csidl-noalias");
        // SHGetFolderPathA
        fpatha_fn fa = (fpatha_fn)SH("SHGetFolderPathA");
        char t[48];
        csidl_name(t, "csidl-a", c);
        head(t, "");
        if (fa) {
            char a[MAX_PATH + 8];
            fill(a, sizeof a, 0x55);
            HRESULT hr = fa(0, c, 0, 0, a);
            hex((unsigned)hr);
            sp();
            if ((unsigned char)a[0] == 0x55)
                out("untouched");
            else
                put_astr(a);
        } else {
            out("missing");
        }
        out("\n");
        // SHGetSpecialFolderPathW/A (fCreate FALSE)
        spathw_fn sw = (spathw_fn)SH("SHGetSpecialFolderPathW");
        csidl_name(t, "csidl-special", c);
        head(t, "");
        if (sw) {
            WCHAR w[MAX_PATH];
            w[0] = 0x5555;
            SetLastError(0xbeef);
            BOOL ok = sw(0, w, c, FALSE);
            dec(ok);
            out(" err=");
            dec(GetLastError());
            sp();
            if (w[0] == 0x5555)
                out("untouched");
            else
                put_path(w);
        } else {
            out("missing");
        }
        out("\n");
        spatha_fn sa = (spatha_fn)SH("SHGetSpecialFolderPathA");
        csidl_name(t, "csidl-special-a", c);
        head(t, "");
        if (sa) {
            char a[MAX_PATH];
            a[0] = 0x55;
            BOOL ok = sa(0, a, c, FALSE);
            dec(ok);
            sp();
            if (a[0] == 0x55)
                out("untouched");
            else
                put_astr(a);
        } else {
            out("missing");
        }
        out("\n");
        // ID lists
        floc_fn fl = (floc_fn)SH("SHGetFolderLocation");
        csidl_name(t, "csidl-location", c);
        head(t, "");
        if (fl) {
            void *pidl = (void *)(ULONG_PTR)0x1234;
            HRESULT hr = fl(0, c, 0, 0, &pidl);
            hex((unsigned)hr);
            sp();
            if (pidl == (void *)(ULONG_PTR)0x1234)
                out("untouched");
            else if (!pidl)
                out("null");
            else {
                put_idl(pidl);
                CoTaskMemFree(pidl);
            }
        } else {
            out("missing");
        }
        out("\n");
        sloc_fn sl = (sloc_fn)SH("SHGetSpecialFolderLocation");
        csidl_name(t, "csidl-speciallocation", c);
        head(t, "");
        if (sl) {
            void *pidl = (void *)(ULONG_PTR)0x1234;
            HRESULT hr = sl(0, c, &pidl);
            hex((unsigned)hr);
            sp();
            if (pidl == (void *)(ULONG_PTR)0x1234)
                out("untouched");
            else if (!pidl)
                out("null");
            else {
                put_idl(pidl);
                CoTaskMemFree(pidl);
            }
        } else {
            out("missing");
        }
        out("\n");
    }
    fpathw_fn f = (fpathw_fn)SH("SHGetFolderPathW");
    if (f) {
        WCHAR w[MAX_PATH];
        obs_hex("csidl-type-2", "", (unsigned)f(0, 0x1a, 0, 2, w));
        obs_hex("csidl-type-ff", "", (unsigned)f(0, 0x1a, 0, 0xff, w));
        obs_hex("csidl-badtoken", "", (unsigned)f(0, 0x1a, (HANDLE)(ULONG_PTR)0x1230, 0, w));
        w[0] = 0x5555;
        HRESULT hr = f(0, 0x1a, (HANDLE)(LONG_PTR)-1, 0, w);
        head("csidl-defaultuser", "");
        hex((unsigned)hr);
        sp();
        put_path(w[0] == 0x5555 ? L"untouched" : w);
        out("\n");
        __try {
            obs_hex("csidl-null-out", "", (unsigned)f(0, 0x1a, 0, 0, 0));
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("csidl-null-out", "exception", GetExceptionCode());
        }
        obs_hex("csidl-hwnd", "", (unsigned)f((HWND)(ULONG_PTR)0x1234, 0x1a, 0, 0, w));
        obs_hex("csidl-create-flag-on-virtual", "", (unsigned)f(0, 0x8000 | 0x11, 0, 0, w));
        obs_hex("csidl-flag-per-user-init", "", (unsigned)f(0, 0x0800 | 0x1a, 0, 0, w));
        obs_hex("csidl-0x7f", "", (unsigned)f(0, 0x7f, 0, 0, w));
        obs_hex("csidl-0xff", "", (unsigned)f(0, 0xff, 0, 0, w));
        obs_hex("csidl-negative", "", (unsigned)f(0, -1, 0, 0, w));
    }
}

// ------------------------------------------------------------ redirect and creation

static const WCHAR *USF = L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders";
static const WCHAR *SF = L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Shell Folders";

static void reg_value(const char *a, const char *b, const WCHAR *key, const WCHAR *name) {
    HKEY k = 0;
    head(a, b);
    LONG r = RegOpenKeyExW(HKEY_CURRENT_USER, key, 0, KEY_READ, &k);
    if (r != 0) {
        out("open=");
        dec(r);
        out("\n");
        return;
    }
    DWORD t = 0, sz = sizeof big;
    r = RegQueryValueExW(k, name, 0, &t, big, &sz);
    RegCloseKey(k);
    dec(r);
    if (r == 0) {
        out(" type=");
        dec(t);
        sp();
        unsigned u = sz / 2;
        while (u && ((WCHAR *)big)[u - 1] == 0)
            u--;
        put_path_n((WCHAR *)big, u);
    }
    out("\n");
}

static void attrs(const char *a, const char *b, const WCHAR *p) {
    head(a, b);
    DWORD x = GetFileAttributesW(p);
    if (x == INVALID_FILE_ATTRIBUTES) {
        out("none err=");
        dec(GetLastError());
    } else {
        hex(x & 0xffff);
    }
    out("\n");
}

static void desktop_ini(const char *a, const char *b, const WCHAR *dir) {
    WCHAR p[MAX_PATH];
    wcpy(wcpy(p, dir), L"\\desktop.ini");
    head(a, b);
    HANDLE h = CreateFileW(p, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if (h == INVALID_HANDLE_VALUE) {
        out("none\n");
        return;
    }
    DWORD n = 0;
    ReadFile(h, big, sizeof big, &n, 0);
    CloseHandle(h);
    out("attrs=");
    hex(GetFileAttributesW(p) & 0xffff);
    out(" size=");
    dec(n);
    out(" fnv=");
    hex(fnv(big, n));
    out("\n");
}

static void rmtree(WCHAR *path) {
    WIN32_FIND_DATAW fdw;
    unsigned n = wlen(path);
    wcpy(path + n, L"\\*");
    HANDLE h = FindFirstFileW(path, &fdw);
    path[n] = 0;
    if (h != INVALID_HANDLE_VALUE) {
        do {
            if (fdw.cFileName[0] == '.' && (!fdw.cFileName[1] || (fdw.cFileName[1] == '.' && !fdw.cFileName[2])))
                continue;
            path[n] = '\\';
            wcpy(path + n + 1, fdw.cFileName);
            SetFileAttributesW(path, FILE_ATTRIBUTE_NORMAL);
            if (fdw.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY)
                rmtree(path);
            else
                DeleteFileW(path);
            path[n] = 0;
        } while (FindNextFileW(h, &fdw));
        FindClose(h);
    }
    SetFileAttributesW(path, FILE_ATTRIBUTE_NORMAL);
    RemoveDirectoryW(path);
}

static HRESULT kf_set(const GUID *id, DWORD flags, const WCHAR *p) {
    kfset_fn f = (kfset_fn)SH("SHSetKnownFolderPath");
    return f ? f(id, flags, 0, p) : (HRESULT)0xdead0001;
}

static void family_redirect(void) {
    static WCHAR music_default[MAX_PATH];
    music_default[0] = 0;
    kfpath_fn f = (kfpath_fn)SH("SHGetKnownFolderPath");
    if (!f || !SH("SHSetKnownFolderPath")) {
        obs_s("redirect", "", "missing");
        return;
    }
    PWSTR p = 0;
    if (f(&FOLDERID_Music, KFF_DONT_VERIFY, 0, &p) == 0) {
        wcpy(music_default, p);
        CoTaskMemFree(p);
    }
    obs_path("redirect-music-before", "", music_default);
    reg_value("redirect-usf-before", "", USF, L"My Music");
    reg_value("redirect-sf-before", "", SF, L"My Music");
    WCHAR target[MAX_PATH];
    wcpy(wcpy(target, scratch), L"\\music");
    obs_hex("redirect-set", "", (unsigned)kf_set(&FOLDERID_Music, 0, target));
    reg_value("redirect-usf-after", "", USF, L"My Music");
    reg_value("redirect-sf-after", "", SF, L"My Music");
    attrs("redirect-target-after-set", "", target);
    kf_call("redirect-get", "", &FOLDERID_Music, 0, 0);
    kf_call("redirect-get", "dontverify", &FOLDERID_Music, KFF_DONT_VERIFY, 0);
    kf_call("redirect-get", "default", &FOLDERID_Music, KFF_DEFAULT_PATH | KFF_DONT_VERIFY, 0);
    kf_call("redirect-get", "dontunexpand", &FOLDERID_Music, KFF_DONT_UNEXPAND | KFF_DONT_VERIFY, 0);
    kf_call("redirect-playlists", "dontverify", &FOLDERID_Playlists, KFF_DONT_VERIFY, 0);
    kf_call("redirect-playlists", "notparent", &FOLDERID_Playlists, KFF_NOT_PARENT_RELATIVE | KFF_DONT_VERIFY, 0);
    csidl_w(0xd, 0, "redirect-csidl");
    csidl_w(0xd | 0x4000, 0, "redirect-csidl-dontverify");
    {
        spathw_fn sw = (spathw_fn)SH("SHGetSpecialFolderPathW");
        WCHAR w[MAX_PATH];
        w[0] = 0x5555;
        BOOL ok = sw ? sw(0, w, 0xd, FALSE) : -1;
        head("redirect-special-nocreate", "");
        dec(ok);
        sp();
        put_path(w[0] == 0x5555 ? L"untouched" : w);
        out("\n");
    }
    attrs("redirect-target-after-queries", "", target);
    // Creation of the child first: is the missing parent created too?
    kf_call("redirect-create-playlists", "", &FOLDERID_Playlists, KFF_CREATE, 0);
    attrs("redirect-target-after-child", "", target);
    WCHAR pl[MAX_PATH];
    wcpy(wcpy(pl, target), L"\\Playlists");
    attrs("redirect-playlists-dir", "", pl);
    desktop_ini("redirect-playlists-ini", "", pl);
    rmtree(target);
    kf_call("redirect-create", "", &FOLDERID_Music, KFF_CREATE, 0);
    attrs("redirect-target-after-create", "", target);
    desktop_ini("redirect-target-ini", "", target);
    walk("redirect-tree", target, 2);
    kf_call("redirect-create-again", "", &FOLDERID_Music, KFF_CREATE, 0);
    rmtree(target);
    csidl_w(0xd | 0x8000, 0, "redirect-csidl-create");
    attrs("redirect-target-after-csidl-create", "", target);
    desktop_ini("redirect-target-after-csidl-create-ini", "", target);
    rmtree(target);
    {
        spathw_fn sw = (spathw_fn)SH("SHGetSpecialFolderPathW");
        WCHAR w[MAX_PATH];
        BOOL ok = sw ? sw(0, w, 0xd, TRUE) : -1;
        obs("redirect-special-create", "", ok);
        attrs("redirect-target-after-special-create", "", target);
    }
    rmtree(target);
    // KF_FLAG_INIT with KF_FLAG_CREATE.
    kf_call("redirect-create-init", "", &FOLDERID_Music, KFF_CREATE | KFF_INIT, 0);
    desktop_ini("redirect-create-init-ini", "", target);
    rmtree(target);
    // Creating where the parent of the target is missing.
    WCHAR deep[MAX_PATH];
    wcpy(wcpy(deep, scratch), L"\\a\\b\\c");
    obs_hex("redirect-set-deep", "", (unsigned)kf_set(&FOLDERID_Music, 0, deep));
    kf_call("redirect-create-deep", "", &FOLDERID_Music, KFF_CREATE, 0);
    attrs("redirect-deep-after", "", deep);
    // A file where the folder should be.
    WCHAR file[MAX_PATH];
    wcpy(wcpy(file, scratch), L"\\afile");
    HANDLE h = CreateFileW(file, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    CloseHandle(h);
    obs_hex("redirect-set-file", "", (unsigned)kf_set(&FOLDERID_Music, 0, file));
    kf_call("redirect-get-file", "", &FOLDERID_Music, 0, 0);
    kf_call("redirect-create-file", "", &FOLDERID_Music, KFF_CREATE, 0);
    DeleteFileW(file);
    // Forms of the new path.
    obs_hex("redirect-set-relative", "", (unsigned)kf_set(&FOLDERID_Music, 0, L"relative\\dir"));
    kf_call("redirect-get-relative", "", &FOLDERID_Music, KFF_DONT_VERIFY, 0);
    reg_value("redirect-usf-relative", "", USF, L"My Music");
    obs_hex("redirect-set-envvar", "", (unsigned)kf_set(&FOLDERID_Music, 0, L"%USERPROFILE%\\mwshell-env"));
    reg_value("redirect-usf-envvar", "", USF, L"My Music");
    kf_call("redirect-get-envvar", "", &FOLDERID_Music, KFF_DONT_VERIFY, 0);
    obs_hex("redirect-set-envvar-dontunexpand", "",
            (unsigned)kf_set(&FOLDERID_Music, KFF_DONT_UNEXPAND, L"%USERPROFILE%\\mwshell-env"));
    reg_value("redirect-usf-envvar-dontunexpand", "", USF, L"My Music");
    WCHAR under[MAX_PATH];
    wcpy(wcpy(under, prof), L"\\mwshell-under");
    obs_hex("redirect-set-under-profile", "", (unsigned)kf_set(&FOLDERID_Music, 0, under));
    reg_value("redirect-usf-under-profile", "", USF, L"My Music");
    obs_hex("redirect-set-under-profile-dontunexpand", "",
            (unsigned)kf_set(&FOLDERID_Music, KFF_DONT_UNEXPAND, under));
    reg_value("redirect-usf-under-profile-dontunexpand", "", USF, L"My Music");
    obs_hex("redirect-set-trailing", "", (unsigned)kf_set(&FOLDERID_Music, 0, L"C:\\mwshell-trail\\"));
    kf_call("redirect-get-trailing", "", &FOLDERID_Music, KFF_DONT_VERIFY, 0);
    obs_hex("redirect-set-empty", "", (unsigned)kf_set(&FOLDERID_Music, 0, L""));
    obs_hex("redirect-set-bogus", "", (unsigned)kf_set(&BOGUS_ID, 0, target));
    obs_hex("redirect-set-flags", "", (unsigned)kf_set(&FOLDERID_Music, KFF_CREATE, target));
    obs_hex("redirect-set-badflags", "", (unsigned)kf_set(&FOLDERID_Music, 0x1, target));
    // Folders that are not per-user, or have no path.
    obs_hex("redirect-set-windows", "", (unsigned)kf_set(&FOLDERID_Windows, 0, target));
    obs_hex("redirect-set-programdata", "", (unsigned)kf_set(&FOLDERID_ProgramData, 0, target));
    obs_hex("redirect-set-profile", "", (unsigned)kf_set(&FOLDERID_Profile, 0, target));
    obs_hex("redirect-set-computer", "", (unsigned)kf_set(&FOLDERID_ComputerFolder, 0, target));
    obs_hex("redirect-set-publicmusic", "", (unsigned)kf_set(&FOLDERID_PublicMusic, 0, target));
    kf_call("redirect-publicmusic-after", "", &FOLDERID_PublicMusic, KFF_DONT_VERIFY, 0);
    obs_hex("redirect-set-playlists", "", (unsigned)kf_set(&FOLDERID_Playlists, 0, target));
    reg_value("redirect-usf-playlists", "", USF, L"{DE92C1C7-837F-4F69-A3BB-86E631204A23}");
    kf_call("redirect-get-playlists", "", &FOLDERID_Playlists, KFF_DONT_VERIFY, 0);
    {
        PWSTR d = 0;
        if (f(&FOLDERID_Playlists, KFF_DEFAULT_PATH | KFF_DONT_VERIFY, 0, &d) == 0 && d) {
            obs_hex("redirect-restore-playlists", "", (unsigned)kf_set(&FOLDERID_Playlists, 0, d));
            CoTaskMemFree(d);
        }
        reg_value("redirect-usf-playlists-restored", "", USF, L"{DE92C1C7-837F-4F69-A3BB-86E631204A23}");
    }
    // Restore: the default path, as Explorer's "Restore Default" writes.
    obs_hex("redirect-restore", "", (unsigned)kf_set(&FOLDERID_Music, 0, music_default));
    reg_value("redirect-usf-restored", "", USF, L"My Music");
    reg_value("redirect-sf-restored", "", SF, L"My Music");
    kf_call("redirect-restored", "", &FOLDERID_Music, 0, 0);
    // Downloads is named by its GUID in User Shell Folders.
    reg_value("redirect-usf-downloads", "", USF, L"{374DE290-123F-4565-9164-39C4925E467B}");
    reg_value("redirect-usf-appdata", "", USF, L"AppData");
    reg_value("redirect-usf-localappdata", "", USF, L"Local AppData");
    reg_value("redirect-usf-personal", "", USF, L"Personal");
    reg_value("redirect-usf-desktop", "", USF, L"Desktop");
    reg_value("redirect-usf-savedgames", "", USF, L"{4C5C32FF-BB9D-43B0-B5B4-2D72E54EAAA4}");
    // A User Shell Folders value written directly is honoured.
    HKEY k = 0;
    if (RegOpenKeyExW(HKEY_CURRENT_USER, USF, 0, KEY_ALL_ACCESS, &k) == 0) {
        const WCHAR *v = L"%USERPROFILE%\\mwshell-direct";
        RegSetValueExW(k, L"My Music", 0, REG_EXPAND_SZ, (const BYTE *)v, 2 * (wlen(v) + 1));
        kf_call("redirect-direct-expand", "", &FOLDERID_Music, KFF_DONT_VERIFY, 0);
        v = L"C:\\mwshell-direct-sz";
        RegSetValueExW(k, L"My Music", 0, REG_SZ, (const BYTE *)v, 2 * (wlen(v) + 1));
        kf_call("redirect-direct-sz", "", &FOLDERID_Music, KFF_DONT_VERIFY, 0);
        csidl_w(0xd | 0x4000, 0, "redirect-direct-sz-csidl");
        RegDeleteValueW(k, L"My Music");
        kf_call("redirect-direct-deleted", "", &FOLDERID_Music, KFF_DONT_VERIFY, 0);
        csidl_w(0xd | 0x4000, 0, "redirect-direct-deleted-csidl");
        DWORD dw = 7;
        RegSetValueExW(k, L"My Music", 0, REG_DWORD, (const BYTE *)&dw, 4);
        kf_call("redirect-direct-dword", "", &FOLDERID_Music, KFF_DONT_VERIFY, 0);
        RegCloseKey(k);
    }
    kf_set(&FOLDERID_Music, 0, music_default);
    reg_value("redirect-usf-final", "", USF, L"My Music");
    kf_call("redirect-final", "", &FOLDERID_Music, 0, 0);
    // Last: on Windows Server 2025 a NULL path faults inside shell32 and
    // the thread cannot go on (run r1).
    if (!fixture_mode) {
        __try {
            obs_hex("redirect-set-null", "", (unsigned)kf_set(&FOLDERID_Music, 0, 0));
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("redirect-set-null", "exception", GetExceptionCode());
        }
    }
}

// ------------------------------------------------------------ environment

static void family_env(void) {
    WCHAR saved[MAX_PATH];
    DWORD n = GetEnvironmentVariableW(L"USERPROFILE", saved, MAX_PATH);
    obs("env-userprofile-set", "", n > 0);
    obs("env-userprofile-is-profile", "", n > 0 && weq(saved, prof));
    // Warm: these are queried once before the environment changes, the
    // others (roaming, csidl) first with it changed (run r1 kept the
    // changed answer after the variable was restored).
    kf_call("env-warm-localappdata", "", &FOLDERID_LocalAppData, KFF_DONT_VERIFY, 0);
    kf_call("env-warm-desktop", "", &FOLDERID_Desktop, KFF_DONT_VERIFY, 0);
    SetEnvironmentVariableW(L"USERPROFILE", L"C:\\mwshell-bogus");
    kf_call("env-bogus-localappdata", "", &FOLDERID_LocalAppData, KFF_DONT_VERIFY, 0);
    kf_call("env-bogus-desktop", "", &FOLDERID_Desktop, KFF_DONT_VERIFY, 0);
    kf_call("env-bogus-savedgames", "", &FOLDERID_SavedGames, KFF_DONT_VERIFY, 0);
    kf_call("env-bogus-sendto", "", &FOLDERID_SendTo, KFF_DONT_VERIFY, 0);
    kf_call("env-bogus-profile", "", &FOLDERID_Profile, KFF_DONT_VERIFY, 0);
    kf_call("env-bogus-roaming", "", &FOLDERID_RoamingAppData, KFF_DONT_VERIFY, 0);
    kf_call("env-bogus-music", "", &FOLDERID_Music, KFF_DONT_VERIFY, 0);
    csidl_w(0x1a | 0x4000, 0, "env-bogus-csidl");
    if (n)
        SetEnvironmentVariableW(L"USERPROFILE", saved);
    kf_call("env-restored-roaming", "", &FOLDERID_RoamingAppData, KFF_DONT_VERIFY, 0);
    kf_call("env-restored-sendto", "", &FOLDERID_SendTo, KFF_DONT_VERIFY, 0);
    kf_call("env-restored-localappdata", "", &FOLDERID_LocalAppData, KFF_DONT_VERIFY, 0);
    WCHAR app[MAX_PATH];
    DWORD m = GetEnvironmentVariableW(L"APPDATA", app, MAX_PATH);
    SetEnvironmentVariableW(L"APPDATA", L"C:\\mwshell-bogus2");
    kf_call("env-bogus-appdata", "", &FOLDERID_RoamingAppData, KFF_DONT_VERIFY, 0);
    SetEnvironmentVariableW(L"APPDATA", m ? app : 0);
    SetEnvironmentVariableW(L"ProgramData", L"C:\\mwshell-bogus3");
    kf_call("env-bogus-programdata", "", &FOLDERID_ProgramData, KFF_DONT_VERIFY, 0);
    SetEnvironmentVariableW(L"ProgramData", L"C:\\ProgramData");
    SetEnvironmentVariableW(L"SystemRoot", L"C:\\mwshell-bogus4");
    kf_call("env-bogus-windows", "", &FOLDERID_Windows, KFF_DONT_VERIFY, 0);
    SetEnvironmentVariableW(L"SystemRoot", L"C:\\Windows");
    SetEnvironmentVariableW(L"PUBLIC", L"C:\\mwshell-bogus5");
    kf_call("env-bogus-public", "", &FOLDERID_Public, KFF_DONT_VERIFY, 0);
    SetEnvironmentVariableW(L"PUBLIC", L"C:\\Users\\Public");
    SetEnvironmentVariableW(L"ProgramFiles", L"C:\\mwshell-bogus6");
    kf_call("env-bogus-programfiles", "", &FOLDERID_ProgramFiles, KFF_DONT_VERIFY, 0);
    SetEnvironmentVariableW(L"ProgramFiles", L"C:\\Program Files");
    WCHAR tmp[MAX_PATH];
    obs("env-temp-n", "", GetTempPathW(MAX_PATH, tmp) > 0);
}

// ------------------------------------------------------------ persist (two processes)

static int persist_mode; // 1 set, 2 check

static void persist_set(void) {
    WCHAR t[MAX_PATH];
    wcpy(wcpy(t, prof), L"\\mwshell-videos");
    obs_hex("persist-set", "", (unsigned)kf_set(&FOLDERID_Videos, 0, t));
    kf_call("persist-set-create", "", &FOLDERID_Videos, KFF_CREATE, 0);
}

static void persist_check(void) {
    WCHAR t[MAX_PATH];
    wcpy(wcpy(t, prof), L"\\mwshell-videos");
    kf_call("persist-check", "", &FOLDERID_Videos, 0, 0);
    reg_value("persist-check-usf", "", USF, L"My Video");
    attrs("persist-check-dir", "", t);
    PWSTR p = 0;
    kfpath_fn f = (kfpath_fn)SH("SHGetKnownFolderPath");
    if (f && f(&FOLDERID_Videos, KFF_DEFAULT_PATH | KFF_DONT_VERIFY, 0, &p) == 0) {
        obs_hex("persist-restore", "", (unsigned)kf_set(&FOLDERID_Videos, 0, p));
        CoTaskMemFree(p);
    }
    kf_call("persist-restored", "", &FOLDERID_Videos, 0, 0);
    rmtree(t);
}

static void child(const WCHAR *arg) {
    WCHAR cl[MAX_PATH * 2];
    WCHAR exe[MAX_PATH];
    GetModuleFileNameW(0, exe, MAX_PATH);
    WCHAR *e = wcpy(cl, L"\"");
    e = wcpy(e, exe);
    e = wcpy(e, L"\" ");
    wcpy(e, arg);
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    zero(&si, sizeof si);
    si.cb = sizeof si;
    // The child prints on this process's standard handles.
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
    si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
    if (!CreateProcessW(exe, cl, 0, 0, TRUE, 0, 0, 0, &si, &pi)) {
        obs("persist-child-error", "", GetLastError());
        return;
    }
    WaitForSingleObject(pi.hProcess, 60000);
    DWORD code = 0;
    GetExitCodeProcess(pi.hProcess, &code);
    obs("persist-child-exit", "", code);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
}

static void family_persist(void) {
    if (!SH("SHSetKnownFolderPath")) {
        obs_s("persist", "", "missing");
        return;
    }
    child(L"persist-set");
    child(L"persist-check");
}

// ------------------------------------------------------------ shlwapi path helpers

static const char *INPUTS[] = {
    "",
    "C:",
    "C:\\",
    "C:\\a",
    "C:\\a\\",
    "C:\\a\\b.txt",
    "C:a",
    "C:a\\b",
    "c:\\A",
    "x:\\",
    "1:\\",
    "C:/a/b.txt",
    "\\",
    "\\a",
    "\\a\\b",
    "\\\\",
    "\\\\s",
    "\\\\s\\",
    "\\\\s\\sh",
    "\\\\s\\sh\\",
    "\\\\s\\sh\\f.c",
    "\\\\s\\sh\\d\\f.c",
    "\\\\?\\",
    "\\\\?\\C:",
    "\\\\?\\C:\\",
    "\\\\?\\C:\\a",
    "\\\\?\\UNC\\s\\sh\\f",
    "\\\\?\\UNC\\s",
    "\\\\?\\Volume{01234567-89ab-cdef-0123-456789abcdef}\\x",
    "\\\\.\\COM1",
    "\\\\.\\C:\\a",
    "a",
    "a.b.c",
    ".a",
    "a.",
    "a\\.b",
    "a.b\\c",
    "a b",
    "\"a b\"",
    "\"a",
    "a\"",
    "\"\"",
    " a ",
    "a\\b\\",
    "a\\\\b",
    "C:\\a\\\\b",
    "file.verylongextension",
    "C:\\a\\b.",
    "C:\\a.b\\c",
    ".",
    "..",
    "...",
    "a\\..\\b",
    "a\\.\\b",
    "C:\\a\\..\\..\\b",
    "C:\\.\\a\\.\\b",
    "C:\\a\\..",
    "C:\\a\\.",
    "C:\\..",
    "\\..\\a",
    "\\\\s\\sh\\..\\x",
    "\\\\s\\..\\x",
    "C:\\...\\a",
    "a..b",
    "C:\\ \\",
    "C:\\a \\b ",
    "C:\\a\\b c.d e",
    "a.b c",
    ".\\a",
    "..\\a",
    "C:\\a\\b\\..\\..\\..\\c",
    "C:\\a\\\\..\\b",
    "C:\\a\\.\\\\b",
    "C:\\a.\\b",
    "C:\\a\\.b.",
    "\x80\\\xe9.\xfc",
    "\xff",
};
#define NIN (sizeof INPUTS / sizeof INPUTS[0])

static const char *EXTS[] = {".txt", "txt", "", ".", ".a.b", ".verylongext", ".a b", 0};
static const char *MORES[] = {"", "b", "\\b", "b\\", "..\\b", ".\\b", "C:\\b", "\\\\s\\sh", "b\\..\\..\\c", "C:b", 0};

enum { RB, RP, RI, RV };

/// The buffer after a call: the string, then how many units past its NUL
/// differ from the fill.
#define BUF (MAX_PATH + 32)
static WCHAR wb[BUF], wb2[BUF];
static char ab[BUF], ab2[BUF];

static void put_wresult(int kind, ULONG_PTR r, const WCHAR *base) {
    switch (kind) {
    case RB:
        dec((int)r);
        break;
    case RI:
        dec((int)r);
        break;
    case RV:
        out("-");
        break;
    case RP:
        if (!r)
            out("null");
        else if (r >= (ULONG_PTR)base && r < (ULONG_PTR)(base + BUF)) {
            out("@");
            dec((long long)((const WCHAR *)r - base));
        } else
            out("other");
        break;
    }
}

static void put_aresult(int kind, ULONG_PTR r, const char *base) {
    if (kind == RP) {
        if (!r)
            out("null");
        else if (r >= (ULONG_PTR)base && r < (ULONG_PTR)(base + BUF)) {
            out("@");
            dec((long long)((const char *)r - base));
        } else
            out("other");
    } else if (kind == RV) {
        out("-");
    } else {
        dec((int)r);
    }
}

static void put_wbuf(const WCHAR *b) {
    unsigned n = 0;
    while (n < BUF && b[n] && b[n] != 0xAAAA)
        n++;
    if (n == BUF || b[n] != 0) {
        out("unterminated");
        return;
    }
    put_path_n(b, n);
    unsigned dirty = 0;
    for (unsigned i = n + 1; i < BUF; i++)
        if (b[i] != 0xAAAA)
            dirty = i - n;
    out(" tail=");
    dec(dirty);
}

static void put_abuf(const char *b) {
    unsigned n = 0;
    while (n < BUF && b[n] && (unsigned char)b[n] != 0xAA)
        n++;
    if (n == BUF || b[n] != 0) {
        out("unterminated");
        return;
    }
    char t[BUF];
    for (unsigned i = 0; i <= n; i++)
        t[i] = b[i];
    put_astr(t);
    unsigned dirty = 0;
    for (unsigned i = n + 1; i < BUF; i++)
        if ((unsigned char)b[i] != 0xAA)
            dirty = i - n;
    out(" tail=");
    dec(dirty);
}

static void wset(WCHAR *b, const char *s) {
    for (unsigned i = 0; i < BUF; i++)
        b[i] = 0xAAAA;
    widen(b, s);
}

static void aset(char *b, const char *s) {
    fill(b, BUF, 0xAA);
    acpy(b, s);
}

static void tag3(char *t, const char *fn, unsigned i, int wide) {
    acpy(t, fn);
    unsigned n = slen(t);
    t[n++] = wide ? 'W' : 'A';
    t[n++] = '-';
    if (i >= 100)
        t[n++] = (char)('0' + i / 100);
    if (i >= 10)
        t[n++] = (char)('0' + (i / 10) % 10);
    t[n++] = (char)('0' + i % 10);
    t[n] = 0;
}

typedef ULONG_PTR(WINAPI *f1)(void *);
typedef ULONG_PTR(WINAPI *f2)(void *, const void *);
typedef ULONG_PTR(WINAPI *f3)(void *, const void *, const void *);

static const struct {
    const char *name;
    int kind;
    int shape; // 1: one buffer; 2: buffer + arg; 3: dst, src; 4: dst, a, b; 0: const query
} PF[] = {
    {"PathAddBackslash", RP, 1},   {"PathRemoveBackslash", RP, 1}, {"PathRemoveExtension", RV, 1},
    {"PathRemoveFileSpec", RB, 1}, {"PathStripToRoot", RB, 1},     {"PathUnquoteSpaces", RB, 1},
    {"PathQuoteSpaces", RB, 1},    {"PathFindExtension", RP, 0},   {"PathFindFileName", RP, 0},
    {"PathSkipRoot", RP, 0},       {"PathGetDriveNumber", RI, 0},  {"PathIsRelative", RB, 0},
    {"PathIsRoot", RB, 0},         {"PathIsUNC", RB, 0},           {"PathCanonicalize", RB, 3},
};

static FARPROC pathfn(const char *base, int wide) {
    char n[64];
    acpy(n, base);
    unsigned k = slen(n);
    n[k] = wide ? 'W' : 'A';
    n[k + 1] = 0;
    return SW(n);
}

/// One call of `p` with fresh buffers: shape 0/1 one buffer, 2 buffer and
/// argument, 3 destination and source, 4 destination and two sources.
/// Returns the result with a pointer into a buffer made relative.
static WCHAR kw1[BUF], kw2[BUF], kwd[BUF];
static char ka1[BUF], ka2[BUF], kad[BUF];
static ULONG_PTR kcall(FARPROC p, int shape, int wide, const char *in, const char *arg, void *b1, void *b2, void *d) {
    if (wide) {
        wset((WCHAR *)b1, in);
        wset((WCHAR *)b2, arg ? arg : "");
        for (unsigned k = 0; k < BUF; k++)
            ((WCHAR *)d)[k] = 0xAAAA;
    } else {
        aset((char *)b1, in);
        aset((char *)b2, arg ? arg : "");
        fill(d, BUF, 0xAA);
    }
    ULONG_PTR r;
    if (shape <= 1)
        r = ((f1)p)(b1);
    else if (shape == 2)
        r = ((f2)p)(b1, b2);
    else if (shape == 3)
        r = ((f2)p)(d, b1);
    else
        r = ((f3)p)(d, b1, b2);
    unsigned u = wide ? 2 : 1;
    if (r >= (ULONG_PTR)b1 && r < (ULONG_PTR)b1 + u * BUF)
        return 0x10000000 + (r - (ULONG_PTR)b1);
    if (r >= (ULONG_PTR)d && r < (ULONG_PTR)d + u * BUF)
        return 0x20000000 + (r - (ULONG_PTR)d);
    return r;
}

/// The same case through kernelbase's export: a line only if it differs.
static void kbcheck(const char *tag, const char *fn, int kind, int shape, const char *in, const char *arg, int wide) {
    char n[64];
    acpy(n, fn);
    unsigned k = slen(n);
    n[k] = wide ? 'W' : 'A';
    n[k + 1] = 0;
    FARPROC a = SW(n), b = sym(m_kernelbase, n);
    if (!a || !b)
        return;
    __try {
        ULONG_PTR ra, rb;
        int same_bufs = 1;
        if (wide) {
            ra = kcall(a, shape, 1, in, arg, kw1, kw2, kwd);
            static WCHAR s1[BUF], s2[BUF], sd[BUF];
            for (unsigned j = 0; j < BUF; j++)
                s1[j] = kw1[j], s2[j] = kw2[j], sd[j] = kwd[j];
            rb = kcall(b, shape, 1, in, arg, kw1, kw2, kwd);
            for (unsigned j = 0; j < BUF; j++)
                if (s1[j] != kw1[j] || s2[j] != kw2[j] || sd[j] != kwd[j])
                    same_bufs = 0;
        } else {
            ra = kcall(a, shape, 0, in, arg, ka1, ka2, kad);
            static char s1[BUF], s2[BUF], sd[BUF];
            for (unsigned j = 0; j < BUF; j++)
                s1[j] = ka1[j], s2[j] = ka2[j], sd[j] = kad[j];
            rb = kcall(b, shape, 0, in, arg, ka1, ka2, kad);
            for (unsigned j = 0; j < BUF; j++)
                if (s1[j] != ka1[j] || s2[j] != ka2[j] || sd[j] != kad[j])
                    same_bufs = 0;
        }
        if (kind == RV)
            ra = rb = 0;
        if (ra != rb || !same_bufs) {
            head("kbdiff", tag);
            hex(ra);
            sp();
            hex(rb);
            out(same_bufs ? " buffers-same\n" : " buffers-differ\n");
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("kbdiff-exception", tag, GetExceptionCode());
    }
}

static void run_one(const char *fn, int kind, int shape, unsigned i, const char *in, int wide) {
    FARPROC p = pathfn(fn, wide);
    char t[64];
    tag3(t, fn, i, wide);
    head(t, "");
    if (!p) {
        out("missing\n");
        return;
    }
    __try {
        if (wide) {
            wset(wb, in);
            ULONG_PTR r;
            if (shape == 3) {
                wset(wb2, "");
                for (unsigned j = 0; j < BUF; j++)
                    wb2[j] = 0xAAAA;
                r = ((f2)p)(wb2, wb);
                put_wresult(kind, r, wb2);
                sp();
                put_wbuf(wb2);
            } else {
                r = ((f1)p)(wb);
                put_wresult(kind, r, wb);
                if (shape == 1) {
                    sp();
                    put_wbuf(wb);
                }
            }
        } else {
            aset(ab, in);
            ULONG_PTR r;
            if (shape == 3) {
                fill(ab2, BUF, 0xAA);
                r = ((f2)p)(ab2, ab);
                put_aresult(kind, r, ab2);
                sp();
                put_abuf(ab2);
            } else {
                r = ((f1)p)(ab);
                put_aresult(kind, r, ab);
                if (shape == 1) {
                    sp();
                    put_abuf(ab);
                }
            }
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        out("exception ");
        hex(GetExceptionCode());
    }
    out("\n");
    kbcheck(t, fn, kind, shape, in, 0, wide);
}

static void run_two(const char *fn, int kind, unsigned i, unsigned j, const char *in, const char *arg, int wide,
                    int combine) {
    FARPROC p = pathfn(fn, wide);
    char t[80];
    tag3(t, fn, i, wide);
    unsigned n = slen(t);
    t[n++] = '-';
    if (j >= 10)
        t[n++] = (char)('0' + j / 10);
    t[n++] = (char)('0' + j % 10);
    t[n] = 0;
    head(t, "");
    if (!p) {
        out("missing\n");
        return;
    }
    __try {
        if (wide) {
            wset(wb, in);
            wset(wb2, arg);
            if (combine) {
                static WCHAR d[BUF];
                for (unsigned k = 0; k < BUF; k++)
                    d[k] = 0xAAAA;
                ULONG_PTR r = ((f3)p)(d, wb, wb2);
                put_wresult(kind, r, d);
                sp();
                put_wbuf(d);
            } else {
                ULONG_PTR r = ((f2)p)(wb, wb2);
                put_wresult(kind, r, wb);
                sp();
                put_wbuf(wb);
            }
        } else {
            aset(ab, in);
            aset(ab2, arg);
            if (combine) {
                static char d[BUF];
                fill(d, BUF, 0xAA);
                ULONG_PTR r = ((f3)p)(d, ab, ab2);
                put_aresult(kind, r, d);
                sp();
                put_abuf(d);
            } else {
                ULONG_PTR r = ((f2)p)(ab, ab2);
                put_aresult(kind, r, ab);
                sp();
                put_abuf(ab);
            }
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        out("exception ");
        hex(GetExceptionCode());
    }
    out("\n");
    kbcheck(t, fn, kind, combine ? 4 : 2, in, arg, wide);
}

/// A path of `n` characters: "C:\" then 'a's (n >= 3).
static void longpath(char *d, unsigned n) {
    d[0] = 'C';
    d[1] = ':';
    d[2] = '\\';
    for (unsigned i = 3; i < n; i++)
        d[i] = (i % 50 == 0) ? '\\' : 'a';
    d[n] = 0;
}

static void path_family(int wide) {
    for (unsigned f = 0; f < sizeof PF / sizeof PF[0]; f++)
        for (unsigned i = 0; i < NIN; i++)
            run_one(PF[f].name, PF[f].kind, PF[f].shape, i, INPUTS[i], wide);
    // Two-argument functions on a subset of inputs.
    static const unsigned SUB[] = {0, 1, 2, 3, 4, 5, 6, 12, 16, 18, 19, 20, 24, 31, 32, 33, 34, 35, 36, 43, 44, 47, 50, 52, 66};
    for (unsigned s = 0; s < sizeof SUB / sizeof SUB[0]; s++) {
        unsigned i = SUB[s];
        for (unsigned j = 0; EXTS[j]; j++) {
            run_two("PathAddExtension", RB, i, j, INPUTS[i], EXTS[j], wide, 0);
            run_two("PathRenameExtension", RB, i, j, INPUTS[i], EXTS[j], wide, 0);
        }
        for (unsigned j = 0; MORES[j]; j++) {
            run_two("PathAppend", RB, i, j, INPUTS[i], MORES[j], wide, 0);
            run_two("PathCombine", RP, i, j, INPUTS[i], MORES[j], wide, 1);
        }
    }
    // Lengths around MAX_PATH.
    static char lp[400];
    static const unsigned LENS[] = {255, 256, 257, 258, 259, 260, 261, 300};
    for (unsigned l = 0; l < sizeof LENS / sizeof LENS[0]; l++) {
        longpath(lp, LENS[l]);
        unsigned id = 200 + l;
        run_one("PathAddBackslash", RP, 1, id, lp, wide);
        run_one("PathCanonicalize", RB, 3, id, lp, wide);
        run_one("PathQuoteSpaces", RB, 1, id, lp, wide);
        run_one("PathFindExtension", RP, 0, id, lp, wide);
        run_two("PathAppend", RB, id, 1, lp, "b", wide, 0);
        run_two("PathAppend", RB, id, 2, lp, "", wide, 0);
        run_two("PathCombine", RP, id, 1, lp, "b", wide, 1);
        run_two("PathAddExtension", RB, id, 0, lp, ".txt", wide, 0);
        run_two("PathRenameExtension", RB, id, 0, lp, ".txt", wide, 0);
        run_two("PathCombine", RP, id, 10, "C:\\", lp + 3, wide, 1);
    }
    // A long path with spaces: PathQuoteSpaces near the limit.
    longpath(lp, 257);
    lp[10] = ' ';
    run_one("PathQuoteSpaces", RB, 1, 220, lp, wide);
    longpath(lp, 258);
    lp[10] = ' ';
    run_one("PathQuoteSpaces", RB, 1, 221, lp, wide);
    // NULL arguments.
    static const char *NULLS[] = {"PathAddBackslash", "PathRemoveBackslash", "PathRemoveExtension",
                                  "PathRemoveFileSpec", "PathStripToRoot", "PathUnquoteSpaces", "PathQuoteSpaces",
                                  "PathFindExtension", "PathFindFileName", "PathSkipRoot", "PathGetDriveNumber",
                                  "PathIsRelative", "PathIsRoot", "PathIsUNC", "PathFileExists", "PathIsDirectory", 0};
    for (unsigned k = 0; NULLS[k]; k++) {
        FARPROC p = pathfn(NULLS[k], wide);
        char t[64];
        tag3(t, NULLS[k], 0, wide);
        acpy(t + slen(t) - 1, "null");
        head(t, "");
        if (!p) {
            out("missing\n");
            continue;
        }
        __try {
            SetLastError(0xbeef);
            ULONG_PTR r = ((f1)p)(0);
            hex(r);
            out(" err=");
            dec(GetLastError());
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            out("exception ");
            hex(GetExceptionCode());
        }
        out("\n");
    }
    static const char *NULL2[] = {"PathAddExtension", "PathRenameExtension", "PathAppend", "PathCanonicalize", 0};
    for (unsigned k = 0; NULL2[k]; k++) {
        FARPROC p = pathfn(NULL2[k], wide);
        for (int which = 0; which < 3; which++) {
            char t[64];
            tag3(t, NULL2[k], (unsigned)which, wide);
            acpy(t + slen(t) - 1, which == 0 ? "null1" : which == 1 ? "null2" : "nullboth");
            head(t, "");
            if (!p) {
                out("missing\n");
                continue;
            }
            __try {
                void *a1, *a2;
                if (wide) {
                    wset(wb, "C:\\a.b");
                    wset(wb2, ".txt");
                    a1 = wb;
                    a2 = wb2;
                } else {
                    aset(ab, "C:\\a.b");
                    aset(ab2, ".txt");
                    a1 = ab;
                    a2 = ab2;
                }
                if (which != 1)
                    a1 = 0;
                if (which != 0)
                    a2 = 0;
                SetLastError(0xbeef);
                ULONG_PTR r = ((f2)p)(a1, a2);
                hex(r);
                out(" err=");
                dec(GetLastError());
                if (a1) {
                    sp();
                    if (wide)
                        put_wbuf(wb);
                    else
                        put_abuf(ab);
                }
            } __except (EXCEPTION_EXECUTE_HANDLER) {
                out("exception ");
                hex(GetExceptionCode());
            }
            out("\n");
        }
    }
    {
        FARPROC p = pathfn("PathCombine", wide);
        for (int which = 0; which < 4; which++) {
            char t[64];
            tag3(t, "PathCombine", (unsigned)which, wide);
            acpy(t + slen(t) - 1, which == 0 ? "nulldst" : which == 1 ? "nulla" : which == 2 ? "nullb" : "nullab");
            head(t, "");
            if (!p) {
                out("missing\n");
                continue;
            }
            __try {
                static WCHAR dw[BUF];
                static char da[BUF];
                void *d, *a1, *a2;
                if (wide) {
                    for (unsigned k = 0; k < BUF; k++)
                        dw[k] = 0xAAAA;
                    wset(wb, "C:\\a");
                    wset(wb2, "b");
                    d = dw;
                    a1 = wb;
                    a2 = wb2;
                } else {
                    fill(da, BUF, 0xAA);
                    aset(ab, "C:\\a");
                    aset(ab2, "b");
                    d = da;
                    a1 = ab;
                    a2 = ab2;
                }
                if (which == 0)
                    d = 0;
                if (which == 1 || which == 3)
                    a1 = 0;
                if (which == 2 || which == 3)
                    a2 = 0;
                SetLastError(0xbeef);
                ULONG_PTR r = ((f3)p)(d, a1, a2);
                if (wide)
                    put_wresult(RP, r, dw);
                else
                    put_aresult(RP, r, da);
                out(" err=");
                dec(GetLastError());
                if (d) {
                    sp();
                    if (wide)
                        put_wbuf(dw);
                    else
                        put_abuf(da);
                }
            } __except (EXCEPTION_EXECUTE_HANDLER) {
                out("exception ");
                hex(GetExceptionCode());
            }
            out("\n");
        }
    }
    // File system queries.
    WCHAR f[MAX_PATH], d[MAX_PATH];
    wcpy(wcpy(f, scratch), L"\\file.txt");
    wcpy(wcpy(d, scratch), L"\\dir");
    CreateDirectoryW(d, 0);
    HANDLE h = CreateFileW(f, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    CloseHandle(h);
    static const WCHAR *FS[] = {L"%T%\\file.txt", L"%T%\\dir", L"%T%\\dir\\", L"%T%\\missing", L"%T%\\missing\\x",
                                L"%T%\\file.txt\\", L"%T%\\fil*.txt", L"%T%\\file.?xt", L"%T%",
                                L"%T%\\dir\\..\\file.txt", L"C:\\", L"C:", L"C:\\Windows", L"c:\\WINDOWS",
                                L"Q:\\", L"\\\\.\\C:", L"\\\\?\\C:\\Windows", L"\\\\localhost\\C$", L"", L"NUL",
                                L"CON", L"%T%\\dir/", L"%T%/file.txt", L"\"%T%\\file.txt\"", 0};
    for (unsigned k = 0; FS[k]; k++) {
        WCHAR p[MAX_PATH];
        const WCHAR *s = FS[k];
        WCHAR *e = p;
        if (s[0] == '%' && s[1] == 'T') {
            e = wcpy(p, scratch);
            s += 3;
        } else if (s[0] == '"' && s[1] == '%') {
            e = wcpy(p, L"\"");
            e = wcpy(e, scratch);
            s += 4;
        }
        wcpy(e, s);
        for (int fx = 0; fx < 2; fx++) {
            const char *fn = fx ? "PathIsDirectory" : "PathFileExists";
            FARPROC q = pathfn(fn, wide);
            char t[64];
            tag3(t, fn, k, wide);
            head(t, "");
            if (!q) {
                out("missing\n");
                continue;
            }
            SetLastError(0xbeef);
            ULONG_PTR r;
            if (wide) {
                r = ((f1)q)(p);
            } else {
                char a[MAX_PATH];
                unsigned j = 0;
                for (; p[j]; j++)
                    a[j] = (char)p[j];
                a[j] = 0;
                r = ((f1)q)(a);
            }
            hex((unsigned)r);
            out(" err=");
            dec(GetLastError());
            out("\n");
        }
    }
    // Drive numbers through kernelbase too.
    FARPROC kb = sym(m_kernelbase, wide ? "PathGetDriveNumberW" : "PathGetDriveNumberA");
    obs("kernelbase-PathGetDriveNumber-same-as-shlwapi", wide ? "W" : "A",
        kb != 0 && kb == pathfn("PathGetDriveNumber", wide));
}

static void family_pathw(void) {
    path_family(1);
}

static void family_patha(void) {
    path_family(0);
}

// ------------------------------------------------------------ PathCch

#define CCH 40064
static WCHAR cb_[CCH];
static WCHAR in_[CCH];

typedef HRESULT(WINAPI *cch1)(PWSTR, SIZE_T);
typedef HRESULT(WINAPI *cch2)(PWSTR, SIZE_T, PCWSTR);
typedef HRESULT(WINAPI *cch2f)(PWSTR, SIZE_T, PCWSTR, ULONG);
typedef HRESULT(WINAPI *cch3)(PWSTR, SIZE_T, PCWSTR, PCWSTR);
typedef HRESULT(WINAPI *cch3f)(PWSTR, SIZE_T, PCWSTR, PCWSTR, ULONG);
typedef HRESULT(WINAPI *cchex)(PWSTR, SIZE_T, PWSTR *, SIZE_T *);
typedef HRESULT(WINAPI *cchfind)(PCWSTR, SIZE_T, PCWSTR *);
typedef BOOL(WINAPI *cchroot)(PCWSTR);
typedef HRESULT(WINAPI *cchskip)(PCWSTR, PCWSTR *);
typedef HRESULT(WINAPI *alloc2)(PCWSTR, PCWSTR, ULONG, PWSTR *);
typedef HRESULT(WINAPI *alloc1)(PCWSTR, ULONG, PWSTR *);

static FARPROC cchfn(const char *n) {
    return sym(m_kernelbase, n);
}

static void cfill(WCHAR *b) {
    for (unsigned i = 0; i < CCH; i++)
        b[i] = 0xAAAA;
}

static void put_cbuf(const WCHAR *b) {
    unsigned n = 0;
    while (n < CCH && b[n] && b[n] != 0xAAAA)
        n++;
    if (n == CCH || b[n] != 0) {
        if (b[0] == 0xAAAA)
            out("untouched");
        else
            out("unterminated");
        return;
    }
    if (n > 300) {
        out("len=");
        dec(n);
    } else {
        put_path_n(b, n);
    }
    unsigned dirty = 0;
    for (unsigned i = n + 1; i < CCH; i++)
        if (b[i] != 0xAAAA)
            dirty = i - n;
    out(" tail=");
    dec(dirty);
}

static void cch_tag(char *t, const char *fn, unsigned i, const char *suffix) {
    acpy(t, fn);
    unsigned n = slen(t);
    t[n++] = '-';
    if (i >= 100)
        t[n++] = (char)('0' + i / 100);
    if (i >= 10)
        t[n++] = (char)('0' + (i / 10) % 10);
    t[n++] = (char)('0' + i % 10);
    t[n] = 0;
    if (suffix && *suffix) {
        t[n++] = '-';
        acpy(t + n, suffix);
    }
}

/// The input of index i: INPUTS, then long ones.
static const WCHAR *cch_input(unsigned i) {
    if (i < NIN) {
        widen(in_, INPUTS[i]);
        return in_;
    }
    static const unsigned L[] = {259, 260, 261, 32767, 32768, 40000};
    unsigned l = L[i - NIN];
    in_[0] = 'C';
    in_[1] = ':';
    in_[2] = '\\';
    for (unsigned k = 3; k < l; k++)
        in_[k] = (k % 50 == 0) ? '\\' : 'a';
    in_[l] = 0;
    return in_;
}
#define NCIN (NIN + 6)

static void cch_one(const char *fn, unsigned i, SIZE_T cch, const char *sfx) {
    FARPROC p = cchfn(fn);
    char t[96];
    cch_tag(t, fn, i, sfx);
    head(t, "");
    if (!p) {
        out("missing\n");
        return;
    }
    const WCHAR *s = cch_input(i);
    cfill(cb_);
    wcpy(cb_, s);
    __try {
        HRESULT hr = ((cch1)p)(cb_, cch);
        hex((unsigned)hr);
        sp();
        put_cbuf(cb_);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        out("exception ");
        hex(GetExceptionCode());
    }
    out("\n");
}

static void family_pathcch(void) {
    static const char *ONE[] = {"PathCchAddBackslash", "PathCchRemoveBackslash", "PathCchRemoveExtension",
                                "PathCchRemoveFileSpec", "PathCchStripPrefix", "PathCchStripToRoot", 0};
    for (unsigned f = 0; ONE[f]; f++)
        for (unsigned i = 0; i < NCIN; i++) {
            cch_one(ONE[f], i, MAX_PATH, "");
            unsigned n = wlen(cch_input(i));
            cch_one(ONE[f], i, n + 2, "n2");
            cch_one(ONE[f], i, n + 1, "n1");
            cch_one(ONE[f], i, n, "n0");
            cch_one(ONE[f], i, 0x8000, "max");
            cch_one(ONE[f], i, 0x8001, "over");
        }
    // The Ex forms: end pointer and remaining count.
    static const char *EX[] = {"PathCchAddBackslashEx", "PathCchRemoveBackslashEx", 0};
    for (unsigned f = 0; EX[f]; f++) {
        FARPROC p = cchfn(EX[f]);
        for (unsigned i = 0; i < NIN; i++) {
            char t[96];
            cch_tag(t, EX[f], i, "");
            head(t, "");
            if (!p) {
                out("missing\n");
                continue;
            }
            cfill(cb_);
            wcpy(cb_, cch_input(i));
            PWSTR end = (PWSTR)(ULONG_PTR)1;
            SIZE_T rem = 0x5555;
            HRESULT hr = ((cchex)p)(cb_, MAX_PATH, &end, &rem);
            hex((unsigned)hr);
            sp();
            put_cbuf(cb_);
            out(" end=");
            if (end == (PWSTR)(ULONG_PTR)1)
                out("untouched");
            else if (!end)
                out("null");
            else
                dec((long long)(end - cb_));
            out(" rem=");
            dec((long long)rem);
            out("\n");
        }
    }
    // Extensions.
    for (unsigned i = 0; i < NIN; i++)
        for (unsigned j = 0; EXTS[j]; j++) {
            static const char *E2[] = {"PathCchAddExtension", "PathCchRenameExtension", 0};
            for (unsigned f = 0; E2[f]; f++) {
                FARPROC p = cchfn(E2[f]);
                char t[96], s2[8];
                s2[0] = 'e';
                s2[1] = (char)('0' + j);
                s2[2] = 0;
                cch_tag(t, E2[f], i, s2);
                head(t, "");
                if (!p) {
                    out("missing\n");
                    continue;
                }
                cfill(cb_);
                wcpy(cb_, cch_input(i));
                WCHAR e[32];
                widen(e, EXTS[j]);
                HRESULT hr = ((cch2)p)(cb_, MAX_PATH, e);
                hex((unsigned)hr);
                sp();
                put_cbuf(cb_);
                out("\n");
            }
        }
    // Find extension.
    {
        FARPROC p = cchfn("PathCchFindExtension");
        for (unsigned i = 0; i < NCIN; i++) {
            const WCHAR *s = cch_input(i);
            unsigned n = wlen(s);
            SIZE_T sizes[] = {MAX_PATH, n + 1, n, 0x8000, 0x8001};
            for (unsigned z = 0; z < 5; z++) {
                char t[96], s2[4] = {'z', (char)('0' + z), 0, 0};
                cch_tag(t, "PathCchFindExtension", i, s2);
                head(t, "");
                if (!p) {
                    out("missing\n");
                    continue;
                }
                PCWSTR e = (PCWSTR)(ULONG_PTR)1;
                HRESULT hr = ((cchfind)p)(s, sizes[z], &e);
                hex((unsigned)hr);
                out(" ext=");
                if (e == (PCWSTR)(ULONG_PTR)1)
                    out("untouched");
                else if (!e)
                    out("null");
                else
                    dec((long long)(e - s));
                out("\n");
            }
        }
    }
    // IsRoot, SkipRoot.
    for (unsigned i = 0; i < NIN; i++) {
        const WCHAR *s = cch_input(i);
        FARPROC p = cchfn("PathCchIsRoot");
        char t[96];
        cch_tag(t, "PathCchIsRoot", i, "");
        head(t, "");
        if (p)
            dec(((cchroot)p)(s));
        else
            out("missing");
        out("\n");
        p = cchfn("PathCchSkipRoot");
        cch_tag(t, "PathCchSkipRoot", i, "");
        head(t, "");
        if (p) {
            PCWSTR e = (PCWSTR)(ULONG_PTR)1;
            HRESULT hr = ((cchskip)p)(s, &e);
            hex((unsigned)hr);
            out(" end=");
            if (e == (PCWSTR)(ULONG_PTR)1)
                out("untouched");
            else if (!e)
                out("null");
            else
                dec((long long)(e - s));
        } else {
            out("missing");
        }
        out("\n");
    }
    // Canonicalize and combine, with flags.
    static const ULONG FLAGS[] = {0, 1, 2, 4, 8, 0x10, 0x20, 0x40, 0x11, 0x21, 0x80, 0x6};
    for (unsigned i = 0; i < NCIN; i++)
        for (unsigned fl = 0; fl < sizeof FLAGS / sizeof FLAGS[0]; fl++) {
            if (i >= NIN && fl > 2 && FLAGS[fl] != 0x11)
                continue;
            FARPROC p = cchfn("PathCchCanonicalizeEx");
            char t[96], s2[8];
            static const char d[] = "0123456789abcdef";
            s2[0] = 'f';
            s2[1] = d[(FLAGS[fl] >> 4) & 15];
            s2[2] = d[FLAGS[fl] & 15];
            s2[3] = 0;
            cch_tag(t, "PathCchCanonicalizeEx", i, s2);
            head(t, "");
            if (!p) {
                out("missing\n");
                continue;
            }
            cfill(cb_);
            HRESULT hr = ((cch2f)p)(cb_, 0x8000, cch_input(i), FLAGS[fl]);
            hex((unsigned)hr);
            sp();
            put_cbuf(cb_);
            out("\n");
        }
    for (unsigned i = 0; i < NCIN; i++) {
        const WCHAR *s = cch_input(i);
        unsigned n = wlen(s);
        SIZE_T sizes[] = {MAX_PATH, n + 1, n};
        for (unsigned z = 0; z < 3; z++) {
            FARPROC p = cchfn("PathCchCanonicalize");
            char t[96], s2[4] = {'z', (char)('0' + z), 0, 0};
            cch_tag(t, "PathCchCanonicalize", i, s2);
            head(t, "");
            if (!p) {
                out("missing\n");
                continue;
            }
            cfill(cb_);
            HRESULT hr = ((cch2)p)(cb_, sizes[z], s);
            hex((unsigned)hr);
            sp();
            put_cbuf(cb_);
            out("\n");
        }
    }
    static const unsigned SUB[] = {0, 1, 2, 3, 4, 6, 12, 16, 18, 19, 20, 24, 25, 26, 31, 43, 44, 50, 52, 59};
    for (unsigned s = 0; s < sizeof SUB / sizeof SUB[0]; s++)
        for (unsigned j = 0; MORES[j]; j++) {
            WCHAR m[32];
            widen(m, MORES[j]);
            char s2[16];
            s2[0] = 'm';
            s2[1] = (char)('0' + j);
            s2[2] = 0;
            FARPROC p = cchfn("PathCchCombine");
            char t[96];
            cch_tag(t, "PathCchCombine", SUB[s], s2);
            head(t, "");
            if (p) {
                cfill(cb_);
                HRESULT hr = ((cch3)p)(cb_, MAX_PATH, cch_input(SUB[s]), m);
                hex((unsigned)hr);
                sp();
                put_cbuf(cb_);
            } else {
                out("missing");
            }
            out("\n");
            p = cchfn("PathCchAppend");
            cch_tag(t, "PathCchAppend", SUB[s], s2);
            head(t, "");
            if (p) {
                cfill(cb_);
                wcpy(cb_, cch_input(SUB[s]));
                HRESULT hr = ((cch2)p)(cb_, MAX_PATH, m);
                hex((unsigned)hr);
                sp();
                put_cbuf(cb_);
            } else {
                out("missing");
            }
            out("\n");
            static const ULONG CF[] = {0, 1, 8, 0x20, 0x40};
            for (unsigned fl = 0; fl < 5; fl++) {
                s2[2] = 'f';
                s2[3] = (char)('0' + fl);
                s2[4] = 0;
                p = cchfn("PathCchCombineEx");
                cch_tag(t, "PathCchCombineEx", SUB[s], s2);
                head(t, "");
                if (p) {
                    cfill(cb_);
                    HRESULT hr = ((cch3f)p)(cb_, MAX_PATH, cch_input(SUB[s]), m, CF[fl]);
                    hex((unsigned)hr);
                    sp();
                    put_cbuf(cb_);
                } else {
                    out("missing");
                }
                out("\n");
                p = cchfn("PathCchAppendEx");
                cch_tag(t, "PathCchAppendEx", SUB[s], s2);
                head(t, "");
                if (p) {
                    cfill(cb_);
                    wcpy(cb_, cch_input(SUB[s]));
                    HRESULT hr = ((cch2f)p)(cb_, MAX_PATH, m, CF[fl]);
                    hex((unsigned)hr);
                    sp();
                    put_cbuf(cb_);
                } else {
                    out("missing");
                }
                out("\n");
            }
        }
    // Combine: NULL inputs, small buffers, long results.
    {
        FARPROC p = cchfn("PathCchCombineEx");
        static const struct {
            const char *t;
            const WCHAR *a, *b;
            SIZE_T n;
            ULONG f;
        } C[] = {
            {"nulla", 0, L"b", MAX_PATH, 0},           {"nullb", L"C:\\a", 0, MAX_PATH, 0},
            {"nullab", 0, 0, MAX_PATH, 0},             {"size0", L"C:\\a", L"b", 0, 0},
            {"size5", L"C:\\a", L"b", 5, 0},           {"size6", L"C:\\a", L"b", 6, 0},
            {"size7", L"C:\\a", L"b", 7, 0},           {"max", L"C:\\a", L"b", 0x8000, 0},
            {"over", L"C:\\a", L"b", 0x8001, 0},       {"badflag", L"C:\\a", L"b", MAX_PATH, 0x100},
            {"conflict", L"C:\\a", L"b", MAX_PATH, 6},
        };
        for (unsigned k = 0; k < sizeof C / sizeof C[0]; k++) {
            head("PathCchCombineEx-arg", C[k].t);
            if (!p) {
                out("missing\n");
                continue;
            }
            cfill(cb_);
            __try {
                HRESULT hr = ((cch3f)p)(cb_, C[k].n, C[k].a, C[k].b, C[k].f);
                hex((unsigned)hr);
                sp();
                put_cbuf(cb_);
            } __except (EXCEPTION_EXECUTE_HANDLER) {
                out("exception ");
                hex(GetExceptionCode());
            }
            out("\n");
        }
        __try {
            if (p)
                obs_hex("PathCchCombineEx-arg", "nullout", (unsigned)((cch3f)p)(0, MAX_PATH, L"C:\\a", L"b", 0));
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("PathCchCombineEx-arg", "nullout-exception", GetExceptionCode());
        }
        // A result past MAX_PATH from short inputs.
        static WCHAR a[200], b[200];
        for (unsigned k = 0; k < 150; k++)
            a[k] = b[k] = 'x';
        a[0] = 'C';
        a[1] = ':';
        a[2] = '\\';
        a[150] = b[150] = 0;
        for (ULONG fl = 0; p && fl < 2; fl++) {
            head("PathCchCombineEx-long", fl ? "allow" : "plain");
            cfill(cb_);
            HRESULT hr = ((cch3f)p)(cb_, 0x8000, a, b, fl);
            hex((unsigned)hr);
            sp();
            put_cbuf(cb_);
            out("\n");
        }
    }
    // PathAlloc*.
    {
        FARPROC p = cchfn("PathAllocCombine");
        FARPROC q = cchfn("PathAllocCanonicalize");
        static const char *A[] = {"C:\\a\\..\\b", "\\\\?\\C:\\a", "a\\b", "", "C:\\a\\b\\", 0};
        for (unsigned k = 0; A[k]; k++) {
            WCHAR w[64];
            widen(w, A[k]);
            for (ULONG fl = 0; fl < 0x41; fl = fl ? fl << 1 : 1) {
                char t[64], s2[8];
                static const char d[] = "0123456789abcdef";
                s2[0] = 'f';
                s2[1] = d[(fl >> 4) & 15];
                s2[2] = d[fl & 15];
                s2[3] = 0;
                cch_tag(t, "PathAllocCanonicalize", k, s2);
                head(t, "");
                if (q) {
                    PWSTR o = (PWSTR)(ULONG_PTR)1;
                    HRESULT hr = ((alloc1)q)(w, fl, &o);
                    hex((unsigned)hr);
                    sp();
                    if (o == (PWSTR)(ULONG_PTR)1)
                        out("untouched");
                    else {
                        put_path(o);
                        if (o && malloc_) {
                            out(" didalloc=");
                            dec(malloc_->lpVtbl->DidAlloc(malloc_, o));
                        }
                        if (o)
                            LocalFree(o);
                    }
                } else {
                    out("missing");
                }
                out("\n");
                cch_tag(t, "PathAllocCombine", k, s2);
                head(t, "");
                if (p) {
                    PWSTR o = (PWSTR)(ULONG_PTR)1;
                    HRESULT hr = ((alloc2)p)(w, L"x\\..\\y", fl, &o);
                    hex((unsigned)hr);
                    sp();
                    if (o == (PWSTR)(ULONG_PTR)1)
                        out("untouched");
                    else {
                        put_path(o);
                        if (o)
                            LocalFree(o);
                    }
                } else {
                    out("missing");
                }
                out("\n");
            }
        }
    }
}

// ------------------------------------------------------------ main

static const char *guard_name;
static void (*guard_fn)(void);
static void guarded(void) {
    __try {
        guard_fn();
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("family-exception", guard_name, GetExceptionCode());
    }
}
static int fam(const char *name, void (*f)(void)) {
    guard_name = name;
    guard_fn = f;
    return family(name, guarded);
}

static int has_arg(const WCHAR *cl, const WCHAR *w) {
    for (unsigned i = 0; cl[i]; i++) {
        unsigned j = 0;
        while (w[j] && cl[i + j] == w[j])
            j++;
        if (!w[j])
            return 1;
    }
    return 0;
}

void entry(void) {
    const WCHAR *cl = GetCommandLineW();
    fixture_mode = has_arg(cl, L" fixture");
    if (has_arg(cl, L" persist-set"))
        persist_mode = 1;
    if (has_arg(cl, L" persist-check"))
        persist_mode = 2;
    m_shell32 = LoadLibraryW(L"shell32.dll");
    m_shlwapi = LoadLibraryW(L"shlwapi.dll");
    m_kernelbase = GetModuleHandleW(L"kernelbase.dll");
    m_kernel32 = GetModuleHandleW(L"kernel32.dll");
    m_pathset = LoadLibraryW(L"api-ms-win-core-path-l1-1-0.dll");
    m_shlset = LoadLibraryW(L"api-ms-win-downlevel-shlwapi-l1-1-0.dll");
    if (CoGetMalloc(1, &malloc_) != 0)
        malloc_ = 0;
    // The roots for printing: the profile as SHGetKnownFolderPath answers,
    // else USERPROFILE; the scratch directory under the temp directory.
    kfpath_fn f = (kfpath_fn)SH("SHGetKnownFolderPath");
    PWSTR p = 0;
    if (f && f(&FOLDERID_Profile, KFF_DONT_VERIFY, 0, &p) == 0 && p) {
        wcpy(prof, p);
        CoTaskMemFree(p);
    } else {
        GetEnvironmentVariableW(L"USERPROFILE", prof, MAX_PATH);
    }
    prof_n = wlen(prof);
    WCHAR t[MAX_PATH];
    DWORD n = GetTempPathW(MAX_PATH, t);
    DWORD m = GetLongPathNameW(t, scratch, MAX_PATH);
    if (m == 0 || m >= MAX_PATH)
        wcpy(scratch, t);
    n = wlen(scratch);
    if (n && scratch[n - 1] == '\\')
        scratch[--n] = 0;
    wcpy(scratch + n, L"\\mwshell");
    scratch_n = wlen(scratch);
    if (persist_mode == 1) {
        persist_set();
        ExitProcess(0);
    }
    if (persist_mode == 2) {
        persist_check();
        ExitProcess(0);
    }
    rmtree(scratch);
    CreateDirectoryW(scratch, 0);
    obs("modules", "", (m_shell32 != 0) * 1 + (m_shlwapi != 0) * 2 + (m_kernelbase != 0) * 4 + (m_pathset != 0) * 8 +
                           (m_shlset != 0) * 16);
    head("profile-shape", "");
    out(prof_n > 9 && at_root(prof, L"C:\\Users", 8) ? "C:\\Users\\<name>\n" : "other\n");
    if (fam("exports", family_exports) && (fixture_mode || fam("registry", family_registry)) &&
        (fixture_mode || fam("layout", family_layout)) && fam("known", family_known) && fam("csidl", family_csidl) &&
        fam("redirect", family_redirect) && fam("env", family_env) && fam("persist", family_persist) &&
        fam("pathw", family_pathw) && fam("patha", family_patha) && fam("pathcch", family_pathcch))
        out("observe done\n");
    rmtree(scratch);
    ExitProcess(0);
}
