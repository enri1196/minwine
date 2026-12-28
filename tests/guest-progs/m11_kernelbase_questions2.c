// level: crt
// link: ws2_32
// cflags: -fms-extensions
//
// M11, D1447, observes only: what the areas of kernelbase before the registry left open:
// the names of devices, odd names of files, and what is left of a socket
// after WSACleanup. Both widths (the 32-bit program, m11_wow64_kernelbase_questions2.c,
// includes this file).
#include <winsock2.h>

#include "edges.h"

static void shown(const char *part, const char *what, const WCHAR *name, int well, DWORD e) {
    printf("observe %s: %s(\"%ls\"): ", part, what, name);
    if (well)
        printf("ok\n");
    else
        printf("error %lu\n", e);
}
#define TRY(part, what, name, call)                   \
    do {                                              \
        DWORD c_ = 0;                                 \
        volatile int r_ = 0;                          \
        SetLastError(777);                            \
        FAULT_CODE(c_, r_ = (call) ? 1 : 0);          \
        DWORD e_ = GetLastError();                    \
        if (c_)                                       \
            printf("observe %s: %s(\"%ls\"): exception 0x%lX\n", part, what, name, c_); \
        else                                          \
            shown(part, what, name, r_, e_);          \
    } while (0)

// No serial line that a machine may have: port 9.
static const WCHAR *const devices[] = {
    L"nul", L"NUL", L"nul.txt", L"nul ", L"nul.", L"nul:", L"con", L"con.txt", L"com9", L"aux", L"prn", L"lpt1", L"conin$", L"conout$",
    L"C:\\Windows\\nul", L"C:\\no-such-folder\\nul", L"C:\\Windows\\con", L"\\\\.\\nul", L"\\\\?\\nul", L"\\\\.\\con", L"\\\\.\\C:", L"\\\\.\\C:\\"};

static void q_devices(void) {
    for (int i = 0; i < (int)(sizeof devices / sizeof *devices); i++) {
        const WCHAR *name = devices[i];
        char ansi[60];
        WideCharToMultiByte(CP_ACP, 0, name, -1, ansi, 60, NULL, NULL);
        SetLastError(777);
        DWORD a = GetFileAttributesW(name), e = GetLastError();
        printf("observe Q-devices: GetFileAttributesW(\"%ls\"): 0x%lX, error %lu\n", name, a, e);
        SetLastError(777);
        a = GetFileAttributesA(ansi), e = GetLastError();
        printf("observe Q-devices: GetFileAttributesA(\"%ls\"): 0x%lX, error %lu\n", name, a, e);
        WIN32_FILE_ATTRIBUTE_DATA d;
        memset(&d, 0x2D, sizeof d);
        TRY("Q-devices", "GetFileAttributesExW", name, GetFileAttributesExW(name, GetFileExInfoStandard, &d));
        printf("observe Q-devices: its attributes are then 0x%lX, its size %lu\n", d.dwFileAttributes, d.nFileSizeLow);
        if (wcsncmp(name, L"\\\\.\\C:", 6)) {
            TRY("Q-devices", "SetFileAttributesW(0x80)", name, SetFileAttributesW(name, FILE_ATTRIBUTE_NORMAL));
            TRY("Q-devices", "DeleteFileW", name, DeleteFileW(name));
        }
        WIN32_FIND_DATAW f;
        memset(&f, 0, sizeof f);
        HANDLE h = INVALID_HANDLE_VALUE;
        TRY("Q-devices", "FindFirstFileW", name, (h = FindFirstFileW(name, &f)) != INVALID_HANDLE_VALUE);
        if (h != INVALID_HANDLE_VALUE) {
            printf("observe Q-devices: found \"%ls\", attributes 0x%lX\n", f.cFileName, f.dwFileAttributes);
            TRY("Q-devices", "FindNextFileW", name, FindNextFileW(h, &f));
            FindClose(h);
        }
    }
}

static void q_files(void) {
    static const WCHAR *const names[] = {L" ", L"", L"  x", L"x  ", L".", L"..", L"\\", L"C:", L"a\\", L"a?b", L"a|b", L"a:b", L":", L"*"};
    for (int i = 0; i < (int)(sizeof names / sizeof *names); i++) {
        const WCHAR *name = names[i];
        HANDLE h = INVALID_HANDLE_VALUE;
        TRY("Q-files", "CreateFileW(OPEN_EXISTING)", name,
            (h = CreateFileW(name, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL)) != INVALID_HANDLE_VALUE);
        if (h != INVALID_HANDLE_VALUE)
            CloseHandle(h);
        TRY("Q-files", "GetFileAttributesW", name, GetFileAttributesW(name) != INVALID_FILE_ATTRIBUTES);
        TRY("Q-files", "CreateDirectoryW", name, CreateDirectoryW(name, NULL) && RemoveDirectoryW(name));
        WCHAR out[300];
        SetLastError(777);
        DWORD n = GetFullPathNameW(name, 300, out, NULL);
        printf("observe Q-files: GetFullPathNameW(\"%ls\"): %s, error %lu\n", name, n ? "a path" : "none", GetLastError());
    }
    CreateDirectoryW(L"there", NULL);
    static const WCHAR *const folders[] = {L"there", L"there\\", L"there/", L"there\\."};
    for (int i = 0; i < 4; i++) {
        TRY("Q-files", "CreateFileW(a folder)", folders[i],
            CreateFileW(folders[i], GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL) != INVALID_HANDLE_VALUE);
        TRY("Q-files", "DeleteFileW(a folder)", folders[i], DeleteFileW(folders[i]));
        TRY("Q-files", "CreateDirectoryW(a folder)", folders[i], CreateDirectoryW(folders[i], NULL));
    }
    RemoveDirectoryW(L"there");
    WCHAR out[300];
    SetCurrentDirectoryW(L"C:\\Windows");
    GetFullPathNameW(L"C:", 300, out, NULL);
    printf("observe Q-files: C: is \"%ls\"\n", out);
    SetEnvironmentVariableW(L"=C:", L"C:\\Windows\\System32");
    GetFullPathNameW(L"C:", 300, out, NULL);
    printf("observe Q-files: with =C: set to the folder below, \"%ls\"\n", out);
    SetEnvironmentVariableW(L"=D:", L"D:\\there");
    GetFullPathNameW(L"D:x", 300, out, NULL);
    printf("observe Q-files: with =D: set, D:x is \"%ls\"\n", out);
    SetCurrentDirectoryW(directory);
}

static void q_sockets(void) {
    WSADATA d;
    WSAStartup(0x202, &d);
    SOCKET s = socket(AF_INET, SOCK_STREAM, 0), t = socket(AF_INET, SOCK_DGRAM, 0);
    struct sockaddr_in at = {.sin_family = AF_INET};
    at.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    bind(t, (struct sockaddr *)&at, sizeof at);
    DWORD before = handles(), flags = 0;
    printf("observe Q-sockets: WSACleanup: %d\n", WSACleanup());
    printf("observe Q-sockets: %ld handles fewer\n", (long)(before - handles()));
    SAY("Q-sockets: GetHandleInformation after WSACleanup", GetHandleInformation((HANDLE)s, &flags));
    int r = closesocket(s);
    printf("observe Q-sockets: closesocket: %d, error %d\n", r, WSAGetLastError());
    WSAStartup(0x202, &d);
    int n = sizeof at;
    r = getsockname(t, (struct sockaddr *)&at, &n);
    printf("observe Q-sockets: after WSAStartup again, getsockname: %d, error %d\n", r, r ? WSAGetLastError() : 0);
    r = closesocket(t);
    printf("observe Q-sockets: closesocket: %d, error %d\n", r, r ? WSAGetLastError() : 0);
    WSACleanup();
}

static const struct part parts[] = {
    {"Q-devices", q_devices, ASKED}, {"Q-files", q_files, ASKED}, {"Q-sockets", q_sockets, ASKED}};
EDGES("m11_kernelbase_questions2", parts)
