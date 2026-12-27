// level: crt
// link: advapi32
// cflags: -std=gnu23
//
// M11, D1421: does advapi32.dll answer m11_advapi32_probe as Windows did in
// native run 52152108655, and m11_advapi32_rest_probe as in 52168810602? The
// program runs the probes' questions, and compares each line with the filed
// outputs. A line that is not Windows' is a failure unless `KNOWN` names it.
#define REST_MAIN rest_probe
#include "m11_advapi32_rest_probe.c"
#undef main
#include <stdlib.h>

static const char WINDOWS[] = {
#ifdef _WIN64
#embed "../../docs/m11-evidence/typed/A4/m11_advapi32_probe-stdout.txt"
    ,
#embed "../../docs/m11-evidence/typed/A9/m11_advapi32_rest_probe-stdout.txt" suffix(, 0)
#else
#embed "../../docs/m11-evidence/typed/A4/m11_wow64_advapi32_probe-stdout.txt"
    ,
#embed "../../docs/m11-evidence/typed/A9/m11_wow64_advapi32_rest_probe-stdout.txt" suffix(, 0)
#endif
};

/// The beginnings of the lines that may differ, each with its reason (D1421).
static const char *const KNOWN[] = {
    "svc.deleted.config:",               // limit services-delete
    "notify.created.before-the-wait:",   // the buffer is filled while the thread waits
    "log.notify.handle-closed:",         // Windows pulses some time after the event: its two processes differ
    "sec.condition.2:",                  // 1337 for a SID that no account has: rtl's condition parser
    "sec.source.",                       // no entry of the host's files is an inherited one
    "sec.key-name.USERS\\.DEFAULT:",     // a prefix has no such key
    "other.text.negative-size:",         // characters before the string: whatever is there
    "svc.owner.O:",                      // minwine refuses no owner
    "sec.acl-at-1:",                     // IsValidAcl is kernelbase's
    "sec.acl-at-3:",
    "sec.client.1.",                     // limit trustee-client
    "sec.condition-text.member.30:",     // a condition that is cut off
    "sec.condition-text.12",             // `Exists @User.a`: rtl's condition formatter
    "sec.condition-text.4:",
    "logon.process.flags-2:",            // no credentials for the network only
    "logon.process.flags-3:",
    "logon.as-user.bad-token:",          // Windows looks for the file first
    "encrypt.none:",                     // 5 on the runner's drive, for a file that is not there
#ifndef _WIN64
    "sec.parts.empty.audit:",            // a 64-bit process gets 0 there, and so does ours
    "sec.parts.no-lists.audit:",
#endif
};

static int known(const char *line) {
    for (size_t i = 0; i < sizeof KNOWN / sizeof *KNOWN; i++)
        if (!strncmp(line, KNOWN[i], strlen(KNOWN[i]))) return 1;
    return 0;
}

typedef struct {
    char *at[1024];
    int count;
} Lines;

static void split(Lines *l, char *text) {
    for (char *s = strtok(text, "\r\n"); s && l->count < 1024; s = strtok(NULL, "\r\n")) l->at[l->count++] = s;
}

/// What the probe prints, from a process of its own.
static char *ours(void) {
    char dir[MAX_PATH], file[MAX_PATH], exe[MAX_PATH], line[MAX_PATH + 40];
    SECURITY_ATTRIBUTES inherit = {sizeof inherit, NULL, TRUE};
    GetTempPathA(sizeof dir, dir), GetTempFileNameA(dir, "ans", 0, file);
    HANDLE h = CreateFileA(file, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ, &inherit, CREATE_ALWAYS, 0, NULL);
    STARTUPINFOA si = {.cb = sizeof si, .dwFlags = STARTF_USESTDHANDLES, .hStdOutput = h, .hStdError = h};
    PROCESS_INFORMATION p;
    GetModuleFileNameA(NULL, exe, sizeof exe);
    snprintf(line, sizeof line, "\"%s\" all", exe);
    if (!CreateProcessA(exe, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &p)) return printf("no process: %lu\n", GetLastError()), NULL;
    WaitForSingleObject(p.hProcess, INFINITE);
    CloseHandle(p.hProcess), CloseHandle(p.hThread);
    DWORD size = GetFileSize(h, NULL), got = 0;
    char *text = calloc(size + 1, 1);
    SetFilePointer(h, 0, NULL, FILE_BEGIN);
    if (text) ReadFile(h, text, size, &got, NULL);
    CloseHandle(h), DeleteFileA(file);
    return text;
}

int main(int argc, char **argv) {
    static Lines windows, here;
    static char expected[sizeof WINDOWS];
    int failures = 0, same = 0;
    if (argc > 1) {
        // Another word is one question, which only one of the two has.
        int n = strcmp(argv[1], "all") ? argc : 1;
        return probe(n, argv) | rest_probe(n, argv);
    }
    memcpy(expected, WINDOWS, sizeof expected);
    split(&windows, expected);
    char *text = ours();
    if (text) split(&here, text);
    for (int i = 0; i < windows.count; i++) {
        int j = 0;
        while (j < here.count && (!here.at[j] || strcmp(here.at[j], windows.at[i]))) j++;
        if (j < here.count) same++, here.at[j] = NULL;
        else if (!known(windows.at[i])) failures++, printf("only on Windows: %s\n", windows.at[i]);
    }
    for (int j = 0; j < here.count; j++)
        if (here.at[j] && !known(here.at[j])) failures++, printf("only here: %s\n", here.at[j]);
    printf("most lines are Windows': %s\n", yes(same > 250));
    printf("done failures=%d\n", failures);
    return failures || same <= 250;
}
