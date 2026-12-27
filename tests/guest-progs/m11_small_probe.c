// level: crt
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00
// link: avrt cfgmgr32 imagehlp iphlpapi mpr powrprof sensapi userenv wsock32 wtsapi32 user32 advapi32
//
// Observation only (M11, D1440, D1442): what the small system DLLs answer where
// Learn is silent or minwine's answer is inferred. It checks nothing. Every line
// is "observe <DLL> <what>: <result> error <last error>", or "exception <code>".
// The last error is set to 12345 before each call. It prints no address, handle,
// name or index of the machine, only how they compare.
//
//   avrt      TaskIndex on input and output, a second association, ends by
//             another thread, twice and after the thread, priorities, and how
//             long an index is good
//   imagehlp  on this program's own file, with two certificates after it: the
//             file pointer after each call; overlapped, write-only and empty
//             files; outputs that cannot be written; two threads on one handle
//   iphlpapi  ICMP handles that are none and the lengths of a reply buffer (to
//             127.0.0.1 only); rows and tables; compartments
//   powrprof  an InputBuffer where Learn wants NULL, other lengths
//   cfgmgr32  filters, flags, properties of the root and their NULLs
//   userenv   tokens that are none, short and missing buffers
//   wtsapi32  windows that are none, flags, twice
//   mpr       local names of each form, levels, enumerations without a search
//   sensapi   NULL, and the two functions that do nothing any more
//   wsock32   the IPPROTO_IP options of Windows Sockets 1.1, and flags of recv
#include <winsock.h>
#include <windows.h>
#include <avrt.h>
#include <cfgmgr32.h>
#include <imagehlp.h>
#include <iphlpapi.h>
#include <icmpapi.h>
#include <powrprof.h>
#include <sensapi.h>
#include <stdio.h>
#include <string.h>
#include <userenv.h>
#include <winnetwk.h>
#include <wtsapi32.h>

#include "fault_code.h"
#include "own_image.h"

// netioapi.h needs winsock2.h, which winsock.h excludes.
DWORD WINAPI GetIfTable2(void **);
DWORD WINAPI GetIfTable2Ex(int, void **);
DWORD WINAPI GetIfEntry2(void *);
void WINAPI FreeMibTable(void *);
DWORD WINAPI GetAdaptersAddresses(ULONG, ULONG, void *, void *, ULONG *);

static void *nowhere;
static const char *dll = "";

static void result(const char *what, DWORD code, long long r, DWORD error) {
    if (code)
        printf("observe %s %s: exception %#lx\n", dll, what, code);
    else
        printf("observe %s %s: %lld error %lu\n", dll, what, r, error);
    fflush(stdout);
}

#define CALL(what, expr)                                                                                               \
    do {                                                                                                               \
        const char *volatile what_ = what; /* a jump out of a fault may lose it */                                     \
        DWORD code_ = 0, error_;                                                                                       \
        long long r_ = 0;                                                                                              \
        SetLastError(12345);                                                                                           \
        FAULT_CODE(code_, r_ = (long long)(expr));                                                                     \
        error_ = GetLastError();                                                                                       \
        result(what_, code_, r_, error_);                                                                              \
    } while (0)

#define SAY(what, ...)                                                                                                 \
    do {                                                                                                               \
        printf("observe %s %s: ", dll, what);                                                                          \
        printf(__VA_ARGS__);                                                                                           \
        printf("\n");                                                                                                  \
        fflush(stdout);                                                                                                \
    } while (0)

static DWORD in_thread(LPTHREAD_START_ROUTINE f, void *arg) {
    DWORD code = 0xDEAD;
    HANDLE t = CreateThread(NULL, 0, f, arg, 0, NULL);
    if (WaitForSingleObject(t, 20000) == WAIT_OBJECT_0)
        GetExitCodeThread(t, &code);
    CloseHandle(t);
    return code;
}

// ---------------------------------------------------------------- avrt

static DWORD first_index;

static DWORD WINAPI revert_other(void *h) {
    CALL("end by another thread", AvRevertMmThreadCharacteristics(h));
    return 0;
}

static DWORD WINAPI priority_other(void *h) {
    CALL("priority by another thread", AvSetMmThreadPriority(h, AVRT_PRIORITY_HIGH));
    return 0;
}

static DWORD WINAPI join(void *p) {
    (void)p;
    DWORD i = first_index;
    SetLastError(12345);
    HANDLE h = AvSetMmThreadCharacteristicsW(L"Games", &i);
    SAY("join by another thread", "%d error %lu, the same index %d", h != NULL, GetLastError(), i == first_index);
    if (h)
        AvRevertMmThreadCharacteristics(h);
    i = 0;
    h = AvSetMmThreadCharacteristicsW(L"Games", &i);
    SAY("index 0 in another thread while one is open", "%d, the same index %d", h != NULL, i == first_index);
    if (h)
        AvRevertMmThreadCharacteristics(h);
    return 0;
}

static HANDLE left;
static DWORD WINAPI leaves(void *p) {
    DWORD i = 0;
    left = AvSetMmThreadCharacteristicsW(p ? p : L"Audio", &i);
    return left != NULL;
}

// Each in a thread of its own.
static DWORD WINAPI no_index(void *p) {
    DWORD i = 0, old, *ro = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    VirtualProtect(ro, 4096, PAGE_READONLY, &old);
    if (p == nowhere)
        CALL("TaskIndex that cannot be read", AvSetMmThreadCharacteristicsW(L"Games", nowhere) != NULL);
    else if (p)
        CALL("TaskIndex that cannot be written", AvSetMmThreadCharacteristicsW(L"Games", ro) != NULL);
    else
        CALL("NULL TaskIndex", AvSetMmThreadCharacteristicsW(L"Games", NULL) != NULL);
    CALL("the call after", AvSetMmThreadCharacteristicsW(L"Games", &i) != NULL);
    return 0;
}

static DWORD left_index;
static HANDLE goes_on;

static void use_index(const char *what, const WCHAR *task) {
    DWORD i = left_index;
    SetLastError(12345);
    HANDLE h = AvSetMmThreadCharacteristicsW(task, &i);
    DWORD e = GetLastError();
    SAY(what, "%d error %lu, kept %d", h != NULL, e, i == left_index);
    if (h)
        AvRevertMmThreadCharacteristics(h);
}

static DWORD WINAPI another_task(void *p) {
    (void)p;
    use_index("an index in use with another task", L"Audio");
    return 0;
}

static DWORD WINAPI leaves_index(void *p) {
    (void)p;
    left_index = 0;
    left = AvSetMmThreadCharacteristicsW(L"Games", &left_index);
    return 0;
}

static DWORD WINAPI holds_index(void *p) {
    DWORD i = left_index;
    HANDLE h = AvSetMmThreadCharacteristicsW(L"Games", &i);
    SetEvent(p);
    WaitForSingleObject(goes_on, 10000);
    AvRevertMmThreadCharacteristics(h);
    return 0;
}

static DWORD WINAPI indices(void *p) {
    (void)p;
    left_index = 0;
    HANDLE h = AvSetMmThreadCharacteristicsW(L"Games", &left_index);
    DWORD i = 9999;
    CALL("a second one with a bad index", AvSetMmThreadCharacteristicsW(L"Games", &i) != NULL);
    CALL("a second one of no such task", AvSetMmThreadCharacteristicsW(L"No Such Task", &i) != NULL);
    in_thread(another_task, NULL);
    CALL("end INVALID_HANDLE_VALUE with one", AvRevertMmThreadCharacteristics(INVALID_HANDLE_VALUE));
    i = 0;
    CALL("a second one after that", AvSetMmThreadCharacteristicsW(L"Games", &i) != NULL);
    HANDLE ready = CreateEventW(NULL, TRUE, FALSE, NULL);
    goes_on = CreateEventW(NULL, TRUE, FALSE, NULL);
    HANDLE t = CreateThread(NULL, 0, holds_index, ready, 0, NULL);
    WaitForSingleObject(ready, 10000);
    CALL("end the one", AvRevertMmThreadCharacteristics(h));
    use_index("its index while another thread has it", L"Games");
    SetEvent(goes_on);
    WaitForSingleObject(t, 10000);
    use_index("its index once nobody has it", L"Games");
    in_thread(leaves_index, NULL);
    use_index("the index of one whose thread has ended", L"Games");
    CALL("the end of that one", AvRevertMmThreadCharacteristics(left));
    use_index("its index then", L"Games");
    return 0;
}

static DWORD WINAPI bad_indices(void *p) {
    (void)p;
    static const DWORD values[] = {0x7ffffff0, 0xffffffff, 1, 9999};
    for (int k = 0; k < 4; k++) {
        DWORD i = values[k];
        char what[64];
        sprintf(what, "TaskIndex %#lx given by nobody", values[k]);
        SetLastError(12345);
        HANDLE h = AvSetMmThreadCharacteristicsW(L"Games", &i);
        DWORD e = GetLastError();
        SAY(what, "%d error %lu, kept %d", h != NULL, e, i == values[k]);
        if (h)
            AvRevertMmThreadCharacteristics(h);
    }
    return 0;
}

static void avrt(void) {
    dll = "avrt";
    in_thread(bad_indices, NULL);
    DWORD i = 0;
    SetLastError(12345);
    HANDLE h = AvSetMmThreadCharacteristicsW(L"Games", &i);
    DWORD e = GetLastError();
    first_index = i;
    SAY("Games", "%d error %lu, index not 0 %d", h != NULL, e, i != 0);
    for (int p = -4; p <= 4; p++) {
        char what[32];
        sprintf(what, "priority %d", p);
        CALL(what, AvSetMmThreadPriority(h, p));
    }
    DWORD j = 0;
    SetLastError(12345);
    HANDLE h2 = AvSetMmThreadCharacteristicsW(L"Games", &j);
    e = GetLastError();
    SAY("a second one in the same thread", "%d error %lu, the same handle %d, the same index %d", h2 != NULL, e, h2 == h,
        j == i);
    if (h2 && h2 != h)
        CALL("end the second", AvRevertMmThreadCharacteristics(h2));
    j = i;
    SetLastError(12345);
    h2 = AvSetMmThreadCharacteristicsW(L"Games", &j);
    e = GetLastError();
    SAY("a second one with the index", "%d error %lu", h2 != NULL, e);
    if (h2 && h2 != h)
        CALL("end the second", AvRevertMmThreadCharacteristics(h2));
    in_thread(join, NULL);
    in_thread(priority_other, h);
    in_thread(revert_other, h);
    CALL("end", AvRevertMmThreadCharacteristics(h));
    CALL("end again", AvRevertMmThreadCharacteristics(h));
    CALL("priority after the end", AvSetMmThreadPriority(h, AVRT_PRIORITY_NORMAL));
    j = i;
    SetLastError(12345);
    h = AvSetMmThreadCharacteristicsW(L"Games", &j);
    e = GetLastError();
    SAY("the index after the end", "%d error %lu, kept %d", h != NULL, e, j == i);
    if (h)
        AvRevertMmThreadCharacteristics(h);
    j = i;
    SetLastError(12345);
    h = AvSetMmThreadCharacteristicsW(L"Audio", &j);
    e = GetLastError();
    SAY("the index with another task", "%d error %lu, kept %d", h != NULL, e, j == i);
    if (h)
        AvRevertMmThreadCharacteristics(h);
    j = 0;
    h = AvSetMmThreadCharacteristicsA("gAmEs", &j);
    SAY("another case", "%d, index as before %d", h != NULL, j == i);
    if (h)
        AvRevertMmThreadCharacteristics(h);
    j = 77;
    CALL("no such task and a bad index", AvSetMmThreadCharacteristicsW(L"No Such Task", &j) != NULL);
    j = 0;
    CALL("no such task", AvSetMmThreadCharacteristicsW(L"No Such Task", &j) != NULL);
    CALL("empty name", AvSetMmThreadCharacteristicsW(L"", &j) != NULL);
    CALL("NULL name", AvSetMmThreadCharacteristicsW(NULL, &j) != NULL);
    CALL("end NULL", AvRevertMmThreadCharacteristics(NULL));
    CALL("end INVALID_HANDLE_VALUE", AvRevertMmThreadCharacteristics(INVALID_HANDLE_VALUE));
    in_thread(leaves, NULL);
    CALL("end after its thread", AvRevertMmThreadCharacteristics(left));
    int n = 0;
    for (int k = 0; k < 300; k++)
        n += in_thread(leaves, L"Games") == 1;
    SAY("300 threads that leave theirs", "%d", n);
    in_thread(no_index, NULL);
    in_thread(no_index, nowhere);
    in_thread(no_index, L"");
    in_thread(indices, NULL);
}

// ---------------------------------------------------------------- imagehlp

static const WCHAR name[] = L"m11_small_probe.bin";

static HANDLE open_image(DWORD access, DWORD flags) { return CreateFileW(name, access, 7, NULL, OPEN_EXISTING, flags, NULL); }

static void place(HANDLE h, const char *what) {
    LARGE_INTEGER zero = {.QuadPart = 0}, now = {.QuadPart = -1};
    SetFilePointerEx(h, zero, &now, FILE_CURRENT);
    SAY(what, "%lld", now.QuadPart);
    SetFilePointer(h, 77, NULL, FILE_BEGIN);
}

static void enumerate(HANDLE h, const char *what) {
    DWORD count = 5, index[3] = {9, 9, 9};
    SetLastError(12345);
    BOOL r = ImageEnumerateCertificates(h, CERT_SECTION_TYPE_ANY, &count, index, 3);
    SAY(what, "%d error %lu, count %lu, indices %lu %lu %lu", r, GetLastError(), count, index[0], index[1], index[2]);
}

static HANDLE shared;
static volatile LONG wrong;
static DWORD WINAPI certificates(void *p) {
    DWORD which = (DWORD)(ULONG_PTR)p, len = which ? CERT_B : CERT_A;
    static __thread BYTE got[CERT_B];
    for (int i = 0; i < 2000; i++) {
        DWORD n = sizeof got;
        if (!ImageGetCertificateData(shared, which, (void *)got, &n) || n != len ||
            memcmp(got, image + (which ? second_at : table_at), len))
            InterlockedIncrement(&wrong);
    }
    return 0;
}

static void imagehlp(void) {
    dll = "imagehlp";
    make_image();
    DWORD n = 0;
    HANDLE h = CreateFileW(name, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(h, image, image_size, &n, NULL);
    CloseHandle(h);
    h = open_image(GENERIC_READ, 0);
    SetFilePointer(h, 77, NULL, FILE_BEGIN);
    enumerate(h, "enumerate");
    place(h, "the file pointer after enumerate, from 77");
    static BYTE cert[CERT_B];
    CALL("header", ImageGetCertificateHeader(h, 1, (void *)cert));
    place(h, "the file pointer after header");
    n = sizeof cert;
    CALL("data", ImageGetCertificateData(h, 1, (void *)cert, &n));
    SAY("data's length and bytes", "%lu %d", n, !memcmp(cert, image + second_at, CERT_B));
    place(h, "the file pointer after data");
    n = 8;
    CALL("data with too little room", ImageGetCertificateData(h, 1, (void *)cert, &n));
    place(h, "the file pointer after too little room");
    CALL("header past the table", ImageGetCertificateHeader(h, 7, (void *)cert));
    place(h, "the file pointer after a failure");
    DWORD count = 5;
    CALL("Indices that cannot be written", ImageEnumerateCertificates(h, CERT_SECTION_TYPE_ANY, &count, nowhere, 2));
    place(h, "the file pointer after that");
    CALL("CertificateCount that cannot be written",
         ImageEnumerateCertificates(h, CERT_SECTION_TYPE_ANY, nowhere, NULL, 0));
    place(h, "the file pointer after that");
    CALL("CertificateHeader that cannot be written", ImageGetCertificateHeader(h, 0, nowhere));
    place(h, "the file pointer after that");
    n = sizeof cert;
    CALL("Certificate that cannot be written", ImageGetCertificateData(h, 0, nowhere, &n));
    place(h, "the file pointer after that");
    n = sizeof cert;
    CALL("NULL Certificate with room", ImageGetCertificateData(h, 0, NULL, &n));
    SAY("its length", "%lu", n);
    CALL("RequiredLength that cannot be read", ImageGetCertificateData(h, 0, (void *)cert, nowhere));
    shared = h;
    HANDLE t[4];
    for (int i = 0; i < 4; i++)
        t[i] = CreateThread(NULL, 0, certificates, (void *)(ULONG_PTR)(i & 1), 0, NULL);
    WaitForMultipleObjects(4, t, TRUE, 60000);
    SAY("four threads on one handle, some answers wrong", "%d", wrong != 0);
    CloseHandle(h);
    h = open_image(GENERIC_READ, FILE_FLAG_OVERLAPPED);
    enumerate(h, "an overlapped file");
    n = sizeof cert;
    CALL("data of an overlapped file", ImageGetCertificateData(h, 0, (void *)cert, &n));
    CloseHandle(h);
    h = open_image(GENERIC_WRITE, 0);
    enumerate(h, "a file open for writing alone");
    CloseHandle(h);
    h = open_image(FILE_READ_ATTRIBUTES, 0);
    enumerate(h, "a file open for its attributes alone");
    CloseHandle(h);
    h = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 7, NULL, TRUNCATE_EXISTING, 0, NULL);
    enumerate(h, "an empty file");
    CloseHandle(h);
    DeleteFileW(name);
    h = CreateEventW(NULL, TRUE, FALSE, NULL);
    enumerate(h, "an event");
    CloseHandle(h);
    enumerate(h, "a closed handle");
    enumerate(NULL, "NULL");
}

// ---------------------------------------------------------------- iphlpapi

static DWORD echo(HANDLE h, DWORD size) {
    static BYTE reply[256];
    return IcmpSendEcho(h, 0x0100007F, "ping", 4, NULL, reply, size, 1000);
}

static void iphlpapi(void) {
    dll = "iphlpapi";
    const DWORD one = sizeof(ICMP_ECHO_REPLY);
    HANDLE h = IcmpCreateFile();
    CALL("echo", echo(h, 256));
    CALL("echo, a reply, its data and 8", echo(h, one + 4 + 8));
    CALL("echo, a reply, its data and 7", echo(h, one + 4 + 7));
    CALL("echo, a reply and its data", echo(h, one + 4));
    CALL("echo, a reply", echo(h, one));
    CALL("echo, less than a reply", echo(h, one - 1));
    CALL("echo, no room", echo(h, 0));
    CALL("echo, NULL reply", IcmpSendEcho(h, 0x0100007F, "ping", 4, NULL, NULL, 256, 1000));
    CALL("echo by NULL", echo(NULL, 256));
    CALL("echo by INVALID_HANDLE_VALUE", echo(INVALID_HANDLE_VALUE, 256));
    CALL("echo by NULL, no room", echo(NULL, 0));
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);
    CALL("echo by an event", echo(event, 256));
    CALL("close", IcmpCloseHandle(h));
    CALL("echo by a closed handle", echo(h, 256));
    CALL("close again", IcmpCloseHandle(h));
    CALL("close NULL", IcmpCloseHandle(NULL));
    CALL("close INVALID_HANDLE_VALUE", IcmpCloseHandle(INVALID_HANDLE_VALUE));
    CALL("close an event", IcmpCloseHandle(event));
    CALL("the event after", SetEvent(event));
    void *table = nowhere;
    CALL("GetIfTable2 NULL", GetIfTable2(NULL));
    CALL("GetIfTable2 that cannot be written", GetIfTable2(nowhere));
    CALL("GetIfTable2Ex level 2", GetIfTable2Ex(2, &table));
    if (table && table != nowhere)
        FreeMibTable(table);
    table = nowhere;
    CALL("GetIfTable2Ex level 3", GetIfTable2Ex(3, &table));
    SAY("its table", "untouched %d NULL %d", table == nowhere, table == NULL);
    CALL("GetIfTable2Ex level 3 and NULL", GetIfTable2Ex(3, NULL));
    CALL("FreeMibTable NULL", (FreeMibTable(NULL), 1));
    // MIB_IF_ROW2: InterfaceLuid, InterfaceIndex, ...
    static ULONG64 row[1352 / 8];
    CALL("GetIfEntry2 NULL", GetIfEntry2(NULL));
    CALL("GetIfEntry2 of nothing", GetIfEntry2(row));
    row[1] = 0x7ffffff0;
    CALL("GetIfEntry2 of no such index", GetIfEntry2(row));
    row[0] = 0x7ffffff000000000;
    row[1] = 0;
    CALL("GetIfEntry2 of no such LUID", GetIfEntry2(row));
    CALL("compartment", GetCurrentThreadCompartmentId());
    CALL("compartment 1", SetCurrentThreadCompartmentId(1));
    CALL("compartment 0", SetCurrentThreadCompartmentId(0));
    CALL("compartment 77", SetCurrentThreadCompartmentId(77));
    ULONG size = 0;
    CALL("GetAdaptersInfo NULL size", GetAdaptersInfo(NULL, NULL));
    CALL("GetAdaptersAddresses family 99", GetAdaptersAddresses(99, 0, NULL, NULL, &size));
    CALL("GetAdaptersAddresses Reserved", GetAdaptersAddresses(AF_UNSPEC, 0, nowhere, NULL, &size));
    CALL("GetAdaptersAddresses NULL size", GetAdaptersAddresses(AF_UNSPEC, 0, NULL, NULL, NULL));
}

// ---------------------------------------------------------------- powrprof

static void powrprof(void) {
    dll = "powrprof";
    static BYTE out[24 * 512];
    static ULONG in[64];
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    ULONG all = si.dwNumberOfProcessors * 24;
    // Levels that only read (Learn).
    static const int levels[] = {4, 5, 11, 12, 14, 15, 16};
    for (int i = 0; i < 7; i++) {
        char what[64];
        POWER_INFORMATION_LEVEL l = levels[i];
        sprintf(what, "level %d", l);
        CALL(what, CallNtPowerInformation(l, NULL, 0, out, sizeof out));
        sprintf(what, "level %d with an InputBuffer", l);
        CALL(what, CallNtPowerInformation(l, in, 4, out, sizeof out));
        sprintf(what, "level %d with an InputBuffer of no length", l);
        CALL(what, CallNtPowerInformation(l, in, 0, out, sizeof out));
        sprintf(what, "level %d with a length and no InputBuffer", l);
        CALL(what, CallNtPowerInformation(l, NULL, 4, out, sizeof out));
        sprintf(what, "level %d with no room", l);
        CALL(what, CallNtPowerInformation(l, NULL, 0, out, 0));
        sprintf(what, "level %d without an OutputBuffer", l);
        CALL(what, CallNtPowerInformation(l, NULL, 0, NULL, sizeof out));
        sprintf(what, "level %d with neither", l);
        CALL(what, CallNtPowerInformation(l, NULL, 0, NULL, 0));
        sprintf(what, "level %d with an InputBuffer and no room", l);
        CALL(what, CallNtPowerInformation(l, in, 4, out, 0));
        sprintf(what, "level %d into what cannot be written", l);
        CALL(what, CallNtPowerInformation(l, NULL, 0, nowhere, 4096));
    }
    CALL("exact room", CallNtPowerInformation(ProcessorInformation, NULL, 0, out, all));
    CALL("one byte short", CallNtPowerInformation(ProcessorInformation, NULL, 0, out, all - 1));
    for (int l = 97; l <= 128; l++) {
        char what[64];
        sprintf(what, "level %d, which no header names", l);
        CALL(what, CallNtPowerInformation(l, NULL, 0, out, sizeof out));
    }
    CALL("level 9999", CallNtPowerInformation(9999, NULL, 0, out, sizeof out));
}

// ---------------------------------------------------------------- cfgmgr32

static void property(const char *what, DEVINST node, const DEVPROPKEY *key, int kind, BYTE *buffer, ULONG size, ULONG flags) {
    DEVPROPTYPE type = 0x77;
    ULONG n = size;
    CONFIGRET r = CM_Get_DevNode_PropertyW(node, key, kind ? &type : NULL, buffer, size == 0x77 ? NULL : &n, flags);
    SAY(what, "%lu, type %#lx, size %lu", r, type, n);
}

static void cfgmgr32(void) {
    dll = "cfgmgr32";
    static const WCHAR *const ids[] = {NULL, L"", L"HTREE\\ROOT\\0", L"htree\\root\\0", L"HTREE\\ROOT\\1", L"HTREE\\ROOT",
                                       L"NOSUCH\\THING\\0", L"no backslash", L"\\",
                                       L"\\\\", L"NOSUCH\\\\0", L"NOSUCH\\THING\\", L"\\THING\\0", L"NOSUCH\\THING\\0\\1",
                                       L"NOSUCH\\TH ING\\0", L"NOSUCH\\TH,ING\\0"};
    DEVINST root = 0, node;
    CM_Locate_DevNodeW(&root, NULL, 0);
    for (int i = 0; i < 16; i++) {
        node = 0x77;
        CONFIGRET r = CM_Locate_DevNodeW(&node, (WCHAR *)ids[i], 0);
        printf("observe cfgmgr32 locate %ls: %lu, node 0 %d kept %d the root %d\n", ids[i] ? ids[i] : L"NULL", r, node == 0,
               node == 0x77, node == root);
    }
    for (ULONG f = 1; f <= 0x10; f <<= 1) {
        char what[64];
        sprintf(what, "locate the root with flags %#lx", f);
        CALL(what, CM_Locate_DevNodeW(&node, NULL, f));
    }
    CALL("locate without an output", CM_Locate_DevNodeW(NULL, NULL, 0));
    CALL("locate without an output, bad flags", CM_Locate_DevNodeW(NULL, NULL, 0x100));

    static const ULONG filters[] = {0, 1, 2, 4, 8, 0x10, 0x20, 0x40, 0x80, 0x100, 0x200, 0x400, 3, 0x101, 0x300, 0x10000000, 0x10000002, 0x80000000};
    for (int i = 0; i < 18; i++) {
        ULONG len = 0x77;
        CONFIGRET r = CM_Get_Device_ID_List_SizeW(&len, NULL, filters[i]);
        printf("observe cfgmgr32 list size, flags %#lx, no filter: %lu, length 0 %d kept %d\n", filters[i], r, len == 0,
               len == 0x77);
        // Not by service: that may make a node (Learn).
        if (filters[i] & 2)
            continue;
        len = 0x77;
        r = CM_Get_Device_ID_List_SizeW(&len, L"NoSuchEnumerator", filters[i]);
        printf("observe cfgmgr32 list size, flags %#lx, a filter of nothing: %lu, length 0 %d one %d kept %d\n", filters[i], r,
               len == 0, len == 1, len == 0x77);
        WCHAR b[4] = {7, 7, 7, 7};
        r = CM_Get_Device_ID_ListW(L"NoSuchEnumerator", b, 4, filters[i]);
        printf("observe cfgmgr32 list, flags %#lx, a filter of nothing: %lu, first %d second %d\n", filters[i], r, b[0], b[1]);
    }
    static const WCHAR *const classes[] = {L"{11111111-2222-3333-4444-555555555555}", L"11111111-2222-3333-4444-555555555555", L"",
                                           L"{11111111-2222-3333-4444-555555555555"};
    for (int i = 0; i < 4; i++) {
        ULONG len = 0x77;
        CONFIGRET r = CM_Get_Device_ID_List_SizeW(&len, classes[i], 0x200);
        printf("observe cfgmgr32 list size, class \"%ls\": %lu, length %lu\n", classes[i], r, len);
    }
    WCHAR b[4] = {7, 7, 7, 7};
    CALL("list, no room", CM_Get_Device_ID_ListW(NULL, b, 0, 0));
    CALL("list, room for one", CM_Get_Device_ID_ListW(NULL, b, 1, 0));
    CALL("list, no buffer", CM_Get_Device_ID_ListW(NULL, NULL, 4, 0));
    CALL("list, no buffer, no room", CM_Get_Device_ID_ListW(NULL, NULL, 0, 0));
    CALL("list, bad flags, no buffer", CM_Get_Device_ID_ListW(NULL, NULL, 4, 0x80000000));
    CALL("list size, no output", CM_Get_Device_ID_List_SizeW(NULL, NULL, 0));

    // DEVPKEY_Device_InstanceId, and a key that nothing has.
    static const DEVPROPKEY id = {{0x78c34fc8, 0x104a, 0x4aca, {0x9e, 0xa4, 0x52, 0x4d, 0x52, 0x99, 0x6e, 0x57}}, 256};
    static const DEVPROPKEY none = {{0x11111111, 0x2222, 0x3333, {1, 2, 3, 4, 5, 6, 7, 8}}, 5};
    static BYTE v[256];
    property("the root's id", root, &id, 1, v, sizeof v, 0);
    property("the root's id, no room", root, &id, 1, NULL, 0, 0);
    property("the root's id, no buffer but a size", root, &id, 1, NULL, 64, 0);
    property("the root's id, a buffer of no size", root, &id, 1, v, 0, 0);
    property("no such property", root, &none, 1, v, sizeof v, 0);
    property("no such property, no room", root, &none, 1, NULL, 0, 0);
    property("no such property, no buffer but a size", root, &none, 1, NULL, 64, 0);
    property("no key", root, NULL, 1, v, sizeof v, 0);
    property("no key, no room", root, NULL, 1, NULL, 0, 0);
    property("no key, no buffer but a size", root, NULL, 1, NULL, 64, 0);
    property("no key, no such node", 0x7ffffff0, NULL, 1, v, sizeof v, 0);
    property("no key, flags", root, NULL, 1, v, sizeof v, 1);
    property("no type", root, &none, 0, v, sizeof v, 0);
    property("no size", root, &none, 1, v, 0x77, 0);
    property("flags", root, &none, 1, v, sizeof v, 1);
    property("no such node", 0x7ffffff0, &none, 1, v, sizeof v, 0);
    property("no such node, no buffer but a size", 0, &none, 1, NULL, 64, 0);
    property("no such node, flags", 0, &none, 1, v, sizeof v, 1);
}

// ---------------------------------------------------------------- userenv

static void profile(const char *what, HANDLE token, DWORD room) {
    static WCHAR b[1024];
    b[0] = 7;
    DWORD n = room, e;
    SetLastError(12345);
    BOOL r = GetUserProfileDirectoryW(token, room == 0xffffffff ? NULL : b, &n);
    e = GetLastError();
    static DWORD need;
    if (r)
        need = wcslen(b) + 1;
    SAY(what, "%d error %lu, size kept %d, the length and one %d, buffer untouched %d", r, e, n == room,
        n == wcslen(b) + 1, b[0] == 7);
    if (!r && need && n != room)
        SAY(what, "the size less the length and one is %ld", (long)(n - need));
}

static void userenv(void) {
    dll = "userenv";
    HANDLE token, no_query, event = CreateEventW(NULL, TRUE, FALSE, NULL);
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token);
    OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_DEFAULT, &no_query);
    profile("a token", token, 1024);
    profile("too little room", token, 3);
    static WCHAR path[1024], part[1024];
    DWORD whole = 1024, some;
    GetUserProfileDirectoryW(token, path, &whole);
    for (int less = 1; less <= 3; less++) {
        memset(part, 7, sizeof part);
        some = wcslen(path) + 1 - less;
        BOOL r = GetUserProfileDirectoryW(token, part, &some);
        size_t same = 0;
        while (same < whole && part[same] == path[same])
            same++;
        SAY("room for some of it", "%d less: %d, the size less the length and one is %ld, %ld units written, then %#x", less, r,
            (long)(some - whole), (long)(same - wcslen(path)), part[same]);
    }
    profile("no room", token, 0);
    profile("no buffer", token, 0xffffffff);
    profile("NULL", NULL, 1024);
    profile("an event", event, 1024);
    profile("a token without TOKEN_QUERY", no_query, 1024);
    profile("-1", (HANDLE)-1, 1024);
    profile("-4", (HANDLE)-4, 1024);
    profile("-5", (HANDLE)-5, 1024);
    profile("-6", (HANDLE)-6, 1024);
    profile("-7", (HANDLE)-7, 1024);
    profile("NULL, too little room", NULL, 3);
    WCHAR b[8];
    CALL("no size", GetUserProfileDirectoryW(token, b, NULL));
    CALL("NULL and no size", GetUserProfileDirectoryW(NULL, b, NULL));
    DWORD n = 1024;
    CALL("a buffer that cannot be written", GetUserProfileDirectoryW(token, nowhere, &n));
    CALL("a size that cannot be read", GetUserProfileDirectoryW(token, b, nowhere));
}

// ---------------------------------------------------------------- wtsapi32

static void wtsapi32(void) {
    dll = "wtsapi32";
    HWND w = CreateWindowExW(0, L"STATIC", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL);
    CALL("unregister what never registered", WTSUnRegisterSessionNotification(w));
    CALL("register, flags 2", WTSRegisterSessionNotification(w, 2));
    CALL("register, flags -1", WTSRegisterSessionNotification(w, 0xffffffff));
    CALL("register", WTSRegisterSessionNotification(w, NOTIFY_FOR_THIS_SESSION));
    CALL("register again", WTSRegisterSessionNotification(w, NOTIFY_FOR_THIS_SESSION));
    CALL("register for all", WTSRegisterSessionNotification(w, NOTIFY_FOR_ALL_SESSIONS));
    CALL("unregister", WTSUnRegisterSessionNotification(w));
    CALL("unregister again", WTSUnRegisterSessionNotification(w));
    CALL("unregister a third time", WTSUnRegisterSessionNotification(w));
    CALL("unregister a fourth time", WTSUnRegisterSessionNotification(w));
    HWND w2 = CreateWindowExW(0, L"STATIC", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL);
    CALL("another window: unregister", WTSUnRegisterSessionNotification(w2));
    CALL("another window: register", WTSRegisterSessionNotification(w2, 0));
    CALL("another window: unregister then", WTSUnRegisterSessionNotification(w2));
    CALL("another window: unregister again", WTSUnRegisterSessionNotification(w2));
    CALL("register NULL", WTSRegisterSessionNotification(NULL, 0));
    CALL("unregister NULL", WTSUnRegisterSessionNotification(NULL));
    CALL("register NULL, flags 2", WTSRegisterSessionNotification(NULL, 2));
    CALL("register the desktop's window", WTSRegisterSessionNotification(GetDesktopWindow(), 0));
    CALL("unregister it", WTSUnRegisterSessionNotification(GetDesktopWindow()));
    WTSRegisterSessionNotification(w, 0);
    DestroyWindow(w);
    CALL("register a destroyed window", WTSRegisterSessionNotification(w, 0));
    CALL("unregister a destroyed window", WTSUnRegisterSessionNotification(w));
}

// ---------------------------------------------------------------- mpr and sensapi

static void mpr(void) {
    dll = "mpr";
    static const WCHAR *const names[] = {L"C:", L"c:", L"Q:", L"C", L"C:\\", L"C:x", L"CC:", L"1:", L"LPT1", L"LPT1:", L"lpt9",
                                         L"COM1", L"NUL", L"PRN", L"", L":", L"x", L"\\\\server\\share",
                                         L"LPT0", L"LPT10", L"LPT1x", L"LPT1:x", L"LPT", L"COM9:", L"COM10", L"LPTx", L"LPT:", L"COMx", L"COM0"};
    for (int i = 0; i < 29; i++) {
        WCHAR remote[64] = {7};
        DWORD n = 64;
        DWORD r = WNetGetConnectionW(names[i], remote, &n);
        printf("observe mpr connection of \"%ls\": %lu, length kept %d, buffer untouched %d\n", names[i], r, n == 64,
               remote[0] == 7);
    }
    WCHAR remote[64];
    DWORD n = 64;
    CALL("connection of NULL", WNetGetConnectionW(NULL, remote, &n));
    CALL("connection, no length", WNetGetConnectionW(L"C:", remote, NULL));
    CALL("connection, no buffer", WNetGetConnectionW(L"C:", NULL, &n));
    n = 0;
    CALL("connection, no room", WNetGetConnectionW(L"C:", remote, &n));
    CALL("connection of what cannot be read", WNetGetConnectionW(nowhere, remote, &n));
    CALL("connection, a length that cannot be read", WNetGetConnectionW(L"C:", remote, nowhere));

    static const WCHAR *const paths[] = {L"C:\\x", L"c:/x", L"C:x", L"C:", L"Q:\\x", L"x", L"\\x", L"", L"\\\\server\\share\\x", L"1:\\x", L"LPT1", L"C:\\x\\*"};
    static BYTE b[256];
    for (int i = 0; i < 12; i++) {
        n = sizeof b;
        DWORD one = WNetGetUniversalNameW(paths[i], 1, b, &n), two;
        n = sizeof b;
        two = WNetGetUniversalNameW(paths[i], 2, b, &n);
        printf("observe mpr universal name of \"%ls\": %lu, level 2 %lu\n", paths[i], one, two);
    }
    n = sizeof b;
    CALL("universal name, level 0", WNetGetUniversalNameW(L"C:\\x", 0, b, &n));
    CALL("universal name, level 3", WNetGetUniversalNameW(L"C:\\x", 3, b, &n));
    CALL("universal name, level 3 of no path", WNetGetUniversalNameW(L"x", 3, b, &n));
    CALL("universal name of NULL", WNetGetUniversalNameW(NULL, 1, b, &n));
    CALL("universal name of NULL, level 3", WNetGetUniversalNameW(NULL, 3, b, &n));
    CALL("universal name, no size", WNetGetUniversalNameW(L"C:\\x", 1, b, NULL));
    CALL("universal name, no buffer", WNetGetUniversalNameW(L"C:\\x", 1, NULL, &n));

    static const DWORD scopes[] = {RESOURCE_CONNECTED, RESOURCE_REMEMBERED, 77, 0, RESOURCE_RECENT, 6, 7};
    for (int i = 0; i < 7; i++) {
        HANDLE h = nowhere;
        char what[64];
        sprintf(what, "enumeration of scope %lu", scopes[i]);
        CALL(what, WNetOpenEnumW(scopes[i], RESOURCETYPE_ANY, 0, NULL, &h));
        SAY("its handle", "kept %d NULL %d", h == nowhere, h == NULL);
        if (h && h != nowhere) {
            DWORD count = 0xffffffff, size = sizeof b;
            CALL("its next entries", WNetEnumResourceW(h, &count, b, &size));
            CALL("its end", WNetCloseEnum(h));
        }
    }
    CALL("enumeration without an output", WNetOpenEnumW(RESOURCE_CONNECTED, RESOURCETYPE_ANY, 0, NULL, NULL));
    DWORD count = 1, size = sizeof b;
    CALL("entries of NULL", WNetEnumResourceW(NULL, &count, b, &size));
    CALL("entries of NULL, no count", WNetEnumResourceW(NULL, NULL, b, &size));
    CALL("end of NULL", WNetCloseEnum(NULL));

    dll = "sensapi";
    CALL("IsNetworkAlive NULL", IsNetworkAlive(NULL));
    CALL("IsNetworkAlive that cannot be written", IsNetworkAlive(nowhere));
    CALL("IsDestinationReachableW", IsDestinationReachableW(L"127.0.0.1", NULL));
    CALL("IsDestinationReachableA NULL", IsDestinationReachableA(NULL, NULL));
}

// ---------------------------------------------------------------- wsock32

static void wsock32(void) {
    dll = "wsock32";
    HMODULE ws2 = LoadLibraryW(L"ws2_32.dll");
    int(WINAPI * get2)(SOCKET, int, int, char *, int *) = (void *)GetProcAddress(ws2, "getsockopt");
    int(WINAPI * set2)(SOCKET, int, int, const char *, int) = (void *)GetProcAddress(ws2, "setsockopt");
    WSADATA d;
    WSAStartup(0x0101, &d);
    SOCKET s = socket(AF_INET, SOCK_DGRAM, 0);
    for (int name = 0; name <= 15; name++) {
        int here = -1, there = -1, len = 4;
        SetLastError(0);
        int r = getsockopt(s, IPPROTO_IP, name, (char *)&here, &len);
        int e = WSAGetLastError();
        int l1 = len;
        len = 4;
        SetLastError(0);
        int r2 = get2(s, IPPROTO_IP, name, (char *)&there, &len);
        printf("observe wsock32 option %d: %d error %d value %d length %d; ws2_32's %d error %d value %d length %d\n", name, r, e,
               here, l1, r2, WSAGetLastError(), there, len);
    }
    // ws2_32: IP_TTL 4, IP_MULTICAST_TTL 10, IP_TOS 3; winsock.h: 7, 3, 8.
    int v = 9, got = -1, len = 4;
    CALL("set 7 to 9", setsockopt(s, IPPROTO_IP, 7, (char *)&v, 4));
    get2(s, IPPROTO_IP, 4, (char *)&got, &len);
    SAY("ws2_32's 4 then", "%d", got);
    v = 11, len = 4;
    CALL("set 3 to 11", setsockopt(s, IPPROTO_IP, 3, (char *)&v, 4));
    get2(s, IPPROTO_IP, 10, (char *)&got, &len);
    SAY("ws2_32's 10 then", "%d", got);
    v = 13, len = 4;
    CALL("ws2_32 sets 4 to 13", set2(s, IPPROTO_IP, 4, (char *)&v, 4));
    getsockopt(s, IPPROTO_IP, 7, (char *)&got, &len);
    SAY("wsock32's 7 then", "%d", got);
    struct sockaddr_in a = {.sin_family = AF_INET, .sin_addr.s_addr = 0x0100007F};
    int al = sizeof a;
    bind(s, (void *)&a, sizeof a);
    getsockname(s, (void *)&a, &al);
    char b[8] = {0};
    for (int i = 0; i < 4; i++)
        sendto(s, "abcdefgh", 8, 0, (void *)&a, sizeof a);
    CALL("recv of too long a datagram", recv(s, b, 4, 0));
    CALL("recv with MSG_PARTIAL", recv(s, b, 4, 0x8000));
    CALL("recvfrom of too long a datagram", recvfrom(s, b, 4, 0, NULL, NULL));
    CALL("recvfrom with MSG_PARTIAL", recvfrom(s, b, 8, 0x8000, NULL, NULL));
    CALL("recv on no socket", recv(0, b, 4, 0));
    int(WINAPI * recv2)(SOCKET, char *, int, int) = (void *)GetProcAddress(ws2, "recv");
    int(WINAPI * recvfrom2)(SOCKET, char *, int, int, void *, int *) = (void *)GetProcAddress(ws2, "recvfrom");
    for (int i = 0; i < 8; i++)
        sendto(s, "abcdefgh", 8, 0, (void *)&a, sizeof a);
    CALL("recvfrom with MSG_PARTIAL of too long a datagram", recvfrom(s, b, 4, 0x8000, NULL, NULL));
    CALL("recv with MSG_PARTIAL of a whole datagram", recv(s, b, 8, 0x8000));
    CALL("ws2_32's recv with MSG_PARTIAL", recv2(s, b, 8, 0x8000));
    CALL("ws2_32's recv with MSG_PARTIAL of too long a datagram", recv2(s, b, 4, 0x8000));
    CALL("ws2_32's recvfrom with MSG_PARTIAL", recvfrom2(s, b, 8, 0x8000, NULL, NULL));
    CALL("ws2_32's recvfrom with MSG_PARTIAL of too long a datagram", recvfrom2(s, b, 4, 0x8000, NULL, NULL));
    CALL("ws2_32's recv with a flag that is none", recv2(s, b, 8, 0x10000));
    closesocket(s);
    WSACleanup();
}

int main(int argc, char **argv) {
    static const struct {
        const char *name;
        void (*run)(void);
    } parts[] = {{"cfgmgr32", cfgmgr32}, {"imagehlp", imagehlp}, {"iphlpapi", iphlpapi}, {"mpr", mpr},
                 {"powrprof", powrprof}, {"userenv", userenv},   {"wsock32", wsock32},   {"wtsapi32", wtsapi32},
                 {"avrt", avrt}};
    nowhere = VirtualAlloc(NULL, 4096, MEM_RESERVE, PAGE_NOACCESS);
    // Without an argument each part runs in a process of its own, so that one
    // that ends or hangs leaves the others.
    for (int i = 0; i < 9; i++) {
        if (argc > 1) {
            if (!strcmp(argv[1], parts[i].name))
                parts[i].run();
            continue;
        }
        char self[MAX_PATH], line[MAX_PATH + 32];
        GetModuleFileNameA(NULL, self, MAX_PATH);
        sprintf(line, "\"%s\" %s", self, parts[i].name);
        STARTUPINFOA si = {.cb = sizeof si};
        PROCESS_INFORMATION pi;
        DWORD code = 0;
        if (!CreateProcessA(self, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi))
            continue;
        if (WaitForSingleObject(pi.hProcess, 120000) != WAIT_OBJECT_0) {
            TerminateProcess(pi.hProcess, 0xDEAD);
            WaitForSingleObject(pi.hProcess, 10000);
        }
        GetExitCodeProcess(pi.hProcess, &code);
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
        printf("part %s: exit code %#lx\n", parts[i].name, code);
        fflush(stdout);
    }
    return 0;
}
