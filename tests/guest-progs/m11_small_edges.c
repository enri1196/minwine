// level: crt
// cflags: -fms-extensions
// link: avrt imagehlp iphlpapi powrprof
//
// M11, D1440: the small system DLLs at their edges, in both widths (the 32-bit
// program, m11_wow64_small_edges.c, includes this file).
//
//   check S-fault     AvSetMmThreadCharacteristics with a TaskIndex that cannot
//                     be written faults, and the calls after it still answer
//   check S-revert    of two threads that end one association at once, one does
//   check S-owner     only the thread that made an association ends it (Learn)
//   check S-ended     300 threads end without ending theirs: there is room still
//   check S-index     a TaskIndex that no call gave is ERROR_INVALID_TASK_INDEX,
//                     one that a call gave is taken (Learn)
//   check S-shared    four threads read a file's certificates through one handle
//                     while the program reads the file through it
//   check S-pointer   the handle's file pointer stays where it was, also when an
//                     Indices that cannot be written faults (inferred), and
//                     faults leave no handle open
//   check S-handle    what imagehlp cannot read is refused
//   check S-icmp      IcmpSendEcho with a handle that is none is refused (Learn)
//   check S-table     GetIfTable2 with a Table that cannot be written faults and
//                     leaves no block behind
//   check S-power     CallNtPowerInformation(ProcessorInformation) with an
//                     InputBuffer is refused (Learn; the status is inferred)
//
// Self-checking (D49). What could hang runs in a thread that is waited for.
#define _WIN32_WINNT 0x0A00
#include <winsock2.h>
#include <windows.h>
#include <avrt.h>
#include <imagehlp.h>
#include <ws2ipdef.h>
#include <iphlpapi.h>
#include <netioapi.h>
#include <icmpapi.h>
#include <powrprof.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

#include "fault_code.h"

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

static DWORD WINAPI leaves_it(void *p) {
    (void)p;
    DWORD index = 0;
    return AvSetMmThreadCharacteristicsW(L"Audio", &index) ? 1 : 2;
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
    check(in_thread(ends_it, h) == 2, "S-owner not another thread");
    check(AvRevertMmThreadCharacteristics(h), "S-owner the thread itself");
    check(!AvRevertMmThreadCharacteristics(h) && GetLastError() == ERROR_INVALID_HANDLE, "S-owner once");

    DWORD again = index;
    h = AvSetMmThreadCharacteristicsA("games", &again);
    check(h != NULL && again == index, "S-index one that was given");
    AvRevertMmThreadCharacteristics(h);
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

static void bad_index_alone(void) {
    WCHAR self[MAX_PATH], line[MAX_PATH + 16];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    swprintf(line, MAX_PATH + 16, L"\"%ls\" bad-index", self);
    STARTUPINFOW si = {.cb = sizeof si};
    PROCESS_INFORMATION pi = {0};
    DWORD code = HUNG;
    if (CreateProcessW(self, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
        WaitForSingleObject(pi.hProcess, INFINITE);
        GetExitCodeProcess(pi.hProcess, &code);
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
    }
    check(code != 1 && code != HUNG, "S-fault it faults");
    check(code == 0, "S-fault the next call answers");
}

// ---------------------------------------------------------------- imagehlp

#define CERT_A 40
#define CERT_B 4096
#define FILE_SIZE (0x400 + CERT_A + CERT_B)
static BYTE image[FILE_SIZE];

// Headers with a certificate table of two entries after them.
static void make_image(void) {
    IMAGE_DOS_HEADER *dos = (void *)image;
    dos->e_magic = IMAGE_DOS_SIGNATURE;
    dos->e_lfanew = 0x80;
    IMAGE_NT_HEADERS64 *nt = (void *)(image + 0x80);
    nt->Signature = IMAGE_NT_SIGNATURE;
    nt->FileHeader.Machine = IMAGE_FILE_MACHINE_AMD64;
    nt->FileHeader.SizeOfOptionalHeader = sizeof nt->OptionalHeader;
    nt->OptionalHeader.Magic = IMAGE_NT_OPTIONAL_HDR64_MAGIC;
    nt->OptionalHeader.NumberOfRvaAndSizes = 16;
    nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_SECURITY].VirtualAddress = 0x400;
    nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_SECURITY].Size = CERT_A + CERT_B;
    for (int i = 0x400; i < FILE_SIZE; i++)
        image[i] = (BYTE)(i * 7 + i / 256);
    WIN_CERTIFICATE *a = (void *)(image + 0x400), *b = (void *)(image + 0x400 + CERT_A);
    a->dwLength = CERT_A, b->dwLength = CERT_B;
    a->wRevision = b->wRevision = WIN_CERT_REVISION_2_0;
    a->wCertificateType = b->wCertificateType = WIN_CERT_TYPE_PKCS_SIGNED_DATA;
}

static HANDLE file;
static volatile LONG wrong_certificates, lost_place, stop;

static DWORD WINAPI certificates(void *p) {
    DWORD which = (DWORD)(ULONG_PTR)p, len = which ? CERT_B : CERT_A;
    const BYTE *want = image + 0x400 + (which ? CERT_A : 0);
    static __thread BYTE got[CERT_B];
    for (int i = 0; i < 2000; i++) {
        DWORD n = sizeof got, count = 0, index[2] = {9, 9};
        memset(got, 0, sizeof got);
        if (!ImageGetCertificateData(file, which, (WIN_CERTIFICATE *)got, &n) || n != len || memcmp(got, want, len) ||
            !ImageEnumerateCertificates(file, CERT_SECTION_TYPE_ANY, &count, index, 2) || count != 2 || index[1] != 1)
            InterlockedIncrement(&wrong_certificates);
    }
    return 0;
}

// The program's own thread, which reads the file from start to end.
static DWORD WINAPI reads_on(void *p) {
    (void)p;
    BYTE part[64];
    while (!stop) {
        DWORD n = 0, at = 0;
        SetFilePointer(file, 0, NULL, FILE_BEGIN);
        while (ReadFile(file, part, sizeof part, &n, NULL) && n) {
            if (at + n > FILE_SIZE || memcmp(part, image + at, n)) {
                InterlockedIncrement(&lost_place);
                break;
            }
            at += n;
        }
        if (at != FILE_SIZE)
            InterlockedIncrement(&lost_place);
    }
    return 0;
}

static LONGLONG place(HANDLE h) {
    LARGE_INTEGER zero = {.QuadPart = 0}, now = {.QuadPart = -1};
    SetFilePointerEx(h, zero, &now, FILE_CURRENT);
    return now.QuadPart;
}

static void certificate_files(void) {
    static const WCHAR name[] = L"m11_small_edges.bin";
    make_image();
    DWORD n = 0;
    file = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    WriteFile(file, image, FILE_SIZE, &n, NULL);
    check(n == FILE_SIZE, "S-shared the file");

    SetFilePointer(file, 77, NULL, FILE_BEGIN);
    DWORD count = 0, index[2] = {9, 9}, code = 0;
    check(ImageEnumerateCertificates(file, CERT_SECTION_TYPE_ANY, &count, index, 2) && count == 2 && index[0] == 0 &&
              index[1] == 1 && place(file) == 77,
          "S-pointer after a call");
    FAULT_CODE(code, ImageEnumerateCertificates(file, CERT_SECTION_TYPE_ANY, &count, nowhere, 2));
    check(code == EXCEPTION_ACCESS_VIOLATION && place(file) == 77, "S-pointer after a fault");
    DWORD before = 0, after = 0, faults = 0;
    GetProcessHandleCount(GetCurrentProcess(), &before);
    for (int i = 0; i < 100; i++) {
        FAULT_CODE(code, ImageEnumerateCertificates(file, CERT_SECTION_TYPE_ANY, &count, nowhere, 2));
        faults += code == EXCEPTION_ACCESS_VIOLATION;
        FAULT_CODE(code, ImageGetCertificateHeader(file, 0, nowhere));
        faults += code == EXCEPTION_ACCESS_VIOLATION;
    }
    GetProcessHandleCount(GetCurrentProcess(), &after);
    check(faults == 200 && after == before, "S-pointer 200 faults leave no handle open");

    HANDLE t[5];
    for (int i = 0; i < 4; i++)
        t[i] = CreateThread(NULL, 0, certificates, (void *)(ULONG_PTR)(i & 1), 0, NULL);
    WaitForMultipleObjects(4, t, TRUE, INFINITE);
    if (wrong_certificates)
        printf("  %ld of 8000 reads are wrong\n", wrong_certificates);
    check(!wrong_certificates, "S-shared four threads");
    t[4] = CreateThread(NULL, 0, reads_on, NULL, 0, NULL);
    HANDLE one = CreateThread(NULL, 0, certificates, NULL, 0, NULL);
    WaitForSingleObject(one, INFINITE);
    stop = 1;
    WaitForSingleObject(t[4], INFINITE);
    if (lost_place)
        printf("  the program lost its place %ld times\n", lost_place);
    check(!lost_place, "S-shared the program reads too");
    for (int i = 0; i < 5; i++)
        CloseHandle(t[i]);
    CloseHandle(one);
    CloseHandle(file);

    file = CreateFileW(name, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    WriteFile(file, image, FILE_SIZE, &n, NULL);
    count = 5;
    SetLastError(0);
    check(!ImageEnumerateCertificates(file, CERT_SECTION_TYPE_ANY, &count, NULL, 0) &&
              GetLastError() == ERROR_INVALID_PARAMETER && count == 5,
          "S-handle no read access");
    CloseHandle(file);
    file = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    SetLastError(0);
    check(!ImageEnumerateCertificates(file, CERT_SECTION_TYPE_ANY, &count, NULL, 0) &&
              GetLastError() == ERROR_BAD_EXE_FORMAT,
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
    check(IcmpCloseHandle(h) && echo(h) == ERROR_INVALID_PARAMETER, "S-icmp a closed handle");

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

static void power(void) {
    static BYTE out[24 * 512];
    ULONG zero = 0;
    check(CallNtPowerInformation(ProcessorInformation, NULL, 0, out, sizeof out) == 0, "S-power without a buffer");
    check(CallNtPowerInformation(ProcessorInformation, &zero, sizeof zero, out, sizeof out) == (LONG)0xC000000D,
          "S-power with one");
}

int main(int argc, char **argv) {
    (void)argv;
    nowhere = VirtualAlloc(NULL, 4096, MEM_RESERVE, PAGE_NOACCESS);
    if (argc > 1)
        TerminateProcess(GetCurrentProcess(), bad_index());
    bad_index_alone();
    tasks();
    certificate_files();
    network();
    power();
    printf("small DLLs: %d ok, %d failed\n", ok, failures);
    return failures != 0;
}
