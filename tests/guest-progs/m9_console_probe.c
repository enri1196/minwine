// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 40 slice 1 (D650 item 3): an observation-only probe of the
// Windows console on native Windows, run r1 on windows-2025 (build 26100).
// It records what Windows' console answers for the points D650 marks "to
// check (probe, <family>)": handles and the names that open them, modes,
// code pages, the title, sizes, line and character input, output
// processing, control events, conio (ucrtbase.dll), AllocConsole and
// FreeConsole, and what a child process inherits. No verdict and no
// golden: every line is "observe <family>-<key> <values...>" and the
// program exits 0.
//
// Run r2 (D657): six families after r1's, for the points D651 to D656
// leave "to check (probe r2, <family>)": dosnames, write-unprocessed,
// screen, alloc-null-std, ungetch-depth and cgetws-sizes (keys below, after
// inherit). r1's families print r1's lines unchanged, except that
// handles-ntopen no longer prints r1's " info=<IOSB Information>" field
// (a kernel address on 26100, D651 item 8; D657 item 2). The new families
// keep r1's limits (20 s each, none starts after 230 s). Input: only
// cgetws-sizes uses the ready/sent script (its 16 steps type "abcdefg\r");
// ungetch-depth needs no typed line and writes its '#' end records with
// WriteConsoleInputW (inject), as conio's left= lists do.
//
// Run r3 (D659): two families after r2's, pending and cgets-sizes (keys
// below, after cgetws-sizes). r1's and r2's families print what they
// printed, r2's cgetws-sizes too, which cgets-sizes supersedes. The same
// limits. Input: pending uses the ready/sent script (its 5 steps type
// "abcdef\r"); cgets-sizes' grandchildren write their own line with
// WriteConsoleInputW. Every r3 read that may wait runs under a 2 s
// watchdog that writes "#\r" (inject) from a helper thread.
//
// Run r4 (D661): five families after r3's, ctrl-inherit, newconsole-group,
// vt-unprocessed, lf-line and nowrap-legacy (keys below, after
// cgets-sizes). r1's to r3's families print what they printed. The same
// limits. Input: lf-line uses the ready/sent script (its one step types
// "ab\ncd\r") and reads under r3's 2 s watchdog. A grandchild on a new
// console (CREATE_NEW_CONSOLE) reports through its log file, as every
// grandchild does.
//
// Line conventions (as m9_bcrypt_router_probe's). A call's result prints
// as "<result> <error>": the return value, then GetLastError in decimal
// after SetLastError(0) and the call. NTSTATUSes, HRESULTs, modes, flags,
// attributes, virtual keys, characters of input records and exit codes in
// hex; counts, sizes, code pages and coordinates in decimal (coordinates
// as "x,y", rectangles as "left,top,right,bottom"). Text from a wide
// buffer prints as its characters, with space, backslash and every
// character outside 0x21..0x7e as \uXXXX ("(empty)" for none); text from a
// byte buffer prints the same way with \xHH. Handle values, pointers,
// process ids and paths never print: a handle prints as "handle=null|
// invalid|set" and relations print as "same|other" or "yes|no". A
// process's RTL_USER_PROCESS_PARAMETERS (TEB+0x60 -> PEB, PEB+0x20 ->
// parameters) prints as "consoleflags=<ConsoleFlags at +0x18>
// consolehandle=null|set|sentinel-<n>" (ConsoleHandle at +0x10; the
// small negative values CreateProcess stores, -1 detached, -2 new console,
// -3 no window, print as sentinel-1..3). Every console, ntdll and
// ucrtbase function is resolved at run time (m9probe.h's resolve): a
// missing export prints "observe missing <name>" once and the call returns
// 0, so the probe also runs where an export is missing.
//
// Processes. The program itself (the parent, no arguments) runs the self
// family in-process: its own std handles (null/invalid/set, GetFileType,
// GetConsoleMode as "mode=<result>,<error>,<mode>", kind, handle flags),
// GetConsoleWindow, GetConsoleCP/OutputCP, its parameters, and
// GetConsoleProcessList. Every other family runs in a child, "<this
// program>" --child <family> --parent <parent pid>, in the parent's
// working directory, with bInheritHandles FALSE:
// - nocons: started with DETACHED_PROCESS and no pseudoconsole.
// - every other family: on a pseudoconsole of its own. The parent makes
//   two pipes, CreatePseudoConsole({80,25}, input read end, output write
//   end, flags 0), and starts the child with EXTENDED_STARTUPINFO_PRESENT,
//   PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE and STARTF_USESTDHANDLES with
//   three NULL handles (as Windows Terminal starts its clients, so the
//   child's std handles become the pseudoconsole's and never the parent's
//   redirected ones). It then closes the pseudoconsole's ends of the pipes.
//   A thread of the parent drains the output pipe for the whole family.
// A child writes its lines with WriteFile to "<family>.log" in the working
// directory, never to its console. After the child exits (or after 20 s:
// "observe <family>-timeout", then TerminateProcess), the parent copies
// that log to its stdout, then prints "observe <family>-steps done=<n>
// script=<m>" (input steps consumed, steps in the family's script),
// "observe <family>-child-exit <code>", calls ClosePseudoConsole on a
// thread of its own ("observe <family>-pty-close done|timeout", bounded at
// 4 s; the drain keeps running until it returns), and prints the drained
// bytes, conhost's rendering and no contract, as "observe
// <family>-pty-out <bytes>" lines of at most 96 bytes each (every byte
// outside 0x20..0x7e, and the backslash, as \xHH), the first 16 KiB only,
// then "observe <family>-pty-out-total <total> kept=<n> drain=done|stuck".
// A child's own first line is "observe <family>-io in=std|conin
// out=std|conout": which handle its family uses for input and output (its
// std handle if GetConsoleMode accepts it, else a fresh CONIN$/CONOUT$).
// A family starts only while the run is under 230 s ("observe
// <family>-skipped deadline" otherwise), so the run stays under run.ps1's
// 300 s. The last line is "observe probe-done".
//
// Input sync. The parent creates the auto-reset events
// Local\m9con-<parent pid>-ready and -sent. Each family has a fixed script
// of input chunks (the *_script_ arrays below, in order). When a child
// wants input it flushes its input buffer (FlushConsoleInputBuffer; not
// for typeahead-free steps marked "no flush"), sets "ready" and waits at
// most 10 s for "sent" ("observe <family>-sync-timeout <step>" if it does
// not come). The parent, on "ready", writes the next chunk to the
// pseudoconsole's input pipe (VT input bytes, UTF-8), or for the size
// family's one step calls ResizePseudoConsole({100,30}) ("observe
// size-parent-resize <hr>"), sleeps 150 ms so conhost turns the bytes into
// input records, and sets "sent". So a read never races its input, and
// input is always typed ahead of the read that takes it. A child's step
// index is checked against its script ("observe <family>-step-mismatch
// <expected> <actual>"). Before every read that would block without input,
// the child peeks its input records and prints "observe <family>-<key>
// no-input" instead of reading when the record it needs (a key down; one
// with a character; a carriage return for a line read) is not there.
// Two reads are not guarded: read's short-rest (what short-3 left in the
// line) and ctrl's read-c (it waits for ^C on purpose).
// Grandchildren ("<this program>" --grand <kind> --parent <parent pid>)
// write "<family>-grand-<kind>.log"; the child copies that log into its
// own after the grandchild exits (at most 4 s, then TerminateProcess),
// followed by "observe <family>-grand-<kind>-exit wait=exited|timeout
// code=<code>"; the grandchild's own lines are keyed
// "<family>-grand-<kind>-<key>". "observe <family>-grand-<kind>-start
// ok=<0|1> err=<n>" precedes them. A grandchild that must be ready before
// the child acts sets Local\m9con-<parent pid>-gready; alloc's holder waits
// on -gquit.
//
// Screen buffer. Lines whose key contains "-screen-" carry values read
// from the screen buffer: a row's characters by ReadConsoleOutputCharacterW
// over the buffer's width, trailing spaces trimmed ("<family>-screen-<key>
// <chars>"), a cursor position from GetConsoleScreenBufferInfo
// ("<family>-screen-<key>-cursor x,y"), and cell attributes
// ("<family>-screen-<key>-attr"). Before a row is written it is filled
// with spaces and the cursor put at its start ("at_row"); some steps clear
// the whole buffer first.
//
// Families, in run order, with the keys they print:
// - self (parent): std-in|out|err, std-rel, window, cp-in, cp-out, params,
//   process-list.
// - nocons: std-*, params, then every console call's "<result> <error>"
//   with no console: mode-in, mode-null, set-mode-in, cp-in, cp-out,
//   set-cp-in, set-cp-out (437), window, title-w, title-a, set-title,
//   original-title, csbi, largest, cursor-info, set-cursor, write-console,
//   write-console-a, read-console, input-events, flush-input, peek-input,
//   process-list, gen-c, gen-break, new-buffer, free; ctrl-add,
//   ctrl-remove, ctrl-remove-again, ctrl-ignore-on|off with params on the
//   same line; open (CreateFileW of CON, CONIN$, CONOUT$, access rw, r,
//   w, share rw, OPEN_EXISTING); ntopen (NtCreateFile of \??\CON, \??\CONIN$,
//   \??\CONOUT$, \Device\ConDrv\CurrentIn, CurrentOut and Console,
//   FILE_OPEN, synchronous); mode-file (GetConsoleMode of a disk file).
// - handles: std-*; open "<name> acc=0|r|w|rw share=none|rw
//   disp=open|create" then "ok err=<n> type=<GetFileType> kind=input|
//   output|both|none" or "fail <error>", for CONIN$, CONOUT$, CON, conin$,
//   conout$, con, \\.\CONIN$, \\.\CONOUT$, \\.\CON, \\?\CON, CON:,
//   CON.txt, C:\Windows\CON, "CONIN$ " (trailing space) and NUL, each with
//   every access, share and disposition; leftover (a disk file CON.txt or
//   C:\Windows\CON that a create made, looked up and deleted through
//   \\?\); rtl-nt (RtlDosPathNameToNtPathName_U: ok, the NT name with the
//   working directory shown as "<cwd>", whether a file part was returned)
//   and rtl-dosdevice (RtlIsDosDeviceName_U: offset and length in bytes)
//   for the same names; ntopen (the six NT names, access rw and r: status,
//   then type= and kind= when it opened; r1 also printed info=, r2 not);
//   object-type-in|out and object-name-in|out (NtQueryObject classes 2 and
//   1), fs-device-in|out (FileFsDeviceInformation: device type,
//   characteristics); final-path-, file-info-, file-size-, set-pointer-,
//   flush-in|out (GetFinalPathNameByHandleW, GetFileInformationByHandle,
//   GetFileSize, SetFilePointer(0, FILE_CURRENT), FlushFileBuffers); dup-
//   in|out (DuplicateHandle of the handle: kind and mode) then dup-closed-
//   in|out (CloseHandle of the duplicate, then GetConsoleMode of the closed
//   value).
// - modes: default-std-in|out|err, default-conin, default-conout (fresh
//   CONIN$ and CONOUT$); set-in-<bits> (on CONIN$: each input bit alone,
//   0, 0x3ff, the undefined 0x400, 0x1000 and 0x80000000, ECHO|PROCESSED
//   and ECHO|EXTENDED without LINE), set-out-<bits> (on CONOUT$: each
//   output bit, 0, 0x1f, 0x20, 0x100, 0x80000000, VT|DISABLE_NEWLINE_AUTO_
//   RETURN), set-outbits-on-in-<bits>, set-inbits-on-out-<bits>: each
//   "<result> <error> now=<mode read back>", the default restored after;
//   shared-in (0x3 set through CONIN$, read through std-in and a second
//   CONIN$), shared-out (0x1 through CONOUT$, read through std-out,
//   std-err, a second CONOUT$); new-buffer and new-buffer-set
//   (CreateConsoleScreenBuffer's mode, then 0x1 set on it with std-out's
//   mode after); file, file-set, pipe-read, pipe-write, nul.
// - cp: default (GetConsoleCP, GetConsoleOutputCP, GetACP, GetOEMCP);
//   set-in-<cp> and set-out-<cp> for 65001, 437, 1252, 932, 1200, 0 and
//   12345 ("now=" after; restored); then under output code page 437 and
//   65001: wca-c3a9-<cp>, wf-c3a9-<cp> (WriteConsoleA and WriteFile of
//   C3 A9), wca-82-<cp>, wf-82-<cp> (of 82), wca-split-1|2-<cp> and
//   wf-split-1|2-<cp> (C3 and A9 in two calls), each "<result> <error>
//   n=<count>" and its screen-<key>-<cp> row and cursor.
// - title: set (SetConsoleTitleW "m9 title \u00e9"); get-w-<n> and
//   get-a-<n> (GetConsoleTitleW and A with buffers of 0, 1, 5 and 64
//   units, prefilled with 'Z': text up to the first NUL inside the buffer
//   and whether that NUL was there); original (GetConsoleOriginalTitleW,
//   1024: its length and whether it equals the module path or the command
//   line); set-empty, get-empty; set-1000, get-1000-w (2000 units: length,
//   same as set), get-1000-w100 (100 units), get-1000-a (2000 bytes).
// - size: csbi (size, attributes, window, maximum window; cursor on
//   screen-csbi-cursor), csbiex (the same from the Ex call, popup
//   attributes, fullscreen support, the 16 colours), largest, window
//   (null=yes|no), cursor-info; set-cursor-<i> for (5,5), (79,24), (80,0),
//   (0,25), (-1,0), (0,1000) with screen-set-cursor-<i>-cursor; then
//   window-input-on (ENABLE_WINDOW_INPUT added), step 0 (the parent's
//   ResizePseudoConsole to 100x30), resize-events, resize-read and
//   resize-rec-<i> (the records read), csbi-after-resize, largest-after;
//   then set-buffer-size-same|larger|smaller and set-window-same|smaller|
//   larger (SetConsoleScreenBufferSize and SetConsoleWindowInfo, "now="
//   after).
// - read: mode-default; steps 0-16 of read_script_ in order: line-64
//   ("abc\r", ReadConsoleW of 64); short-3 and short-rest ("abcdef\r" into
//   3, then 64 with no new input); readfile ("xyz\r", ReadFile); a-437 and
//   a-65001 ("\u00e9\r" by ReadConsoleA under input code page 437, then
//   65001); backspace ("ab", DEL, "c\r"); ctrlz-readfile and
//   ctrlz-readconsole (^Z then CR); char-mode (mode PROCESSED only), char-q
//   and char-q-more ("q"), char-rs and char-rs-more ("rs"); echo-on (mode
//   0x7) and echo-off (0x3) with their screen rows; typeahead-count,
//   typeahead-peek, typeahead-rec-<i>, typeahead-read ("t1\r");
//   arrow-count, arrow-read, arrow-rec-<i> (ESC [ A by ReadConsoleInputW);
//   wakeup-tab ("ab\tcd\r" with dwCtrlWakeupMask = 1 << '\t') and
//   wakeup-rest; wait-before, step 15 ("w", no flush), wait-after, flush,
//   count-after-flush, wait-after-flush (WaitForSingleObject on the input
//   handle, 0 and 1000 ms); write-input (WriteConsoleInputW of h, i, CR
//   down and up) and write-input-read; vt-mode (VT input|PROCESSED),
//   vt-peek, vt-rec-<i>, vt-read-<i> (ESC [ A). Records print as
//   "type= down= rep= vk= scan= ch= ctl=" (keys), "size=" (window size),
//   "focus=", "cmd=" (menu) or "pos= btn= ctl= flags=" (mouse). A read
//   prints "<result> <error> n=<count> text=<chars>" (bytes= for A and
//   ReadFile).
// - write: mode-default; text, zero, input-handle (WriteConsoleW counts);
//   for output modes 0x3, 0xb, 0x7 and 0xf: set-mode-<mode>, then "12345"
//   followed by "a\nb", "\t", "\b", "\r" and "\a" on rows of their own:
//   screen-<lf|tab|bs|cr|bel>-<mode> row and cursor (lf also its next
//   row); screen-vt-on|off row, cursor and attributes of the first three
//   cells for "A ESC[1m B ESC[0m C" under 0x7 and 0x3; wrap-85-<mode> (85
//   characters under 0x3, 0x1, 0x7, 0x5) with screen-wrap-<mode> rows and
//   cursor; big-a, big-w, big-file (WriteConsoleA of 64 KiB, WriteConsoleW
//   of 32768 characters, WriteFile of 64 KiB: counts); null-count
//   (WriteConsoleW with a NULL count pointer, last).
// - ctrl: params-start; add-h1, add-h2 (h1 then h2 registered; h2 runs
//   first). Handlers only record (handler, event, thread); "<key>-calls"
//   or the key itself prints "n=<calls> h<handler>:<event>:<thread>" with
//   thread "fam" (the family's thread), "prev" (the previous call's) or
//   "new". h2 returns FALSE and h1 TRUE unless stated. term-c (step 0,
//   ^C typed); gen-c-0, gen-break-0, gen-c-self, gen-break-self (own
//   process id as group), gen-undefined (event 7); chain-stop (h2 returns
//   TRUE); ignore-on (SetConsoleCtrlHandler(NULL, TRUE)) with
//   params-ignore, gen-c-ignored, gen-break-ignored, ignore-off,
//   params-ignore-off; read-c (step 1, no flush: ^C typed 300 ms into a
//   line-mode ReadConsoleW; "unblocked=yes" if a helper had to type a CR
//   because the read did not end within 2 s) and read-c-calls; proc-off
//   (step 2, ^C with mode 0: read as a character) and proc-off-calls; then
//   with both handlers returning TRUE: grandchild nohandler (no handler,
//   sleeps 3 s after gready): grand-nohandler-ready, grand-nohandler-gen-c
//   (CTRL_C_EVENT to group 0), grand-nohandler-calls, its exit; grandchild
//   group (CREATE_NEW_PROCESS_GROUP): grand-group-ready, grand-group-gen-c,
//   grand-group-calls-c, grand-group-after-c (500 ms wait), grand-group-
//   gen-break (CTRL_BREAK_EVENT to its group), grand-group-calls-break, its
//   exit; remove-h1, remove-h2, remove-again; params-end.
// - conio (ucrtbase.dll by LoadLibraryW): ucrtbase, mode-start; step 0
//   pipe-stdin-getch (std input set to a pipe holding "p", "c" typed;
//   pipe-left= bytes still in the pipe); kbhit-before, step 1 ("k", no
//   flush), kbhit-after, getch and screen-getch; step 2 getche ("m") and
//   screen-getche; ungetch-u, kbhit-pushback, getch-pushback, ungetch-v,
//   ungetch-w, getch-after-two; step 3 getwch-e-acute; steps 4, 5
//   getch-e-acute-437|65001 (input code page set); steps 6, 7 getch-arrow,
//   getch-f1; putter-<name> for _putch, _putwch, _cputs, _cputws, _kbhit,
//   __conio_common_vcprintf ("%d-%s", 42, "ab") and their _nolock and _o_
//   names, with screen-putters and screen-putters-next; step 8 cgets-s
//   (_cgets_s, 4 elements, "abcdefg\r") and cgets-s-left-<i>; step 9
//   cgetws-s ("uvwxyz\r") and cgetws-s-left-<i>; step 10 vcscanf
//   (__conio_common_vcscanf "%d %d", "12 34\r"); steps 11-22
//   getter-<name> ("g" each) for _getch, _getche, _getwch, _getwche,
//   their _nolock and _o_ names; ungetter-<name> for
//   _ungetch, _ungetwch, _nolock and _o_ names, "then=" what the next get
//   returns. Every conio line carries "mode=<input mode after>". After a
//   get, " left=" lists what further _getch calls return before a '#' key
//   record the probe writes (WriteConsoleInputW) to end the list; that
//   is how pushback and pending bytes show without a blocking read.
//   The -left-<i> lines are _cgets_s(64) reads after "#\r" is written the
//   same way. A name missing from ucrtbase prints "missing".
// - alloc: alloc-attached (AllocConsole), alloc-options-attached
//   (AllocConsoleWithOptions mode 0: "<hr> result=<n>"), process-list
//   (self=yes|no); grandchild holder (flags 0, keeps the pseudoconsole)
//   and holder-ready; free; after-free-std-*, after-free-same (each std
//   handle against its value before), after-free-mode-old-out,
//   after-free-write-old-out, after-free-csbi-old-out, after-free-cp,
//   after-free-window, after-free-open-conout, after-free-params,
//   after-free-process-list; free-again; attach-parent (ATTACH_PARENT_
//   PROCESS; if it attaches: attach-parent-std-* and attach-parent-free);
//   attach-bogus (id 0x0ffffffc); attach-holder (the holder's id) with
//   attach-holder-std-*, -same, -process-list, -params, -cp,
//   -open-conout, -free; alloc-after-free with alloc-window (null=,
//   visible= by user32's IsWindowVisible), alloc-std-*, alloc-same,
//   alloc-params, alloc-process-list, alloc-free; alloc-options-nowindow
//   (mode 2) with alloc-options-window, alloc-options-std-*,
//   alloc-options-free; then the holder quits.
// - inherit: set-mode-in (input mode 0x81 set, to be seen by the
//   grandchildren); grandchildren zero (flags 0, inherit TRUE),
//   zero-noinherit (0, FALSE), newconsole (CREATE_NEW_CONSOLE),
//   detached (DETACHED_PROCESS), nowindow (CREATE_NO_WINDOW), newgroup
//   (CREATE_NEW_PROCESS_GROUP), stdhandles (STARTF_USESTDHANDLES: stdin an
//   inheritable duplicate of the console input, stdout a pipe, stderr a
//   duplicate of the console output). Each grandchild prints std-*,
//   params, process-list, cp, window (stdhandles also stdout-write);
//   grand-stdhandles-pipe is what the child read from the pipe.
// r2 (D657 item 1):
// - dosnames (D651 item 2): for NUL, AUX, PRN, COM1, COM9, LPT1, LPT9 and
//   COM0, each bare, as C:\Windows\<name>, <name>.txt, "<name>:" and
//   "<name> " (trailing space), then NUL.a.b: open (CreateFileW, read,
//   share rw, OPEN_EXISTING; handles' format: "ok err= type= kind=" or
//   "fail <error>"), rtl-nt and rtl-dosdevice (as handles'); then leftover
//   (handles' format) for <name>, <name>.txt in the working directory,
//   C:\Windows\<name> and NUL.a.b, each looked up and deleted through \\?\.
// - write-unprocessed (D653 item 2): mode-default; for output modes 0x0 and
//   0x2: set-mode-<mode> ("now="), then for each C0 control 0x00..0x1f and
//   0x7f, "a" <control> "b" by WriteConsoleW on a cleared row 2:
//   write-<ch>-<mode> ("<result> <error> n="), screen-<ch>-<mode> (the
//   row's first 4 cells, spaces kept) and screen-<ch>-<mode>-cursor.
// - screen (D653 item 4), on the 80x25 buffer (W x H from csbi): csbi;
//   woc-across (WriteConsoleOutputCharacterW "0123456789" at W-5,H-1),
//   woc-row-end ("abcdef" at W-3,1), woc-outside-x|y|neg (at W,0; 0,H;
//   -1,0), each "<result> <error> n=" (n preset 77), with screen-woc-across,
//   -across-top, -across-cursor, -row-end, -row-end-next; fill-char-past
//   (20 'F' at W-5,H-1), fill-char-all (W*H+100 'G' at 0,0),
//   fill-char-outside (at 0,H), fill-attr-past, fill-attr-all,
//   fill-attr-outside (FillConsoleOutputAttribute 0x1e, the same), each
//   "<result> <error> count= n=", with screen-fill-char-past, -past-top,
//   -all-last and screen-fill-attr-past|past-top|all-last-attr; roc-past
//   (ReadConsoleOutputCharacterW of 10 at W-3,H-1 over "xyz") and
//   roc-outside (5 at 0,H): "<result> <error> n= text="; rco-far and
//   rco-near (ReadConsoleOutputW, 4x4 buffer prefilled '.', regions
//   W-2,H-2,W+1,H+1 over "AB"/"CD" and -2,-2,1,1 over "ab"/"cd"):
//   "<result> <error> region=<written back> cells=<4 rows>"; wco-far and
//   wco-near (WriteConsoleOutputW of 'a'..'p' to the same regions):
//   "region=", with screen-wco-far-0|1 and screen-wco-near-0|1 (the two
//   cells inside on each row); scroll and scroll-clip
//   (ScrollConsoleScreenBufferW of 0,1,7,3 to 2,3, fill '*' 0x1e, rows 0..5
//   "AAAAAAAA".."FFFFFFFF"; no clip, then clip 0,0,W-1,3) with
//   screen-scroll-<row> and screen-scroll-clip-<row> (rows 0..6, 10 cells)
//   and screen-scroll-fill-attr, screen-scroll-clip-fill-attr; text-attr
//   (SetConsoleTextAttribute 0x1e, "now=" the csbi attributes) and
//   screen-text-attr-attr (cells of "xyz" written next, and one more);
//   new-buffer (CreateConsoleScreenBuffer; "OLD" at 0,0 of the first, "NEW"
//   of the new), csbi-old and csbi-new, conout-before, set-active
//   (SetConsoleActiveScreenBuffer of the new), csbi-old-inactive,
//   csbi-new-active, conout-new-active, set-active-back, conout-back. A
//   csbi key prints as size's csbi does (screen-<key>-cursor too); a
//   conout key is what CONOUT$ opens ("ok kind= mode=" or "fail <error>")
//   and screen-<key>, the 3 cells at 0,0 read through it.
// - alloc-null-std (D655 item 3): grandchild nsholder (as alloc's holder)
//   and holder-ready; then start, set-null (SetStdHandle NULL for all
//   three), free, alloc (AllocConsole), alloc-free, set-null-again,
//   attach-holder (AttachConsole of the holder), attach-free: each
//   "<result> <error>" (start none) and " in= out= err=": null, or
//   same|other (against the handles at the start) ":" kind, and
//   out-err=same|other.
// - ungetch-depth (D656 item 3): ucrtbase, mode-start; ungetch-push
//   (_ungetch of 'A'..'T': first-eof=<1-based push that returned EOF, 0
//   none>, rets=<each return>) and ungetch-order (what _getch returns,
//   until a '#' record written after the pushes, at most 24);
//   ungetwch-push and ungetwch-order (_ungetwch and _getwch, the same);
//   pending (_ungetch 'Z' after a flush), then grandchild pushback (flags
//   0): its ucrtbase, kbhit ("<result> <error>") and getch (_getch on a
//   thread: the value, or none; injected=yes if it had not returned in
//   1.5 s and a '#' record was written); then after-grand (this child's
//   _getch until '#').
// - cgetws-sizes (D656 item 4): ucrtbase, mode-start; steps 0-7
//   cgets-s-<size> (_cgets_s), steps 8-15 cgetws-s-<size> (_cgetws_s), size
//   1..8, each on the typed line "abcdefg\r": "ret= n= buf=<size elements,
//   prefilled Z> mode= iph=<calls of an invalid parameter handler set with
//   _set_invalid_parameter_handler, so such a call returns> unblocked=yes
//   (a "#\r" was written after 2 s without a return)|no"; then
//   <key>-left-<i> (_cgets_s(64) after "#\r" is written, up to the '#'
//   line: "ret= n= text=") and <key>-left-settle (one more _cgets_s(64),
//   "#\r" written if it has not returned in 500 ms: what a line read left
//   behind, consumed so the next size starts clean).
// r3 (D659 item 1):
// - pending (D652 item 3: where a short read's remainder lives):
//   mode-start; conin-open (handle A, a CONIN$ open: put_handle's fields).
//   Every read is ReadConsoleW under the watchdog: "<result> <error>
//   n=<count> text=<chars> unblocked=yes (a "#\r" was written after 2 s
//   without a return)|no". Step 0: conin-short (A, 3 characters), conin-b
//   (B, a second CONIN$ open, 64), conin-rest (A, 64), conin-dup (a
//   DuplicateHandle of A made then, 64). Step 1: conin-share-short (A, 3),
//   conin-share-dup (a duplicate of A, 64), conin-share-rest (A, 64;
//   "skipped" unless conin-share-dup failed or was unblocked). Steps 2 and
//   3: the same through the std input handle, std-short, std-b (B a fresh
//   CONIN$), std-rest, std-dup, std-share-short|dup|rest. Step 4:
//   std-grand-short (std input, 3), then grandchild reader (flags 0,
//   bInheritHandles TRUE, waited at most 4 s): grand-reader-std-in (its
//   inherited std input, put_handle's fields), grand-reader-read (its std
//   input, 64, the same watchdog; exit code 1 if that read failed or was
//   unblocked, else 0); then std-grand-rest (std input, 64; "skipped" when
//   the grandchild's exit code is 0). A step starts only while the family
//   is under 11 s ("skipped budget step=<k>" ends it otherwise).
// - cgets-sizes (D658 item 7; replaces cgetws-sizes): mode-start; then one
//   grandchild per call (flags 0, no inheritance, each waited at most 5 s),
//   kinds cgets-s-1..8 (_cgets_s of that size) then cgetws-s-1..8
//   (_cgetws_s); a grandchild starts only while the family is under 13 s
//   ("<kind> skipped budget" otherwise). Each grandchild has a fresh
//   ucrtbase and a CONIN$ of its own: ucrtbase; prep (FlushConsoleInputBuffer
//   "flush=", then "abcdefg\r" written with WriteConsoleInputW
//   "written=<records>", "records=<GetNumberOfConsoleInputEvents>", mode=,
//   cp=); call (under the watchdog: "ret= n= buf=<size elements, prefilled
//   Z> mode= iph=<calls of an invalid parameter handler that only counts,
//   set with _set_invalid_parameter_handler> unblocked=yes|no
//   records=<input records left>"); then left-<i> (_cgets_s(64) after
//   "#\r" is written, each under the watchdog: "ret= n= text= iph=
//   unblocked=", up to the '#' line or an unblocked read, at most 4).
// r4 (D661 items 1-5):
// - ctrl-inherit (D654 item 2: does the ignore flag reach a child?):
//   params-start; add-h1 (h1 returns TRUE, so the child outlives the
//   cleared round); ignore-on (SetConsoleCtrlHandler(NULL, TRUE), params on
//   the same line); then grandchildren ign-zero (flags 0), ign-group
//   (CREATE_NEW_PROCESS_GROUP) and ign-newconsole (CREATE_NEW_CONSOLE),
//   started together, no inheritance: grand-<kind>-ready (each sets
//   Local\m9con-<parent pid>-gready-<kind>), gen-c-ignore (one CTRL_C_EVENT
//   to group 0) and gen-c-ignore-calls (the child's own handler, ctrl's
//   format), then each grandchild's log and exit; ignore-off (params on
//   the line); the same with grandchild clr-zero (flags 0): gen-c-cleared,
//   gen-c-cleared-calls; remove-h1, params-end. Each grandchild, with no
//   handler: params, then sleeps 3 s after gready and prints slept; exit
//   code 0 if the event did not end it (0xc000013a if it did).
// - newconsole-group (D655 item 1: the group of a new console's first
//   process): grandchildren with-group (CREATE_NEW_CONSOLE |
//   CREATE_NEW_PROCESS_GROUP) and alone (CREATE_NEW_CONSOLE), one after
//   the other. Each: params, process-list (its console's count), add-h1
//   (h1 returns TRUE), gen-break-self (CTRL_BREAK_EVENT to its own process
//   id) and gen-break-self-calls (whether h1 ran, ctrl's format).
// - vt-unprocessed (D653 item 2: VT without processed output): mode-default;
//   for output modes 0x4 and 0x6: set-mode-<mode> ("now="), then
//   write-sgr-<mode> ("A ESC[1m B ESC[0m C" on a cleared row 2: "<result>
//   <error> n=") with screen-sgr-<mode> row, cursor and attributes (3
//   cells); write-lf-<mode> ("A\nB" on row 4) with screen-lf-<mode> row,
//   cursor and attributes, screen-lf-<mode>-next (row 5) and its
//   attributes.
// - lf-line (D652 item 3: does LF end a cooked line?): mode-start; step 0
//   types "ab\ncd\r"; peek (PeekConsoleInputW of 64: "<result> <error>
//   n=") and rec-<i> (the records, read's format); read-1 and read-2
//   (ReadConsoleW of 64, pending's format: "<result> <error> n= text=
//   unblocked=yes (a "#\r" was written after 2 s without a return)|no").
// - nowrap-legacy (D653 item 2: text past the last column without wrap):
//   mode-default; for output modes 0x1 and 0x5: set-mode-<mode> ("now="),
//   then "0123456789" by eight WriteConsoleW calls from column 0 of a
//   cleared row 5: digits-<mode> ("ok=<calls that returned TRUE>
//   n=<characters written>") and screen-digits-<mode>-cursor; abcde-<mode>
//   ("ABCDE": "<result> <error> n="); screen-row-<mode> (row 5's 80 cells,
//   trailing spaces trimmed), screen-row-<mode>-next (row 6's first 10
//   cells, spaces kept) and screen-row-<mode>-cursor.
//
// Run (D650 item 5): gh workflow run m9-iocp-windows.yml --ref master
// -f programs=m9_console_probe -f runner=windows-2025.

#include <windows.h>

// k32.h's out() writes to GetStdHandle(STD_OUTPUT_HANDLE); a child and a
// grandchild write to their log file instead, so they never write to the
// console under observation.
static HANDLE log_h_;
static HANDLE WINAPI out_target_(DWORD which) {
    return log_h_ ? log_h_ : GetStdHandle(which);
}
#define GetStdHandle out_target_
#include "m9probe.h"
#undef GetStdHandle

#define N_(a) (sizeof(a) / sizeof((a)[0]))

// ------------------------------------------------------------ run-time imports

#define K32_FNS(X)                                                                                                     \
    X(BOOL, GetConsoleMode, (HANDLE, LPDWORD))                                                                         \
    X(BOOL, SetConsoleMode, (HANDLE, DWORD))                                                                           \
    X(UINT, GetConsoleCP, (void))                                                                                      \
    X(UINT, GetConsoleOutputCP, (void))                                                                                \
    X(BOOL, SetConsoleCP, (UINT))                                                                                      \
    X(BOOL, SetConsoleOutputCP, (UINT))                                                                                \
    X(HWND, GetConsoleWindow, (void))                                                                                  \
    X(DWORD, GetConsoleTitleW, (LPWSTR, DWORD))                                                                        \
    X(DWORD, GetConsoleTitleA, (LPSTR, DWORD))                                                                         \
    X(BOOL, SetConsoleTitleW, (LPCWSTR))                                                                               \
    X(DWORD, GetConsoleOriginalTitleW, (LPWSTR, DWORD))                                                                \
    X(BOOL, GetConsoleScreenBufferInfo, (HANDLE, PCONSOLE_SCREEN_BUFFER_INFO))                                         \
    X(BOOL, GetConsoleScreenBufferInfoEx, (HANDLE, PCONSOLE_SCREEN_BUFFER_INFOEX))                                     \
    X(COORD, GetLargestConsoleWindowSize, (HANDLE))                                                                    \
    X(BOOL, GetConsoleCursorInfo, (HANDLE, PCONSOLE_CURSOR_INFO))                                                      \
    X(BOOL, SetConsoleCursorPosition, (HANDLE, COORD))                                                                 \
    X(BOOL, SetConsoleScreenBufferSize, (HANDLE, COORD))                                                               \
    X(BOOL, SetConsoleWindowInfo, (HANDLE, BOOL, const SMALL_RECT *))                                                  \
    X(BOOL, ReadConsoleW, (HANDLE, LPVOID, DWORD, LPDWORD, PCONSOLE_READCONSOLE_CONTROL))                              \
    X(BOOL, ReadConsoleA, (HANDLE, LPVOID, DWORD, LPDWORD, PCONSOLE_READCONSOLE_CONTROL))                              \
    X(BOOL, ReadConsoleInputW, (HANDLE, PINPUT_RECORD, DWORD, LPDWORD))                                                \
    X(BOOL, PeekConsoleInputW, (HANDLE, PINPUT_RECORD, DWORD, LPDWORD))                                                \
    X(BOOL, WriteConsoleInputW, (HANDLE, const INPUT_RECORD *, DWORD, LPDWORD))                                        \
    X(BOOL, GetNumberOfConsoleInputEvents, (HANDLE, LPDWORD))                                                          \
    X(BOOL, FlushConsoleInputBuffer, (HANDLE))                                                                         \
    X(BOOL, WriteConsoleW, (HANDLE, const VOID *, DWORD, LPDWORD, LPVOID))                                             \
    X(BOOL, WriteConsoleA, (HANDLE, const VOID *, DWORD, LPDWORD, LPVOID))                                             \
    X(BOOL, ReadConsoleOutputCharacterW, (HANDLE, LPWSTR, DWORD, COORD, LPDWORD))                                      \
    X(BOOL, ReadConsoleOutputAttribute, (HANDLE, LPWORD, DWORD, COORD, LPDWORD))                                       \
    X(BOOL, FillConsoleOutputCharacterW, (HANDLE, WCHAR, DWORD, COORD, LPDWORD))                                       \
    X(BOOL, SetConsoleCtrlHandler, (PHANDLER_ROUTINE, BOOL))                                                           \
    X(BOOL, GenerateConsoleCtrlEvent, (DWORD, DWORD))                                                                  \
    X(DWORD, GetConsoleProcessList, (LPDWORD, DWORD))                                                                  \
    X(BOOL, AllocConsole, (void))                                                                                      \
    X(HRESULT, AllocConsoleWithOptions, (void *, void *))                                                              \
    X(BOOL, FreeConsole, (void))                                                                                       \
    X(BOOL, AttachConsole, (DWORD))                                                                                    \
    X(HRESULT, CreatePseudoConsole, (COORD, HANDLE, HANDLE, DWORD, HPCON *))                                           \
    X(HRESULT, ResizePseudoConsole, (HPCON, COORD))                                                                    \
    X(void, ClosePseudoConsole, (HPCON))                                                                               \
    X(HANDLE, CreateConsoleScreenBuffer, (DWORD, DWORD, const SECURITY_ATTRIBUTES *, DWORD, LPVOID))                   \
    X(DWORD, GetFinalPathNameByHandleW, (HANDLE, LPWSTR, DWORD, DWORD))                                                \
    X(BOOL, InitializeProcThreadAttributeList, (LPPROC_THREAD_ATTRIBUTE_LIST, DWORD, DWORD, PSIZE_T))                  \
    X(BOOL, UpdateProcThreadAttribute,                                                                                 \
      (LPPROC_THREAD_ATTRIBUTE_LIST, DWORD, DWORD_PTR, PVOID, SIZE_T, PVOID, PSIZE_T))                                 \
    X(void, DeleteProcThreadAttributeList, (LPPROC_THREAD_ATTRIBUTE_LIST))                                             \
    X(BOOL, CancelSynchronousIo, (HANDLE))                                                                             \
    X(BOOL, WriteConsoleOutputCharacterW, (HANDLE, LPCWSTR, DWORD, COORD, LPDWORD))                                    \
    X(BOOL, FillConsoleOutputAttribute, (HANDLE, WORD, DWORD, COORD, LPDWORD))                                         \
    X(BOOL, ReadConsoleOutputW, (HANDLE, PCHAR_INFO, COORD, COORD, PSMALL_RECT))                                       \
    X(BOOL, WriteConsoleOutputW, (HANDLE, const CHAR_INFO *, COORD, COORD, PSMALL_RECT))                               \
    X(BOOL, ScrollConsoleScreenBufferW, (HANDLE, const SMALL_RECT *, const SMALL_RECT *, COORD, const CHAR_INFO *))    \
    X(BOOL, SetConsoleTextAttribute, (HANDLE, WORD))                                                                   \
    X(BOOL, SetConsoleActiveScreenBuffer, (HANDLE))

#define NT_FNS(X)                                                                                                      \
    X(NTSTATUS, NtCreateFile,                                                                                          \
      (PHANDLE, ACCESS_MASK, POBJECT_ATTRIBUTES, PIO_STATUS_BLOCK, PLARGE_INTEGER, ULONG, ULONG, ULONG, ULONG, PVOID,  \
       ULONG))                                                                                                         \
    X(NTSTATUS, NtQueryObject, (HANDLE, ULONG, PVOID, ULONG, PULONG))                                                  \
    X(NTSTATUS, NtQueryVolumeInformationFile, (HANDLE, PIO_STATUS_BLOCK, PVOID, ULONG, ULONG))                         \
    X(BOOLEAN, RtlDosPathNameToNtPathName_U, (PCWSTR, PUNICODE_STRING, PWSTR *, PVOID))                                \
    X(ULONG, RtlIsDosDeviceName_U, (PCWSTR))                                                                           \
    X(void, RtlFreeUnicodeString, (PUNICODE_STRING))

#define DECL_(r, n, a)                                                                                                 \
    typedef r(WINAPI *n##_f) a;                                                                                        \
    static n##_f p##n;
K32_FNS(DECL_)
NT_FNS(DECL_)

static void load_fns(void) {
    HMODULE k = GetModuleHandleW(L"kernel32.dll");
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
#define LOADK_(r, n, a) p##n = (n##_f)(void *)resolve(k, #n);
#define LOADN_(r, n, a) p##n = (n##_f)(void *)resolve(nt, #n);
    K32_FNS(LOADK_)
    NT_FNS(LOADN_)
}

// AllocConsoleWithOptions' argument and result (consoleapi.h, 26100 SDK).
typedef struct {
    int mode;  // 0 default, 1 new window, 2 no window
    BOOL useShowWindow;
    WORD showWindow;
} ACO_;

// ------------------------------------------------------------ globals

static const char *F_ = "probe";  // the line prefix: the family (or grandchild)
static long long r_;
static DWORD e_;
static DWORD ppid_;  // the parent's process id (names the events)
static HANDLE ev_ready_, ev_sent_;
static unsigned step_;
static HANDLE cin_, cout_;  // the child's console input and output
static DWORD famtid_;
static WCHAR path_[MAX_PATH + 1];
static WCHAR cwd_[MAX_PATH + 1];
static INPUT_RECORD recs_[64];
static INPUT_RECORD peek_[64];
static DWORD pids_[64];
static WCHAR scr_[512];
static WCHAR wbig_[32768];
static ULONGLONG qbuf_[1024];

static const DWORD stdid_[3] = {STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE};
static const char *const stdn_[3] = {"in", "out", "err"};

// ------------------------------------------------------------ lines

static void nl(void) {
    out("\n");
}
static void H(const char *k) {
    out("observe ");
    out(F_);
    out("-");
    out(k);
}
static void H2(const char *a, const char *b) {
    H(a);
    out("-");
    out(b);
}
static void H3(const char *a, const char *b, const char *c) {
    H2(a, b);
    out("-");
    out(c);
}
static void kd(const char *k, long long v) {
    out(" ");
    out(k);
    out("=");
    dec(v);
}
static void kx(const char *k, unsigned long long v) {
    out(" ");
    out(k);
    out("=");
    hex(v);
}
static void ks(const char *k, const char *v) {
    out(" ");
    out(k);
    out("=");
    out(v);
}
static void kyn(const char *k, int v) {
    ks(k, v ? "yes" : "no");
}
static void kxy(const char *k, long long x, long long y) {
    out(" ");
    out(k);
    out("=");
    dec(x);
    out(",");
    dec(y);
}

/// "observe <F>-<key> <result> <error>", the line left open.
#define RV(key, expr)                                                                                                  \
    do {                                                                                                               \
        SetLastError(0);                                                                                               \
        r_ = (long long)(expr);                                                                                        \
        e_ = GetLastError();                                                                                           \
        H(key);                                                                                                        \
        out(" ");                                                                                                      \
        dec(r_);                                                                                                       \
        out(" ");                                                                                                      \
        dec(e_);                                                                                                       \
    } while (0)
#define RV2(a, b, expr)                                                                                                \
    do {                                                                                                               \
        SetLastError(0);                                                                                               \
        r_ = (long long)(expr);                                                                                        \
        e_ = GetLastError();                                                                                           \
        H2(a, b);                                                                                                      \
        out(" ");                                                                                                      \
        dec(r_);                                                                                                       \
        out(" ");                                                                                                      \
        dec(e_);                                                                                                       \
    } while (0)

static char cj_[8][96];
static unsigned cjn_;
/// "a-b" in one of eight rotating buffers.
static const char *cj(const char *a, const char *b) {
    char *d = cj_[cjn_++ & 7];
    unsigned k = 0;
    while (*a && k < 46)
        d[k++] = *a++;
    d[k++] = '-';
    while (*b && k < 94)
        d[k++] = *b++;
    d[k] = 0;
    return d;
}

static int streq(const char *a, const char *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

/// Bytes: 0x21..0x7e (and space when `space`) as they are, the backslash
/// and others as \xHH; "(empty)" for none.
static void put_esc(const void *pv, unsigned n, int space) {
    static const char d[] = "0123456789abcdef";
    const unsigned char *p = (const unsigned char *)pv;
    if (n == 0)
        out("(empty)");
    for (unsigned i = 0; i < n; i++) {
        unsigned char c = p[i];
        if ((c > 0x20 && c < 0x7f && c != '\\') || (space && c == 0x20)) {
            char ch = (char)c;
            out_n(&ch, 1);
        } else {
            char t[4] = {'\\', 'x', d[c >> 4], d[c & 15]};
            out_n(t, 4);
        }
    }
}

static WCHAR *wascii(WCHAR *d, const char *s) {
    while (*s)
        *d++ = (WCHAR)(unsigned char)*s++;
    *d = 0;
    return d;
}

/// "<family>.log", or "<family>-grand-<kind>.log".
static void logname(WCHAR *d, const char *fam_name, const char *kind) {
    d = wascii(d, fam_name);
    if (kind) {
        d = wput(d, L"-grand-");
        d = wascii(d, kind);
    }
    wput(d, L".log");
}

/// The file's bytes to out() (a missing file prints "<what>-missing").
static void copy_file(const WCHAR *name, const char *what) {
    HANDLE h = CreateFileW(name, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 0, OPEN_EXISTING,
                           0, 0);
    if (h == INVALID_HANDLE_VALUE) {
        H2(what, "missing");
        out(" ");
        dec(GetLastError());
        nl();
        return;
    }
    char last = '\n';
    for (;;) {
        DWORD got = 0;
        if (!ReadFile(h, big, sizeof big, &got, 0) || got == 0)
            break;
        out_n((const char *)big, got);
        last = (char)big[got - 1];
    }
    if (last != '\n')
        nl();
    CloseHandle(h);
}

static HANDLE ev_(const WCHAR *suffix, int create) {
    WCHAR n[64];
    WCHAR *p = wput(n, L"Local\\m9con-");
    p = wnum(p, ppid_);
    *p++ = '-';
    wput(p, suffix);
    return create ? CreateEventW(0, FALSE, FALSE, n) : OpenEventW(EVENT_MODIFY_STATE | SYNCHRONIZE, FALSE, n);
}

// ------------------------------------------------------------ handles and modes

static const char *kind_(HANDLE h) {
    DWORD e = GetLastError(), n = 0;
    CONSOLE_SCREEN_BUFFER_INFO b;
    int in = pGetNumberOfConsoleInputEvents(h, &n) != 0;
    int o = pGetConsoleScreenBufferInfo(h, &b) != 0;
    SetLastError(e);
    return in && o ? "both" : in ? "input" : o ? "output" : "none";
}

static const char *hval_(HANDLE h) {
    return !h ? "null" : h == INVALID_HANDLE_VALUE ? "invalid" : "set";
}

static DWORD mval(HANDLE h) {
    DWORD m = 0;
    return pGetConsoleMode(h, &m) ? m : 0xffffffff;
}

static void put_mode(HANDLE h) {
    DWORD m = 0;
    SetLastError(0);
    BOOL ok = pGetConsoleMode(h, &m);
    DWORD e = GetLastError();
    out(" mode=");
    dec(ok);
    out(",");
    dec(e);
    out(",");
    hex(ok ? m : 0);
}

static void put_handle(HANDLE h) {
    ks("handle", hval_(h));
    if (!h || h == INVALID_HANDLE_VALUE)
        return;
    kd("type", GetFileType(h));
    put_mode(h);
    ks("kind", kind_(h));
    DWORD f = 0;
    if (GetHandleInformation(h, &f))
        kx("hflags", f);
    else
        kd("hflags-err", GetLastError());
}

/// "<prefix>-in|out|err" lines and "<prefix>-rel".
static void std_report(const char *prefix) {
    HANDLE h[3];
    for (int i = 0; i < 3; i++) {
        h[i] = GetStdHandle(stdid_[i]);
        H2(prefix, stdn_[i]);
        put_handle(h[i]);
        nl();
    }
    H2(prefix, "rel");
    ks("in-out", h[0] == h[1] ? "same" : "other");
    ks("out-err", h[1] == h[2] ? "same" : "other");
    nl();
}

/// Each std handle against `o`: same|other.
static void std_same(const char *key, const HANDLE *o) {
    H(key);
    for (int i = 0; i < 3; i++) {
        HANDLE h = GetStdHandle(stdid_[i]);
        ks(stdn_[i], h == o[i] ? "same" : "other");
    }
    nl();
}

static const unsigned char *params_(void) {
    const unsigned char *teb = (const unsigned char *)NtCurrentTeb();
    const unsigned char *peb = *(const unsigned char *const *)(teb + 0x60);
    return *(const unsigned char *const *)(peb + 0x20);
}

static void put_params(void) {
    const unsigned char *p = params_();
    kx("consoleflags", *(const ULONG *)(p + 0x18));
    LONG_PTR h = *(const LONG_PTR *)(p + 0x10);
    out(" consolehandle=");
    if (h == 0)
        out("null");
    else if (h < 0 && h >= -3) {
        out("sentinel");
        dec(h);
    } else
        out("set");
}

static const char *accn_(DWORD a) {
    return a == 0 ? "0" : a == GENERIC_READ ? "r" : a == GENERIC_WRITE ? "w" : "rw";
}

static void open_one(const char *key, const WCHAR *name, DWORD acc, DWORD share, DWORD disp) {
    SetLastError(0);
    HANDLE h = CreateFileW(name, acc, share, 0, disp, FILE_ATTRIBUTE_NORMAL, 0);
    DWORD e = GetLastError();
    H(key);
    out(" ");
    put_name(name, wlen(name));
    ks("acc", accn_(acc));
    ks("share", share ? "rw" : "none");
    ks("disp", disp == OPEN_EXISTING ? "open" : "create");
    if (h == INVALID_HANDLE_VALUE) {
        out(" fail ");
        dec(e);
    } else {
        out(" ok");
        kd("err", e);
        kd("type", GetFileType(h));
        ks("kind", kind_(h));
        CloseHandle(h);
    }
    nl();
}

static void nt_open(const WCHAR *nt, ACCESS_MASK acc) {
    UNICODE_STRING u;
    us(&u, nt);
    OBJECT_ATTRIBUTES o;
    oa(&o, 0, &u, OBJ_CASE_INSENSITIVE);
    IO_STATUS_BLOCK io;
    zero(&io, sizeof io);
    HANDLE h = 0;
    // FILE_OPEN, FILE_SYNCHRONOUS_IO_NONALERT.
    NTSTATUS s = pNtCreateFile(&h, acc | SYNCHRONIZE, &o, &io, 0, 0, FILE_SHARE_READ | FILE_SHARE_WRITE, 1, 0x20, 0, 0);
    H("ntopen");
    out(" ");
    put_name(nt, wlen(nt));
    ks("acc", accn_(acc));
    out(" ");
    hex((ULONG)s);
    if (s >= 0 && h) {
        kd("type", GetFileType(h));
        ks("kind", kind_(h));
        CloseHandle(h);
    }
    nl();
}

static const WCHAR *const ntnames_[] = {L"\\??\\CON",
                                        L"\\??\\CONIN$",
                                        L"\\??\\CONOUT$",
                                        L"\\Device\\ConDrv\\CurrentIn",
                                        L"\\Device\\ConDrv\\CurrentOut",
                                        L"\\Device\\ConDrv\\Console"};

// ------------------------------------------------------------ screen and input

static int width_(void) {
    CONSOLE_SCREEN_BUFFER_INFO b;
    zero(&b, sizeof b);
    if (!pGetConsoleScreenBufferInfo(cout_, &b) || b.dwSize.X <= 0)
        return 80;
    return b.dwSize.X < 500 ? b.dwSize.X : 500;
}

/// "<F>-screen-<key> <row's characters, trailing spaces trimmed>".
static void screen_row(const char *key, int row) {
    DWORD n = 0;
    COORD c = {0, (SHORT)row};
    SetLastError(0);
    BOOL ok = pReadConsoleOutputCharacterW(cout_, scr_, (DWORD)width_(), c, &n);
    DWORD e = GetLastError();
    H2("screen", key);
    if (!ok) {
        out(" fail ");
        dec(e);
        nl();
        return;
    }
    while (n && scr_[n - 1] == ' ')
        n--;
    out(" ");
    put_name(scr_, n);
    nl();
}

/// "<F>-screen-<key>-cursor x,y".
static void screen_cursor(const char *key) {
    CONSOLE_SCREEN_BUFFER_INFO b;
    zero(&b, sizeof b);
    SetLastError(0);
    BOOL ok = pGetConsoleScreenBufferInfo(cout_, &b);
    DWORD e = GetLastError();
    H3("screen", key, "cursor");
    if (!ok) {
        out(" fail ");
        dec(e);
    } else {
        out(" ");
        dec(b.dwCursorPosition.X);
        out(",");
        dec(b.dwCursorPosition.Y);
    }
    nl();
}

static void at_row(int row) {
    DWORD n = 0;
    COORD c = {0, (SHORT)row};
    pFillConsoleOutputCharacterW(cout_, ' ', (DWORD)width_(), c, &n);
    pSetConsoleCursorPosition(cout_, c);
}

static void clear_screen(void) {
    CONSOLE_SCREEN_BUFFER_INFO b;
    zero(&b, sizeof b);
    pGetConsoleScreenBufferInfo(cout_, &b);
    DWORD n = 0, cells = (DWORD)b.dwSize.X * (DWORD)b.dwSize.Y;
    COORD c = {0, 0};
    pFillConsoleOutputCharacterW(cout_, ' ', cells ? cells : 80 * 25, c, &n);
    pSetConsoleCursorPosition(cout_, c);
}

static void put_rec(const INPUT_RECORD *r) {
    kx("type", r->EventType);
    switch (r->EventType) {
    case KEY_EVENT: {
        const KEY_EVENT_RECORD *k = &r->Event.KeyEvent;
        kd("down", k->bKeyDown);
        kd("rep", k->wRepeatCount);
        kx("vk", k->wVirtualKeyCode);
        kx("scan", k->wVirtualScanCode);
        kx("ch", (WORD)k->uChar.UnicodeChar);
        kx("ctl", k->dwControlKeyState);
        break;
    }
    case WINDOW_BUFFER_SIZE_EVENT:
        kxy("size", r->Event.WindowBufferSizeEvent.dwSize.X, r->Event.WindowBufferSizeEvent.dwSize.Y);
        break;
    case MOUSE_EVENT:
        kxy("pos", r->Event.MouseEvent.dwMousePosition.X, r->Event.MouseEvent.dwMousePosition.Y);
        kx("btn", r->Event.MouseEvent.dwButtonState);
        kx("ctl", r->Event.MouseEvent.dwControlKeyState);
        kx("flags", r->Event.MouseEvent.dwEventFlags);
        break;
    case FOCUS_EVENT:
        kd("focus", r->Event.FocusEvent.bSetFocus);
        break;
    case MENU_EVENT:
        kx("cmd", r->Event.MenuEvent.dwCommandId);
        break;
    default:
        break;
    }
}

static void recs_lines(const char *key, const INPUT_RECORD *r, DWORD n) {
    for (DWORD i = 0; i < n && i < 64; i++) {
        H2(key, num(i));
        put_rec(&r[i]);
        nl();
    }
}

/// Is a record in the input buffer: 0 any key down, 1 a key down with a
/// character, 2 a carriage return down (a line read can end)?
static int peek_for(int what) {
    DWORD n = 0;
    if (!pPeekConsoleInputW(cin_, peek_, 64, &n))
        return 0;
    for (DWORD i = 0; i < n; i++) {
        if (peek_[i].EventType != KEY_EVENT || !peek_[i].Event.KeyEvent.bKeyDown)
            continue;
        WCHAR c = peek_[i].Event.KeyEvent.uChar.UnicodeChar;
        if (what == 0 || (what == 1 && c) || (what == 2 && c == '\r'))
            return 1;
    }
    return 0;
}
static int has_key(void) {
    return peek_for(0);
}
static int has_char(void) {
    return peek_for(1);
}
static int has_line(void) {
    return peek_for(2);
}

static void key_rec(INPUT_RECORD *r, int down, WORD vk, WCHAR ch) {
    zero(r, sizeof *r);
    r->EventType = KEY_EVENT;
    r->Event.KeyEvent.bKeyDown = down;
    r->Event.KeyEvent.wRepeatCount = 1;
    r->Event.KeyEvent.wVirtualKeyCode = vk;
    r->Event.KeyEvent.uChar.UnicodeChar = ch;
}

/// WriteConsoleInputW of each ASCII character of `s` as a key down and up.
static DWORD inject(const char *s) {
    static INPUT_RECORD ir[32];
    DWORD k = 0, w = 0;
    for (; *s && k < 30; s++) {
        WCHAR c = (WCHAR)(unsigned char)*s;
        WORD vk = c == '\r' ? VK_RETURN : (c >= 'a' && c <= 'z') ? (WORD)(c - 32) : (c >= '0' && c <= '9') ? c : 0;
        key_rec(&ir[k++], 1, vk, c);
        key_rec(&ir[k++], 0, vk, c);
    }
    pWriteConsoleInputW(cin_, ir, k, &w);
    return w;
}

// ------------------------------------------------------------ input sync

/// Ready, then wait for the parent's sent (at most 10 s).
static int sync_(void) {
    unsigned k = step_++;
    SetEvent(ev_ready_);
    DWORD w = WaitForSingleObject(ev_sent_, 10000);
    if (w != WAIT_OBJECT_0) {
        H("sync-timeout");
        out(" ");
        dec(k);
        nl();
        return 0;
    }
    return 1;
}

static void step_check(unsigned k) {
    if (k != step_) {
        H("step-mismatch");
        out(" ");
        dec(k);
        out(" ");
        dec(step_);
        nl();
    }
}

/// Script step `k`: flush the input buffer, then sync.
static int feed(unsigned k) {
    step_check(k);
    pFlushConsoleInputBuffer(cin_);
    return sync_();
}

/// Script step `k` without the flush.
static int feed_raw(unsigned k) {
    step_check(k);
    return sync_();
}

static void none_(const char *key) {
    H(key);
    out(" no-input");
    nl();
}

// ------------------------------------------------------------ grandchildren

static WCHAR gcmd_[MAX_PATH + 128];

static HANDLE grand_start(const char *kind, DWORD flags, BOOL inherit, STARTUPINFOW *si, DWORD *pid) {
    WCHAR *c = gcmd_;
    *c++ = '"';
    c = wput(c, path_);
    *c++ = '"';
    c = wput(c, L" --grand ");
    c = wascii(c, kind);
    c = wput(c, L" --parent ");
    wnum(c, ppid_);
    WCHAR ln[96];
    logname(ln, F_, kind);
    DeleteFileW(ln);
    STARTUPINFOW s0;
    if (!si) {
        zero(&s0, sizeof s0);
        s0.cb = sizeof s0;
        si = &s0;
    }
    PROCESS_INFORMATION pi;
    zero(&pi, sizeof pi);
    SetLastError(0);
    BOOL ok = CreateProcessW(0, gcmd_, 0, 0, inherit, flags, 0, 0, si, &pi);
    DWORD e = GetLastError();
    H3("grand", kind, "start");
    kd("ok", ok);
    kd("err", e);
    nl();
    if (!ok)
        return 0;
    CloseHandle(pi.hThread);
    if (pid)
        *pid = pi.dwProcessId;
    return pi.hProcess;
}

static void grand_finish(const char *kind, HANDLE p, DWORD ms) {
    if (!p)
        return;
    DWORD w = WaitForSingleObject(p, ms);
    if (w != WAIT_OBJECT_0) {
        TerminateProcess(p, 0xdead);
        WaitForSingleObject(p, 2000);
    }
    DWORD code = 0;
    GetExitCodeProcess(p, &code);
    CloseHandle(p);
    WCHAR ln[96];
    logname(ln, F_, kind);
    copy_file(ln, cj("grand", kind));
    H3("grand", kind, "exit");
    ks("wait", w == WAIT_OBJECT_0 ? "exited" : "timeout");
    kx("code", code);
    nl();
}

// ------------------------------------------------------------ self (parent)

static void fam_self(void) {
    std_report("std");
    H("window");
    ks("null", pGetConsoleWindow() ? "no" : "yes");
    nl();
    RV("cp-in", pGetConsoleCP());
    nl();
    RV("cp-out", pGetConsoleOutputCP());
    nl();
    H("params");
    put_params();
    nl();
    RV("process-list", pGetConsoleProcessList(pids_, 64));
    nl();
}

// ------------------------------------------------------------ nocons

static BOOL WINAPI nop_handler_(DWORD t) {
    (void)t;
    return FALSE;
}

static void fam_nocons(void) {
    HANDLE si = GetStdHandle(STD_INPUT_HANDLE), so = GetStdHandle(STD_OUTPUT_HANDLE);
    DWORD m = 0, n = 0;
    std_report("std");
    H("params");
    put_params();
    nl();
    RV("mode-in", pGetConsoleMode(si, &m));
    nl();
    RV("mode-null", pGetConsoleMode(0, &m));
    nl();
    RV("set-mode-in", pSetConsoleMode(si, 0x7));
    nl();
    RV("cp-in", pGetConsoleCP());
    nl();
    RV("cp-out", pGetConsoleOutputCP());
    nl();
    RV("set-cp-in", pSetConsoleCP(437));
    nl();
    RV("set-cp-out", pSetConsoleOutputCP(437));
    nl();
    RV("window", pGetConsoleWindow() != 0);
    nl();
    RV("title-w", pGetConsoleTitleW(wbuf, 64));
    nl();
    RV("title-a", pGetConsoleTitleA(abuf, 64));
    nl();
    RV("set-title", pSetConsoleTitleW(L"x"));
    nl();
    RV("original-title", pGetConsoleOriginalTitleW(wbuf, 64));
    nl();
    CONSOLE_SCREEN_BUFFER_INFO b;
    RV("csbi", pGetConsoleScreenBufferInfo(so, &b));
    nl();
    SetLastError(0);
    COORD c = pGetLargestConsoleWindowSize(so);
    DWORD e = GetLastError();
    H("largest");
    kxy("size", c.X, c.Y);
    kd("err", e);
    nl();
    CONSOLE_CURSOR_INFO ci;
    RV("cursor-info", pGetConsoleCursorInfo(so, &ci));
    nl();
    COORD z = {0, 0};
    RV("set-cursor", pSetConsoleCursorPosition(so, z));
    nl();
    RV("write-console", pWriteConsoleW(so, L"x", 1, &n, 0));
    nl();
    RV("write-console-a", pWriteConsoleA(so, "x", 1, &n, 0));
    nl();
    RV("read-console", pReadConsoleW(si, wbuf, 4, &n, 0));
    nl();
    RV("input-events", pGetNumberOfConsoleInputEvents(si, &n));
    nl();
    RV("flush-input", pFlushConsoleInputBuffer(si));
    nl();
    RV("peek-input", pPeekConsoleInputW(si, recs_, 1, &n));
    nl();
    RV("process-list", pGetConsoleProcessList(pids_, 64));
    nl();
    RV("gen-c", pGenerateConsoleCtrlEvent(CTRL_C_EVENT, 0));
    nl();
    RV("gen-break", pGenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, 0));
    nl();
    SetLastError(0);
    HANDLE sb = pCreateConsoleScreenBuffer(GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, 0,
                                           CONSOLE_TEXTMODE_BUFFER, 0);
    e = GetLastError();
    H("new-buffer");
    ks("handle", hval_(sb));
    kd("err", e);
    nl();
    if (sb && sb != INVALID_HANDLE_VALUE)
        CloseHandle(sb);
    RV("free", pFreeConsole());
    nl();
    RV("ctrl-add", pSetConsoleCtrlHandler(nop_handler_, TRUE));
    nl();
    RV("ctrl-remove", pSetConsoleCtrlHandler(nop_handler_, FALSE));
    nl();
    RV("ctrl-remove-again", pSetConsoleCtrlHandler(nop_handler_, FALSE));
    nl();
    RV("ctrl-ignore-on", pSetConsoleCtrlHandler(0, TRUE));
    put_params();
    nl();
    RV("ctrl-ignore-off", pSetConsoleCtrlHandler(0, FALSE));
    put_params();
    nl();
    static const WCHAR *const names[] = {L"CON", L"CONIN$", L"CONOUT$"};
    static const DWORD accs[] = {GENERIC_READ | GENERIC_WRITE, GENERIC_READ, GENERIC_WRITE};
    for (unsigned i = 0; i < N_(names); i++)
        for (unsigned a = 0; a < N_(accs); a++)
            open_one("open", names[i], accs[a], FILE_SHARE_READ | FILE_SHARE_WRITE, OPEN_EXISTING);
    for (unsigned i = 0; i < N_(ntnames_); i++)
        nt_open(ntnames_[i], GENERIC_READ | GENERIC_WRITE);
    H("mode-file");
    put_mode(log_h_);
    nl();
}

// ------------------------------------------------------------ handles

static const WCHAR *const hnames_[] = {L"CONIN$",
                                       L"CONOUT$",
                                       L"CON",
                                       L"conin$",
                                       L"conout$",
                                       L"con",
                                       L"\\\\.\\CONIN$",
                                       L"\\\\.\\CONOUT$",
                                       L"\\\\.\\CON",
                                       L"\\\\?\\CON",
                                       L"CON:",
                                       L"CON.txt",
                                       L"C:\\Windows\\CON",
                                       L"CONIN$ ",
                                       L"NUL"};

static void leftover_(const WCHAR *name, const WCHAR *full) {
    DWORD a = GetFileAttributesW(full);
    H("leftover");
    out(" ");
    put_name(name, wlen(name));
    kyn("exists", a != INVALID_FILE_ATTRIBUTES);
    if (a != INVALID_FILE_ATTRIBUTES)
        kd("deleted", DeleteFileW(full));
    nl();
}

/// An NT name with "\??\<working directory>" shown as "<cwd>".
static void put_ntname(const WCHAR *s, unsigned n) {
    static WCHAR pre[MAX_PATH + 8];
    WCHAR *e = wput(pre, L"\\??\\");
    wput(e, cwd_);
    unsigned pl = wlen(pre), i = 0;
    while (i < pl && i < n && s[i] == pre[i])
        i++;
    if (cwd_[0] && i == pl) {
        out("<cwd>");
        put_name(s + pl, n - pl);
    } else
        put_name(s, n);
}

static void rtl_one(const WCHAR *name) {
    UNICODE_STRING u;
    zero(&u, sizeof u);
    PWSTR part = 0;
    BOOLEAN ok = pRtlDosPathNameToNtPathName_U(name, &u, &part, 0);
    H("rtl-nt");
    out(" ");
    put_name(name, wlen(name));
    kd("ok", ok);
    if (ok) {
        out(" nt=");
        put_ntname(u.Buffer, u.Length / 2);
        ks("filepart", part ? "set" : "null");
        pRtlFreeUnicodeString(&u);
    }
    nl();
    ULONG d = pRtlIsDosDeviceName_U(name);
    H("rtl-dosdevice");
    out(" ");
    put_name(name, wlen(name));
    kd("offset", d >> 16);
    kd("len", d & 0xffff);
    nl();
}

static void obj_query(const char *which, HANDLE h) {
    ULONG len = 0;
    zero(qbuf_, sizeof qbuf_);
    NTSTATUS s = pNtQueryObject(h, 2 /* ObjectTypeInformation */, qbuf_, sizeof qbuf_, &len);
    H2("object-type", which);
    out(" ");
    hex((ULONG)s);
    if (s >= 0) {
        UNICODE_STRING *u = (UNICODE_STRING *)qbuf_;
        out(" ");
        put_name(u->Buffer, u->Buffer ? u->Length / 2 : 0);
    }
    nl();
    zero(qbuf_, sizeof qbuf_);
    s = pNtQueryObject(h, 1 /* ObjectNameInformation */, qbuf_, sizeof qbuf_, &len);
    H2("object-name", which);
    out(" ");
    hex((ULONG)s);
    if (s >= 0) {
        UNICODE_STRING *u = (UNICODE_STRING *)qbuf_;
        out(" ");
        put_name(u->Buffer, u->Buffer ? u->Length / 2 : 0);
    }
    nl();
    IO_STATUS_BLOCK io;
    zero(&io, sizeof io);
    zero(qbuf_, 16);
    s = pNtQueryVolumeInformationFile(h, &io, qbuf_, 8, 4 /* FileFsDeviceInformation */);
    H2("fs-device", which);
    out(" ");
    hex((ULONG)s);
    if (s >= 0) {
        kx("devtype", ((ULONG *)qbuf_)[0]);
        kx("chars", ((ULONG *)qbuf_)[1]);
    }
    nl();
}

static void file_fns(const char *which, HANDLE h) {
    BY_HANDLE_FILE_INFORMATION bi;
    DWORD hi = 0;
    RV2("final-path", which, pGetFinalPathNameByHandleW(h, wbuf, 512, 0));
    nl();
    RV2("file-info", which, GetFileInformationByHandle(h, &bi));
    nl();
    RV2("file-size", which, (DWORD)GetFileSize(h, &hi));
    nl();
    RV2("set-pointer", which, (DWORD)SetFilePointer(h, 0, 0, FILE_CURRENT));
    nl();
    RV2("flush", which, FlushFileBuffers(h));
    nl();
}

static void dup_close(const char *which, HANDLE h) {
    HANDLE d = 0;
    HANDLE me = GetCurrentProcess();
    RV2("dup", which, DuplicateHandle(me, h, me, &d, 0, FALSE, DUPLICATE_SAME_ACCESS));
    int ok = r_ != 0;
    if (ok) {
        ks("kind", kind_(d));
        put_mode(d);
    }
    nl();
    if (!ok)
        return;
    SetLastError(0);
    BOOL c = CloseHandle(d);
    DWORD ce = GetLastError();
    DWORD m = 0;
    SetLastError(0);
    BOOL g = pGetConsoleMode(d, &m);
    DWORD ge = GetLastError();
    H2("dup-closed", which);
    kd("close", c);
    kd("close-err", ce);
    kd("mode", g);
    kd("mode-err", ge);
    nl();
}

static void fam_handles(void) {
    famtid_ = GetCurrentThreadId();
    std_report("std");
    static const DWORD accs[] = {0, GENERIC_READ, GENERIC_WRITE, GENERIC_READ | GENERIC_WRITE};
    static const DWORD shares[] = {0, FILE_SHARE_READ | FILE_SHARE_WRITE};
    static const DWORD disps[] = {OPEN_EXISTING, CREATE_ALWAYS};
    for (unsigned i = 0; i < N_(hnames_); i++)
        for (unsigned a = 0; a < N_(accs); a++)
            for (unsigned s = 0; s < N_(shares); s++)
                for (unsigned d = 0; d < N_(disps); d++)
                    open_one("open", hnames_[i], accs[a], shares[s], disps[d]);
    GetCurrentDirectoryW(MAX_PATH, cwd_);
    static WCHAR full[MAX_PATH + 32];
    WCHAR *p = wput(full, L"\\\\?\\");
    p = wput(p, cwd_);
    wput(p, L"\\CON.txt");
    leftover_(L"CON.txt", full);
    leftover_(L"C:\\Windows\\CON", L"\\\\?\\C:\\Windows\\CON");
    for (unsigned i = 0; i < N_(hnames_); i++)
        rtl_one(hnames_[i]);
    for (unsigned i = 0; i < N_(ntnames_); i++) {
        nt_open(ntnames_[i], GENERIC_READ | GENERIC_WRITE);
        nt_open(ntnames_[i], GENERIC_READ);
    }
    obj_query("in", cin_);
    obj_query("out", cout_);
    file_fns("in", cin_);
    file_fns("out", cout_);
    dup_close("in", cin_);
    dup_close("out", cout_);
}

// ------------------------------------------------------------ modes

static void set_get(const char *which, HANDLE h, DWORD v, DWORD restore) {
    RV2(which, numx(v), pSetConsoleMode(h, v));
    kx("now", mval(h));
    nl();
    pSetConsoleMode(h, restore);
}

static HANDLE open_con(const WCHAR *n) {
    return CreateFileW(n, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, OPEN_EXISTING, 0, 0);
}

static void fam_modes(void) {
    famtid_ = GetCurrentThreadId();
    HANDLE ci = open_con(L"CONIN$"), co = open_con(L"CONOUT$");
    for (int i = 0; i < 3; i++) {
        H2("default-std", stdn_[i]);
        put_mode(GetStdHandle(stdid_[i]));
        nl();
    }
    H("default-conin");
    put_mode(ci);
    nl();
    H("default-conout");
    put_mode(co);
    nl();
    DWORD din = mval(ci), dout = mval(co);
    static const DWORD inb[] = {0x1, 0x2, 0x4,   0x8,    0x10,       0x20, 0x40, 0x80, 0x100,
                                0x200, 0x0, 0x3ff, 0x400, 0x1000, 0x80000000, 0x5,  0x84};
    static const DWORD outb[] = {0x1, 0x2, 0x4, 0x8, 0x10, 0x0, 0x1f, 0x20, 0x100, 0x80000000, 0xc};
    static const DWORD out_on_in[] = {0x10, 0x1f};
    static const DWORD in_on_out[] = {0x20, 0x80, 0x200, 0x1f7};
    for (unsigned i = 0; i < N_(inb); i++)
        set_get("set-in", ci, inb[i], din);
    for (unsigned i = 0; i < N_(outb); i++)
        set_get("set-out", co, outb[i], dout);
    for (unsigned i = 0; i < N_(out_on_in); i++)
        set_get("set-outbits-on-in", ci, out_on_in[i], din);
    for (unsigned i = 0; i < N_(in_on_out); i++)
        set_get("set-inbits-on-out", co, in_on_out[i], dout);

    RV("shared-in", pSetConsoleMode(ci, 0x3));
    HANDLE ci2 = open_con(L"CONIN$");
    kx("std-in", mval(GetStdHandle(STD_INPUT_HANDLE)));
    kx("conin2", mval(ci2));
    nl();
    pSetConsoleMode(ci, din);
    CloseHandle(ci2);
    RV("shared-out", pSetConsoleMode(co, 0x1));
    HANDLE co2 = open_con(L"CONOUT$");
    kx("std-out", mval(GetStdHandle(STD_OUTPUT_HANDLE)));
    kx("std-err", mval(GetStdHandle(STD_ERROR_HANDLE)));
    kx("conout2", mval(co2));
    nl();
    pSetConsoleMode(co, dout);
    CloseHandle(co2);

    SetLastError(0);
    HANDLE sb = pCreateConsoleScreenBuffer(GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, 0,
                                           CONSOLE_TEXTMODE_BUFFER, 0);
    DWORD e = GetLastError();
    H("new-buffer");
    ks("handle", hval_(sb));
    kd("err", e);
    if (sb && sb != INVALID_HANDLE_VALUE)
        put_mode(sb);
    nl();
    if (sb && sb != INVALID_HANDLE_VALUE) {
        RV("new-buffer-set", pSetConsoleMode(sb, 0x1));
        kx("now", mval(sb));
        kx("std-out", mval(GetStdHandle(STD_OUTPUT_HANDLE)));
        nl();
        CloseHandle(sb);
    }

    H("file");
    put_mode(log_h_);
    nl();
    RV("file-set", pSetConsoleMode(log_h_, 0x1));
    nl();
    HANDLE pr = 0, pw = 0;
    if (CreatePipe(&pr, &pw, 0, 0)) {
        H("pipe-read");
        put_mode(pr);
        nl();
        H("pipe-write");
        put_mode(pw);
        nl();
        CloseHandle(pr);
        CloseHandle(pw);
    }
    HANDLE nul = open_con(L"NUL");
    H("nul");
    put_mode(nul);
    nl();
    if (nul != INVALID_HANDLE_VALUE)
        CloseHandle(nul);
    CloseHandle(ci);
    CloseHandle(co);
}

// ------------------------------------------------------------ cp

static void cpw(const char *cp, const char *key, int file, const char *s, DWORD n, int row) {
    at_row(row);
    DWORD w = 0;
    RV2(key, cp, file ? WriteFile(cout_, s, n, &w, 0) : pWriteConsoleA(cout_, s, n, &w, 0));
    kd("n", w);
    nl();
    const char *k = cj(key, cp);
    screen_row(k, row);
    screen_cursor(k);
}

static void cpsplit(const char *cp, const char *key, int file, int row) {
    at_row(row);
    DWORD w = 0;
    const char *k1 = cj(key, "1"), *k2 = cj(key, "2");
    RV2(k1, cp, file ? WriteFile(cout_, "\xc3", 1, &w, 0) : pWriteConsoleA(cout_, "\xc3", 1, &w, 0));
    kd("n", w);
    nl();
    RV2(k2, cp, file ? WriteFile(cout_, "\xa9", 1, &w, 0) : pWriteConsoleA(cout_, "\xa9", 1, &w, 0));
    kd("n", w);
    nl();
    const char *k = cj(key, cp);
    screen_row(k, row);
    screen_cursor(k);
}

static void fam_cp(void) {
    famtid_ = GetCurrentThreadId();
    UINT ic = pGetConsoleCP(), oc = pGetConsoleOutputCP();
    H("default");
    kd("in", ic);
    kd("out", oc);
    kd("acp", GetACP());
    kd("oemcp", GetOEMCP());
    nl();
    static const UINT cps[] = {65001, 437, 1252, 932, 1200, 0, 12345};
    for (unsigned i = 0; i < N_(cps); i++) {
        RV2("set-in", num(cps[i]), pSetConsoleCP(cps[i]));
        kd("now", pGetConsoleCP());
        nl();
        pSetConsoleCP(ic);
        RV2("set-out", num(cps[i]), pSetConsoleOutputCP(cps[i]));
        kd("now", pGetConsoleOutputCP());
        nl();
        pSetConsoleOutputCP(oc);
    }
    clear_screen();
    int row = 1;
    static const UINT wcps[] = {437, 65001};
    for (unsigned i = 0; i < N_(wcps); i++) {
        const char *cn = wcps[i] == 437 ? "437" : "65001";
        pSetConsoleOutputCP(wcps[i]);
        cpw(cn, "wca-c3a9", 0, "\xc3\xa9", 2, row++);
        cpw(cn, "wf-c3a9", 1, "\xc3\xa9", 2, row++);
        cpw(cn, "wca-82", 0, "\x82", 1, row++);
        cpw(cn, "wf-82", 1, "\x82", 1, row++);
        cpsplit(cn, "wca-split", 0, row++);
        cpsplit(cn, "wf-split", 1, row++);
    }
    pSetConsoleOutputCP(oc);
    pSetConsoleCP(ic);
}

// ------------------------------------------------------------ title

static void title_w(const char *key, DWORD n) {
    for (int i = 0; i < 80; i++)
        wbuf[i] = 'Z';
    RV2(key, num(n), pGetConsoleTitleW(wbuf, n));
    unsigned k = 0;
    while (k < n && k < 80 && wbuf[k])
        k++;
    out(" text=");
    put_name(wbuf, k);
    kyn("nul", k < n && k < 80 && wbuf[k] == 0);
    nl();
}

static void title_a(const char *key, DWORD n) {
    for (int i = 0; i < 80; i++)
        abuf[i] = 'Z';
    RV2(key, num(n), pGetConsoleTitleA(abuf, n));
    unsigned k = 0;
    while (k < n && k < 80 && abuf[k])
        k++;
    out(" text=");
    put_esc(abuf, k, 0);
    kyn("nul", k < n && k < 80 && abuf[k] == 0);
    nl();
}

static void fam_title(void) {
    famtid_ = GetCurrentThreadId();
    RV("set", pSetConsoleTitleW(L"m9 title \u00e9"));
    nl();
    static const DWORD sizes[] = {0, 1, 5, 64};
    for (unsigned i = 0; i < N_(sizes); i++)
        title_w("get-w", sizes[i]);
    for (unsigned i = 0; i < N_(sizes); i++)
        title_a("get-a", sizes[i]);
    wbuf[0] = 0;
    RV("original", pGetConsoleOriginalTitleW(wbuf, 1024));
    wbuf[1023] = 0;
    kd("len", wlen(wbuf));
    kyn("module-path", weq(wbuf, path_));
    kyn("cmdline", weq(wbuf, GetCommandLineW()));
    nl();
    RV("set-empty", pSetConsoleTitleW(L""));
    nl();
    wbuf[0] = 'Z';
    wbuf[1] = 0;
    RV("get-empty", pGetConsoleTitleW(wbuf, 64));
    kd("len", wlen(wbuf));
    nl();
    for (int i = 0; i < 1000; i++)
        wbuf2[i] = (WCHAR)('a' + i % 26);
    wbuf2[1000] = 0;
    RV("set-1000", pSetConsoleTitleW(wbuf2));
    nl();
    wbuf[0] = 0;
    RV("get-1000-w", pGetConsoleTitleW(wbuf, 2000));
    kd("len", wlen(wbuf));
    kyn("same", weq(wbuf, wbuf2));
    nl();
    wbuf[0] = 0;
    RV("get-1000-w100", pGetConsoleTitleW(wbuf, 100));
    wbuf[100] = 0;
    kd("len", wlen(wbuf));
    nl();
    abuf[0] = 0;
    RV("get-1000-a", pGetConsoleTitleA(abuf, 2000));
    abuf[2000] = 0;
    kd("len", slen_(abuf));
    nl();
}

// ------------------------------------------------------------ size

static void csbi_line(const char *key) {
    CONSOLE_SCREEN_BUFFER_INFO b;
    zero(&b, sizeof b);
    RV(key, pGetConsoleScreenBufferInfo(cout_, &b));
    kxy("size", b.dwSize.X, b.dwSize.Y);
    kx("attr", b.wAttributes);
    out(" window=");
    dec(b.srWindow.Left);
    out(",");
    dec(b.srWindow.Top);
    out(",");
    dec(b.srWindow.Right);
    out(",");
    dec(b.srWindow.Bottom);
    kxy("max", b.dwMaximumWindowSize.X, b.dwMaximumWindowSize.Y);
    nl();
    H3("screen", key, "cursor");
    out(" ");
    dec(b.dwCursorPosition.X);
    out(",");
    dec(b.dwCursorPosition.Y);
    nl();
}

static void largest(const char *key) {
    SetLastError(0);
    COORD c = pGetLargestConsoleWindowSize(cout_);
    DWORD e = GetLastError();
    H(key);
    kxy("size", c.X, c.Y);
    kd("err", e);
    nl();
}

static void put_window(const SMALL_RECT *r) {
    out(" ");
    dec(r->Left);
    out(",");
    dec(r->Top);
    out(",");
    dec(r->Right);
    out(",");
    dec(r->Bottom);
}

static void sbsize(const char *key, SHORT x, SHORT y) {
    COORD c = {x, y};
    RV2("set-buffer-size", key, pSetConsoleScreenBufferSize(cout_, c));
    kxy("to", x, y);
    CONSOLE_SCREEN_BUFFER_INFO b;
    zero(&b, sizeof b);
    pGetConsoleScreenBufferInfo(cout_, &b);
    kxy("now", b.dwSize.X, b.dwSize.Y);
    nl();
}

static void winset(const char *key, SHORT l, SHORT t, SHORT r, SHORT bt) {
    SMALL_RECT w = {l, t, r, bt};
    RV2("set-window", key, pSetConsoleWindowInfo(cout_, TRUE, &w));
    out(" to");
    put_window(&w);
    CONSOLE_SCREEN_BUFFER_INFO b;
    zero(&b, sizeof b);
    pGetConsoleScreenBufferInfo(cout_, &b);
    out(" now");
    put_window(&b.srWindow);
    nl();
}

static void fam_size(void) {
    famtid_ = GetCurrentThreadId();
    csbi_line("csbi");
    CONSOLE_SCREEN_BUFFER_INFOEX x;
    zero(&x, sizeof x);
    x.cbSize = sizeof x;
    RV("csbiex", pGetConsoleScreenBufferInfoEx(cout_, &x));
    kxy("size", x.dwSize.X, x.dwSize.Y);
    kx("attr", x.wAttributes);
    out(" window");
    put_window(&x.srWindow);
    kxy("max", x.dwMaximumWindowSize.X, x.dwMaximumWindowSize.Y);
    kx("popup", x.wPopupAttributes);
    kd("fullscreen", x.bFullscreenSupported);
    out(" colors=");
    for (int i = 0; i < 16; i++) {
        if (i)
            out(",");
        hex(x.ColorTable[i]);
    }
    nl();
    largest("largest");
    H("window");
    ks("null", pGetConsoleWindow() ? "no" : "yes");
    nl();
    CONSOLE_CURSOR_INFO ci;
    zero(&ci, sizeof ci);
    RV("cursor-info", pGetConsoleCursorInfo(cout_, &ci));
    kd("size", ci.dwSize);
    kd("visible", ci.bVisible);
    nl();
    static const SHORT pos[][2] = {{5, 5}, {79, 24}, {80, 0}, {0, 25}, {-1, 0}, {0, 1000}};
    for (unsigned i = 0; i < N_(pos); i++) {
        COORD c = {pos[i][0], pos[i][1]};
        RV2("set-cursor", num(i), pSetConsoleCursorPosition(cout_, c));
        kxy("to", c.X, c.Y);
        nl();
        screen_cursor(cj("set-cursor", num(i)));
    }

    // The parent's ResizePseudoConsole to 100x30 (script step 0).
    DWORD m0 = mval(cin_);
    RV("window-input-on", pSetConsoleMode(cin_, m0 | ENABLE_WINDOW_INPUT));
    kx("now", mval(cin_));
    nl();
    feed(0);
    Sleep(100);
    DWORD n = 0;
    RV("resize-events", pGetNumberOfConsoleInputEvents(cin_, &n));
    kd("n", n);
    nl();
    if (n) {
        DWORD got = 0;
        RV("resize-read", pReadConsoleInputW(cin_, recs_, n < 16 ? n : 16, &got));
        kd("got", got);
        nl();
        recs_lines("resize-rec", recs_, got);
    }
    csbi_line("csbi-after-resize");
    largest("largest-after");
    pSetConsoleMode(cin_, m0);

    CONSOLE_SCREEN_BUFFER_INFO b;
    zero(&b, sizeof b);
    pGetConsoleScreenBufferInfo(cout_, &b);
    sbsize("same", b.dwSize.X, b.dwSize.Y);
    sbsize("larger", (SHORT)(b.dwSize.X + 20), (SHORT)(b.dwSize.Y + 10));
    sbsize("smaller", 40, 10);
    zero(&b, sizeof b);
    pGetConsoleScreenBufferInfo(cout_, &b);
    winset("same", b.srWindow.Left, b.srWindow.Top, b.srWindow.Right, b.srWindow.Bottom);
    winset("smaller", 0, 0, 39, 9);
    winset("larger", 0, 0, (SHORT)(b.dwSize.X + 19), (SHORT)(b.dwSize.Y + 9));
}

// ------------------------------------------------------------ read

static void rd_w(const char *key, DWORD cap, CONSOLE_READCONSOLE_CONTROL *ctl) {
    for (int i = 0; i < 80; i++)
        wbuf[i] = 0;
    DWORD n = 0;
    RV(key, pReadConsoleW(cin_, wbuf, cap, &n, ctl));
    kd("n", n);
    out(" text=");
    put_name(wbuf, n < 80 ? n : 80);
    if (ctl)
        kx("ctlstate", ctl->dwControlKeyState);
    nl();
}

static void rd_bytes(const char *key, int file, DWORD cap) {
    for (int i = 0; i < 80; i++)
        abuf[i] = 0;
    DWORD n = 0;
    RV(key, file ? ReadFile(cin_, abuf, cap, &n, 0) : pReadConsoleA(cin_, abuf, cap, &n, 0));
    kd("n", n);
    out(" bytes=");
    put_esc(abuf, n < 80 ? n : 80, 0);
    nl();
}

static void fam_read(void) {
    famtid_ = GetCurrentThreadId();
    DWORD m0 = mval(cin_);
    UINT cp0 = pGetConsoleCP();
    H("mode-default");
    kx("in", m0);
    kd("cp", cp0);
    nl();

    // Line mode.
    feed(0);
    if (has_line())
        rd_w("line-64", 64, 0);
    else
        none_("line-64");
    feed(1);
    if (has_line()) {
        rd_w("short-3", 3, 0);
        rd_w("short-rest", 64, 0);
    } else
        none_("short-3");
    feed(2);
    if (has_line())
        rd_bytes("readfile", 1, 64);
    else
        none_("readfile");
    pSetConsoleCP(437);
    feed(3);
    if (has_line())
        rd_bytes("a-437", 0, 64);
    else
        none_("a-437");
    pSetConsoleCP(65001);
    feed(4);
    if (has_line())
        rd_bytes("a-65001", 0, 64);
    else
        none_("a-65001");
    pSetConsoleCP(cp0);
    feed(5);
    if (has_line())
        rd_w("backspace", 64, 0);
    else
        none_("backspace");
    feed(6);
    if (has_line())
        rd_bytes("ctrlz-readfile", 1, 64);
    else
        none_("ctrlz-readfile");
    feed(7);
    if (has_line())
        rd_w("ctrlz-readconsole", 64, 0);
    else
        none_("ctrlz-readconsole");

    // Character mode: processed input only.
    RV("char-mode", pSetConsoleMode(cin_, ENABLE_PROCESSED_INPUT));
    kx("now", mval(cin_));
    nl();
    feed(8);
    if (has_char())
        rd_w("char-q", 64, 0);
    else
        none_("char-q");
    if (has_char())
        rd_w("char-q-more", 64, 0);
    else
        none_("char-q-more");
    feed(9);
    if (has_char())
        rd_w("char-rs", 64, 0);
    else
        none_("char-rs");
    if (has_char())
        rd_w("char-rs-more", 64, 0);
    else
        none_("char-rs-more");

    // Echo on and off: the row the read echoed to.
    clear_screen();
    pSetConsoleMode(cin_, ENABLE_PROCESSED_INPUT | ENABLE_LINE_INPUT | ENABLE_ECHO_INPUT);
    at_row(20);
    feed(10);
    if (has_line())
        rd_w("echo-on", 64, 0);
    else
        none_("echo-on");
    screen_row("echo-on", 20);
    pSetConsoleMode(cin_, ENABLE_PROCESSED_INPUT | ENABLE_LINE_INPUT);
    at_row(21);
    feed(11);
    if (has_line())
        rd_w("echo-off", 64, 0);
    else
        none_("echo-off");
    screen_row("echo-off", 21);
    pSetConsoleMode(cin_, m0);

    // Typeahead: the records before the read.
    feed(12);
    Sleep(50);
    DWORD n = 0, got = 0;
    RV("typeahead-count", pGetNumberOfConsoleInputEvents(cin_, &n));
    kd("n", n);
    nl();
    RV("typeahead-peek", pPeekConsoleInputW(cin_, recs_, 8, &got));
    kd("got", got);
    nl();
    recs_lines("typeahead-rec", recs_, got);
    if (has_line())
        rd_w("typeahead-read", 64, 0);
    else
        none_("typeahead-read");

    // An arrow key through ReadConsoleInputW.
    feed(13);
    n = 0;
    RV("arrow-count", pGetNumberOfConsoleInputEvents(cin_, &n));
    kd("n", n);
    nl();
    if (n) {
        got = 0;
        RV("arrow-read", pReadConsoleInputW(cin_, recs_, n < 8 ? n : 8, &got));
        kd("got", got);
        nl();
        recs_lines("arrow-rec", recs_, got);
    }

    // A read control waking on tab.
    feed(14);
    CONSOLE_READCONSOLE_CONTROL ctl;
    zero(&ctl, sizeof ctl);
    ctl.nLength = sizeof ctl;
    ctl.dwCtrlWakeupMask = 1u << '\t';
    if (has_char())
        rd_w("wakeup-tab", 64, &ctl);
    else
        none_("wakeup-tab");
    if (has_line())
        rd_w("wakeup-rest", 64, 0);
    else
        none_("wakeup-rest");

    // A wait on the input handle before and after input, and after a flush.
    pFlushConsoleInputBuffer(cin_);
    RV("wait-before", WaitForSingleObject(cin_, 0));
    nl();
    feed_raw(15);
    RV("wait-after", WaitForSingleObject(cin_, 1000));
    nl();
    RV("flush", pFlushConsoleInputBuffer(cin_));
    nl();
    n = 0;
    RV("count-after-flush", pGetNumberOfConsoleInputEvents(cin_, &n));
    kd("n", n);
    nl();
    RV("wait-after-flush", WaitForSingleObject(cin_, 0));
    nl();

    // Records written by WriteConsoleInputW, read by ReadConsoleW.
    RV("write-input", inject("hi\r"));
    nl();
    if (has_line())
        rd_w("write-input-read", 64, 0);
    else
        none_("write-input-read");

    // VT input: an arrow key.
    RV("vt-mode", pSetConsoleMode(cin_, ENABLE_VIRTUAL_TERMINAL_INPUT | ENABLE_PROCESSED_INPUT));
    kx("now", mval(cin_));
    nl();
    feed(16);
    got = 0;
    RV("vt-peek", pPeekConsoleInputW(cin_, recs_, 16, &got));
    kd("got", got);
    nl();
    recs_lines("vt-rec", recs_, got);
    for (int i = 0; i < 4 && has_key(); i++)
        rd_w(cj("vt-read", num(i)), 64, 0);
    pSetConsoleMode(cin_, m0);
    pFlushConsoleInputBuffer(cin_);
}

// ------------------------------------------------------------ write

static void wr_(const WCHAR *s) {
    DWORD n = 0;
    pWriteConsoleW(cout_, s, wlen(s), &n, 0);
}

static void attrs(const char *key, int row) {
    WORD a[4];
    zero(a, sizeof a);
    DWORD n = 0;
    COORD c = {0, (SHORT)row};
    BOOL ok = pReadConsoleOutputAttribute(cout_, a, 3, c, &n);
    H3("screen", key, "attr");
    kd("ok", ok);
    for (DWORD i = 0; i < n && i < 3; i++) {
        out(" ");
        hex(a[i]);
    }
    nl();
}

static void fam_write(void) {
    famtid_ = GetCurrentThreadId();
    DWORD m0 = mval(cout_), n = 0;
    H("mode-default");
    kx("out", m0);
    nl();
    clear_screen();
    at_row(1);
    n = 77;
    RV("text", pWriteConsoleW(cout_, L"hello", 5, &n, 0));
    kd("n", n);
    nl();
    n = 77;
    RV("zero", pWriteConsoleW(cout_, L"", 0, &n, 0));
    kd("n", n);
    nl();
    n = 77;
    RV("input-handle", pWriteConsoleW(cin_, L"x", 1, &n, 0));
    kd("n", n);
    nl();

    // The cursor after control characters, per output mode.
    static const DWORD wm[] = {0x3, 0xb, 0x7, 0xf};
    static const struct {
        const char *k;
        const WCHAR *s;
    } seq[] = {{"lf", L"a\nb"}, {"tab", L"\t"}, {"bs", L"\b"}, {"cr", L"\r"}, {"bel", L"\a"}};
    for (unsigned i = 0; i < N_(wm); i++) {
        pSetConsoleMode(cout_, m0);
        clear_screen();
        RV2("set-mode", numx(wm[i]), pSetConsoleMode(cout_, wm[i]));
        kx("now", mval(cout_));
        nl();
        int row = 1;
        for (unsigned j = 0; j < N_(seq); j++) {
            at_row(row);
            wr_(L"12345");
            wr_(seq[j].s);
            const char *k = cj(seq[j].k, numx(wm[i]));
            screen_cursor(k);
            screen_row(k, row);
            if (j == 0)
                screen_row(cj(k, "next"), row + 1);
            row += 2;
        }
    }

    // An escape sequence with VT processing on and off.
    pSetConsoleMode(cout_, m0);
    clear_screen();
    pSetConsoleMode(cout_, 0x7);
    at_row(2);
    wr_(L"A\x1b[1mB\x1b[0mC");
    screen_cursor("vt-on");
    screen_row("vt-on", 2);
    attrs("vt-on", 2);
    pSetConsoleMode(cout_, 0x3);
    at_row(4);
    wr_(L"A\x1b[1mB\x1b[0mC");
    screen_cursor("vt-off");
    screen_row("vt-off", 4);
    attrs("vt-off", 4);

    // 85 characters on an 80-column buffer.
    static const DWORD wrm[] = {0x3, 0x1, 0x7, 0x5};
    for (int i = 0; i < 85; i++)
        wbig_[i] = 'w';
    for (unsigned i = 0; i < N_(wrm); i++) {
        pSetConsoleMode(cout_, m0);
        clear_screen();
        pSetConsoleMode(cout_, wrm[i]);
        at_row(5);
        n = 0;
        RV2("wrap-85", numx(wrm[i]), pWriteConsoleW(cout_, wbig_, 85, &n, 0));
        kd("n", n);
        nl();
        const char *k = cj("wrap", numx(wrm[i]));
        screen_cursor(k);
        screen_row(k, 5);
        screen_row(cj(k, "next"), 6);
    }

    // 64 KiB writes.
    pSetConsoleMode(cout_, m0);
    fill(big, 65536, 'x');
    n = 0;
    RV("big-a", pWriteConsoleA(cout_, big, 65536, &n, 0));
    kd("n", n);
    nl();
    for (int i = 0; i < 32768; i++)
        wbig_[i] = 'y';
    n = 0;
    RV("big-w", pWriteConsoleW(cout_, wbig_, 32768, &n, 0));
    kd("n", n);
    nl();
    n = 0;
    RV("big-file", WriteFile(cout_, big, 65536, &n, 0));
    kd("n", n);
    nl();
    clear_screen();
    RV("null-count", pWriteConsoleW(cout_, L"z", 1, 0, 0));
    nl();
    pSetConsoleMode(cout_, m0);
}

// ------------------------------------------------------------ ctrl

static volatile LONG h1_ret_, h2_ret_, ncalls_;
static struct {
    int h;
    DWORD type, tid;
} calls_[32];
static HANDLE ctrl_ev_;

static void ctrl_rec_(int h, DWORD t) {
    LONG i = InterlockedIncrement(&ncalls_) - 1;
    if (i < 32) {
        calls_[i].h = h;
        calls_[i].type = t;
        calls_[i].tid = GetCurrentThreadId();
    }
    SetEvent(ctrl_ev_);
}
static BOOL WINAPI h1_(DWORD t) {
    ctrl_rec_(1, t);
    return h1_ret_;
}
static BOOL WINAPI h2_(DWORD t) {
    ctrl_rec_(2, t);
    return h2_ret_;
}

/// Wait up to `ms` for a handler, then 250 ms for the chain; print the
/// calls and forget them.
static void calls_line(const char *key, DWORD ms) {
    if (WaitForSingleObject(ctrl_ev_, ms) == WAIT_OBJECT_0)
        Sleep(250);
    LONG n = ncalls_;
    H(key);
    kd("n", n);
    DWORD prev = 0;
    for (LONG i = 0; i < n && i < 32; i++) {
        out(" h");
        dec(calls_[i].h);
        out(":");
        dec(calls_[i].type);
        out(":");
        out(calls_[i].tid == famtid_ ? "fam" : i && calls_[i].tid == prev ? "prev" : "new");
        prev = calls_[i].tid;
    }
    nl();
    ncalls_ = 0;
    ResetEvent(ctrl_ev_);
}

static volatile LONG rdone_, unblocked_;
static DWORD WINAPI ctrl_helper_(void *p) {
    (void)p;
    Sleep(300);
    feed_raw(1);  // the parent types ^C while the read waits
    for (int i = 0; i < 20 && !rdone_; i++)
        Sleep(100);
    if (!rdone_) {
        unblocked_ = 1;
        inject("\r");
    }
    return 0;
}

static void ctrl_params(const char *key) {
    H(key);
    put_params();
    kx("in-mode", mval(cin_));
    nl();
}

static void fam_ctrl(void) {
    famtid_ = GetCurrentThreadId();
    ctrl_ev_ = CreateEventW(0, TRUE, FALSE, 0);
    ctrl_params("params-start");
    h1_ret_ = 1;
    h2_ret_ = 0;
    RV("add-h1", pSetConsoleCtrlHandler(h1_, TRUE));
    nl();
    RV("add-h2", pSetConsoleCtrlHandler(h2_, TRUE));
    nl();
    feed(0);
    calls_line("term-c", 2000);
    RV("gen-c-0", pGenerateConsoleCtrlEvent(CTRL_C_EVENT, 0));
    nl();
    calls_line("gen-c-0-calls", 2000);
    RV("gen-break-0", pGenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, 0));
    nl();
    calls_line("gen-break-0-calls", 2000);
    RV("gen-c-self", pGenerateConsoleCtrlEvent(CTRL_C_EVENT, GetCurrentProcessId()));
    nl();
    calls_line("gen-c-self-calls", 1000);
    RV("gen-break-self", pGenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, GetCurrentProcessId()));
    nl();
    calls_line("gen-break-self-calls", 1000);
    RV("gen-undefined", pGenerateConsoleCtrlEvent(7, 0));
    nl();
    calls_line("gen-undefined-calls", 700);
    h2_ret_ = 1;
    RV("chain-stop", pGenerateConsoleCtrlEvent(CTRL_C_EVENT, 0));
    nl();
    calls_line("chain-stop-calls", 2000);
    h2_ret_ = 0;

    RV("ignore-on", pSetConsoleCtrlHandler(0, TRUE));
    nl();
    ctrl_params("params-ignore");
    RV("gen-c-ignored", pGenerateConsoleCtrlEvent(CTRL_C_EVENT, 0));
    nl();
    calls_line("gen-c-ignored-calls", 700);
    RV("gen-break-ignored", pGenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, 0));
    nl();
    calls_line("gen-break-ignored-calls", 2000);
    RV("ignore-off", pSetConsoleCtrlHandler(0, FALSE));
    nl();
    ctrl_params("params-ignore-off");

    // ^C typed during a line-mode ReadConsoleW (script step 1, no flush).
    pFlushConsoleInputBuffer(cin_);
    rdone_ = 0;
    unblocked_ = 0;
    HANDLE th = CreateThread(0, 0, ctrl_helper_, 0, 0, 0);
    for (int i = 0; i < 80; i++)
        wbuf[i] = 0;
    DWORD n = 0;
    SetLastError(0);
    BOOL ok = pReadConsoleW(cin_, wbuf, 64, &n, 0);
    DWORD e = GetLastError();
    rdone_ = 1;
    if (th) {
        WaitForSingleObject(th, 5000);
        CloseHandle(th);
    }
    H("read-c");
    out(" ");
    dec(ok);
    out(" ");
    dec(e);
    kd("n", n);
    out(" text=");
    put_name(wbuf, n < 80 ? n : 80);
    kyn("unblocked", unblocked_);
    nl();
    calls_line("read-c-calls", 500);

    // ^C with processed input off: a character, no handler.
    DWORD m0 = mval(cin_);
    RV("proc-off-mode", pSetConsoleMode(cin_, 0));
    nl();
    feed(2);
    if (has_char())
        rd_w("proc-off", 64, 0);
    else
        none_("proc-off");
    calls_line("proc-off-calls", 700);
    pSetConsoleMode(cin_, m0);

    // Grandchildren: no handler, and a new process group.
    h1_ret_ = 1;
    h2_ret_ = 1;
    HANDLE gr = ev_(L"gready", 1);
    DWORD gpid = 0;
    HANDLE g = grand_start("nohandler", 0, FALSE, 0, &gpid);
    if (g) {
        H("grand-nohandler-ready");
        kd("wait", WaitForSingleObject(gr, 3000));
        nl();
        RV("grand-nohandler-gen-c", pGenerateConsoleCtrlEvent(CTRL_C_EVENT, 0));
        nl();
        calls_line("grand-nohandler-calls", 1000);
        grand_finish("nohandler", g, 4000);
    }
    g = grand_start("group", CREATE_NEW_PROCESS_GROUP, FALSE, 0, &gpid);
    if (g) {
        H("grand-group-ready");
        kd("wait", WaitForSingleObject(gr, 3000));
        nl();
        RV("grand-group-gen-c", pGenerateConsoleCtrlEvent(CTRL_C_EVENT, 0));
        nl();
        calls_line("grand-group-calls-c", 1000);
        H("grand-group-after-c");
        kd("wait", WaitForSingleObject(g, 500));
        nl();
        RV("grand-group-gen-break", pGenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, gpid));
        nl();
        calls_line("grand-group-calls-break", 700);
        grand_finish("group", g, 4000);
    }
    if (gr)
        CloseHandle(gr);
    RV("remove-h1", pSetConsoleCtrlHandler(h1_, FALSE));
    nl();
    RV("remove-h2", pSetConsoleCtrlHandler(h2_, FALSE));
    nl();
    RV("remove-again", pSetConsoleCtrlHandler(h1_, FALSE));
    nl();
    ctrl_params("params-end");
}

// ------------------------------------------------------------ conio

typedef int(__cdecl *ci_v)(void);
typedef unsigned short(__cdecl *cw_v)(void);
typedef int(__cdecl *ci_i)(int);
typedef unsigned short(__cdecl *cw_w)(unsigned short);
typedef int(__cdecl *ci_s)(const char *);
typedef int(__cdecl *ci_ws)(const WCHAR *);
typedef int(__cdecl *cgets_f)(char *, size_t, size_t *);
typedef int(__cdecl *cgetws_f)(WCHAR *, size_t, size_t *);
typedef int(__cdecl *cvf_f)(unsigned long long, const char *, void *, __builtin_va_list);

static HMODULE ucrt_;
static DWORD cmode0_;
static ci_v kbhit_, getch_, getche_;
static cw_v getwch_;
static ci_i ungetch_;
static cgets_f cgets_;
static cgetws_f cgetws_;
static cvf_f vcscanf_;

static int vcall_(cvf_f f, const char *fmt, ...) {
    __builtin_va_list ap;
    __builtin_va_start(ap, fmt);
    int r = f(0, fmt, 0, ap);
    __builtin_va_end(ap);
    return r;
}

static void cmode(void) {
    kx("mode", mval(cin_));
}

/// " left=<codes>,#": _getch until the '#' record written here (at most
/// four), then flush.
static void drain_push(void) {
    inject("#");
    out(" left=");
    for (int i = 0; i < 4; i++) {
        int c = getch_();
        if (c == '#')
            break;
        hex((unsigned)c);
        out(",");
    }
    out("#");
    pFlushConsoleInputBuffer(cin_);
}

/// What `fn` returns, then further calls up to a '#' record written here.
static void seq_hash(FARPROC fn, int wide) {
    inject("#");
    for (int i = 0; i < 4; i++) {
        unsigned v = wide ? ((cw_v)(void *)fn)() : (unsigned)((ci_v)(void *)fn)();
        out(" ");
        hex(v);
        if (v == '#')
            break;
    }
    pFlushConsoleInputBuffer(cin_);
}

/// _cgets_s(64) lines after "#\r" is written: what a short buffer left.
static void drain_lines(const char *key) {
    static char lb[72];
    pSetConsoleMode(cin_, cmode0_ | ENABLE_PROCESSED_INPUT | ENABLE_LINE_INPUT | ENABLE_ECHO_INPUT);
    inject("#\r");
    for (int i = 0; i < 3; i++) {
        zero(lb, sizeof lb);
        size_t n = 0;
        int e = cgets_(lb, 64, &n);
        H2(key, num(i));
        kd("ret", e);
        kd("n", (long long)n);
        out(" text=");
        put_esc(lb, n < 64 ? (unsigned)n : 63, 0);
        nl();
        if (lb[0] == '#')
            break;
    }
    pFlushConsoleInputBuffer(cin_);
    pSetConsoleMode(cin_, cmode0_);
}

/// A get after script step `k`: its value, the mode, what is left.
static void conio_get(unsigned k, const char *key, int need) {
    feed(k);
    H(key);
    if (!(need == 0 ? has_key() : has_char())) {
        out(" no-input");
        nl();
        return;
    }
    out(" ");
    hex((unsigned)getch_());
    cmode();
    drain_push();
    nl();
}

static const struct {
    const char *name;
    int wide;
} getters_[] = {{"_getch", 0},         {"_getche", 0},         {"_getwch", 1},        {"_getwche", 1},
                {"_getch_nolock", 0},  {"_getche_nolock", 0},  {"_getwch_nolock", 1}, {"_getwche_nolock", 1},
                {"_o__getch", 0},      {"_o__getche", 0},      {"_o__getwch", 1},     {"_o__getwche", 1}};

static const struct {
    const char *name;
    int wide;
} ungetters_[] = {{"_ungetch", 0},  {"_ungetch_nolock", 0},  {"_o__ungetch", 0},
                  {"_ungetwch", 1}, {"_ungetwch_nolock", 1}, {"_o__ungetwch", 1}};

// kind: 0 _putch-like, 1 _putwch-like, 2 _cputs-like, 3 _cputws-like,
// 4 _kbhit-like, 5 __conio_common_vcprintf-like.
static const struct {
    const char *name;
    int kind;
} putters_[] = {{"_putch", 0},
                {"_putch_nolock", 0},
                {"_o__putch", 0},
                {"_putwch", 1},
                {"_putwch_nolock", 1},
                {"_o__putwch", 1},
                {"_cputs", 2},
                {"_o__cputs", 2},
                {"_cputws", 3},
                {"_o__cputws", 3},
                {"_kbhit", 4},
                {"_o__kbhit", 4},
                {"__conio_common_vcprintf", 5},
                {"_o___conio_common_vcprintf", 5}};

static void fam_conio(void) {
    famtid_ = GetCurrentThreadId();
    ucrt_ = LoadLibraryW(L"ucrtbase.dll");
    H("ucrtbase");
    kyn("loaded", ucrt_ != 0);
    nl();
    kbhit_ = (ci_v)(void *)resolve(ucrt_, "_kbhit");
    getch_ = (ci_v)(void *)resolve(ucrt_, "_getch");
    getche_ = (ci_v)(void *)resolve(ucrt_, "_getche");
    getwch_ = (cw_v)(void *)resolve(ucrt_, "_getwch");
    ungetch_ = (ci_i)(void *)resolve(ucrt_, "_ungetch");
    cgets_ = (cgets_f)(void *)resolve(ucrt_, "_cgets_s");
    cgetws_ = (cgetws_f)(void *)resolve(ucrt_, "_cgetws_s");
    vcscanf_ = (cvf_f)(void *)resolve(ucrt_, "__conio_common_vcscanf");
    cmode0_ = mval(cin_);
    UINT cp0 = pGetConsoleCP();
    H("mode-start");
    kx("mode", cmode0_);
    kd("cp", cp0);
    nl();
    clear_screen();

    // Step 0: std input a pipe holding "p"; "c" typed at the console.
    HANDLE pr = 0, pw = 0, old = GetStdHandle(STD_INPUT_HANDLE);
    DWORD w = 0, avail = 0;
    CreatePipe(&pr, &pw, 0, 0);
    WriteFile(pw, "p", 1, &w, 0);
    SetStdHandle(STD_INPUT_HANDLE, pr);
    feed(0);
    H("pipe-stdin-getch");
    if (has_char()) {
        out(" ");
        hex((unsigned)getch_());
        cmode();
        drain_push();
    } else
        out(" no-input");
    PeekNamedPipe(pr, 0, 0, 0, &avail, 0);
    kd("pipe-left", avail);
    nl();
    SetStdHandle(STD_INPUT_HANDLE, old);
    CloseHandle(pr);
    CloseHandle(pw);

    // Step 1: _kbhit before and after "k", then _getch (no echo).
    at_row(2);
    pFlushConsoleInputBuffer(cin_);
    RV("kbhit-before", kbhit_());
    cmode();
    nl();
    feed_raw(1);
    RV("kbhit-after", kbhit_());
    cmode();
    nl();
    H("getch");
    if (has_char()) {
        out(" ");
        hex((unsigned)getch_());
        cmode();
        drain_push();
    } else
        out(" no-input");
    nl();
    screen_row("getch", 2);

    // Step 2: _getche (echo).
    at_row(4);
    feed(2);
    H("getche");
    if (has_char()) {
        out(" ");
        hex((unsigned)getche_());
        cmode();
        drain_push();
    } else
        out(" no-input");
    nl();
    screen_row("getche", 4);

    // Pushback.
    RV("ungetch-u", ungetch_('u'));
    nl();
    RV("kbhit-pushback", kbhit_());
    nl();
    H("getch-pushback");
    seq_hash((FARPROC)(void *)getch_, 0);
    nl();
    RV("ungetch-v", ungetch_('v'));
    nl();
    RV("ungetch-w", ungetch_('w'));
    nl();
    H("getch-after-two");
    seq_hash((FARPROC)(void *)getch_, 0);
    nl();

    // Step 3: _getwch of e-acute; steps 4, 5: _getch of it under 437, 65001.
    feed(3);
    H("getwch-e-acute");
    if (has_char()) {
        out(" ");
        hex(getwch_());
        cmode();
        drain_push();
    } else
        out(" no-input");
    nl();
    pSetConsoleCP(437);
    conio_get(4, "getch-e-acute-437", 1);
    pSetConsoleCP(65001);
    conio_get(5, "getch-e-acute-65001", 1);
    pSetConsoleCP(cp0);

    // Steps 6, 7: an arrow and F1 (prefix, then the code in left=).
    conio_get(6, "getch-arrow", 0);
    conio_get(7, "getch-f1", 0);

    // Output.
    at_row(6);
    for (unsigned i = 0; i < N_(putters_); i++) {
        H2("putter", putters_[i].name);
        if (!has_export(ucrt_, putters_[i].name)) {
            out(" missing");
            nl();
            continue;
        }
        FARPROC f = GetProcAddress(ucrt_, putters_[i].name);
        long long r = 0;
        switch (putters_[i].kind) {
        case 0:
            r = ((ci_i)(void *)f)('P');
            break;
        case 1:
            r = ((cw_w)(void *)f)(0xe9);
            break;
        case 2:
            r = ((ci_s)(void *)f)("cs");
            break;
        case 3:
            r = ((ci_ws)(void *)f)(L"cw");
            break;
        case 4:
            pFlushConsoleInputBuffer(cin_);
            r = ((ci_v)(void *)f)();
            break;
        default:
            r = vcall_((cvf_f)(void *)f, "%d-%s", 42, "ab");
            break;
        }
        out(" ");
        dec(r);
        cmode();
        nl();
    }
    screen_row("putters", 6);
    screen_row("putters-next", 7);

    // Steps 8, 9: _cgets_s and _cgetws_s into 4 elements.
    static char cg[8];
    static WCHAR cgw[8];
    feed(8);
    H("cgets-s");
    if (has_line()) {
        fill(cg, sizeof cg, 'Z');
        size_t n = 99;
        int e = cgets_(cg, 4, &n);
        kd("ret", e);
        kd("n", (long long)n);
        out(" buf=");
        put_esc(cg, 4, 0);
        cmode();
    } else
        out(" no-input");
    nl();
    drain_lines("cgets-s-left");
    feed(9);
    H("cgetws-s");
    if (has_line()) {
        for (int i = 0; i < 8; i++)
            cgw[i] = 'Z';
        size_t n = 99;
        int e = cgetws_(cgw, 4, &n);
        kd("ret", e);
        kd("n", (long long)n);
        out(" buf=");
        put_name(cgw, 4);
        cmode();
    } else
        out(" no-input");
    nl();
    drain_lines("cgetws-s-left");

    // Step 10: __conio_common_vcscanf (_cscanf's entry).
    feed(10);
    H("vcscanf");
    if (has_line()) {
        int a = -1, b = -1;
        int r = vcall_(vcscanf_, "%d %d", &a, &b);
        kd("ret", r);
        kd("a", a);
        kd("b", b);
        cmode();
        pFlushConsoleInputBuffer(cin_);
        drain_push();
    } else
        out(" no-input");
    nl();

    // Steps 11-22: each getter on "g".
    for (unsigned i = 0; i < N_(getters_); i++) {
        feed(11 + i);
        H2("getter", getters_[i].name);
        if (!has_export(ucrt_, getters_[i].name))
            out(" missing");
        else if (!has_char())
            out(" no-input");
        else {
            FARPROC f = GetProcAddress(ucrt_, getters_[i].name);
            unsigned v = getters_[i].wide ? ((cw_v)(void *)f)() : (unsigned)((ci_v)(void *)f)();
            out(" ");
            hex(v);
            cmode();
            drain_push();
        }
        nl();
    }

    // Ungetters: each pushes, then the matching get.
    for (unsigned i = 0; i < N_(ungetters_); i++) {
        H2("ungetter", ungetters_[i].name);
        if (!has_export(ucrt_, ungetters_[i].name)) {
            out(" missing");
            nl();
            continue;
        }
        FARPROC f = GetProcAddress(ucrt_, ungetters_[i].name);
        unsigned v = ungetters_[i].wide ? ((cw_w)(void *)f)((unsigned short)('a' + i))
                                        : (unsigned)((ci_i)(void *)f)('a' + (int)i);
        out(" ");
        hex(v);
        out(" then=");
        seq_hash(ungetters_[i].wide ? (FARPROC)(void *)getwch_ : (FARPROC)(void *)getch_, ungetters_[i].wide);
        cmode();
        nl();
    }
    pSetConsoleMode(cin_, cmode0_);
    pFlushConsoleInputBuffer(cin_);
}

// ------------------------------------------------------------ alloc

typedef BOOL(WINAPI *visible_f)(HWND);

static void open_conout(const char *key) {
    SetLastError(0);
    HANDLE h = open_con(L"CONOUT$");
    DWORD e = GetLastError();
    H(key);
    if (h == INVALID_HANDLE_VALUE) {
        out(" fail ");
        dec(e);
    } else {
        out(" ok");
        ks("kind", kind_(h));
        put_mode(h);
        CloseHandle(h);
    }
    nl();
}

static void fam_alloc(void) {
    famtid_ = GetCurrentThreadId();
    HANDLE o[3];
    for (int i = 0; i < 3; i++)
        o[i] = GetStdHandle(stdid_[i]);
    DWORD m = 0, n = 0;
    ACO_ opt;
    int res = -1;
    HRESULT hr;

    RV("alloc-attached", pAllocConsole());
    nl();
    zero(&opt, sizeof opt);
    hr = pAllocConsoleWithOptions(&opt, &res);
    H("alloc-options-attached");
    out(" ");
    hex((unsigned)hr);
    kd("result", res);
    nl();
    RV("process-list", pGetConsoleProcessList(pids_, 64));
    int self = 0;
    for (long long i = 0; i < r_ && i < 64; i++)
        self |= pids_[i] == GetCurrentProcessId();
    kyn("self", self);
    nl();

    // A grandchild that holds the pseudoconsole while this child leaves it.
    HANDLE gr = ev_(L"gready", 1), gq = ev_(L"gquit", 1);
    DWORD hpid = 0;
    HANDLE holder = grand_start("holder", 0, FALSE, 0, &hpid);
    if (holder) {
        H("holder-ready");
        kd("wait", WaitForSingleObject(gr, 3000));
        nl();
    }

    RV("free", pFreeConsole());
    nl();
    std_report("after-free-std");
    std_same("after-free-same", o);
    RV("after-free-mode-old-out", pGetConsoleMode(o[1], &m));
    nl();
    RV("after-free-write-old-out", pWriteConsoleW(o[1], L"x", 1, &n, 0));
    nl();
    CONSOLE_SCREEN_BUFFER_INFO b;
    RV("after-free-csbi-old-out", pGetConsoleScreenBufferInfo(o[1], &b));
    nl();
    RV("after-free-cp", pGetConsoleCP());
    nl();
    H("after-free-window");
    ks("null", pGetConsoleWindow() ? "no" : "yes");
    nl();
    open_conout("after-free-open-conout");
    H("after-free-params");
    put_params();
    nl();
    RV("after-free-process-list", pGetConsoleProcessList(pids_, 64));
    nl();
    RV("free-again", pFreeConsole());
    nl();

    RV("attach-parent", pAttachConsole(ATTACH_PARENT_PROCESS));
    nl();
    if (r_) {
        std_report("attach-parent-std");
        RV("attach-parent-free", pFreeConsole());
        nl();
    }
    RV("attach-bogus", pAttachConsole(0x0ffffffc));
    nl();
    if (holder) {
        RV("attach-holder", pAttachConsole(hpid));
        nl();
        if (r_) {
            std_report("attach-holder-std");
            std_same("attach-holder-same", o);
            RV("attach-holder-process-list", pGetConsoleProcessList(pids_, 64));
            nl();
            H("attach-holder-params");
            put_params();
            nl();
            RV("attach-holder-cp", pGetConsoleCP());
            nl();
            open_conout("attach-holder-open-conout");
            RV("attach-holder-free", pFreeConsole());
            nl();
        }
    }

    // A new console of its own: is there a window?
    visible_f vis = (visible_f)(void *)resolve(LoadLibraryW(L"user32.dll"), "IsWindowVisible");
    RV("alloc-after-free", pAllocConsole());
    nl();
    if (r_) {
        HWND wnd = pGetConsoleWindow();
        H("alloc-window");
        ks("null", wnd ? "no" : "yes");
        if (wnd)
            kd("visible", vis(wnd));
        nl();
        std_report("alloc-std");
        std_same("alloc-same", o);
        H("alloc-params");
        put_params();
        nl();
        RV("alloc-process-list", pGetConsoleProcessList(pids_, 64));
        nl();
        RV("alloc-free", pFreeConsole());
        nl();
    }
    zero(&opt, sizeof opt);
    opt.mode = 2;
    res = -1;
    hr = pAllocConsoleWithOptions(&opt, &res);
    H("alloc-options-nowindow");
    out(" ");
    hex((unsigned)hr);
    kd("result", res);
    nl();
    if (hr == 0) {
        HWND wnd = pGetConsoleWindow();
        H("alloc-options-window");
        ks("null", wnd ? "no" : "yes");
        if (wnd)
            kd("visible", vis(wnd));
        nl();
        std_report("alloc-options-std");
        RV("alloc-options-free", pFreeConsole());
        nl();
    }
    if (gq)
        SetEvent(gq);
    grand_finish("holder", holder, 4000);
    if (gr)
        CloseHandle(gr);
    if (gq)
        CloseHandle(gq);
}

// ------------------------------------------------------------ inherit

static void fam_inherit(void) {
    famtid_ = GetCurrentThreadId();
    DWORD m0 = mval(cin_);
    RV("set-mode-in", pSetConsoleMode(cin_, 0x81));
    kx("now", mval(cin_));
    nl();
    static const struct {
        const char *kind;
        DWORD flags;
        BOOL inherit;
    } kinds[] = {{"zero", 0, TRUE},
                 {"zero-noinherit", 0, FALSE},
                 {"newconsole", CREATE_NEW_CONSOLE, TRUE},
                 {"detached", DETACHED_PROCESS, TRUE},
                 {"nowindow", CREATE_NO_WINDOW, TRUE},
                 {"newgroup", CREATE_NEW_PROCESS_GROUP, TRUE}};
    for (unsigned i = 0; i < N_(kinds); i++) {
        HANDLE g = grand_start(kinds[i].kind, kinds[i].flags, kinds[i].inherit, 0, 0);
        grand_finish(kinds[i].kind, g, 4000);
    }

    // STARTF_USESTDHANDLES: stdin the console input, stdout a pipe, stderr
    // the console output (inheritable duplicates).
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    HANDLE pr = 0, pw = 0, din = 0, dout = 0;
    if (CreatePipe(&pr, &pw, &sa, 0)) {
        SetHandleInformation(pr, HANDLE_FLAG_INHERIT, 0);
        DuplicateHandle(GetCurrentProcess(), cin_, GetCurrentProcess(), &din, 0, TRUE, DUPLICATE_SAME_ACCESS);
        DuplicateHandle(GetCurrentProcess(), cout_, GetCurrentProcess(), &dout, 0, TRUE, DUPLICATE_SAME_ACCESS);
        STARTUPINFOW si;
        zero(&si, sizeof si);
        si.cb = sizeof si;
        si.dwFlags = STARTF_USESTDHANDLES;
        si.hStdInput = din;
        si.hStdOutput = pw;
        si.hStdError = dout;
        HANDLE g = grand_start("stdhandles", 0, TRUE, &si, 0);
        CloseHandle(pw);
        grand_finish("stdhandles", g, 4000);
        static char pb[64];
        DWORD got = 0;
        RV("grand-stdhandles-pipe", ReadFile(pr, pb, sizeof pb, &got, 0));
        kd("n", got);
        out(" bytes=");
        put_esc(pb, got, 0);
        nl();
        CloseHandle(pr);
        if (din)
            CloseHandle(din);
        if (dout)
            CloseHandle(dout);
    }
    pSetConsoleMode(cin_, m0);
}

// ------------------------------------------------------------ r2: dosnames

static const char *const dosbase_[] = {"NUL", "AUX", "PRN", "COM1", "COM9", "LPT1", "LPT9", "COM0"};

static void dos_one(const WCHAR *name) {
    open_one("open", name, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, OPEN_EXISTING);
    rtl_one(name);
}

static void fam_dosnames(void) {
    famtid_ = GetCurrentThreadId();
    GetCurrentDirectoryW(MAX_PATH, cwd_);
    static WCHAR nm[64];
    static WCHAR full[MAX_PATH + 48];
    // Bare, in C:\Windows\, with .txt, with ':', with a trailing space.
    for (unsigned i = 0; i < N_(dosbase_); i++)
        for (int f = 0; f < 5; f++) {
            WCHAR *p = nm;
            if (f == 1)
                p = wput(p, L"C:\\Windows\\");
            p = wascii(p, dosbase_[i]);
            if (f == 2)
                wput(p, L".txt");
            else if (f == 3)
                wput(p, L":");
            else if (f == 4)
                wput(p, L" ");
            dos_one(nm);
        }
    dos_one(L"NUL.a.b");
    // A disk file an open made: <name>, <name>.txt (working directory) and
    // C:\Windows\<name>, looked up and deleted through \\?\.
    for (unsigned i = 0; i < N_(dosbase_); i++)
        for (int f = 0; f < 3; f++) {
            WCHAR *p = nm, *q = wput(full, L"\\\\?\\");
            if (f == 2) {
                p = wput(p, L"C:\\Windows\\");
                q = wput(q, L"C:\\Windows\\");
            } else {
                q = wput(q, cwd_);
                q = wput(q, L"\\");
            }
            p = wascii(p, dosbase_[i]);
            q = wascii(q, dosbase_[i]);
            if (f == 1) {
                wput(p, L".txt");
                wput(q, L".txt");
            }
            leftover_(nm, full);
        }
    WCHAR *q = wput(full, L"\\\\?\\");
    q = wput(q, cwd_);
    wput(q, L"\\NUL.a.b");
    leftover_(L"NUL.a.b", full);
}

// ------------------------------------------------------------ r2: screen helpers

/// "<F>-screen-<key> <the characters of `n` cells from x,y of `h`>", spaces
/// kept.
static void screen_at(const char *key, HANDLE h, int x, int y, DWORD n) {
    static WCHAR t[64];
    DWORD got = 0;
    COORD c = {(SHORT)x, (SHORT)y};
    SetLastError(0);
    BOOL ok = pReadConsoleOutputCharacterW(h, t, n < 64 ? n : 64, c, &got);
    DWORD e = GetLastError();
    H2("screen", key);
    if (!ok) {
        out(" fail ");
        dec(e);
        nl();
        return;
    }
    out(" ");
    put_name(t, got < 64 ? got : 64);
    nl();
}

/// "<F>-screen-<key>-attr ok=<ok> <attributes of `n` cells from x,y>".
static void attrs_at(const char *key, int x, int y, DWORD n) {
    WORD a[8];
    zero(a, sizeof a);
    DWORD got = 0;
    COORD c = {(SHORT)x, (SHORT)y};
    BOOL ok = pReadConsoleOutputAttribute(cout_, a, n < 8 ? n : 8, c, &got);
    H3("screen", key, "attr");
    kd("ok", ok);
    for (DWORD i = 0; i < got && i < 8; i++) {
        out(" ");
        hex(a[i]);
    }
    nl();
}

// ------------------------------------------------------------ r2: write-unprocessed

static void fam_write_unprocessed(void) {
    famtid_ = GetCurrentThreadId();
    DWORD m0 = mval(cout_);
    H("mode-default");
    kx("out", m0);
    nl();
    clear_screen();
    static const DWORD um[] = {0x0, 0x2};
    WCHAR s[4];
    for (unsigned i = 0; i < N_(um); i++) {
        RV2("set-mode", numx(um[i]), pSetConsoleMode(cout_, um[i]));
        kx("now", mval(cout_));
        nl();
        // 0x00..0x1f, then 0x7f, between 'a' and 'b'.
        for (unsigned c = 0; c <= 0x20; c++) {
            WCHAR ch = (WCHAR)(c == 0x20 ? 0x7f : c);
            s[0] = 'a';
            s[1] = ch;
            s[2] = 'b';
            s[3] = 0;
            at_row(2);
            DWORD n = 0;
            const char *k = cj(numx(ch), numx(um[i]));
            RV2("write", k, pWriteConsoleW(cout_, s, 3, &n, 0));
            kd("n", n);
            nl();
            screen_at(k, cout_, 0, 2, 4);
            screen_cursor(k);
        }
    }
    pSetConsoleMode(cout_, m0);
    clear_screen();
}

// ------------------------------------------------------------ r2: screen

static CHAR_INFO ci_[16];

static void put_rect(const char *k, const SMALL_RECT *r) {
    out(" ");
    out(k);
    out("=");
    dec(r->Left);
    out(",");
    dec(r->Top);
    out(",");
    dec(r->Right);
    out(",");
    dec(r->Bottom);
}

/// ci_ as " cells=<row 0>/<row 1>/<row 2>/<row 3>" (4 by 4).
static void put_cells(void) {
    out(" cells=");
    for (int r = 0; r < 4; r++) {
        if (r)
            out("/");
        for (int c = 0; c < 4; c++) {
            WCHAR ch = ci_[r * 4 + c].Char.UnicodeChar;
            put_name(&ch, 1);
        }
    }
}

static void woc(const char *key, const WCHAR *s, int x, int y) {
    COORD c = {(SHORT)x, (SHORT)y};
    DWORD n = 77;
    RV(key, pWriteConsoleOutputCharacterW(cout_, s, wlen(s), c, &n));
    kd("n", n);
    nl();
}

static void put_at(const WCHAR *s, int x, int y) {
    COORD c = {(SHORT)x, (SHORT)y};
    DWORD n = 0;
    pWriteConsoleOutputCharacterW(cout_, s, wlen(s), c, &n);
}

static void fill_c(const char *key, WCHAR ch, DWORD count, int x, int y) {
    COORD c = {(SHORT)x, (SHORT)y};
    DWORD n = 77;
    RV(key, pFillConsoleOutputCharacterW(cout_, ch, count, c, &n));
    kd("count", count);
    kd("n", n);
    nl();
}

static void fill_a(const char *key, WORD a, DWORD count, int x, int y) {
    COORD c = {(SHORT)x, (SHORT)y};
    DWORD n = 77;
    RV(key, pFillConsoleOutputAttribute(cout_, a, count, c, &n));
    kd("count", count);
    kd("n", n);
    nl();
}

static void roc(const char *key, int x, int y, DWORD cnt) {
    static WCHAR t[32];
    for (int i = 0; i < 32; i++)
        t[i] = '.';
    COORD c = {(SHORT)x, (SHORT)y};
    DWORD n = 77;
    RV(key, pReadConsoleOutputCharacterW(cout_, t, cnt, c, &n));
    kd("n", n);
    out(" text=");
    put_name(t, n < 32 ? n : 32);
    nl();
}

/// ReadConsoleOutputW of the region into a 4x4 buffer prefilled with '.'.
static void rco(const char *key, SHORT l, SHORT t, SHORT r, SHORT b) {
    for (int i = 0; i < 16; i++) {
        ci_[i].Char.UnicodeChar = '.';
        ci_[i].Attributes = 0;
    }
    COORD sz = {4, 4}, at = {0, 0};
    SMALL_RECT rg = {l, t, r, b};
    RV(key, pReadConsoleOutputW(cout_, ci_, sz, at, &rg));
    put_rect("region", &rg);
    put_cells();
    nl();
}

/// WriteConsoleOutputW of a 4x4 buffer 'a'..'p' (row by row) to the region.
static void wco(const char *key, SHORT l, SHORT t, SHORT r, SHORT b) {
    for (int i = 0; i < 16; i++) {
        ci_[i].Char.UnicodeChar = (WCHAR)('a' + i);
        ci_[i].Attributes = 0x7;
    }
    COORD sz = {4, 4}, at = {0, 0};
    SMALL_RECT rg = {l, t, r, b};
    RV(key, pWriteConsoleOutputW(cout_, ci_, sz, at, &rg));
    put_rect("region", &rg);
    nl();
}

/// Rows 0..5 as 8 cells of 'A'..'F'.
static void scroll_setup(void) {
    clear_screen();
    WCHAR s[9];
    for (int r = 0; r < 6; r++) {
        for (int i = 0; i < 8; i++)
            s[i] = (WCHAR)('A' + r);
        s[8] = 0;
        put_at(s, 0, r);
    }
}

static void scroll_rows(const char *key) {
    for (int r = 0; r < 7; r++)
        screen_at(cj(key, num(r)), cout_, 0, r, 10);
}

static void csbi_of(const char *key, HANDLE h) {
    CONSOLE_SCREEN_BUFFER_INFO b;
    zero(&b, sizeof b);
    RV(key, pGetConsoleScreenBufferInfo(h, &b));
    kxy("size", b.dwSize.X, b.dwSize.Y);
    kx("attr", b.wAttributes);
    out(" window=");
    dec(b.srWindow.Left);
    out(",");
    dec(b.srWindow.Top);
    out(",");
    dec(b.srWindow.Right);
    out(",");
    dec(b.srWindow.Bottom);
    kxy("max", b.dwMaximumWindowSize.X, b.dwMaximumWindowSize.Y);
    nl();
    H3("screen", key, "cursor");
    out(" ");
    dec(b.dwCursorPosition.X);
    out(",");
    dec(b.dwCursorPosition.Y);
    nl();
}

/// What CONOUT$ opens: its kind and mode, and the 3 cells at 0,0 read
/// through it.
static void conout_which(const char *key) {
    SetLastError(0);
    HANDLE h = open_con(L"CONOUT$");
    DWORD e = GetLastError();
    H(key);
    if (h == INVALID_HANDLE_VALUE) {
        out(" fail ");
        dec(e);
        nl();
        return;
    }
    out(" ok");
    ks("kind", kind_(h));
    put_mode(h);
    nl();
    screen_at(key, h, 0, 0, 3);
    CloseHandle(h);
}

static void fam_screen(void) {
    famtid_ = GetCurrentThreadId();
    CONSOLE_SCREEN_BUFFER_INFO b;
    zero(&b, sizeof b);
    pGetConsoleScreenBufferInfo(cout_, &b);
    int W = b.dwSize.X > 0 ? b.dwSize.X : 80, Ht = b.dwSize.Y > 0 ? b.dwSize.Y : 25;
    WORD attr0 = b.wAttributes;
    csbi_of("csbi", cout_);

    // WriteConsoleOutputCharacterW across the buffer's end, a row's end,
    // and at positions outside.
    clear_screen();
    woc("woc-across", L"0123456789", W - 5, Ht - 1);
    screen_at("woc-across", cout_, W - 5, Ht - 1, 5);
    screen_at("woc-across-top", cout_, 0, 0, 5);
    screen_cursor("woc-across");
    woc("woc-row-end", L"abcdef", W - 3, 1);
    screen_at("woc-row-end", cout_, W - 3, 1, 3);
    screen_at("woc-row-end-next", cout_, 0, 2, 3);
    woc("woc-outside-x", L"zz", W, 0);
    woc("woc-outside-y", L"zz", 0, Ht);
    woc("woc-outside-neg", L"zz", -1, 0);

    // FillConsoleOutputCharacterW and FillConsoleOutputAttribute past the
    // end, over the whole buffer and more, and outside.
    clear_screen();
    fill_c("fill-char-past", 'F', 20, W - 5, Ht - 1);
    screen_at("fill-char-past", cout_, W - 5, Ht - 1, 5);
    screen_at("fill-char-past-top", cout_, 0, 0, 5);
    fill_c("fill-char-all", 'G', (DWORD)(W * Ht + 100), 0, 0);
    screen_at("fill-char-all-last", cout_, W - 5, Ht - 1, 5);
    clear_screen();
    fill_c("fill-char-outside", 'H', 5, 0, Ht);
    fill_a("fill-attr-past", 0x1e, 20, W - 5, Ht - 1);
    attrs_at("fill-attr-past", W - 5, Ht - 1, 5);
    attrs_at("fill-attr-past-top", 0, 0, 5);
    fill_a("fill-attr-all", 0x1e, (DWORD)(W * Ht + 100), 0, 0);
    attrs_at("fill-attr-all-last", W - 5, Ht - 1, 5);
    fill_a("fill-attr-outside", 0x1e, 5, 0, Ht);
    {
        COORD z = {0, 0};
        DWORD n = 0;
        pFillConsoleOutputAttribute(cout_, attr0, (DWORD)(W * Ht), z, &n);
    }

    // ReadConsoleOutputCharacterW past the end and outside.
    clear_screen();
    put_at(L"xyz", W - 3, Ht - 1);
    roc("roc-past", W - 3, Ht - 1, 10);
    roc("roc-outside", 0, Ht, 5);

    // ReadConsoleOutputW and WriteConsoleOutputW, a region partly outside
    // past the end (far) and before the start (near).
    clear_screen();
    put_at(L"AB", W - 2, Ht - 2);
    put_at(L"CD", W - 2, Ht - 1);
    put_at(L"ab", 0, 0);
    put_at(L"cd", 0, 1);
    rco("rco-far", (SHORT)(W - 2), (SHORT)(Ht - 2), (SHORT)(W + 1), (SHORT)(Ht + 1));
    rco("rco-near", -2, -2, 1, 1);
    clear_screen();
    wco("wco-far", (SHORT)(W - 2), (SHORT)(Ht - 2), (SHORT)(W + 1), (SHORT)(Ht + 1));
    screen_at("wco-far-0", cout_, W - 2, Ht - 2, 2);
    screen_at("wco-far-1", cout_, W - 2, Ht - 1, 2);
    wco("wco-near", -2, -2, 1, 1);
    screen_at("wco-near-0", cout_, 0, 0, 2);
    screen_at("wco-near-1", cout_, 0, 1, 2);

    // ScrollConsoleScreenBufferW of rows 1..3, columns 0..7 to 2,3, fill
    // '*' with attributes 0x1e: without a clip, then clipped to rows 0..3.
    CHAR_INFO fl;
    fl.Char.UnicodeChar = '*';
    fl.Attributes = 0x1e;
    SMALL_RECT src = {0, 1, 7, 3};
    SMALL_RECT clip = {0, 0, (SHORT)(W - 1), 3};
    COORD dst = {2, 3};
    scroll_setup();
    RV("scroll", pScrollConsoleScreenBufferW(cout_, &src, 0, dst, &fl));
    nl();
    scroll_rows("scroll");
    attrs_at("scroll-fill", 0, 1, 4);
    scroll_setup();
    RV("scroll-clip", pScrollConsoleScreenBufferW(cout_, &src, &clip, dst, &fl));
    nl();
    scroll_rows("scroll-clip");
    attrs_at("scroll-clip-fill", 0, 1, 4);
    {
        COORD z = {0, 0};
        DWORD n = 0;
        pFillConsoleOutputAttribute(cout_, attr0, (DWORD)(W * Ht), z, &n);
    }

    // SetConsoleTextAttribute, then a write.
    clear_screen();
    RV("text-attr", pSetConsoleTextAttribute(cout_, 0x1e));
    zero(&b, sizeof b);
    pGetConsoleScreenBufferInfo(cout_, &b);
    kx("now", b.wAttributes);
    nl();
    at_row(10);
    wr_(L"xyz");
    attrs_at("text-attr", 0, 10, 4);
    pSetConsoleTextAttribute(cout_, attr0);

    // A second screen buffer, made active and back.
    clear_screen();
    SetLastError(0);
    HANDLE sb = pCreateConsoleScreenBuffer(GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, 0,
                                           CONSOLE_TEXTMODE_BUFFER, 0);
    DWORD e = GetLastError();
    H("new-buffer");
    ks("handle", hval_(sb));
    kd("err", e);
    nl();
    if (!sb || sb == INVALID_HANDLE_VALUE)
        return;
    put_at(L"OLD", 0, 0);
    {
        COORD z = {0, 0};
        DWORD n = 0;
        pWriteConsoleOutputCharacterW(sb, L"NEW", 3, z, &n);
    }
    csbi_of("csbi-old", cout_);
    csbi_of("csbi-new", sb);
    conout_which("conout-before");
    RV("set-active", pSetConsoleActiveScreenBuffer(sb));
    nl();
    csbi_of("csbi-old-inactive", cout_);
    csbi_of("csbi-new-active", sb);
    conout_which("conout-new-active");
    RV("set-active-back", pSetConsoleActiveScreenBuffer(cout_));
    nl();
    conout_which("conout-back");
    CloseHandle(sb);
    clear_screen();
}

// ------------------------------------------------------------ r2: alloc-null-std

/// " in=<v> out=<v> err=<v> out-err=same|other": v is null, or same|other
/// (against `o`, the handles before) and the kind.
static void std_ns(const HANDLE *o) {
    HANDLE h[3];
    for (int i = 0; i < 3; i++) {
        h[i] = GetStdHandle(stdid_[i]);
        out(" ");
        out(stdn_[i]);
        out("=");
        if (!h[i])
            out("null");
        else {
            out(h[i] == o[i] ? "same:" : "other:");
            out(kind_(h[i]));
        }
    }
    ks("out-err", h[1] == h[2] ? "same" : "other");
}

static BOOL null_std(void) {
    BOOL ok = TRUE;
    for (int i = 0; i < 3; i++)
        ok &= SetStdHandle(stdid_[i], 0) != 0;
    return ok;
}

static void fam_alloc_null_std(void) {
    famtid_ = GetCurrentThreadId();
    HANDLE o[3];
    for (int i = 0; i < 3; i++)
        o[i] = GetStdHandle(stdid_[i]);
    HANDLE gr = ev_(L"gready", 1), gq = ev_(L"gquit", 1);
    DWORD hpid = 0;
    HANDLE holder = grand_start("nsholder", 0, FALSE, 0, &hpid);
    if (holder) {
        H("holder-ready");
        kd("wait", WaitForSingleObject(gr, 3000));
        nl();
    }
    H("start");
    std_ns(o);
    nl();
    RV("set-null", null_std());
    std_ns(o);
    nl();
    RV("free", pFreeConsole());
    std_ns(o);
    nl();
    RV("alloc", pAllocConsole());
    std_ns(o);
    nl();
    RV("alloc-free", pFreeConsole());
    std_ns(o);
    nl();
    RV("set-null-again", null_std());
    std_ns(o);
    nl();
    if (holder) {
        RV("attach-holder", pAttachConsole(hpid));
        std_ns(o);
        nl();
        if (r_) {
            RV("attach-free", pFreeConsole());
            std_ns(o);
            nl();
        }
    }
    if (gq)
        SetEvent(gq);
    grand_finish("nsholder", holder, 4000);
    if (gr)
        CloseHandle(gr);
    if (gq)
        CloseHandle(gq);
}

// ------------------------------------------------------------ r2: ungetch-depth

static cw_w ungetwch_;

/// " <codes>": `fn` until the '#' record written here (at most `max`).
static void seq_hash_n(FARPROC fn, int wide, int max) {
    inject("#");
    for (int i = 0; i < max; i++) {
        unsigned v = wide ? ((cw_v)(void *)fn)() : (unsigned)((ci_v)(void *)fn)();
        out(" ");
        hex(v);
        if (v == '#')
            break;
    }
    pFlushConsoleInputBuffer(cin_);
}

/// 'A'..'T' pushed back: "first-eof=<1-based push, 0 none> rets=<returns>".
static void push20(const char *key, int wide) {
    unsigned rets[20];
    int first = 0;
    for (int i = 0; i < 20; i++) {
        unsigned v = wide ? ungetwch_((unsigned short)('A' + i)) : (unsigned)ungetch_('A' + i);
        rets[i] = v;
        if (!first && v == (wide ? 0xffffu : 0xffffffffu))
            first = i + 1;
    }
    H(key);
    kd("first-eof", first);
    out(" rets=");
    for (int i = 0; i < 20; i++) {
        if (i)
            out(",");
        hex(rets[i]);
    }
    nl();
}

static void fam_ungetch_depth(void) {
    famtid_ = GetCurrentThreadId();
    ucrt_ = LoadLibraryW(L"ucrtbase.dll");
    H("ucrtbase");
    kyn("loaded", ucrt_ != 0);
    nl();
    kbhit_ = (ci_v)(void *)resolve(ucrt_, "_kbhit");
    getch_ = (ci_v)(void *)resolve(ucrt_, "_getch");
    getwch_ = (cw_v)(void *)resolve(ucrt_, "_getwch");
    ungetch_ = (ci_i)(void *)resolve(ucrt_, "_ungetch");
    ungetwch_ = (cw_w)(void *)resolve(ucrt_, "_ungetwch");
    H("mode-start");
    kx("mode", mval(cin_));
    nl();
    pFlushConsoleInputBuffer(cin_);
    push20("ungetch-push", 0);
    H("ungetch-order");
    seq_hash_n((FARPROC)(void *)getch_, 0, 24);
    nl();
    push20("ungetwch-push", 1);
    H("ungetwch-order");
    seq_hash_n((FARPROC)(void *)getwch_, 1, 24);
    nl();

    // A pushback pending here; a grandchild (flags 0) on the same console.
    pFlushConsoleInputBuffer(cin_);
    RV("pending", ungetch_('Z'));
    nl();
    HANDLE g = grand_start("pushback", 0, FALSE, 0, 0);
    grand_finish("pushback", g, 6000);
    H("after-grand");
    seq_hash_n((FARPROC)(void *)getch_, 0, 4);
    nl();
    pFlushConsoleInputBuffer(cin_);
}

// ------------------------------------------------------------ r2: cgetws-sizes

typedef void(__cdecl *iph_t)(const WCHAR *, const WCHAR *, const WCHAR *, unsigned, UINT_PTR);
typedef iph_t(__cdecl *set_iph_f)(iph_t);
static volatile LONG iph_n_;
static void __cdecl iph_(const WCHAR *a, const WCHAR *b, const WCHAR *c, unsigned d, UINT_PTR e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
    InterlockedIncrement(&iph_n_);
}

static HANDLE wd_ev_;
static volatile LONG wd_fired_;
static DWORD wd_ms_;
/// A read that has not returned in wd_ms_ gets "#\r" written.
static DWORD WINAPI wd_fn_(void *p) {
    (void)p;
    if (WaitForSingleObject(wd_ev_, wd_ms_) != WAIT_OBJECT_0) {
        wd_fired_ = 1;
        inject("#\r");
    }
    return 0;
}

/// _cgets_s or _cgetws_s (`w`) of `size` under the watchdog (`ms`).
static int cg_guarded(int w, void *buf, size_t size, size_t *n, DWORD ms) {
    iph_n_ = 0;
    wd_fired_ = 0;
    wd_ms_ = ms;
    ResetEvent(wd_ev_);
    HANDLE t = CreateThread(0, 0, wd_fn_, 0, 0, 0);
    int e = w ? cgetws_((WCHAR *)buf, size, n) : cgets_((char *)buf, size, n);
    SetEvent(wd_ev_);
    if (t) {
        WaitForSingleObject(t, ms + 1000);
        CloseHandle(t);
    }
    return e;
}

static void cg_line(const char *key, int e, size_t n, const char *lb) {
    H(key);
    kd("ret", e);
    kd("n", (long long)n);
    out(" text=");
    put_esc(lb, n < 64 ? (unsigned)n : 63, 0);
}

/// _cgets_s(64) reads after "#\r" is written, up to the '#' line (at most
/// 5); then one more read, "-settle", that ends at once on what a line
/// read left (r1's cgets-s-left-1 suggests a lone LF after each line) and
/// otherwise is unblocked after 500 ms: so the next size starts with
/// nothing pending on ucrtbase's console input handle.
static void drain_cooked(const char *key0) {
    static char lb[72], key[96];
    unsigned kl = 0;
    while (key0[kl] && kl < sizeof key - 1) {
        key[kl] = key0[kl];
        kl++;
    }
    key[kl] = 0;
    inject("#\r");
    for (int i = 0; i < 5; i++) {
        zero(lb, sizeof lb);
        size_t n = 0;
        int e = cgets_(lb, 64, &n);
        cg_line(cj(key, num(i)), e, n, lb);
        nl();
        if (lb[0] == '#')
            break;
    }
    pFlushConsoleInputBuffer(cin_);
    zero(lb, sizeof lb);
    size_t n = 0;
    int e = cg_guarded(0, lb, 64, &n, 500);
    cg_line(cj(key, "settle"), e, n, lb);
    kyn("unblocked", wd_fired_);
    nl();
    pFlushConsoleInputBuffer(cin_);
}

static void fam_cgetws_sizes(void) {
    famtid_ = GetCurrentThreadId();
    ucrt_ = LoadLibraryW(L"ucrtbase.dll");
    H("ucrtbase");
    kyn("loaded", ucrt_ != 0);
    nl();
    cgets_ = (cgets_f)(void *)resolve(ucrt_, "_cgets_s");
    cgetws_ = (cgetws_f)(void *)resolve(ucrt_, "_cgetws_s");
    set_iph_f setiph = (set_iph_f)(void *)resolve(ucrt_, "_set_invalid_parameter_handler");
    setiph(iph_);
    H("mode-start");
    kx("mode", mval(cin_));
    kd("cp", pGetConsoleCP());
    nl();
    wd_ev_ = CreateEventW(0, TRUE, FALSE, 0);
    static char cg[16];
    static WCHAR cgw[16];
    unsigned k = 0;
    for (int w = 0; w < 2; w++)
        for (int size = 1; size <= 8; size++, k++) {
            const char *key = cj(w ? "cgetws-s" : "cgets-s", num(size));
            feed(k);
            H(key);
            if (!has_line()) {
                out(" no-input");
                nl();
                continue;
            }
            fill(cg, sizeof cg, 'Z');
            for (int i = 0; i < 16; i++)
                cgw[i] = 'Z';
            size_t n = 99;
            int e = cg_guarded(w, w ? (void *)cgw : (void *)cg, (size_t)size, &n, 2000);
            kd("ret", e);
            kd("n", (long long)n);
            out(" buf=");
            if (w)
                put_name(cgw, (unsigned)size);
            else
                put_esc(cg, (unsigned)size, 0);
            cmode();
            kd("iph", iph_n_);
            kyn("unblocked", wd_fired_);
            nl();
            drain_cooked(cj(key, "left"));
        }
}

// ------------------------------------------------------------ grandchild bodies

static const char *gkind_;

static void grand_report(void) {
    std_report("std");
    H("params");
    put_params();
    nl();
    RV("process-list", pGetConsoleProcessList(pids_, 64));
    nl();
    RV("cp", pGetConsoleCP());
    nl();
    H("window");
    ks("null", pGetConsoleWindow() ? "no" : "yes");
    nl();
    if (streq(gkind_, "stdhandles")) {
        DWORD w = 0;
        RV("stdout-write", WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), "hi", 2, &w, 0));
        kd("n", w);
        nl();
    }
}

/// ctrl's grandchildren: report, signal gready, sleep 3 s (a control event
/// may end the process first).
static void grand_ctrl(void) {
    H("params");
    put_params();
    nl();
    H("stdin");
    put_handle(GetStdHandle(STD_INPUT_HANDLE));
    nl();
    HANDLE r = ev_(L"gready", 0);
    if (r)
        SetEvent(r);
    Sleep(3000);
    H("slept");
    nl();
}

/// alloc's holder: signal gready, then wait for gquit (at most 10 s).
static void grand_holder(void) {
    HANDLE r = ev_(L"gready", 0), q = ev_(L"gquit", 0);
    if (r)
        SetEvent(r);
    H("quit");
    kd("wait", q ? WaitForSingleObject(q, 10000) : 0xffffffff);
    nl();
}

/// ungetch-depth's grandchild: _kbhit, then _getch on a thread for 1.5 s;
/// if it has not returned, a '#' record is written and it gets 1.5 s more.
static volatile LONG gch_done_;
static volatile int gch_val_;
static DWORD WINAPI gch_fn_(void *p) {
    (void)p;
    gch_val_ = getch_();
    gch_done_ = 1;
    return 0;
}

static void grand_pushback(void) {
    ucrt_ = LoadLibraryW(L"ucrtbase.dll");
    H("ucrtbase");
    kyn("loaded", ucrt_ != 0);
    nl();
    kbhit_ = (ci_v)(void *)resolve(ucrt_, "_kbhit");
    getch_ = (ci_v)(void *)resolve(ucrt_, "_getch");
    cin_ = open_con(L"CONIN$");
    RV("kbhit", kbhit_());
    nl();
    HANDLE t = CreateThread(0, 0, gch_fn_, 0, 0, 0);
    int injected = 0;
    if (t && WaitForSingleObject(t, 1500) != WAIT_OBJECT_0) {
        injected = 1;
        inject("#");
        WaitForSingleObject(t, 1500);
    }
    H("getch");
    if (gch_done_) {
        out(" ");
        hex((unsigned)gch_val_);
    } else
        out(" none");
    kyn("injected", injected);
    nl();
    if (t)
        CloseHandle(t);
}

// ------------------------------------------------------------ r3: pending

/// ReadConsoleW of `cap` characters through `h` under the 2 s watchdog:
/// "<result> <error> n= text= unblocked=". 1 if the read failed or was
/// unblocked.
static int pd_read(const char *key, HANDLE h, DWORD cap) {
    for (int i = 0; i < 80; i++)
        wbuf[i] = 0;
    DWORD n = 0;
    wd_fired_ = 0;
    wd_ms_ = 2000;
    ResetEvent(wd_ev_);
    HANDLE t = CreateThread(0, 0, wd_fn_, 0, 0, 0);
    SetLastError(0);
    BOOL ok = pReadConsoleW(h, wbuf, cap, &n, 0);
    DWORD e = GetLastError();
    SetEvent(wd_ev_);
    if (t) {
        WaitForSingleObject(t, 3000);
        CloseHandle(t);
    }
    H(key);
    out(" ");
    dec(ok);
    out(" ");
    dec(e);
    kd("n", n);
    out(" text=");
    put_name(wbuf, n < 80 ? n : 80);
    kyn("unblocked", wd_fired_);
    nl();
    return !ok || wd_fired_;
}

static HANDLE pd_dup(HANDLE h) {
    HANDLE d = 0;
    if (!DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &d, 0, FALSE, DUPLICATE_SAME_ACCESS))
        d = 0;
    return d;
}

static void pd_skipped(const char *key) {
    H(key);
    out(" skipped");
    nl();
}

/// Step `k`: a short read through `h`, then a fresh CONIN$ reads, then `h`,
/// then a duplicate of `h`.
static void pd_round(unsigned k, const char *via, HANDLE h) {
    feed(k);
    if (!has_line()) {
        none_(cj(via, "short"));
        return;
    }
    pd_read(cj(via, "short"), h, 3);
    HANDLE b = open_con(L"CONIN$");
    pd_read(cj(via, "b"), b, 64);
    if (b != INVALID_HANDLE_VALUE)
        CloseHandle(b);
    pd_read(cj(via, "rest"), h, 64);
    HANDLE d = pd_dup(h);
    pd_read(cj(via, "dup"), d, 64);
    if (d)
        CloseHandle(d);
}

/// Step `k`: a short read through `h`, then a duplicate of `h` reads; `h`
/// reads only if the duplicate did not get the rest.
static void pd_share(unsigned k, const char *via, HANDLE h) {
    feed(k);
    if (!has_line()) {
        none_(cj(via, "share-short"));
        return;
    }
    pd_read(cj(via, "share-short"), h, 3);
    HANDLE d = pd_dup(h);
    int again = pd_read(cj(via, "share-dup"), d, 64);
    if (again)
        pd_read(cj(via, "share-rest"), h, 64);
    else
        pd_skipped(cj(via, "share-rest"));
    if (d)
        CloseHandle(d);
}

/// Step `k`: a short read through the std input, then a grandchild (flags
/// 0) reads with its inherited std input.
static void pd_grand(unsigned k) {
    feed(k);
    if (!has_line()) {
        none_("std-grand-short");
        return;
    }
    pd_read("std-grand-short", cin_, 3);
    HANDLE g = grand_start("reader", 0, TRUE, 0, 0), g2 = 0;
    if (g && !DuplicateHandle(GetCurrentProcess(), g, GetCurrentProcess(), &g2, 0, FALSE, DUPLICATE_SAME_ACCESS))
        g2 = 0;
    grand_finish("reader", g, 4000);
    DWORD code = 1;
    if (g2) {
        GetExitCodeProcess(g2, &code);
        CloseHandle(g2);
    }
    if (code != 0)
        pd_read("std-grand-rest", cin_, 64);
    else
        pd_skipped("std-grand-rest");
}

static void fam_pending(void) {
    famtid_ = GetCurrentThreadId();
    wd_ev_ = CreateEventW(0, TRUE, FALSE, 0);
    H("mode-start");
    kx("mode", mval(cin_));
    nl();
    HANDLE a = open_con(L"CONIN$");
    H("conin-open");
    put_handle(a);
    nl();
    DWORD t0 = GetTickCount();
    for (unsigned k = 0; k < 5; k++) {
        if (GetTickCount() - t0 > 11000) {
            H("skipped");
            out(" budget");
            kd("step", k);
            nl();
            break;
        }
        if (k == 0)
            pd_round(0, "conin", a);
        else if (k == 1)
            pd_share(1, "conin", a);
        else if (k == 2)
            pd_round(2, "std", cin_);
        else if (k == 3)
            pd_share(3, "std", cin_);
        else
            pd_grand(4);
    }
    if (a != INVALID_HANDLE_VALUE)
        CloseHandle(a);
    pFlushConsoleInputBuffer(cin_);
}

/// pending's grandchild: its inherited std input reads 64 under the
/// watchdog; exit code 1 if that read failed or was unblocked, else 0.
static void grand_reader(void) {
    cin_ = GetStdHandle(STD_INPUT_HANDLE);
    H("std-in");
    put_handle(cin_);
    nl();
    wd_ev_ = CreateEventW(0, TRUE, FALSE, 0);
    int again = pd_read("read", cin_, 64);
    FlushFileBuffers(log_h_);
    ExitProcess(again ? 1 : 0);
}

// ------------------------------------------------------------ r3: cgets-sizes

static void fam_cgets_sizes(void) {
    famtid_ = GetCurrentThreadId();
    H("mode-start");
    kx("mode", mval(cin_));
    kd("cp", pGetConsoleCP());
    nl();
    DWORD t0 = GetTickCount();
    for (int w = 0; w < 2; w++)
        for (int size = 1; size <= 8; size++) {
            char kind[24];
            const char *s = cj(w ? "cgetws-s" : "cgets-s", num(size));
            unsigned i = 0;
            while (s[i] && i < sizeof kind - 1) {
                kind[i] = s[i];
                i++;
            }
            kind[i] = 0;
            if (GetTickCount() - t0 > 13000) {
                H(kind);
                out(" skipped budget");
                nl();
                continue;
            }
            HANDLE g = grand_start(kind, 0, FALSE, 0, 0);
            grand_finish(kind, g, 5000);
        }
}

/// cgets-sizes' grandchild "cget[w]s-s-<size>": one call of that size on a
/// fresh ucrtbase and CONIN$, from an emptied buffer holding "abcdefg\r".
static void grand_cgsize(void) {
    int w = gkind_[4] == 'w';
    int size = 0;
    for (const char *p = gkind_; *p; p++)
        if (*p >= '0' && *p <= '9')
            size = *p - '0';
    ucrt_ = LoadLibraryW(L"ucrtbase.dll");
    H("ucrtbase");
    kyn("loaded", ucrt_ != 0);
    nl();
    cgets_ = (cgets_f)(void *)resolve(ucrt_, "_cgets_s");
    cgetws_ = (cgetws_f)(void *)resolve(ucrt_, "_cgetws_s");
    set_iph_f setiph = (set_iph_f)(void *)resolve(ucrt_, "_set_invalid_parameter_handler");
    setiph(iph_);
    cin_ = open_con(L"CONIN$");
    wd_ev_ = CreateEventW(0, TRUE, FALSE, 0);

    BOOL fl = pFlushConsoleInputBuffer(cin_);
    DWORD wr = inject("abcdefg\r");
    DWORD before = 0;
    pGetNumberOfConsoleInputEvents(cin_, &before);
    H("prep");
    kd("flush", fl);
    kd("written", wr);
    kd("records", before);
    cmode();
    kd("cp", pGetConsoleCP());
    nl();

    static char cg[16];
    static WCHAR cgw[16];
    fill(cg, sizeof cg, 'Z');
    for (int i = 0; i < 16; i++)
        cgw[i] = 'Z';
    size_t n = 99;
    int e = cg_guarded(w, w ? (void *)cgw : (void *)cg, (size_t)size, &n, 2000);
    LONG iph = iph_n_, fired = wd_fired_;
    DWORD left = 0;
    SetLastError(0);
    BOOL lok = pGetNumberOfConsoleInputEvents(cin_, &left);
    DWORD le = GetLastError();
    H("call");
    kd("ret", e);
    kd("n", (long long)n);
    out(" buf=");
    if (w)
        put_name(cgw, (unsigned)size);
    else
        put_esc(cg, (unsigned)size, 0);
    cmode();
    kd("iph", iph);
    kyn("unblocked", fired);
    if (lok)
        kd("records", left);
    else
        kd("records-err", le);
    nl();

    static char lb[72];
    inject("#\r");
    for (int i = 0; i < 4; i++) {
        zero(lb, sizeof lb);
        size_t m = 0;
        int r = cg_guarded(0, lb, 64, &m, 2000);
        cg_line(cj("left", num(i)), r, m, lb);
        kd("iph", iph_n_);
        kyn("unblocked", wd_fired_);
        nl();
        if (lb[0] == '#' || wd_fired_)
            break;
    }
    pFlushConsoleInputBuffer(cin_);
}

// ------------------------------------------------------------ r4: ctrl-inherit

static const struct {
    const char *kind;
    DWORD flags;
} ci_kinds_[] = {{"ign-zero", 0},
                 {"ign-group", CREATE_NEW_PROCESS_GROUP},
                 {"ign-newconsole", CREATE_NEW_CONSOLE},
                 {"clr-zero", 0}};

/// Local\m9con-<parent pid>-gready-<kind> (create or open).
static HANDLE ci_ready_(const char *kind, int create) {
    WCHAR s[48];
    wascii(wput(s, L"gready-"), kind);
    return ev_(s, create);
}

/// Grandchildren ci_kinds_[first..first+count) started together; once each
/// is ready, one CTRL_C_EVENT to group 0 ("gen-c-<round>"), the child's own
/// handler calls, then each grandchild's log and exit.
static void ci_round(const char *round, unsigned first, unsigned count) {
    HANDLE g[4], r[4];
    for (unsigned i = 0; i < count; i++) {
        r[i] = ci_ready_(ci_kinds_[first + i].kind, 1);
        g[i] = grand_start(ci_kinds_[first + i].kind, ci_kinds_[first + i].flags, FALSE, 0, 0);
    }
    for (unsigned i = 0; i < count; i++)
        if (g[i]) {
            H3("grand", ci_kinds_[first + i].kind, "ready");
            kd("wait", r[i] ? WaitForSingleObject(r[i], 3000) : 0xffffffff);
            nl();
        }
    const char *k = cj("gen-c", round);
    RV(k, pGenerateConsoleCtrlEvent(CTRL_C_EVENT, 0));
    nl();
    calls_line(cj(k, "calls"), 700);
    for (unsigned i = 0; i < count; i++) {
        grand_finish(ci_kinds_[first + i].kind, g[i], 4000);
        if (r[i])
            CloseHandle(r[i]);
    }
}

/// D661 item 1: does SetConsoleCtrlHandler(NULL, TRUE) reach a child?
static void fam_ctrl_inherit(void) {
    famtid_ = GetCurrentThreadId();
    ctrl_ev_ = CreateEventW(0, TRUE, FALSE, 0);
    H("params-start");
    put_params();
    nl();
    // h1 returns TRUE, so the cleared round's CTRL_C_EVENT does not end the
    // child.
    h1_ret_ = 1;
    RV("add-h1", pSetConsoleCtrlHandler(h1_, TRUE));
    nl();
    RV("ignore-on", pSetConsoleCtrlHandler(0, TRUE));
    put_params();
    nl();
    ci_round("ignore", 0, 3);
    RV("ignore-off", pSetConsoleCtrlHandler(0, FALSE));
    put_params();
    nl();
    ci_round("cleared", 3, 1);
    RV("remove-h1", pSetConsoleCtrlHandler(h1_, FALSE));
    nl();
    H("params-end");
    put_params();
    nl();
}

/// ctrl-inherit's grandchildren: params, gready-<kind>, then 3 s with no
/// handler (a CTRL_C_EVENT may end the process first).
static void grand_ign(void) {
    H("params");
    put_params();
    nl();
    HANDLE r = ci_ready_(gkind_, 0);
    if (r)
        SetEvent(r);
    Sleep(3000);
    H("slept");
    nl();
}

// ------------------------------------------------------------ r4: newconsole-group

/// D661 item 2: grandchildren with-group (CREATE_NEW_CONSOLE |
/// CREATE_NEW_PROCESS_GROUP) and alone (CREATE_NEW_CONSOLE).
static void fam_newconsole_group(void) {
    famtid_ = GetCurrentThreadId();
    HANDLE g = grand_start("with-group", CREATE_NEW_CONSOLE | CREATE_NEW_PROCESS_GROUP, FALSE, 0, 0);
    grand_finish("with-group", g, 4000);
    g = grand_start("alone", CREATE_NEW_CONSOLE, FALSE, 0, 0);
    grand_finish("alone", g, 4000);
}

/// newconsole-group's grandchildren, on a console of their own: params,
/// process-list, then CTRL_BREAK_EVENT to their own id with h1 (TRUE)
/// registered, and whether h1 ran.
static void grand_ncg(void) {
    famtid_ = GetCurrentThreadId();
    ctrl_ev_ = CreateEventW(0, TRUE, FALSE, 0);
    H("params");
    put_params();
    nl();
    RV("process-list", pGetConsoleProcessList(pids_, 64));
    nl();
    h1_ret_ = 1;
    RV("add-h1", pSetConsoleCtrlHandler(h1_, TRUE));
    nl();
    RV("gen-break-self", pGenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, GetCurrentProcessId()));
    nl();
    calls_line("gen-break-self-calls", 1000);
}

// ------------------------------------------------------------ r4: vt-unprocessed

/// D661 item 3: output modes 0x4 and 0x6, "A ESC[1m B ESC[0m C" on row 2
/// and "A\nB" on row 4.
static void fam_vt_unprocessed(void) {
    famtid_ = GetCurrentThreadId();
    DWORD m0 = mval(cout_);
    H("mode-default");
    kx("out", m0);
    nl();
    static const DWORD vm[] = {0x4, 0x6};
    for (unsigned i = 0; i < N_(vm); i++) {
        pSetConsoleMode(cout_, m0);
        clear_screen();
        RV2("set-mode", numx(vm[i]), pSetConsoleMode(cout_, vm[i]));
        kx("now", mval(cout_));
        nl();
        at_row(2);
        DWORD n = 0;
        const char *k = cj("sgr", numx(vm[i]));
        RV2("write", k, pWriteConsoleW(cout_, L"A\x1b[1mB\x1b[0mC", 11, &n, 0));
        kd("n", n);
        nl();
        screen_cursor(k);
        screen_row(k, 2);
        attrs(k, 2);
        at_row(4);
        n = 0;
        k = cj("lf", numx(vm[i]));
        RV2("write", k, pWriteConsoleW(cout_, L"A\nB", 3, &n, 0));
        kd("n", n);
        nl();
        screen_cursor(k);
        screen_row(k, 4);
        attrs(k, 4);
        screen_row(cj(k, "next"), 5);
        attrs(cj(k, "next"), 5);
    }
    pSetConsoleMode(cout_, m0);
    clear_screen();
}

// ------------------------------------------------------------ r4: lf-line

/// D661 item 4: does LF end a cooked line? Step 0 types "ab\ncd\r"; its
/// records (peeked), then two ReadConsoleW of 64 under the 2 s watchdog.
static void fam_lf_line(void) {
    famtid_ = GetCurrentThreadId();
    wd_ev_ = CreateEventW(0, TRUE, FALSE, 0);
    H("mode-start");
    kx("mode", mval(cin_));
    nl();
    feed(0);
    DWORD n = 0;
    RV("peek", pPeekConsoleInputW(cin_, recs_, 64, &n));
    kd("n", n);
    nl();
    recs_lines("rec", recs_, n);
    pd_read("read-1", cin_, 64);
    pd_read("read-2", cin_, 64);
    pFlushConsoleInputBuffer(cin_);
}

// ------------------------------------------------------------ r4: nowrap-legacy

/// D661 item 5: output modes 0x1 and 0x5, "0123456789" written eight times
/// (eight calls) from column 0 of a cleared row 5, then "ABCDE".
static void fam_nowrap_legacy(void) {
    famtid_ = GetCurrentThreadId();
    DWORD m0 = mval(cout_);
    H("mode-default");
    kx("out", m0);
    nl();
    static const DWORD nm[] = {0x1, 0x5};
    for (unsigned i = 0; i < N_(nm); i++) {
        pSetConsoleMode(cout_, m0);
        clear_screen();
        RV2("set-mode", numx(nm[i]), pSetConsoleMode(cout_, nm[i]));
        kx("now", mval(cout_));
        nl();
        at_row(5);
        DWORD ok = 0, tot = 0;
        for (int j = 0; j < 8; j++) {
            DWORD n = 0;
            if (pWriteConsoleW(cout_, L"0123456789", 10, &n, 0))
                ok++;
            tot += n;
        }
        const char *k = cj("digits", numx(nm[i]));
        H(k);
        kd("ok", ok);
        kd("n", tot);
        nl();
        screen_cursor(k);
        DWORD n = 0;
        RV2("abcde", numx(nm[i]), pWriteConsoleW(cout_, L"ABCDE", 5, &n, 0));
        kd("n", n);
        nl();
        k = cj("row", numx(nm[i]));
        screen_row(k, 5);
        screen_at(cj(k, "next"), cout_, 0, 6, 10);
        screen_cursor(k);
    }
    pSetConsoleMode(cout_, m0);
    clear_screen();
}

typedef struct {
    const char *kind, *family;
    void (*fn)(void);
} GRANDDEF;

static const GRANDDEF grands_[] = {{"nohandler", "ctrl", grand_ctrl},      {"group", "ctrl", grand_ctrl},
                                   {"holder", "alloc", grand_holder},      {"zero", "inherit", grand_report},
                                   {"zero-noinherit", "inherit", grand_report},
                                   {"newconsole", "inherit", grand_report}, {"detached", "inherit", grand_report},
                                   {"nowindow", "inherit", grand_report},   {"newgroup", "inherit", grand_report},
                                   {"stdhandles", "inherit", grand_report},
                                   {"nsholder", "alloc-null-std", grand_holder},
                                   {"pushback", "ungetch-depth", grand_pushback},
                                   {"reader", "pending", grand_reader},
                                   {"cgets-s-1", "cgets-sizes", grand_cgsize},
                                   {"cgets-s-2", "cgets-sizes", grand_cgsize},
                                   {"cgets-s-3", "cgets-sizes", grand_cgsize},
                                   {"cgets-s-4", "cgets-sizes", grand_cgsize},
                                   {"cgets-s-5", "cgets-sizes", grand_cgsize},
                                   {"cgets-s-6", "cgets-sizes", grand_cgsize},
                                   {"cgets-s-7", "cgets-sizes", grand_cgsize},
                                   {"cgets-s-8", "cgets-sizes", grand_cgsize},
                                   {"cgetws-s-1", "cgets-sizes", grand_cgsize},
                                   {"cgetws-s-2", "cgets-sizes", grand_cgsize},
                                   {"cgetws-s-3", "cgets-sizes", grand_cgsize},
                                   {"cgetws-s-4", "cgets-sizes", grand_cgsize},
                                   {"cgetws-s-5", "cgets-sizes", grand_cgsize},
                                   {"cgetws-s-6", "cgets-sizes", grand_cgsize},
                                   {"cgetws-s-7", "cgets-sizes", grand_cgsize},
                                   {"cgetws-s-8", "cgets-sizes", grand_cgsize},
                                   {"ign-zero", "ctrl-inherit", grand_ign},
                                   {"ign-group", "ctrl-inherit", grand_ign},
                                   {"ign-newconsole", "ctrl-inherit", grand_ign},
                                   {"clr-zero", "ctrl-inherit", grand_ign},
                                   {"with-group", "newconsole-group", grand_ncg},
                                   {"alone", "newconsole-group", grand_ncg}};

// ------------------------------------------------------------ scripts and families

typedef struct {
    const char *s;  // 0: the parent resizes the pseudoconsole to 100x30
    unsigned n;
} CHUNK;
#define CH(x) {x, sizeof(x) - 1}

static const CHUNK size_script_[] = {{0, 0}};
static const CHUNK read_script_[] = {CH("abc\r"),       CH("abcdef\r"), CH("xyz\r"),
                                     CH("\xc3\xa9\r"),  CH("\xc3\xa9\r"), CH("ab\x7f" "c\r"),
                                     CH("\x1a\r"),      CH("\x1a\r"),   CH("q"),
                                     CH("rs"),          CH("e1\r"),     CH("e2\r"),
                                     CH("t1\r"),        CH("\x1b[A"),   CH("ab\tcd\r"),
                                     CH("w"),           CH("\x1b[A")};
static const CHUNK ctrl_script_[] = {CH("\x03"), CH("\x03"), CH("\x03")};
static const CHUNK conio_script_[] = {CH("c"),        CH("k"),         CH("m"),         CH("\xc3\xa9"),
                                      CH("\xc3\xa9"), CH("\xc3\xa9"),  CH("\x1b[A"),    CH("\x1bOP"),
                                      CH("abcdefg\r"), CH("uvwxyz\r"), CH("12 34\r"),   CH("g"),
                                      CH("g"),        CH("g"),         CH("g"),         CH("g"),
                                      CH("g"),        CH("g"),         CH("g"),         CH("g"),
                                      CH("g"),        CH("g"),         CH("g")};
static const CHUNK cgetws_sizes_script_[] = {CH("abcdefg\r"), CH("abcdefg\r"), CH("abcdefg\r"), CH("abcdefg\r"),
                                             CH("abcdefg\r"), CH("abcdefg\r"), CH("abcdefg\r"), CH("abcdefg\r"),
                                             CH("abcdefg\r"), CH("abcdefg\r"), CH("abcdefg\r"), CH("abcdefg\r"),
                                             CH("abcdefg\r"), CH("abcdefg\r"), CH("abcdefg\r"), CH("abcdefg\r")};
static const CHUNK pending_script_[] = {CH("abcdef\r"), CH("abcdef\r"), CH("abcdef\r"), CH("abcdef\r"),
                                        CH("abcdef\r")};
static const CHUNK lf_line_script_[] = {CH("ab\ncd\r")};

typedef struct {
    const char *name;
    void (*fn)(void);
    int pty;
    const CHUNK *script;
    unsigned nsteps;
} FAMDEF;

static const FAMDEF fams_[] = {{"nocons", fam_nocons, 0, 0, 0},
                               {"handles", fam_handles, 1, 0, 0},
                               {"modes", fam_modes, 1, 0, 0},
                               {"cp", fam_cp, 1, 0, 0},
                               {"title", fam_title, 1, 0, 0},
                               {"size", fam_size, 1, size_script_, N_(size_script_)},
                               {"read", fam_read, 1, read_script_, N_(read_script_)},
                               {"write", fam_write, 1, 0, 0},
                               {"ctrl", fam_ctrl, 1, ctrl_script_, N_(ctrl_script_)},
                               {"conio", fam_conio, 1, conio_script_, N_(conio_script_)},
                               {"alloc", fam_alloc, 1, 0, 0},
                               {"inherit", fam_inherit, 1, 0, 0},
                               {"dosnames", fam_dosnames, 1, 0, 0},
                               {"write-unprocessed", fam_write_unprocessed, 1, 0, 0},
                               {"screen", fam_screen, 1, 0, 0},
                               {"alloc-null-std", fam_alloc_null_std, 1, 0, 0},
                               {"ungetch-depth", fam_ungetch_depth, 1, 0, 0},
                               {"cgetws-sizes", fam_cgetws_sizes, 1, cgetws_sizes_script_, N_(cgetws_sizes_script_)},
                               {"pending", fam_pending, 1, pending_script_, N_(pending_script_)},
                               {"cgets-sizes", fam_cgets_sizes, 1, 0, 0},
                               {"ctrl-inherit", fam_ctrl_inherit, 1, 0, 0},
                               {"newconsole-group", fam_newconsole_group, 1, 0, 0},
                               {"vt-unprocessed", fam_vt_unprocessed, 1, 0, 0},
                               {"lf-line", fam_lf_line, 1, lf_line_script_, N_(lf_line_script_)},
                               {"nowrap-legacy", fam_nowrap_legacy, 1, 0, 0}};

// ------------------------------------------------------------ parent: one family

typedef struct {
    HANDLE rd;
    volatile LONG done;
    volatile unsigned len;
    unsigned long long total;
    unsigned char tmp[4096];
    unsigned char buf[16384];
} DRAIN;

static DWORD WINAPI drain_fn(void *p) {
    DRAIN *d = (DRAIN *)p;
    for (;;) {
        DWORD got = 0;
        if (!ReadFile(d->rd, d->tmp, sizeof d->tmp, &got, 0) || got == 0)
            break;
        d->total += got;
        unsigned room = (unsigned)sizeof d->buf - d->len;
        unsigned k = got < room ? got : room;
        cp_(d->buf + d->len, d->tmp, k);
        d->len += k;
    }
    d->done = 1;
    return 0;
}

static DWORD WINAPI closer_fn(void *p) {
    pClosePseudoConsole((HPCON)p);
    return 0;
}

static void do_step(const FAMDEF *f, unsigned k, HANDLE in_w, HPCON pc) {
    if (k >= f->nsteps) {
        H("script-overrun");
        out(" ");
        dec(k);
        nl();
        return;
    }
    const CHUNK *c = &f->script[k];
    if (!c->s) {
        COORD sz = {100, 30};
        HRESULT hr = pResizePseudoConsole(pc, sz);
        H("parent-resize");
        out(" ");
        hex((unsigned)hr);
        nl();
    } else {
        DWORD w = 0;
        WriteFile(in_w, c->s, c->n, &w, 0);
    }
    Sleep(150);
}

static WCHAR cmd_[MAX_PATH + 128];
static ULONGLONG attr_[128];
static STARTUPINFOEXW six_;

static void run_family(const FAMDEF *f) {
    HANDLE in_r = 0, in_w = 0, out_r = 0, out_w = 0, dth = 0;
    HPCON pc = 0;
    DRAIN *d = 0;
    LPPROC_THREAD_ATTRIBUTE_LIST al = 0;
    PROCESS_INFORMATION pi;
    DWORD flags, e, code = 0;
    BOOL ok;
    unsigned step = 0;
    int timed_out = 0;
    WCHAR ln[64];

    F_ = f->name;
    ResetEvent(ev_ready_);
    ResetEvent(ev_sent_);
    WCHAR *c = cmd_;
    *c++ = '"';
    c = wput(c, path_);
    *c++ = '"';
    c = wput(c, L" --child ");
    c = wascii(c, f->name);
    c = wput(c, L" --parent ");
    wnum(c, ppid_);
    logname(ln, f->name, 0);
    DeleteFileW(ln);
    zero(&six_, sizeof six_);
    zero(&pi, sizeof pi);

    if (f->pty) {
        if (!CreatePipe(&in_r, &in_w, 0, 0) || !CreatePipe(&out_r, &out_w, 0, 0)) {
            H("pipe-error");
            out(" ");
            dec(GetLastError());
            nl();
            goto done;
        }
        COORD sz = {80, 25};
        HRESULT hr = pCreatePseudoConsole(sz, in_r, out_w, 0, &pc);
        if (hr != 0 || !pc) {
            H("pty-create");
            out(" ");
            hex((unsigned)hr);
            nl();
            pc = 0;
            goto done;
        }
        d = (DRAIN *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, sizeof *d);
        if (d) {
            d->rd = out_r;
            dth = CreateThread(0, 0, drain_fn, d, 0, 0);
        }
        SIZE_T n = 0;
        pInitializeProcThreadAttributeList(0, 1, 0, &n);
        if (n == 0 || n > sizeof attr_ ||
            !pInitializeProcThreadAttributeList((LPPROC_THREAD_ATTRIBUTE_LIST)attr_, 1, 0, &n)) {
            H("attr-error");
            out(" ");
            dec(GetLastError());
            nl();
            goto done;
        }
        al = (LPPROC_THREAD_ATTRIBUTE_LIST)attr_;
        if (!pUpdateProcThreadAttribute(al, 0, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, pc, sizeof pc, 0, 0)) {
            H("attr-error");
            out(" ");
            dec(GetLastError());
            nl();
            goto done;
        }
        six_.StartupInfo.cb = sizeof six_;
        six_.StartupInfo.dwFlags = STARTF_USESTDHANDLES;  // hStd* NULL
        six_.lpAttributeList = al;
        flags = EXTENDED_STARTUPINFO_PRESENT;
    } else {
        six_.StartupInfo.cb = sizeof(STARTUPINFOW);
        flags = DETACHED_PROCESS;
    }
    SetLastError(0);
    ok = CreateProcessW(0, cmd_, 0, 0, FALSE, flags, 0, 0, &six_.StartupInfo, &pi);
    e = GetLastError();
    if (in_r) {
        CloseHandle(in_r);
        in_r = 0;
    }
    if (out_w) {
        CloseHandle(out_w);
        out_w = 0;
    }
    if (!ok) {
        H("child-start");
        kd("error", e);
        nl();
        goto done;
    }
    CloseHandle(pi.hThread);
    DWORD start = GetTickCount();
    for (;;) {
        DWORD el = GetTickCount() - start;
        if (el >= 20000) {
            timed_out = 1;
            break;
        }
        HANDLE hs[2] = {pi.hProcess, ev_ready_};
        DWORD w = WaitForMultipleObjects(2, hs, FALSE, 20000 - el);
        if (w == WAIT_OBJECT_0)
            break;
        if (w == WAIT_OBJECT_0 + 1) {
            do_step(f, step++, in_w, pc);
            SetEvent(ev_sent_);
            continue;
        }
        timed_out = 1;
        break;
    }
    if (timed_out) {
        H("timeout");
        nl();
        TerminateProcess(pi.hProcess, 0xdead);
        WaitForSingleObject(pi.hProcess, 3000);
    }
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hProcess);
    copy_file(ln, "log");
    H("steps");
    kd("done", step);
    kd("script", f->nsteps);
    nl();
    H("child-exit");
    out(" ");
    hex(code);
    nl();

done:
    if (pc) {
        HANDLE t = CreateThread(0, 0, closer_fn, pc, 0, 0);
        DWORD w = t ? WaitForSingleObject(t, 4000) : WAIT_FAILED;
        H("pty-close");
        out(w == WAIT_OBJECT_0 ? " done" : " timeout");
        nl();
        if (t)
            CloseHandle(t);
    }
    if (al)
        pDeleteProcThreadAttributeList(al);
    if (in_r)
        CloseHandle(in_r);
    if (out_w)
        CloseHandle(out_w);
    if (in_w)
        CloseHandle(in_w);
    if (dth) {
        if (WaitForSingleObject(dth, 2000) != WAIT_OBJECT_0) {
            pCancelSynchronousIo(dth);
            WaitForSingleObject(dth, 1000);
        }
        unsigned len = d->len;
        for (unsigned off = 0; off < len; off += 96) {
            H("pty-out");
            out(" ");
            put_esc(d->buf + off, len - off < 96 ? len - off : 96, 1);
            nl();
        }
        H("pty-out-total");
        out(" ");
        dec((long long)d->total);
        kd("kept", len);
        ks("drain", d->done ? "done" : "stuck");
        nl();
        CloseHandle(dth);
        if (d->done) {
            CloseHandle(out_r);
            HeapFree(GetProcessHeap(), 0, d);
        }
    } else if (out_r)
        CloseHandle(out_r);
}

// ------------------------------------------------------------ child and grandchild

/// The word after command-line index `at`.
static void arg_word(int at, char *d, unsigned cap) {
    const WCHAR *cl = GetCommandLineW();
    while (cl[at] == ' ')
        at++;
    unsigned n = 0;
    while (cl[at] && cl[at] != ' ' && n < cap - 1)
        d[n++] = (char)cl[at++];
    d[n] = 0;
}

static void io_setup(void) {
    HANDLE i = GetStdHandle(STD_INPUT_HANDLE), o = GetStdHandle(STD_OUTPUT_HANDLE);
    const char *si = "std", *so = "std";
    if (mval(i) == 0xffffffff) {
        i = open_con(L"CONIN$");
        si = "conin";
    }
    if (mval(o) == 0xffffffff) {
        o = open_con(L"CONOUT$");
        so = "conout";
    }
    cin_ = i;
    cout_ = o;
    H("io");
    ks("in", si);
    ks("out", so);
    nl();
}

/// "--child <family> --parent <pid>": that family, nothing else; exit 0.
static void child_main(int at) {
    static char name[32];
    arg_word(at, name, sizeof name);
    int pa = arg_at("--parent");
    ppid_ = pa ? (DWORD)arg_num(pa) : 0;
    WCHAR ln[64];
    logname(ln, name, 0);
    log_h_ = CreateFileW(ln, GENERIC_WRITE, FILE_SHARE_READ, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if (log_h_ == INVALID_HANDLE_VALUE)
        ExitProcess(2);
    F_ = name;
    load_fns();
    ev_ready_ = ev_(L"ready", 0);
    ev_sent_ = ev_(L"sent", 0);
    const FAMDEF *f = 0;
    for (unsigned i = 0; i < N_(fams_); i++)
        if (streq(name, fams_[i].name))
            f = &fams_[i];
    if (!f) {
        H("unknown-family");
        nl();
    } else {
        if (f->pty)
            io_setup();
        else {
            cin_ = GetStdHandle(STD_INPUT_HANDLE);
            cout_ = GetStdHandle(STD_OUTPUT_HANDLE);
        }
        fam(f->name, f->fn);
    }
    FlushFileBuffers(log_h_);
    CloseHandle(log_h_);
    log_h_ = INVALID_HANDLE_VALUE;
    ExitProcess(0);
}

/// "--grand <kind> --parent <pid>": that grandchild's report; exit 0.
static void grand_main(int at) {
    static char kind[32], prefix[80];
    arg_word(at, kind, sizeof kind);
    int pa = arg_at("--parent");
    ppid_ = pa ? (DWORD)arg_num(pa) : 0;
    const GRANDDEF *g = 0;
    for (unsigned i = 0; i < N_(grands_); i++)
        if (streq(kind, grands_[i].kind))
            g = &grands_[i];
    if (!g)
        ExitProcess(3);
    gkind_ = g->kind;
    unsigned k = 0;
    for (const char *p = g->family; *p; p++)
        prefix[k++] = *p;
    for (const char *p = "-grand-"; *p; p++)
        prefix[k++] = *p;
    for (const char *p = g->kind; *p && k < sizeof prefix - 1; p++)
        prefix[k++] = *p;
    prefix[k] = 0;
    WCHAR ln[96];
    logname(ln, g->family, g->kind);
    log_h_ = CreateFileW(ln, GENERIC_WRITE, FILE_SHARE_READ, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if (log_h_ == INVALID_HANDLE_VALUE)
        ExitProcess(2);
    F_ = prefix;
    load_fns();
    g->fn();
    FlushFileBuffers(log_h_);
    CloseHandle(log_h_);
    log_h_ = INVALID_HANDLE_VALUE;
    ExitProcess(0);
}

// ------------------------------------------------------------ entry

void entry(void) {
    DWORD n = GetModuleFileNameW(0, path_, MAX_PATH);
    path_[n < MAX_PATH ? n : MAX_PATH] = 0;
    int at = arg_at("--grand");
    if (at)
        grand_main(at);
    at = arg_at("--child");
    if (at)
        child_main(at);
    ppid_ = GetCurrentProcessId();
    load_fns();
    ev_ready_ = ev_(L"ready", 1);
    ev_sent_ = ev_(L"sent", 1);
    HANDLE so = GetStdHandle(STD_OUTPUT_HANDLE);
    DWORD t0 = GetTickCount();
    F_ = "self";
    fam("self", fam_self);
    FlushFileBuffers(so);
    for (unsigned i = 0; i < N_(fams_); i++) {
        F_ = fams_[i].name;
        if (GetTickCount() - t0 > 230000) {
            H("skipped");
            out(" deadline");
            nl();
            continue;
        }
        run_family(&fams_[i]);
        FlushFileBuffers(so);
    }
    F_ = "probe";
    H("done");
    nl();
    FlushFileBuffers(so);
    ExitProcess(0);
}
