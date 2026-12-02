// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
//
// M4: the rest of kernelbase as programs see it, next to k32_basics: the
// wide (W) forms, file information classes, directories, temporary and
// system paths, Local/Global memory handles, process and system
// information, the console calls without a console, FormatMessage, time
// conversions and the version check. Host-specific values (disk sizes,
// processor counts, ids) are printed only as comparisons. It loads and
// frees k32_dyndll.dll, leaves w\keep.txt in C:\work, and ends through
// FreeLibraryAndExitThread with exit code 5.

#define _WIN32_WINNT 0x0A00
#include "k32.h"

// Not declared by the toolchain's headers for desktop programs.
__declspec(dllimport) void WINAPI RestoreLastError(DWORD);
__declspec(dllimport) HMODULE WINAPI LoadPackagedLibrary(LPCWSTR, DWORD);

static char buf[1024];
static WCHAR wbuf[512], wbuf2[512];

/// `label "text"\n` for a wide string, as ANSI.
static void wstr(const char *label, const WCHAR *s) {
    WideCharToMultiByte(CP_ACP, 0, s, -1, buf, sizeof buf, 0, 0);
    str(label, buf);
}

static void wide_files(void) {
    out("-- wide files\n");
    check("CreateDirectoryW", CreateDirectoryW(L"w", 0));
    check("CreateDirectoryExW", CreateDirectoryExW(L"w", L"w2", 0));
    show("CreateDirectoryExW attributes", GetFileAttributesW(L"w2"));
    check("RemoveDirectoryW", RemoveDirectoryW(L"w2"));
    HANDLE h = CreateFileW(L"w\\a.txt", GENERIC_READ | GENERIC_WRITE | DELETE, 0, 0, CREATE_NEW, 0, 0);
    check("CreateFileW", h != INVALID_HANDLE_VALUE);
    DWORD n;
    WriteFile(h, "0123456789", 10, &n, 0);

    FILE_BASIC_INFO basic;
    check("GetFileInformationByHandleEx basic", GetFileInformationByHandleEx(h, FileBasicInfo, &basic, sizeof basic));
    show("  attributes", basic.FileAttributes);
    check("  write time set", basic.LastWriteTime.QuadPart != 0);
    FILE_STANDARD_INFO std;
    check("GetFileInformationByHandleEx standard",
          GetFileInformationByHandleEx(h, FileStandardInfo, &std, sizeof std));
    show("  end of file", std.EndOfFile.QuadPart);
    show("  links", std.NumberOfLinks);
    show("  directory", std.Directory);
    static union {
        FILE_NAME_INFO info;
        char space[600];
    } name;
    check("GetFileInformationByHandleEx name", GetFileInformationByHandleEx(h, FileNameInfo, &name, sizeof name));
    name.info.FileName[name.info.FileNameLength / 2] = 0;
    wstr("  name", name.info.FileName);
    SetLastError(0);
    result("GetFileInformationByHandleEx too small", GetFileInformationByHandleEx(h, FileBasicInfo, &basic, 8));

    FILE_END_OF_FILE_INFO eof;
    eof.EndOfFile.QuadPart = 4;
    check("SetFileInformationByHandle end of file", SetFileInformationByHandle(h, FileEndOfFileInfo, &eof, sizeof eof));
    show("  size", GetFileSize(h, 0));
    // Attributes 0 and times 0 change nothing.
    basic.FileAttributes = 0;
    basic.CreationTime.QuadPart = basic.LastAccessTime.QuadPart = basic.ChangeTime.QuadPart = 0;
    basic.LastWriteTime.QuadPart = 0x01D0000012345678LL;
    check("SetFileInformationByHandle basic", SetFileInformationByHandle(h, FileBasicInfo, &basic, sizeof basic));
    show("  attributes now", GetFileAttributesW(L"w\\a.txt"));
    GetFileInformationByHandleEx(h, FileBasicInfo, &basic, sizeof basic);
    check("  write time set", basic.LastWriteTime.QuadPart == 0x01D0000012345678LL);
    n = GetFinalPathNameByHandleW(h, wbuf, 512, 0);
    show("GetFinalPathNameByHandleW", n);
    wstr("  path", wbuf);
    n = GetFinalPathNameByHandleA(h, buf, sizeof buf, VOLUME_NAME_NONE);
    str("GetFinalPathNameByHandleA without the volume", buf);

    static OVERLAPPED ov;
    ov.Offset = 1;
    check("LockFileEx", LockFileEx(h, LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY, 0, 2, 0, &ov));
    check("UnlockFileEx", UnlockFileEx(h, 0, 2, 0, &ov));
    SetLastError(0);
    result("UnlockFileEx again", UnlockFileEx(h, 0, 2, 0, &ov));

    FILE_DISPOSITION_INFO del = {TRUE};
    check("SetFileInformationByHandle disposition", SetFileInformationByHandle(h, FileDispositionInfo, &del, sizeof del));
    CloseHandle(h);
    check("deleted on close", GetFileAttributesW(L"w\\a.txt") == INVALID_FILE_ATTRIBUTES);

    h = CreateFileW(L"w\\b.txt", GENERIC_WRITE, 0, 0, CREATE_NEW, 0, 0);
    WriteFile(h, "bee\r\n", 5, &n, 0);
    CloseHandle(h);
    check("CopyFileW", CopyFileW(L"w\\b.txt", L"w\\c.txt", TRUE));
    BOOL cancel = FALSE;
    check("CopyFileExW", CopyFileExW(L"w\\b.txt", L"w\\d.txt", 0, 0, &cancel, COPY_FILE_FAIL_IF_EXISTS));
    SetLastError(0);
    result("CopyFileExW existing", CopyFileExW(L"w\\b.txt", L"w\\d.txt", 0, 0, 0, COPY_FILE_FAIL_IF_EXISTS));
    check("MoveFileW", MoveFileW(L"w\\c.txt", L"w\\e.txt"));
    check("MoveFileExW", MoveFileExW(L"w\\e.txt", L"w\\d.txt", MOVEFILE_REPLACE_EXISTING));
    check("MoveFileWithProgressW", MoveFileWithProgressW(L"w\\d.txt", L"w\\keep.txt", 0, 0, 0));
    SetLastError(0);
    result("MoveFileExW onto a directory", MoveFileExW(L"w\\b.txt", L"w", MOVEFILE_REPLACE_EXISTING));
    check("SetFileAttributesW", SetFileAttributesW(L"w\\b.txt", FILE_ATTRIBUTE_ARCHIVE));
    WIN32_FILE_ATTRIBUTE_DATA ad;
    check("GetFileAttributesExW", GetFileAttributesExW(L"w\\b.txt", GetFileExInfoStandard, &ad));
    show("  size", ad.nFileSizeLow);
    show("GetCompressedFileSizeW", GetCompressedFileSizeW(L"w\\b.txt", 0));

    WIN32_FIND_DATAW fd;
    HANDLE f = FindFirstFileExW(L"w\\*.txt", FindExInfoBasic, &fd, FindExSearchNameMatch, 0, 0);
    check("FindFirstFileExW", f != INVALID_HANDLE_VALUE);
    int count = 1, alt_empty = fd.cAlternateFileName[0] == 0;
    while (FindNextFileW(f, &fd)) {
        count++;
        alt_empty &= fd.cAlternateFileName[0] == 0;
    }
    show("  entries", count);
    check("  no short names with FindExInfoBasic", alt_empty);
    FindClose(f);
    f = FindFirstFileW(L"w\\b.txt", &fd);
    check("FindFirstFileW one file", f != INVALID_HANDLE_VALUE);
    wstr("  name", fd.cFileName);
    show("  size", fd.nFileSizeLow);
    SetLastError(0);
    result("  FindNextFileW", FindNextFileW(f, &fd));
    FindClose(f);
    check("DeleteFileW", DeleteFileW(L"w\\b.txt"));
}

static void wide_paths(void) {
    out("-- wide paths\n");
    show("GetCurrentDirectoryW", GetCurrentDirectoryW(512, wbuf));
    wstr("  directory", wbuf);
    check("SetCurrentDirectoryW", SetCurrentDirectoryW(L"w"));
    GetCurrentDirectoryW(512, wbuf);
    wstr("  now", wbuf);
    SetCurrentDirectoryW(L"..");
    WCHAR *part = 0;
    show("GetFullPathNameW", GetFullPathNameW(L"w\\..\\w\\keep.txt", 512, wbuf, &part));
    wstr("  full", wbuf);
    wstr("  file part", part ? part : L"(null)");
    show("GetLongPathNameW", GetLongPathNameW(L"C:\\work\\w\\keep.txt", wbuf, 512));
    wstr("  long", wbuf);
    SetLastError(0);
    result("GetLongPathNameW missing", GetLongPathNameW(L"C:\\work\\nope.txt", wbuf, 512) != 0);
    show("GetTempFileNameW", GetTempFileNameW(L".", L"prefix", 0x1234, wbuf));
    wstr("  name", wbuf);
    show("GetTempFileNameA", GetTempFileNameA("C:\\work\\w", "ab", 0xbeef, buf));
    str("  name", buf);
    show("GetTempFileNameA small number", GetTempFileNameA("w", "x", 0x10012, buf));
    str("  name", buf);

    UINT n = GetSystemDirectoryW(wbuf, 512);
    WideCharToMultiByte(CP_ACP, 0, wbuf, -1, buf, sizeof buf, 0, 0);
    check("GetSystemDirectoryW", n == 19 && lstrcmpiA(buf, "C:\\Windows\\System32") == 0);
    n = GetWindowsDirectoryA(buf, sizeof buf);
    check("GetWindowsDirectoryA", n == 10 && lstrcmpiA(buf, "C:\\Windows") == 0);
    n = GetSystemWindowsDirectoryA(buf, sizeof buf);
    check("GetSystemWindowsDirectoryA", n == 10 && lstrcmpiA(buf, "C:\\Windows") == 0);
    show("GetSystemDirectoryA too small", GetSystemDirectoryA(buf, 3));
    n = SearchPathA(0, "kernel32", ".dll", sizeof buf, buf, 0);
    check("SearchPath finds kernel32 in System32", n > 0 && lstrcmpiA(buf, "C:\\Windows\\System32\\kernel32.dll") == 0);
    n = SearchPathW(L"C:\\work\\w", L"keep.txt", 0, 512, wbuf, &part);
    wstr("SearchPathW in a directory", wbuf);
    wstr("  file part", part);
    SetLastError(0);
    result("SearchPathW missing", SearchPathW(0, L"nosuchfile.xyz", 0, 512, wbuf, 0) != 0);
    show("NeedCurrentDirectoryForExePathW plain", NeedCurrentDirectoryForExePathW(L"foo.exe"));
    show("NeedCurrentDirectoryForExePathW with a path", NeedCurrentDirectoryForExePathW(L"C:\\foo.exe"));

    show("GetDriveTypeW C:", GetDriveTypeW(L"C:\\"));
    show("GetDriveTypeA current", GetDriveTypeA(0));
    check("GetLogicalDrives has C:", (GetLogicalDrives() & 4) != 0);
    check("GetVolumePathNameW", GetVolumePathNameW(L"C:\\work\\w\\keep.txt", wbuf, 512));
    wstr("  volume", wbuf);
    ULARGE_INTEGER avail, total, free_;
    check("GetDiskFreeSpaceExW", GetDiskFreeSpaceExW(L"C:\\", &avail, &total, &free_));
    check("  free <= total", free_.QuadPart <= total.QuadPart && avail.QuadPart <= total.QuadPart);
    DWORD spc, bps, nfc, tnc;
    check("GetDiskFreeSpaceA", GetDiskFreeSpaceA("C:\\", &spc, &bps, &nfc, &tnc));
    DWORD serial, maxlen, flags;
    check("GetVolumeInformationW", GetVolumeInformationW(L"C:\\", 0, 0, &serial, &maxlen, &flags, wbuf2, 64));
    show("  max component length", maxlen);
}

static void wide_environment(void) {
    out("-- wide environment\n");
    check("SetEnvironmentVariableW", SetEnvironmentVariableW(L"MW_WIDE", L"\x00e9t\x00e9"));
    DWORD n = GetEnvironmentVariableW(L"MW_WIDE", wbuf, 512);
    show("GetEnvironmentVariableW", n);
    show("  first unit", wbuf[0]);
    show("  size query", GetEnvironmentVariableW(L"MW_WIDE", wbuf, 1));
    show("ExpandEnvironmentStringsW", ExpandEnvironmentStringsW(L"[%MW_WIDE%]", wbuf, 512));
    show("  units", lstrlenW(wbuf));
    show("ExpandEnvironmentStringsW too small", ExpandEnvironmentStringsW(L"[%MW_WIDE%]", wbuf, 2));
    WCHAR *block = GetEnvironmentStringsW();
    int found = 0;
    for (WCHAR *p = block; p && *p; p += lstrlenW(p) + 1)
        found |= p[0] == 'M' && p[1] == 'W' && p[2] == '_' && p[3] == 'W';
    check("GetEnvironmentStringsW has the variable", found);
    check("FreeEnvironmentStringsW", FreeEnvironmentStringsW(block));
    static WCHAR new_env[] = L"MW_A=1\0MW_B=2\0";
    check("SetEnvironmentStringsW", SetEnvironmentStringsW(new_env));
    check("  sets MW_B", GetEnvironmentVariableW(L"MW_B", wbuf, 512) == 1 && wbuf[0] == '2');
    check("  drops the rest", GetEnvironmentVariableW(L"MW_WIDE", wbuf, 512) == 0);
    wstr("GetCommandLineW", GetCommandLineW());
    STARTUPINFOW si;
    GetStartupInfoW(&si);
    show("STARTUPINFOW cb", si.cb);
}

static void memory_handles(void) {
    out("-- memory handles\n");
    HLOCAL l = LocalAlloc(LMEM_MOVEABLE | LMEM_ZEROINIT, 40);
    check("LocalAlloc moveable", l != 0);
    char *p = LocalLock(l);
    check("LocalLock", p != 0 && p[39] == 0);
    show("LocalFlags locked", LocalFlags(l));
    check("LocalHandle", LocalHandle(p) == l);
    check("LocalUnlock", !LocalUnlock(l));
    show("LocalFlags unlocked", LocalFlags(l));
    l = LocalReAlloc(l, 100, LMEM_MOVEABLE);
    check("LocalReAlloc", l != 0);
    show("LocalSize", LocalSize(l));
    check("LocalFree", LocalFree(l) == 0);
    HLOCAL fixed = LocalAlloc(LMEM_FIXED, 8);
    check("LocalLock fixed", LocalLock(fixed) == fixed);
    show("LocalFlags fixed", LocalFlags(fixed));
    LocalFree(fixed);

    HGLOBAL g = GlobalAlloc(GMEM_MOVEABLE, 64);
    char *q = GlobalLock(g);
    check("GlobalLock", q != 0);
    q[0] = 'x';
    show("GlobalFlags", GlobalFlags(g));
    check("GlobalHandle", GlobalHandle(q) == g);
    check("GlobalUnlock", !GlobalUnlock(g));
    g = GlobalReAlloc(g, 128, GMEM_MOVEABLE);
    q = GlobalLock(g);
    check("GlobalReAlloc keeps the contents", q && q[0] == 'x');
    GlobalUnlock(g);
    show("GlobalSize", GlobalSize(g));
    check("GlobalFree", GlobalFree(g) == 0);
    SetLastError(0);
    result("LocalFree of a bad handle", LocalFree((HLOCAL)0x10) == 0);

    void *v = VirtualAllocEx(GetCurrentProcess(), 0, 0x3000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    check("VirtualAllocEx", v != 0);
    DWORD old;
    check("VirtualProtectEx", VirtualProtectEx(GetCurrentProcess(), v, 0x1000, PAGE_NOACCESS, &old));
    MEMORY_BASIC_INFORMATION mbi;
    VirtualQueryEx(GetCurrentProcess(), v, &mbi, sizeof mbi);
    show("VirtualQueryEx protect", mbi.Protect);
    check("IsBadReadPtr on no access", IsBadReadPtr(v, 1));
    check("IsBadReadPtr after it", !IsBadReadPtr((char *)v + 0x1000, 0x2000));
    check("IsBadWritePtr", !IsBadWritePtr((char *)v + 0x1000, 4));
    check("IsBadWritePtr NULL", IsBadWritePtr(0, 4));
    check("IsBadStringPtrA", !IsBadStringPtrA("abc", 10) && IsBadStringPtrA(v, 10));
    check("IsBadStringPtrW", !IsBadStringPtrW(L"abc", 10));
    check("IsBadCodePtr", IsBadCodePtr(0) && !IsBadCodePtr((FARPROC)GetLastError));
    check("IsBadHugeReadPtr", !IsBadHugeReadPtr((char *)v + 0x1000, 0x2000));
    check("IsBadHugeWritePtr", IsBadHugeWritePtr(v, 1));
    check("VirtualFreeEx", VirtualFreeEx(GetCurrentProcess(), v, 0, MEM_RELEASE));

    HANDLE h = GetProcessHeap();
    check("HeapLock", HeapLock(h));
    check("HeapUnlock", HeapUnlock(h));
    HANDLE heaps[16];
    check("GetProcessHeaps", GetProcessHeaps(16, heaps) >= 1 && heaps[0] == h);
    ULONG compat = 99;
    SIZE_T got = 0;
    check("HeapQueryInformation", HeapQueryInformation(h, HeapCompatibilityInformation, &compat, sizeof compat, &got));
    show("  returned size", got);
    check("HeapSetInformation", HeapSetInformation(0, HeapEnableTerminationOnCorruption, 0, 0));
    MEMORYSTATUSEX ms;
    ms.dwLength = sizeof ms;
    check("GlobalMemoryStatusEx", GlobalMemoryStatusEx(&ms) && ms.ullAvailPhys <= ms.ullTotalPhys);
    ms.dwLength = 8;
    SetLastError(0);
    result("GlobalMemoryStatusEx bad size", GlobalMemoryStatusEx(&ms));
}

static void process_info(void) {
    out("-- process\n");
    check("GetCurrentProcessId", GetCurrentProcessId() != 0);
    check("GetCurrentThreadId", GetCurrentThreadId() != 0 && GetCurrentThreadId() != GetCurrentProcessId());
    show("GetCurrentThread", (unsigned long long)GetCurrentThread());
    show("GetCurrentProcess", (unsigned long long)GetCurrentProcess());
    show("IsDebuggerPresent", IsDebuggerPresent());
    BOOL wow = 7;
    check("IsWow64Process", IsWow64Process(GetCurrentProcess(), &wow));
    show("  wow64", wow);
    USHORT pm = 1, nm = 1;
    check("IsWow64Process2", IsWow64Process2(GetCurrentProcess(), &pm, &nm));
    show("  process machine", pm);
    show("  native machine", nm);
    show("SetErrorMode", SetErrorMode(SEM_FAILCRITICALERRORS));
    show("GetErrorMode", GetErrorMode());
    DWORD old = 9;
    check("SetThreadErrorMode", SetThreadErrorMode(SEM_NOGPFAULTERRORBOX, &old));
    show("  old", old);
    show("GetThreadErrorMode", GetThreadErrorMode());
    SetLastError(0);
    result("SetThreadErrorMode bad mode", SetThreadErrorMode(0x4000, 0));

    HANDLE h = CreateFileA("w\\keep.txt", GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    DWORD flags = 9;
    check("GetHandleInformation", GetHandleInformation(h, &flags));
    show("  flags", flags);
    check("SetHandleInformation", SetHandleInformation(h, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT));
    GetHandleInformation(h, &flags);
    show("  now", flags);
    check("protect from close", SetHandleInformation(h, HANDLE_FLAG_PROTECT_FROM_CLOSE, HANDLE_FLAG_PROTECT_FROM_CLOSE));
    SetLastError(0);
    result("CloseHandle protected", CloseHandle(h));
    SetHandleInformation(h, HANDLE_FLAG_PROTECT_FROM_CLOSE, 0);
    check("CloseHandle", CloseHandle(h));
    SetLastError(0);
    result("GetHandleInformation closed", GetHandleInformation(h, &flags));
    SetLastError(0);
    result("TerminateProcess bad handle", TerminateProcess((HANDLE)0x1234, 1));

    show("MulDiv", (DWORD)MulDiv(7, 3, 2));
    show("MulDiv negative", (DWORD)MulDiv(-7, 3, 2));
    show("MulDiv by zero", (DWORD)MulDiv(1, 2, 0));
    show("MulDiv overflow", (DWORD)MulDiv(0x7FFFFFFF, 4, 1));
    SetLastError(0);
    OutputDebugStringA("nobody listens\n");
    OutputDebugStringW(L"nobody listens\n");
    show("after OutputDebugString", GetLastError());
    RestoreLastError(55);
    show("RestoreLastError", GetLastError());
    show("SetHandleCount", SetHandleCount(40));
    check("GetCurrentProcessorNumber", GetCurrentProcessorNumber() < 1024);
    PROCESSOR_NUMBER pn;
    GetCurrentProcessorNumberEx(&pn);
    check("GetCurrentProcessorNumberEx", pn.Group == 0 && pn.Number == GetCurrentProcessorNumber());
    show("IsProcessorFeaturePresent SSE2", IsProcessorFeaturePresent(PF_XMMI64_INSTRUCTIONS_AVAILABLE));
    show("IsProcessorFeaturePresent NX", IsProcessorFeaturePresent(PF_NX_ENABLED));
    show("IsProcessorFeaturePresent out of range", IsProcessorFeaturePresent(1000));
    check("FlushInstructionCache", FlushInstructionCache(GetCurrentProcess(), 0, 0));

    SYSTEM_INFO si;
    GetSystemInfo(&si);
    show("architecture", si.wProcessorArchitecture);
    show("page size", si.dwPageSize);
    show("allocation granularity", si.dwAllocationGranularity);
    show("minimum address", (unsigned long long)si.lpMinimumApplicationAddress);
    // Windows says 0x7FFFFFFEFFFF; minwine reports the end of the address
    // space it really has, which is lower.
    check("maximum address", (unsigned long long)si.lpMaximumApplicationAddress >= 0x3FFFFFFFFFFULL &&
                                 (unsigned long long)si.lpMaximumApplicationAddress <= 0x7FFFFFFEFFFFULL);
    check("processors", si.dwNumberOfProcessors >= 1 && si.dwActiveProcessorMask != 0);
    SYSTEM_INFO ni;
    GetNativeSystemInfo(&ni);
    check("GetNativeSystemInfo matches", ni.wProcessorArchitecture == si.wProcessorArchitecture &&
                                             ni.dwPageSize == si.dwPageSize);
}

static int ctrl_calls;
static BOOL WINAPI ctrl_handler(DWORD type) {
    (void)type;
    ctrl_calls++;
    return TRUE;
}

static void console(void) {
    out("-- console\n");
    HANDLE o = GetStdHandle(STD_OUTPUT_HANDLE);
    DWORD n = 0;
    CONSOLE_SCREEN_BUFFER_INFO sbi;
    CONSOLE_CURSOR_INFO ci;
    DWORD mode;
    SetLastError(0);
    result("GetConsoleMode", GetConsoleMode(o, &mode));
    SetLastError(0);
    result("SetConsoleMode", SetConsoleMode(o, 7));
    SetLastError(0);
    result("WriteConsoleA", WriteConsoleA(o, "x", 1, &n, 0));
    SetLastError(0);
    result("WriteConsoleW", WriteConsoleW(o, L"x", 1, &n, 0));
    SetLastError(0);
    result("ReadConsoleA", ReadConsoleA(GetStdHandle(STD_INPUT_HANDLE), buf, 1, &n, 0));
    SetLastError(0);
    result("GetConsoleScreenBufferInfo", GetConsoleScreenBufferInfo(o, &sbi));
    SetLastError(0);
    result("SetConsoleTextAttribute", SetConsoleTextAttribute(o, 7));
    SetLastError(0);
    result("GetConsoleCursorInfo", GetConsoleCursorInfo(o, &ci));
    COORD c = {0, 0};
    SetLastError(0);
    result("SetConsoleCursorPosition", SetConsoleCursorPosition(o, c));
    SetLastError(0);
    result("FillConsoleOutputCharacterA", FillConsoleOutputCharacterA(o, ' ', 1, c, &n));
    SetLastError(0);
    result("FlushConsoleInputBuffer", FlushConsoleInputBuffer(GetStdHandle(STD_INPUT_HANDLE)));
    SetLastError(0);
    result("GetNumberOfConsoleInputEvents", GetNumberOfConsoleInputEvents(GetStdHandle(STD_INPUT_HANDLE), &n));
    SetLastError(0);
    show("GetConsoleCP", GetConsoleCP());
    SetLastError(0);
    show("GetConsoleOutputCP", GetConsoleOutputCP());
    check("GetConsoleWindow", GetConsoleWindow() == 0);
    // Without a console the error differs: 26100 gives ERROR_INVALID_HANDLE
    // (6, console probe r1 nocons-title-a, D651 item 6), Wine 12. Only the
    // failure is compared here.
    check("GetConsoleTitleA fails without a console", GetConsoleTitleA(buf, sizeof buf) == 0);
    check("SetConsoleCtrlHandler add", SetConsoleCtrlHandler(ctrl_handler, TRUE));
    check("SetConsoleCtrlHandler remove", SetConsoleCtrlHandler(ctrl_handler, FALSE));
    SetLastError(0);
    result("SetConsoleCtrlHandler remove again", SetConsoleCtrlHandler(ctrl_handler, FALSE));
    check("SetConsoleCtrlHandler ignore", SetConsoleCtrlHandler(0, TRUE));
    show("handler calls", ctrl_calls);
    SetLastError(0);
    HANDLE sb = CreateConsoleScreenBuffer(GENERIC_WRITE, 0, 0, CONSOLE_TEXTMODE_BUFFER, 0);
    result("CreateConsoleScreenBuffer", sb != INVALID_HANDLE_VALUE);
    SetLastError(0);
    HANDLE con = CreateFileA("CONOUT$", GENERIC_WRITE, FILE_SHARE_WRITE, 0, OPEN_EXISTING, 0, 0);
    result("CreateFile CONOUT$", con != INVALID_HANDLE_VALUE);
    check("FreeConsole", FreeConsole());
}

static void messages(void) {
    out("-- messages\n");
    DWORD_PTR args[] = {42, (DWORD_PTR) "text", 0xBEEF, (DWORD_PTR)L"wide"};
    DWORD n = FormatMessageA(FORMAT_MESSAGE_FROM_STRING | FORMAT_MESSAGE_ARGUMENT_ARRAY,
                             "%1!d! %2 %3!04X! %4!S!%n100%% done%0 ignored", 0, 0, buf, sizeof buf, (va_list *)args);
    show("FormatMessageA", n);
    str("  text", buf);
    DWORD_PTR wargs[] = {7, (DWORD_PTR)L"two"};
    n = FormatMessageW(FORMAT_MESSAGE_FROM_STRING | FORMAT_MESSAGE_ARGUMENT_ARRAY, L"<%2!s!> <%1!5u!> <%1!+.3d!>", 0,
                       0, wbuf, 512, (va_list *)wargs);
    show("FormatMessageW", n);
    wstr("  text", wbuf);
    n = FormatMessageW(FORMAT_MESSAGE_FROM_STRING | FORMAT_MESSAGE_ARGUMENT_ARRAY, L"<%2> <%1!-3d!|>", 0, 0, wbuf,
                       512, (va_list *)wargs);
    wstr("  text", wbuf);
    char *alloc = 0;
    n = FormatMessageA(FORMAT_MESSAGE_FROM_STRING | FORMAT_MESSAGE_ALLOCATE_BUFFER | FORMAT_MESSAGE_IGNORE_INSERTS,
                       "keep %1 as is", 0, 0, (char *)&alloc, 0, 0);
    show("FormatMessageA allocated", n);
    str("  text", alloc ? alloc : "(null)");
    LocalFree(alloc);
    SetLastError(0);
    n = FormatMessageA(FORMAT_MESSAGE_FROM_STRING, "abcdef", 0, 0, buf, 3, 0);
    result("FormatMessageA too small", n != 0);
}

static void time_conversions(void) {
    out("-- time conversions\n");
    FILETIME ft = {0x89ABCDEF, 0x01D80000}, local, back;
    check("FileTimeToLocalFileTime", FileTimeToLocalFileTime(&ft, &local));
    check("LocalFileTimeToFileTime", LocalFileTimeToFileTime(&local, &back));
    check("  UTC is local", local.dwLowDateTime == ft.dwLowDateTime && back.dwHighDateTime == ft.dwHighDateTime);
    FILETIME dos;
    check("DosDateTimeToFileTime", DosDateTimeToFileTime(0x585D, 0x6DAF, &dos));
    show("  high", dos.dwHighDateTime);
    show("  low", dos.dwLowDateTime);
    check("DosDateTimeToFileTime bad date", !DosDateTimeToFileTime(0x5800, 0, &dos));
    SYSTEMTIME st = {2024, 12, 0, 31, 23, 59, 59, 999}, out_;
    check("SystemTimeToTzSpecificLocalTime", SystemTimeToTzSpecificLocalTime(0, &st, &out_));
    check("  same time", out_.wYear == 2024 && out_.wSecond == 59 && out_.wMilliseconds == 999);
    check("TzSpecificLocalTimeToSystemTime", TzSpecificLocalTimeToSystemTime(0, &st, &out_));
    show("  day of week", out_.wDayOfWeek);
    TIME_ZONE_INFORMATION tz;
    tz.Bias = -60;
    tz.StandardBias = tz.DaylightBias = 0;
    tz.StandardDate.wMonth = tz.DaylightDate.wMonth = 0;
    check("with a bias", SystemTimeToTzSpecificLocalTime(&tz, &st, &out_));
    out("  shifted to ");
    dec(out_.wYear);
    out("-");
    dec(out_.wMonth);
    out("-");
    dec(out_.wDay);
    out(" ");
    dec(out_.wHour);
    out("\n");
    DWORD adj, inc;
    BOOL disabled;
    check("GetSystemTimeAdjustment", GetSystemTimeAdjustment(&adj, &inc, &disabled));
    show("  disabled", disabled);
    ULONGLONG unbiased = 0;
    check("QueryUnbiasedInterruptTime", QueryUnbiasedInterruptTime(&unbiased) && unbiased > 0);
    FILETIME a, p;
    GetSystemTimeAsFileTime(&a);
    GetSystemTimePreciseAsFileTime(&p);
    check("GetSystemTimePreciseAsFileTime", CompareFileTime(&p, &a) >= 0);
    SetLastError(0);
    result("SetSystemTime", SetSystemTime(&st));
    SetLastError(0);
    result("SetLocalTime", SetLocalTime(&st));
    check("GetTimeZoneInformationForYear", GetTimeZoneInformationForYear(2024, 0, &tz));
    show("  bias", tz.Bias);
}

static void versions(void) {
    out("-- versions\n");
    OSVERSIONINFOEXW v;
    v.dwOSVersionInfoSize = sizeof v;
    check("GetVersionExW", GetVersionExW((OSVERSIONINFOW *)&v));
    out("  ");
    dec(v.dwMajorVersion);
    out(".");
    dec(v.dwMinorVersion);
    out(".");
    dec(v.dwBuildNumber);
    out(" sp ");
    dec(v.wServicePackMajor);
    // The suite mask is not printed: Wine's registry-set version (the
    // oracle's 10.0.26100, D602) reports 0, where minwine reports the
    // client's 0x100. k32_selfcheck checks it (D49).
    out("\n");
    static OSVERSIONINFOEXW want = {sizeof want};
    want.dwMajorVersion = 6;
    DWORDLONG mask = VerSetConditionMask(0, VER_MAJORVERSION, VER_GREATER_EQUAL);
    SetLastError(0);
    result("VerifyVersionInfoW major >= 6", VerifyVersionInfoW(&want, VER_MAJORVERSION, mask));
    want.dwMajorVersion = 5;
    mask = VerSetConditionMask(0, VER_MAJORVERSION, VER_EQUAL);
    SetLastError(0);
    result("VerifyVersionInfoW major == 5", VerifyVersionInfoW(&want, VER_MAJORVERSION, mask));
    SetLastError(0);
    result("VerifyVersionInfoW no type", VerifyVersionInfoW(&want, 0, mask));
    static OSVERSIONINFOEXA wa = {sizeof wa};
    wa.wProductType = VER_NT_WORKSTATION;
    mask = VerSetConditionMask(0, VER_PRODUCT_TYPE, VER_EQUAL);
    SetLastError(0);
    result("VerifyVersionInfoA workstation", VerifyVersionInfoA(&wa, VER_PRODUCT_TYPE, mask));
}

static void strings(void) {
    // lstrcmp's linguistic order (lower case first, hyphens ignored) comes
    // with CompareString in M8; until then it compares code units.
    out("-- strings\n");
    static char a[32] = "abc";
    static WCHAR w[32] = L"abc";
    check("lstrcatA", lstrcatA(a, "def") == a && same(a, "abcdef"));
    check("lstrcatW", lstrcatW(w, L"de") == w && lstrlenW(w) == 5);
    show("lstrcmpA", (DWORD)lstrcmpA("abc", "abd"));
    show("lstrcmpW", (DWORD)lstrcmpW(L"b", L"a"));
    show("lstrcmpiW", (DWORD)lstrcmpiW(L"ABC", L"abc"));
    check("lstrcpyW", lstrcpyW(w, L"xyz") == w && w[2] == 'z' && w[3] == 0);
    lstrcpynW(w, L"truncate", 4);
    show("lstrcpynW", lstrlenW(w));
    show("lstrlenW NULL", lstrlenW(0));
    show("IsValidCodePage 1252", IsValidCodePage(1252));
    show("IsValidCodePage 65001", IsValidCodePage(65001));
    show("IsValidCodePage 12345", IsValidCodePage(12345));
    CPINFOEXW cpw;
    check("GetCPInfoExW", GetCPInfoExW(CP_UTF8, 0, &cpw));
    show("  max char size", cpw.MaxCharSize);
    show("  unicode default", cpw.UnicodeDefaultChar);
    show("SetFileApisToOEM then AreFileApisANSI", (SetFileApisToOEM(), AreFileApisANSI()));
    SetFileApisToANSI();
    show("AreFileApisANSI", AreFileApisANSI());
}

static void modules(void) {
    out("-- modules\n");
    HMODULE d = LoadLibraryW(L"k32_dyndll.dll");
    check("LoadLibraryW", d != 0);
    HMODULE e = LoadLibraryExA("k32_dyndll.dll", 0, 0);
    check("LoadLibraryExA same module", e == d);
    HMODULE f = 0;
    check("GetModuleHandleExW", GetModuleHandleExW(0, L"k32_dyndll.dll", &f) && f == d);
    FreeLibrary(e);
    FreeLibrary(f);
    DWORD n = GetModuleFileNameW(d, wbuf, 512);
    show("GetModuleFileNameW", n);
    wstr("  path", wbuf);
    SetLastError(0);
    result("LoadLibraryW missing", LoadLibraryW(L"nothere.dll") != 0);
    check("SetDllDirectoryW NULL", SetDllDirectoryW(0));
    show("GetDllDirectoryW", GetDllDirectoryW(512, wbuf));
    SetLastError(0);
    result("LoadPackagedLibrary", LoadPackagedLibrary(L"k32_dyndll.dll", 0) != 0);
    check("SetDefaultDllDirectories", SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS));
    out("-- exit through FreeLibraryAndExitThread\n");
    FreeLibraryAndExitThread(d, 5);
}

void entry(void) {
    wide_files();
    wide_paths();
    wide_environment();
    memory_handles();
    process_info();
    console();
    messages();
    time_conversions();
    versions();
    strings();
    modules();
}
