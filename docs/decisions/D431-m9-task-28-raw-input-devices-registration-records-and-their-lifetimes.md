# D431. M9 Task 28: raw input: devices, registration, records and their lifetimes

- **Status:** active
- **Recorded:** 2026-11-24
- **Milestone:** M9
- **Amended by:** D1208
- **Superseded by:** —

**Decision.** Raw input serves Windows' structures and rules from native
probe runs r1 to r3 (D429's evidence), within D428's scope:
- the mouse and the keyboard of each seat, as SDL reports them;
- motion as unaccelerated deltas while SDL relative mode is on;
- motion as absolute virtual-desktop positions otherwise.

Records are kept in generation-checked slots per thread. A handle
becomes readable when its WM_INPUT is removed, and stays readable until
the thread's next retrieval. A stale handle fails as Windows fails.

**Decision: devices.**
- *GetRawInputDeviceList* reports one mouse (RIM_TYPEMOUSE) and one
  keyboard (RIM_TYPEKEYBOARD) per seat that SDL reports as having one.
  No HID devices are reported: SDL gives no device-level access (D428).
  - Handles are minwine's own values, `0x2_0000 | n`, stable for the
    seat's life. They are not HMONITORs (`0x1_0000 | n`, D340) and not
    pointers.
  - The size query answers 0 with the count. A cbSize other than 16 is
    -1 with 87; a null count is -1 with 998. A short buffer is -1 with
    ERROR_INSUFFICIENT_BUFFER (122) and the count needed (r1 `ridl-*`).
- *GetRawInputDeviceInfo(A/W)* answers as r1 shows:
  - RIDI_DEVICENAME: an interface path,
    `\\?\minwine#mouse#seat0#{378de44c-56ef-11d1-bc8c-00a0c91405dd}`
    (or `#keyboard#` with `{884b96c3-56ef-11d1-bc8c-00a0c91405dd}`);
    these are GUID_DEVINTERFACE_MOUSE and _KEYBOARD, and no vendor or
    product id is invented.
    - Its size is in characters. The A function reports twice the
      character count, as r1's A sizes are (`ridi-name-chars-a-mouse
      208` against 104).
    - A short buffer is -1 with 122 and the size.
  - RIDI_DEVICEINFO: RID_DEVICE_INFO of 32 bytes; a cbSize of 0 is
    accepted (r1 `ridi-info-cbsize0`). A short size is -1 with 122.
    - Mouse: dwId 256, 5 buttons, sample rate 0, horizontal wheel per
      D429.
    - Keyboard: type 81, subtype 0, mode 1, 12 function keys, 3
      indicators, 101 keys (r1's HID values).
  - RIDI_PREPARSEDDATA: 0 bytes, answer 0.
  - An unknown command is -1 with 87. A bad or null handle is -1 with
    ERROR_INVALID_HANDLE (6).

**Decision: registration** (RegisterRawInputDevices,
GetRegisteredRawInputDevices; r1 `reg-*`).
- *Per process.* A usage page and usage pair has one entry, replaced by a
  new registration.
- *The call is all or nothing.* A bad entry fails the call and changes
  nothing (`reg-two-one-bad`).
- *Errors:*
  - cbSize not 16, a null array, or a count of 0: 87.
  - Usage page 0, or usage 0 without RIDEV_PAGEONLY: 87.
  - RIDEV_PAGEONLY with a usage: 87.
  - RIDEV_REMOVE with a window: 87.
  - RIDEV_EXCLUDE with a window: 87.
  - RIDEV_INPUTSINK without a window: 87.
  - A window that does not exist: 87.
  - Unknown flags: 1004.
  - RIDEV_CAPTUREMOUSE without both RIDEV_NOLEGACY and a window: 1004.
  - RIDEV_NOHOTKEYS or RIDEV_APPKEYS on the mouse: 1004.
  - RIDEV_APPKEYS without RIDEV_NOLEGACY: 1004.
- *Accepted:* EXINPUTSINK, the CAPTUREMOUSE and NOLEGACY pair on the
  keyboard, a window of another thread of the process, any HID page
  (gamepads 1/4 and 1/5 with INPUTSINK and DEVNOTIFY, vendor pages).
  Removing a pair that is not registered is TRUE.
- *Lifetime of an entry.* A registration whose window is destroyed stays
  listed (`reg-list-after-destroy-target`). One whose window's thread
  ends is removed (`reg-list-other-thread-gone`). All go with the
  process.
- *Limits.* INPUTSINK and EXINPUTSINK register, and input still comes
  only while the process holds the pointer or the keyboard. The first
  such registration logs `restriction raw-input-background absent`
  (D432's row). HID usages register and never report a device or input.

**Decision: delivery.**
- *When.* Raw input is delivered while the process holds the focus of the
  device's kind: the pointer over its surfaces, or SDL relative mode for
  the mouse; the keyboard focus for the keyboard. It goes to the
  registered window, or, without one, to the foreground state's focus
  window (r1 `t-raw-target0-focus-child`: C). Any window of the process
  takes it while any window of the process is foreground, with wParam
  RIM_INPUT (0) (r1 `t-raw-target-a-foreground-b`). RIM_INPUTSINK (1)
  never occurs, since nothing is delivered in the background.
- *Order.* WM_INPUT comes before the legacy message made from the same
  event (r1 `t-raw-click`, r2 `t-raw-key-a`). QS_RAWINPUT (0x400) is set
  (r1 `raw-status-after-move` 0x4000400).
- *RIDEV_NOLEGACY* stops the legacy messages of that device kind for the
  process while the registration holds: r1 `t-raw-nolegacy-click-move`
  had no WM_LBUTTONDOWN or WM_MOUSEMOVE; r2 `t-raw-key-nolegacy` had no
  WM_KEYDOWN. The key state and the cursor still follow.
- *RIDEV_DEVNOTIFY* posts WM_INPUT_DEVICE_CHANGE(GIDC_ARRIVAL (1),
  handle) for each present device of the kind at registration (r1
  `t-raw-devnotify`: one). Later arrivals post it too, and removals post
  GIDC_REMOVAL (2), from SDL's device events.

**Decision: the records** (RAWINPUTHEADER 24 bytes; RAWMOUSE 24, a
mouse record 48; RAWKEYBOARD 16, a keyboard record 40; r1 `n48`, `n40`).
- *Mouse.*
  - In relative mode: usFlags MOUSE_MOVE_RELATIVE (0), with lLastX and
    lLastY from SDL's unaccelerated deltas. Fractions are carried to the
    next record, so the sum is exact.
  - Otherwise: usFlags MOUSE_MOVE_ABSOLUTE | MOUSE_VIRTUAL_DESKTOP (3),
    with lLastX and lLastY the pointer's place on the virtual screen
    normalized to 0..65535. This is the form Windows gives an absolute
    device (r1 `t-raw-abs`: f0x3, in range). Accelerated positions are
    never presented as relative motion.
  - usButtonFlags RI_MOUSE_LEFT_BUTTON_DOWN 0x1 and UP 0x2, right 0x4
    and 0x8, middle 0x10 and 0x20, X1 0x40 and 0x80, X2 0x100 and 0x200,
    wheel 0x400 and horizontal wheel 0x800, with usButtonData the signed
    delta (r1 `t-raw-buttons`, `t-raw-wheel`). The raw wheel is not
    coalesced: one record per SDL wheel event.
  - ulRawButtons 0, ulExtraInformation 0.
  - hDevice is the seat's mouse. Windows gives injected input 0; minwine
    has none.
- *Keyboard.* From the key path (D406): MakeCode the set-1 code without
  its prefix; Flags RI_KEY_BREAK (1), RI_KEY_E0 (2) and RI_KEY_E1 (4); the
  virtual key; the key message (r1 `t-raw-key-rctrl`: mk 0x1d, f 0x2 and
  0x3, vk 0x11). Repeats send a record each.

**Decision: HRAWINPUT and lifetimes.**
- *The handle.* A record lives in a per-thread slot. Its handle packs the
  slot and a generation, never 0, and is checked against both on every
  use. A handle from another thread is invalid.
- *When it can be read.* r1 `life-*`:
  - a WM_INPUT only peeked with PM_NOREMOVE has a handle that does not
    read yet (-1, 6);
  - once the message is removed, the record reads, again and again;
  - it still reads inside the window procedure after DefWindowProc, and
    after DispatchMessage;
  - the thread's next retrieval of any message ends it (-1, 6).

  A record whose WM_INPUT is never retrieved ends when the thread's queue
  ends.
- *GetRawInputData.* A header size other than 24 is -1 with 87; a stale
  or foreign handle is -1 with 6; an unknown command is -1 with 87. With
  no buffer it answers 0 and the size. A short buffer is -1 with 122 and
  the size. RID_HEADER copies the header only.
- *GetRawInputBuffer* takes the calling thread's records whose WM_INPUT
  has not been retrieved, oldest first. It writes as many as fit, each
  aligned to 8 bytes (NEXTRAWINPUTBLOCK, step 48 for the mouse), and
  removes their WM_INPUT messages (r1 `rib-*`).
  - It answers the count.
  - The size query with no buffer answers 0 and the size of the first
    record.
  - A buffer too small for the first record is -1 with 122 and that size.
  - A header size other than 24, or a null size, is -1 with 87.
  - QS_RAWINPUT stays reported until the next retrieval, as r1 shows
    (`rib-status-after 0x400`).

**ABI.** Raw input is operation 107's selectors (D432 lists the
operation), with records copied into guest buffers by the host.

**Rules out:** device names or ids from real hardware or Windows;
reconstructing relative motion from absolute positions; a record freed by
DefWindowProc; background raw input presented as delivered.
