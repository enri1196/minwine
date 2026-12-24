# D1126. M11: RichEdit is the Edit control with RTF read as text

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

minwine has its own riched20.dll (`RichEdit20W`, `RichEdit20A`) and
msftedit.dll (`RICHEDIT50W`), in both widths. A RichEdit is user32's Edit
control with RichEdit's messages over it: text in one font and one colour. An
RTF document is read for its text; its formatting is passed over.

Most installers show their licence in a RichEdit. NSIS loads riched20.dll and
Inno Setup msftedit.dll, and without them their licence and information pages
were empty.

## How it is built

- riched20's window procedure handles RichEdit's own messages and passes the
  rest to the Edit class's procedure. msftedit registers its class with
  riched20's procedure. Both DLLs unregister their classes when they are
  unloaded.
- The text stays the Edit control's, with CR LF at a paragraph's end. RichEdit
  counts one character there, so every position is converted on its way in and
  out, and text is given out with CR alone where Windows does so.
- The RTF reader, the RTF writer, the positions and the search are
  `controls::richedit`'s, tested on the host. The reader follows the code pages
  of `\ansicpg` and `\fcharset`, `\u` with its stand-ins, `\bin`, and skips
  destinations that are not the document's text. A document that ends early
  gives what it has.
- One private message, `EM_RICH` (0xDF), goes from riched20 straight to the
  Edit procedure. It sets the colours, the event mask and the wrapping, and
  makes the Edit control behave as RichEdit where the two differ: it does not
  ask its parent for colours, tells it of changes only when the event mask
  asks, reads the style bits the two classes use differently as RichEdit does,
  and hides a scroll bar that has nothing to scroll unless
  `ES_DISABLENOSCROLL`.

## What it does not do

Each of these says so once in the log: formatting a part of the text,
paragraph formats, links (`EM_AUTOURLDETECT`) and printing
(`EM_FORMATRANGE`, which answers that all of the text is done, so that a
printing loop ends). A RichEdit message with no handler answers 0 and is
logged too. There are no embedded objects, so the callback of
`EM_SETOLECALLBACK` is taken and never called. Undo is the Edit control's one
step. riched32.dll (RichEdit 1.0), the windowless text services
(`CreateTextServices`) and RichEdit's list and combo boxes are not there.

The error `EM_STREAMIN` reports for a stream that is no RTF (`E_FAIL`) is
inferred. The rest follows the Windows documentation; no native run was made.

## An unknown window class

`CreateWindowEx` with an unknown class now fails with
`ERROR_CANNOT_FIND_WND_CLASS` (1407), which the Windows documentation of
system errors names for it. It gave `ERROR_CLASS_DOES_NOT_EXIST` (1411), the
class functions' error.

## Ruled out

- A RichEdit with formatted runs. It needs a layout of its own; no target
  program of the installers' kind depends on it. This entry's DLLs can be
  replaced by one without changing what programs see of them.

Cases `m11_richedit` and `m11_wow64_richedit`.
