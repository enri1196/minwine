// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00 -DUNICODE
//
// M11 observation probe, for a native run: what D1119 to D1122 infer about
// loading, files, pipes, timers and the profile structures. It prints one
// `name value error` line for each question and checks nothing. No sound is
// played: Beep is called with refused frequencies only. The missing
// functions print "absent". It removes what it writes.
//
// Run 51620172278 ended at the wait on a bad handle with 0xC000070A
// (STATUS_THREADPOOL_HANDLE_EXCEPTION), and the sections after it did not run.
// The calls that can end the process now run in children of their own, whose
// exit code is the answer.

#include "k32.h"
#include <tlhelp32.h>

#define ALL (FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)

static FARPROC get(const char *name) {
    FARPROC p = GetProcAddress(GetModuleHandleW(L"kernel32.dll"), name);
    if (!p) {
        out(name);
        out(" absent\n");
    }
    return p;
}

/// `name value error`, the error 0 where the call left none.
static void line(const char *name, long long v) {
    DWORD e = GetLastError();
    out(name);
    out(" ");
    dec(v);
    out(" ");
    dec(e);
    out("\n");
    SetLastError(0);
}

static void handle(const char *name, HANDLE h) {
    line(name, h == INVALID_HANDLE_VALUE ? -1 : h != 0);
    if (h && h != INVALID_HANDLE_VALUE)
        CloseHandle(h);
    SetLastError(0);
}

static void write_file(const WCHAR *name, const char *data, DWORD n) {
    HANDLE h = CreateFileW(name, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DWORD w;
    WriteFile(h, data, n, &w, 0);
    CloseHandle(h);
    SetLastError(0);
}

/// What follows the program's name on the command line, or "".
static const WCHAR *argument(void) {
    const WCHAR *c = GetCommandLineW();
    if (*c == L'"') {
        for (c++; *c && *c != L'"'; c++)
            ;
        c += *c != 0;
    } else {
        while (*c && *c != L' ')
            c++;
    }
    while (*c == L' ')
        c++;
    return c;
}

/// Run this program with the argument `what` and print its exit code.
static void in_child(const char *what) {
    static WCHAR command[MAX_PATH + 40];
    static STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    command[0] = L'"';
    DWORD n = 1 + GetModuleFileNameW(0, command + 1, MAX_PATH);
    command[n++] = L'"';
    command[n++] = L' ';
    for (const char *c = what; *c; c++)
        command[n++] = (WCHAR)*c;
    command[n] = 0;
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
    si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    SetHandleInformation(si.hStdOutput, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    out("child-");
    if (!CreateProcessW(0, command, 0, 0, TRUE, 0, 0, 0, &si, &pi)) {
        line("did-not-start", 0);
        return;
    }
    DWORD code = 0;
    if (WaitForSingleObject(pi.hProcess, 30000) != WAIT_OBJECT_0)
        TerminateProcess(pi.hProcess, 0xDEAD);
    WaitForSingleObject(pi.hProcess, 10000);
    GetExitCodeProcess(pi.hProcess, &code);
    show(what, code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    SetLastError(0);
}

static VOID CALLBACK no_wait(PVOID p, BOOLEAN timeout) {
    (void)p, (void)timeout;
}

/// The calls of `in_child`.
static int child(const WCHAR *what) {
    HANDLE(WINAPI * wait)(HANDLE, WAITORTIMERCALLBACK, PVOID, ULONG, ULONG) =
        (void *)get("RegisterWaitForSingleObjectEx");
    HANDLE h = 0;
    // Told apart by their last letter.
    const WCHAR *end = what;
    while (*end)
        end++;
    switch (end == what ? 0 : end[-1]) {
    case L'n': // wait-never-open
        line("wait-bad-handle", wait && wait((HANDLE)0x1234, no_wait, 0, 10, WT_EXECUTEONLYONCE) != 0);
        break;
    case L'l': // wait-null
        line("wait-null-handle", wait && wait(0, no_wait, 0, 10, WT_EXECUTEONLYONCE) != 0);
        break;
    case L'd': // wait-closed
        h = CreateEventW(0, 0, 0, 0);
        CloseHandle(h);
        line("wait-closed-handle", wait && wait(h, no_wait, 0, 10, WT_EXECUTEONLYONCE) != 0);
        break;
    case L't': // wait-current
        line("wait-current-thread", wait && wait(GetCurrentThread(), no_wait, 0, 10, WT_EXECUTEONLYONCE) != 0);
        break;
    case L's': // wait-process
        line("wait-current-process", wait && wait(GetCurrentProcess(), no_wait, 0, 10, WT_EXECUTEONLYONCE) != 0);
        break;
    case L'r': // register-other: the older function
        line("register-bad-handle",
             RegisterWaitForSingleObject(&h, (HANDLE)0x1234, no_wait, 0, 10, WT_EXECUTEONLYONCE));
        break;
    default:
        return 0;
    }
    Sleep(200);
    line("wait-after", 1);
    ExitProcess(0);
}

static void data_files(void) {
    write_file(L"kp_bad.dll", "not an image", 12);
    line("datafile-missing", LoadLibraryExW(L"kp_none.dll", 0, LOAD_LIBRARY_AS_DATAFILE) != 0);
    line("datafile-missing-directory", LoadLibraryExW(L"C:\\kp_no\\a.dll", 0, LOAD_LIBRARY_AS_DATAFILE) != 0);
    line("datafile-bad", LoadLibraryExW(L"kp_bad.dll", 0, LOAD_LIBRARY_AS_DATAFILE) != 0);
    line("image-resource-bad", LoadLibraryExW(L"kp_bad.dll", 0, LOAD_LIBRARY_AS_IMAGE_RESOURCE) != 0);
    // A module this program has: its own handle, or a tagged one?
    HMODULE own = LoadLibraryExW(L"kernel32.dll", 0, LOAD_LIBRARY_AS_DATAFILE);
    line("datafile-loaded-tag", (ULONG_PTR)own & 3);
    line("datafile-loaded-is-the-module", own == GetModuleHandleW(L"kernel32.dll"));
    FreeLibrary(own);
    SetLastError(0);
    line("datafile-empty-name", LoadLibraryExW(L"", 0, LOAD_LIBRARY_AS_DATAFILE) != 0);
    // A system DLL this program has not loaded.
    HMODULE m = LoadLibraryExW(L"shell32.dll", 0, LOAD_LIBRARY_AS_DATAFILE);
    line("datafile-tag", (ULONG_PTR)m & 3);
    WCHAR b[MAX_PATH];
    line("datafile-GetModuleFileName", GetModuleFileNameW(m, b, MAX_PATH) != 0);
    line("datafile-GetProcAddress", GetProcAddress(m, "ShellExecuteW") != 0);
    line("datafile-string", FindResourceW(m, MAKEINTRESOURCEW(1), RT_STRING) != 0);
    line("datafile-FreeLibrary", FreeLibrary(m));
    line("datafile-FreeLibrary-again", FreeLibrary(m));
    m = LoadLibraryExW(L"shell32.dll", 0, LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE);
    line("both-tag", (ULONG_PTR)m & 3);
    FreeLibrary(m);
    DeleteFileW(L"kp_bad.dll");
    SetLastError(0);
}

static void files(void) {
    HANDLE(WINAPI * create3)(LPCWSTR, DWORD, DWORD, DWORD, void *) = (void *)get("CreateFile3");
    HANDLE(WINAPI * directory2)(LPCWSTR, DWORD, DWORD, DWORD, void *) = (void *)get("CreateDirectory2W");
    BOOL(WINAPI * delete2)(LPCWSTR, DWORD) = (void *)get("DeleteFile2W");
    BOOL(WINAPI * remove2)(LPCWSTR, DWORD) = (void *)get("RemoveDirectory2W");
    BOOL(WINAPI * by_name)(LPCWSTR, DWORD, void *, ULONG) = (void *)get("GetFileInformationByName");
    struct {
        DWORD size, attributes, flags, sqos;
        void *sa, *template;
    } p = {32, 0, 0x10000, 0, 0, 0};
    CreateDirectoryW(L"kp_dir", 0);
    write_file(L"kp_dir\\f.txt", "hello", 5);
    line("symlink-made", CreateSymbolicLinkW(L"kp_link", L"kp_dir", 3));
    if (create3) {
        handle("create3-through-link-disallowed", create3(L"kp_link\\f.txt", GENERIC_READ, ALL, OPEN_EXISTING, &p));
        p.flags = 0;
        p.size = 7;
        handle("create3-size-7", create3(L"kp_dir\\f.txt", GENERIC_READ, ALL, OPEN_EXISTING, &p));
        p.size = 40;
        handle("create3-size-40", create3(L"kp_dir\\f.txt", GENERIC_READ, ALL, OPEN_EXISTING, &p));
        p.size = 32;
        p.flags = 0x10000;
        handle("create3-disallowed-no-link", create3(L"kp_dir\\f.txt", GENERIC_READ, ALL, OPEN_EXISTING, &p));
        // Is it the relative path, the file being there, or the flag?
        static WCHAR full[MAX_PATH + 4] = L"\\\\?\\";
        GetFullPathNameW(L"kp_dir\\f.txt", MAX_PATH, full + 4, 0);
        SetLastError(0);
        handle("create3-disallowed-full-path", create3(full + 4, GENERIC_READ, ALL, OPEN_EXISTING, &p));
        handle("create3-disallowed-verbatim-path", create3(full, GENERIC_READ, ALL, OPEN_EXISTING, &p));
        handle("create3-disallowed-missing", create3(L"kp_dir\\none.txt", GENERIC_READ, ALL, OPEN_EXISTING, &p));
        handle("create3-disallowed-new", create3(L"kp_dir\\new.txt", GENERIC_WRITE, ALL, CREATE_NEW, &p));
        line("create3-disallowed-new-made", DeleteFileW(L"kp_dir\\new.txt"));
        p.flags = 0x20000;
        handle("create3-ignore-devicemap", create3(L"kp_dir\\f.txt", GENERIC_READ, ALL, OPEN_EXISTING, &p));
        p.flags = 0;
    }
    if (directory2) {
        handle("directory2-through-link-disallowed", directory2(L"kp_link\\d", GENERIC_READ, ALL, 1, 0));
        handle("directory2-undefined-flag", directory2(L"kp_d2", GENERIC_READ, ALL, 8, 0));
        RemoveDirectoryW(L"kp_d2");
        handle("directory2-exists", directory2(L"kp_dir", GENERIC_READ, ALL, 0, 0));
        // GENERIC_READ alone was refused for each; now with SYNCHRONIZE.
        static const DWORD access = GENERIC_READ | SYNCHRONIZE;
        handle("directory2-sync-through-link", directory2(L"kp_link\\d", access, ALL, 1, 0));
        handle("directory2-sync-undefined-flag", directory2(L"kp_d2", access, ALL, 8, 0));
        line("directory2-sync-undefined-flag-made", RemoveDirectoryW(L"kp_d2"));
        handle("directory2-sync-exists", directory2(L"kp_dir", access, ALL, 0, 0));
        handle("directory2-sync-new", directory2(L"kp_d2", access, ALL, 0, 0));
        line("directory2-sync-new-made", RemoveDirectoryW(L"kp_d2"));
        handle("directory2-sync-disallowed", directory2(L"kp_d2", access, ALL, 1, 0));
        line("directory2-sync-disallowed-made", RemoveDirectoryW(L"kp_d2"));
        WCHAR full[MAX_PATH];
        GetFullPathNameW(L"kp_d2", MAX_PATH, full, 0);
        SetLastError(0);
        handle("directory2-sync-disallowed-full-path", directory2(full, access, ALL, 1, 0));
        RemoveDirectoryW(full);
        SetLastError(0);
        handle("directory2-list-only", directory2(L"kp_d2", FILE_LIST_DIRECTORY, ALL, 0, 0));
        handle("directory2-sync-only", directory2(L"kp_d2", SYNCHRONIZE, ALL, 0, 0));
        RemoveDirectoryW(L"kp_d2");
        handle("directory2-no-access", directory2(L"kp_d2", 0, ALL, 0, 0));
        RemoveDirectoryW(L"kp_d2");
        SetLastError(0);
    }
    if (delete2) {
        line("delete2-through-link-disallowed", delete2(L"kp_link\\f.txt", 0x10000));
        line("delete2-undefined-flag", delete2(L"kp_dir\\none.txt", 1));
        write_file(L"kp_dir\\g.txt", "x", 1);
        line("delete2-undefined-flag-of-a-file", delete2(L"kp_dir\\g.txt", 1));
        line("delete2-undefined-flag-file-left", DeleteFileW(L"kp_dir\\g.txt"));
    }
    if (remove2) {
        CreateDirectoryW(L"kp_d3", 0);
        SetLastError(0);
        line("remove2-undefined-flag", remove2(L"kp_d3", 1));
        line("remove2-undefined-flag-left", RemoveDirectoryW(L"kp_d3"));
        // 1 is the flag against redirects; 8 is undefined.
        CreateDirectoryW(L"kp_d3", 0);
        SetLastError(0);
        line("remove2-flag-8", remove2(L"kp_d3", 8));
        line("remove2-flag-8-left", RemoveDirectoryW(L"kp_d3"));
    }
    if (by_name) {
        ULONGLONG s[16];
        line("by-name-basic", by_name(L"kp_dir\\f.txt", 3, s, sizeof s));
        line("by-name-short", by_name(L"kp_dir\\f.txt", 3, s, 8));
        line("by-name-class-99", by_name(L"kp_dir\\f.txt", 99, s, sizeof s));
        DWORD c = 9;
        line("by-name-case-directory", by_name(L"kp_dir", 2, &c, 4) ? c : -1);
        c = 9;
        line("by-name-case-file", by_name(L"kp_dir\\f.txt", 2, &c, 4) ? c : -1);
        line("by-name-case-missing", by_name(L"kp_dir\\none.txt", 2, &c, 4));
        line("by-name-class-1", by_name(L"kp_dir\\f.txt", 1, s, sizeof s));
        line("by-name-class-4", by_name(L"kp_dir\\f.txt", 4, s, sizeof s));
        line("by-name-stat", by_name(L"kp_dir\\f.txt", 0, s, sizeof s));
        show("by-name-effective-access", s[8] >> 32);
    }

    HANDLE f = CreateFileW(L"kp_dir\\f.txt", GENERIC_READ, ALL, 0, OPEN_EXISTING, 0, 0);
    BY_HANDLE_FILE_INFORMATION i;
    GetFileInformationByHandle(f, &i);
    FILE_ID_DESCRIPTOR d = {sizeof d, FileIdType, {{0}}};
    d.FileId.LowPart = i.nFileIndexLow;
    d.FileId.HighPart = (LONG)i.nFileIndexHigh;
    SetLastError(0);
    handle("by-id", OpenFileById(f, &d, GENERIC_READ, ALL, 0, 0));
    handle("by-id-null-hint", OpenFileById(0, &d, GENERIC_READ, ALL, 0, 0));
    d.dwSize = 5;
    handle("by-id-size-5", OpenFileById(f, &d, GENERIC_READ, ALL, 0, 0));
    d.dwSize = sizeof d;
    d.FileId.QuadPart = 0x7777777777;
    handle("by-id-unknown", OpenFileById(f, &d, GENERIC_READ, ALL, 0, 0));
    d.Type = ObjectIdType;
    handle("by-object-id-unknown", OpenFileById(f, &d, GENERIC_READ, ALL, 0, 0));
    d.Type = 9;
    handle("by-id-type-9", OpenFileById(f, &d, GENERIC_READ, ALL, 0, 0));
    CloseHandle(f);
    if (remove2)
        line("remove2-link", remove2(L"kp_link", 0));
    RemoveDirectoryW(L"kp_link");
    DeleteFileW(L"kp_dir\\f.txt");
    line("directory-left", RemoveDirectoryW(L"kp_dir"));

    line("search-mode-0", SetSearchPathMode(0));
    line("search-mode-permanent", SetSearchPathMode(0x8001));
    line("search-mode-permanent-again", SetSearchPathMode(0x8001));
    line("search-mode-other-permanent", SetSearchPathMode(0x18000));
    line("search-mode-other", SetSearchPathMode(0x10000));
}

static void old_files(void) {
    HFILE h = _lcreat("kp_l.txt", 0);
    line("lwrite", _lwrite(h, "0123456789", 10));
    _llseek(h, 4, 0);
    line("lwrite-0", _lwrite(h, "", 0));
    line("lwrite-0-size", _llseek(h, 0, 2));
    line("lclose", _lclose(h));
    // Which access mode 3 has, and what share mode 0x50 lets others do.
    HFILE o = _lopen("kp_l.txt", 3);
    char c;
    line("lopen-mode-3", o != HFILE_ERROR);
    line("lopen-mode-3-reads", (int)_lread(o, &c, 1));
    line("lopen-mode-3-writes", (int)_lwrite(o, "z", 1));
    _lclose(o);
    SetLastError(0);
    o = _lopen("kp_l.txt", 0x50);
    line("lopen-share-0x50", o != HFILE_ERROR);
    HFILE second = _lopen("kp_l.txt", 2);
    line("lopen-share-0x50-shares", second != HFILE_ERROR);
    _lclose(second);
    _lclose(o);
    o = _lopen("kp_l.txt", 0x100);
    line("lopen-bit-0x100", o != HFILE_ERROR);
    _lclose(o);
    SetLastError(0);
    line("lopen-file-deleted", DeleteFileA("kp_l.txt"));

    char ini[MAX_PATH], text[64] = "";
    unsigned char data[4] = {1, 0xAB, 0xFF, 0}, back[4];
    GetFullPathNameA("kp.ini", MAX_PATH, ini, 0);
    SetLastError(0);
    line("struct-no-file", GetPrivateProfileStructA("s", "k", back, 4, ini));
    line("struct-write", WritePrivateProfileStructA("s", "k", data, 4, ini));
    GetPrivateProfileStringA("s", "k", "", text, sizeof text, ini);
    str("struct-text", text);
    SetLastError(0);
    line("struct-other-size", GetPrivateProfileStructA("s", "k", back, 3, ini));
    line("struct-no-key", GetPrivateProfileStructA("s", "none", back, 4, ini));
    WritePrivateProfileStringA("s", "k", "01ABFF00AC", ini);
    SetLastError(0);
    line("struct-bad-checksum", GetPrivateProfileStructA("s", "k", back, 4, ini));
    DeleteFileA(ini);
    SetLastError(0);
}

static HANDLE event_;

static VOID CALLBACK fired(PVOID p, BOOLEAN timeout) {
    (void)p, (void)timeout;
    SetEvent(event_);
}

static void timers(void) {
    HANDLE(WINAPI * set)(HANDLE, WAITORTIMERCALLBACK, PVOID, DWORD, DWORD, BOOL) = (void *)get("SetTimerQueueTimer");
    BOOL(WINAPI * cancel)(HANDLE, HANDLE) = (void *)get("CancelTimerQueueTimer");
    HANDLE(WINAPI * wait)(HANDLE, WAITORTIMERCALLBACK, PVOID, ULONG, ULONG) =
        (void *)get("RegisterWaitForSingleObjectEx");
    event_ = CreateEventW(0, 0, 0, 0);
    HANDLE q = CreateTimerQueue();
    SetLastError(0);
    if (set && cancel) {
        HANDLE t = set(q, fired, 0, 10, 0, FALSE);
        line("timer-set", t != 0);
        line("timer-fired", WaitForSingleObject(event_, 5000));
        t = set(q, fired, 0, 60000, 0, TRUE);
        line("timer-cancel", cancel(q, t));
        t = set(0, fired, 0, 60000, 0, FALSE);
        line("timer-default-queue", t != 0);
        line("timer-default-cancel", cancel(0, t));
    }
    if (wait) {
        HANDLE w = wait(event_, fired, 0, 10, WT_EXECUTEONLYONCE);
        line("wait-registered", w != 0);
        UnregisterWaitEx(w, INVALID_HANDLE_VALUE);
        SetLastError(0);
    }
    in_child("wait-never-open");
    in_child("wait-null");
    in_child("wait-closed");
    in_child("wait-process");
    in_child("wait-current");
    in_child("register-other");
}

static void pipes(void) {
    BOOL(WINAPI * attribute)(HANDLE, int, const char *, void *, SIZE_T *) = (void *)get("GetNamedPipeAttribute");
    BOOL(WINAPI * set)(HANDLE, int, const char *, void *, SIZE_T) = (void *)get("SetNamedPipeAttribute");
    HANDLE s = CreateNamedPipeW(L"\\\\.\\pipe\\m11_k32_files_probe", PIPE_ACCESS_DUPLEX, 0, 1, 64, 64, 0, 0);
    HANDLE c = CreateFileW(L"\\\\.\\pipe\\m11_k32_files_probe", GENERIC_READ | GENERIC_WRITE, 0, 0, OPEN_EXISTING, 0, 0);
    static const char *const names[] = {"ClientProcessId", "ServerProcessId", "ClientComputerName", "None"};
    char v[64];
    SetLastError(0);
    for (int kind = 0; attribute && kind < 4; kind++)
        for (unsigned i = 0; i < 4; i++) {
            SIZE_T n = sizeof v;
            BOOL ok = attribute(s, kind, names[i], v, &n);
            out("pipe-get-");
            dec(kind);
            out("-");
            out(names[i]);
            line(ok ? " length" : " failed", (long long)n);
        }
    for (int kind = 0; set && kind < 4; kind++) {
        out("pipe-set-");
        dec(kind);
        line("", set(s, kind, "Name", "x", 1));
    }
    // What was set, read through the end that set it and through the other.
    for (int kind = 0; attribute && set && kind < 3; kind++)
        for (int other = 0; other < 2; other++) {
            SIZE_T n = sizeof v;
            v[0] = '-';
            BOOL ok = attribute(other ? c : s, kind, "Name", v, &n);
            out(other ? "pipe-get-set-other-" : "pipe-get-set-");
            dec(kind);
            line(ok && v[0] == 'x' ? " x" : ok ? " another" : " failed", (long long)n);
        }
    for (int kind = 0; set && kind < 3; kind++) {
        DWORD me = GetCurrentProcessId();
        out("pipe-set-empty-");
        dec(kind);
        line("", set(s, kind, "Empty", "", 0));
        out("pipe-set-from-client-");
        dec(kind);
        line("", set(c, kind, "Other", "x", 1));
        out("pipe-set-system-name-");
        dec(kind);
        line("", set(s, kind, kind ? "ClientProcessId" : "ServerProcessId", &me, 4));
    }
    SIZE_T room = 0;
    if (attribute)
        line("pipe-get-short", attribute(s, 1, "ClientProcessId", v, &room));
    room = sizeof v;
    if (attribute)
        line("pipe-get-server-session", attribute(s, 0, "ServerSessionId", v, &room));
    CloseHandle(c);
    CloseHandle(s);
    SetLastError(0);
}

static void heaps(void) {
    HANDLE h = CreateToolhelp32Snapshot(TH32CS_SNAPHEAPLIST, 0);
    HEAPLIST32 l = {sizeof l};
    line("heaps-first", Heap32ListFirst(h, &l));
    show("heaps-first-flags", l.dwFlags);
    line("heaps-first-is-a-handle", l.th32HeapID == (ULONG_PTR)GetProcessHeap());
    l.dwSize = 4;
    line("heaps-size-4", Heap32ListFirst(h, &l));
    HANDLE heap = HeapCreate(0, 0, 0);
    void *a = HeapAlloc(heap, 0, 100);
    HEAPENTRY32 e = {sizeof e};
    SetLastError(0);
    int n = 0, within = 0;
    BOOL ok = Heap32First(&e, GetCurrentProcessId(), (ULONG_PTR)heap);
    line("blocks-first", ok);
    for (; ok && n < 1000; ok = Heap32Next(&e), n++)
        if (e.dwAddress == (ULONG_PTR)a) {
            show("blocks-flags", e.dwFlags);
            line("blocks-size", (long long)e.dwBlockSize);
            line("blocks-handle-is-address", (ULONG_PTR)e.hHandle == e.dwAddress);
        } else if (e.dwAddress <= (ULONG_PTR)a && (ULONG_PTR)a - e.dwAddress < e.dwBlockSize) {
            // The block that holds the allocation, when none starts there.
            within++;
            line("blocks-around-offset", (long long)((ULONG_PTR)a - e.dwAddress));
            line("blocks-around-size", (long long)e.dwBlockSize);
            show("blocks-around-flags", e.dwFlags);
            line("blocks-around-handle-is-address", (ULONG_PTR)e.hHandle == e.dwAddress);
            line("blocks-around-handle-is-allocation", (ULONG_PTR)e.hHandle == (ULONG_PTR)a);
        } else if (n < 4) {
            // The first ones, told by their place: how far before the
            // allocation, as a sign only, their size and their flags.
            line("blocks-other-before-it", e.dwAddress < (ULONG_PTR)a);
            line("blocks-other-size", (long long)e.dwBlockSize);
            show("blocks-other-flags", e.dwFlags);
        }
    line("blocks-end", ok);
    line("blocks-count", n);
    line("blocks-around", within);
    e.dwSize = 4;
    line("blocks-size-4", Heap32First(&e, GetCurrentProcessId(), (ULONG_PTR)heap));
    e.dwSize = sizeof e;
    line("blocks-no-heap", Heap32First(&e, GetCurrentProcessId(), 0x12340));
    line("blocks-no-process", Heap32First(&e, 0x7FFFFFF0, (ULONG_PTR)heap));
    HeapDestroy(heap);
    CloseHandle(h);
    SetLastError(0);
}

void entry(void) {
    if (*argument() && !child(argument()))
        ExitProcess(2);
    SetLastError(0);
    data_files();
    files();
    old_files();
    timers();
    pipes();
    heaps();
    line("beep-36", Beep(36, 1));
    line("beep-32768", Beep(32768, 1));
    out("done\n");
    ExitProcess(0);
}
