// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `named-object-open-local`: `named-object-open`'s batch
// on an event and a mutex the program created itself, so no other process
// is involved. After both are closed the names must no longer open.

#include "bench_named.h"

void entry(void) {
    named_names(GetCurrentProcessId());
    HANDLE event, mutex;
    named_create(&event, &mutex);
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG ticks = named_batch(&checked);
    if (!CloseHandle(event) || !CloseHandle(mutex))
        bench_fail("CloseHandle");
    if (named_exist())
        bench_fail("names outlive their handles");
    bench_report("named-object-open-local", OPERATIONS, frequency, 0, ticks, checked);
}
