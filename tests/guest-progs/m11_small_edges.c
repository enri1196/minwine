// level: crt
// cflags: -fms-extensions
// link: avrt cfgmgr32 imagehlp iphlpapi mpr powrprof userenv wtsapi32 user32 advapi32
//
// M11, D1440 and D1442: the small system DLLs at their edges, in both widths (the
// 32-bit program, m11_wow64_small_edges.c, includes this file). What it expects is
// what Windows answered in native runs L1 and B1 of docs/m11-evidence/typed, or Learn.
//
//   check S-fault     AvSetMmThreadCharacteristics with a TaskIndex that cannot
//                     be written faults, and the calls after it still answer
//   check S-revert    of two threads that end one association at once, one does
//   check S-owner     another thread ends an association, also after its thread
//                     has ended; a thread has one at most
//   check S-ended     300 threads end without ending theirs: there is room still
//   check S-index     a TaskIndex is good for its task while a thread has it, and
//                     ERROR_INVALID_TASK_INDEX otherwise
//   check S-pointer   the handle's file pointer is where it was, also after a call
//                     whose outputs cannot be written: ERROR_INVALID_PARAMETER in
//                     64 bits, and a fault in 32
//   check S-overlapped  a handle for overlapped I/O is read too
//   check S-handle    what imagehlp cannot read is refused
//   check S-icmp      IcmpSendEcho and IcmpCloseHandle with a handle that is none
//                     are refused (Learn) and leave an event alone, where Windows
//                     may end the program: in a process of its own
//   check S-table     GetIfTable2 with a Table that cannot be written faults and
//                     leaves no block behind
//   check S-power     CallNtPowerInformation(ProcessorInformation) with an
//                     InputBuffer or no room is refused
//   check S-session   a window ends as many session notifications as it has, and
//                     no window of another process has any
//   check S-device    device IDs, filters and flags of cfgmgr32 that are none
//   check S-net       ports and NULL as local names, and an enumeration of no
//                     connections
//   check S-profile   GetUserProfileDirectoryW with a token that is none
//
// Self-checking (D49). What could hang runs in a thread that is waited for.
#define _WIN32_WINNT 0x0A00
#include <winsock2.h>
#include <windows.h>
#include <avrt.h>
#include <cfgmgr32.h>
#include <imagehlp.h>
#include <ws2ipdef.h>
#include <iphlpapi.h>
#include <netioapi.h>
#include <icmpapi.h>
#include <powrprof.h>
#include <userenv.h>
#include <winnetwk.h>
#include <wtsapi32.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

#include "fault_code.h"
#include "own_image.h"

static int ok, failures;

static void check(int cond, const char *what) {
    if (cond) {
        ok++;
    } else {
        failures++;
        printf("FAIL %s (error %lu)\n", what, GetLastError());
    }
    fflush(stdout);
}

// Memory that nobody may touch.
static void *nowhere;

// ---------------------------------------------------------------- avrt

static DWORD WINAPI sets(void *index) {
    DWORD zero = 0, code = 0;
    HANDLE h = NULL;
    FAULT_CODE(code, h = AvSetMmThreadCharacteristicsW(L"Games", index ? index : &zero));
    if (code)
        return code;
    return h && AvRevertMmThreadCharacteristics(h) ? 1 : 0;
}

#define HUNG 0xDEAD

// What `f` answers in a thread of its own; HUNG if it does not.
static DWORD in_thread(LPTHREAD_START_ROUTINE f, void *arg) {
    DWORD code = HUNG;
    HANDLE t = CreateThread(NULL, 0, f, arg, 0, NULL);
    if (WaitForSingleObject(t, 5000) == WAIT_OBJECT_0)
        GetExitCodeThread(t, &code);
    CloseHandle(t);
    return code;
}

static HANDLE shared;
static volatile LONG turn, done;
static LONG both, none;
#define ROUNDS 200000

static LONG other_ended;

static DWORD WINAPI reverts_too(void *p) {
    (void)p;
    for (LONG i = 1; i <= ROUNDS; i++) {
        while (turn != i)
            YieldProcessor();
        other_ended = AvRevertMmThreadCharacteristics(shared);
        done = i;
    }
    return 0;
}

static void reverts(void) {
    HANDLE t = CreateThread(NULL, 0, reverts_too, NULL, 0, NULL);
    for (LONG i = 1; i <= ROUNDS; i++) {
        DWORD index = 0;
        shared = AvSetMmThreadCharacteristicsW(L"Games", &index);
        InterlockedExchange(&turn, i);
        LONG mine = AvRevertMmThreadCharacteristics(shared);
        while (done != i)
            YieldProcessor();
        both += mine && other_ended;
        none += !mine && !other_ended;
    }
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    if (both || none)
        printf("  %ld of %d associations ended twice, %ld never\n", both, ROUNDS, none);
    check(!both && !none, "S-revert once");
}

static DWORD WINAPI ends_it(void *h) {
    SetLastError(0);
    return AvRevertMmThreadCharacteristics(h) ? 1 : 2;
}

static HANDLE left;
static DWORD left_index;

static DWORD WINAPI leaves_it(void *p) {
    (void)p;
    left_index = 0;
    left = AvSetMmThreadCharacteristicsW(L"Games", &left_index);
    return left ? 1 : 2;
}

static const char *task = "games";

// Joins the association whose index is `*p`: its error.
static DWORD WINAPI joins(void *p) {
    DWORD index = *(DWORD *)p;
    SetLastError(0);
    HANDLE h = AvSetMmThreadCharacteristicsA(task, &index);
    if (!h)
        return GetLastError();
    AvRevertMmThreadCharacteristics(h);
    return index == *(DWORD *)p ? 0 : 1;
}

static int threads_that_leave(int n) {
    int all = 1;
    for (int i = 0; i < n; i++)
        all &= in_thread(leaves_it, NULL) == 1;
    return all;
}

static void tasks(void) {
    DWORD index = 0;
    SetLastError(0);
    HANDLE h = AvSetMmThreadCharacteristicsW(L"Games", &index);
    check(h != NULL && index != 0, "S-owner an association");
    DWORD other = 0;
    check(!AvSetMmThreadCharacteristicsW(L"Games", &other) && GetLastError() == ERROR_THREAD_ALREADY_IN_TASK, "S-owner one at most");
    check(in_thread(joins, &index) == 0, "S-index one in use");
    task = "Audio";
    check(in_thread(joins, &index) == ERROR_INVALID_TASK_INDEX, "S-index of another task");
    task = "games";
    check(in_thread(ends_it, h) == 1, "S-owner another thread");
    check(!AvRevertMmThreadCharacteristics(h) && GetLastError() == ERROR_INVALID_HANDLE, "S-owner once");
    check(in_thread(joins, &index) == ERROR_INVALID_TASK_INDEX, "S-index one no longer in use");
    in_thread(leaves_it, NULL);
    check(in_thread(joins, &left_index) == ERROR_INVALID_TASK_INDEX, "S-index of a thread that has ended");
    check(AvRevertMmThreadCharacteristics(left), "S-owner after its thread");

    DWORD bad = 0x7ffffff0;
    SetLastError(0);
    h = AvSetMmThreadCharacteristicsW(L"Games", &bad);
    check(!h && GetLastError() == ERROR_INVALID_TASK_INDEX && bad == 0x7ffffff0, "S-index one that was not");
    if (h)
        AvRevertMmThreadCharacteristics(h);
    reverts();
    check(threads_that_leave(300), "S-ended 300 threads");
}

// In a process of its own, for a lock that stays held hangs what follows: 1 if
// the call does not fault, 2 if the next one does not answer.
static DWORD bad_index(void) {
    if (in_thread(sets, nowhere) != EXCEPTION_ACCESS_VIOLATION)
        return 1;
    return in_thread(sets, NULL) == 1 ? 0 : 2;
}

// This program with `argument`: its exit code.
static DWORD alone(const WCHAR *argument) {
    WCHAR self[MAX_PATH], line[MAX_PATH + 16];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    swprintf(line, MAX_PATH + 16, L"\"%ls\" %ls", self, argument);
    STARTUPINFOW si = {.cb = sizeof si};
    PROCESS_INFORMATION pi = {0};
    DWORD code = HUNG;
    if (CreateProcessW(self, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
        WaitForSingleObject(pi.hProcess, INFINITE);
        GetExitCodeProcess(pi.hProcess, &code);
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
    }
    return code;
}

static void bad_index_alone(void) {
    DWORD code = alone(L"bad-index");
    check(code != 1 && code != HUNG, "S-fault it faults");
    check(code == 0, "S-fault the next call answers");
}

// ---------------------------------------------------------------- imagehlp

static HANDLE file;
static LONGLONG place(HANDLE h) {
    LARGE_INTEGER zero = {.QuadPart = 0}, now = {.QuadPart = -1};
    SetFilePointerEx(h, zero, &now, FILE_CURRENT);
    return now.QuadPart;
}

// Whether a call with memory that cannot be used ended as Windows ends it.
static int refused(int which) {
    static BYTE got[CERT_B];
    DWORD count = 0, n = sizeof got;
    volatile DWORD code = 0;
    volatile BOOL r = TRUE;
    SetLastError(0);
    switch (which) {
    case 0: FAULT_CODE(code, r = ImageEnumerateCertificates(file, CERT_SECTION_TYPE_ANY, &count, nowhere, 2)); break;
    case 1: FAULT_CODE(code, r = ImageEnumerateCertificates(file, CERT_SECTION_TYPE_ANY, nowhere, NULL, 0)); break;
    case 2: FAULT_CODE(code, r = ImageGetCertificateHeader(file, 0, nowhere)); break;
    case 3: FAULT_CODE(code, r = ImageGetCertificateData(file, 0, nowhere, &n)); break;
    case 4: FAULT_CODE(code, r = ImageGetCertificateData(file, 0, NULL, &n)); break;
    default: FAULT_CODE(code, r = ImageGetCertificateData(file, 0, (WIN_CERTIFICATE *)got, nowhere)); break;
    }
#ifdef _WIN64
    return !code && !r && GetLastError() == ERROR_INVALID_PARAMETER;
#else
    (void)r;
    return code == EXCEPTION_ACCESS_VIOLATION;
#endif
}

static void certificate_files(void) {
    static const WCHAR name[] = L"m11_small_edges.bin";
    static BYTE got[CERT_B];
    make_image();
    DWORD n = 0;
    file = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, CREATE_ALWAYS,
                       FILE_FLAG_DELETE_ON_CLOSE, NULL);
    WriteFile(file, image, image_size, &n, NULL);
    check(n == image_size, "S-pointer the file");

    SetFilePointer(file, 77, NULL, FILE_BEGIN);
    DWORD count = 0, index[2] = {9, 9};
    check(ImageEnumerateCertificates(file, CERT_SECTION_TYPE_ANY, &count, index, 2) && count == 2 && index[0] == 0 &&
              index[1] == 1 && place(file) == 77,
          "S-pointer after a call");
    static const char *const BAD[] = {"S-pointer bad Indices",     "S-pointer bad CertificateCount", "S-pointer bad CertificateHeader",
                                      "S-pointer bad Certificate", "S-pointer NULL Certificate",     "S-pointer bad RequiredLength"};
    for (int i = 0; i < 6; i++)
        check(refused(i) && place(file) == 77, BAD[i]);
    HANDLE second = CreateFileW(name, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING,
                                FILE_FLAG_OVERLAPPED, NULL);
    n = sizeof got;
    check(ImageGetCertificateData(second, 1, (WIN_CERTIFICATE *)got, &n) && n == CERT_B && !memcmp(got, image + second_at, CERT_B),
          "S-overlapped a certificate");
    CloseHandle(second);
    CloseHandle(file);

    file = CreateFileW(name, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    WriteFile(file, image, image_size, &n, NULL);
    count = 5;
    SetLastError(0);
    check(!ImageEnumerateCertificates(file, CERT_SECTION_TYPE_ANY, &count, NULL, 0) &&
              GetLastError() == ERROR_INVALID_PARAMETER && count == 5,
          "S-handle no read access");
    CloseHandle(file);
    file = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    SetLastError(0);
    check(!ImageEnumerateCertificates(file, CERT_SECTION_TYPE_ANY, &count, NULL, 0) &&
              GetLastError() == ERROR_INVALID_PARAMETER,
          "S-handle an empty file");
    CloseHandle(file);
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);
    SetLastError(0);
    check(!ImageEnumerateCertificates(event, CERT_SECTION_TYPE_ANY, &count, NULL, 0) &&
              GetLastError() == ERROR_INVALID_PARAMETER,
          "S-handle an event");
    CloseHandle(event);
}

// ---------------------------------------------------------------- iphlpapi and powrprof

static DWORD echo(HANDLE h) {
    char reply[sizeof(ICMP_ECHO_REPLY) + 4 + 8];
    SetLastError(0);
    return IcmpSendEcho(h, 0x0100007F, "ping", 4, NULL, reply, sizeof reply, 1) ? 0 : GetLastError();
}

static int blocks(void) {
    PROCESS_HEAP_ENTRY e = {.lpData = NULL};
    int n = 0;
    HeapLock(GetProcessHeap());
    while (HeapWalk(GetProcessHeap(), &e))
        n += (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) != 0;
    HeapUnlock(GetProcessHeap());
    return n;
}

static void network(void) {
    HANDLE h = IcmpCreateFile();
    check(h != INVALID_HANDLE_VALUE && echo(h) != ERROR_INVALID_PARAMETER, "S-icmp a handle");
    check(echo(NULL) == ERROR_INVALID_PARAMETER, "S-icmp NULL");
    check(echo(INVALID_HANDLE_VALUE) == ERROR_INVALID_PARAMETER, "S-icmp INVALID_HANDLE_VALUE");
    check(IcmpCloseHandle(h), "S-icmp it closes");
    DWORD code = alone(L"bad-icmp");
    check(code == 0 || code == EXCEPTION_ACCESS_VIOLATION, "S-icmp handles that are none");

    PMIB_IF_TABLE2 table = NULL;
    check(GetIfTable2(&table) == NO_ERROR && table, "S-table a table");
    FreeMibTable(table);
    int before = blocks(), faults = 0;
    for (int i = 0; i < 100; i++) {
        DWORD code = 0;
        FAULT_CODE(code, GetIfTable2(nowhere));
        faults += code == EXCEPTION_ACCESS_VIOLATION;
    }
    int after = blocks();
    if (after - before >= 100)
        printf("  %d blocks left behind\n", after - before);
    check(faults == 100 && after - before < 50, "S-table nothing left behind");
}

// In a process of its own: Windows reads what such a handle points to.
static DWORD bad_icmp(void) {
    HANDLE h = IcmpCreateFile(), event = CreateEventW(NULL, TRUE, FALSE, NULL);
    SetErrorMode(SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS);
    IcmpCloseHandle(h);
    if (echo(h) != ERROR_INVALID_PARAMETER || echo(event) != ERROR_INVALID_PARAMETER)
        return 1;
    if (IcmpCloseHandle(h) || IcmpCloseHandle(event))
        return 2;
    return SetEvent(event) ? 0 : 3;
}

// Ends a notification of `w`. In 32 bits Windows may raise an RPC error of its own.
static BOOL ends(HWND w) {
    volatile DWORD code = 0;
    volatile BOOL r = FALSE;
    FAULT_CODE(code, r = WTSUnRegisterSessionNotification(w));
#ifndef _WIN64
    if (code == RPC_S_CALL_CANCELLED)
        return TRUE;
#endif
    return !code && r;
}

static void session(void) {
    HWND w = CreateWindowExW(0, L"STATIC", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL);
    SetLastError(0);
#ifdef _WIN64
    check(!WTSUnRegisterSessionNotification(w) && GetLastError() == ERROR_FILE_NOT_FOUND, "S-session none yet");
#endif
    check(WTSRegisterSessionNotification(w, NOTIFY_FOR_THIS_SESSION), "S-session one");
    check(ends(w), "S-session its end");
#ifdef _WIN64
    check(!WTSUnRegisterSessionNotification(w) && GetLastError() == ERROR_FILE_NOT_FOUND, "S-session once");
#endif
    check(!WTSRegisterSessionNotification(GetDesktopWindow(), 0) && GetLastError() == ERROR_WINDOW_OF_OTHER_THREAD,
          "S-session the desktop's window");
    DestroyWindow(w);
    check(!WTSRegisterSessionNotification(w, 0) && GetLastError() == ERROR_INVALID_PARAMETER, "S-session no window");
}

static void devices(void) {
    DEVINST node;
    ULONG len = 7;
    WCHAR list[4] = {7, 7};
    check(CM_Locate_DevNodeW(&node, (WCHAR *)L"NOSUCH\\THING\\0", 0) == CR_NO_SUCH_DEVNODE, "S-device no such device");
    check(CM_Locate_DevNodeW(&node, (WCHAR *)L"NOSUCH\\THING", 0) == CR_INVALID_DEVICE_ID, "S-device no ID");
    check(CM_Locate_DevNodeW(&node, (WCHAR *)L"NOSUCH\\TH ING\\0", 0) == CR_INVALID_DEVICE_ID, "S-device a space");
    check(CM_Get_Device_ID_List_SizeW(&len, NULL, CM_GETIDLIST_FILTER_ENUMERATOR) == CR_INVALID_POINTER && len == 0,
          "S-device a filter that is missing");
    check(CM_Get_Device_ID_List_SizeW(&len, L"NoSuchEnumerator", CM_GETIDLIST_FILTER_ENUMERATOR) == CR_SUCCESS && len == 1,
          "S-device an empty list");
    check(CM_Get_Device_ID_ListW(L"NoSuchEnumerator", list, 4, CM_GETIDLIST_FILTER_BUSRELATIONS) == CR_NO_SUCH_VALUE && list[0] == 0,
          "S-device relations of no device");
    len = 7;
    check(CM_Get_Device_ID_List_SizeW(&len, L"NoSuchEnumerator", 0x400) == CR_INVALID_FLAG && len == 7, "S-device a flag that is none");
    check(CM_Get_Device_ID_ListW(NULL, list, 0, 0) == CR_INVALID_POINTER, "S-device no room");
    // DEVPKEY_Device_InstanceId.
    static const DEVPROPKEY id = {{0x78c34fc8, 0x104a, 0x4aca, {0x9e, 0xa4, 0x52, 0x4d, 0x52, 0x99, 0x6e, 0x57}}, 256};
    DEVPROPTYPE type = 0;
    WCHAR text[32];
    len = sizeof text;
    CM_Locate_DevNodeW(&node, NULL, 0);
    check(CM_Get_DevNode_PropertyW(node, &id, &type, (BYTE *)text, &len, 0) == CR_SUCCESS && type == DEVPROP_TYPE_STRING && len == 26 &&
              !lstrcmpiW(text, L"HTREE\\ROOT\\0"),
          "S-device the root's ID");
}

static void net(void) {
    WCHAR remote[8];
    DWORD n = 8;
    check(WNetGetConnectionW(L"LPT1", remote, &n) == ERROR_FILE_NOT_FOUND, "S-net a port");
    check(WNetGetConnectionW(L"LPT:x", remote, &n) == ERROR_FILE_NOT_FOUND && WNetGetConnectionW(L"LPT", remote, &n) == ERROR_BAD_DEVICE,
          "S-net and what starts like one");
#ifdef _WIN64
    // A fault in 32 bits.
    check(WNetGetConnectionW(NULL, remote, &n) == ERROR_INVALID_ADDRESS && GetLastError() == ERROR_INVALID_ADDRESS, "S-net NULL");
    check(WNetOpenEnumW(RESOURCE_CONNECTED, RESOURCETYPE_ANY, 0, NULL, NULL) == ERROR_INVALID_ADDRESS, "S-net no place for a handle");
#endif
    BYTE b[64];
    n = sizeof b;
    check(WNetGetUniversalNameW(L"x", 3, b, &n) == ERROR_BAD_DEVICE, "S-net no path before no level");
    HANDLE h = NULL;
    DWORD count = 1;
    check(WNetOpenEnumW(RESOURCE_CONNECTED, RESOURCETYPE_ANY, 0, NULL, &h) == NO_ERROR && h, "S-net an enumeration");
    check(WNetEnumResourceW(h, &count, b, &n) == ERROR_NO_MORE_ITEMS, "S-net of nothing");
    check(WNetCloseEnum(h) == NO_ERROR, "S-net its end");
    check(WNetOpenEnumW(RESOURCE_RECENT, RESOURCETYPE_ANY, 0, NULL, &h) == NO_ERROR && h && WNetCloseEnum(h) == NO_ERROR, "S-net recent ones");
    check(WNetOpenEnumW(77, RESOURCETYPE_ANY, 0, NULL, &h) == ERROR_INVALID_PARAMETER, "S-net no such scope");
}

static void profile(void) {
    HANDLE token;
    WCHAR path[MAX_PATH];
    DWORD n = MAX_PATH;
    OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_DEFAULT, &token);
    SetLastError(0);
    check(!GetUserProfileDirectoryW(token, path, &n) && GetLastError() == ERROR_INVALID_HANDLE, "S-profile no TOKEN_QUERY");
    SetLastError(0);
    check(!GetUserProfileDirectoryW((HANDLE)-5, path, &n) && GetLastError() == ERROR_INVALID_HANDLE, "S-profile the thread's token");
    check(GetUserProfileDirectoryW((HANDLE)-4, path, &n), "S-profile the process' token");
    WCHAR part[MAX_PATH] = {7, 7};
    DWORD whole = wcslen(path) + 1;
    n = whole - 1;
    check(!GetUserProfileDirectoryW((HANDLE)-4, part, &n) && n == whole && wcslen(part) == whole - 2 && !wmemcmp(part, path, whole - 2),
          "S-profile a part of it");
    CloseHandle(token);
}

static void power(void) {
    static BYTE out[24 * 512];
    ULONG zero = 0;
    check(CallNtPowerInformation(ProcessorInformation, NULL, 0, out, sizeof out) == 0, "S-power without a buffer");
    check(CallNtPowerInformation(ProcessorInformation, &zero, sizeof zero, out, sizeof out) == (LONG)0xC000000D,
          "S-power with one");
    check(CallNtPowerInformation(ProcessorInformation, &zero, 0, out, sizeof out) == 0, "S-power with one of no length");
    check(CallNtPowerInformation(ProcessorInformation, NULL, 0, out, 0) == (LONG)0xC000000D, "S-power no room");
    check(CallNtPowerInformation(97, NULL, 0, out, sizeof out) == (LONG)0xC000000D, "S-power no such level");
}

int main(int argc, char **argv) {
    nowhere = VirtualAlloc(NULL, 4096, MEM_RESERVE, PAGE_NOACCESS);
    if (argc > 1)
        TerminateProcess(GetCurrentProcess(), strcmp(argv[1], "bad-icmp") ? bad_index() : bad_icmp());
    bad_index_alone();
    tasks();
    certificate_files();
    network();
    power();
    session();
    devices();
    net();
    profile();
    printf("small DLLs: %d ok, %d failed\n", ok, failures);
    return failures != 0;
}
