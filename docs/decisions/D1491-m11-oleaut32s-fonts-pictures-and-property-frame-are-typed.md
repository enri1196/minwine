# D1491. M11: oleaut32's fonts, pictures and property frame are typed, and answer as native runs D24 to D30 show (amends D1320, D1321)

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The second group of oleaut32 (D1489 has the first): `font`, `picture`, `frame`, `members` and `connect`, on
the classes of D1480. The interfaces are in `guest_common::com::controls`. A font's or a picture's handles are owners that
destroy what they have; a picture's bitmap, palettes and kept file are one value that is replaced as a whole.

**An example.** `OleCreateFontIndirect` was `(desc: Ptr, iid: Ptr, out: Ptr)`. It is
`(desc: GuestPtr<FontDesc>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>)`.

## Defects

Each fails in `m11_typed_controls` on the DLL before, in both widths. Windows passes the same checks (runs D28 and D30)
unless the table says that a check is ours.

| what was wrong | now | shown by |
|---|---|---|
| A picture's image was read, changed by another thread, and stored again: destroyed handles came back, and others were lost. | One value, changed under a lock. | `race-changed`, `race-load`, `race-loads` (ours) |
| A picture could be selected into two contexts at once, and be destroyed while it was drawn or saved. | It is in one; what is in use stays until it is let go. | `race-select`, `race-save`, `selected` |
| Listeners were copied before they were told. One that left meanwhile was told, one that joined was not. | They are walked as they are, as on Windows. | `meanwhile`, `last-reference` |
| Every put told the listeners, also one that changed nothing; a load told them as well. | Only a change. | `told`, `picture-told` |
| A connection point went with its font, though a program had it. | It lives as long as its references, and has nobody to tell. | `point-alone` |
| A bad address for the metrics or a stream lost a context, a handle or a block. | Addresses are tried first. | `metrics-nowhere`, `saves-nowhere` |
| A palette was destroyed when another took its place, or never. | A picture that owns its handles destroys every palette it had, at its end. | `palettes`, `owned`, `owned-objects` |
| The property frame read the program's objects and pages again and again. | Once each. | `m11_b_p15_frame` |

The rest of the test is Windows' answers: the errors of names, weights, sizes and charsets, what a stream says after a save,
what a picture without a description is, how a kept file goes away, paths and `file:` addresses, and what the frame calls on
its pages and in which order (runs D24 to D27, `docs/m11-evidence/typed`).

## Deviations

Seen by a program that looks for it; none was worth another's cost.

- **Fonts.** The name that was asked for stays where Windows puts the name of the font that it found. `GetTypeInfoCount` is 0,
  for there is no type information of these classes; Windows says 1. A stream of version 0 is refused; Windows loads it. A
  connection point tells nobody after its font's end. A handle that `AddRefHfont` holds and two fonts had outlives both.
- **Pictures.** One without a description is "nothing yet" on Windows until any of its functions is called, and after that
  `put_KeepOriginalFormat(TRUE)` fails and `PictureChanged` works (run D29). Ours stays "nothing yet" until it is told not to
  keep a format, and `get_CurDC` is `S_OK`. An empty stream that is loaded lets the old picture go at once, not at the end.
  Icons are saved with all their colours, not 16. A metafile's copy has 100 bytes, not 120. A BMP without a width and a GIF
  without colours are refused. A NULL place for an answer is `E_POINTER` where Windows crashes. A load while the picture is
  selected takes it out of the context first; Windows loses the old bitmap.
- **The frame.** Its Help button calls the page's `Help`, as Learn has it; Windows does nothing. A turn of the page within a
  turn activates the new page once, not twice. When the first page cannot be shown the next one is, as in Windows' 32-bit
  DLL; its 64-bit twin stays without a page. Apply is off after OK failed on a page and then worked.
- An object of another apartment cannot have these interfaces marshalled: there are no proxy factories for them.

**Inferred.** A metafile whose height and rectangle do not fit in 64 bits is drawn with the numbers that do
(`ole_core::picture::whole_axis`). No program has such a file; the sum used to wrap.

## What calls what under a lock

- `Drawable::selected` is held while GDI selects, draws or saves the bitmap; `state` is taken inside it and never the other way round.
- `state` of a picture and a font: no GDI, no code of the program's, no allocation.
- The kept palettes have a reader-writer lock. The heap is called under it, and `DeleteObject` at the picture's end.
- The listeners' list is locked for one step at a time; nobody is told under it.

## What this rules out

No function of these files takes a number for a handle, an address or an interface. A handle is destroyed by its owner only.
