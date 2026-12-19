// level: crt
//
// M11, D988 to D991: NtCreateUserProcess (with a DLL as the image),
// ProcessInstrumentationCallback, NtGetNextThread and NtReadVirtualMemory,
// checked against native run 50495258775 of m11_pspc_ntcalls_probe (Windows
// 26100, docs/m11-evidence/pspc-ntcalls/run-50495258775/). Runs
// m11_pspc_ntcalls_probe.exe (beside this program, with m11_mapdll_lib.dll)
// with its output in a pipe and compares it line by line with the run's
// stdout. One line is checked by rule ("*" below):
//   - cup.dll.version.child: Windows' child on System32 version.dll was
//     still running after 5 s, its initial thread ended with 0x1 (its
//     DllMain's TRUE); the sibling DLL's child exited 0x1. Why version.dll's
//     process outlives its thread is not observed (inferred: the loader's
//     worker threads). minwine's process ends with its last thread, so
//     "exited 0x00000001" is accepted too, a difference recorded in D991.
//
// Self-checking: prints "<line> ok" or "<line> FAIL (Windows <line>)" for
// each line and exits with the number of failures. The probe prints no
// address, handle or pointer value.
#include <windows.h>
#include <stdio.h>
#include <string.h>

// docs/m11-evidence/pspc-ntcalls/run-50495258775/m11_pspc_ntcalls_probe-stdout.txt
static const char *const WINDOWS[] = {
    "export.NtCreateUserProcess: yes",
    "export.RtlCreateProcessParametersEx: yes",
    "export.NtSetInformationProcess: yes",
    "export.NtGetNextThread: yes",
    "export.NtReadVirtualMemory: yes",
    "cup.dll.version.status: 0x00000000",
    "cup.dll.version.state: 6 success",
    "cup.dll.version.output_flags: 0x00000000",
    "cup.dll.version.process_handle: set",
    "cup.dll.version.thread_handle: set",
    "*version_child",
    "cup.dll.version.thread_exit: 0x00000001",
    "cup.dll.version.exit: 0x00000000",
    "cup.dll.sibling.status: 0x00000000",
    "cup.dll.sibling.state: 6 success",
    "cup.dll.sibling.output_flags: 0x00000000",
    "cup.dll.sibling.process_handle: set",
    "cup.dll.sibling.thread_handle: set",
    "cup.dll.sibling.child: exited 0x00000001",
    "cup.dll.sibling.thread_exit: 0x00000001",
    "cup.dll.sibling.exit: 0x00000000",
    "cup.exe.status: 0x00000000",
    "cup.exe.state: 6 success",
    "cup.exe.output_flags: 0x00000000",
    "cup.exe.process_handle: set",
    "cup.exe.thread_handle: set",
    "cup.exe.child: exited 0x00000042",
    "cup.exe.thread_exit: 0x00000042",
    "cup.exe.exit: 0x00000000",
    "cup.bad.null_info.status: 0xC0000005",
    "cup.bad.null_info.process_handle: null",
    "cup.bad.null_info.thread_handle: null",
    "cup.bad.info_size.status: 0xC000000D",
    "cup.bad.info_size.state: 0 initial",
    "cup.bad.info_size.process_handle: null",
    "cup.bad.info_size.thread_handle: null",
    "cup.bad.no_image_attr.status: 0xC000000D",
    "cup.bad.no_image_attr.state: 0 initial",
    "cup.bad.no_image_attr.process_handle: null",
    "cup.bad.no_image_attr.thread_handle: null",
    "cup.bad.denormalized.status: 0xC000000D",
    "cup.bad.denormalized.state: 0 initial",
    "cup.bad.denormalized.process_handle: null",
    "cup.bad.denormalized.thread_handle: null",
    "cup.exe.denormalized.status: 0xC000000D",
    "cup.exe.denormalized.state: 0 initial",
    "cup.exe.denormalized.process_handle: null",
    "cup.exe.denormalized.thread_handle: null",
    "cup.bad.exit: 0x00000000",
    "icb.set8: 0x00000000",
    "icb.set8.ran_on_10_calls: yes, at least 10",
    "icb.set16: 0x00000000",
    "icb.set16.ran_on_10_calls: yes, at least 10",
    "icb.set_len4: 0x80000002",
    "icb.query8: 0xC0000003",
    "icb.query16: 0xC0000003",
    "icb.clear8: 0x00000000",
    "icb.after_clear.ran_on_10_calls: no",
    "icb.thread_handle: 0xC0000024",
    "icb.null_buffer: 0xC0000005",
    "icb.exit: 0x00000000",
    "gnt.forward.first: main",
    "gnt.forward.end: 0x8000001A",
    "gnt.forward.count_at_least_2: yes",
    "gnt.forward.main_seen: yes",
    "gnt.forward.second_seen: yes",
    "gnt.forward.main_before_second: yes",
    "gnt.reverse.end: 0xC000000D",
    "gnt.reverse.count_at_least_2: no",
    "gnt.reverse.main_seen: no",
    "gnt.reverse.second_seen: no",
    "gnt.flags2: 0xC000000D",
    "gnt.thread_as_process: 0xC0000024",
    "gnt.null_out: 0xC0000005",
    "gnt.access0: 0x8000001A",
    "gnt.access0.handle: null",
    "gnt.inherit_attr: 0x00000000",
    "gnt.pseudo_thread_as_start: 0x00000000",
    "gnt.exit: 0x00000000",
    "rvm.image.status: 0x00000000",
    "rvm.image.read_is_4096: yes",
    "rvm.image.bytes_match: yes",
    "rvm.into_reserved.status: 0x8000000D",
    "rvm.into_reserved.read: 0x0",
    "rvm.into_reserved.first_page_copied: no",
    "rvm.reserved.status: 0x8000000D",
    "rvm.reserved.read: 0x0",
    "rvm.straddle.status: 0x8000000D",
    "rvm.straddle.read: 0x0",
    "rvm.null_read_count: 0x00000000",
    "rvm.address0.status: 0x8000000D",
    "rvm.address0.read: 0x0",
    "rvm.length0.status: 0x00000000",
    "rvm.length0.read: 0x0",
    "rvm.thread_handle: 0xC0000024",
    "rvm.bad_destination.status: 0x8000000D",
    "rvm.bad_destination.read: 0x0",
    "rvm.exit: 0x00000000",
    "done",
};
#define COUNT (sizeof WINDOWS / sizeof WINDOWS[0])

static char out[64 * 1024];

int main(void) {
    char cmd[MAX_PATH + 32];
    GetModuleFileNameA(NULL, cmd + 1, MAX_PATH);
    cmd[0] = '"';
    char *slash = strrchr(cmd, '\\');
    if (!slash) {
        printf("own path: FAIL\n");
        return 1;
    }
    strcpy(slash + 1, "m11_pspc_ntcalls_probe.exe\"");
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE rd, wr;
    if (!CreatePipe(&rd, &wr, &sa, 0) || !SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0)) {
        printf("pipe: FAIL (error %lu)\n", (unsigned long)GetLastError());
        return 1;
    }
    STARTUPINFOA si = {sizeof si};
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = wr;
    si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
    PROCESS_INFORMATION pi;
    if (!CreateProcessA(NULL, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
        printf("probe started: FAIL (error %lu)\n", (unsigned long)GetLastError());
        return 1;
    }
    CloseHandle(wr);
    DWORD len = 0, got;
    while (len < sizeof out - 1 && ReadFile(rd, out + len, (DWORD)(sizeof out - 1 - len), &got, NULL) && got)
        len += got;
    out[len] = 0;
    DWORD code = 1;
    WaitForSingleObject(pi.hProcess, 600000);
    GetExitCodeProcess(pi.hProcess, &code);
    printf("probe exit: 0x%08lX %s\n", (unsigned long)code, code == 0 ? "ok" : "FAIL (Windows 0x00000000)");
    int failures = code != 0;
    char *line = out;
    for (size_t i = 0; i < COUNT; i++) {
        char *next = line ? strchr(line, '\n') : NULL;
        if (next) {
            *next = 0;
            if (next > line && next[-1] == '\r')
                next[-1] = 0;
        }
        const char *have = line && *line ? line : "(no line)";
        const char *want = WINDOWS[i];
        int ok;
        if (!strcmp(want, "*version_child")) {
            want = "cup.dll.version.child: still running after 5 s";
            ok = !strcmp(have, want) || !strcmp(have, "cup.dll.version.child: exited 0x00000001");
        } else {
            ok = !strcmp(have, want);
        }
        if (ok)
            printf("%s ok\n", have);
        else
            printf("%s FAIL (Windows %s)\n", have, want);
        failures += !ok;
        line = next ? next + 1 : NULL;
    }
    if (line && *line) {
        printf("extra output: FAIL\n");
        failures++;
    }
    return failures;
}
