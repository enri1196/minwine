//! The built-in controls' pure logic (M9 Task 26).
//!
//! `no_std`, no allocator, no `unsafe`: user32's control procedures call it
//! over the guest's text through [`edit::Store`] and the DC's font through
//! [`edit::Measure`], and the host tests it with what native run r3 of
//! `m9_focus_probe` printed (`docs/m9-evidence/task26-focus-probe-r3-windows/`).
//!
//! - [`edit`]: the Edit control (D394): lines and word wrapping, positions
//!   and hit testing, words, selection, single-level undo, the text limit
//!   and scrolling;
//! - [`scroll`]: scroll bars (D395): range, page and position, when a
//!   window's bar shows, and the parts' layout and hit testing;
//! - [`listbox`]: the ListBox control's index logic (D396);
//! - [`boxtext`]: the list box and combo box messages that carry text;
//! - [`edittext`]: the edit control messages that do (D1104);
//! - [`pointers`]: the control messages that carry pointers, which cannot be
//!   posted (D1104);
//! - [`dialog`]: dialog templates, dialog units, the tab and group order
//!   and GetDlgItemInt's number (D397);
//! - [`imagelist`]: comctl32's image-list layout and indexes (D398);
//! - [`icons`]: LoadIconWithScaleDown's choice of an icon image (D434);
//! - [`theme`]: uxtheme with visual styles off: the buffered animation's
//!   checks (D437, D438);
//! - [`dwm`]: dwmapi's window attributes and colorization colour (D437);
//! - [`tabs`], [`toolbar`], [`status`], [`rebar`] and [`tooltip`]:
//!   comctl32's tab control, toolbar, status bar, rebar and tooltip
//!   layouts and timing (D440);
//! - [`trackbar`]: comctl32's trackbar: its position rules, automatic tick
//!   marks, keys and layout (D743);
//! - [`progress`], [`treeview`] and [`listview`]: the progress bar's
//!   position rules, the tree view's order and layout, and the header's and
//!   list view's layout and selection (D1142);
//! - [`animate`]: the clips of the animation control (D1196);
//! - [`updown`], [`hotkey`] and [`comboex`]: the up-down control's position
//!   and numbers, the hot key control's rules and text (D1223), and where a
//!   ComboBoxEx puts an item's image (D1224);
//! - [`richedit`]: an RTF document's text and RichEdit's positions (D1144);
//! - [`mdi`]: where an MDI client puts its children and what its window menu
//!   calls them, and [`caption`]: the title bar of a child window; [`popup`]: where a pop-up
//!   window goes; [`proximity`]: how well a touch meets a control (D1314).

#![no_std]

pub mod animate;
pub mod boxtext;
pub mod caption;
pub mod comboex;
pub mod dialog;
pub mod dirlist;
pub mod dwm;
pub mod edit;
pub mod edittext;
pub mod hotkey;
pub mod icons;
pub mod imagelist;
pub mod listbox;
pub mod listview;
pub mod mdi;
pub mod pointers;
pub mod popup;
pub mod progress;
pub mod proximity;
pub mod rebar;
pub mod richedit;
pub mod scroll;
pub mod status;
pub mod tabbed;
pub mod tabs;
pub mod theme;
pub mod toolbar;
pub mod tooltip;
pub mod trackbar;
pub mod treeview;
pub mod updown;

#[cfg(test)]
mod tests;
