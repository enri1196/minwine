// level: kernel32-only
// link: m9_delay_present m9_delay_absent
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00 -Wl,-delayload=m9_delay_present.dll -Wl,-delayload=m9_delay_absent.dll
//
// M9 Task 41 slice 5 (D667 items 1 and 4): delay-load resolution
// (ResolveDelayLoadedAPI, LdrResolveDelayLoadedAPI and their
// ResolveDelayLoadsFromDll counterparts, the failure hooks, the pinned DLL
// and lld's delay thunks through the probe's __delayLoadHelper2), checked by
// the program itself against Windows' answers in native run r1 of
// m9_delayload_probe (GitHub run 46917318792, windows-2025, Windows Server
// 2025 10.0.26100.33828, built from 3a1d1a1;
// docs/m9-evidence/task41-delayload-r1-windows/m9_delayload_probe/; D667).
// Wine is not Windows here, so there is no golden (D49).
//
// The program compiles the probe itself (m9_delayload_probe.c, included
// below with its entry renamed probe_entry; m9_delayload_probe.exe still
// builds from the same file for native probe runs), and is linked as the
// probe is: delay imports of m9_delay_present.dll, which the case ships
// next to it (case.txt `files`), and of m9_delay_absent.dll, which it does
// not. Run with no argument, it starts itself as "<this program>" --probe,
// with stdout and stderr on one pipe, reads every line the child prints
// (m9_delay_present.dll's DllMain lines among them) and compares them, in
// order, with r1's lines (R1 below, every line of r1's stdout, copied
// verbatim by the sed line; crates/nt-layer's test
// the_delayload_case_embeds_r1 keeps the copy equal to the evidence).
// "--probe" runs the probe's entry unchanged.
//
// The rule below applies to r1's lines and the child's alike, before the
// comparison. It is a documented difference, not a tolerance:
// - SKIP drops a line:
//   - "observe missing <name>": r1 has none; a function minwine lacks also
//     drops its family's lines, which the comparison sees.
//   - "delay-api-DelayLoadFailureHook" (kernel32) and
//     "delay-api-LdrQueryOptionalDelayLoadedAPI" (ntdll): 26100 exports
//     them (1); they are post-M9 rows of docs/m9-api-scope.tsv, not Task
//     41's, and minwine does not export them (0).
// - MASK the protections of the IAT's page ("iat-prot=" of a delay-desc
//   line, "prot=<before>/<after>" of a resolve line): PAGE_WRITECOPY (0x8)
//   reads as PAGE_READWRITE (0x4). The page is a copy-on-write page of the
//   image's .data that the program has written; 26100 then reports it
//   read-write, minwine keeps reporting PAGE_WRITECOPY (D98, D170's
//   recorded reporting difference). Before and after are still compared,
//   so a resolve that changed the page's protection still shows.
// Every other line is compared exactly, the probe's own presence lines of
// the four Task 41 names, the image's descriptors and sections, each
// resolve, hook, bind and reference count, the thunk calls and the
// DllMain lines included.
//
// A difference prints "observe mismatch line=<n> want=<r1's line>
// got=<the child's line>" (n counts the compared lines), at most 20, then
// "m9 delayload: fail <count>" and exit 1; a child that exits other than 0
// is one more difference. Otherwise "m9 delayload: pass" and exit 0.
//
// Native run: gh workflow run m9-inherit-windows.yml --ref master
// -f programs=m9_delayload -f dlls=m9_delay_present -f runner=windows-2025

#include <windows.h>

#define entry probe_entry
#include "m9_delayload_probe.c"
#undef entry

// ------------------------------------------------------------ r1's lines

// The rows between BEGIN and END are generated; never edit them by hand.
// Regenerate them with (r1's stdout as the input file):
//   sed -e 's/\r$//' -e 's/\\/\\\\/g' -e 's/"/\\"/g' -e 's/^/    "/' -e 's/$/",/'
// (crates/nt-layer's test the_delayload_case_embeds_r1 checks them).
// BEGIN r1
static const char *const R1[] = {
    "observe delay-api-ResolveDelayLoadedAPI 1",
    "observe delay-api-ResolveDelayLoadsFromDll 1",
    "observe delay-api-DelayLoadFailureHook 1",
    "observe delay-api-QueryOptionalDelayLoadedAPI 0",
    "observe delay-api-LdrResolveDelayLoadedAPI 1",
    "observe delay-api-LdrResolveDelayLoadsFromDll 1",
    "observe delay-api-LdrQueryOptionalDelayLoadedAPI 1",
    "observe delay-image dir-section=.rdata descriptors=2",
    "observe delay-desc-0 dll=[m9_delay_present.dll] attrs=0x1 imports=3 timestamp=0x0 iat-section=.data iat-chars=0xc0000040 iat-prot=0x4 modslot-section=.data",
    "observe delay-desc-0-slot-0 import=dp_add initial=own",
    "observe delay-desc-0-slot-1 import=#7 initial=own",
    "observe delay-desc-0-slot-2 import=dp_value initial=own",
    "observe delay-desc-1 dll=[m9_delay_absent.dll] attrs=0x1 imports=1 timestamp=0x0 iat-section=.data iat-chars=0xc0000040 iat-prot=0x4 modslot-section=.data",
    "observe delay-desc-1-slot-0 import=da_fn initial=own",
    "observe begin-delay ",
    "observe delay-dllmain 1",
    "observe delay-ResolveDelayLoadedAPI-present-name-none ret=m9_delay_present.dll!dp_add slot=m9_delay_present.dll!dp_add loaded=0/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-ResolveDelayLoadedAPI-present-name-none refs=32",
    "observe delay-ResolveDelayLoadedAPI-present-ordinal-none ret=m9_delay_present.dll!#7 slot=m9_delay_present.dll!#7 loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-ResolveDelayLoadedAPI-present-ordinal-none refs=32",
    "observe delay-ResolveDelayLoadedAPI-present-noname-none ret=null slot=own loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-ResolveDelayLoadedAPI-present-noname-none refs=32",
    "observe delay-ResolveDelayLoadedAPI-present-noordinal-none ret=null slot=own loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-ResolveDelayLoadedAPI-present-noordinal-none refs=32",
    "observe delay-ResolveDelayLoadedAPI-absent-dll-none ret=null slot=own loaded=0/0 modslot=zero prot=0x4/0x4 e=0",
    "observe delay-ResolveDelayLoadedAPI-absent-dll-none refs=0",
    "observe delay-ResolveDelayLoadedAPI-present-name-stub ret=m9_delay_present.dll!dp_add slot=m9_delay_present.dll!dp_add loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-ResolveDelayLoadedAPI-present-name-stub refs=32",
    "observe delay-ResolveDelayLoadedAPI-present-ordinal-stub ret=m9_delay_present.dll!#7 slot=m9_delay_present.dll!#7 loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-ResolveDelayLoadedAPI-present-ordinal-stub refs=32",
    "observe delay-ResolveDelayLoadedAPI-present-noname-stub ret=stub slot=own loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-ResolveDelayLoadedAPI-present-noname-stub-dllhook calls=1 reason=4 size=72 desc=same thunk=same dll=[m9_delay_present.dll] byname=1 proc=[dp_nosuch] base=target lasterror=127",
    "observe delay-ResolveDelayLoadedAPI-present-noname-stub refs=32",
    "observe delay-ResolveDelayLoadedAPI-present-noordinal-stub ret=stub slot=stub loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-ResolveDelayLoadedAPI-present-noordinal-stub-dllhook calls=1 reason=4 size=72 desc=same thunk=same dll=[m9_delay_present.dll] byname=0 proc=#999 base=target lasterror=182",
    "observe delay-ResolveDelayLoadedAPI-present-noordinal-stub refs=32",
    "observe delay-ResolveDelayLoadedAPI-absent-dll-stub ret=stub slot=own loaded=0/0 modslot=zero prot=0x4/0x4 e=0",
    "observe delay-ResolveDelayLoadedAPI-absent-dll-stub-dllhook calls=1 reason=4 size=72 desc=same thunk=same dll=[m9_delay_absent.dll] byname=1 proc=[da_fn] base=null lasterror=126",
    "observe delay-ResolveDelayLoadedAPI-absent-dll-stub refs=0",
    "observe delay-ResolveDelayLoadedAPI-present-name-null ret=m9_delay_present.dll!dp_add slot=m9_delay_present.dll!dp_add loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-ResolveDelayLoadedAPI-present-name-null refs=32",
    "observe delay-ResolveDelayLoadedAPI-present-ordinal-null ret=m9_delay_present.dll!#7 slot=m9_delay_present.dll!#7 loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-ResolveDelayLoadedAPI-present-ordinal-null refs=32",
    "observe delay-ResolveDelayLoadedAPI-present-noname-null ret=null slot=own loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-ResolveDelayLoadedAPI-present-noname-null-dllhook calls=1 reason=4 size=72 desc=same thunk=same dll=[m9_delay_present.dll] byname=1 proc=[dp_nosuch] base=target lasterror=127",
    "observe delay-ResolveDelayLoadedAPI-present-noname-null refs=32",
    "observe delay-ResolveDelayLoadedAPI-present-noordinal-null ret=null slot=own loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-ResolveDelayLoadedAPI-present-noordinal-null-dllhook calls=1 reason=4 size=72 desc=same thunk=same dll=[m9_delay_present.dll] byname=0 proc=#999 base=target lasterror=182",
    "observe delay-ResolveDelayLoadedAPI-present-noordinal-null refs=32",
    "observe delay-ResolveDelayLoadedAPI-absent-dll-null ret=null slot=own loaded=0/0 modslot=zero prot=0x4/0x4 e=0",
    "observe delay-ResolveDelayLoadedAPI-absent-dll-null-dllhook calls=1 reason=4 size=72 desc=same thunk=same dll=[m9_delay_absent.dll] byname=1 proc=[da_fn] base=null lasterror=126",
    "observe delay-ResolveDelayLoadedAPI-absent-dll-null refs=0",
    "observe delay-ResolveDelayLoadedAPI-present-name-null-sys ret=m9_delay_present.dll!dp_add slot=m9_delay_present.dll!dp_add loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-ResolveDelayLoadedAPI-present-name-null-sys refs=32",
    "observe delay-ResolveDelayLoadedAPI-present-ordinal-null-sys ret=m9_delay_present.dll!#7 slot=m9_delay_present.dll!#7 loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-ResolveDelayLoadedAPI-present-ordinal-null-sys refs=32",
    "observe delay-ResolveDelayLoadedAPI-present-noname-null-sys ret=stub2 slot=own loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-ResolveDelayLoadedAPI-present-noname-null-sys-dllhook calls=1 reason=4 size=72 desc=same thunk=same dll=[m9_delay_present.dll] byname=1 proc=[dp_nosuch] base=target lasterror=127",
    "observe delay-ResolveDelayLoadedAPI-present-noname-null-sys-syshook calls=1 dll=[m9_delay_present.dll] proc=[dp_nosuch]",
    "observe delay-ResolveDelayLoadedAPI-present-noname-null-sys refs=32",
    "observe delay-ResolveDelayLoadedAPI-present-noordinal-null-sys ret=stub2 slot=stub2 loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-ResolveDelayLoadedAPI-present-noordinal-null-sys-dllhook calls=1 reason=4 size=72 desc=same thunk=same dll=[m9_delay_present.dll] byname=0 proc=#999 base=target lasterror=182",
    "observe delay-ResolveDelayLoadedAPI-present-noordinal-null-sys-syshook calls=1 dll=[m9_delay_present.dll] proc=#999",
    "observe delay-ResolveDelayLoadedAPI-present-noordinal-null-sys refs=32",
    "observe delay-ResolveDelayLoadedAPI-absent-dll-null-sys ret=stub2 slot=own loaded=0/0 modslot=zero prot=0x4/0x4 e=0",
    "observe delay-ResolveDelayLoadedAPI-absent-dll-null-sys-dllhook calls=1 reason=4 size=72 desc=same thunk=same dll=[m9_delay_absent.dll] byname=1 proc=[da_fn] base=null lasterror=126",
    "observe delay-ResolveDelayLoadedAPI-absent-dll-null-sys-syshook calls=1 dll=[m9_delay_absent.dll] proc=[da_fn]",
    "observe delay-ResolveDelayLoadedAPI-absent-dll-null-sys refs=0",
    "observe delay-LdrResolveDelayLoadedAPI-present-name-none ret=m9_delay_present.dll!dp_add slot=m9_delay_present.dll!dp_add loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-LdrResolveDelayLoadedAPI-present-name-none refs=32",
    "observe delay-LdrResolveDelayLoadedAPI-present-ordinal-none ret=m9_delay_present.dll!#7 slot=m9_delay_present.dll!#7 loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-LdrResolveDelayLoadedAPI-present-ordinal-none refs=32",
    "observe delay-LdrResolveDelayLoadedAPI-present-noname-none ret=null slot=own loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-LdrResolveDelayLoadedAPI-present-noname-none refs=32",
    "observe delay-LdrResolveDelayLoadedAPI-present-noordinal-none ret=null slot=own loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-LdrResolveDelayLoadedAPI-present-noordinal-none refs=32",
    "observe delay-LdrResolveDelayLoadedAPI-absent-dll-none ret=null slot=own loaded=0/0 modslot=zero prot=0x4/0x4 e=0",
    "observe delay-LdrResolveDelayLoadedAPI-absent-dll-none refs=0",
    "observe delay-LdrResolveDelayLoadedAPI-present-name-stub ret=m9_delay_present.dll!dp_add slot=m9_delay_present.dll!dp_add loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-LdrResolveDelayLoadedAPI-present-name-stub refs=32",
    "observe delay-LdrResolveDelayLoadedAPI-present-ordinal-stub ret=m9_delay_present.dll!#7 slot=m9_delay_present.dll!#7 loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-LdrResolveDelayLoadedAPI-present-ordinal-stub refs=32",
    "observe delay-LdrResolveDelayLoadedAPI-present-noname-stub ret=stub slot=own loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-LdrResolveDelayLoadedAPI-present-noname-stub-dllhook calls=1 reason=4 size=72 desc=same thunk=same dll=[m9_delay_present.dll] byname=1 proc=[dp_nosuch] base=target lasterror=127",
    "observe delay-LdrResolveDelayLoadedAPI-present-noname-stub refs=32",
    "observe delay-LdrResolveDelayLoadedAPI-present-noordinal-stub ret=stub slot=stub loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-LdrResolveDelayLoadedAPI-present-noordinal-stub-dllhook calls=1 reason=4 size=72 desc=same thunk=same dll=[m9_delay_present.dll] byname=0 proc=#999 base=target lasterror=182",
    "observe delay-LdrResolveDelayLoadedAPI-present-noordinal-stub refs=32",
    "observe delay-LdrResolveDelayLoadedAPI-absent-dll-stub ret=stub slot=own loaded=0/0 modslot=zero prot=0x4/0x4 e=0",
    "observe delay-LdrResolveDelayLoadedAPI-absent-dll-stub-dllhook calls=1 reason=4 size=72 desc=same thunk=same dll=[m9_delay_absent.dll] byname=1 proc=[da_fn] base=null lasterror=126",
    "observe delay-LdrResolveDelayLoadedAPI-absent-dll-stub refs=0",
    "observe delay-LdrResolveDelayLoadedAPI-present-name-null ret=m9_delay_present.dll!dp_add slot=m9_delay_present.dll!dp_add loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-LdrResolveDelayLoadedAPI-present-name-null refs=32",
    "observe delay-LdrResolveDelayLoadedAPI-present-ordinal-null ret=m9_delay_present.dll!#7 slot=m9_delay_present.dll!#7 loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-LdrResolveDelayLoadedAPI-present-ordinal-null refs=32",
    "observe delay-LdrResolveDelayLoadedAPI-present-noname-null ret=null slot=own loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-LdrResolveDelayLoadedAPI-present-noname-null-dllhook calls=1 reason=4 size=72 desc=same thunk=same dll=[m9_delay_present.dll] byname=1 proc=[dp_nosuch] base=target lasterror=127",
    "observe delay-LdrResolveDelayLoadedAPI-present-noname-null refs=32",
    "observe delay-LdrResolveDelayLoadedAPI-present-noordinal-null ret=null slot=own loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-LdrResolveDelayLoadedAPI-present-noordinal-null-dllhook calls=1 reason=4 size=72 desc=same thunk=same dll=[m9_delay_present.dll] byname=0 proc=#999 base=target lasterror=182",
    "observe delay-LdrResolveDelayLoadedAPI-present-noordinal-null refs=32",
    "observe delay-LdrResolveDelayLoadedAPI-absent-dll-null ret=null slot=own loaded=0/0 modslot=zero prot=0x4/0x4 e=0",
    "observe delay-LdrResolveDelayLoadedAPI-absent-dll-null-dllhook calls=1 reason=4 size=72 desc=same thunk=same dll=[m9_delay_absent.dll] byname=1 proc=[da_fn] base=null lasterror=126",
    "observe delay-LdrResolveDelayLoadedAPI-absent-dll-null refs=0",
    "observe delay-LdrResolveDelayLoadedAPI-present-name-null-sys ret=m9_delay_present.dll!dp_add slot=m9_delay_present.dll!dp_add loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-LdrResolveDelayLoadedAPI-present-name-null-sys refs=32",
    "observe delay-LdrResolveDelayLoadedAPI-present-ordinal-null-sys ret=m9_delay_present.dll!#7 slot=m9_delay_present.dll!#7 loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-LdrResolveDelayLoadedAPI-present-ordinal-null-sys refs=32",
    "observe delay-LdrResolveDelayLoadedAPI-present-noname-null-sys ret=stub2 slot=own loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-LdrResolveDelayLoadedAPI-present-noname-null-sys-dllhook calls=1 reason=4 size=72 desc=same thunk=same dll=[m9_delay_present.dll] byname=1 proc=[dp_nosuch] base=target lasterror=127",
    "observe delay-LdrResolveDelayLoadedAPI-present-noname-null-sys-syshook calls=1 dll=[m9_delay_present.dll] proc=[dp_nosuch]",
    "observe delay-LdrResolveDelayLoadedAPI-present-noname-null-sys refs=32",
    "observe delay-LdrResolveDelayLoadedAPI-present-noordinal-null-sys ret=stub2 slot=stub2 loaded=1/1 modslot=target prot=0x4/0x4 e=0",
    "observe delay-LdrResolveDelayLoadedAPI-present-noordinal-null-sys-dllhook calls=1 reason=4 size=72 desc=same thunk=same dll=[m9_delay_present.dll] byname=0 proc=#999 base=target lasterror=182",
    "observe delay-LdrResolveDelayLoadedAPI-present-noordinal-null-sys-syshook calls=1 dll=[m9_delay_present.dll] proc=#999",
    "observe delay-LdrResolveDelayLoadedAPI-present-noordinal-null-sys refs=32",
    "observe delay-LdrResolveDelayLoadedAPI-absent-dll-null-sys ret=stub2 slot=own loaded=0/0 modslot=zero prot=0x4/0x4 e=0",
    "observe delay-LdrResolveDelayLoadedAPI-absent-dll-null-sys-dllhook calls=1 reason=4 size=72 desc=same thunk=same dll=[m9_delay_absent.dll] byname=1 proc=[da_fn] base=null lasterror=126",
    "observe delay-LdrResolveDelayLoadedAPI-absent-dll-null-sys-syshook calls=1 dll=[m9_delay_absent.dll] proc=[da_fn]",
    "observe delay-LdrResolveDelayLoadedAPI-absent-dll-null-sys refs=0",
    "observe delay-ResolveDelayLoadsFromDll-present-0 st=0x0 bound=3/3 loaded=1/1 modslot=target e=0",
    "observe delay-ResolveDelayLoadsFromDll-present-0 slot-0=m9_delay_present.dll!dp_add",
    "observe delay-ResolveDelayLoadsFromDll-present-0 slot-1=m9_delay_present.dll!#7",
    "observe delay-ResolveDelayLoadsFromDll-present-0 slot-2=m9_delay_present.dll!dp_value",
    "observe delay-ResolveDelayLoadsFromDll-present-0 refs=32",
    "observe delay-ResolveDelayLoadsFromDll-present-loaded-0 st=0x0 bound=3/3 loaded=1/1 modslot=target e=0",
    "observe delay-ResolveDelayLoadsFromDll-present-loaded-0 slot-0=m9_delay_present.dll!dp_add",
    "observe delay-ResolveDelayLoadsFromDll-present-loaded-0 slot-1=m9_delay_present.dll!#7",
    "observe delay-ResolveDelayLoadsFromDll-present-loaded-0 slot-2=m9_delay_present.dll!dp_value",
    "observe delay-ResolveDelayLoadsFromDll-present-loaded-0 refs=32",
    "observe delay-ResolveDelayLoadsFromDll-present-upper-0 st=0x0 bound=3/3 loaded=1/1 modslot=target e=0",
    "observe delay-ResolveDelayLoadsFromDll-present-upper-0 slot-0=m9_delay_present.dll!dp_add",
    "observe delay-ResolveDelayLoadsFromDll-present-upper-0 slot-1=m9_delay_present.dll!#7",
    "observe delay-ResolveDelayLoadsFromDll-present-upper-0 slot-2=m9_delay_present.dll!dp_value",
    "observe delay-ResolveDelayLoadsFromDll-present-upper-0 refs=32",
    "observe delay-ResolveDelayLoadsFromDll-absent-0 st=0xc0000412 bound=0/1 loaded=0/0 modslot=zero e=0",
    "observe delay-ResolveDelayLoadsFromDll-absent-0 refs=0",
    "observe delay-ResolveDelayLoadsFromDll-present-1 st=0xc000000d bound=0/3 loaded=1/1 modslot=zero e=0",
    "observe delay-ResolveDelayLoadsFromDll-present-1 refs=32",
    "observe delay-ResolveDelayLoadsFromDll-present-loaded-1 st=0xc000000d bound=0/3 loaded=1/1 modslot=zero e=0",
    "observe delay-ResolveDelayLoadsFromDll-present-loaded-1 refs=32",
    "observe delay-ResolveDelayLoadsFromDll-present-upper-1 st=0xc000000d bound=0/3 loaded=1/1 modslot=zero e=0",
    "observe delay-ResolveDelayLoadsFromDll-present-upper-1 refs=32",
    "observe delay-ResolveDelayLoadsFromDll-absent-1 st=0xc000000d bound=0/1 loaded=0/0 modslot=zero e=0",
    "observe delay-ResolveDelayLoadsFromDll-absent-1 refs=0",
    "observe delay-ResolveDelayLoadsFromDll-present-2 st=0xc000000d bound=0/3 loaded=1/1 modslot=zero e=0",
    "observe delay-ResolveDelayLoadsFromDll-present-2 refs=32",
    "observe delay-ResolveDelayLoadsFromDll-present-loaded-2 st=0xc000000d bound=0/3 loaded=1/1 modslot=zero e=0",
    "observe delay-ResolveDelayLoadsFromDll-present-loaded-2 refs=32",
    "observe delay-ResolveDelayLoadsFromDll-present-upper-2 st=0xc000000d bound=0/3 loaded=1/1 modslot=zero e=0",
    "observe delay-ResolveDelayLoadsFromDll-present-upper-2 refs=32",
    "observe delay-ResolveDelayLoadsFromDll-absent-2 st=0xc000000d bound=0/1 loaded=0/0 modslot=zero e=0",
    "observe delay-ResolveDelayLoadsFromDll-absent-2 refs=0",
    "observe delay-LdrResolveDelayLoadsFromDll-present-0 st=0x0 bound=3/3 loaded=1/1 modslot=target e=0",
    "observe delay-LdrResolveDelayLoadsFromDll-present-0 slot-0=m9_delay_present.dll!dp_add",
    "observe delay-LdrResolveDelayLoadsFromDll-present-0 slot-1=m9_delay_present.dll!#7",
    "observe delay-LdrResolveDelayLoadsFromDll-present-0 slot-2=m9_delay_present.dll!dp_value",
    "observe delay-LdrResolveDelayLoadsFromDll-present-0 refs=32",
    "observe delay-LdrResolveDelayLoadsFromDll-present-loaded-0 st=0x0 bound=3/3 loaded=1/1 modslot=target e=0",
    "observe delay-LdrResolveDelayLoadsFromDll-present-loaded-0 slot-0=m9_delay_present.dll!dp_add",
    "observe delay-LdrResolveDelayLoadsFromDll-present-loaded-0 slot-1=m9_delay_present.dll!#7",
    "observe delay-LdrResolveDelayLoadsFromDll-present-loaded-0 slot-2=m9_delay_present.dll!dp_value",
    "observe delay-LdrResolveDelayLoadsFromDll-present-loaded-0 refs=32",
    "observe delay-LdrResolveDelayLoadsFromDll-present-upper-0 st=0x0 bound=3/3 loaded=1/1 modslot=target e=0",
    "observe delay-LdrResolveDelayLoadsFromDll-present-upper-0 slot-0=m9_delay_present.dll!dp_add",
    "observe delay-LdrResolveDelayLoadsFromDll-present-upper-0 slot-1=m9_delay_present.dll!#7",
    "observe delay-LdrResolveDelayLoadsFromDll-present-upper-0 slot-2=m9_delay_present.dll!dp_value",
    "observe delay-LdrResolveDelayLoadsFromDll-present-upper-0 refs=32",
    "observe delay-LdrResolveDelayLoadsFromDll-absent-0 st=0xc0000412 bound=0/1 loaded=0/0 modslot=zero e=0",
    "observe delay-LdrResolveDelayLoadsFromDll-absent-0 refs=0",
    "observe delay-LdrResolveDelayLoadsFromDll-present-1 st=0xc000000d bound=0/3 loaded=1/1 modslot=zero e=0",
    "observe delay-LdrResolveDelayLoadsFromDll-present-1 refs=32",
    "observe delay-LdrResolveDelayLoadsFromDll-present-loaded-1 st=0xc000000d bound=0/3 loaded=1/1 modslot=zero e=0",
    "observe delay-LdrResolveDelayLoadsFromDll-present-loaded-1 refs=32",
    "observe delay-LdrResolveDelayLoadsFromDll-present-upper-1 st=0xc000000d bound=0/3 loaded=1/1 modslot=zero e=0",
    "observe delay-LdrResolveDelayLoadsFromDll-present-upper-1 refs=32",
    "observe delay-LdrResolveDelayLoadsFromDll-absent-1 st=0xc000000d bound=0/1 loaded=0/0 modslot=zero e=0",
    "observe delay-LdrResolveDelayLoadsFromDll-absent-1 refs=0",
    "observe delay-LdrResolveDelayLoadsFromDll-present-2 st=0xc000000d bound=0/3 loaded=1/1 modslot=zero e=0",
    "observe delay-LdrResolveDelayLoadsFromDll-present-2 refs=32",
    "observe delay-LdrResolveDelayLoadsFromDll-present-loaded-2 st=0xc000000d bound=0/3 loaded=1/1 modslot=zero e=0",
    "observe delay-LdrResolveDelayLoadsFromDll-present-loaded-2 refs=32",
    "observe delay-LdrResolveDelayLoadsFromDll-present-upper-2 st=0xc000000d bound=0/3 loaded=1/1 modslot=zero e=0",
    "observe delay-LdrResolveDelayLoadsFromDll-present-upper-2 refs=32",
    "observe delay-LdrResolveDelayLoadsFromDll-absent-2 st=0xc000000d bound=0/1 loaded=0/0 modslot=zero e=0",
    "observe delay-LdrResolveDelayLoadsFromDll-absent-2 refs=0",
    "observe begin-thunk ",
    "observe delay-thunk-dp_add-none ret=1005 slot=m9_delay_present.dll!dp_add helper-calls=1",
    "observe delay-thunk-dp_add-none refs=32",
    "observe delay-thunk-dp_value-none ret=4242 slot=m9_delay_present.dll!dp_value helper-calls=1",
    "observe delay-thunk-dp_value-none refs=32",
    "observe delay-thunk-dp_ordinal-none ret=77 slot=m9_delay_present.dll!#7 helper-calls=1",
    "observe delay-thunk-dp_ordinal-none refs=32",
    "observe delay-thunk-da_fn-none exc:0xc0000005 slot=own helper-calls=1",
    "observe delay-thunk-da_fn-none refs=0",
    "observe delay-thunk-da_fn-stub ret=20823 slot=own helper-calls=1",
    "observe delay-thunk-da_fn-stub-dllhook calls=1 reason=4 size=72 desc=same thunk=same dll=[m9_delay_absent.dll] byname=1 proc=[da_fn] base=null lasterror=126",
    "observe delay-thunk-da_fn-stub refs=0",
    "observe delay-thunk-da_fn-null exc:0xc0000005 slot=own helper-calls=1",
    "observe delay-thunk-da_fn-null-dllhook calls=1 reason=4 size=72 desc=same thunk=same dll=[m9_delay_absent.dll] byname=1 proc=[da_fn] base=null lasterror=126",
    "observe delay-thunk-da_fn-null refs=0",
    "observe done",
    "observe delay-dllmain 0",
};
// END r1
#define NR1 (sizeof R1 / sizeof R1[0])

// ------------------------------------------------------------ the rules

/// Lines dropped on both sides (by prefix of the text after "observe "),
/// with the header's reasons.
static const char *const SKIPS[] = {
    "missing ",
    // Post-M9 rows minwine does not export.
    "delay-api-DelayLoadFailureHook ",
    "delay-api-LdrQueryOptionalDelayLoadedAPI ",
};

static int starts(const char *s, const char *p) {
    while (*p && *s == *p)
        s++, p++;
    return !*p;
}

#define LINE_MAX_ 1024
static char norm_buf_[2][LINE_MAX_];

/// `line` as the rules leave it (in norm_buf_[slot] when masked), or 0
/// when it is not compared.
static const char *normalize(const char *line, int slot) {
    if (!starts(line, "observe "))
        return line;
    for (unsigned f = 0; f < sizeof SKIPS / sizeof SKIPS[0]; f++)
        if (starts(line + 8, SKIPS[f]))
            return 0;
    // MASK: a protection value 0x8 of " prot=" or " iat-prot=" is 0x4.
    char *o = norm_buf_[slot];
    unsigned w = 0;
    int in_prot = 0;
    for (unsigned x = 0; line[x] && w + 1 < LINE_MAX_; x++) {
        if (starts(line + x, " prot=") || starts(line + x, " iat-prot="))
            in_prot = 1;
        else if (line[x] == ' ')
            in_prot = 0;
        int value_start = x > 0 && (line[x - 1] == '=' || line[x - 1] == '/');
        if (in_prot && value_start && starts(line + x, "0x8") &&
            (line[x + 3] == '/' || line[x + 3] == ' ' || line[x + 3] == 0)) {
            o[w++] = '0';
            o[w++] = 'x';
            o[w++] = '4';
            x += 2;
            continue;
        }
        o[w++] = line[x];
    }
    o[w] = 0;
    return o;
}

// ------------------------------------------------------------ the child

#define GOT_MAX 1024
static char gbuf_[1 << 18];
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
        while (a < NR1 && !(w = normalize(R1[a], 0)))
            a++;
        while (b < ngot_ && !(g = normalize(got_[b], 1)))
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
        out("m9 delayload: fail ");
        dec(failures_);
        out("\n");
        ExitProcess(1);
    }
    out("m9 delayload: pass\n");
    ExitProcess(0);
}
