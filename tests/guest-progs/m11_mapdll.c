// level: crt
//
// M11, D981: an image view mapped with NtMapViewOfSection during process
// start-up, checked against native runs 50464881772 and 50465955894 of
// m11_mapdll_probe (Windows 26100, docs/m11-evidence/mapdll/). Runs
// m11_mapdll_probe.exe (beside this program, with m11_mapdll_lib.dll) with
// its output in a pipe and compares it line by line with run 50465955894's
// stdout, which holds run 50464881772's lines and three more cases:
// STATUS_IMAGE_AT_DIFFERENT_BASE for a view mapped with
// MEM_DIFFERENT_IMAGE_BASE_OK away from its preferred base; the view's
// function entries and header found by RtlLookupFunctionEntry and
// RtlPcToFileHeader, and its handler run, in the exe's TLS callback at
// process attach only; and an exception in a DLL_THREAD_ATTACH TLS callback
// ending the callback while the thread and the process go on.
//
// Self-checking: prints "<line> ok" or "<line> FAIL (Windows <line>)" for
// each line and exits with the number of failures. The probe prints no
// address, handle or pointer value.
#include <windows.h>
#include <stdio.h>
#include <string.h>

// docs/m11-evidence/mapdll/run-50465955894/m11_mapdll_probe-stdout.txt
static const char *const WINDOWS[] = {
    "loaded.load_library: yes",
    "loaded.export_found: yes",
    "loaded.lookup_function_entry: found, the view",
    "loaded.pc_to_file_header: the view",
    "loaded.loaded_module: yes",
    "loaded.handler_ran: yes",
    "loaded.exit: 0x00000000",
    "map.plain.file_opened: yes",
    "map.plain.create_section: 0x00000000",
    "map.plain.map_view: 0x00000000",
    "map.plain.export_found: yes",
    "map.plain.lookup_function_entry: null",
    "map.plain.pc_to_file_header: null",
    "map.plain.loaded_module: no",
    "map.plain.unhandled: 0xC0000005",
    "map.plain.exit: 0xE0000001",
    "map.preloader.file_opened: yes",
    "map.preloader.create_section: 0x00000000",
    "map.preloader.map_view: 0x40000036",
    "map.preloader.export_found: yes",
    "map.preloader.lookup_function_entry: null",
    "map.preloader.pc_to_file_header: null",
    "map.preloader.loaded_module: no",
    "map.preloader.unhandled: 0xC0000005",
    "map.preloader.exit: 0xE0000001",
    "map.preloader.tls.file_opened: yes",
    "map.preloader.tls.create_section: 0x00000000",
    "map.preloader.tls.map_view: 0x40000036",
    "map.preloader.tls.export_found: yes",
    "map.preloader.tls.lookup_function_entry: found, the view",
    "map.preloader.tls.pc_to_file_header: the view",
    "map.preloader.tls.loaded_module: no",
    "map.preloader.tls.handler_ran: yes",
    "map.preloader.tls.exit: 0x00000000",
    "map.preloader.nobase.file_opened: yes",
    "map.preloader.nobase.create_section: 0x00000000",
    "map.preloader.nobase.map_view: 0x00000000",
    "map.preloader.nobase.export_found: yes",
    "map.preloader.nobase.lookup_function_entry: null",
    "map.preloader.nobase.pc_to_file_header: null",
    "map.preloader.nobase.loaded_module: no",
    "map.preloader.nobase.unhandled: 0xC0000005",
    "map.preloader.nobase.exit: 0xE0000001",
    "tls.map.main.call.file_opened: yes",
    "tls.map.main.call.create_section: 0x00000000",
    "tls.map.main.call.map_view: 0x40000036",
    "tls.map.main.call.export_found: yes",
    "tls.map.main.call.lookup_function_entry: null",
    "tls.map.main.call.pc_to_file_header: null",
    "tls.map.main.call.loaded_module: no",
    "tls.map.main.call.unhandled: 0xC0000005",
    "tls.map.main.call.exit: 0xE0000001",
    "tls.map.thread.call.file_opened: yes",
    "tls.map.thread.call.create_section: 0x00000000",
    "tls.map.thread.call.map_view: 0x40000036",
    "tls.map.thread.call.export_found: yes",
    "tls.map.thread.call.lookup_function_entry: null",
    "tls.map.thread.call.pc_to_file_header: null",
    "tls.map.thread.call.loaded_module: no",
    "tls.map.thread.call.unhandled: 0xC0000005",
    "tls.map.thread.call.exit: 0xE0000001",
    "main.map.threadattach.call.file_opened: yes",
    "main.map.threadattach.call.create_section: 0x00000000",
    "main.map.threadattach.call.map_view: 0x40000036",
    "main.map.threadattach.call.export_found: yes",
    "main.map.threadattach.call.lookup_function_entry: null",
    "main.map.threadattach.call.pc_to_file_header: null",
    "main.map.threadattach.call.loaded_module: no",
    "main.map.threadattach.call.exit: 0x00000000",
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
    strcpy(slash + 1, "m11_mapdll_probe.exe\"");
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
        int ok = !strcmp(have, WINDOWS[i]);
        if (ok)
            printf("%s ok\n", have);
        else
            printf("%s FAIL (Windows %s)\n", have, WINDOWS[i]);
        failures += !ok;
        line = next ? next + 1 : NULL;
    }
    if (line && *line) {
        printf("extra output: FAIL\n");
        failures++;
    }
    return failures;
}
