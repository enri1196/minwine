// level: crt
//
// M11, D1441: ws2_32 is loaded and unloaded by hand, in both widths (the 32-bit
// program, m11_wow64_socket_unload.c, includes this file). Loopback only.
//
//   check U-slot      1300 loads and unloads: each gives back what it took (a
//                     process has 1088 thread-local slots)
//   check U-thread    of threads too that used it and are there still
//   check U-pending   FreeLibrary with a receive pending: the receive ends when
//                     its socket is closed, and nothing runs in freed memory
//
// Self-checking (D49). With an argument, only that check. It must not import
// ws2_32.
#define _WIN32_WINNT 0x0A00
#define _WINSOCK_DEPRECATED_NO_WARNINGS
#include <winsock2.h>
#include <windows.h>
#include <stdio.h>
#include <string.h>

static int failures, checks;

static void check(int cond, const char *what) {
    checks++;
    if (!cond) {
        failures++;
        printf("FAIL %s (error %lu)\n", what, GetLastError());
    }
    fflush(stdout);
}

#define FN(name) __typeof__(&name) p_##name = (__typeof__(&name))(void *)GetProcAddress(dll, #name)

static int used(HMODULE dll) {
    FN(WSAStartup);
    FN(WSACleanup);
    FN(inet_ntoa);
    WSADATA d;
    struct in_addr a;
    a.s_addr = 0x0100007F;
    if (p_WSAStartup(MAKEWORD(2, 2), &d))
        return 0;
    const char *text = p_inet_ntoa(a);
    int ok = text && !strcmp(text, "127.0.0.1");
    p_WSACleanup();
    return ok;
}

static void slots(void) {
    int i = 0, stays = 0;
    for (; i < 1300; i++) {
        HMODULE dll = LoadLibraryW(L"ws2_32.dll");
        if (!dll || !used(dll))
            break;
        FreeLibrary(dll);
        stays += GetModuleHandleW(L"ws2_32.dll") != NULL;
    }
    if (i != 1300)
        printf("  load %d failed\n", i + 1);
    check(i == 1300, "U-slot");
    check(!stays, "U-slot it is unloaded");
}

static HANDLE turn, back;
static HMODULE now;
static volatile int stop, works = 1;

static DWORD WINAPI uses(void *p) {
    (void)p;
    for (;;) {
        WaitForSingleObject(turn, INFINITE);
        if (stop)
            return 0;
        works &= used(now);
        SetEvent(back);
    }
}

static SIZE_T heap_blocks(void) {
    PROCESS_HEAP_ENTRY e = {0};
    SIZE_T n = 0;
    while (HeapWalk(GetProcessHeap(), &e))
        n += (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) != 0;
    return n;
}

static void of_threads(void) {
    turn = CreateEventW(NULL, FALSE, FALSE, NULL);
    back = CreateEventW(NULL, FALSE, FALSE, NULL);
    HANDLE t = CreateThread(NULL, 0, uses, NULL, 0, NULL);
    SIZE_T before = 0;
    for (int i = 0; i < 220; i++) {
        if (i == 20)
            before = heap_blocks();
        now = LoadLibraryW(L"ws2_32.dll");
        SetEvent(turn);
        WaitForSingleObject(back, INFINITE);
        FreeLibrary(now);
    }
    SIZE_T after = heap_blocks();
    stop = 1;
    SetEvent(turn);
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    check(works, "U-thread works");
    if (after > before + 20)
        printf("  %u blocks are left by 200 unloads\n", (unsigned)(after - before));
    check(after <= before + 20, "U-thread");
}

static void pending(void) {
    HMODULE dll = LoadLibraryW(L"ws2_32.dll");
    FN(WSAStartup);
    FN(socket);
    FN(bind);
    FN(WSARecv);
    FN(WSAGetLastError);
    FN(htonl);
    WSADATA d;
    p_WSAStartup(MAKEWORD(2, 2), &d);
    SOCKET s = p_socket(AF_INET, SOCK_DGRAM, 0);
    struct sockaddr_in a = {0};
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = p_htonl(INADDR_LOOPBACK);
    p_bind(s, (struct sockaddr *)&a, sizeof a);
    static char buf[8];
    static WSAOVERLAPPED ov;
    ov.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    WSABUF b = {sizeof buf, buf};
    DWORD n, flags = 0;
    int r = p_WSARecv(s, &b, 1, &n, &flags, &ov, NULL);
    check(r == SOCKET_ERROR && p_WSAGetLastError() == WSA_IO_PENDING, "U-pending pending");
    Sleep(50);
    FreeLibrary(dll);
    Sleep(50);
    CloseHandle((HANDLE)s);
    check(WaitForSingleObject(ov.hEvent, 2000) == WAIT_OBJECT_0, "U-pending the receive ends");
}

int main(int argc, char **argv) {
    const char *only = argc > 1 ? argv[1] : "";
    check(GetModuleHandleW(L"ws2_32.dll") == NULL, "not loaded yet");
    if (!*only || !strcmp(only, "U-slot"))
        slots();
    if (!*only || !strcmp(only, "U-thread"))
        of_threads();
    if (!*only || !strcmp(only, "U-pending"))
        pending();
    printf("m11_socket_unload %s, %d checks\n", failures ? "failed" : "ok", checks);
    fflush(stdout);
    ExitProcess(failures);
}
