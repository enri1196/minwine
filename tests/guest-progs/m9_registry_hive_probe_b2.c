// level: kernel32-only
// link: advapi32 ntdll
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00 -DPART_B=2
//
// M9 Task 19: part B2 of the registry hive probe (m9_registry_hive_probe.c):
// RegSaveKey for its own files, then the "compact" step alone. Run on its own:
// run 43706554804, with part B's four steps in one program, wedged its
// machine; each step now runs in a program and a run of its own.

#include "m9_registry_hive_probe.c"
