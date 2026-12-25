# D1319. ole32's monikers, clipboard and embedding

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

The rest of package P14 (D1270, D1318): ole32 has the system's monikers, bind
contexts and a running object table of the process's own, the OLE clipboard
over user32's, shared menus, the small functions of the COM library, and the
containers' side of embedding: caches, the default handler, links, static
pictures and the functions that make, load and save them. Decided by the agent
building the package and is flagged for review in the pull request.

The sources are Microsoft Learn, the SDK's prototypes and \[MS-OLEDS\]. No
Wine or ReactOS file was opened. *Inferred* means that no source states the
rule and a native run should settle it.

## No other process

There are no servers in other processes (D319), and no table that processes
share; P14 adds neither. So:

- the running object table holds the objects of its own process;
- the default handler never gets its object to run: `Run` and `DoVerb` are
  `REGDB_E_CLASSNOTREG`, `Update` `OLE_E_CANT_BINDTOSOURCE`, what needs a
  running object `OLE_E_NOTRUNNING`. It keeps the storage and the caches, and
  answers from the registry;
- a server in a DLL, a file whose class has one, and an object this process
  put in the table are reached in full, and links to them work;
- `CoGetStdMarshalEx` has the server's side only, and there is one
  authentication service.

## Monikers and running objects

- ole32 has the file, item, anti, pointer, class, composite and object
  reference monikers. Their classes, the link's and the static pictures' are
  known to combase without the registry; it gets the class objects from
  `Ole32DllGetClassObject` (not on Learn, inferred).
- `MkParseDisplayName` tries a class, an object reference, a running file,
  `@ProgID`, an existing file, then `ProgID:`.
- **Inferred:** anti-monikers are equal whatever they undo, the hash values,
  a file moniker for a file that is not there is `MK_E_CANTOPENFILE`, where a
  file's name in a display name ends, object references are equal by their
  bytes, the comparison data's layout, the short and the application's name of
  a class fall back to the full one.

## Clipboard and menus

- `OleSetClipboard` puts the formats on the clipboard to be rendered when
  they are asked for; `OleGetClipboard` gives the program's own object only
  through a wrapper. The data are rendered at `OleFlushClipboard` and at the
  thread's last `OleUninitialize` (the latter inferred).
- **Inferred:** the layout of `Ole Private Data`, the wrapper's `SetData`
  (`E_NOTIMPL`) and `DAdvise` (`OLE_E_ADVISENOTSUPPORTED`), which menu
  messages go to the object's window. The formats of OLE 1 are not made.

## Caches

- An entry holds bytes, a bitmap those of a `CF_DIB`; `CF_BITMAP` is made of
  it. They are the storage's `\2OlePres` streams, a static picture's a bitmap
  file in `CONTENTS`.
- gdi32 has no metafiles yet (P11). An entry that is one is kept and saved
  again as it was; drawing it is `VIEW_E_DRAW` with a log line, and
  `OleCreateStaticFromData` of one is `DV_E_FORMATETC` with a log line.
- **Inferred:** a blank view is saved as an empty `CF_METAFILEPICT`; a blank
  entry is filled as soon as the object runs; `SetData` for no entry is
  `OLE_E_BLANK`; the last notice (`ADVF_DATAONSTOP`) goes to the sinks that
  asked for it; an OLE advise holder's `EnumAdvise` is `E_NOTIMPL`.

## Embedding

- An object is its server's in this process, else the default handler's. The
  handler can be aggregated.
- `OleCreateFromFile` copies a compound file into the storage, and has the
  class's server read and save another (inferred). There is no packager: a
  file without a class is `OLE_E_CANT_BINDTOSOURCE`, with a log line.
- A link tries the way from its document first, then the whole moniker, and
  corrects the other one. An automatic link follows its source while bound; a
  manual one waits for `Update`.
- **Inferred:** `Update` of a link that was not bound lets the source go
  again; a new link binds only when something is to be cached; a link without
  a moniker is `E_FAIL` to bind (Learn's `E_UNSPEC`); a `Link Source` stream
  is the moniker, then the class; an object without `IRunnableObject` always
  runs, is locked with `CoLockObjectExternal` and has nothing to be told of
  its container; a static picture's verb is `OLE_E_STATIC` and its extent
  cannot be set (`E_FAIL`).

## Small functions

**Inferred:** `RPC_E_CALL_COMPLETE` outside a call, `CO_E_OBJNOTREG` for an
unlock without a lock, `S_FALSE` for a message filter in a multithreaded
apartment, `CO_E_CANCEL_DISABLED` for cancellation that was never enabled,
`CoIsHandlerConnected` of NULL, the answer of `CoGetPSClsid` for COM's own
interfaces.

## Left out

- `OleGetIconOfClass`, `OleGetIconOfFile` and
  `OleMetafilePictFromIconAndLabel` give metafiles, which need P11's gdi32.
- `CoCreateObjectInContext`, `CoGetCallState`, `CoGetClassVersion`,
  `CoGetModuleType`, `CoGetProcessIdentifier`, `CreateStdProgressIndicator`,
  `IsValidInterface` and `MonikerLoadTypeLib`: neither Learn nor the SDK
  documents them for programs, and a wrong count of arguments breaks a 32-bit
  caller's stack.
- D1318 lists six more, of storage and property sets.
