// level: kernel32-only
// link: advapi32 ntdll
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00 -DPART_B
//
// M9 Task 19: part B of the registry hive probe (m9_registry_hive_probe.c):
// RegSaveKey again for its own files, then RegLoadKey/RegUnLoadKey,
// NtCompressKey, NtCompactKeys, RegReplaceKey and a loaded hive's busy root,
// each step bounded. Run on its own: these are the calls most likely to have
// wedged the machine in runs 43700954994 and 43703196297.

#include "m9_registry_hive_probe.c"
