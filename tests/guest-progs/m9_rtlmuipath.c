// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 41 (D671): ntdll's RtlGetFileMUIPath beside GetFileMUIPath,
// checked by the program itself against Windows' answers in native run r1
// of m9_rtlmuipath_probe (GitHub run 46966528350, windows-2025, Windows
// Server 2025 10.0.26100.33828, built from 2ed56d5;
// docs/m9-evidence/task41-rtlmuipath-r1-windows/m9_rtlmuipath_probe/).
// Wine is not Windows here, so there is no golden (D49).
//
// The program compiles the probe itself (m9_rtlmuipath_probe.c, included
// below with its entry renamed probe_entry; m9_rtlmuipath_probe.exe still
// builds from the same file for native probe runs). Run with no argument,
// it starts itself as "<this program>" --probe, with stdout and stderr on
// one pipe, reads every line the child prints and compares them, in order,
// with r1's lines (R1 below, every line of r1's stdout, copied verbatim by
// the sed line; crates/nt-layer's test the_rtlmuipath_case_embeds_r1 keeps
// the copy equal to the evidence). "--probe" runs the probe's entry
// unchanged. The probe writes its files under the current directory and
// removes them.
//
// The rule below applies to r1's lines and the child's alike, before the
// comparison. It is a documented difference, not a tolerance:
// - SKIP drops a line: "rmp-kernelbase-" and "gmp-kernelbase-", the calls
//   on kernelbase.dll, whose answers come from Windows' own en-US satellite
//   (D667 item 6); minwine's DLLs carry their resources and no RT_MUI.
// - MASK the "pcch=" of a size query that finds a satellite ("-sizeq-"
//   lines with st=0x0): it is the satellite's full path length with its
//   NUL, which depends on the directory the program runs in (r1's runner
//   directory is not minwine's); the language, status and enumerator are
//   compared, and the paths the other lines print are relative.
// Every other line is compared exactly: both functions on a file without
// RT_MUI, a missing file, the generated language-neutral files and a
// satellite, under the default list and a thread list of it-IT, with every
// flag, a size query, a short language buffer and a NULL language length.
//
// A difference prints "observe mismatch line=<n> want=<r1's line>
// got=<the child's line>" (n counts the compared lines), at most 20, then
// "m9 rtlmuipath: fail <count>" and exit 1; a child that exits other than
// 0 is one more difference. Otherwise "m9 rtlmuipath: pass" and exit 0.
//
// Native run: gh workflow run m9-inherit-windows.yml --ref master
// -f programs=m9_rtlmuipath -f runner=windows-2025

#include <windows.h>

#define entry probe_entry
#include "m9_rtlmuipath_probe.c"
#undef entry

// ------------------------------------------------------------ r1's lines

// The rows between BEGIN and END are generated; never edit them by hand.
// Regenerate them with (r1's stdout as the input file):
//   sed -e 's/\r$//' -e 's/\\/\\\\/g' -e 's/"/\\"/g' -e 's/^/    "/' -e 's/$/",/'
// (crates/nt-layer's test the_rtlmuipath_case_embeds_r1 checks them).
// BEGIN r1
static const char *const R1[] = {
    "observe begin-rtlmuipath ",
    "observe rmp-int-write 0",
    "observe rmp-ext-write 0",
    "observe rmp-exe-0x0-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-exe-0x0-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-exe-0x4-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-exe-0x4-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-exe-0x8-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-exe-0x8-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-exe-0xc-default 0 st=0xc000000d lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe gmp-exe-0xc-default 0 r=0 e=87 lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe rmp-exe-0x18-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-exe-0x18-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-exe-0x28-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-exe-0x28-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-exe-0x48-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-exe-0x48-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-exe-0x208-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-exe-0x208-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-exe-0x1008-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-exe-0x1008-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-exe-sizeq-default st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=0 en=large",
    "observe rmp-exe-shortlang-default st=0x80000006 lang=(empty) lcch=2 path=sentinel pcch=1024 en=large",
    "observe rmp-exe-nulllen-default st=0x80000006 lang=(empty) lcch=sentinel path=sentinel pcch=1024 en=large",
    "observe rmp-missing-0x0-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-missing-0x0-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-missing-0x4-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-missing-0x4-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-missing-0x8-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-missing-0x8-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-missing-0xc-default 0 st=0xc000000d lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe gmp-missing-0xc-default 0 r=0 e=87 lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe rmp-missing-0x18-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-missing-0x18-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-missing-0x28-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-missing-0x28-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-missing-0x48-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-missing-0x48-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-missing-0x208-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-missing-0x208-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-missing-0x1008-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-missing-0x1008-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-missing-sizeq-default st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=0 en=large",
    "observe rmp-missing-shortlang-default st=0x80000006 lang=(empty) lcch=2 path=sentinel pcch=1024 en=large",
    "observe rmp-missing-nulllen-default st=0x80000006 lang=(empty) lcch=sentinel path=sentinel pcch=1024 en=large",
    "observe rmp-kernelbase-0x0-default 0 st=0x0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe rmp-kernelbase-0x0-default 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-kernelbase-0x0-default 0 r=1 e=0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe gmp-kernelbase-0x0-default 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-kernelbase-0x4-default 0 st=0x0 lang=0409 lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe rmp-kernelbase-0x4-default 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-kernelbase-0x4-default 0 r=1 e=0 lang=0409 lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe gmp-kernelbase-0x4-default 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-kernelbase-0x8-default 0 st=0x0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe rmp-kernelbase-0x8-default 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-kernelbase-0x8-default 0 r=1 e=0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe gmp-kernelbase-0x8-default 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-kernelbase-0xc-default 0 st=0xc000000d lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe gmp-kernelbase-0xc-default 0 r=0 e=87 lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe rmp-kernelbase-0x18-default 0 st=0x0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe rmp-kernelbase-0x18-default 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-kernelbase-0x18-default 0 r=1 e=0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe gmp-kernelbase-0x18-default 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-kernelbase-0x28-default 0 st=0x0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe rmp-kernelbase-0x28-default 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-kernelbase-0x28-default 0 r=1 e=0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe gmp-kernelbase-0x28-default 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-kernelbase-0x48-default 0 st=0x0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe rmp-kernelbase-0x48-default 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-kernelbase-0x48-default 0 r=1 e=0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe gmp-kernelbase-0x48-default 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-kernelbase-0x208-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-kernelbase-0x208-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-kernelbase-0x1008-default 0 st=0x0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe rmp-kernelbase-0x1008-default 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-kernelbase-0x1008-default 0 r=1 e=0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe gmp-kernelbase-0x1008-default 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-kernelbase-sizeq-default st=0x0 lang=en-US lcch=64 path=sentinel pcch=45 en=0",
    "observe rmp-kernelbase-shortlang-default st=0x0 lang=(empty) lcch=2 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe rmp-kernelbase-nulllen-default st=0x0 lang=(empty) lcch=sentinel path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe rmp-int-0x0-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-0x0-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-0x4-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-0x4-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-0x8-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-0x8-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-0xc-default 0 st=0xc000000d lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe gmp-int-0xc-default 0 r=0 e=87 lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe rmp-int-0x18-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-0x18-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-0x28-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-0x28-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-0x48-default 0 st=0x0 lang=de-DE lcch=64 path=<sat>\\de-DE\\m9sat.dll.mui pcch=1024 en=large",
    "observe rmp-int-0x48-default 1 st=0x0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9sat.dll.mui pcch=1024 en=large",
    "observe rmp-int-0x48-default 2 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-0x48-default 0 r=1 e=0 lang=de-DE lcch=64 path=<sat>\\de-DE\\m9sat.dll.mui pcch=1024 en=large",
    "observe gmp-int-0x48-default 1 r=1 e=0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9sat.dll.mui pcch=1024 en=large",
    "observe gmp-int-0x48-default 2 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-0x208-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-0x208-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-0x1008-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-0x1008-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-sizeq-default st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=0 en=large",
    "observe rmp-int-shortlang-default st=0x80000006 lang=(empty) lcch=2 path=sentinel pcch=1024 en=large",
    "observe rmp-int-nulllen-default st=0x80000006 lang=(empty) lcch=sentinel path=sentinel pcch=1024 en=large",
    "observe rmp-ext-0x0-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-ext-0x0-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-ext-0x4-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-ext-0x4-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-ext-0x8-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-ext-0x8-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-ext-0xc-default 0 st=0xc000000d lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe gmp-ext-0xc-default 0 r=0 e=87 lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe rmp-ext-0x18-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-ext-0x18-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-ext-0x28-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-ext-0x28-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-ext-0x48-default 0 st=0x0 lang=de-DE lcch=64 path=<sat>\\de-DE\\m9satx.dll.mui pcch=1024 en=large",
    "observe rmp-ext-0x48-default 1 st=0x0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9satx.dll.mui pcch=1024 en=large",
    "observe rmp-ext-0x48-default 2 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-ext-0x48-default 0 r=1 e=0 lang=de-DE lcch=64 path=<sat>\\de-DE\\m9satx.dll.mui pcch=1024 en=large",
    "observe gmp-ext-0x48-default 1 r=1 e=0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9satx.dll.mui pcch=1024 en=large",
    "observe gmp-ext-0x48-default 2 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-ext-0x208-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-ext-0x208-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-ext-0x1008-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-ext-0x1008-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-ext-sizeq-default st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=0 en=large",
    "observe rmp-ext-shortlang-default st=0x80000006 lang=(empty) lcch=2 path=sentinel pcch=1024 en=large",
    "observe rmp-ext-nulllen-default st=0x80000006 lang=(empty) lcch=sentinel path=sentinel pcch=1024 en=large",
    "observe rmp-int-it-0x0-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-it-0x0-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-it-0x4-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-it-0x4-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-it-0x8-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-it-0x8-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-it-0xc-default 0 st=0xc000000d lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe gmp-int-it-0xc-default 0 r=0 e=87 lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe rmp-int-it-0x18-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-it-0x18-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-it-0x28-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-it-0x28-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-it-0x48-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-it-0x48-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-it-0x208-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-it-0x208-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-it-0x1008-default 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-it-0x1008-default 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-it-sizeq-default st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=0 en=large",
    "observe rmp-int-it-shortlang-default st=0x80000006 lang=(empty) lcch=2 path=sentinel pcch=1024 en=large",
    "observe rmp-int-it-nulllen-default st=0x80000006 lang=(empty) lcch=sentinel path=sentinel pcch=1024 en=large",
    "observe rmp-set-thread-it 1",
    "observe rmp-exe-0x0-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-exe-0x0-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-exe-0x4-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-exe-0x4-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-exe-0x8-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-exe-0x8-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-exe-0xc-thread-it 0 st=0xc000000d lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe gmp-exe-0xc-thread-it 0 r=0 e=87 lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe rmp-exe-0x18-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-exe-0x18-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-exe-0x28-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-exe-0x28-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-exe-0x48-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-exe-0x48-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-exe-0x208-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-exe-0x208-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-exe-0x1008-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-exe-0x1008-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-exe-sizeq-thread-it st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=0 en=large",
    "observe rmp-exe-shortlang-thread-it st=0x80000006 lang=(empty) lcch=2 path=sentinel pcch=1024 en=large",
    "observe rmp-exe-nulllen-thread-it st=0x80000006 lang=(empty) lcch=sentinel path=sentinel pcch=1024 en=large",
    "observe rmp-missing-0x0-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-missing-0x0-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-missing-0x4-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-missing-0x4-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-missing-0x8-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-missing-0x8-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-missing-0xc-thread-it 0 st=0xc000000d lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe gmp-missing-0xc-thread-it 0 r=0 e=87 lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe rmp-missing-0x18-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-missing-0x18-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-missing-0x28-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-missing-0x28-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-missing-0x48-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-missing-0x48-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-missing-0x208-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-missing-0x208-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-missing-0x1008-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-missing-0x1008-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-missing-sizeq-thread-it st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=0 en=large",
    "observe rmp-missing-shortlang-thread-it st=0x80000006 lang=(empty) lcch=2 path=sentinel pcch=1024 en=large",
    "observe rmp-missing-nulllen-thread-it st=0x80000006 lang=(empty) lcch=sentinel path=sentinel pcch=1024 en=large",
    "observe rmp-kernelbase-0x0-thread-it 0 st=0x0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe rmp-kernelbase-0x0-thread-it 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-kernelbase-0x0-thread-it 0 r=1 e=0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe gmp-kernelbase-0x0-thread-it 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-kernelbase-0x4-thread-it 0 st=0x0 lang=0409 lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe rmp-kernelbase-0x4-thread-it 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-kernelbase-0x4-thread-it 0 r=1 e=0 lang=0409 lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe gmp-kernelbase-0x4-thread-it 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-kernelbase-0x8-thread-it 0 st=0x0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe rmp-kernelbase-0x8-thread-it 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-kernelbase-0x8-thread-it 0 r=1 e=0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe gmp-kernelbase-0x8-thread-it 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-kernelbase-0xc-thread-it 0 st=0xc000000d lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe gmp-kernelbase-0xc-thread-it 0 r=0 e=87 lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe rmp-kernelbase-0x18-thread-it 0 st=0x0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe rmp-kernelbase-0x18-thread-it 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-kernelbase-0x18-thread-it 0 r=1 e=0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe gmp-kernelbase-0x18-thread-it 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-kernelbase-0x28-thread-it 0 st=0x0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe rmp-kernelbase-0x28-thread-it 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-kernelbase-0x28-thread-it 0 r=1 e=0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe gmp-kernelbase-0x28-thread-it 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-kernelbase-0x48-thread-it 0 st=0x0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe rmp-kernelbase-0x48-thread-it 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-kernelbase-0x48-thread-it 0 r=1 e=0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe gmp-kernelbase-0x48-thread-it 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-kernelbase-0x208-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-kernelbase-0x208-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-kernelbase-0x1008-thread-it 0 st=0x0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe rmp-kernelbase-0x1008-thread-it 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-kernelbase-0x1008-thread-it 0 r=1 e=0 lang=en-US lcch=64 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe gmp-kernelbase-0x1008-thread-it 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-kernelbase-sizeq-thread-it st=0x0 lang=en-US lcch=64 path=sentinel pcch=45 en=0",
    "observe rmp-kernelbase-shortlang-thread-it st=0x0 lang=(empty) lcch=2 path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe rmp-kernelbase-nulllen-thread-it st=0x0 lang=(empty) lcch=sentinel path=%SystemRoot%\\system32\\en-US\\kernelbase.dll.mui pcch=1024 en=large",
    "observe rmp-int-0x0-thread-it 0 st=0x0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9sat.dll.mui pcch=1024 en=large",
    "observe rmp-int-0x0-thread-it 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-0x0-thread-it 0 r=1 e=0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9sat.dll.mui pcch=1024 en=large",
    "observe gmp-int-0x0-thread-it 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-0x4-thread-it 0 st=0x0 lang=0410 lcch=64 path=<sat>\\it-IT\\m9sat.dll.mui pcch=1024 en=large",
    "observe rmp-int-0x4-thread-it 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-0x4-thread-it 0 r=1 e=0 lang=0410 lcch=64 path=<sat>\\it-IT\\m9sat.dll.mui pcch=1024 en=large",
    "observe gmp-int-0x4-thread-it 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-0x8-thread-it 0 st=0x0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9sat.dll.mui pcch=1024 en=large",
    "observe rmp-int-0x8-thread-it 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-0x8-thread-it 0 r=1 e=0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9sat.dll.mui pcch=1024 en=large",
    "observe gmp-int-0x8-thread-it 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-0xc-thread-it 0 st=0xc000000d lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe gmp-int-0xc-thread-it 0 r=0 e=87 lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe rmp-int-0x18-thread-it 0 st=0x0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9sat.dll.mui pcch=1024 en=large",
    "observe rmp-int-0x18-thread-it 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-0x18-thread-it 0 r=1 e=0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9sat.dll.mui pcch=1024 en=large",
    "observe gmp-int-0x18-thread-it 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-0x28-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-0x28-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-0x48-thread-it 0 st=0x0 lang=de-DE lcch=64 path=<sat>\\de-DE\\m9sat.dll.mui pcch=1024 en=large",
    "observe rmp-int-0x48-thread-it 1 st=0x0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9sat.dll.mui pcch=1024 en=large",
    "observe rmp-int-0x48-thread-it 2 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-0x48-thread-it 0 r=1 e=0 lang=de-DE lcch=64 path=<sat>\\de-DE\\m9sat.dll.mui pcch=1024 en=large",
    "observe gmp-int-0x48-thread-it 1 r=1 e=0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9sat.dll.mui pcch=1024 en=large",
    "observe gmp-int-0x48-thread-it 2 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-0x208-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-0x208-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-0x1008-thread-it 0 st=0x0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9sat.dll.mui pcch=1024 en=large",
    "observe rmp-int-0x1008-thread-it 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-0x1008-thread-it 0 r=1 e=0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9sat.dll.mui pcch=1024 en=large",
    "observe gmp-int-0x1008-thread-it 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-sizeq-thread-it st=0x0 lang=it-IT lcch=64 path=sentinel pcch=80 en=0",
    "observe rmp-int-shortlang-thread-it st=0x0 lang=(empty) lcch=2 path=<sat>\\it-IT\\m9sat.dll.mui pcch=1024 en=large",
    "observe rmp-int-nulllen-thread-it st=0x0 lang=(empty) lcch=sentinel path=<sat>\\it-IT\\m9sat.dll.mui pcch=1024 en=large",
    "observe rmp-ext-0x0-thread-it 0 st=0x0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9satx.dll.mui pcch=1024 en=large",
    "observe rmp-ext-0x0-thread-it 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-ext-0x0-thread-it 0 r=1 e=0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9satx.dll.mui pcch=1024 en=large",
    "observe gmp-ext-0x0-thread-it 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-ext-0x4-thread-it 0 st=0x0 lang=0410 lcch=64 path=<sat>\\it-IT\\m9satx.dll.mui pcch=1024 en=large",
    "observe rmp-ext-0x4-thread-it 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-ext-0x4-thread-it 0 r=1 e=0 lang=0410 lcch=64 path=<sat>\\it-IT\\m9satx.dll.mui pcch=1024 en=large",
    "observe gmp-ext-0x4-thread-it 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-ext-0x8-thread-it 0 st=0x0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9satx.dll.mui pcch=1024 en=large",
    "observe rmp-ext-0x8-thread-it 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-ext-0x8-thread-it 0 r=1 e=0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9satx.dll.mui pcch=1024 en=large",
    "observe gmp-ext-0x8-thread-it 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-ext-0xc-thread-it 0 st=0xc000000d lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe gmp-ext-0xc-thread-it 0 r=0 e=87 lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe rmp-ext-0x18-thread-it 0 st=0x0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9satx.dll.mui pcch=1024 en=large",
    "observe rmp-ext-0x18-thread-it 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-ext-0x18-thread-it 0 r=1 e=0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9satx.dll.mui pcch=1024 en=large",
    "observe gmp-ext-0x18-thread-it 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-ext-0x28-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-ext-0x28-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-ext-0x48-thread-it 0 st=0x0 lang=de-DE lcch=64 path=<sat>\\de-DE\\m9satx.dll.mui pcch=1024 en=large",
    "observe rmp-ext-0x48-thread-it 1 st=0x0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9satx.dll.mui pcch=1024 en=large",
    "observe rmp-ext-0x48-thread-it 2 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-ext-0x48-thread-it 0 r=1 e=0 lang=de-DE lcch=64 path=<sat>\\de-DE\\m9satx.dll.mui pcch=1024 en=large",
    "observe gmp-ext-0x48-thread-it 1 r=1 e=0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9satx.dll.mui pcch=1024 en=large",
    "observe gmp-ext-0x48-thread-it 2 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-ext-0x208-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-ext-0x208-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-ext-0x1008-thread-it 0 st=0x0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9satx.dll.mui pcch=1024 en=large",
    "observe rmp-ext-0x1008-thread-it 1 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-ext-0x1008-thread-it 0 r=1 e=0 lang=it-IT lcch=64 path=<sat>\\it-IT\\m9satx.dll.mui pcch=1024 en=large",
    "observe gmp-ext-0x1008-thread-it 1 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-ext-sizeq-thread-it st=0x0 lang=it-IT lcch=64 path=sentinel pcch=81 en=0",
    "observe rmp-ext-shortlang-thread-it st=0x0 lang=(empty) lcch=2 path=<sat>\\it-IT\\m9satx.dll.mui pcch=1024 en=large",
    "observe rmp-ext-nulllen-thread-it st=0x0 lang=(empty) lcch=sentinel path=<sat>\\it-IT\\m9satx.dll.mui pcch=1024 en=large",
    "observe rmp-int-it-0x0-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-it-0x0-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-it-0x4-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-it-0x4-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-it-0x8-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-it-0x8-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-it-0xc-thread-it 0 st=0xc000000d lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe gmp-int-it-0xc-thread-it 0 r=0 e=87 lang=(empty) lcch=64 path=sentinel pcch=1024 en=0",
    "observe rmp-int-it-0x18-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-it-0x18-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-it-0x28-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-it-0x28-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-it-0x48-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-it-0x48-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-it-0x208-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-it-0x208-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-it-0x1008-thread-it 0 st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe gmp-int-it-0x1008-thread-it 0 r=0 e=18 lang=(empty) lcch=64 path=sentinel pcch=1024 en=large",
    "observe rmp-int-it-sizeq-thread-it st=0x80000006 lang=(empty) lcch=64 path=sentinel pcch=0 en=large",
    "observe rmp-int-it-shortlang-thread-it st=0x80000006 lang=(empty) lcch=2 path=sentinel pcch=1024 en=large",
    "observe rmp-int-it-nulllen-thread-it st=0x80000006 lang=(empty) lcch=sentinel path=sentinel pcch=1024 en=large",
    "observe rmp-cleanup 1",
    "observe end ok",
};
// END r1
#define NR1 (sizeof R1 / sizeof R1[0])

// ------------------------------------------------------------ the rules

static int starts(const char *s, const char *p) {
    while (*p && *s == *p)
        s++, p++;
    return !*p;
}

static int contains(const char *s, const char *p) {
    for (; *s; s++)
        if (starts(s, p))
            return 1;
    return 0;
}

/// `line` as compared (in `buf`), or 0 when it is not compared (Windows'
/// own satellite, D667 item 6).
static const char *normalize(const char *line, char *buf) {
    if (starts(line, "observe rmp-kernelbase-") || starts(line, "observe gmp-kernelbase-"))
        return 0;
    if (!starts(line, "observe rmp-") || !contains(line, "-sizeq-") || !contains(line, " st=0x0 "))
        return line;
    // MASK: " pcch=<n>" becomes " pcch=*".
    unsigned n = 0;
    for (const char *s = line; *s && n < 1000;) {
        if (starts(s, " pcch=")) {
            for (const char *f = " pcch=*"; *f;)
                buf[n++] = *f++;
            s += 6;
            while (*s && *s != ' ')
                s++;
            continue;
        }
        buf[n++] = *s++;
    }
    buf[n] = 0;
    return buf;
}

static char wnorm_[1024], gnorm_[1024];

// ------------------------------------------------------------ the child

#define GOT_MAX 4096
static char gbuf_[1 << 19];
static unsigned glen_, gover_;
static const char *got_[GOT_MAX];
static unsigned ngot_;
static WCHAR rc_self_[MAX_PATH + 1];
static WCHAR rc_cmd_[MAX_PATH + 16];

/// Is "--probe" a word of the command line?
static int probe_arg(void) {
    const WCHAR *cl = GetCommandLineW();
    const char *w = "--probe";
    for (unsigned i = 0; cl[i]; i++) {
        unsigned j = 0;
        while (w[j] && cl[i + j] == (WCHAR)w[j])
            j++;
        if (!w[j] && (cl[i + j] == ' ' || cl[i + j] == 0) && (i == 0 || cl[i - 1] == ' '))
            return 1;
    }
    return 0;
}

/// Run this program as "--probe", keep its stdout and stderr (one pipe);
/// its exit code, or -1 when it did not start, -2 when it did not end.
static long long run_probe(void) {
    DWORD n = GetModuleFileNameW(0, rc_self_, MAX_PATH);
    rc_self_[n < MAX_PATH ? n : MAX_PATH] = 0;
    WCHAR *c = rc_cmd_;
    *c++ = '"';
    for (const WCHAR *s = rc_self_; *s;)
        *c++ = *s++;
    *c++ = '"';
    for (const WCHAR *s = L" --probe"; *s;)
        *c++ = *s++;
    *c = 0;
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    HANDLE rd = 0, wr = 0;
    if (!CreatePipe(&rd, &wr, &sa, 0))
        return -1;
    SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0);
    STARTUPINFOW si;
    zero(&si, sizeof si);
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdOutput = wr;
    si.hStdError = wr;
    si.hStdInput = 0;
    PROCESS_INFORMATION pi;
    zero(&pi, sizeof pi);
    BOOL started = CreateProcessW(0, rc_cmd_, 0, 0, TRUE, 0, 0, 0, &si, &pi);
    CloseHandle(wr);
    if (!started) {
        CloseHandle(rd);
        return -1;
    }
    static char cbuf[4096];
    for (;;) {
        DWORD got = 0;
        if (!ReadFile(rd, cbuf, sizeof cbuf, &got, 0) || got == 0)
            break;
        for (DWORD i = 0; i < got; i++) {
            if (glen_ + 1 < sizeof gbuf_)
                gbuf_[glen_++] = cbuf[i];
            else
                gover_ = 1;
        }
    }
    DWORD w = WaitForSingleObject(pi.hProcess, 100000);
    DWORD code = 0;
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    CloseHandle(rd);
    return w == WAIT_OBJECT_0 ? (long long)code : -2;
}

/// The child's output as lines (a trailing '\r' dropped).
static void split_lines(void) {
    gbuf_[glen_] = 0;
    unsigned s = 0;
    for (unsigned i = 0; i <= glen_; i++) {
        if (i < glen_ && gbuf_[i] != '\n')
            continue;
        if (i == glen_ && s == i)
            break;
        unsigned e = i;
        if (e > s && gbuf_[e - 1] == '\r')
            e--;
        gbuf_[e] = 0;
        if (ngot_ < GOT_MAX)
            got_[ngot_++] = gbuf_ + s;
        else
            gover_ = 1;
        s = i + 1;
    }
}

// ------------------------------------------------------------ the run

static unsigned failures_;

static void mismatch(long long line, const char *want, const char *got) {
    failures_++;
    if (failures_ > 20)
        return;
    out("observe mismatch line=");
    if (line < 0)
        out("-");
    else
        dec(line);
    out(" want=");
    out(want ? want : "-");
    out(" got=");
    out(got ? got : "-");
    out("\n");
}

void entry(void) {
    if (probe_arg())
        probe_entry();
    long long code = run_probe();
    split_lines();
    // r1's compared lines and the child's, in order.
    unsigned a = 0, b = 0, k = 0;
    for (;;) {
        const char *w = 0, *g = 0;
        while (a < NR1 && !(w = normalize(R1[a], wnorm_)))
            a++;
        while (b < ngot_ && !(g = normalize(got_[b], gnorm_)))
            b++;
        if (!w && !g)
            break;
        k++;
        if (!w || !g || !same(w, g))
            mismatch(w ? (long long)k : -1, w ? R1[a] : 0, g ? got_[b] : 0);
        if (w)
            a++;
        if (g)
            b++;
    }
    out("compared lines=");
    dec(k);
    out("\n");
    if (gover_) {
        failures_++;
        out("observe mismatch output-too-long\n");
    }
    if (code != 0) {
        failures_++;
        out("observe mismatch child-exit=");
        if (code == -1)
            out("not-started");
        else if (code == -2)
            out("timeout");
        else
            dec(code);
        out("\n");
    }
    if (failures_) {
        out("m9 rtlmuipath: fail ");
        dec(failures_);
        out("\n");
        ExitProcess(1);
    }
    out("m9 rtlmuipath: pass\n");
    ExitProcess(0);
}
