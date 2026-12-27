//! `GetOpenFileNameA/W` and `GetSaveFileNameA/W` (D753 §3): the program's
//! `OPENFILENAME` read into a [`file::Spec`], the dialog run, the choice
//! written back; the Explorer-style hook as a child dialog that gets the
//! `CDN_*` notifications and sends the `CDM_*` messages.
//!
//! The A structure has the W one's layout, its strings ANSI: they are
//! converted through the ANSI code page both ways, and its offsets count
//! bytes.

use core::cell::Cell;

use commdlg::{err, filter, name, result};
use guest_common::field;
use guest_common::message::{LParam, WParam};
use nt_types::abi::{NmHdr, OfNotifyW, OpenFileNameW};

use crate::file::{self, Event, Host, Outcome};
use crate::handle::{HModule, Hwnd};
use crate::imports as k;
use crate::modal::{DlgProc, WM_NOTIFY};
use crate::ptr::{self, GuestPtr};
use crate::text::{self, Text, W};
use crate::tpl::{self, Tpl};
use crate::window::Dialog;

// OFN_* (commdlg.h).
const OFN_READONLY: u32 = 0x1;
const OFN_OVERWRITEPROMPT: u32 = 0x2;
const OFN_HIDEREADONLY: u32 = 0x4;
const OFN_NOCHANGEDIR: u32 = 0x8;
const OFN_SHOWHELP: u32 = 0x10;
const OFN_ENABLEHOOK: u32 = 0x20;
const OFN_ENABLETEMPLATE: u32 = 0x40;
const OFN_ENABLETEMPLATEHANDLE: u32 = 0x80;
const OFN_NOVALIDATE: u32 = 0x100;
const OFN_ALLOWMULTISELECT: u32 = 0x200;
const OFN_EXTENSIONDIFFERENT: u32 = 0x400;
const OFN_PATHMUSTEXIST: u32 = 0x800;
const OFN_FILEMUSTEXIST: u32 = 0x1000;
const OFN_CREATEPROMPT: u32 = 0x2000;
const OFN_EXPLORER: u32 = 0x8_0000;
const OFN_ENABLESIZING: u32 = 0x80_0000;
const OFN_FORCESHOWHIDDEN: u32 = 0x1000_0000;

/// `sizeof(OPENFILENAMEW)` and `OPENFILENAME_SIZE_VERSION_400W`.
const SIZE: u32 = core::mem::size_of::<OpenFileNameW>() as u32;
const SIZE_400: u32 = 136;

// CDN_* (CDN_FIRST is -601) and CDM_* (WM_USER + 100 on).
const CDN_INITDONE: u32 = (-601i32) as u32;
const CDN_SELCHANGE: u32 = (-602i32) as u32;
const CDN_FOLDERCHANGE: u32 = (-603i32) as u32;
const CDN_HELP: u32 = (-605i32) as u32;
const CDN_FILEOK: u32 = (-606i32) as u32;
const CDN_TYPECHANGE: u32 = (-607i32) as u32;
pub const CDM_FIRST: u32 = 0x464;
pub const CDM_LAST: u32 = 0x4C8;
pub const CDM_GETSPEC: u32 = 0x464;
pub const CDM_GETFILEPATH: u32 = 0x465;
pub const CDM_GETFOLDERPATH: u32 = 0x466;
pub const CDM_GETFOLDERIDLIST: u32 = 0x467;
pub const CDM_SETCONTROLTEXT: u32 = 0x468;
pub const CDM_HIDECONTROL: u32 = 0x469;
pub const CDM_SETDEFEXT: u32 = 0x46A;

/// One flat call: the program's structure and how to read and write it,
/// on the calling function's stack for the dialog's life.
pub struct Call {
    ofn: GuestPtr<OpenFileNameW>,
    pub ansi: bool,
    hook: Option<DlgProc>,
    /// The caller's default extension (for `OFN_EXTENSIONDIFFERENT`).
    def_ext: Option<W>,
    /// The hook's child dialog.
    child: Cell<Hwnd>,
}

/// `BOOL GetOpenFileNameW(LPOPENFILENAMEW)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetOpenFileNameW(ofn: GuestPtr<OpenFileNameW>) -> u32 {
    run(ofn, false, false)
}

/// `BOOL GetSaveFileNameW(LPOPENFILENAMEW)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetSaveFileNameW(ofn: GuestPtr<OpenFileNameW>) -> u32 {
    run(ofn, true, false)
}

/// `BOOL GetOpenFileNameA(LPOPENFILENAMEA)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetOpenFileNameA(ofn: GuestPtr<OpenFileNameW>) -> u32 {
    run(ofn, false, true)
}

/// `BOOL GetSaveFileNameA(LPOPENFILENAMEA)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetSaveFileNameA(ofn: GuestPtr<OpenFileNameW>) -> u32 {
    run(ofn, true, true)
}

fn fail(e: u32) -> u32 {
    crate::set_error(e);
    0
}

fn run(o: GuestPtr<OpenFileNameW>, save: bool, ansi: bool) -> u32 {
    if o.is_null() {
        return fail(err::CDERR_INITIALIZATION);
    }
    let size = field!(o, OpenFileNameW.struct_size).read();
    if size != SIZE && size != SIZE_400 {
        return fail(err::CDERR_STRUCTSIZE);
    }
    let flags = field!(o, OpenFileNameW.flags).read();
    let buf = Text::new(field!(o, OpenFileNameW.file).read(), ansi);
    let max = field!(o, OpenFileNameW.max_file).read() as usize;
    // A NULL lpstrFile still shows the dialog (D756, observed: Cancel
    // gives FALSE and no error); a buffer of no units is refused
    // (inferred).
    if !buf.is_null() && max == 0 {
        return fail(err::CDERR_INITIALIZATION);
    }
    if flags & (OFN_ENABLETEMPLATE | OFN_ENABLETEMPLATEHANDLE) != 0 {
        crate::not_built(0x1, b"GetOpenFileName/GetSaveFileName: OFN_ENABLETEMPLATE(HANDLE)");
        return fail(err::CDERR_INITIALIZATION);
    }
    let hook = if flags & OFN_ENABLEHOOK != 0 { DlgProc::given(field!(o, OpenFileNameW.hook).read()) } else { None };
    if hook.is_some() && flags & OFN_EXPLORER == 0 {
        crate::not_built(0x2, b"GetOpenFileName/GetSaveFileName: an old-style hook (no OFN_EXPLORER)");
        return fail(err::CDERR_INITIALIZATION);
    }
    if flags & OFN_ENABLESIZING != 0 {
        crate::not_built(0x4, b"GetOpenFileName/GetSaveFileName: OFN_ENABLESIZING (the dialog keeps its size)");
    }
    if flags & OFN_ALLOWMULTISELECT != 0 && flags & OFN_EXPLORER == 0 {
        crate::not_built(0x8, b"GetOpenFileName: the old-style multiple selection (one file is chosen)");
    }
    // Windows left lpstrCustomFilter as passed when a listed type was
    // chosen (D756, observed); minwine does not offer it as a type.
    if field!(o, OpenFileNameW.custom_filter).read() != 0 {
        crate::not_built(0x800, b"GetOpenFileName/GetSaveFileName: lpstrCustomFilter offered as a type");
    }

    // The initial name: a name the buffer holds (with a folder, the folder
    // is where the dialog starts).
    let initial = buf.read_max(max);
    if name::has_invalid(&initial) {
        return fail(err::FNERR_INVALIDFILENAME);
    }
    let mut spec = file::Spec::new(save);
    spec.owner = Hwnd::new(field!(o, OpenFileNameW.owner).read());
    spec.title = Text::new(field!(o, OpenFileNameW.title).read(), ansi).read();
    let blk = Text::new(field!(o, OpenFileNameW.filter).read(), ansi).read_block();
    for (d, pat) in filter::Filters::new(&blk).iter() {
        spec.filters.push((text::of(d), text::of(pat)));
    }
    let index = field!(o, OpenFileNameW.filter_index).read() as usize;
    spec.filter = index.saturating_sub(1).min(spec.filters.len().saturating_sub(1));
    let dir = Text::new(field!(o, OpenFileNameW.initial_dir).read(), ansi).read();
    let has_folder = initial.iter().any(|&c| c == u16::from(b'\\') || c == u16::from(b'/'));
    if has_folder && name::root_len(&initial) > 0 {
        spec.folder = text::of(name::parent(&initial));
        spec.name = text::of(name::file_name(&initial));
    } else {
        spec.name = initial;
    }
    if !dir.is_empty() && (spec.folder.is_empty() || !file::is_dir(&spec.folder)) {
        let mut d = text::new();
        let cur = file::current_dir();
        if name::resolve(&cur, &dir, &mut file::Push(&mut d)) {
            spec.folder = d;
        }
    }
    if !spec.folder.is_empty() && !file::is_dir(&spec.folder) {
        spec.folder.clear();
    }
    let def = Text::new(field!(o, OpenFileNameW.def_ext).read(), ansi);
    let def_ext = (!def.is_null()).then(|| file::undotted(def.read()));
    spec.def_ext = def_ext.clone();
    let map = [
        (OFN_ALLOWMULTISELECT | OFN_EXPLORER, file::MULTI),
        (OFN_FILEMUSTEXIST, file::FILE_MUST_EXIST | file::PATH_MUST_EXIST),
        (OFN_PATHMUSTEXIST, file::PATH_MUST_EXIST),
        (OFN_OVERWRITEPROMPT, file::OVERWRITE_PROMPT),
        (OFN_CREATEPROMPT, file::CREATE_PROMPT),
        (OFN_NOVALIDATE, file::NO_VALIDATE),
        (OFN_FORCESHOWHIDDEN, file::SHOW_HIDDEN),
        (OFN_HIDEREADONLY, file::HIDE_READONLY),
        (OFN_READONLY, file::READONLY),
        (OFN_SHOWHELP, file::SHOW_HELP),
    ];
    for (f, e) in map {
        if flags & f == f {
            spec.opts |= e;
        }
    }
    let call = Call { ofn: o, ansi, hook, def_ext, child: Cell::new(Hwnd::NULL) };
    let ended = file::run(spec, Host::Ofn(&call));
    if ended.failed {
        return fail(err::CDERR_DIALOGFAILURE);
    }
    let Some(outcome) = ended.outcome else {
        return fail(0);
    };
    if let Err(e) = call.write_back(&outcome) {
        // Too small a buffer: TRUE, with FNERR_BUFFERTOOSMALL and the size
        // needed in the buffer (D756, observed for one file).
        crate::set_error(e);
        return 1;
    }
    // The open dialog always moves the current directory (Learn:
    // OFN_NOCHANGEDIR is ineffective for it); a save unless told not to.
    if !save || flags & OFN_NOCHANGEDIR == 0 {
        k::SetCurrentDirectoryW(text::z(&outcome.folder).ptr());
    }
    crate::set_error(0);
    1
}

impl Call {
    /// Write the choice into the program's structure: `lpstrFile` (a path, or
    /// the folder and names of a multiple selection), the offsets,
    /// `lpstrFileTitle`, `nFilterIndex` and the flags. `FNERR_BUFFERTOOSMALL`
    /// (with the size needed in the buffer's first two bytes) when it does
    /// not fit.
    ///
    /// A NULL `lpstrFile` gets nothing, the other members are written
    /// (inferred, D756: the least harm, the case observes OK's answer).
    fn write_back(&self, out: &Outcome) -> Result<(), u32> {
        let o = self.ofn;
        let buf = Text::new(field!(o, OpenFileNameW.file).read(), self.ansi);
        let max = field!(o, OpenFileNameW.max_file).read() as usize;
        let multi = out.paths.len() > 1;
        // Under OFN_ALLOWMULTISELECT the result ends with two NULs, one file
        // chosen too: programs that parse a multiple selection read the unit
        // after the first NUL (inferred; the case observes it).
        let double_nul = field!(o, OpenFileNameW.flags).read() & OFN_ALLOWMULTISELECT != 0;
        // The units to write, NULs included.
        let mut units = text::new();
        let (file_off, ext_off);
        if multi {
            units.extend_from_slice(&out.folder);
            units.push(0);
            for p in out.paths.iter() {
                units.extend_from_slice(name::file_name(p));
                units.push(0);
            }
            units.push(0);
            (file_off, ext_off) = (result::multi_offset(&out.folder), 0);
        } else {
            let p = &out.paths[0];
            units.extend_from_slice(p);
            units.push(0);
            if double_nul {
                units.push(0);
            }
            (file_off, ext_off) = result::offsets(p);
        }
        // The length of the first `n` units as the program counts it: in bytes
        // in the A structure.
        let count = |n: u16| if self.ansi { text::to_a(&units[..usize::from(n)]).len() as u16 } else { n };
        if !buf.is_null() {
            self.write_file(buf, max, &units)?;
        }
        field!(o, OpenFileNameW.file_offset).write(count(file_off));
        field!(o, OpenFileNameW.file_extension).write(count(ext_off));
        let title = Text::new(field!(o, OpenFileNameW.file_title).read(), self.ansi);
        let title_max = field!(o, OpenFileNameW.max_file_title).read() as usize;
        if !title.is_null() && !multi {
            let _ = title.write(title_max, name::file_name(&out.paths[0]));
        }
        field!(o, OpenFileNameW.filter_index).write(out.filter as u32 + 1);
        let mut flags = field!(o, OpenFileNameW.flags).read() & !(OFN_READONLY | OFN_EXTENSIONDIFFERENT);
        if out.readonly {
            flags |= OFN_READONLY;
        }
        if let Some(def) = &self.def_ext
            && !multi
        {
            let ext = name::extension(&out.paths[0]).unwrap_or(&[]);
            if !commdlg::eq_fold(ext, def) {
                flags |= OFN_EXTENSIONDIFFERENT;
            }
        }
        field!(o, OpenFileNameW.flags).write(flags);
        Ok(())
    }

    /// Write `units`, whose NULs are its own, into the `max` units (or bytes)
    /// of `lpstrFile`, or the size needed if they do not fit.
    fn write_file(&self, buf: Text, max: usize, units: &[u16]) -> Result<(), u32> {
        let check = |needed: usize, small: &dyn Fn(u16)| match result::too_small(needed, max) {
            None => Ok(()),
            Some(n) => {
                if max >= 1 {
                    small(n);
                }
                Err(err::FNERR_BUFFERTOOSMALL)
            }
        };
        match buf {
            Text::W(p) => {
                check(units.len(), &|n| p.write(n))?;
                text::write_units(p, units);
            }
            Text::A(p) => {
                let bytes = text::to_a(units);
                check(bytes.len(), &|n| if max < 2 { p.write(n as u8) } else { p.cast::<u16>().write(n) })?;
                ptr::write_bytes(p, &bytes);
            }
        }
        Ok(())
    }

    // -------------------------------------------------------- the hook

    /// Make the Explorer-style hook's child dialog in file dialog `parent`
    /// (D753 §3): an empty template whose procedure is the program's hook,
    /// which gets `WM_INITDIALOG` with the `OPENFILENAME`. Nothing without a
    /// hook.
    pub fn make_hook(&self, parent: Dialog) {
        let Some(hook) = self.hook else { return };
        let t = Tpl::new(tpl::CHILD_DIALOG, 0, 0, &[]);
        let ofn = LParam::at(self.ofn);
        self.child.set(k::CreateDialogIndirectParamW(HModule::NULL, t.ptr(), parent.hwnd(), hook, ofn));
    }

    /// Send `code` to the hook as `WM_NOTIFY` with an `OFNOTIFY`; whether it
    /// answered `CDN_FILEOK` with a refusal, or any of them with a
    /// `DWLP_MSGRESULT`.
    fn cdn(&self, dialog: Dialog, code: u32) -> bool {
        let child = self.child.get();
        if child.is_null() {
            return false;
        }
        let from = dialog.hwnd().raw();
        let mut n = OfNotifyW {
            hdr: NmHdr { hwnd_from: from, id_from: 0, code, _pad0: Default::default() },
            ofn: self.ofn.arg(),
            file: 0,
        };
        k::SetWindowLongPtrW(child, file::DWLP_MSGRESULT, 0);
        let r = k::SendMessageW(child, WM_NOTIFY, WParam::ZERO, LParam::at(GuestPtr::of(&mut n)));
        k::GetWindowLongPtrW(child, file::DWLP_MSGRESULT) != 0 || (code == CDN_FILEOK && r & 1 != 0)
    }

    /// The engine's event, as the flat call's host.
    pub fn notify(&self, dialog: Dialog, e: Event) -> u32 {
        match e {
            Event::InitDone => {
                self.cdn(dialog, CDN_INITDONE);
            }
            Event::FolderChange => {
                self.cdn(dialog, CDN_FOLDERCHANGE);
            }
            Event::SelChange => {
                self.cdn(dialog, CDN_SELCHANGE);
            }
            Event::TypeChange(i) => {
                field!(self.ofn, OpenFileNameW.filter_index).write(i as u32 + 1);
                self.cdn(dialog, CDN_TYPECHANGE);
            }
            Event::FileOk(o) => {
                if self.child.get().is_null() {
                    return 0;
                }
                // Learn: lpstrFile holds the choice when CDN_FILEOK arrives.
                let _ = self.write_back(o);
                return u32::from(self.cdn(dialog, CDN_FILEOK));
            }
            Event::Help => {
                self.cdn(dialog, CDN_HELP);
                let owner = Hwnd::new(field!(self.ofn, OpenFileNameW.owner).read());
                dialog.ask_help(owner, LParam::at(self.ofn));
            }
            _ => {}
        }
        0
    }
}
