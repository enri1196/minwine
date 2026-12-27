// level: crt
// link: setupapi cfgmgr32
//
// M11 (D1359): setupapi's device information sets at their edges, over the
// scripted HID devices of its case (MINWINE_TEST_HID, D944), which it changes
// itself while it runs. m11_wow64_setupapi_edges builds it for x86.
//
//   sets      more sets than 64, a handle whose set is gone, sets in one another
//   threads   two threads that destroy one set, one that adds to a set while
//             another destroys it
//   plugs     a set keeps its devices when one is unplugged or plugged in, and a
//             device keeps its number
//   names     the enumerator, as a name and as a device instance id
//
// Self-checking (D49, oracle = no): "FAIL" for each difference, the count as the
// exit code. What Learn does not say is minwine's (inferred). With arguments,
// only those groups run.

#include <windows.h>
#include <setupapi.h>
#include <cfgmgr32.h>
#include <stdio.h>
#include <string.h>

static int oks, fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    ok ? oks++ : fails++;
}

static const GUID hids = {0x4D1E55B2, 0xF16F, 0x11CF, {0x88, 0xCB, 0x00, 0x11, 0x11, 0x00, 0x00, 0x30}};
static const GUID hid_class = {0x745a17a0, 0x74d3, 0x11d0, {0xb6, 0xfe, 0x00, 0xa0, 0xc9, 0x0f, 0x57, 0xda}};
static const GUID nothing = {0x12345678, 1, 2, {3, 4, 5, 6, 7, 8, 9, 10}};

#define INTERFACES (DIGCF_PRESENT | DIGCF_DEVICEINTERFACE)

// ------------------------------------------------------------ the script

// A mouse, a joystick and a pad: their products are 1, 2 and 3.
static void plug(int first, int second, int third) {
    int here[3] = {first, second, third};
    HANDLE f = CreateFileA("hid.new", GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    for (int i = 0; i < 3; i++) {
        char text[300];
        DWORD n;
        if (!here[i])
            continue;
        sprintf(text,
                "device\nbus 3\nvendor 1234\nproduct 000%d\nversion 0100\nphys port-%d\n"
                "descriptor 05 01 09 0%d A1 01 09 30 09 31 15 00 26 FF 00 75 08 95 02 81 02 C0\n",
                i + 1, i, i == 0 ? 2 : i + 3);
        WriteFile(f, text, strlen(text), &n, NULL);
    }
    CloseHandle(f);
    MoveFileExA("hid.new", "hid.txt", MOVEFILE_REPLACE_EXISTING);
}

// ------------------------------------------------------------ what a set has

typedef struct {
    int count;
    DEVINST inst[8];
    WCHAR id[8][200], path[8][200];
} Devices;

static void list(HDEVINFO set, Devices *d) {
    memset(d, 0, sizeof *d);
    for (; d->count < 8; d->count++) {
        SP_DEVICE_INTERFACE_DATA i = {sizeof i};
        SP_DEVINFO_DATA dev = {sizeof dev};
        union {
            SP_DEVICE_INTERFACE_DETAIL_DATA_W d;
            BYTE room[600];
        } u;
        u.d.cbSize = sizeof u.d;
        if (!SetupDiEnumDeviceInterfaces(set, NULL, &hids, d->count, &i) ||
            !SetupDiGetDeviceInterfaceDetailW(set, &i, &u.d, sizeof u, NULL, &dev) ||
            !SetupDiGetDeviceInstanceIdW(set, &dev, d->id[d->count], 200, NULL))
            break;
        d->inst[d->count] = dev.DevInst;
        wcscpy(d->path[d->count], u.d.DevicePath);
    }
}

static int product(const WCHAR *id) {
    const WCHAR *p = wcsstr(id, L"PID_000");
    return p ? p[7] - L'0' : 0;
}

// The products a set has, in order, as decimal digits.
static int products(HDEVINFO set) {
    Devices d;
    int n = 0;
    list(set, &d);
    for (int i = 0; i < d.count; i++)
        n = 10 * n + product(d.id[i]);
    return n;
}

static int live(HDEVINFO set) {
    SP_DEVINFO_DATA d = {sizeof d};
    SetLastError(0);
    return SetupDiEnumDeviceInfo(set, 0, &d) || GetLastError() != ERROR_INVALID_HANDLE;
}

// ------------------------------------------------------------ sets

static void sets(void) {
    enum { MANY = 300 };
    static HDEVINFO s[MANY];
    int made = 0, distinct = 1, there = 1, gone = 1;

    for (int i = 0; i < MANY; i++) {
        s[i] = SetupDiGetClassDevsW(&hids, NULL, NULL, INTERFACES);
        made += s[i] != INVALID_HANDLE_VALUE;
        for (int j = 0; j < i; j++)
            distinct &= s[i] != s[j];
    }
    printf("  %d of %d sets\n", made, MANY);
    check("as many sets as the program makes", made == MANY);
    check("each with a handle of its own", distinct);
    HDEVINFO more = SetupDiGetClassDevsExW(&hid_class, NULL, NULL, DIGCF_PRESENT, s[0], NULL, NULL);
    check("devices for a set when there are many", more == s[0]);
    for (int i = 0; i < MANY; i++)
        there &= products(s[i]) == 123;
    check("each with the devices", there);
    for (int i = 0; i < MANY; i++)
        gone &= SetupDiDestroyDeviceInfoList(s[i]) && !live(s[i]);
    check("each gone when it is destroyed", gone);

    HDEVINFO old = SetupDiGetClassDevsW(&hids, NULL, NULL, INTERFACES);
    SetupDiDestroyDeviceInfoList(old);
    HDEVINFO new = SetupDiGetClassDevsW(&hids, NULL, NULL, INTERFACES);
    check("a handle whose set is gone names no newer set", !live(old));
    SetLastError(0);
    check("and destroys none", !SetupDiDestroyDeviceInfoList(old) && GetLastError() == ERROR_INVALID_HANDLE && live(new));
    SetupDiDestroyDeviceInfoList(new);

    HDEVINFO into = SetupDiGetClassDevsW(&nothing, NULL, NULL, INTERFACES);
    check("a class without devices", into != INVALID_HANDLE_VALUE && products(into) == 0);
    check("devices for a set that has none",
          SetupDiGetClassDevsExW(&hids, NULL, NULL, INTERFACES, into, NULL, NULL) == into && products(into) == 123);
    check("the same ones again",
          SetupDiGetClassDevsExW(&hids, NULL, NULL, INTERFACES, into, NULL, NULL) == into && products(into) == 123);
    SetupDiDestroyDeviceInfoList(into);
    SetLastError(0);
    check("devices for a set that is gone",
          SetupDiGetClassDevsExW(&hids, NULL, NULL, INTERFACES, into, NULL, NULL) == INVALID_HANDLE_VALUE &&
              GetLastError() == ERROR_INVALID_HANDLE);
    const DWORD_PTR forged[] = {0, 1, 4, 8, 0x1234, 0x10000, 0x10001, 0x7fffffff, 0x80000001, (DWORD_PTR)-2, (DWORD_PTR)-1};
    int none = 1;
    for (int i = 0; i < (int)(sizeof forged / sizeof *forged); i++)
        none &= !live((HDEVINFO)forged[i]) && !SetupDiDestroyDeviceInfoList((HDEVINFO)forged[i]);
    check("handles that never were", none);
}

// ------------------------------------------------------------ threads

static volatile LONG step, destroyed;
static HDEVINFO volatile shared;
enum { ROUNDS = 3000 };

// Wait until all three threads are at `n`.
static void meet(int n) {
    InterlockedIncrement(&step);
    while (step < 3 * n)
        YieldProcessor();
}

static DWORD WINAPI destroys(void *p) {
    for (int i = 0; i < ROUNDS; i++) {
        meet(3 * i + 1);
        meet(3 * i + 2);
        if (SetupDiDestroyDeviceInfoList(shared))
            InterlockedIncrement(&destroyed);
        meet(3 * i + 3);
    }
    return p != NULL;
}

static DWORD WINAPI adds(void *p) {
    for (int i = 0; i < ROUNDS; i++) {
        meet(3 * i + 1);
        meet(3 * i + 2);
        SetupDiGetClassDevsExW(&nothing, NULL, NULL, INTERFACES, shared, NULL, NULL);
        meet(3 * i + 3);
    }
    return p != NULL;
}

// `other` against a thread that destroys the set.
static void against(LPTHREAD_START_ROUTINE other, int *once, int *gone, int *mine) {
    HANDLE t[2];
    step = 0;
    t[0] = CreateThread(NULL, 0, destroys, NULL, 0, NULL);
    t[1] = CreateThread(NULL, 0, other, NULL, 0, NULL);
    for (int i = 0; i < ROUNDS; i++) {
        meet(3 * i + 1);
        destroyed = 0;
        shared = SetupDiGetClassDevsW(&nothing, NULL, NULL, INTERFACES);
        meet(3 * i + 2);
        HDEVINFO own = SetupDiGetClassDevsW(&nothing, NULL, NULL, INTERFACES);
        meet(3 * i + 3);
        *once += destroyed == 1;
        *gone += !live(shared);
        *mine += live(own) && SetupDiDestroyDeviceInfoList(own);
        while (live(shared) && SetupDiDestroyDeviceInfoList(shared))
            ;
    }
    WaitForMultipleObjects(2, t, TRUE, INFINITE);
    printf("  destroyed once %d, gone %d, another's kept %d, of %d\n", *once, *gone, *mine, ROUNDS);
}

static void threads(void) {
    int once = 0, gone = 0, mine = 0;
    against(destroys, &once, &gone, &mine);
    check("of two threads that destroy a set, one does", once == ROUNDS);
    check("the set is gone", gone == ROUNDS);
    check("and no other thread's", mine == ROUNDS);
    once = gone = mine = 0;
    against(adds, &once, &gone, &mine);
    check("a set that is destroyed while devices are added stays gone", once == ROUNDS && gone == ROUNDS);
    check("and no other thread's is", mine == ROUNDS);
}

// ------------------------------------------------------------ plugs

static void plugs(void) {
    static Devices before, after, fresh;
    WCHAR id[200];

    plug(1, 1, 1);
    HDEVINFO set = SetupDiGetClassDevsW(&hids, NULL, NULL, INTERFACES);
    list(set, &before);
    check("three devices", before.count == 3 && products(set) == 123);

    plug(0, 1, 1);
    HDEVINFO less = SetupDiGetClassDevsW(&hids, NULL, NULL, INTERFACES);
    list(less, &fresh);
    check("a new set without the unplugged one", products(less) == 23);
    list(set, &after);
    check("the older set as it was", !memcmp(&before, &after, sizeof before));
    check("the others' numbers stay", fresh.inst[0] == before.inst[1] && fresh.inst[1] == before.inst[2]);
    check("and name the same devices", CM_Get_Device_IDW(before.inst[1], id, 200, 0) == CR_SUCCESS &&
                                           !wcscmp(id, before.id[1]) &&
                                           CM_Get_Device_IDW(before.inst[2], id, 200, 0) == CR_SUCCESS &&
                                           !wcscmp(id, before.id[2]));
    SP_DEVINFO_DATA dev = {sizeof dev};
    dev.DevInst = before.inst[0];
    SetLastError(0);
    check("no unplugged device in the new set",
          !SetupDiGetDeviceInstanceIdW(less, &dev, id, 200, NULL) && GetLastError() == ERROR_INVALID_PARAMETER);

    plug(1, 1, 1);
    HDEVINFO again = SetupDiGetClassDevsW(&hids, NULL, NULL, INTERFACES);
    list(again, &fresh);
    check("the same numbers after it is plugged in again", !memcmp(&before, &fresh, sizeof before));
    check("not in the set from before", products(less) == 23);
    SetupDiDestroyDeviceInfoList(set);
    SetupDiDestroyDeviceInfoList(less);

    // A device goes while a set is being gone through.
    int seen = 0;
    for (int i = 0;; i++) {
        SP_DEVICE_INTERFACE_DATA data = {sizeof data};
        SP_DEVINFO_DATA d = {sizeof d};
        if (!SetupDiEnumDeviceInterfaces(again, NULL, &hids, i, &data))
            break;
        plug(i > 0, 1, 1);
        CloseHandle(CreateFileW(L"\\\\?\\hid#nothing", 0, 0, NULL, OPEN_EXISTING, 0, NULL)); // lists them again
        SetupDiGetDeviceInterfaceDetailW(again, &data, NULL, 0, NULL, &d);
        id[0] = 0;
        SetupDiGetDeviceInstanceIdW(again, &d, id, 200, NULL);
        seen = 10 * seen + product(id);
    }
    printf("  gone through: %d\n", seen);
    check("each once while one goes and comes", seen == 123);
    SetupDiDestroyDeviceInfoList(again);
    plug(1, 1, 1);
}

// ------------------------------------------------------------ names

static int with(const WCHAR *name, const GUID *class, DWORD flags) {
    char a[200] = "";
    if (name)
        WideCharToMultiByte(CP_ACP, 0, name, -1, a, 200, NULL, NULL);
    HDEVINFO w = SetupDiGetClassDevsW(class, name, NULL, flags);
    HDEVINFO s = SetupDiGetClassDevsA(class, name ? a : NULL, NULL, flags);
    SP_DEVINFO_DATA d = {sizeof d};
    int n = 0, m = 0;
    while (SetupDiEnumDeviceInfo(w, n, &d))
        n++;
    while (SetupDiEnumDeviceInfo(s, m, &d))
        m++;
    SetupDiDestroyDeviceInfoList(w);
    SetupDiDestroyDeviceInfoList(s);
    return n == m ? n : -1;
}

static void names(void) {
    static Devices all;
    HDEVINFO set = SetupDiGetClassDevsW(&hids, NULL, NULL, INTERFACES);
    list(set, &all);
    SetupDiDestroyDeviceInfoList(set);
    check("no enumerator", with(NULL, &hids, INTERFACES) == 3);
    check("the enumerator HID", with(L"HID", NULL, DIGCF_PRESENT | DIGCF_ALLCLASSES) == 3);
    check("in small letters", with(L"hid", &hid_class, DIGCF_PRESENT) == 3);
    check("the enumerator USB", with(L"USB", NULL, DIGCF_PRESENT | DIGCF_ALLCLASSES) == 0);
    check("HID of a class that has none", with(L"HID", &nothing, DIGCF_PRESENT) == 0);
    check("the start of an enumerator", with(L"HI", &hid_class, DIGCF_PRESENT) == 0);
    check("a device instance id", with(all.id[1], &hids, INTERFACES) == 1);
    all.id[1][wcslen(all.id[1]) - 1] ^= 1;
    check("one of no device", with(all.id[1], &hids, INTERFACES) == 0);
}

int main(int argc, char **argv) {
    static const struct {
        const char *name;
        void (*run)(void);
    } groups[] = {{"sets", sets}, {"threads", threads}, {"plugs", plugs}, {"names", names}};
    setvbuf(stdout, NULL, _IONBF, 0);
    plug(1, 1, 1);
    for (int g = 0; g < 4; g++) {
        int run = argc < 2;
        for (int i = 1; i < argc; i++)
            run |= !strcmp(argv[i], groups[g].name);
        if (run)
            groups[g].run();
    }
    printf("m11 setupapi edges: %d ok, %d failures\n", oks, fails);
    return fails;
}
