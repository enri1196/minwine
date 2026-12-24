// level: kernel32-only
// link: shell32 dbghelp
// cflags: -ffreestanding -fno-builtin
//
// M11 (D1202): what BioShock and Batman: Arkham City import from kernel32
// (OpenFile), dbghelp (the symbol handler's older calls), shell32
// (Shell_NotifyIconA) and faultrep (ReportFault). m11_wow64_game_calls
// builds it for x86.
//
// Self-checking against Learn. Where Learn leaves the answer open the line
// starts with "observe"; a native run can settle those.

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

static void observe(const char *name, DWORD v) {
    char s[16];
    int i = sizeof s;

    s[--i] = 0;
    do {
        s[--i] = (char)('0' + v % 10);
        v /= 10;
    } while (v);
    put("observe ");
    put(name);
    put(" ");
    put(s + i);
    put("\r\n");
}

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
    observe("OF_VERIFY error", GetLastError());

    h = OpenFile(path, &of, OF_EXIST);
    check("OF_EXIST", h != HFILE_ERROR);
    observe("OF_EXIST result is 1", h == 1);
    h = OpenFile(path, &of, OF_PARSE);
    check("OF_PARSE", h != HFILE_ERROR && ends(of.szPathName, "\\m11of.tmp"));
    observe("OF_PARSE result is 0", h == 0);
    h = OpenFile(path, &of, OF_DELETE);
    check("OF_DELETE", h != HFILE_ERROR && GetFileAttributesA(path) == INVALID_FILE_ATTRIBUTES);
    observe("OF_DELETE result is 1", h == 1);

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
    observe("long path error", GetLastError());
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
    observe("SymType", m.SymType);
    FillMemory(&m, sizeof m, 0x55);
    m.SizeOfStruct = offsetof(IMAGEHLP_MODULE64, LoadedPdbName) + 4;
    check("an older structure", SymGetModuleInfo64(h, base, &m) && m.BaseOfImage == base &&
                                    m.TypeInfo == 0x55555555);
    m.SizeOfStruct = 8;
    SetLastError(0);
    check("a size too small", !SymGetModuleInfo64(h, base, &m));
    observe("size error", GetLastError());
    m.SizeOfStruct = sizeof m;
    check("an address in no module", !SymGetModuleInfo64(h, 0x10, &m) && GetLastError() == ERROR_MOD_NOT_FOUND);

    ZeroMemory(&u, sizeof u);
    u.s.SizeOfStruct = sizeof(IMAGEHLP_SYMBOL64);
    u.s.MaxNameLength = 64;
    check("SymGetSymFromAddr64", SymGetSymFromAddr64(h, at + 1, &d, &u.s) && d == 1 && u.s.Address == at &&
                                     !lstrcmpA(u.s.Name, "SymSetSearchPath"));
    u.s.MaxNameLength = 6;
    u.s.Name[6] = '!';
    check("a short name buffer", SymGetSymFromAddr64(h, at, NULL, &u.s) && u.s.Name[0] == 'S' && u.s.Name[6] == '!' &&
                                     lstrlenA(u.s.Name) <= 6);
    check("no symbol outside a module", !SymGetSymFromAddr64(h, 0x10, &d, &u.s) && GetLastError() == ERROR_MOD_NOT_FOUND);
    check("SymCleanup", SymCleanup(h));

    check("SymInitialize invades", SymInitialize(h, NULL, TRUE));
    SetLastError(1);
    check("then every module is loaded already",
          SymLoadModule64(h, NULL, "kernel32.dll", NULL, (DWORD64)(ULONG_PTR)k32, 0) == 0 && GetLastError() == ERROR_SUCCESS);
    SymCleanup(h);
}

static void refused(void) {
    NOTIFYICONDATAA a;
    NOTIFYICONDATAW w;
    UINT(WINAPI * report)(EXCEPTION_POINTERS *, DWORD) =
        (void *)GetProcAddress(LoadLibraryA("faultrep.dll"), "ReportFault");
    CONTEXT c;
    EXCEPTION_RECORD r;
    EXCEPTION_POINTERS p = {&r, &c};

    // minwine has neither a notification area nor error reporting.
    ZeroMemory(&a, sizeof a);
    a.cbSize = sizeof a;
    SetLastError(0);
    check("Shell_NotifyIconA is refused", !Shell_NotifyIconA(NIM_ADD, &a) && GetLastError() == ERROR_NOT_SUPPORTED);
    a.cbSize = NOTIFYICONDATAA_V1_SIZE;
    check("the first size too", !Shell_NotifyIconA(NIM_DELETE, &a) && GetLastError() == ERROR_NOT_SUPPORTED);
    a.cbSize = NOTIFYICONDATAA_V2_SIZE;
    check("the second", !Shell_NotifyIconA(NIM_DELETE, &a) && GetLastError() == ERROR_NOT_SUPPORTED);
    a.cbSize = NOTIFYICONDATAA_V3_SIZE;
    check("the third", !Shell_NotifyIconA(NIM_DELETE, &a) && GetLastError() == ERROR_NOT_SUPPORTED);
    a.cbSize = 8;
    check("no such size", !Shell_NotifyIconA(NIM_ADD, &a) && GetLastError() == ERROR_INVALID_PARAMETER);
    ZeroMemory(&w, sizeof w);
    w.cbSize = sizeof w;
    check("Shell_NotifyIconW is refused", !Shell_NotifyIconW(NIM_ADD, &w) && GetLastError() == ERROR_NOT_SUPPORTED);
    w.cbSize = NOTIFYICONDATAW_V1_SIZE;
    check("its first size too", !Shell_NotifyIconW(NIM_MODIFY, &w) && GetLastError() == ERROR_NOT_SUPPORTED);
    w.cbSize = NOTIFYICONDATAW_V2_SIZE;
    check("its second", !Shell_NotifyIconW(NIM_MODIFY, &w) && GetLastError() == ERROR_NOT_SUPPORTED);
    w.cbSize = NOTIFYICONDATAW_V3_SIZE;
    check("its third", !Shell_NotifyIconW(NIM_MODIFY, &w) && GetLastError() == ERROR_NOT_SUPPORTED);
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
