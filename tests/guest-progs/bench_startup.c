// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `startup-entry` (D99): host-timed. The entry point
// writes one marker line and exits, so the runner measures launch to
// entry (first output byte) and launch to exit. This is the CRT-less entry
// point, not a CRT `main`.

#include "k32.h"

void entry(void) {
    out("MWBENCH 1 startup-entry entry\n");
    ExitProcess(0);
}
