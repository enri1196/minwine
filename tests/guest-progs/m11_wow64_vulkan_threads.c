// arch: x86
// level: crt
//
// M11, D1106, D1154, D1165 and D1169: SuspendThread and TerminateThread on a thread
// of a 32-bit program that is in a call of the 64-bit Vulkan driver.
//
//   waiting    a thread in vkWaitForFences on a fence nothing signals:
//              suspended, it does not go on when the wait's time is over;
//              resumed, it does
//   calling    threads that make short calls all the time, which reach the
//              driver without the gate (D1169): each suspend stops the count,
//              each resume starts it
//   ended      TerminateThread on a thread in the wait: it ends with the
//              code when the driver's call is over (rule), and the driver
//              still works for the others; so does TerminateThread on
//              threads that make short calls
//   recording  10,000 commands into a command buffer, which reach the driver
//              without the gate too
//
// The case compares the number of calls that took the gate
// (MINWINE_VULKAN_GATE_COUNTS): the short ones would add thousands.
//
// Self-checking (oracle = no).
#include "m11_vk.h"

#define LIMIT 20000

static VkResult(VKAPI *wait_fences)(VkDispatchable, uint32_t, const VkHandle *, uint32_t, uint64_t);
static VkResult(VKAPI *fence_status)(VkDispatchable, VkHandle);

typedef struct {
    VkHandle fence;
    uint64_t timeout;
    volatile LONG ready, done, stop, count;
    volatile VkResult result;
} work;

static DWORD WINAPI waits(void *arg) {
    work *w = arg;
    w->ready = 1;
    w->result = wait_fences(device, 1, &w->fence, 1, w->timeout);
    w->done = 1;
    return 3;
}

static DWORD WINAPI calls(void *arg) {
    work *w = arg;
    while (!w->stop) {
        w->result = fence_status(device, w->fence);
        w->count++;
    }
    return w->result == 1 ? 3 : 0;  // VK_NOT_READY
}

static int ended(HANDLE t, DWORD code) {
    DWORD got = 0;
    int ok = WaitForSingleObject(t, LIMIT) == WAIT_OBJECT_0 && GetExitCodeThread(t, &got) && got == code;
    CloseHandle(t);
    return ok;
}

static int until(volatile LONG *flag) {
    for (int i = 0; !*flag && i < LIMIT; i++)
        Sleep(1);
    return *flag != 0;
}

static void recording(void) {
    VkSmallCreateInfo pi = {39, NULL, 0, queue_family};
    VkHandle pool = 0;
    ((Create)device_command("vkCreateCommandPool"))(device, &pi, NULL, &pool);
    VkCommandBufferAllocateInfo bi = {40, NULL, pool, 0, 1};
    VkDispatchable cb = 0;
    ((VkResult(VKAPI *)(VkDispatchable, const void *, VkDispatchable *))device_command("vkAllocateCommandBuffers"))(
        device, &bi, &cb);
    VkSmallCreateInfo begin = {42, NULL, 0, 0};
    int ok = cb && ((VkResult(VKAPI *)(VkDispatchable, const void *))device_command("vkBeginCommandBuffer"))(
                       cb, &begin) == 0;
    void(VKAPI * width)(VkDispatchable, float) = device_command("vkCmdSetLineWidth");
    for (int i = 0; ok && i < 10000; i++)
        width(cb, 1.0f);
    ok = ok && ((VkResult(VKAPI *)(VkDispatchable))device_command("vkEndCommandBuffer"))(cb) == 0;
    check("10,000 commands are recorded", ok);
    ((Destroy)device_command("vkDestroyCommandPool"))(device, pool, NULL);
}

int main(void) {
    if (!setup())
        return fails;
    wait_fences = device_command("vkWaitForFences");
    fence_status = device_command("vkGetFenceStatus");
    VkSmallCreateInfo fi = {8, NULL, 0, 0};
    VkHandle fence = 0;
    check("vkCreateFence", ((Create)device_command("vkCreateFence"))(device, &fi, NULL, &fence) == 0);
    if (fails)
        return fails;

    static work w = {0}, c[2], k = {0};
    w.fence = fence, w.timeout = 700000000;
    HANDLE t = CreateThread(NULL, 0, waits, &w, 0, NULL);
    until(&w.ready);
    Sleep(200);
    check("SuspendThread in the driver", SuspendThread(t) == 0);
    Sleep(1200);
    check("it does not go on after its wait", !w.done);
    check("ResumeThread", ResumeThread(t) == 1);
    check("it goes on", ended(t, 3) && w.done && w.result == VK_TIMEOUT);

    HANDLE s[2];
    for (int i = 0; i < 2; i++) {
        c[i].fence = fence;
        s[i] = CreateThread(NULL, 0, calls, &c[i], 0, NULL);
        until(&c[i].count);
    }
    int stopped = 1, went_on = 1;
    for (int n = 0; n < 50; n++) {
        int i = n % 2;
        SuspendThread(s[i]);
        LONG a = c[i].count;
        Sleep(5);
        stopped &= c[i].count == a;
        ResumeThread(s[i]);
        for (int j = 0; c[i].count == a && j < LIMIT; j++)
            Sleep(1);
        went_on &= c[i].count != a;
    }
    check("a suspended thread makes no calls", stopped);
    check("a resumed one does", went_on);
    c[0].stop = c[1].stop = 1;
    int both = ended(s[0], 3);
    both &= ended(s[1], 3);
    check("both end", both);

    k.fence = fence, k.timeout = 1000000000;
    t = CreateThread(NULL, 0, waits, &k, 0, NULL);
    until(&k.ready);
    Sleep(100);
    check("TerminateThread in the driver", TerminateThread(t, 9));
    check("it ends with the code", ended(t, 9) && !k.done);
    int all = 1;
    for (int n = 0; n < 40; n++) {
        c[0].stop = c[0].count = 0;
        t = CreateThread(NULL, 0, calls, &c[0], 0, NULL);
        until(&c[0].count);
        all &= TerminateThread(t, 9);
        all &= ended(t, 9);
    }
    check("TerminateThread between short calls", all);
    check("the driver still answers", fence_status(device, fence) == 1);
    recording();
    VkResult(VKAPI * idle)(VkDispatchable) = device_command("vkDeviceWaitIdle");
    check("vkDeviceWaitIdle", idle(device) == 0);
    ((Destroy)device_command("vkDestroyFence"))(device, fence, NULL);
    teardown();
    printf("%s: %d failure(s)\n", fails ? "FAIL" : "ok", fails);
    return fails;
}
