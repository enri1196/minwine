# D1221. M11: a thread-pool wait whose handle is closed is lost and stops nothing else

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1266
- **Superseded by:** —

**Decision.** When a program closes a handle on which a thread-pool wait is armed, that wait is lost: ntdll's wait thread waits for the handle no more, and only the wait's own timeout still ends it. The thread's other waits go on.

## Context

Learn leaves closing a handle during a wait undefined (`RegisterWaitForSingleObject`, "If this handle is closed while the wait is still pending, the function's behavior is undefined"). minwine's wait thread passes up to 63 handles and its own event to one `NtWaitForMultipleObjects`. With one of them closed the call failed at once, and the thread called it again at once: it used a whole core, and none of the thread's other waits, whoever armed them, ever fired. This was reproduced with `m11_pool_closed` in both widths.

## What happens now

- After a failed wait the thread tests each handle alone. A signaled one fires. One that cannot be waited for is marked lost.
- A lost wait stays armed: `TpWaitForWait`, `TpReleaseWait`, `UnregisterWaitEx` and arming it again work on it as before.
- If the thread's own wake event was closed, it gets a new one. If nothing explains the failure, the thread rests 10 ms before the next try.

## Ruled out

- Waiting on a duplicate of the handle. The object would outlive the program's last handle: a file would stay open and a named object would stay in the namespace, both of which programs can see.

## Not observed

Whether Windows still runs the callback when the object is signaled after the handle is closed, through another handle to it. It probably keeps a reference to the object (inferred). The programs print it as `observe signaled-after-close-runs`; here it does not run.

A handle value closed and given out again before the thread looks is waited on as the new object. That is so for any wait by handle value.

## Coverage

`m11_pool_closed` and `m11_wow64_pool_closed`, self-checking.
