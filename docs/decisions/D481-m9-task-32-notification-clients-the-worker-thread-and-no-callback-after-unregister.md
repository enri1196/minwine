# D481. M9 Task 32: notification clients, the worker thread and no callback after unregister

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D484, D490, D507, D512
- **Superseded by:** —

**Decision.** `IMMDeviceEnumerator::RegisterEndpointNotificationCallback`
adds the client to one list for the process. mmdevapi starts its
notification worker on the first registration. The worker is one
process-wide thread made with `CreateThread`. It waits on the event it gave
operation 114's `NOTIFY`, drains `NOTIFICATIONS`, and calls the
registered clients' IMMNotificationClient methods directly, without
marshaling (D320). `UnregisterEndpointNotificationCallback` returns only
once no callback to that client can still run. This follows Microsoft
Learn's pages "IMMDeviceEnumerator::RegisterEndpointNotificationCallback",
"IMMDeviceEnumerator::UnregisterEndpointNotificationCallback",
"IMMNotificationClient" and "IMMNotificationClient::OnDefaultDeviceChanged",
read on 2026-11-28, with D469's rule that guest
callbacks run on guest threads the DLL makes. Delivery cannot be tested
until the `audio-loopback` profile can add and remove a device (slice
5's hotplug key). Until then the callbacks each record gives are marked
**to check**.

**Registration.**
- `Register(NULL)` and `Unregister(NULL)` are `E_POINTER`.
- Unregistering a client that is not registered is `E_NOTFOUND` ("The
  specified notification interface was not found").
- Neither method calls the client's `AddRef` or `Release`: "These methods
  do not call the client's IMMNotificationClient::AddRef and
  IMMNotificationClient::Release implementations".
- The list holds at most 64 registrations. A 65th is `E_OUTOFMEMORY`, the
  page's only failure besides `E_POINTER`.
- The list is the process's, not the enumerator's: a client registered
  through one enumerator is unregistered through any. Releasing an
  enumerator does not end its registrations.
- A second registration of the same pointer adds a second entry, and each
  `Unregister` removes one.
- **To check (r1, `notify-*`):** the second registration, unregistering
  through another enumerator, and what releasing the enumerator does
  (`notify-register-twice`, `notify-unregister-other-enumerator`,
  `notify-refs-b-after-enum-release`).

**The worker.**
- It is made on the first successful registration, never before, so a
  program that never registers has no extra thread.
- It pins mmdevapi (`GetModuleHandleExW` with
  `GET_MODULE_HANDLE_EX_FLAG_PIN`), so its code cannot be unloaded under
  it. It lives until the process ends.
- It enters the MTA (`CoInitializeEx(COINIT_MULTITHREADED)`), so a callback
  may call COM, such as `GetDevice` with the ID it was given. D320
  records that the callbacks run on a worker thread without marshaling.
  Which apartment that thread is in is not documented, and the MTA is
  the one where any object may be called directly.
- It creates an auto-reset event, gives it to `NOTIFY`, and first drains
  and drops what is already queued: those changes happened before anyone
  registered. Then it waits on the event and drains `NOTIFICATIONS`,
  64 records at a time, until the queue is empty.
- It is the only reader of the process's notification queue. Task 33's
  and Task 34's DLLs must not take `NOTIFY` while mmdevapi owns it; a
  later entry shares it if they need device changes.

**No callback after unregister.** The list is guarded by an SRW lock.
- The worker holds it shared while it calls the clients for one record.
- `Register` and `Unregister` take it exclusive. `Unregister` therefore
  waits for a callback that is running, and no later callback can see
  the removed client.

This is what lets a client release its object right after `Unregister`
returns, which the pages require ("release the final reference only after
calling UnregisterEndpointNotificationCallback").

The page's rules for clients make this safe. Callbacks "must be
nonblocking", and a client "should never call
RegisterEndpointNotificationCallback or
UnregisterEndpointNotificationCallback in its implementation of
IMMNotificationClient methods". A client that does so anyway deadlocks
on the lock. That is the deadlock the page warns about, and it is not
detected.

**The callbacks each record gives** (operation 114's kinds, D467). The ID
is the endpoint's (D480 item 1), in a buffer that lives for the call.
- *Added:* `OnDeviceAdded(id)`, then
  `OnDeviceStateChanged(id, DEVICE_STATE_ACTIVE)`. A returning device
  keeps its ID (D472), and its state goes from not present to active.
- *Removed:* `OnDeviceStateChanged(id, DEVICE_STATE_NOTPRESENT)`. The
  endpoint stays in the table, absent (D467), and D480 gives absent
  endpoints that state. `OnDeviceRemoved` means the endpoint left the
  system, which never happens in a minwine process.
- *Default changed:* `OnDefaultDeviceChanged(flow, role, id)` three
  times, for `eConsole`, `eMultimedia` and `eCommunications` in that
  order. The page documents the three calls ("once for each of the three
  device roles") when the default moves, as the three roles do here (D480
  item 3), but not their order. The ID is NULL when there is no default:
  the page's rule when "no other device is available to assume that
  role".
- *Format changed:* no callback until the mix-format property exists
  (slice 4). It is then `OnPropertyValueChanged` with
  `PKEY_AudioEngine_DeviceFormat`.
- *Lost* (the queue overflowed, D467): no callback, and one
  `mmdevapi: notifications lost` log line. No callback can name what was
  lost.
- **To check (slice 5's hotplug run and a native observation):** the
  methods and their order for an added, a removed and a returning
  device, and the role order.

**Rules out.**
- A callback from a host thread, or into a client after its `Unregister`
  returned.
- `AddRef` or `Release` on a client by the registration methods.
- Delivering changes that happened before the first registration.
