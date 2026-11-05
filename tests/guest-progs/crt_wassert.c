// level: crt
//
// M8b Task 21 phase 3 (D182): _wassert writes "Assertion failed: <message>,
// file <file>, line <n>" on stderr and calls abort, which ends the process
// with exit code 3 ("assert Macro, _assert, _wassert", "abort", Learn).
// The report-fault bit is cleared first: with it, UCRT's abort fast-fails
// instead (minwine does; the oracle Wine does not).
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>

int main(void) {
    _set_abort_behavior(0, _CALL_REPORTFAULT);
    printf("before\n");
    fflush(stdout);
    _wassert(L"x > 1", L"crt_wassert.c", 42);
    printf("after\n");
    return 0;
}
