// level: crt
//
// M11 (D1329): msvcrt's child processes
// (tests/conformance/m11_b_p19_process). The scenarios are written from
// Microsoft Learn's pages "_spawn, _wspawn functions", "_exec, _wexec
// functions", "_cwait" and "system", not from another implementation's tests.
// The program starts only itself; the first argument says what the child does.
//
//   spawn.*  the sixteen forms with _P_WAIT: the child's exit code counts its
//            arguments and says whether the environment was the given one
//   exec.*   the sixteen forms: the caller ends, the new program runs
//   mode.*   _P_NOWAIT with _cwait, _P_DETACH, a mode that is none
//   fail.*   no such program, no arguments, a handle that is none
//   system.* COMSPEC is this program, which sees /c and the command
#include <windows.h>
#include <stdarg.h>
#define FUNCTIONS \
    X(int *, _errno, (void)) X(int, _putenv, (const char *)) X(int, _wputenv, (const wchar_t *)) \
    X(intptr_t, _cwait, (int *, intptr_t, int)) \
    X(int, system, (const char *)) X(int, _wsystem, (const wchar_t *)) \
    X(intptr_t, _spawnl, (int, const char *, const char *, ...)) \
    X(intptr_t, _spawnle, (int, const char *, const char *, ...)) \
    X(intptr_t, _spawnlp, (int, const char *, const char *, ...)) \
    X(intptr_t, _spawnlpe, (int, const char *, const char *, ...)) \
    X(intptr_t, _spawnv, (int, const char *, char **)) X(intptr_t, _spawnve, (int, const char *, char **, char **)) \
    X(intptr_t, _spawnvp, (int, const char *, char **)) X(intptr_t, _spawnvpe, (int, const char *, char **, char **)) \
    X(intptr_t, _wspawnl, (int, const wchar_t *, const wchar_t *, ...)) \
    X(intptr_t, _wspawnle, (int, const wchar_t *, const wchar_t *, ...)) \
    X(intptr_t, _wspawnlp, (int, const wchar_t *, const wchar_t *, ...)) \
    X(intptr_t, _wspawnlpe, (int, const wchar_t *, const wchar_t *, ...)) \
    X(intptr_t, _wspawnv, (int, const wchar_t *, wchar_t **)) \
    X(intptr_t, _wspawnve, (int, const wchar_t *, wchar_t **, wchar_t **)) \
    X(intptr_t, _wspawnvp, (int, const wchar_t *, wchar_t **)) \
    X(intptr_t, _wspawnvpe, (int, const wchar_t *, wchar_t **, wchar_t **)) \
    X(intptr_t, _execl, (const char *, const char *, ...)) X(intptr_t, _execle, (const char *, const char *, ...)) \
    X(intptr_t, _execlp, (const char *, const char *, ...)) X(intptr_t, _execlpe, (const char *, const char *, ...)) \
    X(intptr_t, _execv, (const char *, char **)) X(intptr_t, _execve, (const char *, char **, char **)) \
    X(intptr_t, _execvp, (const char *, char **)) X(intptr_t, _execvpe, (const char *, char **, char **)) \
    X(intptr_t, _wexecl, (const wchar_t *, const wchar_t *, ...)) \
    X(intptr_t, _wexecle, (const wchar_t *, const wchar_t *, ...)) \
    X(intptr_t, _wexeclp, (const wchar_t *, const wchar_t *, ...)) \
    X(intptr_t, _wexeclpe, (const wchar_t *, const wchar_t *, ...)) \
    X(intptr_t, _wexecv, (const wchar_t *, wchar_t **)) \
    X(intptr_t, _wexecve, (const wchar_t *, wchar_t **, wchar_t **)) \
    X(intptr_t, _wexecvp, (const wchar_t *, wchar_t **)) \
    X(intptr_t, _wexecvpe, (const wchar_t *, wchar_t **, wchar_t **))
#include <errno.h>
#include <process.h>
#include <stdlib.h>
#include "m11_b_p19.h"

// The program: by its path, and by its bare name for the forms that search
// PATH and add ".exe".
static char path[MAX_PATH], name[MAX_PATH];
static wchar_t wpath[MAX_PATH], wname[MAX_PATH];

static HANDLE event(const char *what) {
    char full[64];
    sprintf(full, "m11_b_p19_process_%s_%u", what, (unsigned)sizeof(void *));
    return CreateEventA(0, FALSE, FALSE, full);
}

// The exec forms by number; each starts "signal exec a b" with P19_ENV=given in
// the environment of the e forms.
static void execute(int form) {
    char *argv[] = {path, "signal", "exec", "a", "b", 0}, *envp[] = {"P19_ENV=given", 0};
    wchar_t *wargv[] = {wpath, L"signal", L"exec", L"a", L"b", 0}, *wenvp[] = {L"P19_ENV=given", 0};
    switch (form) {
    case 0: p__execl(path, path, "signal", "exec", "a", "b", NULL); break;
    case 1: p__execle(path, path, "signal", "exec", "a", "b", NULL, envp); break;
    case 2: p__execlp(name, path, "signal", "exec", "a", "b", NULL); break;
    case 3: p__execlpe(name, path, "signal", "exec", "a", "b", NULL, envp); break;
    case 4: p__execv(path, argv); break;
    case 5: p__execve(path, argv, envp); break;
    case 6: p__execvp(name, argv); break;
    case 7: p__execvpe(name, argv, envp); break;
    case 8: p__wexecl(wpath, wpath, L"signal", L"exec", L"a", L"b", NULL); break;
    case 9: p__wexecle(wpath, wpath, L"signal", L"exec", L"a", L"b", NULL, wenvp); break;
    case 10: p__wexeclp(wname, wpath, L"signal", L"exec", L"a", L"b", NULL); break;
    case 11: p__wexeclpe(wname, wpath, L"signal", L"exec", L"a", L"b", NULL, wenvp); break;
    case 12: p__wexecv(wpath, wargv); break;
    case 13: p__wexecve(wpath, wargv, wenvp); break;
    case 14: p__wexecvp(wname, wargv); break;
    case 15: p__wexecvpe(wname, wargv, wenvp); break;
    }
}

static const char *exec_names[] = {"exec.l",   "exec.le",  "exec.lp",   "exec.lpe", "exec.v",   "exec.ve",
                                   "exec.vp",  "exec.vpe", "exec.wl",   "exec.wle", "exec.wlp", "exec.wlpe",
                                   "exec.wv",  "exec.wve", "exec.wvp",  "exec.wvpe"};

// What a child does; its exit code.
static int child(int argc, char **argv) {
    char value[16] = "";
    GetEnvironmentVariableA("P19_ENV", value, sizeof value);
    int given = !strcmp(value, "given");
    if (!strcmp(argv[1], "count")) return 100 + argc - 2 + 10 * given;
    if (!strcmp(argv[1], "signal")) {
        // "given" is told by a second event, so that the parent can check it.
        HANDLE env = event("env"), ran = event(argv[2]);
        if (given) SetEvent(env);
        if (argc == 5 && !strcmp(argv[3], "a") && !strcmp(argv[4], "b")) SetEvent(ran);
        return 0;
    }
    if (!strcmp(argv[1], "exec")) {
        execute(atoi(argv[2]));
        return 55; // the call returned
    }
    if (!strcmp(argv[1], "/c")) return argc == 4 && !strcmp(argv[2], "say") && !strcmp(argv[3], "hello") ? 7 : 8;
    return 99;
}

static void spawning(void) {
    char *argv[] = {path, "count", "a", "b", 0}, *envp[] = {"P19_ENV=given", 0};
    wchar_t *wargv[] = {wpath, L"count", L"a", L"b", 0}, *wenvp[] = {L"P19_ENV=given", 0};
    check("spawn.l", p__spawnl(_P_WAIT, path, path, "count", "a", "b", NULL), 102);
    check("spawn.le", p__spawnle(_P_WAIT, path, path, "count", "a", "b", NULL, envp), 112);
    check("spawn.lp", p__spawnlp(_P_WAIT, name, path, "count", "a", NULL), 101);
    check("spawn.lpe", p__spawnlpe(_P_WAIT, name, path, "count", NULL, envp), 110);
    check("spawn.v", p__spawnv(_P_WAIT, path, argv), 102);
    check("spawn.ve", p__spawnve(_P_WAIT, path, argv, envp), 112);
    check("spawn.vp", p__spawnvp(_P_WAIT, name, argv), 102);
    check("spawn.vpe", p__spawnvpe(_P_WAIT, name, argv, envp), 112);
    check("spawn.wl", p__wspawnl(_P_WAIT, wpath, wpath, L"count", L"a", L"b", NULL), 102);
    check("spawn.wle", p__wspawnle(_P_WAIT, wpath, wpath, L"count", L"a", L"b", NULL, wenvp), 112);
    check("spawn.wlp", p__wspawnlp(_P_WAIT, wname, wpath, L"count", L"a", NULL), 101);
    check("spawn.wlpe", p__wspawnlpe(_P_WAIT, wname, wpath, L"count", NULL, wenvp), 110);
    check("spawn.wv", p__wspawnv(_P_WAIT, wpath, wargv), 102);
    check("spawn.wve", p__wspawnve(_P_WAIT, wpath, wargv, wenvp), 112);
    check("spawn.wvp", p__wspawnvp(_P_WAIT, wname, wargv), 102);
    check("spawn.wvpe", p__wspawnvpe(_P_WAIT, wname, wargv, wenvp), 112);
    // envp NULL is the process's own environment, msvcrt's changes included.
    p__putenv("P19_ENV=given");
    check("spawn.inherits", p__spawnv(_P_WAIT, path, argv), 112);
    p__putenv("P19_ENV=");

    HANDLE env = event("env"), ran = event("exec"), detached = event("detach");
    for (int form = 0; form < 16; form++) {
        char number[4];
        sprintf(number, "%d", form);
        long long code = p__spawnl(_P_WAIT, path, path, "exec", number, NULL);
        DWORD wait = WaitForSingleObject(ran, 20000);
        int given = WaitForSingleObject(env, 0) == WAIT_OBJECT_0;
        check(exec_names[form], code == 0 && wait == WAIT_OBJECT_0 ? given : -1, form & 1);
    }

    int status = -5;
    intptr_t h = p__spawnv(_P_NOWAIT, path, argv);
    yes("mode.nowait", h > 0);
    check("mode.cwait", p__cwait(&status, h, _WAIT_CHILD) == h, 1);
    check("mode.cwait.status", status, 102);
    h = p__spawnv(_P_NOWAITO, path, argv);
    yes("mode.nowaito", h > 0);
    check("mode.cwait-no-status", p__cwait(0, h, _WAIT_CHILD) == h, 1);
    check("mode.detach", p__spawnl(_P_DETACH, path, path, "signal", "detach", "a", "b", NULL), 0);
    check("mode.detach.ran", WaitForSingleObject(detached, 20000), WAIT_OBJECT_0);
    ERR("mode.none", p__spawnv(77, path, argv), -1, EINVAL);

    ERR("fail.missing", p__spawnv(_P_WAIT, "no_such_p19_program.exe", argv), -1, ENOENT);
    ERR("fail.missing-wide", p__wspawnvp(_P_WAIT, L"no_such_p19_program", wargv), -1, ENOENT);
    ERR("fail.exec-missing", p__execv("no_such_p19_program.exe", argv), -1, ENOENT);
    ERR("fail.no-argv", p__spawnv(_P_WAIT, path, 0), -1, EINVAL);
    ERR("fail.no-name", p__spawnv(_P_WAIT, 0, argv), -1, EINVAL);
    ERR("fail.cwait", p__cwait(&status, (intptr_t)0x7654320, _WAIT_CHILD), -1, ECHILD);
}

static void interpreter(void) {
    char line[MAX_PATH + 16];
    sprintf(line, "COMSPEC=%s", path);
    p__putenv(line);
    check("system.there", !!p_system(0), 1);
    check("system.wide.there", !!p__wsystem(0), 1);
    check("system.runs", p_system("say hello"), 7);
    check("system.wide.runs", p__wsystem(L"say hello"), 7);
    check("system.other", p_system("something else entirely"), 8);
    p__putenv("COMSPEC=");
    check("system.none", p_system(0), 0);
}

int main(int argc, char **argv) {
    load();
    GetModuleFileNameA(0, path, MAX_PATH);
    GetModuleFileNameW(0, wpath, MAX_PATH);
    strcpy(name, strrchr(path, '\\') + 1), *strrchr(name, '.') = 0;
    wcscpy(wname, wcsrchr(wpath, '\\') + 1), *wcsrchr(wname, '.') = 0;
    if (argc > 1) return child(argc, argv);
    char line[MAX_PATH + 16];
    sprintf(line, "PATH=%s", path);
    *strrchr(line, '\\') = 0;
    p__putenv(line);
    char dir[MAX_PATH];
    GetTempPathA(MAX_PATH, dir);
    SetCurrentDirectoryA(dir);
    spawning();
    interpreter();
    return done();
}
