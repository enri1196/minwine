// level: kernel32-only
// link: shell32 dbghelp user32
// cflags: -ffreestanding -fno-builtin
//
// M11 (D1202): what BioShock and Batman: Arkham City import from kernel32
// (OpenFile), dbghelp (the symbol handler's older calls), shell32
// (Shell_NotifyIconA) and faultrep (ReportFault). m11_wow64_game_calls
// builds it for x86.
//
// Self-checking against Learn. Where Learn leaves the answer open the line
// starts with "observe"; a native run can settle those. So do the lines where
// native run 51756426351 did not agree with our rule (D1240, D1241).

#define WIN32_LEAN_AND_MEAN
#include <stddef.h>
#include <windows.h>
#include <shellapi.h>
#include <dbghelp.h>

// memcpy and memset, in both widths.
#include "nocrt32.h"

static HANDLE out;
static int fails;

static void put(const char *s) {
    DWORD n;
    WriteFile(out, s, lstrlenA(s), &n, NULL);
}

static void check(const char *name, BOOL ok) {
    put(name);
    put(ok ? ": ok\r\n" : ": FAILED\r\n");
    fails += !ok;
}

#include "m11_observe.h"

static BOOL ends(const char *s, const char *tail) {
    int n = lstrlenA(s), m = lstrlenA(tail);

    return n >= m && !lstrcmpiA(s + n - m, tail);
}

static void open_file(void) {
    OFSTRUCT of, seen;
    char path[MAX_PATH], longer[200];
    HFILE h;
    DWORD n;
    FILETIME t = {0, 0x01C00000};
    int i;

    GetTempPathA(sizeof path, path);
    lstrcatA(path, "m11of.tmp");
    ZeroMemory(&of, sizeof of);
    h = OpenFile(path, &of, OF_CREATE);
    check("OF_CREATE", h != HFILE_ERROR && of.cBytes == sizeof of && of.nErrCode == 0 && ends(of.szPathName, "\\m11of.tmp"));
    check("the drive is fixed", of.fFixedDisk != 0);
    check("OF_CREATE opens for writing", WriteFile((HANDLE)(LONG_PTR)h, "abc", 3, &n, NULL) && n == 3);
    CloseHandle((HANDLE)(LONG_PTR)h);

    h = OpenFile(path, &of, OF_READ | OF_SHARE_DENY_WRITE);
    check("OF_READ", h != HFILE_ERROR && ReadFile((HANDLE)(LONG_PTR)h, longer, 8, &n, NULL) && n == 3);
    check("OF_READ does not write", !WriteFile((HANDLE)(LONG_PTR)h, "x", 1, &n, NULL));
    check("OF_SHARE_DENY_WRITE", CreateFileA(path, GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL) == INVALID_HANDLE_VALUE &&
                                     GetLastError() == ERROR_SHARING_VIOLATION);
    CloseHandle((HANDLE)(LONG_PTR)h);

    seen = of;
    h = OpenFile("not this name", &of, OF_REOPEN | OF_READ);
    check("OF_REOPEN takes the structure's name", h != HFILE_ERROR && !lstrcmpA(of.szPathName, seen.szPathName));
    CloseHandle((HANDLE)(LONG_PTR)h);
    h = OpenFile(path, &of, OF_VERIFY | OF_READ);
    check("OF_VERIFY of an unchanged file", h != HFILE_ERROR);
    CloseHandle((HANDLE)(LONG_PTR)h);
    h = OpenFile(path, &of, OF_WRITE);
    SetFileTime((HANDLE)(LONG_PTR)h, NULL, NULL, &t);
    CloseHandle((HANDLE)(LONG_PTR)h);
    of = seen;
    SetLastError(0);
    check("OF_VERIFY of a changed file", OpenFile(path, &of, OF_VERIFY | OF_READ) == HFILE_ERROR);
    check("which sets no error", GetLastError() == 0);
    of = seen;
    SetLastError(12345);
    h = OpenFile(path, &of, OF_VERIFY | OF_READ);
    OBSERVE("OF_VERIFY, the error before it was 12345, nErrCode", h, GetLastError(), of.nErrCode);

    h = OpenFile(path, &of, OF_EXIST);
    check("OF_EXIST", h != HFILE_ERROR);
    OBSERVE("OF_EXIST result is 1", h == 1);
    h = OpenFile(path, &of, OF_PARSE);
    check("OF_PARSE", h != HFILE_ERROR && ends(of.szPathName, "\\m11of.tmp"));
    OBSERVE("OF_PARSE result is 0", h == 0);
    h = OpenFile(path, &of, OF_DELETE);
    check("OF_DELETE", h != HFILE_ERROR && GetFileAttributesA(path) == INVALID_FILE_ATTRIBUTES);
    OBSERVE("OF_DELETE result is 1", h == 1);

    SetLastError(0);
    check("a missing file", OpenFile(path, &of, OF_READ) == HFILE_ERROR && GetLastError() == ERROR_FILE_NOT_FOUND &&
                                of.nErrCode == ERROR_FILE_NOT_FOUND);
    check("a bare name is searched for", OpenFile("kernel32.dll", &of, OF_EXIST) != HFILE_ERROR &&
                                             ends(of.szPathName, "\\kernel32.dll"));
    lstrcpyA(longer, "C:\\");
    for (i = 3; i < 150; i++)
        longer[i] = 'a';
    longer[i] = 0;
    SetLastError(0);
    check("a path past OFS_MAXPATHNAME", OpenFile(longer, &of, OF_PARSE) == HFILE_ERROR);
    check("is ERROR_INVALID_DATA", GetLastError() == ERROR_INVALID_DATA);
    OBSERVE("its nErrCode", of.nErrCode);
}

static void symbols(void) {
    HANDLE h = (HANDLE)(ULONG_PTR)0x1234;
    HMODULE k32 = GetModuleHandleA("kernel32.dll"), dbg = GetModuleHandleA("dbghelp.dll");
    DWORD64 base = (DWORD64)(ULONG_PTR)dbg, at = (DWORD64)(ULONG_PTR)GetProcAddress(dbg, "SymSetSearchPath"), d = 0;
    IMAGEHLP_MODULE64 m;
    union {
        IMAGEHLP_SYMBOL64 s;
        char room[sizeof(IMAGEHLP_SYMBOL64) + 64];
    } u;
    char path[MAX_PATH];

    check("SymSetSearchPath before SymInitialize", !SymSetSearchPath(h, "C:\\") && GetLastError() == ERROR_INVALID_HANDLE);
    check("SymInitialize", SymInitialize(h, NULL, FALSE));
    check("SymSetSearchPath", SymSetSearchPath(h, "C:\\;C:\\windows"));
    GetModuleFileNameA(dbg, path, sizeof path);
    check("SymLoadModule64", SymLoadModule64(h, NULL, path, "dbghelp", base, 0) == base);
    SetLastError(1);
    check("a second load is 0 with ERROR_SUCCESS",
          SymLoadModule64(h, NULL, path, "dbghelp", base, 0) == 0 && GetLastError() == ERROR_SUCCESS);
    SetLastError(0);
    check("a file that is not there", SymLoadModule64(h, NULL, "C:\\no such.dll", NULL, 0, 0) == 0 && GetLastError() != 0);

    ZeroMemory(&m, sizeof m);
    m.SizeOfStruct = sizeof m;
    check("SymGetModuleInfo64", SymGetModuleInfo64(h, base + 0x1000, &m) && m.BaseOfImage == base);
    check("the module's names", !lstrcmpiA(m.ModuleName, "dbghelp") && ends(m.LoadedImageName, "\\dbghelp.dll"));
    check("the image's size and date",
          m.ImageSize == ((IMAGE_NT_HEADERS *)((char *)dbg + ((IMAGE_DOS_HEADER *)dbg)->e_lfanew))->OptionalHeader.SizeOfImage &&
              m.TimeDateStamp == ((IMAGE_NT_HEADERS *)((char *)dbg + ((IMAGE_DOS_HEADER *)dbg)->e_lfanew))->FileHeader.TimeDateStamp);
    OBSERVE("SymType", m.SymType);
    FillMemory(&m, sizeof m, 0x55);
    m.SizeOfStruct = offsetof(IMAGEHLP_MODULE64, LoadedPdbName) + 4;
    check("an older structure", SymGetModuleInfo64(h, base, &m) && m.BaseOfImage == base &&
                                    m.TypeInfo == 0x55555555);
    m.SizeOfStruct = 8;
    SetLastError(0);
    check("a size too small", !SymGetModuleInfo64(h, base, &m));
    OBSERVE("size error", GetLastError());
    m.SizeOfStruct = sizeof m;
    check("an address in no module", !SymGetModuleInfo64(h, 0x10, &m) && GetLastError() == ERROR_MOD_NOT_FOUND);

    ZeroMemory(&u, sizeof u);
    u.s.SizeOfStruct = sizeof(IMAGEHLP_SYMBOL64);
    u.s.MaxNameLength = 64;
    check("SymGetSymFromAddr64", SymGetSymFromAddr64(h, at + 1, &d, &u.s) && d == 1 && u.s.Address == at &&
                                     !lstrcmpA(u.s.Name, "SymSetSearchPath"));
    // Learn says both: six characters without the NUL, and with it.
    u.s.MaxNameLength = 6;
    FillMemory(u.s.Name, 16, '!');
    u.s.Name[15] = 0;
    SetLastError(0);
    BOOL cut = SymGetSymFromAddr64(h, at, NULL, &u.s);
    OBSERVE("a short name buffer, the error", cut, GetLastError());
    OBSERVE("its bytes, 33 is untouched", u.s.Name[0], u.s.Name[1], u.s.Name[2], u.s.Name[3], u.s.Name[4], u.s.Name[5],
            u.s.Name[6], u.s.Name[7]);
    check("no symbol outside a module", !SymGetSymFromAddr64(h, 0x10, &d, &u.s) && GetLastError() == ERROR_MOD_NOT_FOUND);
    check("SymCleanup", SymCleanup(h));

    // Which modules to load, a value that is no process cannot say.
    SetLastError(0);
    BOOL none = SymInitialize(h, NULL, TRUE);
    DWORD error = GetLastError();
    check("SymInitialize cannot invade what is no process", !none);
    SetLastError(0);
    BOOL path_set = SymSetSearchPath(h, "C:\\");
    OBSERVE("its error, whether a session is left, the error then", error, path_set, GetLastError());
    SymCleanup(h);

    h = GetCurrentProcess();
    check("SymInitialize invades", SymInitialize(h, NULL, TRUE));
    check("a module it found", SymGetModuleInfo64(h, (DWORD64)(ULONG_PTR)k32, &m) && !lstrcmpiA(m.ModuleName, "kernel32"));
    SetLastError(1);
    check("then every module is loaded already",
          SymLoadModule64(h, NULL, "kernel32.dll", NULL, (DWORD64)(ULONG_PTR)k32, 0) == 0 && GetLastError() == ERROR_SUCCESS);
    SymCleanup(h);
}

// Shell_NotifyIcon's result and error for `message` and each size.
static void icons(const char *name, DWORD message, HWND owner) {
    static const DWORD a_sizes[] = {sizeof(NOTIFYICONDATAA), NOTIFYICONDATAA_V1_SIZE, NOTIFYICONDATAA_V2_SIZE,
                                    NOTIFYICONDATAA_V3_SIZE, 8};
    static const DWORD w_sizes[] = {sizeof(NOTIFYICONDATAW), NOTIFYICONDATAW_V1_SIZE, NOTIFYICONDATAW_V2_SIZE,
                                    NOTIFYICONDATAW_V3_SIZE, 8};
    int v[10], u[10];

    for (int i = 0; i < 5; i++) {
        NOTIFYICONDATAA a;
        NOTIFYICONDATAW w;

        ZeroMemory(&a, sizeof a);
        a.cbSize = a_sizes[i];
        a.hWnd = owner;
        a.uID = 1;
        SetLastError(0);
        v[2 * i] = Shell_NotifyIconA(message, &a);
        v[2 * i + 1] = (int)GetLastError();
        ZeroMemory(&w, sizeof w);
        w.cbSize = w_sizes[i];
        w.hWnd = owner;
        w.uID = 1;
        SetLastError(0);
        u[2 * i] = Shell_NotifyIconW(message, &w);
        u[2 * i + 1] = (int)GetLastError();
        // An icon that was added does not stay for the next size.
        if (message == NIM_ADD) {
            Shell_NotifyIconA(NIM_DELETE, &a);
            Shell_NotifyIconW(NIM_DELETE, &w);
        }
    }
    put("observe ");
    put(name);
    put(", now, 1st, 2nd, 3rd and no size\r\n");
    observe_values("Shell_NotifyIconA", v, 10, FALSE);
    observe_values("Shell_NotifyIconW", u, 10, FALSE);
}

static void refused(void) {
    NOTIFYICONDATAW w;
    UINT(WINAPI * report)(EXCEPTION_POINTERS *, DWORD) =
        (void *)GetProcAddress(LoadLibraryA("faultrep.dll"), "ReportFault");
    CONTEXT c;
    EXCEPTION_RECORD r;
    EXCEPTION_POINTERS p = {&r, &c};
    BOOL taskbar = FindWindowA("Shell_TrayWnd", NULL) != NULL;
    HWND owner = CreateWindowA("STATIC", "", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL);

    // minwine has neither a notification area nor error reporting. Learn:
    // Shell_NotifyIcon sends a message to the taskbar, so the answers depend
    // on whether there is one.
    OBSERVE("a taskbar, a window", taskbar, owner != NULL);
    icons("NIM_DELETE without a window", NIM_DELETE, NULL);
    icons("NIM_DELETE", NIM_DELETE, owner);
    icons("NIM_MODIFY", NIM_MODIFY, owner);
    icons("NIM_ADD without a window", NIM_ADD, NULL);
    icons("NIM_ADD", NIM_ADD, owner);
    ZeroMemory(&w, sizeof w);
    w.cbSize = sizeof w;
    w.hWnd = owner;
    check("without a taskbar no icon is added", taskbar || !Shell_NotifyIconW(NIM_ADD, &w));
    DestroyWindow(owner);
    ZeroMemory(&r, sizeof r);
    r.ExceptionCode = EXCEPTION_BREAKPOINT;
    ZeroMemory(&c, sizeof c);
    check("ReportFault: frrvErrNoDW", report && report(&p, 0) == 4);
}

// D1203: an XINPUT1_3.dll of the DirectX redistributable imports it. No
// session exists for the handle.
static void trace_message(void) {
    static const GUID guid = {1, 2, 3, {4, 5, 6, 7, 8, 9, 10, 11}};
    ULONG(__cdecl *p)(ULONG64, ULONG, const GUID *, USHORT, ...) =
        (void *)GetProcAddress(LoadLibraryA("advapi32.dll"), "TraceMessage");
    DWORD v = 5;

    check("TraceMessage without a session", p && p(0, 0x2B, &guid, 10, &v, sizeof v, NULL) == ERROR_INVALID_HANDLE);
    check("and one never started", p && p(0x1234, 0x2B, &guid, 10, NULL) == ERROR_INVALID_HANDLE);
}

void entry(void) {
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    open_file();
    symbols();
    refused();
    trace_message();
    ExitProcess(fails);
}
