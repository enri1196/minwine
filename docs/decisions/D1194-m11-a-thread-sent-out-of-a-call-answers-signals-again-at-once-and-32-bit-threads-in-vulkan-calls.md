# D1194. M11: a thread sent out of a call answers signals again at once; 32-bit threads in direct Vulkan calls (amends D1106, D1169, D1190)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**The park signal's handler ends the settling of a thread as it applies the
registers `SetThreadContext` gave it.** Until now the settling thread did that
itself, just before it raised the signal. A signal of another thread could
come first.

## The defect

A 64-bit thread that leaves a call with changed registers (D1106) sends itself
the park signal, and the handler puts the registers into the signal frame. In
`go_on_changed` the registers are published, then `SETTLING` is cleared, then
the signal is sent. While `SETTLING` is set the handler answers nothing,
because `settle` looks at the requests itself.

When the signal of a `SuspendThread` arrived between the first step and the
second, its handler applied the registers and then returned for `SETTLING`.
The thread went on in the program with `SETTLING` set for good: it answered
no signal until its next gate call. A thread that then makes no gate call
(it computes, or it calls the host's Vulkan driver directly, D827) could never
be suspended, read or ended, and the thread that asked waited forever.

It was found with `m11_vulkan_context`, which hung about once in 20 runs. The
unit test `a_thread_sent_out_of_a_call_answers_at_once` hung within three runs
of 30,000 rounds each before the change. The defect is as old as D1106. The
32-bit path (D1190) raises no signal and does not have it.

## 32-bit threads in a direct Vulkan call

D1169 lets 32-bit code reach the driver without the gate, after D1190 was
written. The states of D1190's table that it adds:

| Where the thread is | Registers reported | A changed context takes effect |
|---|---|---|
| The 32-bit half of the page's Vulkan entry | as state 1: all, with EIP on the transition page, as in state 2 | at once; the call is never made |
| Its 64-bit half, either way | none: asked again, as states 3 and 5 | not yet |
| The driver | none until the driver returns; then those of the gate call that vulkan-1.dll makes for the stop, as state 4 | as state 4: once, as that call leaves. The Vulkan command has run, and its result is lost only when the change moves EIP |

- So `GetThreadContext` on a thread in `vkWaitForFences` waits as long as the
  driver does, for both architectures. Windows answers at once (inferred: a
  Windows driver waits in the kernel, where a thread can be read). minwine
  cannot: the registers of the program are in the driver's hands, wherever
  its compiler saved them.
- The trap flag set at the page's Vulkan entry is dropped, as for a 64-bit
  direct call: that call does not step as one instruction (D982 speaks of the
  gate).

`m11_vulkan_context` and `m11_wow64_vulkan_context` check all of it: a thread
that waits in the driver is read, written back and sent elsewhere, and one
that calls the driver all the time is read and changed 6,000 times. No call
loses its result, and each change takes effect once.
