// level: crt
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 42 slice 3 (D674 to D676): spawn and exec in every form, _cwait,
// _pipe, _loaddll, _unloaddll, _getdllprocaddr and their _o_ twins,
// checked by the program itself against Windows' answers in native run r3
// of m9_crtproc_probe (GitHub run 47080069744, windows-2025, Windows
// Server 2025 10.0.26100.33828, built from bc9d0f6;
// docs/m9-evidence/task42-crtproc-r3-windows/m9_crtproc_probe/; D676).
// Wine is not Windows here, so there is no golden (D49).
//
// The program compiles the probe itself (m9_crtproc_probe.c, included below
// with its main renamed probe_main; m9_crtproc_probe.exe still builds from
// the same file for native probe runs). Run with no argument, it starts
// itself as "<this program>" --probe through CreateProcessW, with standard
// input on a pipe and standard output and error in two files beside it, as
// run.ps1 starts the probe natively (r3: fd 0 a pipe, 1 and 2 disk files),
// waits, and compares, in order, the lines of r3's families exports, argv,
// env, modes, exec, search, errno, fdinherit, pipe, dll, twins, wenv and
// execflush with r3's lines (R3 below, every line of r3's stdout, copied
// verbatim by the sed line; crates/nt-layer's test
// the_crtproc_case_embeds_r3 keeps the copy equal to the evidence). The
// families of slice 4 (interp, popen, nocomspec, sysenv, osenv), batch and
// sysroot (kernelbase's CreateProcess, not the CRT's) are not compared.
// The lines of the wenvdrive family, which r3 does not have (D676 item 1,
// added for this case's native run), are copied to this program's output.
// Every other argument, or a child role of the probe, runs the probe's main
// unchanged.
//
// The rules below apply to r3's lines and the child's alike, before the
// comparison. Each is a documented difference, not a tolerance:
// - SKIP drops a line:
//   - slice 4's names (system, _wsystem, _popen, _wpopen, _pclose and
//     their _o_ twins): their exports lines and the count lines of the
//     DLLs that list them (ucrtbase, api-ms-win-crt-private, -runtime and
//     -stdio), and their twins lines;
//   - env: r3's env-crash (26100 faults in _wspawnve with an explicit
//     envp, D676 item 1) and minwine's env-wide and env-noeq lines, which
//     run after it (the block minwine builds; env-noeq is r1's 87);
//   - wenv: for the cases that fault on 26100 (an explicit envp with a
//     wide environment: ascii, nonascii, empty, and each after _wgetenv or
//     _wputenv, and wgetenv-narrow-ascii), r3's "-exit 0xc0000005" and
//     minwine's grandchild lines, result and exit (D676 item 1: minwine
//     builds the block as the narrow path does on 26100); and the M9P_OS,
//     M9P_PUT and M9P_WPUT variables a child inherits, which r3's env
//     family left set because it faulted before its cleanup;
//   - search: the batch targets (search-order-2 to -4, explicit-bat,
//     explicit-cmd, batch-*): 26100's CreateProcessW runs a .bat or .cmd
//     through cmd.exe, minwine's refuses it with 216, EINVAL (D674 item 2,
//     D676 item 5); and search-trailing-dot: 26100's child keeps the
//     trailing dot of "m9cps." in its module path, minwine's loader gives
//     the normalised name (not the CRT's);
//   - pipe-full: minwine's NT layer gives a process at most 4,096 handles
//     (crates/nt-layer handles.rs), so CreatePipe fails with 1450 after
//     about 2,046 pipes, before lowio's 8,192 descriptors fill, and
//     GetProcessHandleCount is absent; twins-_o__pipe and -plain meet the
//     same limit (OS errno 22 from 1450 where r3 has EMFILE 24; the
//     application's errno and _doserrno stay untouched either way);
//   - twins-_o__unloaddll: minwine's FreeLibrary(NULL) is 6, 26100's 126
//     (kernelbase, not the CRT's);
//   - dll: r3's dll-crash (26100's _getdllprocaddr hands ordinal -1 with a
//     NULL name to GetProcAddress as a name pointer and faults; minwine
//     returns NULL, as for every other unmatched pair) and minwine's lines
//     after dll-proc-both, which r3 never reached.
// - MASK:
//   - "-count <n>" above 24 becomes "-count *": the inherited process
//     environment (r3's runner has 161 variables, minwine's base
//     environment about 30);
//   - "gle=<n>" on a failed call ("ret=-1" with a nonzero _doserrno)
//     becomes "gle=*" when n is 6 or the _doserrno: after a failed
//     CreateProcessW 26100's UCRT cleanup leaves 6 for some errors, minwine
//     leaves CreateProcessW's error (D675 item 7, not a contract).
// Beside the probe, the program checks the forms the probe does not call
// (lforms): _spawnl, _spawnle, _spawnlp, _spawnlpe, their wide forms and
// _wspawnvpe, and _execl, _execle, _execlp, _execlpe, _execve, _execvp,
// _execvpe and their wide forms (and _wexecv), each starting this program
// ("--lchild <n> [<marker>]") that exits with n, plus 100 when the envp's
// M9CX is set; an exec form runs in an intermediate child ("--lexec
// <form>"), whose waiter sees 0 (D675 item 5), and its target writes the
// marker file the program then reads.
//
// A difference prints "observe mismatch line=<n> want=<r3's line>
// got=<the child's line>" (n counts the compared lines), at most 20, then
// "m9 crtproc: fail <count>" and exit 1; a child that exits other than 0,
// or an lforms check that fails, is one more difference. Otherwise
// "m9 crtproc: pass" and exit 0.
//
// Native run: gh workflow run m9-inherit-windows.yml --ref master
// -f programs=m9_crtproc -f runner=windows-2025

#define main probe_main
#include "m9_crtproc_probe.c"
#undef main

// ------------------------------------------------------------ r3's lines

// The rows between BEGIN and END are generated; never edit them by hand.
// Regenerate them with (r3's stdout as the input file):
//   sed -e 's/\r$//' -e 's/\\/\\\\/g' -e 's/"/\\"/g' -e 's/^/    "/' -e 's/$/",/'
// (crates/nt-layer's test the_crtproc_case_embeds_r3 checks them).
// BEGIN r3
static const char *const R3[] = {
    "observe probe-start comspec=set path=set pathext=set console=no",
    "observe exports-ucrtbase-_cwait ucrtbase.dll",
    "observe exports-ucrtbase-_execl ucrtbase.dll",
    "observe exports-ucrtbase-_execle ucrtbase.dll",
    "observe exports-ucrtbase-_execlp ucrtbase.dll",
    "observe exports-ucrtbase-_execlpe ucrtbase.dll",
    "observe exports-ucrtbase-_execute_onexit_table ucrtbase.dll",
    "observe exports-ucrtbase-_execv ucrtbase.dll",
    "observe exports-ucrtbase-_execve ucrtbase.dll",
    "observe exports-ucrtbase-_execvp ucrtbase.dll",
    "observe exports-ucrtbase-_execvpe ucrtbase.dll",
    "observe exports-ucrtbase-_getdllprocaddr ucrtbase.dll",
    "observe exports-ucrtbase-_loaddll ucrtbase.dll",
    "observe exports-ucrtbase-_o__cwait ucrtbase.dll",
    "observe exports-ucrtbase-_o__execute_onexit_table ucrtbase.dll",
    "observe exports-ucrtbase-_o__execv ucrtbase.dll",
    "observe exports-ucrtbase-_o__execve ucrtbase.dll",
    "observe exports-ucrtbase-_o__execvp ucrtbase.dll",
    "observe exports-ucrtbase-_o__execvpe ucrtbase.dll",
    "observe exports-ucrtbase-_o__getdllprocaddr ucrtbase.dll",
    "observe exports-ucrtbase-_o__loaddll ucrtbase.dll",
    "observe exports-ucrtbase-_o__pclose ucrtbase.dll",
    "observe exports-ucrtbase-_o__pipe ucrtbase.dll",
    "observe exports-ucrtbase-_o__popen ucrtbase.dll",
    "observe exports-ucrtbase-_o__spawnv ucrtbase.dll",
    "observe exports-ucrtbase-_o__spawnve ucrtbase.dll",
    "observe exports-ucrtbase-_o__spawnvp ucrtbase.dll",
    "observe exports-ucrtbase-_o__spawnvpe ucrtbase.dll",
    "observe exports-ucrtbase-_o__unloaddll ucrtbase.dll",
    "observe exports-ucrtbase-_o__wexecv ucrtbase.dll",
    "observe exports-ucrtbase-_o__wexecve ucrtbase.dll",
    "observe exports-ucrtbase-_o__wexecvp ucrtbase.dll",
    "observe exports-ucrtbase-_o__wexecvpe ucrtbase.dll",
    "observe exports-ucrtbase-_o__wpopen ucrtbase.dll",
    "observe exports-ucrtbase-_o__wspawnv ucrtbase.dll",
    "observe exports-ucrtbase-_o__wspawnve ucrtbase.dll",
    "observe exports-ucrtbase-_o__wspawnvp ucrtbase.dll",
    "observe exports-ucrtbase-_o__wspawnvpe ucrtbase.dll",
    "observe exports-ucrtbase-_o__wsystem ucrtbase.dll",
    "observe exports-ucrtbase-_o_system ucrtbase.dll",
    "observe exports-ucrtbase-_pclose ucrtbase.dll",
    "observe exports-ucrtbase-_pipe ucrtbase.dll",
    "observe exports-ucrtbase-_popen ucrtbase.dll",
    "observe exports-ucrtbase-_spawnl ucrtbase.dll",
    "observe exports-ucrtbase-_spawnle ucrtbase.dll",
    "observe exports-ucrtbase-_spawnlp ucrtbase.dll",
    "observe exports-ucrtbase-_spawnlpe ucrtbase.dll",
    "observe exports-ucrtbase-_spawnv ucrtbase.dll",
    "observe exports-ucrtbase-_spawnve ucrtbase.dll",
    "observe exports-ucrtbase-_spawnvp ucrtbase.dll",
    "observe exports-ucrtbase-_spawnvpe ucrtbase.dll",
    "observe exports-ucrtbase-_unloaddll ucrtbase.dll",
    "observe exports-ucrtbase-_wexecl ucrtbase.dll",
    "observe exports-ucrtbase-_wexecle ucrtbase.dll",
    "observe exports-ucrtbase-_wexeclp ucrtbase.dll",
    "observe exports-ucrtbase-_wexeclpe ucrtbase.dll",
    "observe exports-ucrtbase-_wexecv ucrtbase.dll",
    "observe exports-ucrtbase-_wexecve ucrtbase.dll",
    "observe exports-ucrtbase-_wexecvp ucrtbase.dll",
    "observe exports-ucrtbase-_wexecvpe ucrtbase.dll",
    "observe exports-ucrtbase-_wpopen ucrtbase.dll",
    "observe exports-ucrtbase-_wspawnl ucrtbase.dll",
    "observe exports-ucrtbase-_wspawnle ucrtbase.dll",
    "observe exports-ucrtbase-_wspawnlp ucrtbase.dll",
    "observe exports-ucrtbase-_wspawnlpe ucrtbase.dll",
    "observe exports-ucrtbase-_wspawnv ucrtbase.dll",
    "observe exports-ucrtbase-_wspawnve ucrtbase.dll",
    "observe exports-ucrtbase-_wspawnvp ucrtbase.dll",
    "observe exports-ucrtbase-_wspawnvpe ucrtbase.dll",
    "observe exports-ucrtbase-_wsystem ucrtbase.dll",
    "observe exports-ucrtbase-system ucrtbase.dll",
    "observe exports-ucrtbase-count present=70 absent=0",
    "observe exports-private-l1-1-0-_o__cwait ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__execute_onexit_table ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__execv ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__execve ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__execvp ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__execvpe ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__getdllprocaddr ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__loaddll ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__pclose ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__pipe ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__popen ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__spawnv ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__spawnve ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__spawnvp ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__spawnvpe ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__unloaddll ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__wexecv ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__wexecve ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__wexecvp ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__wexecvpe ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__wpopen ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__wspawnv ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__wspawnve ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__wspawnvp ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__wspawnvpe ucrtbase.dll",
    "observe exports-private-l1-1-0-_o__wsystem ucrtbase.dll",
    "observe exports-private-l1-1-0-_o_system ucrtbase.dll",
    "observe exports-private-l1-1-0-count present=27 absent=0",
    "observe exports-process-l1-1-0-_cwait ucrtbase.dll",
    "observe exports-process-l1-1-0-_execl ucrtbase.dll",
    "observe exports-process-l1-1-0-_execle ucrtbase.dll",
    "observe exports-process-l1-1-0-_execlp ucrtbase.dll",
    "observe exports-process-l1-1-0-_execlpe ucrtbase.dll",
    "observe exports-process-l1-1-0-_execv ucrtbase.dll",
    "observe exports-process-l1-1-0-_execve ucrtbase.dll",
    "observe exports-process-l1-1-0-_execvp ucrtbase.dll",
    "observe exports-process-l1-1-0-_execvpe ucrtbase.dll",
    "observe exports-process-l1-1-0-_loaddll ucrtbase.dll",
    "observe exports-process-l1-1-0-_spawnl ucrtbase.dll",
    "observe exports-process-l1-1-0-_spawnle ucrtbase.dll",
    "observe exports-process-l1-1-0-_spawnlp ucrtbase.dll",
    "observe exports-process-l1-1-0-_spawnlpe ucrtbase.dll",
    "observe exports-process-l1-1-0-_spawnv ucrtbase.dll",
    "observe exports-process-l1-1-0-_spawnve ucrtbase.dll",
    "observe exports-process-l1-1-0-_spawnvp ucrtbase.dll",
    "observe exports-process-l1-1-0-_spawnvpe ucrtbase.dll",
    "observe exports-process-l1-1-0-_unloaddll ucrtbase.dll",
    "observe exports-process-l1-1-0-_wexecl ucrtbase.dll",
    "observe exports-process-l1-1-0-_wexecle ucrtbase.dll",
    "observe exports-process-l1-1-0-_wexeclp ucrtbase.dll",
    "observe exports-process-l1-1-0-_wexeclpe ucrtbase.dll",
    "observe exports-process-l1-1-0-_wexecv ucrtbase.dll",
    "observe exports-process-l1-1-0-_wexecve ucrtbase.dll",
    "observe exports-process-l1-1-0-_wexecvp ucrtbase.dll",
    "observe exports-process-l1-1-0-_wexecvpe ucrtbase.dll",
    "observe exports-process-l1-1-0-_wspawnl ucrtbase.dll",
    "observe exports-process-l1-1-0-_wspawnle ucrtbase.dll",
    "observe exports-process-l1-1-0-_wspawnlp ucrtbase.dll",
    "observe exports-process-l1-1-0-_wspawnlpe ucrtbase.dll",
    "observe exports-process-l1-1-0-_wspawnv ucrtbase.dll",
    "observe exports-process-l1-1-0-_wspawnve ucrtbase.dll",
    "observe exports-process-l1-1-0-_wspawnvp ucrtbase.dll",
    "observe exports-process-l1-1-0-_wspawnvpe ucrtbase.dll",
    "observe exports-process-l1-1-0-count present=35 absent=0",
    "observe exports-runtime-l1-1-0-_execute_onexit_table ucrtbase.dll",
    "observe exports-runtime-l1-1-0-_getdllprocaddr ucrtbase.dll",
    "observe exports-runtime-l1-1-0-_wsystem ucrtbase.dll",
    "observe exports-runtime-l1-1-0-system ucrtbase.dll",
    "observe exports-runtime-l1-1-0-count present=4 absent=0",
    "observe exports-stdio-l1-1-0-_pclose ucrtbase.dll",
    "observe exports-stdio-l1-1-0-_pipe ucrtbase.dll",
    "observe exports-stdio-l1-1-0-_popen ucrtbase.dll",
    "observe exports-stdio-l1-1-0-_wpopen ucrtbase.dll",
    "observe exports-stdio-l1-1-0-count present=4 absent=0",
    "observe argv-v-cmd <self>00200040006100720067007600200061007200670076002d0076002000740077006f00200077006f0072006400730020007400610062000900680065007200650020007100220075006f007400650020006200610063006b005c002200710020006200610063006b005c005c0022007100200074007200610069006c005c002000200078005c0079002000e9007400e900200065006e0064",
    "observe argv-v-cmdtext <self>\\u0020@argv\\u0020argv-v\\u0020two\\u0020words\\u0020tab\\u0009here\\u0020q\\u0022uote\\u0020back\\\\\\u0022q\\u0020back\\\\\\\\\\u0022q\\u0020trail\\\\\\u0020\\u0020x\\\\y\\u0020\\u00e9t\\u00e9\\u0020end",
    "observe argv-v-argc 12",
    "observe argv-v-a0 <self>",
    "observe argv-v-a1 @argv",
    "observe argv-v-a2 argv-v",
    "observe argv-v-a3 two",
    "observe argv-v-a4 words",
    "observe argv-v-a5 tab",
    "observe argv-v-a6 here",
    "observe argv-v-a7 quote\\x20back\\x22q\\x20back\\\\q",
    "observe argv-v-a8 trail\\\\",
    "observe argv-v-a9 x\\\\y",
    "observe argv-v-a10 \\xe9t\\xe9",
    "observe argv-v-a11 end",
    "observe argv-v-wargc 12 cfg=0",
    "observe argv-v-w0 <self>",
    "observe argv-v-w1 @argv",
    "observe argv-v-w2 argv-v",
    "observe argv-v-w3 two",
    "observe argv-v-w4 words",
    "observe argv-v-w5 tab",
    "observe argv-v-w6 here",
    "observe argv-v-w7 quote\\u0020back\\u0022q\\u0020back\\\\q",
    "observe argv-v-w8 trail\\\\",
    "observe argv-v-w9 x\\\\y",
    "observe argv-v-w10 \\u00e9t\\u00e9",
    "observe argv-v-w11 end",
    "observe argv-v ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe argv-v-arg0space-cmd 006d0079002000700072006f006700200040006100720067007600200061007200670076002d0076002d00610072006700300073007000610063006500200078",
    "observe argv-v-arg0space-cmdtext my\\u0020prog\\u0020@argv\\u0020argv-v-arg0space\\u0020x",
    "observe argv-v-arg0space-argc 5",
    "observe argv-v-arg0space-a0 my",
    "observe argv-v-arg0space-a1 prog",
    "observe argv-v-arg0space-a2 @argv",
    "observe argv-v-arg0space-a3 argv-v-arg0space",
    "observe argv-v-arg0space-a4 x",
    "observe argv-v-arg0space-wargc 5 cfg=0",
    "observe argv-v-arg0space-w0 my",
    "observe argv-v-arg0space-w1 prog",
    "observe argv-v-arg0space-w2 @argv",
    "observe argv-v-arg0space-w3 argv-v-arg0space",
    "observe argv-v-arg0space-w4 x",
    "observe argv-v-arg0space ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe argv-v-arg0quoted-cmd 002200710075006f0074006500640030002200200040006100720067007600200061007200670076002d0076002d006100720067003000710075006f00740065006400200078",
    "observe argv-v-arg0quoted-cmdtext \\u0022quoted0\\u0022\\u0020@argv\\u0020argv-v-arg0quoted\\u0020x",
    "observe argv-v-arg0quoted-argc 4",
    "observe argv-v-arg0quoted-a0 quoted0",
    "observe argv-v-arg0quoted-a1 @argv",
    "observe argv-v-arg0quoted-a2 argv-v-arg0quoted",
    "observe argv-v-arg0quoted-a3 x",
    "observe argv-v-arg0quoted-wargc 4 cfg=0",
    "observe argv-v-arg0quoted-w0 quoted0",
    "observe argv-v-arg0quoted-w1 @argv",
    "observe argv-v-arg0quoted-w2 argv-v-arg0quoted",
    "observe argv-v-arg0quoted-w3 x",
    "observe argv-v-arg0quoted ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe argv-v-arg0empty ret=-1 errno=22 dos=0 gle=0 ih=1",
    "observe argv-ve-cmd <self>00200040006100720067007600200061007200670076002d00760065002000740077006f00200077006f0072006400730020007100220075006f007400650020006200610063006b005c005c00220071002000200065006e0064",
    "observe argv-ve-cmdtext <self>\\u0020@argv\\u0020argv-ve\\u0020two\\u0020words\\u0020q\\u0022uote\\u0020back\\\\\\\\\\u0022q\\u0020\\u0020end",
    "observe argv-ve-argc 7",
    "observe argv-ve-a0 <self>",
    "observe argv-ve-a1 @argv",
    "observe argv-ve-a2 argv-ve",
    "observe argv-ve-a3 two",
    "observe argv-ve-a4 words",
    "observe argv-ve-a5 quote\\x20back\\\\q",
    "observe argv-ve-a6 end",
    "observe argv-ve-wargc 7 cfg=0",
    "observe argv-ve-w0 <self>",
    "observe argv-ve-w1 @argv",
    "observe argv-ve-w2 argv-ve",
    "observe argv-ve-w3 two",
    "observe argv-ve-w4 words",
    "observe argv-ve-w5 quote\\u0020back\\\\q",
    "observe argv-ve-w6 end",
    "observe argv-ve ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe argv-l-cmd <self>00200040006100720067007600200061007200670076002d006c002000740077006f00200077006f0072006400730020007100220075006f007400650020002000e900200065006e0064",
    "observe argv-l-cmdtext <self>\\u0020@argv\\u0020argv-l\\u0020two\\u0020words\\u0020q\\u0022uote\\u0020\\u0020\\u00e9\\u0020end",
    "observe argv-l-argc 6",
    "observe argv-l-a0 <self>",
    "observe argv-l-a1 @argv",
    "observe argv-l-a2 argv-l",
    "observe argv-l-a3 two",
    "observe argv-l-a4 words",
    "observe argv-l-a5 quote\\x20\\x20\\xe9\\x20end",
    "observe argv-l-wargc 6 cfg=0",
    "observe argv-l-w0 <self>",
    "observe argv-l-w1 @argv",
    "observe argv-l-w2 argv-l",
    "observe argv-l-w3 two",
    "observe argv-l-w4 words",
    "observe argv-l-w5 quote\\u0020\\u0020\\u00e9\\u0020end",
    "observe argv-l ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe argv-wv-cmd <self>00200040006100720067007600200061007200670076002d00770076002000740077006f00200077006f0072006400730020007400610062000900680065007200650020007100220075006f007400650020006200610063006b005c005c0022007100200074007200610069006c005c0020002000e9007400e900204e2d65870020d83dde0000200065006e0064",
    "observe argv-wv-cmdtext <self>\\u0020@argv\\u0020argv-wv\\u0020two\\u0020words\\u0020tab\\u0009here\\u0020q\\u0022uote\\u0020back\\\\\\\\\\u0022q\\u0020trail\\\\\\u0020\\u0020\\u00e9t\\u00e9\\u0020\\u4e2d\\u6587\\u0020\\ud83d\\ude00\\u0020end",
    "observe argv-wv-argc 13",
    "observe argv-wv-a0 <self>",
    "observe argv-wv-a1 @argv",
    "observe argv-wv-a2 argv-wv",
    "observe argv-wv-a3 two",
    "observe argv-wv-a4 words",
    "observe argv-wv-a5 tab",
    "observe argv-wv-a6 here",
    "observe argv-wv-a7 quote\\x20back\\\\q",
    "observe argv-wv-a8 trail\\\\",
    "observe argv-wv-a9 \\xe9t\\xe9",
    "observe argv-wv-a10 ??",
    "observe argv-wv-a11 ??",
    "observe argv-wv-a12 end",
    "observe argv-wv-wargc 13 cfg=0",
    "observe argv-wv-w0 <self>",
    "observe argv-wv-w1 @argv",
    "observe argv-wv-w2 argv-wv",
    "observe argv-wv-w3 two",
    "observe argv-wv-w4 words",
    "observe argv-wv-w5 tab",
    "observe argv-wv-w6 here",
    "observe argv-wv-w7 quote\\u0020back\\\\q",
    "observe argv-wv-w8 trail\\\\",
    "observe argv-wv-w9 \\u00e9t\\u00e9",
    "observe argv-wv-w10 \\u4e2d\\u6587",
    "observe argv-wv-w11 \\ud83d\\ude00",
    "observe argv-wv-w12 end",
    "observe argv-wv ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe env-parent eqvars=0",
    "observe env-null-var M9P_OS=os-only",
    "observe env-null-var M9P_PUT=put",
    "observe env-null-var M9P_WPUT=\\u00e9\\u4e2d",
    "observe env-null-count 161 sorted=yes",
    "observe env-null ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe env-explicit-var M9P_Z=z",
    "observe env-explicit-var M9P_A=a",
    "observe env-explicit-var m9p_lower=l",
    "observe env-explicit-var M9P_NA=\\u00e9",
    "observe env-explicit-eq =Q: new",
    "observe env-explicit-var M9P_SP=with\\u0020space",
    "observe env-explicit-count 7 sorted=no",
    "observe env-explicit-order M9P_Z,M9P_A,m9p_lower,M9P_NA,=Q:,M9P_SP,SystemRoot",
    "observe env-explicit ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe env-empty-count 1 sorted=yes",
    "observe env-empty-order SystemRoot",
    "observe env-empty ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe env-dup-var M9P_D=1",
    "observe env-dup-var M9P_D=2",
    "observe env-dup-var m9p_d=3",
    "observe env-dup-var M9P_E=e",
    "observe env-dup-count 5 sorted=yes",
    "observe env-dup-order M9P_D,M9P_D,m9p_d,M9P_E,SystemRoot",
    "observe env-dup ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe env-crash code=0xc0000005 after=env-dup",
    "observe modes-parent console=no",
    "observe modes-wait-0x0 ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe modes-wait-0x1 ret=1 errno=0 dos=0 gle=0 ih=0",
    "observe modes-wait-0xff ret=255 errno=0 dos=0 gle=0 ih=0",
    "observe modes-wait-0x100 ret=256 errno=0 dos=0 gle=0 ih=0",
    "observe modes-wait-0x12345678 ret=305419896 errno=0 dos=0 gle=0 ih=0",
    "observe modes-wait-0xc0000005 ret=-1073741819 errno=0 dos=0 gle=0 ih=0",
    "observe modes-nowait ret=process errno=0 ih=0",
    "observe modes-nowait-cwait ret=same termstat=0x7 errno=0 dos=0 ih=0 handle-after=closed",
    "observe modes-cwait-closed termstat=0xffffffff ret=-1 errno=10 dos=6 gle=6 ih=0",
    "observe modes-nowaito ret=process value=nonzero errno=0 ih=0",
    "observe modes-nowaito-cwait ret=same termstat=0x9 errno=0 ih=0",
    "observe modes-cwait-action1 ret=same termstat=0x4 errno=0 ih=0",
    "observe modes-detach ret=0 errno=0 ih=0",
    "observe modes-detach-child-done yes",
    "observe modes-bad-99 ret=-1 errno=22 dos=0 gle=0 ih=1",
    "observe modes-bad-minus1 ret=-1 errno=22 dos=0 gle=0 ih=1",
    "observe modes-bad-5 ret=-1 errno=22 dos=0 gle=0 ih=1",
    "observe modes-cwait-event termstat=0x0 ret=same errno=0 dos=0 gle=6 ih=0 event-after=closed",
    "observe modes-cwait-null termstat=0xffffffff ret=-1 errno=10 dos=6 gle=6 ih=0",
    "observe exec-execv-mid-before direct",
    "observe exec-execv-mid-buffered printf",
    "observe exec-execv-waiter ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe exec-execv-target ran stdout=disk console=no",
    "observe exec-execv-target-done yes",
    "observe exec-overlay-mid-before direct",
    "observe exec-overlay-mid-buffered printf",
    "observe exec-overlay-waiter ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe exec-overlay-target ran stdout=disk console=no",
    "observe exec-overlay-target-done yes",
    "observe exec-missing ret=-1 errno=2 dos=2 gle=2 ih=0",
    "observe exec-null-argv ret=-1 errno=22 dos=0 gle=0 ih=1",
    "observe search-order-0-ran m9cps.com",
    "observe search-order-0 ret=11 errno=0 dos=0 gle=0 ih=0 ran=m9cps.com",
    "observe search-order-1-ran m9cps.exe",
    "observe search-order-1 ret=12 errno=0 dos=0 gle=0 ih=0 ran=m9cps.exe",
    "observe search-order-2 ret=13 errno=0 dos=0 gle=0 ih=0 ran=m9cps.bat",
    "observe search-order-3 ret=14 errno=0 dos=0 gle=0 ih=0 ran=m9cps.cmd",
    "observe search-order-4 ret=-1 errno=2 dos=2 gle=2 ih=0 ran=-",
    "observe search-explicit-exe-ran m9cps.exe",
    "observe search-explicit-exe name=m9cps.exe ret=12 errno=0 dos=0 gle=0 ih=0 ran=m9cps.exe",
    "observe search-explicit-com-ran m9cps.com",
    "observe search-explicit-com name=m9cps.com ret=11 errno=0 dos=0 gle=0 ih=0 ran=m9cps.com",
    "observe search-explicit-m9x-ran m9cps.m9x",
    "observe search-explicit-m9x name=m9cps.m9x ret=15 errno=0 dos=0 gle=0 ih=0 ran=m9cps.m9x",
    "observe search-explicit-bat name=m9cps.bat ret=13 errno=0 dos=0 gle=0 ih=0 ran=m9cps.bat",
    "observe search-explicit-cmd name=m9cps.cmd ret=14 errno=0 dos=0 gle=0 ih=0 ran=m9cps.cmd",
    "observe search-trailing-dot-ran m9cps.",
    "observe search-trailing-dot name=m9cps. ret=99 errno=0 dos=0 gle=0 ih=0 ran=-",
    "observe search-upper-ran m9cps.exe",
    "observe search-upper name=M9CPS.EXE ret=12 errno=0 dos=0 gle=0 ih=0 ran=m9cps.exe",
    "observe search-pathext-original name=m9cpp ret=-1 errno=2 dos=2 gle=2 ih=0 ran=-",
    "observe search-pathext-changed name=m9cpp ret=-1 errno=2 dos=2 gle=2 ih=0 ran=-",
    "observe search-sep-noext-ran m9cpq.exe",
    "observe search-sep-noext name=sub\\\\m9cpq ret=19 errno=0 dos=0 gle=0 ih=0 ran=m9cpq.exe",
    "observe search-sep-exe-ran m9cpq.exe",
    "observe search-sep-exe name=sub\\\\m9cpq.exe ret=19 errno=0 dos=0 gle=0 ih=0 ran=m9cpq.exe",
    "observe search-sep-slash-ran m9cpq.exe",
    "observe search-sep-slash name=sub/m9cpq.exe ret=19 errno=0 dos=0 gle=0 ih=0 ran=m9cpq.exe",
    "observe search-sep-notfound name=nosuch\\\\m9cps.exe ret=-1 errno=2 dos=3 gle=3 ih=0 ran=-",
    "observe search-missing name=m9cp_missing ret=-1 errno=2 dos=2 gle=2 ih=0 ran=-",
    "observe search-dir name=m9cpdir ret=-1 errno=2 dos=2 gle=2 ih=0 ran=-",
    "observe search-dir-and-exe-ran m9cpdirx.exe",
    "observe search-dir-and-exe name=m9cpdirx ret=20 errno=0 dos=0 gle=0 ih=0 ran=m9cpdirx.exe",
    "observe search-cwd-noext-ran m9cpw.exe",
    "observe search-cwd-noext name=m9cpw ret=16 errno=0 dos=0 gle=0 ih=0 ran=m9cpw.exe",
    "observe search-cwd-exe-ran m9cpw.exe",
    "observe search-cwd-exe name=m9cpw.exe ret=16 errno=0 dos=0 gle=0 ih=0 ran=m9cpw.exe",
    "observe search-cwd-dot-ran m9cpw.exe",
    "observe search-cwd-dot name=.\\\\m9cpw ret=16 errno=0 dos=0 gle=0 ih=0 ran=m9cpw.exe",
    "observe search-nopath-exe name=m9cps.exe ret=-1 errno=2 dos=2 gle=2 ih=0 ran=-",
    "observe search-nopath-cwd-ran m9cpw.exe",
    "observe search-nopath-cwd name=m9cpw ret=16 errno=0 dos=0 gle=0 ih=0 ran=m9cpw.exe",
    "observe search-semicolon-path-exe name=m9cps.exe ret=-1 errno=2 dos=2 gle=2 ih=0 ran=-",
    "observe search-v-noext-ran m9cps.com",
    "observe search-v-noext ret=11 errno=0 dos=0 gle=0 ih=0 ran=m9cps.com",
    "observe search-v-pathext-only ret=-1 errno=2 dos=2 gle=2 ih=0",
    "observe search-batch-noext name=m9cpb ret=9 errno=0 dos=0 gle=0 ih=0 ran=-",
    "observe search-batch-bat name=m9cpb.bat ret=9 errno=0 dos=0 gle=0 ih=0 ran=-",
    "observe search-batch-nocomspec name=m9cpb.bat ret=9 errno=0 dos=0 gle=0 ih=0 ran=-",
    "observe search-vpe-envpath-ran m9cps.exe",
    "observe search-vpe-envpath ret=12 errno=0 dos=0 gle=0 ih=0 ran=m9cps.exe",
    "observe search-wide-ran m9cps.com",
    "observe search-wide ret=11 errno=0 dos=0 gle=0 ih=0 ran=m9cps.com",
    "observe errno-notimage ret=-1 errno=22 dos=216 gle=6 ih=0",
    "observe errno-directory ret=-1 errno=13 dos=5 gle=6 ih=0",
    "observe errno-missing ret=-1 errno=2 dos=2 gle=2 ih=0",
    "observe errno-long-32766 ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe errno-long-32767 ret=-1 errno=2 dos=206 gle=6 ih=0",
    "observe errno-long-32768 ret=-1 errno=2 dos=206 gle=6 ih=0",
    "observe errno-null-argv ret=-1 errno=22 dos=0 gle=0 ih=1",
    "observe errno-null-argv0 ret=-1 errno=22 dos=0 gle=0 ih=1",
    "observe errno-null-name ret=-1 errno=22 dos=0 gle=0 ih=1",
    "observe errno-empty-name ret=-1 errno=22 dos=0 gle=0 ih=1",
    "observe fdinherit-parent a=3 b=4 x=5 pipe=6,7 dup=8 dup2-9=0 close-x=0 pipe-source=_pipe",
    "observe fdinherit-parent-fd-0 pipe",
    "observe fdinherit-parent-fd-1 disk",
    "observe fdinherit-parent-fd-2 disk",
    "observe fdinherit-parent-fd-3 disk",
    "observe fdinherit-parent-fd-4 disk",
    "observe fdinherit-parent-fd-5 inv",
    "observe fdinherit-parent-fd-6 pipe",
    "observe fdinherit-parent-fd-7 pipe",
    "observe fdinherit-parent-fd-8 disk",
    "observe fdinherit-parent-fd-9 disk",
    "observe fdinherit-parent-fd-10 inv",
    "observe fdinherit-spawn-prewrite ret=5 errno=0 dos=0 gle=0 ih=0",
    "observe fdinherit-spawn-si cb2=580 lp2=set",
    "observe fdinherit-spawn-table count=64 cb2-for-count=580",
    "observe fdinherit-spawn-entry-0 flag=0x89 handle=same",
    "observe fdinherit-spawn-entry-1 flag=0x81 handle=same",
    "observe fdinherit-spawn-entry-2 flag=0x81 handle=same",
    "observe fdinherit-spawn-entry-3 flag=0xa1 handle=same",
    "observe fdinherit-spawn-entry-4 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-5 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-6 flag=0x09 handle=same",
    "observe fdinherit-spawn-entry-7 flag=0x09 handle=same",
    "observe fdinherit-spawn-entry-8 flag=0xa1 handle=same",
    "observe fdinherit-spawn-entry-9 flag=0xa1 handle=same",
    "observe fdinherit-spawn-entry-10 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-11 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-12 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-13 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-14 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-15 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-16 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-17 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-18 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-19 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-20 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-21 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-22 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-23 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-24 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-25 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-26 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-27 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-28 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-29 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-30 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-31 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-32 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-33 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-34 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-35 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-36 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-37 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-38 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-39 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-40 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-41 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-42 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-43 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-44 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-45 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-46 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-47 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-48 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-49 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-50 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-51 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-52 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-53 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-54 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-55 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-56 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-57 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-58 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-59 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-60 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-61 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-62 flag=0x00 handle=inv",
    "observe fdinherit-spawn-entry-63 flag=0x00 handle=inv",
    "observe fdinherit-spawn-fd-0 pipe handle=same tty=0 mode=0x4000",
    "observe fdinherit-spawn-fd-1 disk handle=same tty=0 mode=0x4000",
    "observe fdinherit-spawn-fd-2 disk handle=same tty=0 mode=0x4000",
    "observe fdinherit-spawn-fd-3 disk handle=same tty=0 mode=0x4000",
    "observe fdinherit-spawn-fd-4 inv",
    "observe fdinherit-spawn-fd-5 inv",
    "observe fdinherit-spawn-fd-6 pipe handle=same tty=0 mode=0x8000",
    "observe fdinherit-spawn-fd-7 pipe handle=same tty=0 mode=0x8000",
    "observe fdinherit-spawn-fd-8 disk handle=same tty=0 mode=0x4000",
    "observe fdinherit-spawn-fd-9 disk handle=same tty=0 mode=0x4000",
    "observe fdinherit-spawn-fd-10 inv",
    "observe fdinherit-spawn-pipe-read peek=data:5 read=5 66726f6d50",
    "observe fdinherit-spawn-pipe-write ret=5 errno=0 dos=0 gle=0 ih=0",
    "observe fdinherit-spawn ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe fdinherit-spawn-parent-read peek=data:5 read=5 66726f6d43",
    "observe fdinherit-createprocess-si cb2=0 lp2=null",
    "observe fdinherit-createprocess-fd-0 pipe handle=same tty=0 mode=0x4000",
    "observe fdinherit-createprocess-fd-1 disk handle=same tty=0 mode=0x4000",
    "observe fdinherit-createprocess-fd-2 disk handle=same tty=0 mode=0x4000",
    "observe fdinherit-createprocess-fd-3 inv",
    "observe fdinherit-createprocess-fd-4 inv",
    "observe fdinherit-createprocess-fd-5 inv",
    "observe fdinherit-createprocess-fd-6 inv",
    "observe fdinherit-createprocess-fd-7 inv",
    "observe fdinherit-createprocess-fd-8 inv",
    "observe fdinherit-createprocess-fd-9 inv",
    "observe fdinherit-createprocess-fd-10 inv",
    "observe fdinherit-createprocess-pipe-read peek=badfd read=-2 -",
    "observe fdinherit-createprocess-pipe-write ret=-1 errno=9 dos=0 gle=0 ih=1",
    "observe fdinherit-createprocess exit=0x0",
    "observe fdinherit-createprocess-parent-peek empty",
    "observe pipe-mode-0 ret=0 errno=0 dos=0 gle=0 ih=0 fds=consecutive inherit=1,1 mode=0x4000,0x4000",
    "observe pipe-mode-binary ret=0 errno=0 dos=0 gle=0 ih=0 fds=consecutive inherit=1,1 mode=0x8000,0x8000",
    "observe pipe-mode-text ret=0 errno=0 dos=0 gle=0 ih=0 fds=consecutive inherit=1,1 mode=0x4000,0x4000",
    "observe pipe-mode-wtext ret=-1 errno=22 dos=0 gle=0 ih=1 fds=-1,-1",
    "observe pipe-mode-u16text ret=-1 errno=22 dos=0 gle=0 ih=1 fds=-1,-1",
    "observe pipe-mode-u8text ret=-1 errno=22 dos=0 gle=0 ih=1 fds=-1,-1",
    "observe pipe-mode-noinherit ret=0 errno=0 dos=0 gle=0 ih=0 fds=consecutive inherit=0,0 mode=0x4000,0x4000",
    "observe pipe-mode-binary-noinherit ret=0 errno=0 dos=0 gle=0 ih=0 fds=consecutive inherit=0,0 mode=0x8000,0x8000",
    "observe pipe-mode-text-noinherit ret=0 errno=0 dos=0 gle=0 ih=0 fds=consecutive inherit=0,0 mode=0x4000,0x4000",
    "observe pipe-mode-wtext-noinherit ret=-1 errno=22 dos=0 gle=0 ih=1 fds=-1,-1",
    "observe pipe-mode-binary-text ret=-1 errno=22 dos=0 gle=0 ih=1 fds=-1,-1",
    "observe pipe-mode-unknown-bit ret=-1 errno=22 dos=0 gle=0 ih=1 fds=-1,-1",
    "observe pipe-mode-rdwr ret=-1 errno=22 dos=0 gle=0 ih=1 fds=-1,-1",
    "observe pipe-size0 ret=0 errno=0 dos=0 gle=0 ih=0 write=1 peek=data:1",
    "observe pipe-null ret=-1 errno=22 dos=0 gle=0 ih=1",
    "observe pipe-text-write ret=6 raw=610d0a620d0d0a63",
    "observe pipe-text-read ret=8 bytes=780a790a7a0d770a",
    "observe pipe-eof-closed peek=eof read=0 errno=0",
    "observe pipe-eof-dup after-original=empty after-dup=eof",
    "observe pipe-eof-child child=closed while-child=empty after-child=eof",
    "observe pipe-full pipes=4094 ret=-1 errno=24 dos=0 gle=0 ih=0 handles-delta=8188 expected=8188",
    "observe pipe-full-free-after 1",
    "observe pipe-full-oneslot ret=-1 errno=24 dos=0 gle=0 ih=0 handles-delta=0",
    "observe pipe-full-after handles-delta=0 counted=yes",
    "observe interp-system-null ret=1 errno=0 dos=0 gle=0 ih=0",
    "observe interp-sys0 ret=-1 errno=12 dos=0 gle=0 ih=0",
    "observe interp-sys3 ret=-1 errno=12 dos=0 gle=0 ih=0",
    "observe interp-sysbig ret=-1 errno=12 dos=0 gle=0 ih=0",
    "observe interp-sysquoted ret=-1 errno=12 dos=0 gle=0 ih=0",
    "observe interp-wsys ret=-1 errno=12 dos=0 gle=0 ih=0",
    "observe interp-popr0-open ret=0 errno=0 dos=0 gle=0 ih=0 stream=ok",
    "observe interp-popr0-read observe interp-popr0-cmd <self>0020002f0063002000400069006e007400650072007000200069006e0074006500720070002d0070006f007000720030002000300020006f00750074002000220061002000620022",
    "observe interp-popr0-read observe interp-popr0-cmdtext <self>\\u0020/c\\u0020@interp\\u0020interp-popr0\\u00200\\u0020out\\u0020\\u0022a\\u0020b\\u0022",
    "observe interp-popr0-read observe interp-popr0-argc 7",
    "observe interp-popr0-read observe interp-popr0-a0 <self>",
    "observe interp-popr0-read observe interp-popr0-a1 /c",
    "observe interp-popr0-read observe interp-popr0-a2 @interp",
    "observe interp-popr0-read observe interp-popr0-a3 interp-popr0",
    "observe interp-popr0-read observe interp-popr0-a4 0",
    "observe interp-popr0-read observe interp-popr0-a5 out",
    "observe interp-popr0-read observe interp-popr0-a6 a\\x20b",
    "observe interp-popr0-read observe interp-popr0-stdin pipe stdout pipe",
    "observe interp-popr0-read observe interp-popr0-out line-1",
    "observe interp-popr0-read observe interp-popr0-out line-2",
    "observe interp-popr0-pclose ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe interp-popr3-open ret=0 errno=0 dos=0 gle=0 ih=0 stream=ok",
    "observe interp-popr3-read observe interp-popr3-cmd <self>0020002f0063002000400069006e007400650072007000200069006e0074006500720070002d0070006f007000720033002000330020006f00750074",
    "observe interp-popr3-read observe interp-popr3-cmdtext <self>\\u0020/c\\u0020@interp\\u0020interp-popr3\\u00203\\u0020out",
    "observe interp-popr3-read observe interp-popr3-argc 6",
    "observe interp-popr3-read observe interp-popr3-a0 <self>",
    "observe interp-popr3-read observe interp-popr3-a1 /c",
    "observe interp-popr3-read observe interp-popr3-a2 @interp",
    "observe interp-popr3-read observe interp-popr3-a3 interp-popr3",
    "observe interp-popr3-read observe interp-popr3-a4 3",
    "observe interp-popr3-read observe interp-popr3-a5 out",
    "observe interp-popr3-read observe interp-popr3-stdin pipe stdout pipe",
    "observe interp-popr3-read observe interp-popr3-out line-1",
    "observe interp-popr3-read observe interp-popr3-out line-2",
    "observe interp-popr3-pclose ret=3 errno=0 dos=0 gle=0 ih=0",
    "observe interp-poprbig-open ret=0 errno=0 dos=0 gle=0 ih=0 stream=ok",
    "observe interp-poprbig-read observe interp-poprbig-cmd <self>0020002f0063002000400069006e007400650072007000200069006e0074006500720070002d0070006f00700072006200690067002000300078003100320033003400350036003700380020006f00750074",
    "observe interp-poprbig-read observe interp-poprbig-cmdtext <self>\\u0020/c\\u0020@interp\\u0020interp-poprbig\\u00200x12345678\\u0020out",
    "observe interp-poprbig-read observe interp-poprbig-argc 6",
    "observe interp-poprbig-read observe interp-poprbig-a0 <self>",
    "observe interp-poprbig-read observe interp-poprbig-a1 /c",
    "observe interp-poprbig-read observe interp-poprbig-a2 @interp",
    "observe interp-poprbig-read observe interp-poprbig-a3 interp-poprbig",
    "observe interp-poprbig-read observe interp-poprbig-a4 0x12345678",
    "observe interp-poprbig-read observe interp-poprbig-a5 out",
    "observe interp-poprbig-read observe interp-poprbig-stdin pipe stdout pipe",
    "observe interp-poprbig-read observe interp-poprbig-out line-1",
    "observe interp-poprbig-read observe interp-poprbig-out line-2",
    "observe interp-poprbig-pclose ret=305419896 errno=0 dos=0 gle=0 ih=0",
    "observe interp-popwbig-open ret=0 errno=0 dos=0 gle=0 ih=0 stream=ok",
    "observe interp-popwbig-cmd <self>0020002f0063002000400069006e007400650072007000200069006e0074006500720070002d0070006f007000770062006900670020003000780031003200330034003500360037003800200069006e",
    "observe interp-popwbig-cmdtext <self>\\u0020/c\\u0020@interp\\u0020interp-popwbig\\u00200x12345678\\u0020in",
    "observe interp-popwbig-argc 6",
    "observe interp-popwbig-a0 <self>",
    "observe interp-popwbig-a1 /c",
    "observe interp-popwbig-a2 @interp",
    "observe interp-popwbig-a3 interp-popwbig",
    "observe interp-popwbig-a4 0x12345678",
    "observe interp-popwbig-a5 in",
    "observe interp-popwbig-stdin pipe stdout disk",
    "observe interp-popwbig-child-got 64617461206c696e6520310d0a64617461206c696e6520320d0a",
    "observe interp-popwbig-pclose ret=305419896 errno=0 dos=0 gle=0 ih=0",
    "observe interp-pclose-fopen ret=-1 errno=9 dos=0 gle=0 ih=0",
    "observe interp-pclose-null ret=-1 errno=22 dos=0 gle=0 ih=1",
    "observe interp-wpopr-open ret=0 errno=0 dos=0 gle=0 ih=0 stream=ok",
    "observe interp-wpopr-read observe interp-wpopr-cmd <self>0020002f0063002000400069006e007400650072007000200069006e0074006500720070002d00770070006f00700072002000300020006f00750074002000e9",
    "observe interp-wpopr-read observe interp-wpopr-cmdtext <self>\\u0020/c\\u0020@interp\\u0020interp-wpopr\\u00200\\u0020out\\u0020\\u00e9",
    "observe interp-wpopr-read observe interp-wpopr-argc 7",
    "observe interp-wpopr-read observe interp-wpopr-a0 <self>",
    "observe interp-wpopr-read observe interp-wpopr-a1 /c",
    "observe interp-wpopr-read observe interp-wpopr-a2 @interp",
    "observe interp-wpopr-read observe interp-wpopr-a3 interp-wpopr",
    "observe interp-wpopr-read observe interp-wpopr-a4 0",
    "observe interp-wpopr-read observe interp-wpopr-a5 out",
    "observe interp-wpopr-read observe interp-wpopr-a6 \\xe9",
    "observe interp-wpopr-read observe interp-wpopr-stdin pipe stdout pipe",
    "observe interp-wpopr-read observe interp-wpopr-out line-1",
    "observe interp-wpopr-read observe interp-wpopr-out line-2",
    "observe interp-wpopr-pclose ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe popen-r-open ret=0 errno=0 dos=0 gle=0 ih=0 stream=ok",
    "observe popen-r-read 610a620a",
    "observe popen-r-pclose ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe popen-w-open ret=0 errno=0 dos=0 gle=0 ih=0 stream=ok",
    "observe popen-w-child-got 610d0a620d0a",
    "observe popen-w-pclose ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe popen-rt-open ret=0 errno=0 dos=0 gle=0 ih=0 stream=ok",
    "observe popen-rt-read 610a620a",
    "observe popen-rt-pclose ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe popen-rb-open ret=0 errno=0 dos=0 gle=0 ih=0 stream=ok",
    "observe popen-rb-read 610d0a620a",
    "observe popen-rb-pclose ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe popen-wt-open ret=0 errno=0 dos=0 gle=0 ih=0 stream=ok",
    "observe popen-wt-child-got 610d0a620d0a",
    "observe popen-wt-pclose ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe popen-wb-open ret=0 errno=0 dos=0 gle=0 ih=0 stream=ok",
    "observe popen-wb-child-got 610a620a",
    "observe popen-wb-pclose ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe popen-rplus-open ret=0 errno=22 dos=0 gle=0 ih=1 stream=ok",
    "observe popen-rplus-read 610a620a",
    "observe popen-rplus-pclose ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe popen-x-open ret=-1 errno=22 dos=0 gle=0 ih=1 stream=null",
    "observe popen-empty-open ret=-1 errno=22 dos=0 gle=0 ih=1 stream=null",
    "observe nocomspec-unset-system-null ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe nocomspec-unset-system-x ret=-1 errno=2 dos=2 gle=2 ih=0",
    "observe nocomspec-unset-system-exit7 ret=-1 errno=2 dos=2 gle=2 ih=0",
    "observe nocomspec-unset-wsystem-x ret=-1 errno=2 dos=2 gle=2 ih=0",
    "observe nocomspec-unset-popen ret=-1 errno=9 dos=0 gle=2 ih=1 stream=null",
    "observe nocomspec-missing-system-null ret=0 errno=2 dos=3 gle=3 ih=0",
    "observe nocomspec-missing-system-x ret=-1 errno=12 dos=2 gle=2 ih=0",
    "observe nocomspec-missing-system-exit7 ret=-1 errno=12 dos=2 gle=2 ih=0",
    "observe nocomspec-missing-wsystem-x ret=-1 errno=12 dos=2 gle=2 ih=0",
    "observe nocomspec-missing-popen ret=-1 errno=9 dos=0 gle=123 ih=1 stream=null",
    "observe dll-load-kernel32 handle=same errno=0 gle=0 ih=0",
    "observe dll-load-missing handle=null errno=0 dos=0 gle=126 ih=0",
    "observe dll-load-null ret=0 errno=0 dos=0 gle=87 ih=0",
    "observe dll-proc-name result=same errno=0 gle=0 ih=0",
    "observe dll-proc-ordinal found=yes result=same errno=0 gle=0 ih=0",
    "observe dll-proc-both result=null errno=0 gle=0 ih=0",
    "observe dll-crash code=0xc0000005 after=dll-proc-both",
    "observe twins-_o__spawnv ret=-1 app-errno=77->77 app-dos=0->0 os-errno=66->2 gle=2 ih=0",
    "observe twins-_o__spawnv-exit 0x0",
    "observe twins-_o__spawnve ret=-1 app-errno=77->77 app-dos=0->0 os-errno=66->2 gle=2 ih=0",
    "observe twins-_o__spawnve-exit 0x0",
    "observe twins-_o__spawnvp ret=-1 app-errno=77->77 app-dos=0->0 os-errno=66->2 gle=2 ih=0",
    "observe twins-_o__spawnvp-exit 0x0",
    "observe twins-_o__spawnvpe ret=-1 app-errno=77->77 app-dos=0->0 os-errno=66->2 gle=2 ih=0",
    "observe twins-_o__spawnvpe-exit 0x0",
    "observe twins-_o__wspawnv ret=-1 app-errno=77->77 app-dos=0->0 os-errno=66->2 gle=2 ih=0",
    "observe twins-_o__wspawnv-exit 0x0",
    "observe twins-_o__wspawnve ret=-1 app-errno=77->77 app-dos=0->0 os-errno=66->2 gle=2 ih=0",
    "observe twins-_o__wspawnve-exit 0x0",
    "observe twins-_o__wspawnvp ret=-1 app-errno=77->77 app-dos=0->0 os-errno=66->2 gle=2 ih=0",
    "observe twins-_o__wspawnvp-exit 0x0",
    "observe twins-_o__wspawnvpe ret=-1 app-errno=77->77 app-dos=0->0 os-errno=66->2 gle=2 ih=0",
    "observe twins-_o__wspawnvpe-exit 0x0",
    "observe twins-_o__execv ret=-1 app-errno=77->77 app-dos=0->0 os-errno=66->2 gle=2 ih=0",
    "observe twins-_o__execv-exit 0x0",
    "observe twins-_o__execve ret=-1 app-errno=77->77 app-dos=0->0 os-errno=66->2 gle=2 ih=0",
    "observe twins-_o__execve-exit 0x0",
    "observe twins-_o__execvp ret=-1 app-errno=77->77 app-dos=0->0 os-errno=66->2 gle=2 ih=0",
    "observe twins-_o__execvp-exit 0x0",
    "observe twins-_o__execvpe ret=-1 app-errno=77->77 app-dos=0->0 os-errno=66->2 gle=2 ih=0",
    "observe twins-_o__execvpe-exit 0x0",
    "observe twins-_o__wexecv ret=-1 app-errno=77->77 app-dos=0->0 os-errno=66->2 gle=2 ih=0",
    "observe twins-_o__wexecv-exit 0x0",
    "observe twins-_o__wexecve ret=-1 app-errno=77->77 app-dos=0->0 os-errno=66->2 gle=2 ih=0",
    "observe twins-_o__wexecve-exit 0x0",
    "observe twins-_o__wexecvp ret=-1 app-errno=77->77 app-dos=0->0 os-errno=66->2 gle=2 ih=0",
    "observe twins-_o__wexecvp-exit 0x0",
    "observe twins-_o__wexecvpe ret=-1 app-errno=77->77 app-dos=0->0 os-errno=66->2 gle=2 ih=0",
    "observe twins-_o__wexecvpe-exit 0x0",
    "observe twins-_o__pipe-setup fulltable=yes",
    "observe twins-_o__pipe ret=-1 app-errno=77->77 app-dos=0->0 os-errno=66->24 gle=0 ih=0",
    "observe twins-_o__pipe-plain ret=-1 app-errno=77->24 ih=0",
    "observe twins-_o__pipe-exit 0x0",
    "observe twins-_o_system ret=7 app-errno=77->77 app-dos=0->0 os-errno=66->66 gle=0 ih=0",
    "observe twins-_o_system-exit 0x0",
    "observe twins-_o__wsystem ret=7 app-errno=77->77 app-dos=0->0 os-errno=66->66 gle=0 ih=0",
    "observe twins-_o__wsystem-exit 0x0",
    "observe twins-_o__popen ret=stream app-errno=77->77 app-dos=0->0 os-errno=66->66 gle=0 ih=0",
    "observe twins-_o__popen-exit 0x0",
    "observe twins-_o__wpopen ret=stream app-errno=77->77 app-dos=0->0 os-errno=66->66 gle=0 ih=0",
    "observe twins-_o__wpopen-exit 0x0",
    "observe twins-_o__loaddll ret=null app-errno=77->77 app-dos=0->0 os-errno=66->66 gle=126 ih=0",
    "observe twins-_o__loaddll-exit 0x0",
    "observe twins-_o__getdllprocaddr ret=null app-errno=77->77 app-dos=0->0 os-errno=66->66 gle=127 ih=0",
    "observe twins-_o__getdllprocaddr-exit 0x0",
    "observe twins-_o__unloaddll ret=126 app-errno=77->77 app-dos=0->0 os-errno=66->66 gle=126 ih=0",
    "observe twins-_o__unloaddll-exit 0x0",
    "observe twins-_o__execute_onexit_table ret=0 app-errno=77->77 app-dos=0->0 os-errno=66->66 gle=0 ih=0 onexit=ran",
    "observe twins-_o__execute_onexit_table-exit 0x0",
    "observe twins-_o__execute_onexit_table:null ret=-1 app-errno=77->77 app-dos=0->0 os-errno=66->66 gle=0 ih=0 onexit=not-run",
    "observe twins-_o__execute_onexit_table:null-exit 0x0",
    "observe twins-_o__cwait ret=-1 app-errno=77->77 app-dos=0->0 os-errno=66->10 gle=6 ih=0 termstat=0xffffffff",
    "observe twins-_o__cwait-exit 0x0",
    "observe twins-_o__pclose ret=-1 app-errno=77->77 app-dos=0->0 os-errno=66->9 gle=0 ih=0",
    "observe twins-_o__pclose-exit 0x0",
    "observe wenv-ascii-exit 0xc0000005",
    "observe wenv-nonascii-exit 0xc0000005",
    "observe wenv-empty-exit 0xc0000005",
    "observe wenv-null-gc-var M9P_OS=os-only",
    "observe wenv-null-gc-var M9P_PUT=put",
    "observe wenv-null-gc-var M9P_WPUT=\\u00e9\\u4e2d",
    "observe wenv-null-gc-count 161 sorted=yes",
    "observe wenv-null ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe wenv-null-exit 0x0",
    "observe wenv-wspawnv-gc-var M9P_OS=os-only",
    "observe wenv-wspawnv-gc-var M9P_PUT=put",
    "observe wenv-wspawnv-gc-var M9P_WPUT=\\u00e9\\u4e2d",
    "observe wenv-wspawnv-gc-count 161 sorted=yes",
    "observe wenv-wspawnv ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe wenv-wspawnv-exit 0x0",
    "observe wenv-wgetenv-ascii-pre wgetenv-path=set",
    "observe wenv-wgetenv-ascii-exit 0xc0000005",
    "observe wenv-wgetenv-nonascii-pre wgetenv-path=set",
    "observe wenv-wgetenv-nonascii-exit 0xc0000005",
    "observe wenv-wgetenv-empty-pre wgetenv-path=set",
    "observe wenv-wgetenv-empty-exit 0xc0000005",
    "observe wenv-wgetenv-null-pre wgetenv-path=set",
    "observe wenv-wgetenv-null-gc-var M9P_OS=os-only",
    "observe wenv-wgetenv-null-gc-var M9P_PUT=put",
    "observe wenv-wgetenv-null-gc-var M9P_WPUT=\\u00e9\\u4e2d",
    "observe wenv-wgetenv-null-gc-count 161 sorted=yes",
    "observe wenv-wgetenv-null ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe wenv-wgetenv-null-exit 0x0",
    "observe wenv-wgetenv-wspawnv-pre wgetenv-path=set",
    "observe wenv-wgetenv-wspawnv-gc-var M9P_OS=os-only",
    "observe wenv-wgetenv-wspawnv-gc-var M9P_PUT=put",
    "observe wenv-wgetenv-wspawnv-gc-var M9P_WPUT=\\u00e9\\u4e2d",
    "observe wenv-wgetenv-wspawnv-gc-count 161 sorted=yes",
    "observe wenv-wgetenv-wspawnv ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe wenv-wgetenv-wspawnv-exit 0x0",
    "observe wenv-wputenv-ascii-pre wputenv=0",
    "observe wenv-wputenv-ascii-exit 0xc0000005",
    "observe wenv-wputenv-nonascii-pre wputenv=0",
    "observe wenv-wputenv-nonascii-exit 0xc0000005",
    "observe wenv-wputenv-empty-pre wputenv=0",
    "observe wenv-wputenv-empty-exit 0xc0000005",
    "observe wenv-wputenv-null-pre wputenv=0",
    "observe wenv-wputenv-null-gc-var M9P_OS=os-only",
    "observe wenv-wputenv-null-gc-var M9P_PRE=pre",
    "observe wenv-wputenv-null-gc-var M9P_PUT=put",
    "observe wenv-wputenv-null-gc-var M9P_WPUT=\\u00e9\\u4e2d",
    "observe wenv-wputenv-null-gc-count 162 sorted=yes",
    "observe wenv-wputenv-null ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe wenv-wputenv-null-exit 0x0",
    "observe wenv-wputenv-wspawnv-pre wputenv=0",
    "observe wenv-wputenv-wspawnv-gc-var M9P_OS=os-only",
    "observe wenv-wputenv-wspawnv-gc-var M9P_PRE=pre",
    "observe wenv-wputenv-wspawnv-gc-var M9P_PUT=put",
    "observe wenv-wputenv-wspawnv-gc-var M9P_WPUT=\\u00e9\\u4e2d",
    "observe wenv-wputenv-wspawnv-gc-count 162 sorted=yes",
    "observe wenv-wputenv-wspawnv ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe wenv-wputenv-wspawnv-exit 0x0",
    "observe wenv-narrow-ascii-gc-var M9P_W=w",
    "observe wenv-narrow-ascii-gc-var M9P_B=b",
    "observe wenv-narrow-ascii-gc-count 3 sorted=no",
    "observe wenv-narrow-ascii-gc-order M9P_W,M9P_B,SystemRoot",
    "observe wenv-narrow-ascii ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe wenv-narrow-ascii-exit 0x0",
    "observe wenv-narrow-nonascii-gc-var M9P_W=\\u00e9",
    "observe wenv-narrow-nonascii-gc-var M9P_B=b",
    "observe wenv-narrow-nonascii-gc-count 3 sorted=no",
    "observe wenv-narrow-nonascii-gc-order M9P_W,M9P_B,SystemRoot",
    "observe wenv-narrow-nonascii ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe wenv-narrow-nonascii-exit 0x0",
    "observe wenv-wgetenv-narrow-ascii-pre wgetenv-path=set",
    "observe wenv-wgetenv-narrow-ascii-exit 0xc0000005",
    "observe sysenv-inherited-before getenv=self os=self",
    "observe sysenv-inherited-system-null ret=1 errno=0 dos=0 gle=0 ih=0",
    "observe sysenv-inherited-sys-cmd <self>0020002f0063002000400069006e007400650072007000200073007900730065006e0076002d0069006e0068006500720069007400650064002d0073007900730020003300200063006d0064",
    "observe sysenv-inherited-sys-cmdtext <self>\\u0020/c\\u0020@interp\\u0020sysenv-inherited-sys\\u00203\\u0020cmd",
    "observe sysenv-inherited-sys-argc 6",
    "observe sysenv-inherited-sys-a0 <self>",
    "observe sysenv-inherited-sys-a1 /c",
    "observe sysenv-inherited-sys-a2 @interp",
    "observe sysenv-inherited-sys-a3 sysenv-inherited-sys",
    "observe sysenv-inherited-sys-a4 3",
    "observe sysenv-inherited-sys-a5 cmd",
    "observe sysenv-inherited-sys-stdin pipe stdout disk",
    "observe sysenv-inherited-system ret=3 errno=0 dos=0 gle=0 ih=0",
    "observe sysenv-inherited-wsys-cmd <self>0020002f0063002000400069006e007400650072007000200073007900730065006e0076002d0069006e0068006500720069007400650064002d00770073007900730020003500200063006d0064",
    "observe sysenv-inherited-wsys-cmdtext <self>\\u0020/c\\u0020@interp\\u0020sysenv-inherited-wsys\\u00205\\u0020cmd",
    "observe sysenv-inherited-wsys-argc 6",
    "observe sysenv-inherited-wsys-a0 <self>",
    "observe sysenv-inherited-wsys-a1 /c",
    "observe sysenv-inherited-wsys-a2 @interp",
    "observe sysenv-inherited-wsys-a3 sysenv-inherited-wsys",
    "observe sysenv-inherited-wsys-a4 5",
    "observe sysenv-inherited-wsys-a5 cmd",
    "observe sysenv-inherited-wsys-stdin pipe stdout disk",
    "observe sysenv-inherited-wsystem ret=5 errno=0 dos=0 gle=0 ih=0",
    "observe sysenv-inherited-after getenv=self wgetenv=self os=self",
    "observe sysenv-inherited-exit 0x0",
    "observe sysenv-wgetenv-inherited-set wgetenv-path=set",
    "observe sysenv-wgetenv-inherited-before getenv=self os=self",
    "observe sysenv-wgetenv-inherited-system-null ret=1 errno=0 dos=0 gle=0 ih=0",
    "observe sysenv-wgetenv-inherited-sys-cmd <self>0020002f0063002000400069006e007400650072007000200073007900730065006e0076002d00770067006500740065006e0076002d0069006e0068006500720069007400650064002d0073007900730020003300200063006d0064",
    "observe sysenv-wgetenv-inherited-sys-cmdtext <self>\\u0020/c\\u0020@interp\\u0020sysenv-wgetenv-inherited-sys\\u00203\\u0020cmd",
    "observe sysenv-wgetenv-inherited-sys-argc 6",
    "observe sysenv-wgetenv-inherited-sys-a0 <self>",
    "observe sysenv-wgetenv-inherited-sys-a1 /c",
    "observe sysenv-wgetenv-inherited-sys-a2 @interp",
    "observe sysenv-wgetenv-inherited-sys-a3 sysenv-wgetenv-inherited-sys",
    "observe sysenv-wgetenv-inherited-sys-a4 3",
    "observe sysenv-wgetenv-inherited-sys-a5 cmd",
    "observe sysenv-wgetenv-inherited-sys-stdin pipe stdout disk",
    "observe sysenv-wgetenv-inherited-system ret=3 errno=0 dos=0 gle=0 ih=0",
    "observe sysenv-wgetenv-inherited-wsys-cmd <self>0020002f0063002000400069006e007400650072007000200073007900730065006e0076002d00770067006500740065006e0076002d0069006e0068006500720069007400650064002d00770073007900730020003500200063006d0064",
    "observe sysenv-wgetenv-inherited-wsys-cmdtext <self>\\u0020/c\\u0020@interp\\u0020sysenv-wgetenv-inherited-wsys\\u00205\\u0020cmd",
    "observe sysenv-wgetenv-inherited-wsys-argc 6",
    "observe sysenv-wgetenv-inherited-wsys-a0 <self>",
    "observe sysenv-wgetenv-inherited-wsys-a1 /c",
    "observe sysenv-wgetenv-inherited-wsys-a2 @interp",
    "observe sysenv-wgetenv-inherited-wsys-a3 sysenv-wgetenv-inherited-wsys",
    "observe sysenv-wgetenv-inherited-wsys-a4 5",
    "observe sysenv-wgetenv-inherited-wsys-a5 cmd",
    "observe sysenv-wgetenv-inherited-wsys-stdin pipe stdout disk",
    "observe sysenv-wgetenv-inherited-wsystem ret=5 errno=0 dos=0 gle=0 ih=0",
    "observe sysenv-wgetenv-inherited-after getenv=self wgetenv=self os=self",
    "observe sysenv-wgetenv-inherited-exit 0x0",
    "observe sysenv-putenv-set ret=0",
    "observe sysenv-putenv-before getenv=self os=self",
    "observe sysenv-putenv-system-null ret=1 errno=0 dos=0 gle=0 ih=0",
    "observe sysenv-putenv-sys-cmd <self>0020002f0063002000400069006e007400650072007000200073007900730065006e0076002d0070007500740065006e0076002d0073007900730020003300200063006d0064",
    "observe sysenv-putenv-sys-cmdtext <self>\\u0020/c\\u0020@interp\\u0020sysenv-putenv-sys\\u00203\\u0020cmd",
    "observe sysenv-putenv-sys-argc 6",
    "observe sysenv-putenv-sys-a0 <self>",
    "observe sysenv-putenv-sys-a1 /c",
    "observe sysenv-putenv-sys-a2 @interp",
    "observe sysenv-putenv-sys-a3 sysenv-putenv-sys",
    "observe sysenv-putenv-sys-a4 3",
    "observe sysenv-putenv-sys-a5 cmd",
    "observe sysenv-putenv-sys-stdin pipe stdout disk",
    "observe sysenv-putenv-system ret=3 errno=0 dos=0 gle=0 ih=0",
    "observe sysenv-putenv-wsys-cmd <self>0020002f0063002000400069006e007400650072007000200073007900730065006e0076002d0070007500740065006e0076002d00770073007900730020003500200063006d0064",
    "observe sysenv-putenv-wsys-cmdtext <self>\\u0020/c\\u0020@interp\\u0020sysenv-putenv-wsys\\u00205\\u0020cmd",
    "observe sysenv-putenv-wsys-argc 6",
    "observe sysenv-putenv-wsys-a0 <self>",
    "observe sysenv-putenv-wsys-a1 /c",
    "observe sysenv-putenv-wsys-a2 @interp",
    "observe sysenv-putenv-wsys-a3 sysenv-putenv-wsys",
    "observe sysenv-putenv-wsys-a4 5",
    "observe sysenv-putenv-wsys-a5 cmd",
    "observe sysenv-putenv-wsys-stdin pipe stdout disk",
    "observe sysenv-putenv-wsystem ret=5 errno=0 dos=0 gle=0 ih=0",
    "observe sysenv-putenv-after getenv=self wgetenv=self os=self",
    "observe sysenv-putenv-exit 0x0",
    "observe sysenv-wputenv-set ret=0",
    "observe sysenv-wputenv-before getenv=self os=self",
    "observe sysenv-wputenv-system-null ret=1 errno=0 dos=0 gle=0 ih=0",
    "observe sysenv-wputenv-sys-cmd <self>0020002f0063002000400069006e007400650072007000200073007900730065006e0076002d00770070007500740065006e0076002d0073007900730020003300200063006d0064",
    "observe sysenv-wputenv-sys-cmdtext <self>\\u0020/c\\u0020@interp\\u0020sysenv-wputenv-sys\\u00203\\u0020cmd",
    "observe sysenv-wputenv-sys-argc 6",
    "observe sysenv-wputenv-sys-a0 <self>",
    "observe sysenv-wputenv-sys-a1 /c",
    "observe sysenv-wputenv-sys-a2 @interp",
    "observe sysenv-wputenv-sys-a3 sysenv-wputenv-sys",
    "observe sysenv-wputenv-sys-a4 3",
    "observe sysenv-wputenv-sys-a5 cmd",
    "observe sysenv-wputenv-sys-stdin pipe stdout disk",
    "observe sysenv-wputenv-system ret=3 errno=0 dos=0 gle=0 ih=0",
    "observe sysenv-wputenv-wsys-cmd <self>0020002f0063002000400069006e007400650072007000200073007900730065006e0076002d00770070007500740065006e0076002d00770073007900730020003500200063006d0064",
    "observe sysenv-wputenv-wsys-cmdtext <self>\\u0020/c\\u0020@interp\\u0020sysenv-wputenv-wsys\\u00205\\u0020cmd",
    "observe sysenv-wputenv-wsys-argc 6",
    "observe sysenv-wputenv-wsys-a0 <self>",
    "observe sysenv-wputenv-wsys-a1 /c",
    "observe sysenv-wputenv-wsys-a2 @interp",
    "observe sysenv-wputenv-wsys-a3 sysenv-wputenv-wsys",
    "observe sysenv-wputenv-wsys-a4 5",
    "observe sysenv-wputenv-wsys-a5 cmd",
    "observe sysenv-wputenv-wsys-stdin pipe stdout disk",
    "observe sysenv-wputenv-wsystem ret=5 errno=0 dos=0 gle=0 ih=0",
    "observe sysenv-wputenv-after getenv=self wgetenv=self os=self",
    "observe sysenv-wputenv-exit 0x0",
    "observe sysenv-setenv-set ret=1",
    "observe sysenv-setenv-before getenv=other os=self",
    "observe sysenv-setenv-system-null ret=1 errno=0 dos=0 gle=0 ih=0",
    "observe sysenv-setenv-system ret=1 errno=0 dos=0 gle=0 ih=0",
    "observe sysenv-setenv-wsys-cmd <self>0020002f0063002000400069006e007400650072007000200073007900730065006e0076002d0073006500740065006e0076002d00770073007900730020003500200063006d0064",
    "observe sysenv-setenv-wsys-cmdtext <self>\\u0020/c\\u0020@interp\\u0020sysenv-setenv-wsys\\u00205\\u0020cmd",
    "observe sysenv-setenv-wsys-argc 6",
    "observe sysenv-setenv-wsys-a0 <self>",
    "observe sysenv-setenv-wsys-a1 /c",
    "observe sysenv-setenv-wsys-a2 @interp",
    "observe sysenv-setenv-wsys-a3 sysenv-setenv-wsys",
    "observe sysenv-setenv-wsys-a4 5",
    "observe sysenv-setenv-wsys-a5 cmd",
    "observe sysenv-setenv-wsys-stdin pipe stdout disk",
    "observe sysenv-setenv-wsystem ret=5 errno=0 dos=0 gle=0 ih=0",
    "observe sysenv-setenv-after getenv=other wgetenv=self os=self",
    "observe sysenv-setenv-exit 0x0",
    "observe osenv-wputenv-before getenv=self os=self",
    "observe osenv-wputenv-o_system-interp ret=1 app-errno=77->77 os-errno=66->66",
    "observe osenv-wputenv-o_system-exit7 ret=7 app-errno=77->77 os-errno=66->66",
    "observe osenv-wputenv-psys-cmd <self>0020002f0063002000400069006e00740065007200700020006f00730065006e0076002d00770070007500740065006e0076002d00700073007900730020003300200063006d0064",
    "observe osenv-wputenv-psys-cmdtext <self>\\u0020/c\\u0020@interp\\u0020osenv-wputenv-psys\\u00203\\u0020cmd",
    "observe osenv-wputenv-psys-argc 6",
    "observe osenv-wputenv-psys-a0 <self>",
    "observe osenv-wputenv-psys-a1 /c",
    "observe osenv-wputenv-psys-a2 @interp",
    "observe osenv-wputenv-psys-a3 osenv-wputenv-psys",
    "observe osenv-wputenv-psys-a4 3",
    "observe osenv-wputenv-psys-a5 cmd",
    "observe osenv-wputenv-psys-stdin pipe stdout disk",
    "observe osenv-wputenv-system-interp ret=3 errno=0 dos=0 gle=0 ih=0",
    "observe child-norole cmd=<self>\\u0020/c\\u0020exit\\u00207",
    "observe osenv-wputenv-system-exit7 ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe osenv-wputenv-after getenv=self wgetenv=self os=self",
    "observe osenv-wputenv-exit 0x0",
    "observe osenv-setenv-before getenv=other os=self",
    "observe osenv-setenv-o_system-interp ret=1 app-errno=77->77 os-errno=66->66",
    "observe osenv-setenv-o_system-exit7 ret=7 app-errno=77->77 os-errno=66->66",
    "observe osenv-setenv-system-interp ret=1 errno=0 dos=0 gle=0 ih=0",
    "observe osenv-setenv-system-exit7 ret=7 errno=0 dos=0 gle=0 ih=0",
    "observe osenv-setenv-after getenv=other wgetenv=self os=self",
    "observe osenv-setenv-exit 0x0",
    "observe osenv-crtonly-before getenv=self os=other",
    "observe osenv-crtonly-o_system-interp ret=1 app-errno=77->77 os-errno=66->66",
    "observe osenv-crtonly-o_system-exit7 ret=7 app-errno=77->77 os-errno=66->66",
    "observe osenv-crtonly-psys-cmd <self>0020002f0063002000400069006e00740065007200700020006f00730065006e0076002d006300720074006f006e006c0079002d00700073007900730020003300200063006d0064",
    "observe osenv-crtonly-psys-cmdtext <self>\\u0020/c\\u0020@interp\\u0020osenv-crtonly-psys\\u00203\\u0020cmd",
    "observe osenv-crtonly-psys-argc 6",
    "observe osenv-crtonly-psys-a0 <self>",
    "observe osenv-crtonly-psys-a1 /c",
    "observe osenv-crtonly-psys-a2 @interp",
    "observe osenv-crtonly-psys-a3 osenv-crtonly-psys",
    "observe osenv-crtonly-psys-a4 3",
    "observe osenv-crtonly-psys-a5 cmd",
    "observe osenv-crtonly-psys-stdin pipe stdout disk",
    "observe osenv-crtonly-system-interp ret=3 errno=0 dos=0 gle=0 ih=0",
    "observe child-norole cmd=<self>\\u0020/c\\u0020exit\\u00207",
    "observe osenv-crtonly-system-exit7 ret=0 errno=0 dos=0 gle=0 ih=0",
    "observe osenv-crtonly-after getenv=self wgetenv=self os=other",
    "observe osenv-crtonly-exit 0x0",
    "observe osenv-getenv-M9P_OSV getenv=put o_getenv=(null) o_wgetenv=put wgetenv=put os=put",
    "observe osenv-getenv-M9P_OSV2 getenv=(null) o_getenv=(null) o_wgetenv=os wgetenv=os os=os",
    "observe osenv-getenv-exit 0x0",
    "observe execflush-exit-before direct file=open",
    "observe execflush-exit-onexit ran",
    "observe execflush-exit-atexit ran",
    "observe execflush-exit-buffered printf",
    "observe execflush-exit-exit 0x3",
    "observe execflush-exit-target-done yes",
    "observe execflush-exit-file size=20 62756666657265642d66696c652d646174610d0a",
    "observe execflush-execv-before direct file=open",
    "observe execflush-execv-buffered printf",
    "observe execflush-execv-exit 0x0",
    "observe execflush-execv-target ran",
    "observe execflush-execv-target-done yes",
    "observe execflush-execv-file size=20 62756666657265642d66696c652d646174610d0a",
    "observe execflush-overlay-before direct file=open",
    "observe execflush-overlay-buffered printf",
    "observe execflush-overlay-exit 0x0",
    "observe execflush-overlay-target ran",
    "observe execflush-overlay-target-done yes",
    "observe execflush-overlay-file size=20 62756666657265642d66696c652d646174610d0a",
    "observe batch-nocomspec-env comspec=unset",
    "observe batch-nocomspec-spawnl ret=1 errno=0 dos=0 gle=0 ih=0",
    "observe batch-nocomspec-createprocess-appname ok=1 exit=0x9",
    "observe batch-nocomspec-createprocess-cmdline ok=1 exit=0x9",
    "observe batch-nocomspec-exit 0x0",
    "observe batch-comspec-env comspec=other",
    "observe batch-comspec-spawnl ret=1 errno=0 dos=0 gle=0 ih=0",
    "observe batch-comspec-createprocess-appname ok=1 exit=0x9",
    "observe batch-comspec-createprocess-cmdline ok=1 exit=0x9",
    "observe batch-comspec-exit 0x0",
    "observe sysroot-w-nosysroot-child-var M9P_A=a",
    "observe sysroot-w-nosysroot-child-var M9P_B=b",
    "observe sysroot-w-nosysroot-child-count 2 sorted=yes",
    "observe sysroot-w-nosysroot-child-order M9P_A,M9P_B",
    "observe sysroot-w-nosysroot-child systemroot=unset",
    "observe sysroot-w-nosysroot-exit 0x0",
    "observe sysroot-w-sysroot-child-var M9P_A=a",
    "observe sysroot-w-sysroot-child-count 2 sorted=yes",
    "observe sysroot-w-sysroot-child-order M9P_A,SYSTEMROOT",
    "observe sysroot-w-sysroot-child systemroot=given",
    "observe sysroot-w-sysroot-exit 0x0",
    "observe sysroot-w-empty-child-count 0 sorted=yes",
    "observe sysroot-w-empty-child-order -",
    "observe sysroot-w-empty-child systemroot=unset",
    "observe sysroot-w-empty-exit 0x0",
    "observe sysroot-a-nosysroot-child-var M9P_A=a",
    "observe sysroot-a-nosysroot-child-var M9P_B=b",
    "observe sysroot-a-nosysroot-child-count 2 sorted=yes",
    "observe sysroot-a-nosysroot-child-order M9P_A,M9P_B",
    "observe sysroot-a-nosysroot-child systemroot=unset",
    "observe sysroot-a-nosysroot-exit 0x0",
    "observe sysroot-a-sysroot-child-var M9P_A=a",
    "observe sysroot-a-sysroot-child-count 2 sorted=yes",
    "observe sysroot-a-sysroot-child-order M9P_A,SYSTEMROOT",
    "observe sysroot-a-sysroot-child systemroot=given",
    "observe sysroot-a-sysroot-exit 0x0",
    "observe sysroot-a-empty-child-count 0 sorted=yes",
    "observe sysroot-a-empty-child-order -",
    "observe sysroot-a-empty-child systemroot=unset",
    "observe sysroot-a-empty-exit 0x0",
    "observe probe-done scratch-removed=yes",
};
// END r3

// ------------------------------------------------------------ the rules

static const char *const COMPARED[] = {"exports", "argv",      "env",  "modes", "exec",  "search",   "errno",
                                       "fdinherit", "pipe",    "dll",  "twins", "wenv",  "execflush"};

static const char *const SLICE4[] = {"system",    "_wsystem",   "_popen",    "_wpopen",    "_pclose",
                                     "_o_system", "_o__wsystem", "_o__popen", "_o__wpopen", "_o__pclose"};

static const char *const WENV_FAULTS[] = {"ascii",          "nonascii",         "empty",
                                          "wgetenv-ascii",  "wgetenv-nonascii", "wgetenv-empty",
                                          "wputenv-ascii",  "wputenv-nonascii", "wputenv-empty",
                                          "wgetenv-narrow-ascii"};

static int in_list(const char *s, size_t n, const char *const *list, size_t count) {
    for (size_t i = 0; i < count; i++)
        if (strlen(list[i]) == n && !strncmp(s, list[i], n))
            return 1;
    return 0;
}
#define IN_LIST(s, n, list) in_list(s, n, list, sizeof list / sizeof list[0])

static int starts(const char *s, const char *p) {
    return !strncmp(s, p, strlen(p));
}

/// The line's key (its second word) into k; 0 if it is not an observe line.
static int key_of(const char *line, char *k, size_t cap) {
    if (!starts(line, "observe "))
        return 0;
    const char *b = line + 8;
    size_t n = strcspn(b, " ");
    if (n >= cap)
        n = cap - 1;
    memcpy(k, b, n);
    k[n] = 0;
    return 1;
}

/// The wenv case a wenv key belongs to ("wenv-<case>[-gc-...|-exit|-pre]").
static void wenv_case(const char *k, char *c, size_t cap, int *is_pre) {
    const char *rest = k + 5;
    size_t n = strlen(rest);
    const char *gc = strstr(rest, "-gc-");
    *is_pre = 0;
    if (gc)
        n = (size_t)(gc - rest);
    else if (n > 5 && !strcmp(rest + n - 5, "-exit"))
        n -= 5;
    else if (n > 4 && !strcmp(rest + n - 4, "-pre")) {
        n -= 4;
        *is_pre = 1;
    }
    if (n >= cap)
        n = cap - 1;
    memcpy(c, rest, n);
    c[n] = 0;
}

/// Whether a line takes part in the comparison (the SKIP rules).
static int compared(const char *line) {
    char k[256];
    if (!key_of(line, k, sizeof k))
        return 0;
    size_t fl = strcspn(k, "-");
    if (!in_list(k, fl, COMPARED, sizeof COMPARED / sizeof COMPARED[0]))
        return 0;
    if (starts(k, "exports-")) {
        const char *last = strrchr(k, '-') + 1;
        if (IN_LIST(last, strlen(last), SLICE4))
            return 0;
        if (!strcmp(last, "count") && (starts(k, "exports-ucrtbase-") || starts(k, "exports-private-") ||
                                       starts(k, "exports-runtime-") || starts(k, "exports-stdio-")))
            return 0;
    }
    if (starts(k, "twins-")) {
        const char *name = k + 6;
        size_t n = strlen(name);
        if (n > 5 && !strcmp(name + n - 5, "-exit"))
            n -= 5;
        if (in_list(name, n, SLICE4, sizeof SLICE4 / sizeof SLICE4[0]))
            return 0;
        if (starts(name, "_o__pipe") && !starts(name, "_o__pipe-setup") && !starts(name, "_o__pipe-exit"))
            return 0;
        if (n == 13 && !strncmp(name, "_o__unloaddll", 13) && name[n] == 0)
            return 0;
    }
    if (!strcmp(k, "env-crash") || starts(k, "env-wide") || starts(k, "env-noeq"))
        return 0;
    if (starts(k, "wenv-")) {
        char c[96];
        int pre;
        wenv_case(k, c, sizeof c, &pre);
        if (!pre && IN_LIST(c, strlen(c), WENV_FAULTS))
            return 0;
        const char *v = line + 8 + strlen(k) + 1;
        if (strstr(k, "-gc-var") && (starts(v, "M9P_OS=") || starts(v, "M9P_PUT=") || starts(v, "M9P_WPUT=")))
            return 0;
    }
    if (starts(k, "search-order-2") || starts(k, "search-order-3") || starts(k, "search-order-4") ||
        starts(k, "search-explicit-bat") || starts(k, "search-explicit-cmd") || starts(k, "search-batch-") ||
        starts(k, "search-trailing-dot"))
        return 0;
    if (starts(k, "pipe-full"))
        return 0;
    if (!strcmp(k, "dll-crash") || starts(k, "dll-proc-neither") || starts(k, "dll-proc-missing") ||
        starts(k, "dll-proc-badhandle") || starts(k, "dll-unload-"))
        return 0;
    return 1;
}

/// The MASK rules, into out.
static void masked(const char *line, char *out, size_t cap) {
    snprintf(out, cap, "%s", line);
    char *c = strstr(out, "-count ");
    char *sp = strchr(out + 8, ' ');
    if (c && sp && c + 6 == sp && atoi(c + 7) > 24) {
        char *end = c + 7 + strspn(c + 7, "0123456789");
        char tail[512];
        snprintf(tail, sizeof tail, "%s", end);
        snprintf(c + 7, cap - (size_t)(c + 7 - out), "*%s", tail);
    }
    char *d = strstr(out, " dos=");
    char *g = strstr(out, " gle=");
    if (strstr(out, " ret=-1 ") && d && g) {
        unsigned long dv = strtoul(d + 5, NULL, 10), gv = strtoul(g + 5, NULL, 10);
        if (dv != 0 && (gv == 6 || gv == dv)) {
            char *end = g + 5 + strspn(g + 5, "0123456789");
            char tail[512];
            snprintf(tail, sizeof tail, "%s", end);
            snprintf(g + 5, cap - (size_t)(g + 5 - out), "*%s", tail);
        }
    }
}

// ------------------------------------------------------------ the child's lines

static char *read_all(const WCHAR *path, size_t *n) {
    HANDLE f = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE)
        return NULL;
    DWORD size = GetFileSize(f, NULL), got = 0;
    char *b = (char *)malloc((size_t)size + 1);
    if (b && !ReadFile(f, b, size, &got, NULL))
        got = 0;
    CloseHandle(f);
    if (b)
        b[got] = 0;
    *n = got;
    return b;
}

/// Split b into lines (without CR LF) in place; returns the count.
static size_t split_lines(char *b, char **lines, size_t cap) {
    size_t n = 0;
    char *p = b;
    while (*p && n < cap) {
        char *e = strchr(p, '\n');
        if (e)
            *e = 0;
        size_t l = strlen(p);
        if (l && p[l - 1] == '\r')
            p[l - 1] = 0;
        lines[n++] = p;
        if (!e)
            break;
        p = e + 1;
    }
    return n;
}

static int failures;

static void say(const char *fmt, ...) {
    char b[2048];
    va_list ap;
    va_start(ap, fmt);
    int n = vsnprintf(b, sizeof b - 2, fmt, ap);
    va_end(ap);
    if (n < 0)
        return;
    if (n > (int)sizeof b - 3)
        n = (int)sizeof b - 3;
    b[n++] = '\n';
    DWORD w;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), b, (DWORD)n, &w, NULL);
}

/// Run the probe as a child and return its stdout (NULL on failure).
static char *run_probe(size_t *n) {
    WCHAR self[MAX_PATH], dir[MAX_PATH], outp[MAX_PATH], errp[MAX_PATH], cmd[MAX_PATH + 16];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    wcscpy(dir, self);
    WCHAR *slash = wcsrchr(dir, L'\\');
    if (slash)
        slash[1] = 0;
    swprintf(outp, MAX_PATH, L"%lsm9_crtproc.out", dir);
    swprintf(errp, MAX_PATH, L"%lsm9_crtproc.err", dir);
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE out = CreateFileW(outp, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, &sa, CREATE_ALWAYS, 0, NULL);
    HANDLE err = CreateFileW(errp, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, &sa, CREATE_ALWAYS, 0, NULL);
    HANDLE in_r, in_w;
    if (out == INVALID_HANDLE_VALUE || err == INVALID_HANDLE_VALUE || !CreatePipe(&in_r, &in_w, &sa, 0)) {
        say("observe setup-failed %lu", (unsigned long)GetLastError());
        return NULL;
    }
    SetHandleInformation(in_w, HANDLE_FLAG_INHERIT, 0);
    STARTUPINFOW si = {sizeof si};
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = in_r;
    si.hStdOutput = out;
    si.hStdError = err;
    PROCESS_INFORMATION pi;
    swprintf(cmd, MAX_PATH + 16, L"\"%ls\" --probe", self);
    if (!CreateProcessW(self, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
        say("observe start-failed %lu", (unsigned long)GetLastError());
        return NULL;
    }
    CloseHandle(pi.hThread);
    CloseHandle(in_r);
    CloseHandle(out);
    CloseHandle(err);
    DWORD w = WaitForSingleObject(pi.hProcess, 290000), code = 0;
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hProcess);
    CloseHandle(in_w);
    if (w != WAIT_OBJECT_0 || code != 0) {
        say("observe probe-exit wait=%lu code=0x%lx", (unsigned long)w, (unsigned long)code);
        failures++;
    }
    char *b = read_all(outp, n);
    DeleteFileW(outp);
    DeleteFileW(errp);
    return b;
}

// ------------------------------------------------------------ lforms

static WCHAR lself[MAX_PATH], lq[MAX_PATH + 2];
static char lselfa[MAX_PATH * 2], lqa[MAX_PATH * 2 + 2];

/// The marker file of an exec form: its path, and (q) as an argument,
/// quoted, since the spawn joins arguments unquoted (D675 item 2).
static void lmarker(char *a, char *q, WCHAR *wq, const char *form) {
    char b[MAX_PATH * 2];
    snprintf(b, sizeof b, "%s.%s.mark", lselfa, form);
    if (a)
        strcpy(a, b);
    if (q)
        snprintf(q, MAX_PATH * 2 + 2, "\"%s\"", b);
    if (wq) {
        char t[MAX_PATH * 2 + 2];
        snprintf(t, sizeof t, "\"%s\"", b);
        MultiByteToWideChar(CP_ACP, 0, t, -1, wq, MAX_PATH * 2 + 2);
    }
}

static int role_lchild(int argc, char **argv) {
    int code = argc > 2 ? atoi(argv[2]) : 0;
    if (getenv("M9CX"))
        code += 100;
    if (argc > 3) {
        FILE *f = fopen(argv[3], "w");
        if (f) {
            fprintf(f, "code=%d", code);
            fclose(f);
        }
    }
    return code;
}

static int role_lexec(const char *form) {
    char mark[MAX_PATH * 2 + 2];
    WCHAR wmark[MAX_PATH * 2 + 2];
    lmarker(NULL, mark, wmark, form);
    const char *e[] = {"M9CX=1", NULL};
    const wchar_t *we[] = {L"M9CX=1", NULL};
    if (!strcmp(form, "execl"))
        _execl(lselfa, lqa, "--lchild", "21", mark, NULL);
    else if (!strcmp(form, "execle"))
        _execle(lselfa, lqa, "--lchild", "22", mark, NULL, e);
    else if (!strcmp(form, "execlp"))
        _execlp(lselfa, lqa, "--lchild", "23", mark, NULL);
    else if (!strcmp(form, "execlpe"))
        _execlpe(lselfa, lqa, "--lchild", "24", mark, NULL, e);
    else if (!strcmp(form, "wexecl"))
        _wexecl(lself, lq, L"--lchild", L"25", wmark, NULL);
    else if (!strcmp(form, "wexecle"))
        _wexecle(lself, lq, L"--lchild", L"26", wmark, NULL, we);
    else if (!strcmp(form, "wexeclp"))
        _wexeclp(lself, lq, L"--lchild", L"27", wmark, NULL);
    else if (!strcmp(form, "wexeclpe"))
        _wexeclpe(lself, lq, L"--lchild", L"28", wmark, NULL, we);
    const char *a[] = {lqa, "--lchild", "31", mark, NULL};
    const wchar_t *wa[] = {lq, L"--lchild", L"35", wmark, NULL};
    if (!strcmp(form, "execve"))
        _execve(lselfa, a, e);
    else if (!strcmp(form, "execvp"))
        _execvp(lselfa, a);
    else if (!strcmp(form, "execvpe"))
        _execvpe(lselfa, a, e);
    else if (!strcmp(form, "wexecv"))
        _wexecv(lself, wa);
    else if (!strcmp(form, "wexecve"))
        _wexecve(lself, wa, we);
    else if (!strcmp(form, "wexecvp"))
        _wexecvp(lself, wa);
    else if (!strcmp(form, "wexecvpe"))
        _wexecvpe(lself, wa, we);
    return 0x7e;
}

static void lcheck(const char *form, intptr_t got, intptr_t want) {
    int ok = got == want;
    say("observe lforms-%s ret=%lld want=%lld %s", form, (long long)got, (long long)want, ok ? "ok" : "bad");
    failures += !ok;
}

static void lforms(void) {
    const char *e[] = {"M9CX=1", NULL};
    const wchar_t *we[] = {L"M9CX=1", NULL};
    lcheck("spawnl", _spawnl(_P_WAIT, lselfa, lqa, "--lchild", "1", NULL), 1);
    lcheck("spawnle", _spawnle(_P_WAIT, lselfa, lqa, "--lchild", "2", NULL, e), 102);
    lcheck("spawnlp", _spawnlp(_P_WAIT, lselfa, lqa, "--lchild", "3", NULL), 3);
    lcheck("spawnlpe", _spawnlpe(_P_WAIT, lselfa, lqa, "--lchild", "4", NULL, e), 104);
    lcheck("wspawnl", _wspawnl(_P_WAIT, lself, lq, L"--lchild", L"5", NULL), 5);
    lcheck("wspawnle", _wspawnle(_P_WAIT, lself, lq, L"--lchild", L"6", NULL, we), 106);
    lcheck("wspawnlp", _wspawnlp(_P_WAIT, lself, lq, L"--lchild", L"7", NULL), 7);
    lcheck("wspawnlpe", _wspawnlpe(_P_WAIT, lself, lq, L"--lchild", L"8", NULL, we), 108);
    // a list longer than the registers (slots past the home area)
    lcheck("spawnl-long", _spawnl(_P_WAIT, lselfa, lqa, "--lchild", "9", "x", "y", "z", "w", NULL), 9);
    // the v forms the probe does not call
    const wchar_t *wa[] = {lq, L"--lchild", L"10", NULL};
    lcheck("wspawnvpe", _wspawnvpe(_P_WAIT, lself, wa, we), 110);
    static const char *const forms[] = {"execl",   "execle",  "execlp",  "execlpe", "wexecl",  "wexecle",
                                        "wexeclp", "wexeclpe", "execve", "execvp",  "execvpe", "wexecv",
                                        "wexecve", "wexecvp", "wexecvpe"};
    static const int want[] = {21, 122, 23, 124, 25, 126, 27, 128, 131, 31, 131, 35, 135, 35, 135};
    for (int i = 0; i < (int)(sizeof forms / sizeof forms[0]); i++) {
        char mark[MAX_PATH * 2];
        lmarker(mark, NULL, NULL, forms[i]);
        DeleteFileA(mark);
        intptr_t r = _spawnl(_P_WAIT, lselfa, lqa, "--lexec", forms[i], NULL);
        char key[32];
        snprintf(key, sizeof key, "%s-waiter", forms[i]);
        lcheck(key, r, 0);
        // the target ends after the intermediate: wait for its marker
        int code = -1;
        for (int t = 0; t < 200 && code < 0; t++) {
            FILE *f = fopen(mark, "r");
            if (f) {
                if (fscanf(f, "code=%d", &code) != 1)
                    code = -1;
                fclose(f);
            }
            if (code < 0)
                Sleep(50);
        }
        DeleteFileA(mark);
        snprintf(key, sizeof key, "%s-target", forms[i]);
        lcheck(key, code, want[i]);
    }
}

// ------------------------------------------------------------ main

#define MAXLINES 4096

/// An exec family's waiter line and its target's "ran" line come from two
/// processes, the target outliving the waiter: native case run r1
/// (47091178559) printed them in the other order from r2 and r3. Put each
/// such pair in r3's order (the waiter first) before comparing.
static void order_exec(char **got, size_t ng) {
    for (size_t k = 0; k + 1 < ng; k++) {
        const char *t = strstr(got[k], "-target ran");
        const char *w = strstr(got[k + 1], "-waiter ret=");
        if (!starts(got[k], "observe exec-") || !t || !w)
            continue;
        size_t pt = (size_t)(t - got[k]), pw = (size_t)(w - got[k + 1]);
        if (pt == pw && !strncmp(got[k], got[k + 1], pt)) {
            char *x = got[k];
            got[k] = got[k + 1];
            got[k + 1] = x;
            k++;
        }
    }
}

int main(int argc, char **argv) {
    GetModuleFileNameW(NULL, lself, MAX_PATH);
    WideCharToMultiByte(CP_ACP, 0, lself, -1, lselfa, sizeof lselfa, NULL, NULL);
    swprintf(lq, MAX_PATH + 2, L"\"%ls\"", lself);
    snprintf(lqa, sizeof lqa, "\"%s\"", lselfa);
    if (argc > 1 && !strcmp(argv[1], "--lchild"))
        return role_lchild(argc, argv);
    if (argc > 2 && !strcmp(argv[1], "--lexec"))
        return role_lexec(argv[2]);
    if (argc > 1 || GetEnvironmentVariableW(L"M9CP_ROOT", NULL, 0) || wcsstr(GetCommandLineW(), L"@interp"))
        return probe_main(argc, argv);
    size_t n = 0;
    char *b = run_probe(&n);
    static char *got[MAXLINES];
    size_t ng = b ? split_lines(b, got, MAXLINES) : 0;
    order_exec(got, ng);
    size_t nw = sizeof R3 / sizeof R3[0];
    size_t i = 0, j = 0, line = 0;
    int shown = 0;
    static char a[2048], c[2048];
    for (;;) {
        while (i < nw && !compared(R3[i]))
            i++;
        while (j < ng && !compared(got[j])) {
            if (starts(got[j], "observe wenvdrive-"))
                say("%s", got[j]);
            j++;
        }
        if (i >= nw && j >= ng)
            break;
        line++;
        if (i < nw)
            masked(R3[i], a, sizeof a);
        else
            snprintf(a, sizeof a, "-");
        if (j < ng)
            masked(got[j], c, sizeof c);
        else
            snprintf(c, sizeof c, "-");
        if (strcmp(a, c)) {
            failures++;
            if (shown++ < 20)
                say("observe mismatch line=%zu want=%s got=%s", line, a, c);
        }
        if (i < nw)
            i++;
        if (j < ng)
            j++;
    }
    say("observe compared lines=%zu", line);
    // 26100's UCRT faults building an explicit envp block in a process with
    // no drive variables (D676 item 1; native case run r1 ended here in
    // _spawnle). A process started from cmd.exe has them: set one first.
    {
        WCHAR dir[MAX_PATH];
        GetCurrentDirectoryW(MAX_PATH, dir);
        WCHAR name[4] = {L'=', dir[0], L':', 0};
        SetEnvironmentVariableW(name, dir);
    }
    lforms();
    if (failures) {
        say("m9 crtproc: fail %d", failures);
        return 1;
    }
    say("m9 crtproc: pass");
    return 0;
}
