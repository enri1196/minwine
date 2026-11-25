// level: crt
//
// M9 Task 46 (D435): _assert, the narrow form chocolate-doom.exe imports,
// writes "Assertion failed: <message>, file <file>, line <n>" on stderr
// and calls abort, which ends the process with exit code 3 ("assert
// Macro, _assert, _wassert", Learn). As crt_wassert, the report-fault bit
// is cleared first.
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>

int main(void) {
    _set_abort_behavior(0, _CALL_REPORTFAULT);
    printf("before\n");
    fflush(stdout);
    _assert("x > 1", "crt_assert.c", 42);
    printf("after\n");
    return 0;
}
