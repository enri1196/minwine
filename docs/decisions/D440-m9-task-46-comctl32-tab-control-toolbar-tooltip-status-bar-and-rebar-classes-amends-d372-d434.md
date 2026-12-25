# D440. M9 Task 46: comctl32's tab control, toolbar, tooltip, status bar and rebar classes (amends D372, D434)

- **Status:** active
- **Recorded:** 2026-11-25
- **Milestone:** M9
- **Amended by:** D710, D711, D743, D1142, D1223, D1224, D1231
- **Superseded by:** —

minwine's comctl32 now has the five window classes Notepad++'s main
window creates: `SysTabControl32`, `ToolbarWindow32`, `tooltips_class32`,
`msctls_statusbar32` and `ReBarWindow32`. InitCommonControls and
InitCommonControlsEx register them by family. Each class has the
documented messages, notifications and styles that Notepad++ 8.9.9 and
SumatraPDF 3.6.1 use, the core of the rest of its documented interface,
and the classic (non-themed) look.

**Context.**
- *What stopped Notepad++.* D372 implemented no common-control class.
  A run of Notepad++ 8.9.9 (with missing imports answering 0) reached
  WM_CREATE of its main window. There InitCommonControlsEx(ICC_TAB_CLASSES)
  failed and CreateWindowEx(WC_TABCONTROL) returned NULL, so Notepad++
  stopped with "TabBarPlus::init : CreateWindowEx() function return null".
- *The user's rule* (2026-11-25): what earlier tasks left out is
  implemented now, and what a pending task or later milestone owns stays
  with it. D372 left the classes until a target reached them, and no task
  owns them, so they go under Task 46. List view, tree view and the other
  classes stay out until a target reaches them.
- *What the targets use.* Read from the programs' public source:
  - Notepad++: `PowerEditor/src/WinControls/TabBar`, `ToolBar`
    (with the rebar), `StatusBar`, `DoubleBuffer`, and `NppBigSwitch.cpp`
    and `NppNotification.cpp` for the notifications.
  - SumatraPDF 3.6.1: `src/Toolbar.cpp`, `src/wingui/TabsCtrl.cpp`,
    `src/wingui/Tooltip.cpp`.
  - Notepad++ uses owner-drawn tabs (TCS_OWNERDRAWFIXED, WM_DRAWITEM
    handed back to the tab), TCM_* item, selection, rectangle and hit
    messages, and WM_HSCROLL(SB_THUMBPOSITION) to scroll a single line.
  - Its toolbar uses image lists, BTNS_DROPDOWN with
    TBSTYLE_EX_DRAWDDARROWS (TBN_DROPDOWN), NM_CUSTOMDRAW and TTN_GETDISPINFO
    by command id. It lives in a rebar band (RB_INSERTBAND,
    RB_SETBANDINFO, RB_IDTOINDEX, RBBS_HIDDEN, chevrons). Its status bar
    uses parts, SBT_OWNERDRAW, SB_SETMINHEIGHT and NM_CLICK by part.
  - Its tooltips use TTM_ADDTOOL, tracking (TTM_TRACKACTIVATE,
    TTM_TRACKPOSITION) and TTM_SETMAXTIPWIDTH.
  - SumatraPDF adds TBSTYLE_LIST with mixed buttons, TB_SETBUTTONINFO,
    TB_GETMETRICS and TB_SETMETRICS, TCS_FIXEDWIDTH and TCS_TOOLTIPS.
    Its tooltips use TTF_SUBCLASS, TTM_ENUMTOOLS, TTM_GETTEXT,
    TTM_NEWTOOLRECT, TTM_SETDELAYTIME and TTM_UPDATETIPTEXT.
  - DoubleBuffer paints a control through
    WM_PRINT(PRF_ERASEBKGND | PRF_CLIENT) into a memory DC.

**Decision: registration (amends D372, D434).**
- Each family registers the classes Learn lists for it in
  INITCOMMONCONTROLSEX:
  - ICC_TAB_CLASSES: the tab control and the tooltip.
  - ICC_BAR_CLASSES: the toolbar, the status bar, the trackbar and the
    tooltip.
  - ICC_COOL_CLASSES: the rebar.
  - The other families keep their classes (list view, header, tree view,
    trackbar, up-down, progress, hot key, animate, date and time,
    ComboBoxEx, IP address, pager, native font and link) unregistered.
- InitCommonControlsEx is TRUE when every class of the families asked
  for is registered. A class minwine does not have makes it FALSE with
  ERROR_NOT_SUPPORTED and a diagnostic line that names the classes
  (D66). ICC_BAR_CLASSES is therefore still FALSE, because of the
  trackbar. Notepad++ does not read the result.
- InitCommonControls registers the ICC_WIN95_CLASSES families'
  classes, writes the same diagnostic for the rest, and leaves the last
  error alone.
- Version 5.82 does not know ICC_STANDARD_CLASSES or ICC_LINK_CLASS:
  InitCommonControlsEx is FALSE there with the error untouched (run r3,
  `cc-init 0 12345`). Version 6 keeps D372's
  ERROR_CLASS_ALREADY_EXISTS.
- The classes are the same in both versions; CCM_GETVERSION answers 5 or
  6 (D372's version).
- The classes are CS_GLOBALCLASS with comctl32's instance and 8 window
  extra bytes. That is how Learn ("About Window Classes") lets every
  module of the process find a DLL's class. minwine's class lookup did not
  know application global classes; it now finds, for a name or atom, the
  module's local class first, then a global class of the process, then a
  system class (`nt_layer::windows::Windows::find`, unit test
  `application_global_classes`).
- Windows' own load-time registration is not settled by any evidence at
  hand (r3 calls InitCommonControlsEx before GetClassInfoEx). minwine
  follows Learn and registers on InitCommonControls(Ex).

**Decision: what the classes share.**
- *The control's block.* Each control has a heap block of state slots
  named by its window extra bytes. The window it notifies is the
  CREATESTRUCT parent: Windows' controls keep that parent, and the
  toolbar's TB_SETPARENT and the rebar's RB_SETPARENT change it.
- *Notification format.* At WM_NCCREATE each control asks its parent
  WM_NOTIFYFORMAT(NF_QUERY), and it answers its own tooltip's query with
  the parent's format.
- *Text.* Text is kept as Unicode copies; the A messages convert with
  CP_ACP.
- *Painting.* WM_PAINT and WM_PRINTCLIENT draw into wParam's DC when
  there is one, as Windows' common controls take it, else between
  BeginPaint and EndPaint. WM_ERASEBKGND fills the button face, or the
  colour set.
- *The logic is pure and host-tested.* The layouts, hit tests, delays
  and placement are in `crates/controls` (`tabs`, `toolbar`, `status`,
  `rebar`, `tooltip`), with unit tests in `controls::tests`. The guest
  side (`guest-dlls/comctl32/src/ctl.rs` and one file a class) holds the
  window procedures, the items and the GDI drawing.
- *Metrics.* Learn documents some pixel metrics: the toolbar's 24 by 22
  buttons and 16 by 15 bitmaps by default, and the status bar's minimum
  height being SB_SETMINHEIGHT plus twice the vertical border. The other
  metrics are not documented and follow the classic look: tab padding
  6 by 3, a 42-pixel minimum tab width, 2-pixel selected-tab inflation,
  8-pixel separators, the 14-pixel drop-down part, the 10-pixel gripper
  and SB_GETBORDERS {0, 2, 2}. No test checks them.

**Decision: SysTabControl32.**
- *Messages.* TCM_INSERTITEM, TCM_SETITEM and TCM_GETITEM (A and W:
  text, image, parameter, state) and TCM_DELETEITEM. Inserting a tab
  into an empty control selects it; deleting the selected tab leaves no
  selection. Both come from memory of Windows' behaviour, with no
  documentation.
- TCM_DELETEALLITEMS, TCM_GETITEMCOUNT, TCM_GETITEMRECT (the unselected
  size), TCM_GETCURSEL, and TCM_SETCURSEL (the previous selection, no
  notification, Learn).
- TCM_HITTEST (TCHT_ONITEMICON, TCHT_ONITEMLABEL, TCHT_NOWHERE).
- TCM_SETITEMEXTRA, only while the control is empty (Learn).
- TCM_ADJUSTRECT both ways, TCM_SETITEMSIZE (the width under
  TCS_FIXEDWIDTH, the height always), TCM_SETPADDING and
  TCM_SETMINTABWIDTH (the previous value; -1 the default).
- TCM_REMOVEIMAGE (the images after it move down), TCM_GETROWCOUNT, and
  TCM_SETTOOLTIPS and TCM_GETTOOLTIPS.
- TCM_SETCURFOCUS: under TCS_BUTTONS only the focus moves; otherwise it is
  a selection with its notifications (Learn).
- TCM_DESELECTALL, TCM_HIGHLIGHTITEM and TCM_SET/GETEXTENDEDSTYLE.
- *Notifications.* A click or an arrow key sends TCN_SELCHANGING (TRUE
  keeps the old tab) then TCN_SELCHANGE. The keys come after
  TCN_KEYDOWN. NM_CLICK comes on the left button's release and NM_RCLICK
  on the right's. Tooltip notifications go on to the parent.
- *Layouts.* A single line scrolls when it is too long: two arrows drawn
  by the control itself, since minwine has no up-down class, and
  WM_HSCROLL(SB_THUMBPOSITION, n) starts the line at tab n as on Windows.
- Multi-line rows (TCS_MULTILINE, and TCS_VERTICAL) are stretched unless
  TCS_RAGGEDRIGHT. Under TCS_TABS the selected tab's row moves next to
  the panel.
- TCS_BOTTOM and TCS_RIGHT, TCS_BUTTONS and TCS_FLATBUTTONS,
  TCS_FORCELABELLEFT, TCS_HOTTRACK, TCS_FOCUSONBUTTONDOWN and
  TCS_FOCUSNEVER are honoured.
- *Owner-drawn tabs.* WM_DRAWITEM goes to the parent with ODT_TAB, the
  tab's index, ODS_SELECTED (and ODS_FOCUS), the tab inside its edge and
  the tab's first 8 bytes of data (Learn, "Owner-Drawn Tabs").
- *Tooltips.* TCS_TOOLTIPS makes the tab's own tooltip. Each tab is a
  tool whose id is its index and whose text comes from TTN_GETDISPINFO
  through the tab. Notepad++ reads the tab index from idFrom.
- *The classic look.* The panel has a raised edge, and the selected tab
  is larger and joined to the panel. Labels are centred, with the image
  at the left. A focused tab has a focus rectangle.

**Decision: ToolbarWindow32.**
- *Buttons.* TB_ADDBUTTONS and TB_INSERTBUTTON (A and W), with TBBUTTON
  sized by TB_BUTTONSTRUCTSIZE. iString is an index into the string pool
  or a pointer, which the button copies.
- TB_DELETEBUTTON, TB_GETBUTTON, TB_BUTTONCOUNT, TB_COMMANDTOINDEX,
  TB_MOVEBUTTON and TB_SETCMDID.
- The state messages: TB_ENABLE/CHECK/PRESS/HIDE/INDETERMINATE/MARKBUTTON,
  TB_ISBUTTON*, TB_SETSTATE and TB_GETSTATE. Checking a button of a check
  group unchecks the group's others.
- TB_GETBUTTONINFO and TB_SETBUTTONINFO (A and W, by index under
  TBIF_BYINDEX), TB_CHANGEBITMAP and TB_GETBITMAP, and
  TB_GETBUTTONTEXT.
- *Strings.* TB_ADDSTRING takes a list, or a resource string whose first
  character separates the strings (Learn); it answers the first new
  index. TB_GETSTRING reads them back.
- *Images.* TB_SETIMAGELIST, TB_SETHOTIMAGELIST,
  TB_SETDISABLEDIMAGELIST and TB_SETPRESSEDIMAGELIST each answer the
  previous list, with their Get forms. An image list sets the bitmap size.
- TB_ADDBITMAP with a bitmap handle (hInst NULL) adds to the toolbar's
  own image list (a grey key colour) and answers the first index.
- I_IMAGECALLBACK asks TBN_GETDISPINFO (TBNF_DI_SETITEM keeps the
  answer).
- *Sizes.* Buttons are 24 by 22 and bitmaps 16 by 15 unless set (Learn).
  A button is at least its bitmap plus the padding, and labels add the
  text height, or the text beside the image under TBSTYLE_LIST.
- BTNS_AUTOSIZE, TBIF_SIZE widths, TBSTYLE_EX_MIXEDBUTTONS (the label
  shows only with BTNS_SHOWTEXT), BTNS_DROPDOWN with
  TBSTYLE_EX_DRAWDDARROWS (a separate 14-pixel arrow part),
  BTNS_WHOLEDROPDOWN, separators (iBitmap pixels wide, else 8),
  TBSTYLE_WRAPABLE and TBSTATE_WRAP.
- The size messages: TB_GETBUTTONSIZE, TB_SETBUTTONSIZE, TB_SETBITMAPSIZE,
  TB_GETPADDING and TB_SETPADDING, TB_GETMETRICS and TB_SETMETRICS
  (padding, bar padding, button spacing), TB_SETINDENT, TB_GETITEMRECT
  (FALSE for a hidden button, Learn), TB_GETRECT and
  TB_GETITEMDROPDOWNRECT.
- TB_GETMAXSIZE and TB_GETIDEALSIZE, TB_GETROWS, and TB_HITTEST: a
  button's index, a separator's index negated, -1 elsewhere (Learn).
- *TB_AUTOSIZE.* Unless CCS_NORESIZE, the toolbar takes its rows'
  height. Unless CCS_NOPARENTALIGN it also spans the parent's width at
  the top (or bottom, CCS_BOTTOM) (Learn, "Common Control Styles").
  WM_SIZE with no size (sent by a parent) does the same.
- *Input.* A press sends NM_LDOWN and the button shows pressed while the
  cursor is on it.
- A release on it toggles BTNS_CHECK (Learn), then sends NM_CLICK
  (NMMOUSE with the command), WM_COMMAND(id, BN_CLICKED) to the parent,
  and NM_RELEASEDCAPTURE.
- A drop-down button, or its arrow part, sends TBN_DROPDOWN instead
  (Learn). TBDDRET_TREATPRESSED makes it a press. NM_RCLICK carries the
  command, or -1.
- A flat toolbar tracks the hot button with TBN_HOTITEMCHANGE (a
  nonzero answer keeps the old one). TB_SETHOTITEM, TB_SETHOTITEM2 and
  TB_GETHOTITEM; TB_SETANCHORHIGHLIGHT and TB_MAPACCELERATOR.
- *Custom draw.* NM_CUSTOMDRAW with an NMTBCUSTOMDRAW: CDDS_PREPAINT;
  CDDS_ITEMPREPAINT for each shown button under CDRF_NOTIFYITEMDRAW;
  CDDS_ITEMPOSTPAINT and CDDS_POSTPAINT when asked; CDDS_PREERASE and
  CDDS_POSTERASE under TBSTYLE_CUSTOMERASE.
- The draw flags honoured are CDRF_SKIPDEFAULT, TBCDRF_NOEDGES,
  TBCDRF_NOOFFSET, TBCDRF_NOBACKGROUND, TBCDRF_USECDCOLORS,
  TBCDRF_HILITEHOTTRACK and TBCDRF_NOETCHEDEFFECT, with the structure's
  clrText, clrBtnFace, clrTextHighlight and clrHighlightHotTrack.
- *Tooltips.* TBSTYLE_TOOLTIPS makes the toolbar's tooltip at creation,
  with NM_TOOLTIPSCREATED to the parent (Learn). A tool's id is its
  button's command.
- TTN_GETDISPINFO goes to the parent first. When the parent leaves the
  text empty, TBN_GETINFOTIP is asked, then the button's label is used: a
  label not shown is the button's tooltip (Learn,
  TBSTYLE_EX_MIXEDBUTTONS).
- *The classic look.* TBSTYLE_FLAT buttons have no edge until hot (a
  thin raised one) or pressed or checked (sunken); otherwise buttons are
  raised. Checked buttons have a light face. Flat separators are etched
  lines, and there is a divider unless CCS_NODIVIDER.
- TBSTYLE_TRANSPARENT draws the parent's background (WM_ERASEBKGND and
  WM_PRINTCLIENT to the parent, as uxtheme's DrawThemeParentBackground,
  D437).
- Labels follow TB_SETDRAWTEXTFLAGS; TB_SETMAXTEXTROWS(0) hides them.

**Decision: tooltips_class32.**
- *The window.* WS_POPUP and WS_EX_TOOLWINDOW (and topmost) whatever the
  creator asked (Learn, "Tooltip Styles"). Hit testing returns
  HTTRANSPARENT and activation MA_NOACTIVATE.
- In minwine a tooltip window with an owner is a compositor tooltip
  over the owner's toplevel. The SDL popup is made when the tip shows
  and goes when it hides, as a combo box's list is (D396). The runtime
  knows the window by its class name, `tooltips_class32`.
- A tooltip without an owner stays an ordinary toplevel.
- *Tools.* TTM_ADDTOOL, TTM_DELTOOL, TTM_NEWTOOLRECT, TTM_GETTOOLINFO and
  TTM_SETTOOLINFO, TTM_UPDATETIPTEXT, TTM_GETTEXT (wParam the buffer's
  size, version 6), TTM_ENUMTOOLS, TTM_GETTOOLCOUNT, TTM_HITTEST,
  TTM_GETCURRENTTOOL and TTM_WINDOWFROMPOINT, in A and W forms.
- A tool's text is a copy, a resource string of its hinst, or
  LPSTR_TEXTCALLBACK. A callback asks TTN_GETDISPINFO, A or W as the tool
  window answered WM_NOTIFYFORMAT, with lpszText first pointing at
  szText. TTF_DI_SETITEM keeps the answer.
- TTF_IDISHWND, TTF_CENTERTIP and TTF_TRACK with TTF_ABSOLUTE are
  honoured. TTF_SUBCLASS relays the tool window's mouse messages through
  comctl32's subclass helpers (D434).
- *Showing.* TTM_RELAYEVENT's mouse move starts the initial delay for
  the tool under the cursor, or the reshow delay right after a tip. A
  button press hides the tip.
- A tip shows below the cursor, kept on the monitor's work area, with
  TTN_SHOW to its tool's window, and hides after the autopop time, when
  the cursor leaves the tool (a 100 ms check), or on TTM_POP, with
  TTN_POP. TTM_POPUP and TTM_UPDATE are honoured.
- Tracking tips (TTM_TRACKACTIVATE, TTM_TRACKPOSITION) show at once at
  the position, with no timers (Learn, "Tracking Tooltips").
- Empty text shows nothing. TTM_ACTIVATE(FALSE) stops the tips.
- *Delays.* By default the initial delay is GetDoubleClickTime, autopop
  ten times it and reshow a fifth of it. TTM_SETDELAYTIME sets one, or
  all three in proportion under TTDT_AUTOMATIC; a negative time restores
  the defaults (Learn).
- *Appearance.* TTM_SETMAXTIPWIDTH (the previous width, -1 by default;
  set, the text wraps). TTM_SETTIPBKCOLOR and TTM_SETTIPTEXTCOLOR
  (COLOR_INFOBK and COLOR_INFOTEXT by default) with their Get forms, and
  TTM_SETMARGIN and TTM_GETMARGIN.
- TTM_GETBUBBLESIZE, TTM_ADJUSTRECT both ways, and TTM_SETTITLE and
  TTM_GETTITLE (the title is a first line, with no icon). TTS_NOPREFIX is
  honoured.
- The tip is the info colour with a 1-pixel border.

**Decision: msctls_statusbar32.**
- *Size and place.* The bar takes its own size and place whatever
  CreateWindowEx asked: the parent's client width, at its bottom, as high
  as its font asks (Learn, "About Status Bars"). WM_SIZE fits it again,
  as Learn says the parent should send. CCS_TOP puts it at the top,
  CCS_NOPARENTALIGN keeps its place and width, and CCS_NORESIZE its size.
- *Parts.* A new bar has one part, whose text is the window name.
  SB_SETPARTS takes up to 256 right edges, -1 reaching the edge (Learn);
  SB_GETPARTS, SB_GETRECT and SB_GETBORDERS read them.
- *Text.* SB_SETTEXT (A and W, SB_SIMPLEID for the simple part) and
  SB_GETTEXT and SB_GETTEXTLENGTH: the length in the low word, the type
  in the high word (Learn). An SBT_OWNERDRAW part answers its 32 bits of
  data. WM_SETTEXT and WM_GETTEXT reach part 0.
- Tabs centre the text after the first and right-align the text after
  the second, unless SBT_NOTABPARSING. SBT_NOBORDERS and SBT_POPOUT
  change the border.
- *More messages.* SB_SETICON and SB_GETICON, SB_SETTIPTEXT and
  SB_GETTIPTEXT (kept; no tooltip shows them), SB_SETMINHEIGHT (the
  minimum plus twice the vertical border, applied by the next WM_SIZE,
  Learn), SB_SIMPLE (with SBN_SIMPLEMODECHANGE, Learn), SB_ISSIMPLE and
  SB_SETBKCOLOR.
- *Owner-drawn parts.* WM_DRAWITEM goes to the parent with the part's
  index, the bar, the part inside its border and the data (Learn,
  "Owner-Drawn Status Bars").
- *Input.* NM_CLICK, NM_DBLCLK, NM_RCLICK and NM_RDBLCLK carry an
  NMMOUSE whose dwItemSpec is the part (Learn). NM_CLICK and NM_RCLICK
  come on the button's release.
- SBARS_SIZEGRIP draws the grip. Its hit test is HTBOTTOMRIGHT when the
  toplevel is not maximized, and a press there sends the toplevel
  SC_SIZE from the bottom right.

**Decision: ReBarWindow32.**
- *Bands.* RB_INSERTBAND, RB_SETBANDINFO and RB_GETBANDINFO (A and W).
  Fields are read up to cbSize: REBARBANDINFO_V3_SIZE at least, the V6
  and Vista sizes for cyChild, cxIdeal, lParam, cxHeader and the chevron
  fields.
- RB_DELETEBAND sends RBN_DELETINGBAND and RBN_DELETEDBAND; the child is
  hidden, not destroyed.
- RB_GETBANDCOUNT, RB_IDTOINDEX, RB_GETRECT, RB_HITTEST (RBHT_GRABBER,
  RBHT_CAPTION, RBHT_CLIENT, RBHT_CHEVRON), RB_SHOWBAND, RB_MOVEBAND,
  RB_SETBANDWIDTH, RB_MINIMIZEBAND and RB_MAXIMIZEBAND.
- RB_GETROWCOUNT, RB_GETROWHEIGHT, RB_GETBARHEIGHT, RB_GETBANDBORDERS,
  RB_GETBANDMARGINS (zero), RB_SETBARINFO and RB_GETBARINFO (the image
  list), RB_SETPARENT, RB_SETBKCOLOR and RB_SETTEXTCOLOR with their Get
  forms, RB_SIZETORECT, RB_SETPALETTE and RB_GETPALETTE, and
  RB_SET/GETEXTENDEDSTYLE.
- *Layout.* A band is a gripper (under RBBS_GRIPPERALWAYS, or when more
  than one band shows, unless RBBS_NOGRIPPER), a header (text and image,
  or cxHeader) and its child. RBBS_BREAK starts a row. The last band of a
  row takes the rest, and a row too long gives back from its last bands
  first.
- RBS_VARHEIGHT lets rows differ in height; RBBS_CHILDEDGE adds margins;
  RBBS_VARIABLEHEIGHT uses cyChild between the minimum and maximum.
  Hidden bands take no room.
- The children are moved into the bands. The rebar then takes its bands'
  height under the CCS_* rules, as the toolbar does, with RBN_HEIGHTCHANGE
  when the height changed.
- *Children.* A band's child window becomes the rebar's child, and the
  rebar hands its children's WM_NOTIFY and WM_COMMAND to its parent. A
  toolbar in a band therefore reports to the rebar's parent (SumatraPDF
  makes its toolbar the rebar's child). This is memory of Windows'
  behaviour, not documentation; Notepad++'s toolbar keeps its own parent
  for notifications either way.
- *Chevrons.* A band under RBBS_USECHEVRON narrower than cxIdeal shows a
  chevron. A click, or RB_PUSHCHEVRON, sends RBN_CHEVRONPUSHED with the
  band and its rectangle, with STATE_SYSTEM_PRESSED in the chevron state
  meanwhile. Hovering sets STATE_SYSTEM_HOTTRACKED.
- *Drawing.* NM_CUSTOMDRAW (prepaint, item prepaint, post paint). Bands
  have their colours or hbmBack tiled. The gripper is two raised lines.
  RBS_BANDBORDERS draws etched lines between bands and rows.

**Decision: user32's WM_PRINT.** DefWindowProc handles WM_PRINT as Learn
documents:
- nothing for a hidden window under PRF_CHECKVISIBLE;
- WM_ERASEBKGND under PRF_ERASEBKGND, then WM_PRINTCLIENT under
  PRF_CLIENT, with the DC.

This is how Notepad++'s DoubleBuffer gets a control's picture.
PRF_NONCLIENT, PRF_CHILDREN and PRF_OWNED are not drawn.

**Declared limits.** None of these is used by the two targets on the
paths read. Each makes no diagnostic unless listed.
- *Themes.* No themed drawing: visual styles are off (D437).
  CCM_SETWINDOWTHEME and SetWindowTheme have no effect.
- *Tab control.*
  - No up-down child window: the scroll arrows are the control's own, so
    no WM_PARENTNOTIFY for an up-down comes and no UDN_DELTAPOS.
  - Vertical tabs draw their labels horizontally (a program with
    vertical tabs owner-draws them, as Notepad++ does).
  - No TCS_MULTISELECT selection by Ctrl+click, and no TCS_EX_REGISTERDROP.
- *Toolbar.*
  - No customization: TB_CUSTOMIZE, TB_SAVERESTORE, TBN_BEGINADJUST and
    the rest, and CCS_ADJUSTABLE dragging.
  - No standard bitmaps: TB_ADDBITMAP with HINST_COMMCTRL or a module's
    bitmap resource adds blank images, and TB_LOADIMAGES does nothing
    (one diagnostic a toolbar). TB_REPLACEBITMAP and TB_SETROWS write a
    diagnostic and do nothing.
  - TB_SETBUTTONWIDTH, TB_SETLISTGAP and TB_SETBOUNDINGSIZE are kept or
    ignored. Insert marks are kept but not drawn.
  - No TBN_DELETINGBUTTON, TBN_GETOBJECT or drag and drop.
  - A disabled button without a disabled image list draws its normal
    image, not an embossed one.
  - TBSTYLE_EX_DOUBLEBUFFER draws directly.
  - The keyboard does not move a hot item.
- *Tooltip.*
  - No balloon tips (TTS_BALLOON is drawn as a rectangle), no title
    icon, no TTF_PARSELINKS links, and no fade or animation.
  - NM_CUSTOMDRAW is not sent.
  - TTS_ALWAYSTIP is always assumed: tips show whether or not the owner
    is active.
- *Status bar.* Part tips (SBARS_TOOLTIPS) are kept, never shown. No
  SBT_RTLREADING.
- *Rebar.*
  - No band dragging (RB_BEGINDRAG, RB_DRAGMOVE, RB_ENDDRAG write one
    diagnostic), no RBBS_FIXEDBMP, no vertical rebars (CCS_VERT), no
    RBS_AUTOSIZE, and no RBS_TOOLTIPS tooltip.
  - Band text is drawn with no ellipsis.
- *Not in this decision.* List view, tree view, header, trackbar,
  up-down, progress and the other classes. ICC_BAR_CLASSES is FALSE
  until the trackbar exists.

**Tests.**
- *The cases.* `tests/guest-progs/cc_controls.c` has one mode a class.
  The cases `cc_tab`, `cc_toolbar`, `cc_tooltip`, `cc_status` and
  `cc_rebar` are self-checking (`oracle = no`, profiles nested-wayland
  and physical-desktop, D420).
- Each case checks:
  - registration by family (the class found with no instance and with
    the program's own; InitCommonControls for the status bar);
  - messages and their answers;
  - notifications and their order where Learn gives it;
  - one pixel of the classic look, read back from a memory DC the
    control printed into through WM_PRINT.
- *Why no goldens.* The controls are child windows of a visible window,
  and the oracle's Wine runs without a display. Every expected value is
  Learn's, never an undocumented metric. There is no native run yet.
- *Host tests.* The layouts and timing have unit tests in
  `controls::tests` (`tab_layout`, `toolbar_layout`, `status_layout`,
  `rebar_layout`, `tooltip_timing`), and the class lookup in
  `nt_layer::windows::tests::application_global_classes`.

**Notepad++.** A rerun of Notepad++ 8.9.9 with the experimental build
(missing imports answer 0) gets past the tab bars.
- It creates both tab controls and their tooltips, the edit views, the
  splitters, the status bar and the docking manager's windows.
- It then meets two blockers outside this decision:
  - Its toolbar icon 501 has only PNG images, so LoadIconWithScaleDown
    and LoadImage fail (PNG icon images are not decoded, D434), and it
    asks "IconList::addIcon : LoadIcon() function return null".
  - DockingManager::init needs SetWindowsHookExW (WH_CALLWNDPROC), which
    user32 lacks (a post-M9 row), and throws.
- The toolbar and rebar come after the docking manager, so the target
  has not reached them yet; their cases cover them.

**Amends D372:** comctl32 now implements five window classes, and
InitCommonControlsEx registers them by family; a family with a class
minwine lacks is still FALSE with ERROR_NOT_SUPPORTED, and the
diagnostic names the classes. **Amends D434:** InitCommonControls
registers the ICC_WIN95_CLASSES classes minwine has. Their other rules
stand.

**Rules out:**
- registering a class whose window procedure is a stub (D372);
- Wine's or ReactOS's comctl32 code (D1);
- themed drawing before visual styles exist (D437).
