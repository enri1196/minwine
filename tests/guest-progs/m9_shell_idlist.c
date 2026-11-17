// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 22 follow-up (D348, amending D325): SHGetFolderLocation,
// SHGetSpecialFolderLocation, SHGetKnownFolderIDList, SHGetKnownFolderItem
// and the companions ILFree, ILGetSize, ILClone, ILIsEqual and
// SHGetPathFromIDListW/A/Ex, self-checking. It runs the native probe
// (m9_shell_idlist_probe.exe, beside it) and compares every line it prints
// with the line of the same name native run r3 printed on Windows Server
// 2025 (run 44080807126, built from 71c8f32), embedded unedited from
// docs/m9-evidence/task22-shell-idlist-probe-r3-windows/m9_shell_idlist_probe-stdout.txt.
// Paths print as relations to SHGetKnownFolderPath's, so no user name is
// compared. The conformance harness gives the guest USERPROFILE=C:\work and
// a profile without its folders; the fixture first sets USERPROFILE,
// APPDATA and LOCALAPPDATA from the profile, as a logon would, and creates
// the profile folders the probe names (Desktop, Documents, the roaming and
// local application data, CD Burning), which a Windows profile has (run r3
// cdburn-exists yes); on Windows that changes nothing. Rules instead of an exact match (D348):
// - ITEMS: an ID list by its HRESULT and its items' type bytes, not their
//   sizes: minwine's folder items hold the name only, Windows' also its
//   short name and times (the root and drive items have Windows' sizes);
// - SKIP: the list sizes that follow from that; the virtual folders other
//   than the desktop and This PC (the recycle bin, the control panel, the
//   network: E_FAIL here, as their paths), the Documents library delegate
//   item and its parsing name (minwine's Documents is its path), the fonts
//   folder's item flags, the system folder's native spelling of its path;
//   the interfaces and handlers a minimal IShellItem does not have
//   (IShellItem2, IPersistIDList, a separate IUnknown identity,
//   BHID_SFObject, BHID_Stream).
// Output: "FAIL <line> | want <r3 line>" for a difference, "<family>:
// ok|fail" per family, "m9 shell idlist: pass|fail"; the exit code is the
// failures (at most 255).

#define PROBE_EXE L"m9_shell_idlist_probe.exe"
#define R_ITEMS 2

static const struct {
    const char *prefix;
    int rule;
} RULES[] = {
    {"ilgetsize ", 1},
    {"ilclone-size ", 1},
    {"location-personal ", 1},
    {"location-fonts ", 1},
    {"location-bitbucket ", 1},
    {"location-controls ", 1},
    {"location-network ", 1},
    {"kfidl-documents ", 1},
    {"kfidl-documents-default-path ", 1},
    {"kfidl-documents-dont-verify ", 1},
    {"kfidl-path-system ", 1},
    {"kfidl-recycle-bin ", 1},
    {"kfidl-path-recycle-bin ", 1},
    {"kfidl-control-panel ", 1},
    {"kfidl-path-control-panel ", 1},
    {"item-qi-iunknown ", 1},
    {"item-qi-ishellitem2 ", 1},
    {"item-qi-ipersistidlist ", 1},
    {"item-bind-sfobject ", 1},
    {"item-bind-stream ", 1},
    {"item-name-documents-parentrelativeparsing ", 1},
    {"item-recycle-bin ", 1},
    {"windows-idlist ", R_ITEMS},
    {"location-", R_ITEMS},
    {"special-", R_ITEMS},
    {"kfidl-", R_ITEMS},
    {0, 0},
};

static int rule_match(int rule, const char *g, unsigned gn, const char *w, unsigned wn);

/// Native run r3's stdout, unedited.
static const char NATIVE[] = {
#embed "../../docs/m9-evidence/task22-shell-idlist-probe-r3-windows/m9_shell_idlist_probe-stdout.txt"
    , 0};

#include "probecmp.h"

/// `s` without its items' sizes: "<cb>:<type>" keeps ":<type>", "size=<n>"
/// is left out. Returns the length written to `d` (at most `cap`).
static unsigned types_only(const char *s, unsigned n, char *d, unsigned cap) {
    unsigned k = 0, i = 0;
    while (i < n) {
        unsigned j = i;
        while (j < n && s[j] != ' ')
            j++;
        // The token s[i..j).
        unsigned t = i;
        while (t < j && s[t] >= '0' && s[t] <= '9')
            t++;
        int sized = t > i && t < j && s[t] == ':';
        int total = j - i >= 5 && same_n(s + i, 5, "size=", 5);
        if (!total) {
            for (unsigned c = sized ? t : i; c < j && k < cap; c++)
                d[k++] = s[c];
            if (k < cap)
                d[k++] = ' ';
        }
        i = j < n ? j + 1 : j;
    }
    return k;
}

static int rule_match(int rule, const char *g, unsigned gn, const char *w, unsigned wn) {
    if (rule == R_ITEMS) {
        static char a[512], b[512];
        unsigned an = types_only(g, gn, a, sizeof a), bn = types_only(w, wn, b, sizeof b);
        return same_n(a, an, b, bn);
    }
    return same_n(g, gn, w, wn);
}

typedef HRESULT(WINAPI *kfpath_fn)(const GUID *, DWORD, HANDLE, PWSTR *);

/// Set `name` to `base` followed by `tail`.
static void set_env(const WCHAR *name, const WCHAR *base, const WCHAR *tail) {
    static WCHAR v[MAX_PATH + 64];
    unsigned n = 0;
    while (base[n] && n < MAX_PATH) {
        v[n] = base[n];
        n++;
    }
    for (unsigned k = 0; tail[k] && n < MAX_PATH + 63; k++)
        v[n++] = tail[k];
    v[n] = 0;
    SetEnvironmentVariableW(name, v);
}

/// The logon environment from the profile, then the profile's folders.
static void logon(void) {
    static const GUID PROFILE = {0x5E6C858F, 0x0E22, 0x4760, {0x9A, 0xFE, 0xEA, 0x33, 0x17, 0xB6, 0x71, 0x73}};
    static const GUID MADE[] = {
        {0xB4BFCC3A, 0xDB2C, 0x424C, {0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41}}, // Desktop
        {0xFDD39AD0, 0x238F, 0x46AF, {0xAD, 0xB4, 0x6C, 0x85, 0x48, 0x03, 0x69, 0xC7}}, // Documents
        {0x3EB685DB, 0x65F9, 0x4CF6, {0xA0, 0x3A, 0xE3, 0xEF, 0x65, 0x72, 0x9F, 0x3D}}, // RoamingAppData
        {0xF1B32785, 0x6FBA, 0x4FCF, {0x9D, 0x55, 0x7B, 0x8E, 0x7F, 0x15, 0x70, 0x91}}, // LocalAppData
        {0x9E52AB10, 0xF80D, 0x49DF, {0xAC, 0xB8, 0x43, 0x30, 0xF5, 0x68, 0x78, 0x55}}, // CDBurning
    };
    HMODULE m = LoadLibraryW(L"shell32.dll");
    kfpath_fn f = m ? (kfpath_fn)(void *)GetProcAddress(m, "SHGetKnownFolderPath") : 0;
    PWSTR p = 0;
    if (!f || f(&PROFILE, 0x4000, 0, &p) != 0 || !p) {
        out("FAIL logon no profile\n");
        failures++;
        return;
    }
    set_env(L"USERPROFILE", p, L"");
    set_env(L"APPDATA", p, L"\\AppData\\Roaming");
    set_env(L"LOCALAPPDATA", p, L"\\AppData\\Local");
    set_env(L"TEMP", p, L"\\AppData\\Local\\Temp");
    set_env(L"TMP", p, L"\\AppData\\Local\\Temp");
    for (unsigned i = 0; i < sizeof MADE / sizeof MADE[0]; i++) {
        PWSTR q = 0;
        // KF_FLAG_CREATE.
        if (f(&MADE[i], 0x8000, 0, &q) != 0) {
            out("FAIL logon folder ");
            dec(i);
            out(" not made\n");
            failures++;
        }
    }
}

void entry(void) {
    logon();
    probe_fixture("m9 shell idlist");
}
