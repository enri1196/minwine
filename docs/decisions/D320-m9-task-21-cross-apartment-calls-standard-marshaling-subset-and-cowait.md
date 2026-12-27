# D320. M9 Task 21: cross-apartment calls: the standard marshaling subset, call queues and CoWait

- **Status:** active
- **Recorded:** 2026-11-15
- **Milestone:** M9
- **Amended by:** D322, D333, D1481
- **Superseded by:** —

**Decision.** combase marshals interface pointers between apartments of
one process with standard marshaling for four interfaces only:
IUnknown (remote `QueryInterface`, `AddRef`, `Release`), IClassFactory,
ISequentialStream and IStream. The user chose this subset on 2026-11-15
(Windows has built-in proxies for all four, so native runs check every
result). Proxies and stubs are original, hand-written per interface: a
proxy method packs its arguments into a call record, the call runs on the
object's apartment, and interface pointers among the results (a created
object, a cloned stream) are marshaled back the same way. There is no
rpcrt4, no NDR engine and no type library marshaler; any other interface
is refused as Windows refuses one without a registered proxy/stub. The
ledger's private row `minwine-private com-marshal-bridge` is this
in-process bridge plus the pump hook below; it needs no NT call. Values
are from the native probe runs r3 to r5
(`docs/m9-evidence/task21-com-probe-r{3,4,5}-windows/`).

**Marshal data.** `CoMarshalInterface` writes Windows' OBJREF shape: the
signature `MEOW`, flags `OBJREF_STANDARD`, the IID, then a STDOBJREF
(flags, public references, OXID, OID, IPID) and an empty resolver
address: 68 bytes (the `MSHCTX_DIFFERENTMACHINE` form, 196 bytes on
Windows, is not produced). Normal marshaling carries 5 public references,
the table forms 0, `MSHLFLAGS_TABLEWEAK` sets flag 1 and
`MSHLFLAGS_NOPING` flag 0x1000. The OXID, OID and IPID are combase's own
per-process numbers naming its apartment and stub tables; they mean
nothing outside the process, and `MSHCTX_LOCAL`, `NOSHAREDMEM` and
`DIFFERENTMACHINE` contexts are accepted and produce the in-process form,
which nothing outside the process can use (DCOM is out, D318). A context
or flag outside the defined ones is `E_INVALIDARG`, as are a NULL stream
or object; the calling thread needs an apartment (the implicit MTA
counts), else `CO_E_NOTINITIALIZED`. Normal marshaling holds one reference
on the object until the data is unmarshaled or `CoReleaseMarshalData`
releases it (a second release does nothing, `S_OK`); table-strong data
unmarshals any number of times until released.

**Unmarshaling.** In the object's own apartment the object itself is
returned. Elsewhere, the result is a proxy: one proxy manager per object
and apartment, so `QueryInterface(IID_IUnknown)` on any of its
interfaces gives the same pointer, and interfaces already obtained are
answered without a call. A remote `QueryInterface` runs on the object's
apartment; an interface outside the subset is `E_NOINTERFACE` there (the
object is asked and its answer released), and `REGDB_E_IIDNOTREG` when it
must be marshaled as data (`CoMarshalInterface` of such an IID, a factory
creating one, a neutral proxy's QueryInterface, D319). The proxy also
answers IMarshal and IClientSecurity: `CoQueryProxyBlanket` reports
authentication 10 (`RPC_C_AUTHN_WINNT`), authorization 0, level 6
(`RPC_C_AUTHN_LEVEL_PKT_PRIVACY`), impersonation 2 (`IDENTIFY`) and no
capabilities; `CoSetProxyBlanket` succeeds and changes nothing a process
can observe; both are `E_NOINTERFACE` on an object that is not a proxy.
Data that is not an OBJREF is `RPC_E_INVALID_OBJREF` (`0x8001011D`); a
stream with nothing left to read, `STG_E_READFAULT` (`0x8003001E`).

**Agile objects.** An object that aggregates the free-threaded marshaler
(`CoCreateFreeThreadedMarshaler`, added to the exports) unmarshals as the
object itself in every apartment. `IAgileObject` alone does not: such an
object gets a proxy (run r3). Free and Both classes made in the MTA are
direct to every MTA thread.

**Calls.** Each STA has a call queue; a call into an STA posts a record
there and waits; the STA runs it when it pumps: in
`CoWaitForMultipleHandles`/`CoWaitForMultipleObjects`, in its own
outgoing calls' waits, and through the pump hook. A call into the MTA
runs on an MTA worker thread of combase's (run r3: not the caller, not
the object's creator). A neutral proxy's calls run on the calling
thread. An exception leaving the object's method is caught there and the
caller gets `RPC_E_SERVERFAULT`; the apartment goes on serving (run r3).
`CoGetCallerTID` inside a call from the MTA is `S_OK` with 0 (run r3), as
outside any call (D318); inside a call from an STA it answers the calling
thread's id with `S_OK` (Microsoft documents it; not measured).
- A proxy used from an apartment other than the one it was unmarshaled
  in: `RPC_E_WRONG_THREAD`.
- `CoDisconnectObject` on the object's side drops its stubs: cached
  interfaces still answer, a new remote call is `CO_E_OBJNOTCONNECTED`
  (run r5); an object never marshaled is `S_OK`, NULL `E_INVALIDARG`.
- The object's apartment ended: `RPC_E_SERVER_DIED_DNE`; releasing the
  proxy then succeeds.
- `CoMarshalInterThreadInterfaceInStream` is `CoMarshalInterface` into
  an HGLOBAL stream (D321) rewound to the start;
  `CoGetInterfaceAndReleaseStream` unmarshals and releases the stream.

**CoWaitForMultipleHandles** (run r5).
- A NULL index is `E_INVALIDARG`; count 0 `RPC_E_NO_SYNC`; NULL handles,
  or flags outside `COWAIT_WAITALL | ALERTABLE | INPUTAVAILABLE |
  DISPATCH_CALLS | DISPATCH_WINDOW_MESSAGES`, `E_INVALIDARG`; on these
  the index is set to 0. `COWAIT_DISPATCH_WINDOW_MESSAGES` without a
  window message pump (always, until Task 23) is `CO_E_NOT_SUPPORTED`.
- Outside an STA it is `WaitForMultipleObjectsEx` with the index set to
  the raw result: a signalled handle `S_OK` and its index; a timeout
  `RPC_S_CALLPENDING` with 258; an alerted wait `S_OK` with 0xC0 after
  the APCs ran; a failure (a bad handle, more than 64 handles) the Win32
  error as an HRESULT with index `0xFFFFFFFF`.
- In an STA it services the call queue while it waits; a timeout is
  `RPC_S_CALLPENDING` with the index untouched; a wait that fails waits
  out its timeout and is `RPC_S_CALLPENDING` too (Windows: a bad handle
  and 65 handles); alerted waits as above.
- `CoWaitForMultipleObjects` sets the index to 0 first; more than 63
  handles is `E_INVALIDARG`; `CWMO_DISPATCH_WINDOW_MESSAGES` is
  `CO_E_NOT_SUPPORTED` as above; a NULL index faults.

**The pump hook (Task 23).** Until Task 23 gives threads message queues,
an STA has no window messages to dispatch: posted thread messages do not
exist in minwine yet. combase exports a private
`minwine_com_set_pump(callback)`: when set, an STA's waits call it each
time they wake, between servicing the call queue and waiting again, and
a wait wakes for it when the hook's own handle (returned by the call) is
signalled. Tests set it now; Task 23 sets it to the real message pump and
owns `COWAIT_INPUTAVAILABLE` and `DISPATCH_WINDOW_MESSAGES`. This keeps
Task 21 free of user32 and Task 23 free of a circular dependency.

**Audio and input (Tasks 32, 34, 30).** None needs more: MMDevice objects
are created and called in their caller's apartment or are free-threaded
(they aggregate the free-threaded marshaler on Windows), their
notification callbacks are called on a worker thread without
marshaling; XAudio2 (`XAudio2Create`) and DirectInput 8
(`DirectInput8Create`) are not activated or marshaled through COM. Each
task records its own interfaces' threading in its record; an interface it
needs marshaled is added to this subset by a new entry.

**Rules out:** declaring every object free-threaded; marshaling raw
pointers to non-agile objects; a generic call forwarder without
per-interface signatures; out-of-process marshal data that another
process could use.
