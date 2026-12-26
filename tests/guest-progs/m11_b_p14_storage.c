// level: crt
// link: ole32
//
// M11, D1318, self-checking: compound files through IStorage and IStream, by Learn's pages: making, opening,
// the STGM combinations, sharing, transactions, enumeration, copies, byte
// arrays in memory, and files that are damaged or no compound files.
#include "m11_b_p14.h"

#define RW (STGM_READWRITE | STGM_SHARE_EXCLUSIVE)
#define RD (STGM_READ | STGM_SHARE_EXCLUSIVE)
#define NEW (RW | STGM_CREATE)

static void put(IStorage *s, const WCHAR *name, const void *data, ULONG n) {
    IStream *t = NULL;
    ULONG done = 0;
    HRESULT r = IStorage_CreateStream(s, name, NEW, 0, 0, &t);
    if (SUCCEEDED(r))
        r = IStream_Write(t, data, n, &done);
    if (r != S_OK || done != n) {
        printf("put %ls: FAIL %08lx\n", name, (unsigned long)r);
        fails++;
    }
    if (t)
        IStream_Release(t);
}

static int holds(IStorage *s, const WCHAR *name, const void *data, ULONG n) {
    IStream *t = NULL;
    char buf[64] = {0};
    ULONG got = 0;
    if (FAILED(IStorage_OpenStream(s, name, NULL, RD, 0, &t)))
        return 0;
    HRESULT r = IStream_Read(t, buf, sizeof buf, &got);
    IStream_Release(t);
    return r == S_OK && got == n && memcmp(buf, data, n) == 0;
}

static int opens(IStorage *s, const WCHAR *name) {
    IStream *t = NULL;
    HRESULT r = IStorage_OpenStream(s, name, NULL, RD, 0, &t);
    if (t)
        IStream_Release(t);
    return r == S_OK;
}

static void streams(void) {
    const WCHAR *path = temp_name(L"mw-p14-streams.tmp");
    IStorage *s;
    IStream *t, *u;
    ULONG n;
    ULARGE_INTEGER at, big;
    LARGE_INTEGER to;
    STATSTG st;
    char buf[32];
    result("create", StgCreateDocfile(path, NEW, 0, &s), S_OK);
    result("create-stream", IStorage_CreateStream(s, L"Alpha", RW, 0, 0, &t), S_OK);
    result("write", IStream_Write(t, "ten bytes!", 10, &n), S_OK);
    check("written", n == 10);
    to.QuadPart = 4;
    result("seek-set", IStream_Seek(t, to, STREAM_SEEK_SET, &at), S_OK);
    check("position", at.QuadPart == 4);
    memset(buf, 0, sizeof buf);
    result("read-past-end", IStream_Read(t, buf, 32, &n), S_OK);
    check("read-rest", n == 6 && !memcmp(buf, "bytes!", 6));
    to.QuadPart = -3;
    result("seek-end", IStream_Seek(t, to, STREAM_SEEK_END, &at), S_OK);
    check("position-end", at.QuadPart == 7);
    to.QuadPart = -8;
    result("seek-before-start", IStream_Seek(t, to, STREAM_SEEK_CUR, &at), STG_E_INVALIDFUNCTION);
    result("clone", IStream_Clone(t, &u), S_OK);
    to.QuadPart = 0;
    IStream_Seek(u, to, STREAM_SEEK_CUR, &at);
    check("clone-position", at.QuadPart == 7);
    IStream_Seek(u, to, STREAM_SEEK_SET, NULL);
    IStream_Seek(t, to, STREAM_SEEK_CUR, &at);
    check("clone-own-position", at.QuadPart == 7);
    big.QuadPart = 5000;
    result("set-size", IStream_SetSize(t, big), S_OK);
    result("stat", IStream_Stat(u, &st, STATFLAG_DEFAULT), S_OK);
    check("stat-stream", st.type == STGTY_STREAM && st.cbSize.QuadPart == 5000 && !wcscmp(st.pwcsName, L"Alpha") &&
                             (st.grfMode & 0xff) == RW);
    CoTaskMemFree(st.pwcsName);
    result("stat-noname", IStream_Stat(u, &st, STATFLAG_NONAME), S_OK);
    check("stat-no-name", st.pwcsName == NULL);
    memset(buf, 1, sizeof buf);
    to.QuadPart = 4990;
    IStream_Seek(t, to, STREAM_SEEK_SET, NULL);
    IStream_Read(t, buf, 32, &n);
    check("grown-zero", n == 10 && buf[0] == 0 && buf[9] == 0 && buf[10] == 1);
    to.QuadPart = 0;
    IStream_Seek(t, to, STREAM_SEEK_SET, NULL);
    result("null-buffer", IStream_Read(t, NULL, 1, &n), STG_E_INVALIDPOINTER);
    IStream_Release(u);
    IStream *copy;
    IStorage_CreateStream(s, L"Beta", RW, 0, 0, &copy);
    big.QuadPart = 7;
    ULARGE_INTEGER r, w;
    result("copy-to", IStream_CopyTo(t, copy, big, &r, &w), S_OK);
    check("copied", r.QuadPart == 7 && w.QuadPart == 7);
    IStream_Release(copy);
    check("copy-holds", holds(s, L"Beta", "ten byt", 7));
    result("open-twice", IStorage_OpenStream(s, L"Alpha", NULL, RD, 0, &u), STG_E_ACCESSDENIED);
    IStream_Release(t);
    result("not-there", IStorage_OpenStream(s, L"Gamma", NULL, RD, 0, &u), STG_E_FILENOTFOUND);
    check("no-stream", u == NULL);
    result("exists", IStorage_CreateStream(s, L"BETA", RW, 0, 0, &u), STG_E_FILEALREADYEXISTS);
    result("long-name", IStorage_CreateStream(s, L"12345678901234567890123456789012", RW, 0, 0, &u), STG_E_INVALIDNAME);
    result("null-name", IStorage_CreateStream(s, NULL, RW, 0, 0, &u), STG_E_INVALIDNAME);
    result("null-out", IStorage_CreateStream(s, L"Gamma", RW, 0, 0, NULL), STG_E_INVALIDPOINTER);
    result("shared-element", IStorage_OpenStream(s, L"Beta", NULL, STGM_READ | STGM_SHARE_DENY_NONE, 0, &u),
           STG_E_INVALIDFUNCTION);
    result("open-read-only", IStorage_OpenStream(s, L"Beta", NULL, RD, 0, &t), S_OK);
    result("write-read-only", IStream_Write(t, "x", 1, &n), STG_E_ACCESSDENIED);
    IStream_Release(t);
    IStorage_CreateStream(s, L"Orphan", RW, 0, 0, &t);
    check("released", IStorage_Release(s) == 0);
    result("orphan", IStream_Write(t, "x", 1, &n), STG_E_REVERTED);
    IStream_Release(t);
    result("reopen", StgOpenStorage(path, NULL, RD, NULL, 0, &s), S_OK);
    check("kept", holds(s, L"beta", "ten byt", 7));
    result("create-in-read-only", IStorage_CreateStream(s, L"Gamma", RW, 0, 0, &t), STG_E_ACCESSDENIED);
    IStorage_Release(s);
    check("delete", DeleteFileW(path));
}

static void storages(void) {
    const WCHAR *path = temp_name(L"mw-p14-storages.tmp");
    static const CLSID class = {0x5a17c0de, 1, 2, {3, 4, 5, 6, 7, 8, 9, 10}};
    IStorage *s, *a, *b;
    STATSTG st;
    IUnknown *u;
    result("create-ex", StgCreateStorageEx(path, NEW, STGFMT_DOCFILE, 0, NULL, NULL, &IID_IStorage, (void **)&s), S_OK);
    result("set-class", IStorage_SetClass(s, &class), S_OK);
    result("set-state", IStorage_SetStateBits(s, 0xf0f0, 0xff00), S_OK);
    result("stat-root", IStorage_Stat(s, &st, STATFLAG_DEFAULT), S_OK);
    check("root", st.type == STGTY_STORAGE && IsEqualCLSID(&st.clsid, &class) && st.grfStateBits == 0xf000 &&
                      !wcsicmp(st.pwcsName, path));
    CoTaskMemFree(st.pwcsName);
    result("bad-stat-flag", IStorage_Stat(s, &st, 7), STG_E_INVALIDFLAG);
    result("root-storage", IStorage_QueryInterface(s, &IID_IRootStorage, (void **)&u), S_OK);
    IUnknown_Release(u);
    result("no-interface", IStorage_QueryInterface(s, &IID_IStream, (void **)&u), E_NOINTERFACE);
    result("substorage", IStorage_CreateStorage(s, L"Drawer", RW, 0, 0, &a), S_OK);
    result("not-root", IStorage_QueryInterface(a, &IID_IRootStorage, (void **)&u), E_NOINTERFACE);
    put(a, L"One", "1", 1);
    put(a, L"Two", "22", 2);
    result("nested", IStorage_CreateStorage(a, L"Inner", RW, 0, 0, &b), S_OK);
    put(b, L"Deep", "deep", 4);
    result("copy-into-child", IStorage_CopyTo(s, 0, NULL, NULL, b), STG_E_ACCESSDENIED);
    IStorage_Release(b);
    IStorage_Release(a);
    put(s, L"Zed", "zed", 3);

    IEnumSTATSTG *e, *f;
    STATSTG some[4];
    ULONG n;
    result("enum", IStorage_EnumElements(s, 0, NULL, 0, &e), S_OK);
    result("next-more", IEnumSTATSTG_Next(e, 4, some, &n), S_FALSE);
    // The order of the file: shorter names first.
    check("elements", n == 2 && !wcscmp(some[0].pwcsName, L"Zed") && some[0].type == STGTY_STREAM &&
                          some[0].cbSize.QuadPart == 3 && !wcscmp(some[1].pwcsName, L"Drawer") &&
                          some[1].type == STGTY_STORAGE);
    CoTaskMemFree(some[0].pwcsName);
    CoTaskMemFree(some[1].pwcsName);
    result("reset", IEnumSTATSTG_Reset(e), S_OK);
    result("skip", IEnumSTATSTG_Skip(e, 1), S_OK);
    result("clone-enum", IEnumSTATSTG_Clone(e, &f), S_OK);
    result("next-one", IEnumSTATSTG_Next(f, 1, some, NULL), S_OK);
    check("after-skip", !wcscmp(some[0].pwcsName, L"Drawer"));
    CoTaskMemFree(some[0].pwcsName);
    result("skip-too-far", IEnumSTATSTG_Skip(f, 1), S_FALSE);
    IEnumSTATSTG_Release(f);
    IEnumSTATSTG_Release(e);

    result("rename", IStorage_RenameElement(s, L"Zed", L"Zeta"), S_OK);
    check("renamed", holds(s, L"Zeta", "zed", 3) && !opens(s, L"Zed"));
    result("rename-missing", IStorage_RenameElement(s, L"Zed", L"Y"), STG_E_FILENOTFOUND);
    result("rename-onto", IStorage_RenameElement(s, L"Zeta", L"Drawer"), STG_E_FILEALREADYEXISTS);

    IStorage *d;
    result("temporary", StgCreateDocfile(NULL, NEW | STGM_DELETEONRELEASE, 0, &d), S_OK);
    IStorage_CreateStorage(d, L"Drawer", RW, 0, 0, &a);
    put(a, L"Old", "old", 3);
    put(a, L"One", "other", 5);
    IStorage_Release(a);
    WCHAR *skip[] = {L"Zeta", NULL};
    result("copy", IStorage_CopyTo(s, 0, NULL, skip, d), S_OK);
    IStorage_OpenStorage(d, L"Drawer", NULL, RD, NULL, 0, &a);
    check("merged", holds(a, L"Old", "old", 3) && holds(a, L"One", "1", 1) && holds(a, L"Two", "22", 2));
    result("copied-nested", IStorage_OpenStorage(a, L"Inner", NULL, RD, NULL, 0, &b), S_OK);
    check("copied-deep", holds(b, L"Deep", "deep", 4));
    IStorage_Release(b);
    IStorage_Release(a);
    check("skipped", !opens(d, L"Zeta"));
    IStorage_Stat(d, &st, STATFLAG_NONAME);
    check("copied-class", IsEqualCLSID(&st.clsid, &class) && st.grfStateBits == 0xf000);
    result("move", IStorage_MoveElementTo(s, L"Zeta", d, L"Moved", STGMOVE_MOVE), S_OK);
    check("moved", holds(d, L"Moved", "zed", 3) && !opens(s, L"Zeta"));
    result("move-to-itself", IStorage_MoveElementTo(s, L"Drawer", s, L"Drawer", STGMOVE_COPY), STG_E_ACCESSDENIED);
    result("move-storage", IStorage_MoveElementTo(s, L"Drawer", d, L"Second", STGMOVE_COPY), S_OK);
    result("copied-storage", IStorage_OpenStorage(d, L"Second", NULL, RD, NULL, 0, &a), S_OK);
    check("copied-storage-holds", holds(a, L"Two", "22", 2));
    IStorage_Release(a);
    IStorage_Release(d);

    result("destroy-open", IStorage_OpenStorage(s, L"Drawer", NULL, RW, NULL, 0, &a), S_OK);
    result("destroy", IStorage_DestroyElement(s, L"Drawer"), S_OK);
    IStream *t;
    result("destroyed", IStorage_OpenStream(a, L"One", NULL, RD, 0, &t), STG_E_REVERTED);
    IStorage_Release(a);
    result("destroy-again", IStorage_DestroyElement(s, L"Drawer"), STG_E_FILENOTFOUND);
    IStorage_Release(s);
    result("is-storage", StgIsStorageFile(path), S_OK);
    FILETIME ft = {0x12345680, 0x1c00000}, c;
    result("set-times", StgSetTimes(path, NULL, NULL, &ft), S_OK);
    HANDLE h = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    GetFileTime(h, NULL, NULL, &c);
    CloseHandle(h);
    check("times", !CompareFileTime(&ft, &c));
    DeleteFileW(path);
}

static void modes(void) {
    const WCHAR *path = temp_name(L"mw-p14-modes.tmp");
    IStorage *s, *t;
    result("deny-none-direct", StgCreateDocfile(path, STGM_READWRITE | STGM_CREATE | STGM_SHARE_DENY_NONE, 0, &s),
           STG_E_INVALIDFLAG);
    result("no-share", StgCreateDocfile(path, STGM_READWRITE | STGM_CREATE, 0, &s), STG_E_INVALIDFLAG);
    result("unknown-bits", StgCreateDocfile(path, NEW | 0x80, 0, &s), STG_E_INVALIDFLAG);
    result("reserved", StgCreateDocfile(path, NEW, 1, &s), STG_E_INVALIDPARAMETER);
    result("no-file", StgOpenStorage(path, NULL, RD, NULL, 0, &s), STG_E_FILENOTFOUND);
    result("no-path", StgOpenStorage(L"C:\\no such directory\\x", NULL, RD, NULL, 0, &s), STG_E_PATHNOTFOUND);
    result("no-name", StgOpenStorage(NULL, NULL, RD, NULL, 0, &s), STG_E_INVALIDNAME);
    result("make", StgCreateDocfile(path, RW, 0, &s), S_OK);
    result("in-use", StgOpenStorage(path, NULL, RD, NULL, 0, &t), STG_E_SHAREVIOLATION);
    IStorage_Release(s);
    result("make-again", StgCreateDocfile(path, RW, 0, &s), STG_E_FILEALREADYEXISTS);
    result("deny-write", StgOpenStorage(path, NULL, STGM_READ | STGM_SHARE_DENY_WRITE, NULL, 0, &s), S_OK);
    result("deny-write-too", StgOpenStorage(path, NULL, STGM_READ | STGM_SHARE_DENY_WRITE, NULL, 0, &t), S_OK);
    IStorage_Release(s);
    IStorage_Release(t);
    result("open-with-create", StgOpenStorage(path, NULL, NEW, NULL, 0, &s), STG_E_INVALIDFLAG);

    // Simple mode: streams alone.
    IStream *m;
    result("simple", StgCreateDocfile(path, NEW | STGM_SIMPLE, 0, &s), S_OK);
    result("simple-stream", IStorage_CreateStream(s, L"Only", NEW, 0, 0, &m), S_OK);
    IStream_Write(m, "only", 4, NULL);
    IStream_Release(m);
    result("simple-storage", IStorage_CreateStorage(s, L"Sub", NEW, 0, 0, &t), STG_E_INVALIDFUNCTION);
    result("simple-destroy", IStorage_DestroyElement(s, L"Only"), STG_E_INVALIDFUNCTION);
    result("simple-commit", IStorage_Commit(s, 0), S_OK);
    IStorage_Release(s);
    result("simple-reopen", StgOpenStorage(path, NULL, RD, NULL, 0, &s), S_OK);
    IStorage_Release(s);

    // Big sectors.
    STGOPTIONS o = {STGOPTIONS_VERSION, 0, 4096, NULL};
    result("big-sectors",
           StgCreateStorageEx(path, NEW, STGFMT_DOCFILE, 0, &o, NULL, &IID_IStorage, (void **)&s), S_OK);
    put(s, L"Small", "small", 5);
    IStorage_Release(s);
    result("big-reopen", StgOpenStorageEx(path, RD, STGFMT_STORAGE, 0, NULL, NULL, &IID_IStorage, (void **)&s), S_OK);
    check("big-holds", holds(s, L"Small", "small", 5));
    IStorage_Release(s);
    o.ulSectorSize = 1024;
    result("other-sectors",
           StgCreateStorageEx(path, NEW, STGFMT_DOCFILE, 0, &o, NULL, &IID_IStorage, (void **)&s),
           STG_E_INVALIDPARAMETER);
    result("any-create", StgCreateStorageEx(path, NEW, STGFMT_ANY, 0, NULL, NULL, &IID_IStorage, (void **)&s),
           STG_E_INVALIDPARAMETER);
    result("any-open", StgOpenStorageEx(path, RD, STGFMT_ANY, 0, NULL, NULL, &IID_IStorage, (void **)&s), S_OK);
    IStorage_Release(s);

    // Excluded elements are emptied.
    WCHAR *none[] = {L"Small", NULL};
    result("open-excluding", StgOpenStorage(path, NULL, RW, none, 0, &s), S_OK);
    check("excluded", holds(s, L"Small", "", 0));
    IStorage_Release(s);
    DeleteFileW(path);
}

static void transactions(void) {
    const WCHAR *path = temp_name(L"mw-p14-transactions.tmp");
    IStorage *s, *t, *sub;
    result("make-transacted", StgCreateDocfile(path, NEW | STGM_TRANSACTED, 0, &s), S_OK);
    put(s, L"First", "1", 1);
    result("commit", IStorage_Commit(s, STGC_DEFAULT), S_OK);
    put(s, L"Second", "2", 1);
    result("revert", IStorage_Revert(s), S_OK);
    check("reverted", opens(s, L"First") && !opens(s, L"Second"));
    IStorage_CreateStorage(s, L"Sub", NEW | STGM_TRANSACTED, 0, 0, &sub);
    put(sub, L"In", "in", 2);
    IStorage_Release(sub);
    result("open-sub", IStorage_OpenStorage(s, L"Sub", NULL, RW | STGM_TRANSACTED, NULL, 0, &sub), S_OK);
    check("sub-lost", !opens(sub, L"In"));
    put(sub, L"In", "in", 2);
    result("sub-commit", IStorage_Commit(sub, 0), S_OK);
    IStorage_Release(sub);
    IStorage_OpenStorage(s, L"Sub", NULL, RD, NULL, 0, &sub);
    check("sub-kept", holds(sub, L"In", "in", 2));
    IStorage_Revert(s);
    IStream *m;
    result("ended-by-revert", IStorage_OpenStream(sub, L"In", NULL, RD, 0, &m), STG_E_REVERTED);
    IStorage_Release(sub);
    put(s, L"Lost", "x", 1);
    IStorage_Release(s);
    StgOpenStorage(path, NULL, RD, NULL, 0, &s);
    check("only-committed", holds(s, L"First", "1", 1) && !opens(s, L"Lost") && !opens(s, L"Second"));
    IStorage_Release(s);

    // Two openings of one file: each sees what was committed when it opened.
    DWORD mode = STGM_READWRITE | STGM_TRANSACTED | STGM_SHARE_DENY_NONE;
    result("first-opening", StgOpenStorage(path, NULL, mode, NULL, 0, &s), S_OK);
    result("second-opening", StgOpenStorage(path, NULL, mode, NULL, 0, &t), S_OK);
    put(s, L"Theirs", "s", 1);
    result("first-commit", IStorage_Commit(s, STGC_ONLYIFCURRENT), S_OK);
    check("snapshot", !opens(t, L"Theirs"));
    put(t, L"Mine", "t", 1);
    result("not-current", IStorage_Commit(t, STGC_ONLYIFCURRENT), STG_E_NOTCURRENT);
    IStorage_Release(t);
    IStorage_Release(s);
    result("read-transacted", StgOpenStorage(path, NULL, STGM_READ | STGM_TRANSACTED | STGM_SHARE_DENY_WRITE, NULL, 0, &s),
           S_OK);
    check("first-kept", opens(s, L"Theirs") && !opens(s, L"Mine"));
    put(s, L"Draft", "d", 1);
    result("commit-read-only", IStorage_Commit(s, 0), STG_E_ACCESSDENIED);
    IStorage_Release(s);

    // A transacted replacement leaves the old file until it is committed.
    StgCreateDocfile(path, NEW | STGM_TRANSACTED, 0, &s);
    put(s, L"New", "n", 1);
    IStorage_Release(s);
    StgOpenStorage(path, NULL, RD, NULL, 0, &s);
    check("old-file-kept", opens(s, L"First"));
    IStorage_Release(s);

    const WCHAR *other = temp_name(L"mw-p14-switched.tmp");
    IRootStorage *r;
    StgOpenStorage(path, NULL, RW | STGM_TRANSACTED, NULL, 0, &s);
    put(s, L"Late", "late", 4);
    IStorage_QueryInterface(s, &IID_IRootStorage, (void **)&r);
    result("switch-to-file", IRootStorage_SwitchToFile(r, (LPOLESTR)other), S_OK);
    IRootStorage_Release(r);
    result("switched-commit", IStorage_Commit(s, 0), S_OK);
    IStorage_Release(s);
    StgOpenStorage(path, NULL, RD, NULL, 0, &s);
    check("old-without", !opens(s, L"Late"));
    IStorage_Release(s);
    StgOpenStorage(other, NULL, RD, NULL, 0, &s);
    check("new-with", opens(s, L"Late") && opens(s, L"First"));
    IStorage_Release(s);
    DeleteFileW(other);
    DeleteFileW(path);
}

static void byte_arrays(void) {
    ILockBytes *b;
    IStorage *s;
    HGLOBAL h = NULL;
    STATSTG st;
    ULARGE_INTEGER at = {{0}}, n;
    ULONG done;
    char buf[8];
    result("lock-bytes", CreateILockBytesOnHGlobal(NULL, TRUE, &b), S_OK);
    result("not-a-storage", StgIsStorageILockBytes(b), S_FALSE);
    at.QuadPart = 6;
    result("write-at", ILockBytes_WriteAt(b, at, "abc", 3, &done), S_OK);
    ILockBytes_Stat(b, &st, STATFLAG_NONAME);
    check("bytes-size", done == 3 && st.type == STGTY_LOCKBYTES && st.cbSize.QuadPart == 9);
    at.QuadPart = 7;
    result("read-at", ILockBytes_ReadAt(b, at, buf, 8, &done), S_OK);
    check("bytes-read", done == 2 && !memcmp(buf, "bc", 2));
    result("lock-region", ILockBytes_LockRegion(b, at, at, LOCK_WRITE), STG_E_INVALIDFUNCTION);
    result("needs-create", StgCreateDocfileOnILockBytes(b, RW, 0, &s), STG_E_FILEALREADYEXISTS);
    result("on-bytes", StgCreateDocfileOnILockBytes(b, NEW, 0, &s), S_OK);
    put(s, L"Data", "data", 4);
    IStorage_Release(s);
    result("is-storage-bytes", StgIsStorageILockBytes(b), S_OK);
    result("get-hglobal", GetHGlobalFromILockBytes(b, &h), S_OK);
    ILockBytes_Stat(b, &st, STATFLAG_NONAME);
    check("signature", GlobalSize(h) >= st.cbSize.QuadPart && *(DWORD *)GlobalLock(h) == 0xe011cfd0);
    GlobalUnlock(h);
    result("open-bytes", StgOpenStorageOnILockBytes(b, NULL, RD, NULL, 0, &s), S_OK);
    check("bytes-hold", holds(s, L"Data", "data", 4));
    check("bytes-refs", refs(b) > 1);
    IStorage_Release(s);
    check("bytes-released", refs(b) == 1);
    // STGM_CONVERT: the old bytes become a stream.
    n.QuadPart = 0;
    ILockBytes_SetSize(b, n);
    ILockBytes_WriteAt(b, n, "plain text", 10, &done);
    result("convert", StgCreateDocfileOnILockBytes(b, RW | STGM_CONVERT, 0, &s), STG_S_CONVERTED);
    check("converted", holds(s, L"CONTENTS", "plain text", 10));
    IStorage_Release(s);
    ILockBytes_Release(b);
}

static void damaged(void) {
    const WCHAR *path = temp_name(L"mw-p14-damaged.tmp");
    IStorage *s;
    HANDLE h;
    DWORD n;
    static unsigned char bytes[8192];
    h = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(h, "Not a compound file.", 20, &n, NULL);
    CloseHandle(h);
    result("no-storage", StgIsStorageFile(path), S_FALSE);
    result("open-other", StgOpenStorage(path, NULL, RD, NULL, 0, &s), STG_E_FILEALREADYEXISTS);
    check("no-object", s == NULL);
    StgCreateDocfile(path, NEW, 0, &s);
    put(s, L"Alpha", "alpha", 5);
    IStorage_Release(s);
    h = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    ReadFile(h, bytes, sizeof bytes, &n, NULL);
    check("whole-sectors", n >= 1024 && n % 512 == 0);
    // The first sector of the directory: a number past the end.
    SetFilePointer(h, 48, NULL, FILE_BEGIN);
    WriteFile(h, "\xf0\xff\xff\x0f", 4, &n, NULL);
    CloseHandle(h);
    HRESULT r = StgOpenStorage(path, NULL, RD, NULL, 0, &s);
    check("damaged-directory", FAILED(r) && HRESULT_FACILITY(r) == FACILITY_STORAGE && s == NULL);
    observe("damaged-directory", r);
    DeleteFileW(path);
}

int main(void) {
    CoInitialize(NULL);
    streams();
    storages();
    modes();
    transactions();
    byte_arrays();
    damaged();
    CoUninitialize();
    return finish();
}
