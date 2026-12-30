// level: crt
// link: pdh
//
// M11, D1639: pdh.dll: queries, counter paths, rates between two readings, and
// the documented statuses for what minwine has no value for. Self-checking: the
// values are the machine's, so only their ranges are checked.
#include <windows.h>
#include <pdh.h>
#include <pdhmsg.h>
#include <stdio.h>

static int failed;

static void check(const char *what, PDH_STATUS got, PDH_STATUS want) {
    if (got != want) {
        failed++;
        printf("FAILED %s: %08lx, not %08lx\n", what, (unsigned long)got, (unsigned long)want);
    }
}

static void truth(const char *what, int ok) {
    if (!ok) {
        failed++;
        printf("FAILED %s\n", what);
    }
}

static void burn(DWORD ms) {
    ULONGLONG end = GetTickCount64() + ms;
    volatile unsigned n = 0;
    while (GetTickCount64() < end)
        n++;
}

static DWORD WINAPI churn(void *arg) {
    int i;
    (void)arg;
    for (i = 0; i < 300; i++) {
        PDH_HQUERY q;
        PDH_HCOUNTER c;
        if (PdhOpenQueryW(NULL, 0, &q) || PdhAddEnglishCounterW(q, L"\\System\\Processes", 0, &c) ||
            PdhCollectQueryData(q) || PdhCloseQuery(q))
            return 1;
    }
    return 0;
}

int main(void) {
    PDH_HQUERY q = NULL, other = NULL;
    PDH_HCOUNTER total, idle, first, own, id, threads, processes, gone, x;
    PDH_FMT_COUNTERVALUE v;
    HANDLE t[4];
    DWORD type, i, code;
    char path[MAX_PATH + 64], module[MAX_PATH], host[64], *name, *dot;
    DWORD size = sizeof host;

    check("no place for the query", PdhOpenQueryW(NULL, 0, NULL), PDH_INVALID_ARGUMENT);
    check("a log file", PdhOpenQueryW(L"C:\\no.blg", 0, &q), PDH_NOT_IMPLEMENTED);
    check("open", PdhOpenQueryW(NULL, 0, &q), ERROR_SUCCESS);
    check("open A", PdhOpenQueryA(NULL, 0, &other), ERROR_SUCCESS);
    truth("two queries", q && other && q != other);
    check("nothing to collect", PdhCollectQueryData(q), PDH_NO_DATA);

    check("total", PdhAddEnglishCounterW(q, L"\\Processor(_Total)\\% Processor Time", 0, &total), ERROR_SUCCESS);
    check("idle", PdhAddCounterA(q, "\\processor information(_total)\\% idle time", 0, &idle), ERROR_SUCCESS);
    check("first", PdhAddCounterW(q, L"\\Processor Information(0,0)\\% Processor Time", 0, &first), ERROR_SUCCESS);
    check("no processor", PdhAddCounterW(q, L"\\Processor(999)\\% Processor Time", 0, &gone), ERROR_SUCCESS);
    check("processes", PdhAddCounterW(q, L"\\System\\Processes", 0, &processes), ERROR_SUCCESS);

    GetModuleFileNameA(NULL, module, sizeof module);
    name = strrchr(module, '\\') + 1;
    dot = strrchr(name, '.');
    if (dot)
        *dot = 0;
    GetComputerNameA(host, &size);
    sprintf(path, "\\\\%s\\Process(%s)\\%% Processor Time", host, name);
    check("own time", PdhAddEnglishCounterA(q, path, 0, &own), ERROR_SUCCESS);
    sprintf(path, "\\Process(%s)\\ID Process", name);
    check("own id", PdhAddEnglishCounterA(q, path, 0, &id), ERROR_SUCCESS);
    sprintf(path, "\\Process(%s#0)\\Thread Count", name);
    check("own threads", PdhAddEnglishCounterA(q, path, 0, &threads), ERROR_SUCCESS);

    x = (PDH_HCOUNTER)(ULONG_PTR)0x55;
    check("no object", PdhAddCounterW(q, L"\\Toaster\\Slices", 0, &x), PDH_CSTATUS_NO_OBJECT);
    check("no memory counter", PdhAddCounterW(q, L"\\Memory\\Available Bytes", 0, &x), PDH_CSTATUS_NO_OBJECT);
    check("no counter", PdhAddCounterW(q, L"\\Processor(_Total)\\Slices", 0, &x), PDH_CSTATUS_NO_COUNTER);
    check("another machine", PdhAddCounterW(q, L"\\\\no-such-pc\\System\\Threads", 0, &x), PDH_CSTATUS_NO_MACHINE);
    check("no path", PdhAddCounterW(q, L"", 0, &x), PDH_CSTATUS_NO_COUNTERNAME);
    check("no backslash", PdhAddCounterW(q, L"System", 0, &x), PDH_CSTATUS_BAD_COUNTERNAME);
    check("open bracket", PdhAddCounterW(q, L"\\Processor(0\\% Idle Time", 0, &x), PDH_CSTATUS_BAD_COUNTERNAME);
    check("many", PdhAddCounterW(q, L"\\Processor(*)\\% Idle Time", 0, &x), PDH_NOT_IMPLEMENTED);
    check("NULL path", PdhAddCounterW(q, NULL, 0, &x), PDH_INVALID_ARGUMENT);
    check("no place", PdhAddCounterW(q, L"\\System\\Threads", 0, NULL), PDH_INVALID_ARGUMENT);
    check("no query", PdhAddCounterW((PDH_HQUERY)(ULONG_PTR)0x1234, L"\\System\\Threads", 0, &x), PDH_INVALID_HANDLE);

    check("before a reading", PdhGetFormattedCounterValue(total, PDH_FMT_DOUBLE, NULL, &v), PDH_INVALID_DATA);
    truth("its status", v.CStatus == PDH_CSTATUS_INVALID_DATA);
    check("collect", PdhCollectQueryData(q), ERROR_SUCCESS);
    check("one reading", PdhGetFormattedCounterValue(total, PDH_FMT_DOUBLE, NULL, &v), PDH_INVALID_DATA);
    check("a count at once", PdhGetFormattedCounterValue(id, PDH_FMT_LONG, &type, &v), ERROR_SUCCESS);
    truth("own id's value", v.CStatus == 0 && (DWORD)v.longValue == GetCurrentProcessId() && type == 0x10000);
    burn(400);
    check("collect again", PdhCollectQueryData(q), ERROR_SUCCESS);

    check("total's value", PdhGetFormattedCounterValue(total, PDH_FMT_DOUBLE, &type, &v), ERROR_SUCCESS);
    truth("total's range", v.doubleValue > 0.0 && v.doubleValue <= 100.0 && type == 0x21510500);
    check("idle's value", PdhGetFormattedCounterValue(idle, PDH_FMT_DOUBLE, NULL, &v), ERROR_SUCCESS);
    truth("idle's range", v.doubleValue >= 0.0 && v.doubleValue <= 100.0);
    check("first's value", PdhGetFormattedCounterValue(first, PDH_FMT_LARGE, NULL, &v), ERROR_SUCCESS);
    truth("first's range", v.largeValue >= 0 && v.largeValue <= 100);
    check("own value", PdhGetFormattedCounterValue(own, PDH_FMT_LONG, NULL, &v), ERROR_SUCCESS);
    truth("own range", v.longValue > 20 && v.longValue <= 100);
    check("times 1000", PdhGetFormattedCounterValue(own, PDH_FMT_LONG | PDH_FMT_1000, NULL, &v), ERROR_SUCCESS);
    truth("times 1000's range", v.longValue > 20000 && v.longValue <= 100000);
    check("threads' value", PdhGetFormattedCounterValue(threads, PDH_FMT_LARGE, NULL, &v), ERROR_SUCCESS);
    truth("threads' range", v.largeValue >= 1);
    check("processes' value", PdhGetFormattedCounterValue(processes, PDH_FMT_LARGE, NULL, &v), ERROR_SUCCESS);
    truth("processes' range", v.largeValue >= 1);
    check("no instance", PdhGetFormattedCounterValue(gone, PDH_FMT_LONG, NULL, &v), PDH_INVALID_DATA);
    truth("no instance's status", v.CStatus == PDH_CSTATUS_NO_INSTANCE);
    check("two formats", PdhGetFormattedCounterValue(own, PDH_FMT_LONG | PDH_FMT_LARGE, NULL, &v), PDH_INVALID_ARGUMENT);
    check("no format", PdhGetFormattedCounterValue(own, 0, NULL, &v), PDH_INVALID_ARGUMENT);
    check("no value", PdhGetFormattedCounterValue(own, PDH_FMT_LONG, NULL, NULL), PDH_INVALID_ARGUMENT);

    for (i = 0; i < 4; i++)
        t[i] = CreateThread(NULL, 0, churn, NULL, 0, NULL);
    WaitForMultipleObjects(4, t, TRUE, INFINITE);
    for (i = 0; i < 4; i++) {
        code = 1;
        GetExitCodeThread(t[i], &code);
        truth("queries on four threads", code == 0);
        CloseHandle(t[i]);
    }

    check("remove", PdhRemoveCounter(own), ERROR_SUCCESS);
    check("remove again", PdhRemoveCounter(own), PDH_INVALID_HANDLE);
    check("a removed counter", PdhGetFormattedCounterValue(own, PDH_FMT_LONG, NULL, &v), PDH_INVALID_HANDLE);
    check("close", PdhCloseQuery(q), ERROR_SUCCESS);
    check("close again", PdhCloseQuery(q), PDH_INVALID_HANDLE);
    check("its counters", PdhRemoveCounter(total), PDH_INVALID_HANDLE);
    check("collect a closed one", PdhCollectQueryData(q), PDH_INVALID_HANDLE);
    check("close NULL", PdhCloseQuery(NULL), PDH_INVALID_HANDLE);
    check("close the other", PdhCloseQuery(other), ERROR_SUCCESS);
    printf(failed ? "%d checks failed\n" : "all checks passed\n", failed);
    return failed != 0;
}
