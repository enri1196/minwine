// arch: x86
// level: crt
// link: winhttp
// cflags: -Wl,--large-address-aware
//
// D1351, self-checking: WinHTTP handles above 2 GB, in a 32-bit program that is
// linked /LARGEADDRESSAWARE. The program reserves the address space below
// 2 GB, so its heap, which winhttp.dll's objects are on, goes above it. Every
// function that takes an HINTERNET knows such a handle. No request leaves the
// program.
//
// Each check prints "check <id> pass|fail"; the program exits 1 if any failed.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <winhttp.h>
#include <stdio.h>

static int failures;

static void check(int ok, const char *id) {
    printf("check %s %s\n", id, ok ? "pass" : "fail");
    if (!ok) failures++;
}

static int high(const void *p) {
    return (SIZE_T)p >= 0x80000000u;
}

/// Reserve what is free below 2 GB, then use up the heap's own room there.
static void fill_low_memory(void) {
    MEMORY_BASIC_INFORMATION mi;
    for (SIZE_T at = 0x10000; at < 0x80000000u && VirtualQuery((void *)at, &mi, sizeof mi);) {
        SIZE_T end = (SIZE_T)mi.BaseAddress + mi.RegionSize;
        if (mi.State == MEM_FREE) {
            for (SIZE_T p = (at + 0xFFFF) & ~(SIZE_T)0xFFFF; p + 0x10000 <= end && p < 0x80000000u; p += 0x10000)
                VirtualAlloc((void *)p, 0x10000, MEM_RESERVE, PAGE_NOACCESS);
        }
        at = end;
    }
    // The blocks of a handle's size and near it.
    for (SIZE_T size = 16; size <= 1024; size += 16)
        for (int n = 0, i = 0; n < 200 && i < 1000000; i++) {
            void *p = HeapAlloc(GetProcessHeap(), 0, size);
            if (!p) break;
            n += high(p);
        }
}

int main(void) {
    DWORD ms = 1000;
    fill_low_memory();
    HINTERNET s = WinHttpOpen(L"m11-winhttp-high/1", WINHTTP_ACCESS_TYPE_NO_PROXY, NULL, NULL, 0);
    HINTERNET c = WinHttpConnect(s, L"127.0.0.1", 80, 0);
    HINTERNET r = WinHttpOpenRequest(c, NULL, L"/", NULL, NULL, NULL, 0);
    printf("observe above-2-GB session %d connect %d request %d\n", high(s), high(c), high(r));
    check(r != NULL, "high.open");
    check(WinHttpSetTimeouts(r, 1000, 1000, 1000, 1000), "high.set-timeouts");
    check(WinHttpSetOption(r, WINHTTP_OPTION_RECEIVE_TIMEOUT, &ms, sizeof ms), "high.set-option");
    check(WinHttpAddRequestHeaders(r, L"A: b", (DWORD)-1, WINHTTP_ADDREQ_FLAG_ADD), "high.add-headers");
    check(WinHttpSetStatusCallback(r, NULL, 0, 0) == NULL, "high.set-callback");
    SetLastError(0);
    check(!WinHttpReceiveResponse(r, NULL) && GetLastError() == ERROR_WINHTTP_INCORRECT_HANDLE_STATE, "high.receive");
    check(WinHttpCloseHandle(r), "high.close-request");
    check(WinHttpCloseHandle(c), "high.close-connect");
    check(WinHttpCloseHandle(s), "high.close-session");
    printf("failures %d\n", failures);
    return failures != 0;
}
