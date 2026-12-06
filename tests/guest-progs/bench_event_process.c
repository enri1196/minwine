// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `event-ping-pong-process`: `event-ping-pong` between two
// processes. The program makes two unnamed auto-reset events with
// inheritable handles and starts its own exe as the responder ("answer
// <ping> <pong>", the handle values in hex), which inherits them. The
// responder signals `pong` once when it is ready; the timed batch starts
// after that, so process start is outside the timing. One operation is one
// round trip; the responder exits with the number it answered, which must
// equal the batch.

#include "bench_child.h"

#define OPERATIONS 20000

static HANDLE ping, pong;

static HANDLE handle_operand(const WCHAR *s) {
    return (HANDLE)(ULONG_PTR)bench_parse_hex(s);
}

__attribute__((noreturn)) static void answer(const WCHAR *operands) {
    ping = handle_operand(operands);
    if (operands[8] != L' ')
        bench_fail("child operands");
    pong = handle_operand(operands + 9);
    if (!SetEvent(pong))
        bench_fail("child ready");
    long long answered = 0;
    for (int i = 0; i < OPERATIONS; i++) {
        if (WaitForSingleObject(ping, INFINITE) != WAIT_OBJECT_0)
            bench_fail("child wait");
        answered++;
        SetEvent(pong);
    }
    if (!CloseHandle(ping) || !CloseHandle(pong))
        bench_fail("child CloseHandle");
    ExitProcess((UINT)answered);
}

/// Start the responder with handle inheritance.
static void spawn_inheriting(PROCESS_INFORMATION *pi) {
    static STARTUPINFOW si;
    si.cb = sizeof si;
    if (!CreateProcessW(0, bench_cmd, 0, 0, TRUE, 0, 0, 0, &si, pi))
        bench_fail("CreateProcessW");
}

void entry(void) {
    const WCHAR *rest;
    if (bench_word(bench_args(), L"answer", &rest))
        answer(rest);
    SECURITY_ATTRIBUTES inherit = {sizeof inherit, 0, TRUE};
    ping = CreateEventA(&inherit, FALSE, FALSE, 0);
    pong = CreateEventA(&inherit, FALSE, FALSE, 0);
    if (!ping || !pong || (ULONG_PTR)ping > 0xFFFFFFFF || (ULONG_PTR)pong > 0xFFFFFFFF)
        bench_fail("setup");
    static WCHAR role[40];
    WCHAR *d = bench_hex_name(role, L"answer ", (DWORD)(ULONG_PTR)ping);
    bench_hex_name(d, L" ", (DWORD)(ULONG_PTR)pong);
    bench_child_command(role, 0);
    PROCESS_INFORMATION pi;
    spawn_inheriting(&pi);
    HANDLE ready[2] = {pong, pi.hProcess};
    if (WaitForMultipleObjects(2, ready, FALSE, 30000) != WAIT_OBJECT_0)
        bench_fail("child ready");
    LONGLONG frequency = bench_frequency();
    long long trips = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        SetEvent(ping);
        if (WaitForSingleObject(pong, INFINITE) != WAIT_OBJECT_0)
            bench_fail("main wait");
        trips++;
    }
    LONGLONG end = bench_now();
    bench_reap(&pi, (DWORD)trips);
    if (!CloseHandle(ping) || !CloseHandle(pong))
        bench_fail("CloseHandle");
    bench_report("event-ping-pong-process", OPERATIONS, frequency, start, end, trips);
}
