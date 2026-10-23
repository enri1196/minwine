// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
//
// M4 exit criterion (plan §5): a kernel32-only program using the file,
// heap, TLS and LoadLibrary APIs. It also covers the rest of what M4's
// kernelbase gives programs: the last error, virtual memory, the
// environment and command line, std handles, time conversions, the
// version, strings, and the console calls failing without a console. It
// leaves out.txt and d\kept.txt in C:\work and exits with 3. Values that
// differ between runs (addresses, times, ids) are printed only as
// comparisons.

#include "k32.h"

static char buf[1024];
static WCHAR wbuf[512];

static void last_error(void) {
    out("-- last error\n");
    SetLastError(1234);
    show("GetLastError", GetLastError());
    SetLastError(0);
    show("cleared", GetLastError());
}

static void heap(void) {
    out("-- heap\n");
    HANDLE h = GetProcessHeap();
    check("GetProcessHeap", h != 0);
    unsigned char *p = HeapAlloc(h, HEAP_ZERO_MEMORY, 100);
    int zero = p != 0;
    for (int i = 0; p && i < 100; i++)
        zero &= p[i] == 0;
    check("HeapAlloc zeroed", zero);
    for (int i = 0; p && i < 100; i++)
        p[i] = (unsigned char)i;
    show("HeapSize", HeapSize(h, 0, p));
    unsigned char *q = HeapReAlloc(h, 0, p, 5000);
    int kept = q != 0;
    for (int i = 0; q && i < 100; i++)
        kept &= q[i] == i;
    check("HeapReAlloc keeps the contents", kept);
    show("HeapSize after realloc", HeapSize(h, 0, q));
    SetLastError(0);
    result("HeapReAlloc in place only", HeapReAlloc(h, HEAP_REALLOC_IN_PLACE_ONLY, q, 1 << 20) != 0);
    check("HeapValidate", HeapValidate(h, 0, q));
    check("HeapFree", HeapFree(h, 0, q));
    check("HeapFree NULL", HeapFree(h, 0, 0));

    HANDLE priv = HeapCreate(0, 0, 0);
    check("HeapCreate", priv != 0);
    void *blocks[64];
    int ok = 1;
    for (int i = 0; i < 64; i++) {
        blocks[i] = HeapAlloc(priv, 0, 16 + 64 * i);
        ok &= blocks[i] != 0;
    }
    for (int i = 0; i < 64; i += 2)
        ok &= HeapFree(priv, 0, blocks[i]);
    check("private heap blocks", ok);
    check("HeapDestroy", HeapDestroy(priv));

    HANDLE fixed = HeapCreate(0, 0x10000, 0x10000);
    check("fixed-size HeapCreate", fixed != 0);
    check("fixed heap refuses too much", HeapAlloc(fixed, 0, 0x20000) == 0);
    HeapDestroy(fixed);

    HLOCAL l = LocalAlloc(LMEM_ZEROINIT, 32);
    check("LocalAlloc", l != 0 && ((char *)l)[31] == 0);
    show("LocalSize", LocalSize(l));
    check("LocalFree", LocalFree(l) == 0);
    HGLOBAL g = GlobalAlloc(GMEM_FIXED, 48);
    check("GlobalAlloc", g != 0);
    show("GlobalSize", GlobalSize(g));
    check("GlobalFree", GlobalFree(g) == 0);
}

static void virtual_memory(void) {
    out("-- virtual memory\n");
    char *p = VirtualAlloc(0, 0x20000, MEM_RESERVE, PAGE_NOACCESS);
    check("reserve", p != 0);
    check("commit", VirtualAlloc(p + 0x1000, 0x2000, MEM_COMMIT, PAGE_READWRITE) == p + 0x1000);
    p[0x1000] = 1;
    p[0x2fff] = 2;
    DWORD old = 0;
    check("VirtualProtect", VirtualProtect(p + 0x1000, 0x1000, PAGE_READONLY, &old));
    show("old protection", old);
    MEMORY_BASIC_INFORMATION mbi;
    show("VirtualQuery", VirtualQuery(p + 0x1800, &mbi, sizeof mbi));
    check("region base", mbi.BaseAddress == p + 0x1000);
    check("allocation base", mbi.AllocationBase == p);
    show("region size", mbi.RegionSize);
    show("state", mbi.State);
    show("protect", mbi.Protect);
    show("allocation protect", mbi.AllocationProtect);
    show("type", mbi.Type);
    VirtualQuery(p + 0x4000, &mbi, sizeof mbi);
    show("reserved state", mbi.State);
    show("reserved size", mbi.RegionSize);
    SetLastError(0);
    result("VirtualFree with a size and MEM_RELEASE", VirtualFree(p, 0x1000, MEM_RELEASE));
    check("decommit", VirtualFree(p + 0x1000, 0x1000, MEM_DECOMMIT));
    check("release", VirtualFree(p, 0, MEM_RELEASE));
    SetLastError(0);
    result("VirtualAlloc with bad protection", VirtualAlloc(0, 0x1000, MEM_COMMIT, 0x12345) != 0);
}

static int fls_calls;
static void *fls_value;

static void NTAPI fls_callback(void *v) {
    fls_calls++;
    fls_value = v;
}

static void tls(void) {
    out("-- tls\n");
    DWORD i = TlsAlloc();
    check("TlsAlloc", i != TLS_OUT_OF_INDEXES);
    SetLastError(77);
    result("TlsGetValue of a new index is NULL", TlsGetValue(i) == 0);
    check("TlsSetValue", TlsSetValue(i, (void *)0x1234));
    show("TlsGetValue", (unsigned long long)TlsGetValue(i));
    check("TlsFree", TlsFree(i));

    // More than the 64 TEB slots: the rest are expansion slots.
    static DWORD many[100];
    int ok = 1;
    for (int k = 0; k < 100; k++) {
        many[k] = TlsAlloc();
        ok &= many[k] != TLS_OUT_OF_INDEXES;
        for (int j = 0; j < k; j++)
            ok &= many[j] != many[k];
    }
    check("100 distinct indexes", ok);
    for (int k = 0; k < 100; k++)
        ok &= TlsSetValue(many[k], (void *)(unsigned long long)(k + 1));
    for (int k = 0; k < 100; k++)
        ok &= TlsGetValue(many[k]) == (void *)(unsigned long long)(k + 1);
    check("values in every slot", ok);
    for (int k = 0; k < 100; k++)
        ok &= TlsFree(many[k]);
    check("freed", ok);
    DWORD again = TlsAlloc();
    check("a freed index is reused with a NULL value", again != TLS_OUT_OF_INDEXES && TlsGetValue(again) == 0);
    TlsFree(again);
    SetLastError(0);
    result("TlsSetValue out of range", TlsSetValue(5000, 0));

    DWORD f = FlsAlloc(fls_callback);
    check("FlsAlloc", f != FLS_OUT_OF_INDEXES);
    check("FlsSetValue", FlsSetValue(f, (void *)0x55));
    show("FlsGetValue", (unsigned long long)FlsGetValue(f));
    check("FlsFree", FlsFree(f));
    show("callback calls", fls_calls);
    show("callback value", (unsigned long long)fls_value);
}

static HANDLE create(const char *name, DWORD access, DWORD disposition) {
    return CreateFileA(name, access, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 0, disposition,
                       FILE_ATTRIBUTE_NORMAL, 0);
}

static void sort_names(char names[][32], int n) {
    for (int i = 1; i < n; i++)
        for (int j = i; j > 0 && lstrcmpiA(names[j - 1], names[j]) > 0; j--) {
            char t[32];
            lstrcpyA(t, names[j]);
            lstrcpyA(names[j], names[j - 1]);
            lstrcpyA(names[j - 1], t);
        }
}

static void list(const char *pattern) {
    static char names[16][32];
    WIN32_FIND_DATAA fd;
    SetLastError(0);
    HANDLE h = FindFirstFileA(pattern, &fd);
    str("FindFirstFile", pattern);
    if (h == INVALID_HANDLE_VALUE) {
        result("  none", 0);
        return;
    }
    int n = 0;
    do {
        if (n < 16) {
            lstrcpynA(names[n], fd.cFileName, 32);
            n++;
        }
    } while (FindNextFileA(h, &fd));
    result("  FindNextFile end", 0);
    sort_names(names, n);
    for (int i = 0; i < n; i++)
        str("  entry", names[i]);
    check("  FindClose", FindClose(h));
}

static void files(void) {
    out("-- files\n");
    HANDLE h = create("a.txt", GENERIC_READ | GENERIC_WRITE, CREATE_NEW);
    check("CreateFile CREATE_NEW", h != INVALID_HANDLE_VALUE);
    DWORD n = 0;
    check("WriteFile", WriteFile(h, "hello world", 11, &n, 0));
    show("written", n);
    show("GetFileSize", GetFileSize(h, 0));
    LARGE_INTEGER size;
    check("GetFileSizeEx", GetFileSizeEx(h, &size));
    show("size", size.QuadPart);
    show("GetFileType", GetFileType(h));
    show("SetFilePointer", SetFilePointer(h, 6, 0, FILE_BEGIN));
    char rd[16] = {0};
    check("ReadFile", ReadFile(h, rd, 15, &n, 0));
    show("read", n);
    str("data", rd);
    check("ReadFile at end", ReadFile(h, rd, 15, &n, 0));
    show("read at end", n);
    LARGE_INTEGER to, pos;
    to.QuadPart = -3;
    check("SetFilePointerEx from the end", SetFilePointerEx(h, to, &pos, FILE_END));
    show("position", pos.QuadPart);
    to.QuadPart = -100;
    SetLastError(0);
    result("SetFilePointerEx before the start", SetFilePointerEx(h, to, &pos, FILE_CURRENT));
    SetFilePointer(h, 5, 0, FILE_BEGIN);
    check("SetEndOfFile", SetEndOfFile(h));
    show("size after SetEndOfFile", GetFileSize(h, 0));
    check("FlushFileBuffers", FlushFileBuffers(h));

    BY_HANDLE_FILE_INFORMATION info;
    check("GetFileInformationByHandle", GetFileInformationByHandle(h, &info));
    show("attributes", info.dwFileAttributes);
    show("links", info.nNumberOfLinks);
    show("size low", info.nFileSizeLow);

    FILETIME ft, c, a, w;
    ft.dwLowDateTime = 0x12345678;
    ft.dwHighDateTime = 0x01D00000;
    check("SetFileTime", SetFileTime(h, 0, 0, &ft));
    check("GetFileTime", GetFileTime(h, &c, &a, &w));
    check("write time kept", w.dwLowDateTime == ft.dwLowDateTime && w.dwHighDateTime == ft.dwHighDateTime);

    HANDLE other = create("a.txt", GENERIC_READ, OPEN_EXISTING);
    check("second handle", other != INVALID_HANDLE_VALUE);
    // Reads in a range another handle locked fail on Windows but not under
    // Wine: k32_selfcheck covers them.
    check("LockFile", LockFile(h, 0, 0, 4, 0));
    SetLastError(0);
    result("LockFile overlapping", LockFile(other, 2, 0, 4, 0));
    check("UnlockFile", UnlockFile(h, 0, 0, 4, 0));
    SetLastError(0);
    result("UnlockFile again", UnlockFile(h, 0, 0, 4, 0));

    HANDLE dup = 0;
    check("DuplicateHandle", DuplicateHandle(GetCurrentProcess(), other, GetCurrentProcess(), &dup, 0, FALSE,
                                             DUPLICATE_SAME_ACCESS));
    SetFilePointer(dup, 1, 0, FILE_BEGIN);
    check("ReadFile through the duplicate", ReadFile(other, rd, 2, &n, 0));
    rd[n] = 0;
    str("shared position", rd);
    check("CloseHandle duplicate", CloseHandle(dup));
    check("CloseHandle", CloseHandle(other));
    check("CloseHandle", CloseHandle(h));
    SetLastError(0);
    result("CloseHandle again", CloseHandle(h));

    SetLastError(0);
    result("CreateFile CREATE_NEW existing", create("a.txt", GENERIC_READ, CREATE_NEW) != INVALID_HANDLE_VALUE);
    SetLastError(0);
    h = create("a.txt", GENERIC_WRITE, CREATE_ALWAYS);
    result("CreateFile CREATE_ALWAYS existing", h != INVALID_HANDLE_VALUE);
    CloseHandle(h);
    SetLastError(0);
    h = create("a.txt", GENERIC_READ, OPEN_ALWAYS);
    result("CreateFile OPEN_ALWAYS existing", h != INVALID_HANDLE_VALUE);
    show("size after CREATE_ALWAYS", GetFileSize(h, 0));
    CloseHandle(h);
    SetLastError(0);
    result("OPEN_EXISTING missing", create("missing.txt", GENERIC_READ, OPEN_EXISTING) != INVALID_HANDLE_VALUE);
    SetLastError(0);
    result("OPEN_EXISTING in a missing directory",
           create("nodir\\x.txt", GENERIC_READ, OPEN_EXISTING) != INVALID_HANDLE_VALUE);
    SetLastError(0);
    result("CreateFile on a directory without backup semantics",
           create(".", GENERIC_READ, OPEN_EXISTING) != INVALID_HANDLE_VALUE);

    show("GetFileAttributes", GetFileAttributesA("a.txt"));
    SetLastError(0);
    result("GetFileAttributes missing", GetFileAttributesA("missing.txt") != INVALID_FILE_ATTRIBUTES);
    WIN32_FILE_ATTRIBUTE_DATA ad;
    check("GetFileAttributesEx", GetFileAttributesExA("a.txt", GetFileExInfoStandard, &ad));
    show("attribute data size", ad.nFileSizeLow);

    check("CreateDirectory", CreateDirectoryA("d", 0));
    SetLastError(0);
    result("CreateDirectory again", CreateDirectoryA("d", 0));
    show("directory attributes", GetFileAttributesA("d"));
    check("CopyFile", CopyFileA("a.txt", "d\\b.txt", TRUE));
    SetLastError(0);
    result("CopyFile without overwrite", CopyFileA("a.txt", "d\\b.txt", TRUE));
    check("MoveFile", MoveFileA("d\\b.txt", "d\\c.txt"));
    SetLastError(0);
    result("MoveFile onto an existing file", MoveFileA("a.txt", "d\\c.txt"));
    check("MoveFileEx replace", MoveFileExA("d\\c.txt", "a.txt", MOVEFILE_REPLACE_EXISTING));
    h = create("d\\kept.txt", GENERIC_WRITE, CREATE_NEW);
    WriteFile(h, "kept\r\n", 6, &n, 0);
    CloseHandle(h);
    h = create("d\\gone.tmp", GENERIC_WRITE, CREATE_NEW);
    CloseHandle(h);
    list("d\\*");
    list("d\\*.txt");
    list("d\\k?pt.*");
    list("d\\*.none");
    list("nodir\\*");
    SetLastError(0);
    result("RemoveDirectory not empty", RemoveDirectoryA("d"));
    check("DeleteFile", DeleteFileA("d\\gone.tmp"));
    SetLastError(0);
    result("DeleteFile missing", DeleteFileA("d\\gone.tmp"));

    check("SetFileAttributes read-only", SetFileAttributesA("a.txt", FILE_ATTRIBUTE_READONLY));
    show("read-only attributes", GetFileAttributesA("a.txt"));
    SetLastError(0);
    result("open read-only for writing", create("a.txt", GENERIC_WRITE, OPEN_EXISTING) != INVALID_HANDLE_VALUE);
    SetLastError(0);
    result("DeleteFile read-only", DeleteFileA("a.txt"));
    check("clear read-only", SetFileAttributesA("a.txt", FILE_ATTRIBUTE_NORMAL));
    check("DeleteFile", DeleteFileA("a.txt"));

    h = CreateFileA("temp.txt", GENERIC_WRITE | DELETE, 0, 0, CREATE_NEW, FILE_FLAG_DELETE_ON_CLOSE, 0);
    check("delete-on-close file", h != INVALID_HANDLE_VALUE);
    check("exists while open", GetFileAttributesA("temp.txt") != INVALID_FILE_ATTRIBUTES);
    CloseHandle(h);
    check("gone after close", GetFileAttributesA("temp.txt") == INVALID_FILE_ATTRIBUTES);

    check("CreateDirectory e", CreateDirectoryA("e", 0));
    check("RemoveDirectory empty", RemoveDirectoryA("e"));

    h = create("out.txt", GENERIC_WRITE, CREATE_ALWAYS);
    WriteFile(h, "from k32_basics\r\n", 17, &n, 0);
    CloseHandle(h);
}

static void paths(void) {
    out("-- paths\n");
    DWORD n = GetCurrentDirectoryA(sizeof buf, buf);
    show("GetCurrentDirectory", n);
    str("current directory", buf);
    show("GetCurrentDirectory size query", GetCurrentDirectoryA(0, 0));
    char *part = 0;
    n = GetFullPathNameA("d\\..\\x\\y.txt", sizeof buf, buf, &part);
    str("GetFullPathName", buf);
    str("file part", part ? part : "(null)");
    GetFullPathNameA("\\top.txt", sizeof buf, buf, 0);
    str("rooted", buf);
    GetFullPathNameA("C:rel.txt", sizeof buf, buf, 0);
    str("drive relative", buf);
    GetFullPathNameA("\\\\server\\share\\a\\..\\b", sizeof buf, buf, 0);
    str("UNC", buf);
    GetFullPathNameA("C:\\a\\b.\\c ", sizeof buf, buf, 0);
    str("trailing dots and spaces", buf);
    show("too small returns the size", GetFullPathNameA("d\\x.txt", 4, buf, 0));
    check("SetCurrentDirectory", SetCurrentDirectoryA("d"));
    GetCurrentDirectoryA(sizeof buf, buf);
    str("now in", buf);
    check("relative open from the new directory", GetFileAttributesA("kept.txt") != INVALID_FILE_ATTRIBUTES);
    check("SetCurrentDirectory ..", SetCurrentDirectoryA(".."));
    SetLastError(0);
    result("SetCurrentDirectory missing", SetCurrentDirectoryA("nodir"));
    GetCurrentDirectoryA(sizeof buf, buf);
    str("back in", buf);
    show("GetLongPathName", GetLongPathNameA("d\\kept.txt", buf, sizeof buf));
    str("long path", buf);
}

static void modules(void) {
    out("-- modules\n");
    HMODULE self = GetModuleHandleA(0);
    check("GetModuleHandle(NULL) is the image base",
          self != 0 && ((IMAGE_DOS_HEADER *)self)->e_magic == IMAGE_DOS_SIGNATURE);
    HMODULE k32 = GetModuleHandleA("kernel32.dll");
    check("GetModuleHandle kernel32", k32 != 0);
    check("GetModuleHandle without extension", GetModuleHandleA("KERNEL32") == k32);
    check("GetModuleHandleW", GetModuleHandleW(L"kernel32.dll") == k32);
    check("LoadLibrary kernel32 is the same module", LoadLibraryA("kernel32.dll") == k32);
    check("FreeLibrary kernel32", FreeLibrary(k32));
    FARPROC p = GetProcAddress(k32, "GetLastError");
    check("GetProcAddress", p != 0);
    check("GetProcAddress gives the bound import", p == (FARPROC)GetLastError);
    SetLastError(0);
    result("GetProcAddress missing", GetProcAddress(k32, "NoSuchFunction") != 0);
    SetLastError(0);
    result("LoadLibrary missing", LoadLibraryA("nosuchdll.dll") != 0);
    SetLastError(0);
    result("GetModuleHandle not loaded", GetModuleHandleA("nosuchdll.dll") != 0);
    HMODULE pinned = 0;
    check("GetModuleHandleEx by address",
          GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                             (const char *)modules, &pinned));
    check("  is the exe", pinned == self);

    DWORD n = GetModuleFileNameA(0, buf, sizeof buf);
    show("GetModuleFileName", n);
    str("exe path", buf);
    SetLastError(0);
    n = GetModuleFileNameA(0, buf, 8);
    result("GetModuleFileName truncated", n != 0);
    show("  returned", n);
    buf[7] = buf[7] ? buf[7] : '0';
    out_n(buf, 8);
    out("\n");
    n = GetModuleFileNameW(k32, wbuf, 512);
    check("GetModuleFileNameW kernel32", n > 0);
    WideCharToMultiByte(CP_ACP, 0, wbuf, -1, buf, sizeof buf, 0, 0);
    // Wine spells it in lower case.
    check("kernel32 path", lstrcmpiA(buf, "C:\\Windows\\System32\\kernel32.dll") == 0);
}

static void environment(void) {
    out("-- environment\n");
    check("SetEnvironmentVariable", SetEnvironmentVariableA("MW_TEST", "abc"));
    DWORD n = GetEnvironmentVariableA("MW_TEST", buf, sizeof buf);
    show("GetEnvironmentVariable", n);
    str("value", buf);
    show("size query", GetEnvironmentVariableA("mw_test", buf, 2));
    n = ExpandEnvironmentStringsA("%MW_TEST%-%NO_SUCH_VAR%-%", buf, sizeof buf);
    show("ExpandEnvironmentStrings", n);
    str("expanded", buf);
    check("delete", SetEnvironmentVariableA("MW_TEST", 0));
    SetLastError(0);
    result("GetEnvironmentVariable deleted", GetEnvironmentVariableA("MW_TEST", buf, sizeof buf) != 0);
    SetLastError(0);
    result("SetEnvironmentVariable with =", SetEnvironmentVariableA("A=B", "x"));
    n = GetEnvironmentVariableA("SystemRoot", buf, sizeof buf);
    check("SystemRoot", n == 10 && lstrcmpiA(buf, "C:\\Windows") == 0);
    char *block = GetEnvironmentStringsA();
    check("GetEnvironmentStrings", block != 0 && block[0] != 0);
    check("FreeEnvironmentStrings", FreeEnvironmentStringsA(block));
    str("GetCommandLine", GetCommandLineA());
    GetStartupInfoA((STARTUPINFOA *)buf);
    show("STARTUPINFO cb", ((STARTUPINFOA *)buf)->cb);
}

static void std_handles(void) {
    out("-- std handles\n");
    HANDLE o = GetStdHandle(STD_OUTPUT_HANDLE);
    check("GetStdHandle", o != 0 && o != INVALID_HANDLE_VALUE);
    show("stdout type", GetFileType(o));
    show("stderr type", GetFileType(GetStdHandle(STD_ERROR_HANDLE)));
    SetLastError(0);
    result("GetStdHandle bad", GetStdHandle(5) != INVALID_HANDLE_VALUE);
    DWORD mode;
    SetLastError(0);
    result("GetConsoleMode on a file", GetConsoleMode(o, &mode));
    SetLastError(0);
    result("SetStdHandle", SetStdHandle(STD_ERROR_HANDLE, o));
    DWORD n;
    WriteFile(GetStdHandle(STD_ERROR_HANDLE), "via stderr slot\n", 16, &n, 0);
}

static void times(void) {
    out("-- time\n");
    SYSTEMTIME st = {2024, 2, 4, 29, 13, 45, 30, 250};
    FILETIME ft;
    check("SystemTimeToFileTime", SystemTimeToFileTime(&st, &ft));
    show("high", ft.dwHighDateTime);
    show("low", ft.dwLowDateTime);
    SYSTEMTIME back;
    check("FileTimeToSystemTime", FileTimeToSystemTime(&ft, &back));
    out("back ");
    dec(back.wYear);
    out("-");
    dec(back.wMonth);
    out("-");
    dec(back.wDay);
    out(" dow ");
    dec(back.wDayOfWeek);
    out(" ");
    dec(back.wHour);
    out(":");
    dec(back.wMinute);
    out(":");
    dec(back.wSecond);
    out(".");
    dec(back.wMilliseconds);
    out("\n");
    WORD date, time;
    SystemTimeToFileTime(&st, &ft);
    check("FileTimeToDosDateTime", FileTimeToDosDateTime(&ft, &date, &time));
    show("dos date", date);
    show("dos time", time);
    FILETIME a = {1, 0}, b = {2, 0};
    show("CompareFileTime", (DWORD)CompareFileTime(&a, &b));

    FILETIME now;
    GetSystemTimeAsFileTime(&now);
    check("system time after 2020", now.dwHighDateTime > 0x01D5C000);
    SYSTEMTIME s1, l1;
    GetSystemTime(&s1);
    GetLocalTime(&l1);
    check("local time is UTC", s1.wHour == l1.wHour || s1.wMinute == 59);
    ULONGLONG t1 = GetTickCount64();
    LARGE_INTEGER f, c1, c2;
    check("QueryPerformanceFrequency", QueryPerformanceFrequency(&f) && f.QuadPart > 0);
    QueryPerformanceCounter(&c1);
    for (volatile int i = 0; i < 100000; i++)
        ;
    QueryPerformanceCounter(&c2);
    check("QueryPerformanceCounter advances", c2.QuadPart > c1.QuadPart);
    check("GetTickCount64 does not go back", GetTickCount64() >= t1);
    check("GetTickCount matches", (DWORD)GetTickCount64() - GetTickCount() < 100);
}

static void version(void) {
    out("-- version\n");
    OSVERSIONINFOEXA v;
    v.dwOSVersionInfoSize = sizeof v;
    check("GetVersionEx", GetVersionExA((OSVERSIONINFOA *)&v));
    out("version ");
    dec(v.dwMajorVersion);
    out(".");
    dec(v.dwMinorVersion);
    out(".");
    dec(v.dwBuildNumber);
    out(" platform ");
    dec(v.dwPlatformId);
    out(" product ");
    dec(v.wProductType);
    out("\n");
    show("GetVersion", GetVersion());
    v.dwOSVersionInfoSize = 12;
    SetLastError(0);
    result("GetVersionEx with a bad size", GetVersionExA((OSVERSIONINFOA *)&v));
}

static void strings(void) {
    out("-- strings\n");
    show("lstrlenA", lstrlenA("hello"));
    show("lstrlenA NULL", lstrlenA(0));
    show("lstrcmpiA", (DWORD)lstrcmpiA("abc", "ABD"));
    int n = MultiByteToWideChar(CP_UTF8, 0, "h\xc3\xa9llo", -1, wbuf, 512);
    show("MultiByteToWideChar UTF-8", n);
    show("second unit", wbuf[1]);
    n = WideCharToMultiByte(CP_UTF8, 0, wbuf, -1, buf, sizeof buf, 0, 0);
    show("WideCharToMultiByte UTF-8", n);
    check("round trip", same(buf, "h\xc3\xa9llo"));
    n = MultiByteToWideChar(1252, 0, "\x80\xe9", 2, wbuf, 512);
    show("cp1252 euro", wbuf[0]);
    show("cp1252 e acute", wbuf[1]);
    SetLastError(0);
    n = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, "\xff", 1, wbuf, 512);
    result("invalid UTF-8", n != 0);
    show("GetACP", GetACP());
    show("GetOEMCP", GetOEMCP());
    CPINFO ci;
    check("GetCPInfo", GetCPInfo(CP_ACP, &ci));
    show("max char size", ci.MaxCharSize);
}

void entry(void) {
    last_error();
    heap();
    virtual_memory();
    tls();
    files();
    paths();
    modules();
    environment();
    std_handles();
    times();
    version();
    strings();
    out("-- exit\n");
    ExitProcess(3);
}
