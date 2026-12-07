// level: kernel32-only
// link: shell32 ole32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M9 Task 46 follow-up (D748): SHAddToRecentDocs writes a shell link
// ([MS-SHLLINK]) into the Recent folder (FOLDERID_Recent), as SumatraPDF's
// AddPathToRecentDocs uses it.
//
// - SHARD_PATHW with a full path and SHARD_PATHA with a relative one: the
//   link `<name>.lnk` appears in the Recent folder, and its bytes are a
//   shell link: HeaderSize 0x4C, LinkCLSID, LinkFlags HasLinkInfo |
//   HasWorkingDir | IsUnicode, the target's attributes, write time and
//   size, ShowCommand SW_SHOWNORMAL, a LinkInfo whose LocalBasePath is the
//   full path in the code page (and LocalBasePathUnicode when the code
//   page cannot hold it), the parent folder as WORKING_DIR, the terminal
//   block.
// - Adding a changed file again replaces its link (the new size).
// - A directory gets a link with FILE_ATTRIBUTE_DIRECTORY.
// - SHARD_PIDL and SHARD_APPIDINFOIDLIST (SHGetKnownFolderIDList's list),
//   SHARD_SHELLITEM and SHARD_APPIDINFO (SHGetKnownFolderItem's item):
//   the folder's link.
// - No link: a missing file, an .exe, a drive root, SHARD_LINK, an unknown
//   form. The last error is the caller's afterwards.
// - pv NULL deletes the folder's shell links and leaves a file that is not
//   one (even named .lnk), another file and a subfolder.
//
// Self-checking (D49): "FAIL <name> ..." for each difference and the
// failure count as the exit code. The rules are Learn's and MS-SHLLINK's,
// minwine's own where D748 says inferred; no native run has been made, so
// there are no goldens. Names and relations only: no host paths.

#include "k32.h"
#include <initguid.h>
#include <knownfolders.h>
#include <shlobj.h>
#include <shobjidl.h>

static int failures;

static void expect(const char *name, long long got, long long want) {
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

static DWORD wlen(const WCHAR *s) {
    DWORD n = 0;
    while (s[n])
        n++;
    return n;
}

static void wcopy(WCHAR *d, const WCHAR *s) {
    while ((*d++ = *s++))
        ;
}

static void wcat(WCHAR *d, const WCHAR *s) {
    wcopy(d + wlen(d), s);
}

static WCHAR recent[MAX_PATH];
static WCHAR work[MAX_PATH];
static WCHAR scratch[MAX_PATH * 2];
static BYTE link[8192];
static DWORD link_len;

static DWORD rd32(DWORD at) {
    return link[at] | link[at + 1] << 8 | link[at + 2] << 16 | (DWORD)link[at + 3] << 24;
}

static WORD rd16(DWORD at) {
    return (WORD)(link[at] | link[at + 1] << 8);
}

// `Recent\<name>` into scratch.
static WCHAR *in_recent(const WCHAR *name) {
    wcopy(scratch, recent);
    wcat(scratch, L"\\");
    wcat(scratch, name);
    return scratch;
}

static int exists(const WCHAR *path) {
    return GetFileAttributesW(path) != INVALID_FILE_ATTRIBUTES;
}

// Read Recent\<name> into `link`; 0 if it is not there.
static int read_link(const WCHAR *name) {
    HANDLE h = CreateFileW(in_recent(name), GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if (h == INVALID_HANDLE_VALUE)
        return 0;
    link_len = 0;
    ReadFile(h, link, sizeof link, &link_len, 0);
    CloseHandle(h);
    return 1;
}

static void write_file(const WCHAR *path, const char *data) {
    HANDLE h = CreateFileW(path, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DWORD n = 0, done;
    while (data[n])
        n++;
    WriteFile(h, data, n, &done, 0);
    CloseHandle(h);
}

static const BYTE clsid[16] = {0x01, 0x14, 0x02, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46};

// The attributes MS-SHLLINK keeps (D748 §4).
static DWORD masked(DWORD a) {
    a &= 0x7FB7;
    return a != FILE_ATTRIBUTE_NORMAL ? a & ~(DWORD)FILE_ATTRIBUTE_NORMAL : a;
}

static char ansi[MAX_PATH * 3];
static WCHAR full[MAX_PATH];

// Check the link Recent\<name> against the target `path`.
static void check_link(const char *tag, const WCHAR *name, const WCHAR *path) {
    if (!read_link(name)) {
        failures++;
        out("FAIL ");
        out(tag);
        out(" no link\n");
        return;
    }
    GetFullPathNameW(path, MAX_PATH, full, 0);
    WIN32_FILE_ATTRIBUTE_DATA fad;
    GetFileAttributesExW(full, GetFileExInfoStandard, &fad);
    out(tag);
    out("\n");
    expect("header-size", rd32(0), 0x4C);
    int clsid_ok = 1;
    for (int i = 0; i < 16; i++)
        clsid_ok &= link[4 + i] == clsid[i];
    expect("clsid", clsid_ok, 1);
    expect("link-flags", rd32(0x14), 0x92);
    expect("attributes", rd32(0x18), masked(fad.dwFileAttributes));
    expect("write-time-low", rd32(0x2C), fad.ftLastWriteTime.dwLowDateTime);
    expect("write-time-high", rd32(0x30), fad.ftLastWriteTime.dwHighDateTime);
    expect("file-size", rd32(0x34), fad.nFileSizeLow);
    expect("show-command", rd32(0x3C), SW_SHOWNORMAL);
    expect("reserved", rd16(0x42) | rd32(0x44) | rd32(0x48), 0);
    // LinkInfo at 0x4C.
    DWORD li = 0x4C, li_size = rd32(li), li_header = rd32(li + 4);
    expect("linkinfo-flags", rd32(li + 8), 1);
    expect("linkinfo-volume-offset", rd32(li + 12), li_header);
    expect("linkinfo-network", rd32(li + 20), 0);
    BOOL used = FALSE;
    int n = WideCharToMultiByte(CP_ACP, 0, full, -1, ansi, sizeof ansi, 0, &used);
    expect("linkinfo-header", li_header, used ? 0x24 : 0x1C);
    DWORD base = li + rd32(li + 16);
    int base_ok = n > 0;
    for (int i = 0; base_ok && i < n; i++)
        base_ok = link[base + i] == (BYTE)ansi[i];
    expect("local-base-path", base_ok, 1);
    expect("common-path-suffix", link[li + rd32(li + 24)], 0);
    if (li_header >= 0x24) {
        DWORD u = li + rd32(li + 28);
        int ok = 1;
        DWORD k = 0;
        for (; full[k]; k++)
            ok &= rd16(u + 2 * k) == full[k];
        expect("local-base-path-unicode", ok && rd16(u + 2 * k) == 0, 1);
    }
    expect("volume-drive-type", rd32(li + li_header + 4), DRIVE_FIXED);
    // WORKING_DIR: the parent folder, Unicode, counted.
    DWORD wd = li + li_size, count = rd16(wd);
    DWORD parent = wlen(full);
    while (parent && full[parent - 1] != '\\')
        parent--;
    if (parent > 3)
        parent--;
    expect("working-dir-count", count, parent);
    int wd_ok = count == parent;
    for (DWORD i = 0; wd_ok && i < count; i++)
        wd_ok = rd16(wd + 2 + 2 * i) == full[i];
    expect("working-dir", wd_ok, 1);
    expect("terminal-block", rd32(wd + 2 + 2 * count), 0);
    expect("link-length", link_len, wd + 2 + 2 * count + 4);
}

static void expect_none(const char *tag, const WCHAR *name) {
    if (exists(in_recent(name))) {
        failures++;
        out("FAIL ");
        out(tag);
        out(" made a link\n");
    }
}

// The last component of `p`, `.lnk` added, into `out`.
static void link_name_of(const WCHAR *p, WCHAR *out) {
    DWORD n = wlen(p);
    while (n && p[n - 1] == '\\')
        n--;
    DWORD s = n;
    while (s && p[s - 1] != '\\')
        s--;
    DWORD i = 0;
    for (; s < n; s++)
        out[i++] = p[s];
    out[i] = 0;
    wcat(out, L".lnk");
}

static WCHAR name_a[MAX_PATH], name_b[MAX_PATH];

static void forms(void) {
    // SHARD_PIDL and SHARD_APPIDINFOIDLIST: RoamingAppData's list.
    PWSTR roaming = 0;
    SHGetKnownFolderPath(&FOLDERID_RoamingAppData, KF_FLAG_CREATE, 0, &roaming);
    link_name_of(roaming, name_a);
    PIDLIST_ABSOLUTE pidl = 0;
    expect("idlist", SHGetKnownFolderIDList(&FOLDERID_RoamingAppData, 0, 0, &pidl), S_OK);
    DeleteFileW(in_recent(name_a));
    SHAddToRecentDocs(SHARD_PIDL, pidl);
    check("pidl-link", exists(in_recent(name_a)));
    expect("pidl-link", exists(in_recent(name_a)), 1);
    if (read_link(name_a))
        expect("pidl-attributes", rd32(0x18) & FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_DIRECTORY);
    DeleteFileW(in_recent(name_a));
    SHARDAPPIDINFOIDLIST idl = {pidl, L"Minwine.Test.Recent"};
    SHAddToRecentDocs(SHARD_APPIDINFOIDLIST, &idl);
    expect("appidinfoidlist-link", exists(in_recent(name_a)), 1);
    DeleteFileW(in_recent(name_a));
    CoTaskMemFree(pidl);
    CoTaskMemFree(roaming);

    // SHARD_SHELLITEM and SHARD_APPIDINFO: LocalAppData's item.
    PWSTR local = 0;
    SHGetKnownFolderPath(&FOLDERID_LocalAppData, KF_FLAG_CREATE, 0, &local);
    link_name_of(local, name_b);
    IShellItem *item = 0;
    expect("item", SHGetKnownFolderItem(&FOLDERID_LocalAppData, 0, 0, &IID_IShellItem, (void **)&item), S_OK);
    if (!item) {
        CoTaskMemFree(local);
        return;
    }
    DeleteFileW(in_recent(name_b));
    SHAddToRecentDocs(SHARD_SHELLITEM, item);
    check("shellitem-link", exists(in_recent(name_b)));
    expect("shellitem-link", exists(in_recent(name_b)), 1);
    DeleteFileW(in_recent(name_b));
    SHARDAPPIDINFO info = {item, L"Minwine.Test.Recent"};
    SHAddToRecentDocs(SHARD_APPIDINFO, &info);
    expect("appidinfo-link", exists(in_recent(name_b)), 1);
    DeleteFileW(in_recent(name_b));
    item->lpVtbl->Release(item);
    CoTaskMemFree(local);
}

static WCHAR path[MAX_PATH];

static WCHAR *in_work(const WCHAR *name) {
    wcopy(path, work);
    wcat(path, L"\\");
    wcat(path, name);
    return path;
}

void entry(void) {
    // SHGetKnownFolderItem's item needs COM (forms()).
    CoInitializeEx(0, COINIT_APARTMENTTHREADED);
    PWSTR r = 0;
    expect("recent-folder", SHGetKnownFolderPath(&FOLDERID_Recent, KF_FLAG_CREATE, 0, &r), S_OK);
    if (!r) {
        out("t46 recent docs: no Recent folder\n");
        ExitProcess(1);
    }
    wcopy(recent, r);
    CoTaskMemFree(r);
    // Start from an empty list, without the leftovers of an earlier run.
    SHAddToRecentDocs(SHARD_PATHW, 0);
    DeleteFileW(in_recent(L"t46-keep.txt"));
    DeleteFileW(in_recent(L"t46-fake.lnk"));
    RemoveDirectoryW(in_recent(L"t46-sub"));

    GetFullPathNameW(L"t46rd", MAX_PATH, work, 0);
    CreateDirectoryW(work, 0);
    CreateDirectoryW(in_work(L"sub"), 0);
    write_file(in_work(L"alpha.txt"), "hello");
    write_file(in_work(L"delta.txt"), "delta");
    write_file(in_work(L"setup.exe"), "MZ");
    write_file(in_work(L"omega.txt"), "omega");
    write_file(in_work(L"\u03b1\u03b2.txt"), "greek");

    // SHARD_PATHW, a full path.
    SHAddToRecentDocs(SHARD_PATHW, in_work(L"alpha.txt"));
    check_link("pathw", L"alpha.txt.lnk", in_work(L"alpha.txt"));
    // SHARD_PATHA, a relative path.
    SHAddToRecentDocs(SHARD_PATHA, "t46rd\\delta.txt");
    check_link("patha", L"delta.txt.lnk", in_work(L"delta.txt"));
    // A name the code page cannot hold: the Unicode offsets.
    SHAddToRecentDocs(SHARD_PATHW, in_work(L"\u03b1\u03b2.txt"));
    check_link("unicode", L"\u03b1\u03b2.txt.lnk", in_work(L"\u03b1\u03b2.txt"));
    // Added again after a change: the link is replaced.
    write_file(in_work(L"alpha.txt"), "hello again");
    SHAddToRecentDocs(SHARD_PATHW, in_work(L"alpha.txt"));
    check_link("replaced", L"alpha.txt.lnk", in_work(L"alpha.txt"));
    expect("replaced-size", rd32(0x34), 11);
    // A directory.
    SHAddToRecentDocs(SHARD_PATHW, in_work(L"sub"));
    check("directory-link", read_link(L"sub.lnk"));
    if (read_link(L"sub.lnk"))
        expect("directory-attributes", rd32(0x18) & FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_DIRECTORY);

    // No link, and the caller's last error kept.
    SetLastError(1234);
    SHAddToRecentDocs(SHARD_PATHW, in_work(L"missing.txt"));
    expect("last-error", GetLastError(), 1234);
    expect_none("missing", L"missing.txt.lnk");
    SHAddToRecentDocs(SHARD_PATHW, in_work(L"setup.exe"));
    expect_none("exe", L"setup.exe.lnk");
    SHAddToRecentDocs(SHARD_LINK, in_work(L"omega.txt"));
    SHAddToRecentDocs(0x99, in_work(L"omega.txt"));
    expect_none("link-and-unknown", L"omega.txt.lnk");
    SHAddToRecentDocs(SHARD_PATHW, L"C:\\");
    expect_none("root", L"C.lnk");
    expect_none("root", L"C:.lnk");
    expect_none("root", L".lnk");

    forms();

    // NULL: the shell links go; a file that is not one (even named
    // .lnk), another file and a subfolder stay.
    write_file(in_recent(L"t46-keep.txt"), "keep");
    write_file(in_recent(L"t46-fake.lnk"), "not a shell link, though named like one; long enough to read 76 bytes...");
    CreateDirectoryW(in_recent(L"t46-sub"), 0);
    SHAddToRecentDocs(SHARD_PATHW, 0);
    expect("clear-alpha", exists(in_recent(L"alpha.txt.lnk")), 0);
    expect("clear-delta", exists(in_recent(L"delta.txt.lnk")), 0);
    expect("clear-unicode", exists(in_recent(L"\u03b1\u03b2.txt.lnk")), 0);
    expect("clear-sub", exists(in_recent(L"sub.lnk")), 0);
    expect("clear-keeps-file", exists(in_recent(L"t46-keep.txt")), 1);
    expect("clear-keeps-fake", exists(in_recent(L"t46-fake.lnk")), 1);
    expect("clear-keeps-folder", exists(in_recent(L"t46-sub")), 1);
    DeleteFileW(in_recent(L"t46-keep.txt"));
    DeleteFileW(in_recent(L"t46-fake.lnk"));
    RemoveDirectoryW(in_recent(L"t46-sub"));

    for (const WCHAR *const *f = (const WCHAR *const[]){L"alpha.txt", L"delta.txt", L"setup.exe", L"omega.txt",
                                                       L"\u03b1\u03b2.txt", 0};
         *f; f++)
        DeleteFileW(in_work(*f));
    RemoveDirectoryW(in_work(L"sub"));
    RemoveDirectoryW(work);
    CoUninitialize();
    out(failures ? "t46 recent docs: failures\n" : "t46 recent docs: ok\n");
    ExitProcess(failures);
}
