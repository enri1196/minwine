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
use nt_types::abi::{NmHdr, OfNotifyW, OpenFileNameW};

use crate::file::{self, Event, Host, Outcome};
use crate::imports as k;
use crate::ptr::{self, GuestPtr};
use crate::text::{self, W};
use crate::tpl::{self, Tpl};
use nt_types::Ptr;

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

/// The longest filter block or initial name read (units; inferred bound).
const MAX_READ: usize = 1 << 16;

/// One flat call: the program's structure and how to read and write it,
/// on the calling function's stack for the dialog's life.
pub struct Call {
    pub ofn: u64,
    pub ansi: bool,
    pub hook: u64,
    /// The caller's default extension (for `OFN_EXTENSIONDIFFERENT`).
    pub def_ext: Option<W>,
    /// The hook's child dialog.
    pub child: Cell<u64>,
}

fn call_of<'a>(call: u64) -> &'a Call {
    ptr::leaked::<Call>(call)
}

pub fn is_ansi(call: u64) -> bool {
    call_of(call).ansi
}

type Ofn = GuestPtr<OpenFileNameW>;

/// `BOOL GetOpenFileNameW(LPOPENFILENAMEW)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetOpenFileNameW(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    run(p, false, false)
}

/// `BOOL GetSaveFileNameW(LPOPENFILENAMEW)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetSaveFileNameW(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    run(p, true, false)
}

/// `BOOL GetOpenFileNameA(LPOPENFILENAMEA)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetOpenFileNameA(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    run(p, false, true)
}

/// `BOOL GetSaveFileNameA(LPOPENFILENAMEA)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetSaveFileNameA(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    run(p, true, true)
}

fn fail(e: u32) -> u32 {
    crate::set_error(e);
    0
}

/// A string member, W or A.
fn string(p: u64, ansi: bool) -> W {
    if ansi { text::read_a(p) } else { text::read(p) }
}

/// A filter block, W or A, as UTF-16 with its NULs.
fn block(p: u64, ansi: bool) -> W {
    if p == 0 {
        return text::new();
    }
    if !ansi {
        return text::read_block(p, MAX_READ);
    }
    // The bytes up to the double NUL (an empty first string ends it).
    let mut n = 0usize;
    let mut prev_nul = false;
    while n < MAX_READ {
        let b = GuestPtr::<u8>::new(p).add(n).read();
        n += 1;
        if b == 0 {
            if prev_nul || n == 1 {
                break;
            }
            prev_nul = true;
        } else {
            prev_nul = false;
        }
    }
    text::from_a(p, n)
}

fn run(p: u64, save: bool, ansi: bool) -> u32 {
    if p == 0 {
        return fail(err::CDERR_INITIALIZATION);
    }
    let o = Ofn::new(p);
    let size = field!(o, OpenFileNameW.struct_size).read();
    if size != SIZE && size != SIZE_400 {
        return fail(err::CDERR_STRUCTSIZE);
    }
    let flags = field!(o, OpenFileNameW.flags).read();
    let (buf, max) = (field!(o, OpenFileNameW.file).read(), field!(o, OpenFileNameW.max_file).read() as usize);
    // A NULL lpstrFile still shows the dialog (D756, observed: Cancel
    // gives FALSE and no error); a buffer of no units is refused
    // (inferred).
    if buf != 0 && max == 0 {
        return fail(err::CDERR_INITIALIZATION);
    }
    if flags & (OFN_ENABLETEMPLATE | OFN_ENABLETEMPLATEHANDLE) != 0 {
        crate::not_built(0x1, b"GetOpenFileName/GetSaveFileName: OFN_ENABLETEMPLATE(HANDLE)");
        return fail(err::CDERR_INITIALIZATION);
    }
    let hook = if flags & OFN_ENABLEHOOK != 0 { field!(o, OpenFileNameW.hook).read() } else { 0 };
    if hook != 0 && flags & OFN_EXPLORER == 0 {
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
    let initial = if buf == 0 {
        text::new()
    } else if ansi {
        let n = (0..max).find(|&i| GuestPtr::<u8>::new(nt_types::wide(buf)).add(i).read() == 0).unwrap_or(max);
        text::from_a(nt_types::wide(buf), n)
    } else {
        text::read_max(nt_types::wide(buf), max)
    };
    if name::has_invalid(&initial) {
        return fail(err::FNERR_INVALIDFILENAME);
    }
    let mut spec = file::Spec::new(save);
    spec.owner = nt_types::wide(field!(o, OpenFileNameW.owner).read());
    spec.title = string(nt_types::wide(field!(o, OpenFileNameW.title).read()), ansi);
    let blk = block(nt_types::wide(field!(o, OpenFileNameW.filter).read()), ansi);
    for (d, pat) in filter::Filters::new(&blk).iter() {
        spec.filters.push((text::of(d), text::of(pat)));
    }
    let index = field!(o, OpenFileNameW.filter_index).read() as usize;
    spec.filter = index.saturating_sub(1).min(spec.filters.len().saturating_sub(1));
    let dir = string(nt_types::wide(field!(o, OpenFileNameW.initial_dir).read()), ansi);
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
    let def = field!(o, OpenFileNameW.def_ext).read();
    let def_ext = (def != 0).then(|| {
        let e = string(nt_types::wide(def), ansi);
        e.strip_prefix(&[u16::from(b'.')]).map_or(e.clone(), text::of)
    });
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
    let call = Call { ofn: p, ansi, hook: nt_types::wide(hook), def_ext, child: Cell::new(0) };
    spec.host = Host::Ofn(&call as *const Call as u64);
    let ended = file::run(spec);
    if ended.failed {
        return fail(err::CDERR_DIALOGFAILURE);
    }
    let Some(outcome) = ended.outcome else {
        return fail(0);
    };
    if let Err(e) = write_back(&call, &outcome) {
        // Too small a buffer: TRUE, with FNERR_BUFFERTOOSMALL and the size
        // needed in the buffer (D756, observed for one file).
        crate::set_error(e);
        return 1;
    }
    // The open dialog always moves the current directory (Learn:
    // OFN_NOCHANGEDIR is ineffective for it); a save unless told not to.
    if !save || flags & OFN_NOCHANGEDIR == 0 {
        let z = text::z(&outcome.folder);
        k::SetCurrentDirectoryW(text::addr(&z));
    }
    crate::set_error(0);
    1
}

/// Write the choice into the program's structure: `lpstrFile` (a path, or
/// the folder and names of a multiple selection), the offsets,
/// `lpstrFileTitle`, `nFilterIndex` and the flags. `FNERR_BUFFERTOOSMALL`
/// (with the size needed in the buffer's first two bytes) when it does
/// not fit.
///
/// A NULL `lpstrFile` gets nothing, the other members are written
/// (inferred, D756: the least harm, the case observes OK's answer).
fn write_back(call: &Call, out: &Outcome) -> Result<(), u32> {
    let o = Ofn::new(call.ofn);
    let (buf, max) = (field!(o, OpenFileNameW.file).read(), field!(o, OpenFileNameW.max_file).read() as usize);
    let multi = out.paths.len() > 1;
    // Under OFN_ALLOWMULTISELECT the result ends with two NULs, one file
    // chosen too: programs that parse a multiple selection read the unit
    // after the first NUL (inferred; the case observes it).
    let double_nul = field!(o, OpenFileNameW.flags).read() & OFN_ALLOWMULTISELECT != 0;
    // The units to write, NULs included.
    let mut units = text::new();
    let (mut file_off, mut ext_off);
    if multi {
        units.extend_from_slice(&out.folder);
        units.push(0);
        for p in out.paths.iter() {
            units.extend_from_slice(name::file_name(p));
            units.push(0);
        }
        units.push(0);
        file_off = result::multi_offset(&out.folder);
        ext_off = 0;
    } else {
        let p = &out.paths[0];
        units.extend_from_slice(p);
        units.push(0);
        if double_nul {
            units.push(0);
        }
        (file_off, ext_off) = result::offsets(p);
    }
    let bytes = call.ansi.then(|| text::to_a(&units));
    let needed = bytes.as_ref().map_or(units.len(), |b| b.len());
    if buf == 0 {
        // Nothing to write the names into.
    } else if let Some(n) = result::too_small(needed, max) {
        if max >= 1 {
            if call.ansi && max < 2 {
                ptr::write_u8(nt_types::wide(buf), n as u8);
            } else {
                ptr::write_u16(nt_types::wide(buf), n);
            }
        }
        return Err(err::FNERR_BUFFERTOOSMALL);
    }
    match &bytes {
        Some(b) => {
            if buf != 0 {
                ptr::write_bytes(GuestPtr::new(nt_types::wide(buf)), b);
            }
            // The offsets in bytes: the lengths of the prefixes.
            let count = |u: &[u16]| text::to_a(u).len() as u16;
            if multi {
                file_off = count(&units[..usize::from(file_off)]);
            } else {
                let p = &out.paths[0];
                let ext = ext_off;
                file_off = count(&p[..usize::from(file_off)]);
                ext_off = if ext == 0 { 0 } else { count(&p[..usize::from(ext)]) };
            }
        }
        None if buf == 0 => {}
        None => {
            let s = ptr::GuestSlice::<u16>::new(GuestPtr::new(nt_types::wide(buf)), units.len());
            for (i, &c) in units.iter().enumerate() {
                s.set(i, c);
            }
        }
    }
    field!(o, OpenFileNameW.file_offset).write(file_off);
    field!(o, OpenFileNameW.file_extension).write(ext_off);
    let title = field!(o, OpenFileNameW.file_title).read();
    let title_max = field!(o, OpenFileNameW.max_file_title).read() as usize;
    if title != 0 && !multi {
        let n = name::file_name(&out.paths[0]);
        if call.ansi {
            let _ = text::write_a(nt_types::wide(title), title_max, n);
        } else {
            let _ = text::write(nt_types::wide(title), title_max, n);
        }
    }
    field!(o, OpenFileNameW.filter_index).write(out.filter as u32 + 1);
    let mut flags = field!(o, OpenFileNameW.flags).read() & !(OFN_READONLY | OFN_EXTENSIONDIFFERENT);
    if out.readonly {
        flags |= OFN_READONLY;
    }
    if let Some(def) = &call.def_ext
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

// ------------------------------------------------------------ the hook

/// Make the Explorer-style hook's child dialog in file dialog `h` (D753
/// §3): an empty template whose procedure is the program's hook, which
/// gets `WM_INITDIALOG` with the `OPENFILENAME`. 0 without a hook.
pub fn make_hook(call: u64, h: u64) -> u64 {
    let c = call_of(call);
    if c.hook == 0 {
        return 0;
    }
    let t = Tpl::new(tpl::CHILD_DIALOG, 0, 0, &[]);
    let child = k::CreateDialogIndirectParamW(0, t.addr(), h, c.hook, c.ofn);
    c.child.set(child);
    child
}

/// Send `code` to the hook as `WM_NOTIFY` with an `OFNOTIFY`; its
/// `DWLP_MSGRESULT`.
fn cdn(c: &Call, h: u64, code: u32) -> u64 {
    let child = c.child.get();
    if child == 0 {
        return 0;
    }
    let mut n = OfNotifyW {
        hdr: NmHdr { hwnd_from: nt_types::narrow(h), id_from: 0, code, _pad0: Default::default() },
        ofn: nt_types::narrow(c.ofn),
        file: 0,
    };
    let np = GuestPtr::of(&mut n);
    k::SetWindowLongPtrW(child, file::DWLP_MSGRESULT, 0);
    let r = k::SendMessageW(child, file::WM_NOTIFY, 0, np.addr());
    let m = k::GetWindowLongPtrW(child, file::DWLP_MSGRESULT);
    if m != 0 { m } else { r & u64::from(code == CDN_FILEOK) }
}

/// The engine's event, as the flat call's host.
pub fn notify(call: u64, h: u64, e: Event) -> u32 {
    let c = call_of(call);
    match e {
        Event::InitDone => {
            cdn(c, h, CDN_INITDONE);
            0
        }
        Event::FolderChange => {
            cdn(c, h, CDN_FOLDERCHANGE);
            0
        }
        Event::SelChange => {
            cdn(c, h, CDN_SELCHANGE);
            0
        }
        Event::TypeChange(i) => {
            field!(Ofn::new(c.ofn), OpenFileNameW.filter_index).write(i as u32 + 1);
            cdn(c, h, CDN_TYPECHANGE);
            0
        }
        Event::FileOk(o) => {
            if c.child.get() == 0 {
                return 0;
            }
            // Learn: lpstrFile holds the choice when CDN_FILEOK arrives.
            let _ = write_back(c, o);
            u32::from(cdn(c, h, CDN_FILEOK) != 0)
        }
        Event::Help => {
            cdn(c, h, CDN_HELP);
            let owner = field!(Ofn::new(c.ofn), OpenFileNameW.owner).read();
            let name = text::z(&text::lit("commdlg_help"));
            let msg = k::RegisterWindowMessageW(text::addr(&name));
            if owner != 0 && msg != 0 {
                k::SendMessageW(nt_types::wide(owner), msg, h, c.ofn);
            }
            0
        }
        _ => 0,
    }
}
