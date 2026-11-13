// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `pipe-ping-pong` (M9 Task 15 fix, D285): two threads
// hand a 64-byte message back and forth through one message-type named pipe
// with synchronous ends and 4,096-byte quotas. One operation is one round
// trip: the main thread writes a message to the server end, the worker
// reads it from the client end and writes it back. Every message fits in
// the free quota, so this times the write path that completes at once.

#include "bench.h"

#define OPERATIONS 20000
#define SIZE 64

static HANDLE server_end, client_end;
static volatile long long answered;

static DWORD WINAPI responder(LPVOID arg) {
    (void)arg;
    unsigned char m[SIZE];
    for (int i = 0; i < OPERATIONS; i++) {
        DWORD n = 0;
        if (!ReadFile(client_end, m, SIZE, &n, 0) || n != SIZE)
            bench_fail("worker read");
        if (!WriteFile(client_end, m, SIZE, &n, 0) || n != SIZE)
            bench_fail("worker write");
        answered++;
    }
    return 0;
}

void entry(void) {
    static const WCHAR name[] = L"\\\\.\\pipe\\minwine-bench-pipe-ping-pong";
    server_end = CreateNamedPipeW(name, PIPE_ACCESS_DUPLEX, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT, 1,
                                  4096, 4096, 0, 0);
    if (server_end == INVALID_HANDLE_VALUE)
        bench_fail("CreateNamedPipeW");
    client_end = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, 0, OPEN_EXISTING, 0, 0);
    if (client_end == INVALID_HANDLE_VALUE)
        bench_fail("CreateFileW");
    DWORD mode = PIPE_READMODE_MESSAGE;
    if (!SetNamedPipeHandleState(client_end, &mode, 0, 0))
        bench_fail("SetNamedPipeHandleState");
    HANDLE t = CreateThread(0, 0, responder, 0, 0, 0);
    if (!t)
        bench_fail("CreateThread");
    unsigned char m[SIZE], back[SIZE];
    for (int i = 0; i < SIZE; i++)
        m[i] = (unsigned char)i;
    LONGLONG frequency = bench_frequency();
    long long trips = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        DWORD n = 0;
        m[0] = (unsigned char)i;
        if (!WriteFile(server_end, m, SIZE, &n, 0) || n != SIZE)
            bench_fail("main write");
        if (!ReadFile(server_end, back, SIZE, &n, 0) || n != SIZE || back[0] != m[0] || back[SIZE - 1] != SIZE - 1)
            bench_fail("main read");
        trips++;
    }
    LONGLONG end = bench_now();
    if (WaitForSingleObject(t, INFINITE) != WAIT_OBJECT_0 || answered != trips)
        bench_fail("worker count");
    bench_report("pipe-ping-pong", OPERATIONS, frequency, start, end, trips);
}
