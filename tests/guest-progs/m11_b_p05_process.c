// level: crt
// link: user32
//
// M11, D1301, self-checking (D49, oracle = no: the state change objects are
// newer than Wine): the global atom table's NT calls, NtSuspendProcess,
// NtResumeProcess and the state change objects of processes and threads.
// Prototypes are phnt's; what the calls do is Learn's for GlobalAddAtom,
// SuspendThread and ResumeThread, and runs 51923981536's (D1401) and
// 52106714478's (D1417). "observe" lines are not settled. With an argument the program is its own child.
#include "m11_b_p05.h"

typedef struct {
    USHORT usage, flags, length;
    WCHAR name[80];
} AtomInfo;

static volatile LONG turns, stop;

static DWORD WINAPI spin(void *arg) {
    (void)arg;
    while (!stop) InterlockedIncrement(&turns);
    return 5;
}

/// Does the counting thread count now?
static int counts(void) {
    LONG before = turns;
    for (int i = 0; i < 200 && turns == before; i++) Sleep(5);
    return turns != before;
}

/// Does it stand still?
static int stands(void) {
    LONG before = turns;
    Sleep(60);
    return turns == before;
}

static void atoms(void) {
    static const char *const names[] = {"AddAtom", "AddAtomEx", "FindAtom", "DeleteAtom", "QueryInformationAtom"};
    twins(names, 5);
    FN(ST, NtAddAtom, const WCHAR *, ULONG, USHORT *);
    FN(ST, NtAddAtomEx, const WCHAR *, ULONG, USHORT *, ULONG);
    FN(ST, NtFindAtom, const WCHAR *, ULONG, USHORT *);
    FN(ST, NtDeleteAtom, USHORT);
    FN(ST, NtQueryInformationAtom, USHORT, int, void *, ULONG, ULONG *);
    static const WCHAR name[] = L"Copper kettle no. 9", upper[] = L"COPPER KETTLE NO. 9";
    const ULONG bytes = sizeof name - sizeof(WCHAR);
    USHORT a = 0, b = 0, c = 0;
    WANT(NtFindAtom(name, bytes, &a), E_NAME_NOT_FOUND);
    WANT(NtAddAtom(name, bytes, &a), OK);
    check("a string atom", a >= 0xC000);
    WANT(NtAddAtomEx(upper, bytes, &b, 0), OK);
    WANT(NtFindAtom(upper, bytes, &c), OK);
    check("one atom, case aside", a == b && a == c);
    check("kernel32's table", GlobalFindAtomW(name) == a);
    AtomInfo info;
    ULONG need = 0;
    static ULONG list[2100];
    WANT(NtQueryInformationAtom(a, 0, &info, sizeof info, &need), OK);
    check("its name", info.length == bytes && !memcmp(info.name, name, sizeof name) && info.usage == 2);
    observe("basic size", need - bytes);
    observe("flags", info.flags);
    WANT(NtQueryInformationAtom(a, 0, &info, 4, NULL), E_INFO_LENGTH);
    // A name is cut to what fits, and the size is of that; only without room
    // for any of it is it an error, with the size of what comes before it.
    for (USHORT fit = 0; fit < 9; fit += 4) {
        memset(&info, 0xCC, sizeof info);
        need = 0;
        WANT(NtQueryInformationAtom(a, 0, &info, 6 + 2 * fit + 2, &need), fit ? OK : E_SMALL);
        check("the length", fit ? info.length == 2 * fit : info.length != bytes);
        check("the part", !memcmp(info.name, name, 2 * fit) && info.name[fit] == (fit ? 0 : 0xCCCC));
        check("the size told", need == (fit ? 6u + 2 * fit + 2 : 6u));
    }
    // Addresses whose end is no address; the structures are a ULONG's.
    for (LONG_PTR at = -8; at < 0; at++) {
        WANT(NtQueryInformationAtom(a, 0, (void *)at, 64, NULL), at % 4 ? E_MISALIGNED : E_AV);
        WANT(NtQueryInformationAtom(0, 1, (void *)at, 64, &need), at % 4 ? E_MISALIGNED : E_AV);
        WANT(NtQueryInformationAtom(0, 1, list, sizeof list, (void *)at), E_AV);
    }
    WANT(NtQueryInformationAtom(a, 7, &info, sizeof info, NULL), E_INFO_CLASS);
    WANT(NtQueryInformationAtom(0, 1, list, sizeof list, &need), OK);
    int found = 0;
    for (ULONG i = 0; i < list[0]; i++) found |= ((USHORT *)(list + 1))[i] == a;
    check("in the list", found);
    WANT(NtQueryInformationAtom(0, 1, list, 4, NULL), E_INFO_LENGTH);
    WANT(NtDeleteAtom(a), OK);
    WANT(NtFindAtom(name, bytes, &c), OK);
    WANT(NtDeleteAtom(a), OK);
    WANT(NtFindAtom(name, bytes, &c), E_NAME_NOT_FOUND);
    WANT(NtDeleteAtom(a), E_HANDLE_);
    WANT(NtQueryInformationAtom(a, 0, &info, sizeof info, NULL), E_HANDLE_);
    // Integer atoms, as a string; as MAKEINTATOM without a length there is
    // no name.
    WANT(NtAddAtom(L"#4711", 10, &a), OK);
    WANT(NtAddAtom((const WCHAR *)(ULONG_PTR)4712, 0, &b), E_NAME_INVALID);
    check("an integer atom", a == 4711);
    WANT(NtQueryInformationAtom(a, 0, &info, sizeof info, NULL), OK);
    check("an integer atom's name", info.length == 10 && !memcmp(info.name, L"#4711", 12));
    const WCHAR *gone = VirtualAlloc(NULL, 0x1000, MEM_RESERVE, PAGE_NOACCESS);
    WANT(NtAddAtom(gone, 10, &a), E_AV);
    WANT(NtAddAtom(L"", 0, &a), E_NAME_INVALID);
    WANT(NtAddAtom(name, 5, &a), OK);
    WANT(NtDeleteAtom(a), OK);
    WANT(NtAddAtomEx(name, bytes, &a, 1), E_PARAM);
}

static int start(const char *me, PROCESS_INFORMATION *pi) {
    char line[300];
    sprintf(line, "\"%s\" child", me);
    STARTUPINFOA si = {sizeof si};
    fflush(stdout);
    int ok = CreateProcessA(NULL, line, NULL, NULL, FALSE, CREATE_SUSPENDED, NULL, NULL, &si, pi);
    check("start child", ok);
    return ok;
}

static void finish(const char *what, PROCESS_INFORMATION *pi) {
    DWORD code = 99;
    WaitForSingleObject(pi->hProcess, 30000);
    GetExitCodeProcess(pi->hProcess, &code);
    check(what, code == 21);
    CloseHandle(pi->hProcess), CloseHandle(pi->hThread);
}

int main(int argc, char **argv) {
    if (argc > 1) return 21;
    setvbuf(stdout, NULL, _IONBF, 0);
    // The global atoms are the window station's: every call was refused
    // (STATUS_ACCESS_DENIED) to a program that had none.
    check("a window station", GetDesktopWindow() != NULL);
    atoms();
    static const char *const names[] = {"SuspendProcess",     "ResumeProcess",      "CreateProcessStateChange",
                                        "ChangeProcessState", "CreateThreadStateChange", "ChangeThreadState"};
    twins(names, 6);
    FN(ST, NtSuspendProcess, HANDLE);
    FN(ST, NtResumeProcess, HANDLE);
    typedef ST(NTAPI * create_t)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, HANDLE, ULONG);
    typedef ST(NTAPI * change_t)(HANDLE, HANDLE, int, void *, SIZE_T, ULONG);
    create_t of_process = (create_t)(void *)proc_of("NtCreateProcessStateChange"),
             of_thread = (create_t)(void *)proc_of("NtCreateThreadStateChange");
    change_t process = (change_t)(void *)proc_of("NtChangeProcessState"),
             thread = (change_t)(void *)proc_of("NtChangeThreadState");
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL), s = NULL;
    const ACCESS_MASK all = 0x1F0001;

    // A child that has not started: its thread's count is the process's.
    PROCESS_INFORMATION pi;
    if (!start(argv[0], &pi)) return 1;
    WANT(NtSuspendProcess(pi.hProcess), OK);
    check("two suspensions", ResumeThread(pi.hThread) == 2);
    check("still suspended", WaitForSingleObject(pi.hProcess, 100) == WAIT_TIMEOUT);
    WANT(NtResumeProcess(pi.hProcess), OK);
    finish("the child ran", &pi);
    WANT(NtSuspendProcess(event), E_TYPE);
    WANT(NtSuspendProcess(STALE_HANDLE), E_HANDLE_);
    WANT(NtResumeProcess(STALE_HANDLE), E_HANDLE_);
    HANDLE weak = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, GetCurrentProcessId());
    WANT(NtSuspendProcess(weak), E_DENIED);

    // A state change object of a child: closing it takes its suspension back.
    if (!start(argv[0], &pi)) return 1;
    WANT(of_process(&s, all, NULL, pi.hProcess, 0), OK);
    WANT(process(s, pi.hProcess, 0, NULL, 0, 0), OK);
    // The object's hold is not in the thread's count.
    check("suspended by the object", ResumeThread(pi.hThread) == 1);
    check("held by the object", WaitForSingleObject(pi.hProcess, 100) == WAIT_TIMEOUT);
    WANT(process(s, pi.hProcess, 9, NULL, 0, 0), E_INFO_CLASS);
    WANT(process(s, GetCurrentProcess(), 0, NULL, 0, 0), E_PARAM);
    WANT(CloseHandle(s) ? OK : -1, OK);
    finish("the child ran when the object went", &pi);

    // Of a running thread.
    HANDLE t = CreateThread(NULL, 0, spin, NULL, 0, NULL);
    check("the thread runs", counts());
    WANT(of_thread(&s, all, NULL, t, 0), OK);
    WANT(thread(s, t, 1, NULL, 0, 0), E_PARAM);
    WANT(thread(s, t, 0, NULL, 0, 0), OK);
    check("the thread stands", stands());
    WANT(thread(s, t, 1, NULL, 0, 0), OK);
    check("the thread goes on", counts());
    WANT(thread(s, t, 0, NULL, 0, 0), OK);
    WANT(thread(s, t, 0, NULL, 0, 0), OK);
    check("the thread stands again", stands());
    HANDLE twin = NULL;
    check("a second handle", DuplicateHandle(GetCurrentProcess(), s, GetCurrentProcess(), &twin, 0, FALSE,
                                             DUPLICATE_SAME_ACCESS));
    CloseHandle(s);
    check("the object lives", stands());
    CloseHandle(twin);
    check("the last close resumes", counts());
    WANT(of_thread(&s, 0x100000, NULL, t, 0), OK);
    WANT(thread(s, t, 0, NULL, 0, 0), E_DENIED);
    CloseHandle(s);
    WANT(of_thread(&s, all, NULL, t, 0), OK);
    WANT(process(s, GetCurrentProcess(), 0, NULL, 0, 0), E_TYPE);
    WANT(thread(event, t, 0, NULL, 0, 0), E_TYPE);
    WANT(thread(STALE_HANDLE, t, 0, NULL, 0, 0), E_HANDLE_);
    WANT(thread(s, STALE_HANDLE, 0, NULL, 0, 0), E_HANDLE_);
    WANT(thread(s, t, 9, NULL, 0, 0), OK);
    check("nothing happened", counts());
    WANT(of_thread(NULL, all, NULL, t, 0), E_AV);
    HANDLE none = NULL;
    WANT(of_thread(&none, all, NULL, event, 0), E_TYPE);
    WANT(of_thread(&none, all, NULL, t, 1), E_PARAM);
    stop = 1;
    check("the thread ends", WaitForSingleObject(t, 20000) == WAIT_OBJECT_0);
    CloseHandle(s), CloseHandle(t), CloseHandle(weak), CloseHandle(event);
    printf("failures: %d\n", fails);
    return fails != 0;
}
