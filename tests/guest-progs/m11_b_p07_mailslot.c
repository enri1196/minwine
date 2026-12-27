// level: crt
//
// M11, D1304: kernel32's mailslot functions. Learn's "Mailslots" pages say
// what the values are; the codes of refused names and of a second mailslot of
// one name, and that a client's handle cannot be set, are inferred (D1304).
#include "m11_b_p07.h"

#define SLOT L"\\\\.\\mailslot\\m11_b_p07\\one"

static HANDLE client(void) {
    return CreateFileW(SLOT, GENERIC_WRITE, FILE_SHARE_READ, NULL, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
}

int main(void) {
    DWORD max, next, count, wait, n = 0;
    char b[100];
    guard();

    BAD(client(), ERROR_FILE_NOT_FOUND);
    HANDLE s = CreateMailslotW(SLOT, 64, 0, NULL);
    check("created", s != INVALID_HANDLE_VALUE);
    DOES(GetMailslotInfo(s, &max, &next, &count, &wait));
    SAME(max, 64);
    SAME(next, MAILSLOT_NO_MESSAGE);
    SAME(count, 0);
    SAME(wait, 0);
    DOES(GetMailslotInfo(s, NULL, NULL, NULL, NULL));

    // Without a message a read of a mailslot with no time-out ends at once.
    FAILS(ReadFile(s, b, sizeof b, &n, NULL), ERROR_SEM_TIMEOUT);

    HANDLE c = client();
    check("opened", c != INVALID_HANDLE_VALUE);
    DOES(WriteFile(c, "first", 5, &n, NULL));
    SAME(n, 5);
    DOES(WriteFile(c, "second one", 10, &n, NULL));
    DOES(GetMailslotInfo(s, NULL, &next, &count, NULL));
    SAME(next, 5);
    SAME(count, 2);
    // A buffer too short leaves the message.
    FAILS(ReadFile(s, b, 3, &n, NULL), ERROR_INSUFFICIENT_BUFFER);
    DOES(ReadFile(s, b, sizeof b, &n, NULL));
    check("the first message", n == 5 && !memcmp(b, "first", 5));
    DOES(GetMailslotInfo(s, NULL, &next, &count, NULL));
    SAME(next, 10);
    SAME(count, 1);
    CloseHandle(c);
    DOES(ReadFile(s, b, sizeof b, &n, NULL));
    check("the second message, its writer gone", n == 10 && !memcmp(b, "second one", 10));

    // The time-out, in milliseconds and without bound.
    DOES(SetMailslotInfo(s, 150));
    DOES(GetMailslotInfo(s, NULL, NULL, NULL, &wait));
    SAME(wait, 150);
    ULONGLONG from = GetTickCount64();
    FAILS(ReadFile(s, b, sizeof b, &n, NULL), ERROR_SEM_TIMEOUT);
    check("it waited", GetTickCount64() - from >= 100);
    DOES(SetMailslotInfo(s, MAILSLOT_WAIT_FOREVER));
    DOES(GetMailslotInfo(s, NULL, NULL, NULL, &wait));
    SAME(wait, MAILSLOT_WAIT_FOREVER);

    // One of a name.
    BAD(CreateMailslotW(SLOT, 0, 0, NULL), ERROR_ALREADY_EXISTS);
    BAD(CreateMailslotA("\\\\.\\MAILSLOT\\M11_B_P07\\ONE", 0, 0, NULL), ERROR_ALREADY_EXISTS);
    DOES(CloseHandle(s));
    BAD(client(), ERROR_FILE_NOT_FOUND);

    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    s = CreateMailslotA("\\\\.\\mailslot\\m11_b_p07\\two", 0, 7, &sa);
    check("created by an ANSI name", s != INVALID_HANDLE_VALUE);
    DWORD flags = 0;
    DOES(GetHandleInformation(s, &flags));
    SAME(flags, HANDLE_FLAG_INHERIT);
    DOES(GetMailslotInfo(s, &max, NULL, NULL, &wait));
    SAME(max, 0);
    SAME(wait, 7);
    CloseHandle(s);

    BAD(CreateMailslotW(L"C:\\not a mailslot", 0, 0, NULL), ERROR_INVALID_NAME);
    BAD(CreateMailslotW(L"\\\\.\\pipe\\m11_b_p07", 0, 0, NULL), ERROR_INVALID_NAME);
    BAD(CreateMailslotW(NULL, 0, 0, NULL), ERROR_PATH_NOT_FOUND);
    BAD(CreateMailslotA(NULL, 0, 0, NULL), ERROR_PATH_NOT_FOUND);
    // A long name: Windows' probe 52106714478 (D1416).
    wchar_t name[320];
    for (int n = 257; n <= 300; n += 43) {
        for (int i = 0; i < n; i++) name[i] = L'n';
        memcpy(name, L"\\\\.\\mailslot\\", 26);
        name[n] = 0;
        s = CreateMailslotW(name, 0, 0, NULL);
        if (n < 260)
            DOES(s != INVALID_HANDLE_VALUE && CloseHandle(s));
        else
            check("a name past MAX_PATH", s == INVALID_HANDLE_VALUE && GetLastError() == ERROR_PATH_NOT_FOUND);
    }
    FAILS(GetMailslotInfo((HANDLE)0x7770, &max, NULL, NULL, NULL), ERROR_INVALID_HANDLE);
    FAILS(SetMailslotInfo((HANDLE)0x7770, 0), ERROR_INVALID_HANDLE);
    HANDLE event = CreateEventW(NULL, 0, 0, NULL);
    FAILS(GetMailslotInfo(event, &max, NULL, NULL, NULL), ERROR_INVALID_HANDLE);
    return leave();
}
