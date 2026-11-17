// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 22 follow-up (D348, amending D325): an observation-only probe of
// the shell ID-list rows on native Windows: SHGetFolderLocation,
// SHGetSpecialFolderLocation, SHGetKnownFolderIDList and
// SHGetKnownFolderItem, with the companions a program needs to use their
// answers (ILFree, ILGetSize, ILClone, ILIsEqual, SHGetPathFromIDListW/A/Ex)
// and the IShellItem a known-folder item is (QueryInterface,
// GetDisplayName, GetAttributes, GetParent, Compare, BindToHandler), in a
// COM-initialized thread (Task 22's probe, native run r2, saw
// CO_E_NOTINITIALIZED there). Task 22's probe already printed every
// FOLDERID's and CSIDL's ID-list shape (docs/m9-evidence/
// task22-shell-probe-r2-windows); this one prints what using them gives.
// No verdict and no golden: every line is "observe <name> <value...>" and
// the program exits 0. Paths print as relations to SHGetKnownFolderPath's
// ("same-as-path"), names as text, ID lists as their item sizes and type
// bytes. Every shell32 and ole32 function is resolved at run time
// ("observe missing <name>").
//
// Families, each in its own thread (regprobe.h's runner, at most 60 s):
// il, location, idlist, path, item, item-virtual.

#include "m9probe.h"
#include <initguid.h>
#include <knownfolders.h>
#include <shlobj.h>
#include <shobjidl.h>

#pragma clang diagnostic ignored "-Wcast-function-type-mismatch"
#pragma clang diagnostic ignored "-Wcast-function-type"

static HMODULE shell32_, ole32_;
#define SF(name) ((__typeof__(&name))(void *)resolve(shell32_, #name))
#define OF(name) ((__typeof__(&name))(void *)resolve(ole32_, #name))

DEFINE_GUID(BOGUS_ID, 0x12345678, 0x1234, 0x1234, 0x12, 0x34, 0x12, 0x34, 0x12, 0x34, 0x12, 0x34);
DEFINE_GUID(IID_IShellItem_, 0x43826d1e, 0xe718, 0x42ee, 0xbc, 0x55, 0xa1, 0xe2, 0x61, 0xc3, 0x7b, 0xfe);
DEFINE_GUID(IID_IShellItem2_, 0x7e9fb0d3, 0x919f, 0x4307, 0xab, 0x2e, 0x9b, 0x18, 0x60, 0x31, 0x0c, 0x93);
DEFINE_GUID(IID_IUnknown_, 0x00000000, 0x0000, 0x0000, 0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46);
DEFINE_GUID(IID_IPersistIDList_, 0x1079acfc, 0x29bd, 0x11d3, 0x8e, 0x0d, 0x00, 0xc0, 0x4f, 0x68, 0x37, 0xd5);
DEFINE_GUID(IID_IShellFolder_, 0x000214e6, 0x0000, 0x0000, 0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46);
DEFINE_GUID(BHID_SFObject_, 0x3981e224, 0xf559, 0x11d3, 0x8e, 0x3a, 0x00, 0xc0, 0x4f, 0x68, 0x37, 0xd5);
DEFINE_GUID(BHID_Stream_, 0x1cebb3ab, 0x7c10, 0x499a, 0xa4, 0x17, 0x92, 0xca, 0x16, 0xc4, 0xcb, 0x83);
DEFINE_GUID(CLSID_MyComputer_, 0x20d04fe0, 0x3aea, 0x1069, 0xa2, 0xd8, 0x08, 0x00, 0x2b, 0x30, 0x30, 0x9d);

static WCHAR wb[1024], wb2[1024];
static char ab_[1024];

/// "items: <cb>:<type> ... size=<n>" of an ID list.
static void put_idl(const void *pidl) {
    const unsigned char *p = (const unsigned char *)pidl;
    out("items:");
    unsigned total = 0;
    for (int i = 0; i < 64; i++) {
        unsigned cb = p[0] | (p[1] << 8);
        if (!cb)
            break;
        out(" ");
        dec(cb);
        out(":");
        hex(p[2]);
        total += cb;
        p += cb;
    }
    out(" size=");
    dec(total + 2);
}

static void obs_idl(const char *a, const char *b, HRESULT hr, const void *pidl) {
    head(a, b);
    hex((unsigned)hr);
    out(" ");
    if (pidl == (void *)(ULONG_PTR)0x1234)
        out("unchanged");
    else if (!pidl)
        out("null");
    else
        put_idl(pidl);
    out("\n");
}

/// The first item's GUID (a root item's, bytes 4..19) is My Computer's?
static int root_is_computer(const void *pidl) {
    const unsigned char *p = (const unsigned char *)pidl;
    if ((p[0] | (p[1] << 8)) != 20 || p[2] != 0x1f)
        return 0;
    const unsigned char *g = (const unsigned char *)&CLSID_MyComputer_;
    for (int i = 0; i < 16; i++)
        if (p[4 + i] != g[i])
            return 0;
    return 1;
}

static int path_of(const GUID *id, WCHAR *d) {
    PWSTR p = 0;
    if (SF(SHGetKnownFolderPath)(id, 0, 0, &p) != 0 || !p)
        return 0;
    wput(d, p);
    OF(CoTaskMemFree)(p);
    return 1;
}

// ------------------------------------------------------------ il

static void family_il(void) {
    RE("ilgetsize-null", "", SF(ILGetSize)(0));
    REX("ilclone-null", "", SF(ILClone)(0));
    SF(ILFree)(0);
    obs_s("ilfree-null", "", "returned");
    PIDLIST_ABSOLUTE p = (PIDLIST_ABSOLUTE)(ULONG_PTR)0x1234;
    HRESULT hr = SF(SHGetKnownFolderIDList)(&FOLDERID_Windows, 0, 0, &p);
    obs_idl("windows-idlist", "", hr, p);
    if (hr != 0)
        return;
    obs("windows-root-is-computer", "", root_is_computer(p));
    const unsigned char *b = (const unsigned char *)p;
    unsigned c0 = b[0] | (b[1] << 8);
    // The drive item: its text.
    obs_bytes("windows-drive-item-text", "", b + c0 + 3, 3);
    RE("ilgetsize", "", SF(ILGetSize)(p));
    PIDLIST_ABSOLUTE c = SF(ILClone)(p);
    obs("ilclone-nonnull", "", c != 0);
    obs("ilclone-other-block", "", c != p);
    obs("ilclone-size", "", SF(ILGetSize)(c));
    RE("ilisequal-clone", "", SF(ILIsEqual)(p, c));
    PIDLIST_ABSOLUTE s = 0;
    SF(SHGetKnownFolderIDList)(&FOLDERID_System, 0, 0, &s);
    RE("ilisequal-other", "", SF(ILIsEqual)(p, s));
    RE("ilisequal-null-a", "", SF(ILIsEqual)(0, p));
    RE("ilisequal-null-both", "", SF(ILIsEqual)(0, 0));
    IMalloc *m = 0;
    OF(CoGetMalloc)(1, &m);
    if (m) {
        obs("ilclone-didalloc", "", m->lpVtbl->DidAlloc(m, c));
        obs_s("ilclone-alloc-size", "", m->lpVtbl->GetSize(m, c) >= SF(ILGetSize)(c) ? "ge-ilsize" : "lt-ilsize");
    }
    // The empty list (the desktop).
    static const unsigned short empty = 0;
    RE("ilgetsize-empty", "", SF(ILGetSize)((PCIDLIST_ABSOLUTE)&empty));
    PIDLIST_ABSOLUTE ec = SF(ILClone)((PCIDLIST_ABSOLUTE)&empty);
    obs_idl("ilclone-empty", "", 0, ec);
    SF(ILFree)(ec);
    SF(ILFree)(c);
    SF(ILFree)(s);
    OF(CoTaskMemFree)(p);
}

// ------------------------------------------------------------ location

static void loc(const char *name, HWND w, int csidl, HANDLE tok, DWORD reserved) {
    PIDLIST_ABSOLUTE p = (PIDLIST_ABSOLUTE)(ULONG_PTR)0x1234;
    HRESULT hr = SF(SHGetFolderLocation)(w, csidl, tok, reserved, &p);
    obs_idl("location", name, hr, p);
    if (hr == 0 && p && p != (void *)(ULONG_PTR)0x1234)
        SF(ILFree)(p);
}

static void special(const char *name, int csidl) {
    PIDLIST_ABSOLUTE p = (PIDLIST_ABSOLUTE)(ULONG_PTR)0x1234;
    HRESULT hr = SF(SHGetSpecialFolderLocation)(0, csidl, &p);
    obs_idl("special", name, hr, p);
    if (hr == 0 && p && p != (void *)(ULONG_PTR)0x1234)
        SF(ILFree)(p);
}

static void family_location(void) {
    loc("windows", 0, CSIDL_WINDOWS, 0, 0);
    loc("windows-reserved1", 0, CSIDL_WINDOWS, 0, 1);
    loc("windows-token-minus1", 0, CSIDL_WINDOWS, (HANDLE)(LONG_PTR)-1, 0);
    loc("windows-hwnd", (HWND)0x1234, CSIDL_WINDOWS, 0, 0);
    loc("windows-flag-create", 0, CSIDL_WINDOWS | CSIDL_FLAG_CREATE, 0, 0);
    loc("windows-flag-dont-verify", 0, CSIDL_WINDOWS | CSIDL_FLAG_DONT_VERIFY, 0, 0);
    loc("desktop", 0, CSIDL_DESKTOP, 0, 0);
    loc("drives", 0, CSIDL_DRIVES, 0, 0);
    loc("personal", 0, CSIDL_PERSONAL, 0, 0);
    loc("appdata", 0, CSIDL_APPDATA, 0, 0);
    loc("local-appdata", 0, CSIDL_LOCAL_APPDATA, 0, 0);
    loc("profile", 0, CSIDL_PROFILE, 0, 0);
    loc("system", 0, CSIDL_SYSTEM, 0, 0);
    loc("program-files", 0, CSIDL_PROGRAM_FILES, 0, 0);
    loc("fonts", 0, CSIDL_FONTS, 0, 0);
    loc("bitbucket", 0, CSIDL_BITBUCKET, 0, 0);
    loc("controls", 0, CSIDL_CONTROLS, 0, 0);
    loc("network", 0, CSIDL_NETWORK, 0, 0);
    loc("unknown-0c", 0, 0x0c, 0, 0);
    loc("unknown-ff", 0, 0xff, 0, 0);
    loc("negative", 0, -1, 0, 0);
    loc("flag-per-user-init", 0, CSIDL_APPDATA | CSIDL_FLAG_PER_USER_INIT, 0, 0);
    loc("flag-no-alias", 0, CSIDL_PERSONAL | CSIDL_FLAG_NO_ALIAS, 0, 0);
    loc("flag-bogus", 0, CSIDL_WINDOWS | 0x1000, 0, 0);
    loc("cdburn-area", 0, CSIDL_CDBURN_AREA, 0, 0);
    __try {
        HRESULT hr = SF(SHGetFolderLocation)(0, CSIDL_WINDOWS, 0, 0, 0);
        obs_hex("location-null-out", "", (unsigned)hr);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("location-null-out", "exception", GetExceptionCode());
    }
    special("windows", CSIDL_WINDOWS);
    special("desktop", CSIDL_DESKTOP);
    special("drives", CSIDL_DRIVES);
    special("unknown-0c", 0x0c);
    special("flag-create", CSIDL_WINDOWS | CSIDL_FLAG_CREATE);
    __try {
        HRESULT hr = SF(SHGetSpecialFolderLocation)(0, CSIDL_WINDOWS, 0);
        obs_hex("special-null-out", "", (unsigned)hr);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("special-null-out", "exception", GetExceptionCode());
    }
    // A folder that does not exist yet: CSIDL_FLAG_CREATE makes it?
    PWSTR cur = 0;
    SF(SHGetKnownFolderPath)(&FOLDERID_CDBurning, 0, 0, &cur);
    if (cur) {
        DWORD a = GetFileAttributesW(cur);
        obs_s("cdburn-exists", "", a == INVALID_FILE_ATTRIBUTES ? "no" : "yes");
        OF(CoTaskMemFree)(cur);
    }
}

// ------------------------------------------------------------ idlist

static void kfidl(const char *name, const GUID *id, DWORD flags, HANDLE tok) {
    PIDLIST_ABSOLUTE p = (PIDLIST_ABSOLUTE)(ULONG_PTR)0x1234;
    HRESULT hr = SF(SHGetKnownFolderIDList)(id, flags, tok, &p);
    obs_idl("kfidl", name, hr, p);
    if (hr == 0 && p && p != (void *)(ULONG_PTR)0x1234) {
        BOOL ok = SF(SHGetPathFromIDListW)(p, wb);
        int have = path_of(id, wb2);
        head("kfidl-path", name);
        dec(ok);
        out(" ");
        out(!ok ? "-" : have && weq(wb, wb2) ? "same-as-path" : "other");
        out("\n");
        SF(ILFree)(p);
    }
}

static void family_idlist(void) {
    kfidl("windows", &FOLDERID_Windows, 0, 0);
    kfidl("system", &FOLDERID_System, 0, 0);
    kfidl("profile", &FOLDERID_Profile, 0, 0);
    kfidl("documents", &FOLDERID_Documents, 0, 0);
    kfidl("desktop", &FOLDERID_Desktop, 0, 0);
    kfidl("local-appdata", &FOLDERID_LocalAppData, 0, 0);
    kfidl("program-files", &FOLDERID_ProgramFiles, 0, 0);
    kfidl("computer", &FOLDERID_ComputerFolder, 0, 0);
    kfidl("recycle-bin", &FOLDERID_RecycleBinFolder, 0, 0);
    kfidl("control-panel", &FOLDERID_ControlPanelFolder, 0, 0);
    kfidl("bogus", &BOGUS_ID, 0, 0);
    kfidl("windows-default-path", &FOLDERID_Windows, KF_FLAG_DEFAULT_PATH, 0);
    kfidl("documents-default-path", &FOLDERID_Documents, KF_FLAG_DEFAULT_PATH, 0);
    kfidl("documents-no-alias", &FOLDERID_Documents, KF_FLAG_NO_ALIAS, 0);
    kfidl("documents-dont-verify", &FOLDERID_Documents, KF_FLAG_DONT_VERIFY, 0);
    kfidl("documents-not-parent-relative", &FOLDERID_Documents, KF_FLAG_NOT_PARENT_RELATIVE, 0);
    kfidl("windows-create", &FOLDERID_Windows, KF_FLAG_CREATE, 0);
    kfidl("windows-simple-idlist", &FOLDERID_Windows, KF_FLAG_SIMPLE_IDLIST, 0);
    kfidl("windows-bogus-flag", &FOLDERID_Windows, 0x1, 0);
    kfidl("windows-token-minus1", &FOLDERID_Windows, 0, (HANDLE)(LONG_PTR)-1);
    kfidl("windows-token-bad", &FOLDERID_Windows, 0, (HANDLE)0x1234);
    kfidl("cdburning", &FOLDERID_CDBurning, 0, 0);
    kfidl("cdburning-dont-verify", &FOLDERID_CDBurning, KF_FLAG_DONT_VERIFY, 0);
}

// ------------------------------------------------------------ path

static void family_path(void) {
    PIDLIST_ABSOLUTE p = 0;
    SF(SHGetKnownFolderIDList)(&FOLDERID_Windows, 0, 0, &p);
    path_of(&FOLDERID_Windows, wb2);
    fill(wb, sizeof wb, 0x55);
    RK("path-w", "", SF(SHGetPathFromIDListW)(p, wb));
    obs_s("path-w-text", "", weq(wb, wb2) ? "same-as-path" : "other");
    fill(ab_, sizeof ab_, 0x55);
    RK("path-a", "", SF(SHGetPathFromIDListA)(p, ab_));
    head("path-a-text", "");
    {
        int same = 1;
        for (unsigned i = 0;; i++) {
            if ((WCHAR)(unsigned char)ab_[i] != wb2[i]) {
                same = 0;
                break;
            }
            if (!ab_[i])
                break;
        }
        out(same ? "same-as-path" : "other");
    }
    out("\n");
    unsigned n = wlen(wb2);
    obs("path-length", "", n);
    fill(wb, sizeof wb, 0x55);
    RK("path-ex-max", "", SF(SHGetPathFromIDListEx)(p, wb, MAX_PATH, 0));
    fill(wb, sizeof wb, 0x55);
    RK("path-ex-exact", "", SF(SHGetPathFromIDListEx)(p, wb, n + 1, 0));
    obs_s("path-ex-exact-text", "", weq(wb, wb2) ? "same-as-path" : "other");
    fill(wb, sizeof wb, 0x55);
    RK("path-ex-short", "", SF(SHGetPathFromIDListEx)(p, wb, n, 0));
    obs_hex("path-ex-short-unit0", "", wb[0]);
    obs_hex("path-ex-short-unit-last", "", n ? wb[n - 1] : 0);
    fill(wb, sizeof wb, 0x55);
    RK("path-ex-zero", "", SF(SHGetPathFromIDListEx)(p, wb, 0, 0));
    obs_hex("path-ex-zero-unit0", "", wb[0]);
    fill(wb, sizeof wb, 0x55);
    RK("path-ex-altname", "", SF(SHGetPathFromIDListEx)(p, wb, MAX_PATH, GPFIDL_ALTNAME));
    fill(wb, sizeof wb, 0x55);
    RK("path-ex-uncprinter", "", SF(SHGetPathFromIDListEx)(p, wb, MAX_PATH, GPFIDL_UNCPRINTER));
    fill(wb, sizeof wb, 0x55);
    RK("path-ex-bogus-flag", "", SF(SHGetPathFromIDListEx)(p, wb, MAX_PATH, 0x100));
    // The empty list is the desktop.
    static const unsigned short empty = 0;
    fill(wb, sizeof wb, 0x55);
    RK("path-w-empty", "", SF(SHGetPathFromIDListW)((PCIDLIST_ABSOLUTE)&empty, wb));
    path_of(&FOLDERID_Desktop, wb2);
    obs_s("path-w-empty-text", "", weq(wb, wb2) ? "same-as-desktop" : "other");
    // A virtual folder: no path.
    PIDLIST_ABSOLUTE v = 0;
    SF(SHGetKnownFolderIDList)(&FOLDERID_ComputerFolder, 0, 0, &v);
    if (v) {
        fill(wb, sizeof wb, 0x55);
        RK("path-w-computer", "", SF(SHGetPathFromIDListW)(v, wb));
        obs_hex("path-w-computer-unit0", "", wb[0]);
        fill(wb, sizeof wb, 0x55);
        RK("path-ex-computer", "", SF(SHGetPathFromIDListEx)(v, wb, MAX_PATH, 0));
        SF(ILFree)(v);
    }
    // The root and drive items alone: "C:\".
    const unsigned char *b = (const unsigned char *)p;
    unsigned c0 = b[0] | (b[1] << 8), c1 = b[c0] | (b[c0 + 1] << 8);
    unsigned char drive[128];
    zero(drive, sizeof drive);
    if (c0 + c1 + 2 <= sizeof drive) {
        cp_(drive, b, c0 + c1);
        fill(wb, sizeof wb, 0x55);
        RK("path-w-drive", "", SF(SHGetPathFromIDListW)((PCIDLIST_ABSOLUTE)drive, wb));
        obs_name("path-w-drive-text", "", wb, wlen(wb) < 64 ? wlen(wb) : 0);
    }
    fill(wb, sizeof wb, 0x55);
    __try {
        BOOL r = SF(SHGetPathFromIDListW)(0, wb);
        obs2("path-w-null", "", r, wb[0]);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("path-w-null", "exception", GetExceptionCode());
    }
    __try {
        BOOL r = SF(SHGetPathFromIDListW)(p, 0);
        obs("path-w-null-buffer", "", r);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("path-w-null-buffer", "exception", GetExceptionCode());
    }
    SF(ILFree)(p);
}

// ------------------------------------------------------------ item

static void name_of(const char *tag, IShellItem *si, SIGDN form, const WCHAR *path) {
    PWSTR n = (PWSTR)(ULONG_PTR)0x1234;
    HRESULT hr = si->lpVtbl->GetDisplayName(si, form, &n);
    head("item-name", tag);
    hex((unsigned)hr);
    out(" ");
    if (n == (PWSTR)(ULONG_PTR)0x1234)
        out("unchanged");
    else if (!n)
        out("null");
    else {
        if (path && weq(n, path))
            out("same-as-path");
        else
            put_name(n, wlen(n) < 200 ? wlen(n) : 0);
        IMalloc *m = 0;
        OF(CoGetMalloc)(1, &m);
        out(" didalloc=");
        dec(m ? m->lpVtbl->DidAlloc(m, n) : -1);
        OF(CoTaskMemFree)(n);
    }
    out("\n");
}

static void qi(const char *tag, IUnknown *u, const GUID *iid) {
    void *o = (void *)(ULONG_PTR)0x1234;
    HRESULT hr = u->lpVtbl->QueryInterface(u, iid, &o);
    head("item-qi", tag);
    hex((unsigned)hr);
    out(" ");
    out(o == (void *)(ULONG_PTR)0x1234 ? "unchanged" : o == 0 ? "null" : o == (void *)u ? "same" : "other");
    out("\n");
    if (hr == 0 && o)
        ((IUnknown *)o)->lpVtbl->Release((IUnknown *)o);
}

static void com_init(void) {
    HRESULT hr = OF(CoInitializeEx)(0, COINIT_APARTMENTTHREADED);
    obs_hex("coinit", "", (unsigned)hr);
}

static void family_item(void) {
    com_init();
    IShellItem *si = (IShellItem *)(ULONG_PTR)0x1234;
    HRESULT hr = SF(SHGetKnownFolderItem)(&FOLDERID_Windows, 0, 0, &IID_IShellItem_, (void **)&si);
    head("item-windows", "");
    hex((unsigned)hr);
    out(si == (IShellItem *)(ULONG_PTR)0x1234 ? " unchanged" : si ? " valid" : " null");
    out("\n");
    if (hr != 0 || !si || si == (IShellItem *)(ULONG_PTR)0x1234) {
        OF(CoUninitialize)();
        return;
    }
    path_of(&FOLDERID_Windows, wb2);
    name_of("filesyspath", si, SIGDN_FILESYSPATH, wb2);
    name_of("desktopabsoluteparsing", si, SIGDN_DESKTOPABSOLUTEPARSING, wb2);
    name_of("desktopabsoluteediting", si, SIGDN_DESKTOPABSOLUTEEDITING, wb2);
    name_of("parentrelativeparsing", si, SIGDN_PARENTRELATIVEPARSING, wb2);
    name_of("parentrelativeediting", si, SIGDN_PARENTRELATIVEEDITING, wb2);
    name_of("normaldisplay", si, SIGDN_NORMALDISPLAY, wb2);
    name_of("parentrelative", si, SIGDN_PARENTRELATIVE, wb2);
    name_of("parentrelativeforaddressbar", si, SIGDN_PARENTRELATIVEFORADDRESSBAR, wb2);
    name_of("url", si, SIGDN_URL, wb2);
    name_of("bogus", si, (SIGDN)0x12345, wb2);
    __try {
        HRESULT h2 = si->lpVtbl->GetDisplayName(si, SIGDN_FILESYSPATH, 0);
        obs_hex("item-name-null-out", "", (unsigned)h2);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("item-name-null-out", "exception", GetExceptionCode());
    }
    SFGAOF a = 0x55555555;
    hr = si->lpVtbl->GetAttributes(si, SFGAO_FILESYSTEM | SFGAO_FOLDER | SFGAO_FILESYSANCESTOR, &a);
    obs2("item-attributes-fs", "", (unsigned)hr, a);
    a = 0x55555555;
    hr = si->lpVtbl->GetAttributes(si, SFGAO_FOLDER, &a);
    obs2("item-attributes-folder", "", (unsigned)hr, a);
    a = 0x55555555;
    hr = si->lpVtbl->GetAttributes(si, SFGAO_STREAM | SFGAO_LINK, &a);
    obs2("item-attributes-stream-link", "", (unsigned)hr, a);
    a = 0x55555555;
    hr = si->lpVtbl->GetAttributes(si, 0, &a);
    obs2("item-attributes-zero", "", (unsigned)hr, a);
    a = 0x55555555;
    hr = si->lpVtbl->GetAttributes(si, 0xFFFFFFFF, &a);
    obs_hex("item-attributes-all-hr", "", (unsigned)hr);
    obs_hex("item-attributes-all-fs-folder-bits", "", a & (SFGAO_FILESYSTEM | SFGAO_FOLDER | SFGAO_FILESYSANCESTOR));
    qi("iunknown", (IUnknown *)si, &IID_IUnknown_);
    qi("ishellitem", (IUnknown *)si, &IID_IShellItem_);
    qi("ishellitem2", (IUnknown *)si, &IID_IShellItem2_);
    qi("ipersistidlist", (IUnknown *)si, &IID_IPersistIDList_);
    qi("bogus", (IUnknown *)si, &BOGUS_ID);
    // Reference counts.
    ULONG r1 = si->lpVtbl->AddRef(si);
    ULONG r2 = si->lpVtbl->Release(si);
    obs2("item-addref-release", "", r1, r2);
    // Parents up to the root.
    IShellItem *cur = si;
    cur->lpVtbl->AddRef(cur);
    for (int i = 0; i < 8; i++) {
        IShellItem *up = (IShellItem *)(ULONG_PTR)0x1234;
        hr = cur->lpVtbl->GetParent(cur, &up);
        head("item-parent", num(i));
        hex((unsigned)hr);
        out(up == (IShellItem *)(ULONG_PTR)0x1234 ? " unchanged" : up ? " valid" : " null");
        if (hr == 0 && up && up != (IShellItem *)(ULONG_PTR)0x1234) {
            PWSTR n = 0;
            out(" parsing=");
            if (up->lpVtbl->GetDisplayName(up, SIGDN_DESKTOPABSOLUTEPARSING, &n) == 0 && n) {
                // A path of the profile prints as a relation (no user name).
                path_of(&FOLDERID_Desktop, wb);
                if (weq(n, wb))
                    out("same-as-desktop-path");
                else
                    put_name(n, wlen(n) < 200 ? wlen(n) : 0);
                OF(CoTaskMemFree)(n);
            } else
                out("-");
            n = 0;
            out(" filesys=");
            HRESULT fh = up->lpVtbl->GetDisplayName(up, SIGDN_FILESYSPATH, &n);
            hex((unsigned)fh);
            if (n)
                OF(CoTaskMemFree)(n);
            out("\n");
            cur->lpVtbl->Release(cur);
            cur = up;
            continue;
        }
        out("\n");
        break;
    }
    cur->lpVtbl->Release(cur);
    // Compare.
    IShellItem *s2 = 0, *sys = 0;
    SF(SHGetKnownFolderItem)(&FOLDERID_Windows, 0, 0, &IID_IShellItem_, (void **)&s2);
    SF(SHGetKnownFolderItem)(&FOLDERID_System, 0, 0, &IID_IShellItem_, (void **)&sys);
    if (s2 && sys) {
        int order = 0x5555;
        hr = si->lpVtbl->Compare(si, s2, SICHINT_DISPLAY, &order);
        obs2("item-compare-same-display", "", (unsigned)hr, order);
        order = 0x5555;
        hr = si->lpVtbl->Compare(si, s2, SICHINT_CANONICAL, &order);
        obs2("item-compare-same-canonical", "", (unsigned)hr, order);
        order = 0x5555;
        hr = si->lpVtbl->Compare(si, sys, SICHINT_DISPLAY, &order);
        obs_hex("item-compare-other-hr", "", (unsigned)hr);
        obs_s("item-compare-other-order", "", order == 0x5555 ? "unchanged" : order < 0 ? "negative" : order > 0 ? "positive" : "zero");
        order = 0x5555;
        hr = sys->lpVtbl->Compare(sys, si, SICHINT_DISPLAY, &order);
        obs_s("item-compare-reverse-order", "", order == 0x5555 ? "unchanged" : order < 0 ? "negative" : order > 0 ? "positive" : "zero");
        order = 0x5555;
        hr = si->lpVtbl->Compare(si, sys, SICHINT_TEST_FILESYSPATH_IF_NOT_EQUAL, &order);
        obs_hex("item-compare-test-filesyspath-hr", "", (unsigned)hr);
        __try {
            hr = si->lpVtbl->Compare(si, 0, SICHINT_DISPLAY, &order);
            obs_hex("item-compare-null", "", (unsigned)hr);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("item-compare-null", "exception", GetExceptionCode());
        }
        s2->lpVtbl->Release(s2);
        sys->lpVtbl->Release(sys);
    }
    // BindToHandler.
    void *o = (void *)(ULONG_PTR)0x1234;
    hr = si->lpVtbl->BindToHandler(si, 0, &BHID_SFObject_, &IID_IShellFolder_, &o);
    obs_hex("item-bind-sfobject", "", (unsigned)hr);
    if (hr == 0 && o)
        ((IUnknown *)o)->lpVtbl->Release((IUnknown *)o);
    o = (void *)(ULONG_PTR)0x1234;
    hr = si->lpVtbl->BindToHandler(si, 0, &BHID_Stream_, &IID_IUnknown_, &o);
    head("item-bind-stream", "");
    hex((unsigned)hr);
    out(o == (void *)(ULONG_PTR)0x1234 ? " unchanged" : o ? " valid" : " null");
    out("\n");
    if (hr == 0 && o && o != (void *)(ULONG_PTR)0x1234)
        ((IUnknown *)o)->lpVtbl->Release((IUnknown *)o);
    o = (void *)(ULONG_PTR)0x1234;
    hr = si->lpVtbl->BindToHandler(si, 0, &BOGUS_ID, &IID_IUnknown_, &o);
    head("item-bind-bogus", "");
    hex((unsigned)hr);
    out(o == (void *)(ULONG_PTR)0x1234 ? " unchanged" : o ? " valid" : " null");
    out("\n");
    si->lpVtbl->Release(si);
    // Other interfaces and arguments.
    IUnknown *u = (IUnknown *)(ULONG_PTR)0x1234;
    hr = SF(SHGetKnownFolderItem)(&FOLDERID_Windows, 0, 0, &IID_IUnknown_, (void **)&u);
    obs_hex("item-iunknown", "", (unsigned)hr);
    if (hr == 0 && u)
        u->lpVtbl->Release(u);
    u = (IUnknown *)(ULONG_PTR)0x1234;
    hr = SF(SHGetKnownFolderItem)(&FOLDERID_Windows, 0, 0, &BOGUS_ID, (void **)&u);
    head("item-bogus-iid", "");
    hex((unsigned)hr);
    out(u == (IUnknown *)(ULONG_PTR)0x1234 ? " unchanged" : u ? " valid" : " null");
    out("\n");
    u = (IUnknown *)(ULONG_PTR)0x1234;
    hr = SF(SHGetKnownFolderItem)(&BOGUS_ID, 0, 0, &IID_IShellItem_, (void **)&u);
    head("item-bogus-folder", "");
    hex((unsigned)hr);
    out(u == (IUnknown *)(ULONG_PTR)0x1234 ? " unchanged" : u ? " valid" : " null");
    out("\n");
    u = (IUnknown *)(ULONG_PTR)0x1234;
    hr = SF(SHGetKnownFolderItem)(&FOLDERID_CDBurning, 0, 0, &IID_IShellItem_, (void **)&u);
    obs_hex("item-cdburning", "", (unsigned)hr);
    if (hr == 0 && u)
        u->lpVtbl->Release(u);
    u = (IUnknown *)(ULONG_PTR)0x1234;
    hr = SF(SHGetKnownFolderItem)(&FOLDERID_Windows, KF_FLAG_DEFAULT_PATH, 0, &IID_IShellItem_, (void **)&u);
    obs_hex("item-default-path", "", (unsigned)hr);
    if (hr == 0 && u)
        u->lpVtbl->Release(u);
    __try {
        hr = SF(SHGetKnownFolderItem)(&FOLDERID_Windows, 0, 0, &IID_IShellItem_, 0);
        obs_hex("item-null-out", "", (unsigned)hr);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("item-null-out", "exception", GetExceptionCode());
    }
    // The documents folder and its names.
    IShellItem *d = 0;
    hr = SF(SHGetKnownFolderItem)(&FOLDERID_Documents, 0, 0, &IID_IShellItem_, (void **)&d);
    obs_hex("item-documents", "", (unsigned)hr);
    if (hr == 0 && d) {
        path_of(&FOLDERID_Documents, wb2);
        name_of("documents-filesyspath", d, SIGDN_FILESYSPATH, wb2);
        name_of("documents-parentrelativeparsing", d, SIGDN_PARENTRELATIVEPARSING, wb2);
        name_of("documents-normaldisplay", d, SIGDN_NORMALDISPLAY, wb2);
        name_of("documents-desktopabsoluteparsing", d, SIGDN_DESKTOPABSOLUTEPARSING, wb2);
        d->lpVtbl->Release(d);
    }
    // The system folder's parsing name (no special item there).
    IShellItem *sy = 0;
    hr = SF(SHGetKnownFolderItem)(&FOLDERID_System, 0, 0, &IID_IShellItem_, (void **)&sy);
    if (hr == 0 && sy) {
        path_of(&FOLDERID_System, wb2);
        name_of("system-parentrelativeparsing", sy, SIGDN_PARENTRELATIVEPARSING, wb2);
        name_of("system-normaldisplay", sy, SIGDN_NORMALDISPLAY, wb2);
        sy->lpVtbl->Release(sy);
    }
    OF(CoUninitialize)();
}

static void family_item_virtual(void) {
    com_init();
    IShellItem *si = 0;
    HRESULT hr = SF(SHGetKnownFolderItem)(&FOLDERID_ComputerFolder, 0, 0, &IID_IShellItem_, (void **)&si);
    obs_hex("item-computer", "", (unsigned)hr);
    if (hr == 0 && si) {
        name_of("computer-filesyspath", si, SIGDN_FILESYSPATH, 0);
        name_of("computer-desktopabsoluteparsing", si, SIGDN_DESKTOPABSOLUTEPARSING, 0);
        name_of("computer-parentrelativeparsing", si, SIGDN_PARENTRELATIVEPARSING, 0);
        name_of("computer-normaldisplay", si, SIGDN_NORMALDISPLAY, 0);
        SFGAOF a = 0;
        hr = si->lpVtbl->GetAttributes(si, SFGAO_FILESYSTEM | SFGAO_FOLDER | SFGAO_FILESYSANCESTOR, &a);
        obs2("item-computer-attributes", "", (unsigned)hr, a);
        IShellItem *up = (IShellItem *)(ULONG_PTR)0x1234;
        hr = si->lpVtbl->GetParent(si, &up);
        head("item-computer-parent", "");
        hex((unsigned)hr);
        out(up == (IShellItem *)(ULONG_PTR)0x1234 ? " unchanged" : up ? " valid" : " null");
        out("\n");
        if (hr == 0 && up && up != (IShellItem *)(ULONG_PTR)0x1234) {
            IShellItem *top = (IShellItem *)(ULONG_PTR)0x1234;
            HRESULT h2 = up->lpVtbl->GetParent(up, &top);
            head("item-desktop-parent", "");
            hex((unsigned)h2);
            out(top == (IShellItem *)(ULONG_PTR)0x1234 ? " unchanged" : top ? " valid" : " null");
            out("\n");
            path_of(&FOLDERID_Desktop, wb2);
            name_of("desktop-filesyspath", up, SIGDN_FILESYSPATH, wb2);
            name_of("desktop-desktopabsoluteparsing", up, SIGDN_DESKTOPABSOLUTEPARSING, wb2);
            up->lpVtbl->Release(up);
        }
        si->lpVtbl->Release(si);
    }
    hr = SF(SHGetKnownFolderItem)(&FOLDERID_Desktop, 0, 0, &IID_IShellItem_, (void **)&si);
    obs_hex("item-desktop", "", (unsigned)hr);
    if (hr == 0 && si) {
        path_of(&FOLDERID_Desktop, wb2);
        name_of("desktopfolder-filesyspath", si, SIGDN_FILESYSPATH, wb2);
        name_of("desktopfolder-desktopabsoluteparsing", si, SIGDN_DESKTOPABSOLUTEPARSING, wb2);
        IShellItem *up = (IShellItem *)(ULONG_PTR)0x1234;
        hr = si->lpVtbl->GetParent(si, &up);
        head("item-desktopfolder-parent", "");
        hex((unsigned)hr);
        out(up == (IShellItem *)(ULONG_PTR)0x1234 ? " unchanged" : up ? " valid" : " null");
        out("\n");
        if (hr == 0 && up && up != (IShellItem *)(ULONG_PTR)0x1234)
            up->lpVtbl->Release(up);
        si->lpVtbl->Release(si);
    }
    hr = SF(SHGetKnownFolderItem)(&FOLDERID_RecycleBinFolder, 0, 0, &IID_IShellItem_, (void **)&si);
    obs_hex("item-recycle-bin", "", (unsigned)hr);
    if (hr == 0 && si)
        si->lpVtbl->Release(si);
    // Without COM.
    OF(CoUninitialize)();
}

static void family_nocom(void) {
    IShellItem *si = (IShellItem *)(ULONG_PTR)0x1234;
    HRESULT hr = SF(SHGetKnownFolderItem)(&FOLDERID_Windows, 0, 0, &IID_IShellItem_, (void **)&si);
    head("item-without-com", "");
    hex((unsigned)hr);
    out(si == (IShellItem *)(ULONG_PTR)0x1234 ? " unchanged" : si ? " valid" : " null");
    out("\n");
    if (hr == 0 && si && si != (IShellItem *)(ULONG_PTR)0x1234)
        si->lpVtbl->Release(si);
    PIDLIST_ABSOLUTE p = 0;
    hr = SF(SHGetKnownFolderIDList)(&FOLDERID_Windows, 0, 0, &p);
    obs_hex("kfidl-without-com", "", (unsigned)hr);
    if (p)
        SF(ILFree)(p);
}

void entry(void) {
    tr_init();
    shell32_ = LoadLibraryW(L"shell32.dll");
    ole32_ = LoadLibraryW(L"ole32.dll");
    obs_s("shell32", "", shell32_ ? "loaded" : "absent");
    if (fam("il", family_il) && fam("location", family_location) && fam("idlist", family_idlist) &&
        fam("path", family_path) && fam("nocom", family_nocom) && fam("item", family_item) &&
        fam("item-virtual", family_item_virtual))
        out("observe done\n");
    ExitProcess(0);
}
