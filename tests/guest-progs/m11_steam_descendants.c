// level: crt
// link: user32 advapi32
//
// M11, D1638: minwine's steam.exe keeps the signs of a running client (D837,
// D900) until the game's first process and all that descend from it have ended.
// Run by `cargo xtask steam-check --descendants`, not by conformance: the
// helper gives these signs only while a Steam client runs. It calls no
// function of the client.
//
// The first process starts `second` and ends with 0. `second` starts `third`
// through `between`, which ends at once, and ends too; `third` is the last.
// `second` and `third` wait a second, in which the one that started them ends,
// and print, each under its own name:
//
//   ActiveProcess\pid names a live process           <who>.client-pid: live|none|ended
//   HKCU\Software\Valve\Steam\Apps\480: Running 1    <who>.app-running: yes|no
//   Steam3Master_SharedMemLock and Global\Valve_SteamIPC_Class can be opened
//                                                    <who>.steam-events: yes|no
//   FindWindowW("vguiPopupWindow", "Steam")          <who>.steam-window: yes|no
//
// Before it prints, `third` runs the registry's `SteamExe` with a steam:// text
// and waits for its end: this second steam.exe has no program to start, and must
// not take the first one's signs with it.
//                                                    third.steam-exe: <exit code>
//
// `third` ends with 9: the run's exit code is the first process's own.
//
// `linger <seconds>` only sleeps. `leave <seconds>` starts that and ends, as an
// installer that leaves a program of its own running.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

static int start(const char *role) {
    char self[MAX_PATH], line[MAX_PATH + 32];
    GetModuleFileNameA(NULL, self, sizeof self);
    snprintf(line, sizeof line, "\"%s\" %s", self, role);
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
        printf("start %s: failed, error %lu\n", role, GetLastError());
        fflush(stdout);
        return 1;
    }
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return 0;
}

static DWORD value(const wchar_t *key, const wchar_t *name) {
    DWORD v = 0, size = sizeof v;
    return RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, NULL, &v, &size) == ERROR_SUCCESS ? v : 0;
}

static void report(const char *who) {
    DWORD pid = value(L"Software\\Valve\\Steam\\ActiveProcess", L"pid");
    HANDLE p = pid ? OpenProcess(SYNCHRONIZE, FALSE, pid) : NULL;
    int live = p && WaitForSingleObject(p, 0) == WAIT_TIMEOUT;
    printf("%s.client-pid: %s\n", who, live ? "live" : pid ? "ended" : "none");
    printf("%s.app-running: %s\n", who, value(L"Software\\Valve\\Steam\\Apps\\480", L"Running") == 1 ? "yes" : "no");
    HANDLE a = OpenEventW(SYNCHRONIZE, FALSE, L"Steam3Master_SharedMemLock");
    HANDLE b = OpenEventW(SYNCHRONIZE, FALSE, L"Global\\Valve_SteamIPC_Class");
    printf("%s.steam-events: %s\n", who, a && b ? "yes" : "no");
    printf("%s.steam-window: %s\n", who, FindWindowW(L"vguiPopupWindow", L"Steam") ? "yes" : "no");
    fflush(stdout);
}

// Run the client the registry names with `text`: its exit code.
static DWORD steam(const char *text) {
    char exe[MAX_PATH], line[MAX_PATH + 64];
    DWORD size = sizeof exe, code = ~0u;
    if (RegGetValueA(HKEY_CURRENT_USER, "Software\\Valve\\Steam", "SteamExe", RRF_RT_REG_SZ, NULL, exe, &size) !=
        ERROR_SUCCESS) {
        return code;
    }
    snprintf(line, sizeof line, "\"%s\" %s", exe, text);
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    if (CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
        WaitForSingleObject(pi.hProcess, 20000);
        GetExitCodeProcess(pi.hProcess, &code);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
    return code;
}

int main(int argc, char **argv) {
    const char *role = argc > 1 ? argv[1] : "first";
    if (!strcmp(role, "first")) {
        return start("second");
    }
    if (!strcmp(role, "second")) {
        Sleep(1000);
        report("second");
        return start("between");
    }
    if (!strcmp(role, "between")) {
        return start("third");
    }
    if (!strcmp(role, "third")) {
        Sleep(1000);
        printf("third.steam-exe: %lu\n", steam("steam://run/480"));
        report("third");
        return 9;
    }
    if (!strcmp(role, "leave") && argc > 2) {
        char linger[32];
        snprintf(linger, sizeof linger, "linger %d", atoi(argv[2]));
        return start(linger);
    }
    if (!strcmp(role, "linger") && argc > 2) {
        Sleep(1000 * (DWORD)atoi(argv[2]));
        return 0;
    }
    return 2;
}
