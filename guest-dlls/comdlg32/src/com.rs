//! `CLSID_FileOpenDialog` and `CLSID_FileSaveDialog` (D753 §4): one object
//! with `IFileOpenDialog` or `IFileSaveDialog` (and the `IFileDialog`,
//! `IModalWindow` and `IUnknown` they derive from) at its address,
//! `IFileDialogCustomize` 8 bytes on and `IOleWindow` 16 bytes on, over
//! the [`file`] engine; the class factory; and the shell items and item
//! arrays comdlg32 hands out for the choice.
//!
//! The objects, items, item arrays and enumerators are owned by
//! `handles::Table`s (D682 item 6); a method finds its object there (a
//! stale `this` finds nothing) and reaches a dialog's state through a `RefCell`,
//! borrowed for steps that call neither the program nor user32. The
//! dialog's items are comdlg32's own `IShellItem`s of a path, which a
//! save's new file needs: it does not exist yet, and shell32's items are
//! of what exists (D753 §5).

use alloc::boxed::Box;
use core::cell::{Cell, RefCell};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use commdlg::{eq_fold, name};
use guest_common::field;
use guest_common::handles::Table;
use nt_types::abi::{
    ComdlgFilterSpec, Guid, IClassFactoryVtbl, IEnumShellItemsVtbl, IFileDialogControlEventsVtbl,
    IFileDialogCustomizeVtbl, IFileDialogEventsVtbl, IFileOpenDialogVtbl, IFileSaveDialogVtbl, IOleWindowVtbl,
    IShellItemArrayVtbl, IShellItemVtbl, IUnknownVtbl, Plain,
};

use crate::file::{self, CDCS_ENABLED, CDCS_VISIBLE, Custom, Event, Host, Item, Kind, List, Outcome, Spec};
use crate::imports::{self as k, CoTaskBlock, ProcessHeap};
use crate::ptr::{self, GuestPtr, call2, call3, call4, vtbl, write_ptr, write_u32};
use crate::text::{self, W};
use nt_types::{Ptr, SPtr};

// HRESULTs.
const S_OK: u32 = 0;
const S_FALSE: u32 = 1;
const E_NOTIMPL: u32 = 0x8000_4001;
const E_NOINTERFACE: u32 = 0x8000_4002;
const E_POINTER: u32 = 0x8000_4003;
const E_FAIL: u32 = 0x8000_4005;
const E_UNEXPECTED: u32 = 0x8000_FFFF;
const E_INVALIDARG: u32 = 0x8007_0057;
const E_OUTOFMEMORY: u32 = 0x8007_000E;
const CLASS_E_NOAGGREGATION: u32 = 0x8004_0110;
const CLASS_E_CLASSNOTAVAILABLE: u32 = 0x8004_0111;
const MK_E_NOOBJECT: u32 = 0x8004_01E5;
/// `HRESULT_FROM_WIN32(ERROR_CANCELLED)`: `Show` when the user cancels.
const CANCELLED: u32 = 0x8007_04C7;

const fn guid(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> Guid {
    Guid { data1, data2, data3, data4 }
}

const OLE: [u8; 8] = [0xC0, 0, 0, 0, 0, 0, 0, 0x46];
const IID_IUNKNOWN: Guid = guid(0, 0, 0, OLE);
const IID_ICLASSFACTORY: Guid = guid(1, 0, 0, OLE);
const IID_IOLEWINDOW: Guid = guid(0x114, 0, 0, OLE);
const IID_IMODALWINDOW: Guid = guid(0xB4DB_1657, 0x70D7, 0x485E, [0x8E, 0x3E, 0x6F, 0xCB, 0x5A, 0x5C, 0x18, 0x02]);
const IID_IFILEDIALOG: Guid = guid(0x42F8_5136, 0xDB7E, 0x439C, [0x85, 0xF1, 0xE4, 0x07, 0x5D, 0x13, 0x5F, 0xC8]);
const IID_IFILEOPENDIALOG: Guid = guid(0xD57C_7288, 0xD4AD, 0x4768, [0xBE, 0x02, 0x9D, 0x96, 0x95, 0x32, 0xD9, 0x60]);
const IID_IFILESAVEDIALOG: Guid = guid(0x84BC_CD23, 0x5FDE, 0x4CDB, [0xAE, 0xA4, 0xAF, 0x64, 0xB8, 0x3D, 0x78, 0xAB]);
const IID_IFILEDIALOGCUSTOMIZE: Guid =
    guid(0xE6FD_D21A, 0x163F, 0x4975, [0x9C, 0x8C, 0xA6, 0x9F, 0x1B, 0xA3, 0x70, 0x34]);
const IID_IFILEDIALOGCONTROLEVENTS: Guid =
    guid(0x3611_6642, 0xD713, 0x4B97, [0x9B, 0x83, 0x74, 0x84, 0xA9, 0xD0, 0x04, 0x33]);
const IID_ISHELLITEM: Guid = guid(0x4382_6D1E, 0xE718, 0x42EE, [0xBC, 0x55, 0xA1, 0xE2, 0x61, 0xC3, 0x7B, 0xFE]);
const IID_ISHELLITEMARRAY: Guid = guid(0xB63E_A76D, 0x1F85, 0x456F, [0xA1, 0x9C, 0x48, 0x15, 0x9E, 0xFA, 0x85, 0x8B]);
const IID_IENUMSHELLITEMS: Guid = guid(0x7062_9033, 0xE363, 0x4A28, [0xA5, 0x67, 0x0D, 0xB7, 0x80, 0x06, 0xE6, 0xD7]);
const CLSID_FILEOPENDIALOG: Guid = guid(0xDC1C_5A9C, 0xE88A, 0x4DDE, [0xA5, 0xA1, 0x60, 0xF8, 0x2A, 0x20, 0xAE, 0xF7]);
const CLSID_FILESAVEDIALOG: Guid = guid(0xC0B4_E2F3, 0xBA21, 0x4773, [0x8D, 0xBA, 0x33, 0x5E, 0xC9, 0x46, 0xEB, 0x8B]);

// FOS_* (shobjidl.h).
const FOS_OVERWRITEPROMPT: u32 = 0x2;
const FOS_STRICTFILETYPES: u32 = 0x4;
const FOS_NOCHANGEDIR: u32 = 0x8;
const FOS_PICKFOLDERS: u32 = 0x20;
const FOS_FORCEFILESYSTEM: u32 = 0x40;
const FOS_NOVALIDATE: u32 = 0x100;
const FOS_ALLOWMULTISELECT: u32 = 0x200;
const FOS_PATHMUSTEXIST: u32 = 0x800;
const FOS_FILEMUSTEXIST: u32 = 0x1000;
const FOS_CREATEPROMPT: u32 = 0x2000;
const FOS_NOREADONLYRETURN: u32 = 0x8000;
const FOS_FORCESHOWHIDDEN: u32 = 0x1000_0000;

// SIGDN_* and SFGAO_*.
const SIGDN_FILESYSPATH: u32 = 0x8005_8000;
const SIGDN_DESKTOPABSOLUTEPARSING: u32 = 0x8002_8000;
const SIGDN_DESKTOPABSOLUTEEDITING: u32 = 0x8004_C000;
const SIGDN_URL: u32 = 0x8006_8000;
const SFGAO_FILESYSTEM: u32 = 0x4000_0000;
const SFGAO_FOLDER: u32 = 0x2000_0000;
const SFGAO_FILESYSANCESTOR: u32 = 0x1000_0000;
const SFGAO_READONLY: u32 = 0x0004_0000;

/// A method's address, for a vtable.
macro_rules! f {
    ($f:expr) => {
        $f as *const () as nt_types::Ptr
    };
}

fn read_guid(p: u64) -> Option<Guid> {
    (p != 0).then(|| GuestPtr::<Guid>::new(p).read())
}

/// A vtable on the process heap for the rest of the process, made once.
fn vtable<V: Plain>(slot: &AtomicU64, make: impl FnOnce() -> V) -> u64 {
    let v = slot.load(Ordering::Acquire);
    if v != 0 {
        return v;
    }
    let b = Box::new_in(make(), ProcessHeap::new());
    let a = Box::leak(b) as *mut V as u64;
    match slot.compare_exchange(0, a, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => a,
        // Another thread made one first; this copy stays (a few bytes,
        // once).
        Err(other) => other,
    }
}

/// `DllCanUnloadNow`: S_FALSE, always (D760: Windows answered S_FALSE
/// with a dialog object alive and after every one was released, observed
/// in runs 5 and 6; that it never answers S_OK is inferred).
pub fn can_unload_now() -> u32 {
    S_FALSE
}

// ------------------------------------------------------------ the class factory

/// A class factory: static, one for each class; its references are not
/// counted (it is never freed).
#[repr(C)]
struct Factory {
    vtbl: AtomicU64,
    save: bool,
}

static OPEN_FACTORY: Factory = Factory { vtbl: AtomicU64::new(0), save: false };
static SAVE_FACTORY: Factory = Factory { vtbl: AtomicU64::new(0), save: true };
static FACTORY_VTBL: AtomicU64 = AtomicU64::new(0);

fn factory_vtbl() -> u64 {
    vtable(&FACTORY_VTBL, || IClassFactoryVtbl {
        unknown: IUnknownVtbl {
            query_interface: f!(cf_query_interface),
            add_ref: f!(cf_add_ref),
            release: f!(cf_release),
        },
        create_instance: f!(cf_create_instance),
        lock_server: f!(cf_lock_server),
    })
}

extern "system" fn cf_query_interface(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    match read_guid(iid) {
        Some(g) if g == IID_IUNKNOWN || g == IID_ICLASSFACTORY => {
            write_ptr(out, this);
            S_OK
        }
        _ => {
            write_ptr(out, 0);
            E_NOINTERFACE
        }
    }
}

extern "system" fn cf_add_ref(_this: Ptr) -> u32 {
    let _this = nt_types::wide(_this);
    2
}

extern "system" fn cf_release(_this: Ptr) -> u32 {
    let _this = nt_types::wide(_this);
    1
}

extern "system" fn cf_create_instance(this: Ptr, outer: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let outer = nt_types::wide(outer);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    write_ptr(out, 0);
    if outer != 0 {
        return CLASS_E_NOAGGREGATION;
    }
    let save = this == &SAVE_FACTORY as *const Factory as u64;
    let Some(obj) = Dialog::create(save) else { return E_OUTOFMEMORY };
    let r = d_query_interface(nt_types::narrow(obj), nt_types::narrow(iid), nt_types::narrow(out));
    d_release(nt_types::narrow(obj));
    r
}

/// Locks change nothing: comdlg32 is never unloaded (D760).
extern "system" fn cf_lock_server(_this: Ptr, _lock: u32) -> u32 {
    let _this = nt_types::wide(_this);
    S_OK
}

/// `DllGetClassObject`: the factory of either class (IClassFactory or
/// IUnknown).
pub fn get_class_object(clsid: u64, iid: u64, out: u64) -> u32 {
    if out == 0 {
        return E_POINTER;
    }
    write_ptr(out, 0);
    let (Some(c), Some(i)) = (read_guid(clsid), read_guid(iid)) else { return E_POINTER };
    let f = if c == CLSID_FILEOPENDIALOG {
        &OPEN_FACTORY
    } else if c == CLSID_FILESAVEDIALOG {
        &SAVE_FACTORY
    } else {
        return CLASS_E_CLASSNOTAVAILABLE;
    };
    if i != IID_IUNKNOWN && i != IID_ICLASSFACTORY {
        return E_NOINTERFACE;
    }
    let v = factory_vtbl();
    if v == 0 {
        return E_OUTOFMEMORY;
    }
    f.vtbl.store(v, Ordering::Release);
    write_ptr(out, f as *const Factory as u64);
    S_OK
}

// ------------------------------------------------------------ the dialog object

/// A file dialog: three vtable pointers (the program's interface
/// pointers point at them), its references and its state.
#[repr(C)]
struct Dialog {
    vt_dialog: u64,
    vt_customize: u64,
    vt_window: u64,
    refs: AtomicU32,
    state: RefCell<State>,
}

/// An event sink `Advise` took: its cookie, its `IFileDialogEvents` and
/// its `IFileDialogControlEvents` (0 when it has none).
#[derive(Clone, Copy, Default)]
struct Sink {
    cookie: u32,
    events: u64,
    controls: u64,
}

const SINKS: usize = 8;

struct State {
    save: bool,
    options: u32,
    title: W,
    ok_label: W,
    name_label: W,
    filters: List<(W, W)>,
    filters_set: bool,
    filter: usize,
    folder: W,
    default_folder: W,
    name: W,
    def_ext: Option<W>,
    sinks: [Sink; SINKS],
    next_cookie: u32,
    custom: List<Custom>,
    next_item: u16,
    places: List<W>,
    /// The dialog while `Show` runs.
    hwnd: u64,
    showing: bool,
    result: Option<Outcome>,
}

static OBJECTS: Table<Box<Dialog, ProcessHeap>, 64> = Table::new();
static OPEN_VTBL: AtomicU64 = AtomicU64::new(0);
static SAVE_VTBL: AtomicU64 = AtomicU64::new(0);
static CUSTOMIZE_VTBL: AtomicU64 = AtomicU64::new(0);
static WINDOW_VTBL: AtomicU64 = AtomicU64::new(0);

/// The interfaces' offsets in the object.
const CUSTOMIZE: u64 = 8;
const WINDOW: u64 = 16;

macro_rules! dialog_vtbl {
    ($v:ident { $($extra:ident: $f:expr),* $(,)? }) => {
        $v {
            unknown: IUnknownVtbl {
                query_interface: f!(d_query_interface),
                add_ref: f!(d_add_ref),
                release: f!(d_release),
            },
            show: f!(d_show),
            set_file_types: f!(d_set_file_types),
            set_file_type_index: f!(d_set_file_type_index),
            get_file_type_index: f!(d_get_file_type_index),
            advise: f!(d_advise),
            unadvise: f!(d_unadvise),
            set_options: f!(d_set_options),
            get_options: f!(d_get_options),
            set_default_folder: f!(d_set_default_folder),
            set_folder: f!(d_set_folder),
            get_folder: f!(d_get_folder),
            get_current_selection: f!(d_get_current_selection),
            set_file_name: f!(d_set_file_name),
            get_file_name: f!(d_get_file_name),
            set_title: f!(d_set_title),
            set_ok_button_label: f!(d_set_ok_button_label),
            set_file_name_label: f!(d_set_file_name_label),
            get_result: f!(d_get_result),
            add_place: f!(d_add_place),
            set_default_extension: f!(d_set_default_extension),
            close: f!(d_close),
            set_client_guid: f!(d_set_client_guid),
            clear_client_data: f!(d_clear_client_data),
            set_filter: f!(d_set_filter),
            $($extra: f!($f)),*
        }
    };
}

impl Dialog {
    /// A new dialog with one reference; its address.
    fn create(save: bool) -> Option<u64> {
        let vt = if save {
            vtable(&SAVE_VTBL, || {
                dialog_vtbl!(IFileSaveDialogVtbl {
                    set_save_as_item: d_set_save_as_item,
                    set_properties: d_set_properties,
                    set_collected_properties: d_set_collected_properties,
                    get_properties: d_get_properties,
                    apply_properties: d_apply_properties,
                })
            })
        } else {
            vtable(&OPEN_VTBL, || {
                dialog_vtbl!(IFileOpenDialogVtbl {
                    get_results: d_get_results,
                    get_selected_items: d_get_selected_items
                })
            })
        };
        let vc = vtable(&CUSTOMIZE_VTBL, customize_vtbl);
        let vw = vtable(&WINDOW_VTBL, || IOleWindowVtbl {
            unknown: IUnknownVtbl {
                query_interface: f!(w_query_interface),
                add_ref: f!(w_add_ref),
                release: f!(w_release),
            },
            get_window: f!(w_get_window),
            context_sensitive_help: f!(w_context_sensitive_help),
        });
        // The defaults are Windows': the open dialog's 0x1808 (D758,
        // observed in run 4), the save dialog's 0x880a (D759, run 5).
        let options = if save {
            FOS_OVERWRITEPROMPT | FOS_NOREADONLYRETURN | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR
        } else {
            FOS_PATHMUSTEXIST | FOS_FILEMUSTEXIST | FOS_NOCHANGEDIR
        };
        let state = State {
            save,
            options,
            title: text::new(),
            ok_label: text::new(),
            name_label: text::new(),
            filters: file::list(),
            filters_set: false,
            filter: 0,
            folder: text::new(),
            default_folder: text::new(),
            name: text::new(),
            def_ext: None,
            sinks: [Sink::default(); SINKS],
            next_cookie: 1,
            custom: file::list(),
            next_item: 0,
            places: file::list(),
            hwnd: 0,
            showing: false,
            result: None,
        };
        let d = Dialog {
            vt_dialog: vt,
            vt_customize: vc,
            vt_window: vw,
            refs: AtomicU32::new(1),
            state: RefCell::new(state),
        };
        let b = Box::new_in(d, ProcessHeap::new());
        OBJECTS.insert(b).ok()
    }
}

/// The object at `obj`, while it is alive.
fn object<'a>(obj: u64) -> Option<&'a Dialog> {
    OBJECTS.contains(obj).then(|| ptr::leaked::<Dialog>(obj))
}

/// Run `f` on the state of the object at `obj`; `E_POINTER` for none.
fn with<R>(obj: u64, f: impl FnOnce(&mut State) -> R) -> Result<R, u32> {
    let d = object(obj).ok_or(E_POINTER)?;
    let mut s = d.state.try_borrow_mut().map_err(|_| E_UNEXPECTED)?;
    Ok(f(&mut s))
}

fn hr(r: Result<u32, u32>) -> u32 {
    r.unwrap_or_else(|e| e)
}

/// The dialog's window while it shows.
fn showing(obj: u64) -> Option<u64> {
    with(obj, |s| (s.showing && s.hwnd != 0).then_some(s.hwnd)).ok().flatten()
}

extern "system" fn d_query_interface(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    write_ptr(out, 0);
    let Some(g) = read_guid(iid) else { return E_POINTER };
    let Ok(save) = with(this, |s| s.save) else { return E_POINTER };
    let at = if g == IID_IUNKNOWN
        || g == IID_IMODALWINDOW
        || g == IID_IFILEDIALOG
        || (g == IID_IFILEOPENDIALOG && !save)
        || (g == IID_IFILESAVEDIALOG && save)
    {
        this
    } else if g == IID_IFILEDIALOGCUSTOMIZE {
        this + CUSTOMIZE
    } else if g == IID_IOLEWINDOW {
        this + WINDOW
    } else {
        return E_NOINTERFACE;
    };
    d_add_ref(nt_types::narrow(this));
    write_ptr(out, at);
    S_OK
}

extern "system" fn d_add_ref(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    match object(this) {
        Some(d) => d.refs.fetch_add(1, Ordering::AcqRel) + 1,
        None => 0,
    }
}

extern "system" fn d_release(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let Some(d) = object(this) else { return 0 };
    let n = d.refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if n == 0 {
        let sinks = d.state.borrow().sinks;
        if let Some(b) = OBJECTS.remove(this) {
            for s in sinks.iter().filter(|s| s.cookie != 0) {
                release(s.events);
                release(s.controls);
            }
            drop(b);
        }
    }
    n
}

/// `IUnknown::Release` on the program's object `o` (none for 0).
fn release(o: u64) {
    if o != 0 {
        ptr::call1(nt_types::wide(field!(vtbl::<IUnknownVtbl>(o), IUnknownVtbl.release).read()), o);
    }
}

fn add_ref(o: u64) {
    if o != 0 {
        ptr::call1(nt_types::wide(field!(vtbl::<IUnknownVtbl>(o), IUnknownVtbl.add_ref).read()), o);
    }
}

/// A string argument; `None` for NULL.
fn arg(p: u64) -> Option<W> {
    (p != 0).then(|| text::read(p))
}

/// A string for the program, in COM task memory.
fn give_string(out: u64, s: &[u16]) -> u32 {
    if out == 0 {
        return E_POINTER;
    }
    match CoTaskBlock::from_units(s.iter().copied()) {
        Some(b) => {
            write_ptr(out, b.into_raw());
            S_OK
        }
        None => {
            write_ptr(out, 0);
            E_OUTOFMEMORY
        }
    }
}

/// The file-system path of the program's (or shell32's, or our) item.
fn item_path(psi: u64) -> Option<W> {
    if psi == 0 {
        return None;
    }
    let mut p = 0u64;
    let f = field!(vtbl::<IShellItemVtbl>(psi), IShellItemVtbl.get_display_name).read();
    if call3(nt_types::wide(f), psi, u64::from(SIGDN_FILESYSPATH), ptr::addr_of(&mut p)) as u32 != S_OK || p == 0 {
        return None;
    }
    let w = text::read(p);
    drop(CoTaskBlock::from_raw(p));
    Some(w)
}

/// Give the program an item of `path` (comdlg32's own) at `out`.
fn give_item(out: u64, path: &[u16]) -> u32 {
    if out == 0 {
        return E_POINTER;
    }
    match new_item(path) {
        Some(i) => {
            write_ptr(out, i);
            S_OK
        }
        None => {
            write_ptr(out, 0);
            E_OUTOFMEMORY
        }
    }
}

// ---- IModalWindow and IFileDialog

/// `HRESULT Show(HWND hwndOwner)`.
extern "system" fn d_show(this: Ptr, owner: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let owner = nt_types::wide(owner);
    let spec = with(this, |s| {
        if s.showing {
            return None;
        }
        s.showing = true;
        s.result = None;
        let o = s.options;
        let mut spec = Spec::new(s.save);
        spec.owner = owner;
        spec.title = s.title.clone();
        spec.ok_label = s.ok_label.clone();
        spec.name_label = s.name_label.clone();
        spec.filters = s.filters.clone();
        spec.filter = s.filter.min(s.filters.len().saturating_sub(1));
        spec.folder = if !s.folder.is_empty() { s.folder.clone() } else { s.default_folder.clone() };
        spec.name = s.name.clone();
        spec.def_ext = s.def_ext.clone();
        spec.custom = s.custom.clone();
        spec.places = s.places.clone();
        spec.opts = file::HIDE_READONLY;
        let map = [
            (FOS_FILEMUSTEXIST, file::FILE_MUST_EXIST),
            (FOS_PATHMUSTEXIST, file::PATH_MUST_EXIST),
            (FOS_CREATEPROMPT, file::CREATE_PROMPT),
            (FOS_NOVALIDATE, file::NO_VALIDATE),
            (FOS_PICKFOLDERS, file::PICK_FOLDERS),
            (FOS_FORCESHOWHIDDEN, file::SHOW_HIDDEN),
            (FOS_STRICTFILETYPES, file::STRICT_TYPES),
        ];
        for (f, e) in map {
            if o & f != 0 {
                spec.opts |= e;
            }
        }
        if s.save && o & FOS_OVERWRITEPROMPT != 0 {
            spec.opts |= file::OVERWRITE_PROMPT;
        }
        if !s.save && o & FOS_ALLOWMULTISELECT != 0 {
            spec.opts |= file::MULTI;
        }
        spec.host = Host::Com(this);
        Some(spec)
    });
    let spec = match spec {
        Ok(Some(spec)) => spec,
        Ok(None) => return E_UNEXPECTED,
        Err(e) => return e,
    };
    d_add_ref(nt_types::narrow(this));
    let ended = file::run(spec);
    let r = with(this, |s| {
        s.showing = false;
        s.hwnd = 0;
        if let Some(o) = &ended.outcome {
            s.result = Some(o.clone());
            s.filter = o.filter;
            if let Some(p) = o.paths.first() {
                s.name = text::of(name::file_name(p));
            }
        }
        if ended.failed {
            E_FAIL
        } else if let Some(h) = ended.closed {
            h
        } else if ended.outcome.is_some() {
            S_OK
        } else {
            CANCELLED
        }
    });
    d_release(nt_types::narrow(this));
    hr(r)
}

/// `HRESULT SetFileTypes(UINT cFileTypes, const COMDLG_FILTERSPEC *)`:
/// once, before `Show`.
extern "system" fn d_set_file_types(this: Ptr, count: u32, specs: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let specs = nt_types::wide(specs);
    if count == 0 || specs == 0 {
        return E_INVALIDARG;
    }
    let mut filters = file::list();
    for i in 0..count as usize {
        let sp = GuestPtr::<ComdlgFilterSpec>::new(specs).add(i).read();
        filters.push((text::read(nt_types::wide(sp.name)), text::read(nt_types::wide(sp.spec))));
    }
    hr(with(this, |s| {
        if s.filters_set || s.showing {
            return E_UNEXPECTED;
        }
        s.filters = filters;
        s.filters_set = true;
        S_OK
    }))
}

/// `HRESULT SetFileTypeIndex(UINT iFileType)`: one-based.
extern "system" fn d_set_file_type_index(this: Ptr, i: u32) -> u32 {
    let this = nt_types::wide(this);
    let h = showing(this);
    let r = with(this, |s| s.filter = (i as usize).saturating_sub(1));
    if let Some(h) = h {
        file::send_to(h, file::CMB1, file::CB_SETCURSEL, u64::from(i.saturating_sub(1)), 0);
        if let Some(c) = file::session(h) {
            c.borrow_mut().spec.filter = (i as usize).saturating_sub(1);
            file::relist(c, h);
        }
    }
    hr(r.map(|_| S_OK))
}

/// `HRESULT GetFileTypeIndex(UINT *piFileType)`: one-based.
extern "system" fn d_get_file_type_index(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    let shown = showing(this).and_then(file::session).map(|c| c.borrow().spec.filter);
    hr(with(this, |s| {
        write_u32(out, shown.unwrap_or(s.filter) as u32 + 1);
        S_OK
    }))
}

/// `HRESULT Advise(IFileDialogEvents *, DWORD *pdwCookie)`.
extern "system" fn d_advise(this: Ptr, sink: Ptr, cookie: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let sink = nt_types::wide(sink);
    let cookie = nt_types::wide(cookie);
    if sink == 0 || cookie == 0 {
        return E_INVALIDARG;
    }
    if object(this).is_none() {
        return E_POINTER;
    }
    // The control events, if the sink has them.
    let mut controls = 0u64;
    let iid = IID_IFILEDIALOGCONTROLEVENTS;
    let mut g = iid;
    let qi = field!(vtbl::<IUnknownVtbl>(sink), IUnknownVtbl.query_interface).read();
    if call3(nt_types::wide(qi), sink, GuestPtr::of(&mut g).addr(), ptr::addr_of(&mut controls)) as u32 != S_OK {
        controls = 0;
    }
    add_ref(sink);
    let r = with(this, |s| {
        let free = s.sinks.iter().position(|x| x.cookie == 0)?;
        let c = s.next_cookie;
        s.next_cookie = s.next_cookie.wrapping_add(1).max(1);
        s.sinks[free] = Sink { cookie: c, events: sink, controls };
        Some(c)
    });
    match r {
        Ok(Some(c)) => {
            write_u32(cookie, c);
            S_OK
        }
        _ => {
            release(sink);
            release(controls);
            E_OUTOFMEMORY
        }
    }
}

/// `HRESULT Unadvise(DWORD dwCookie)`.
extern "system" fn d_unadvise(this: Ptr, cookie: u32) -> u32 {
    let this = nt_types::wide(this);
    let r = with(this, |s| {
        let i = s.sinks.iter().position(|x| cookie != 0 && x.cookie == cookie)?;
        Some(core::mem::take(&mut s.sinks[i]))
    });
    match r {
        Ok(Some(old)) => {
            release(old.events);
            release(old.controls);
            S_OK
        }
        Ok(None) => E_INVALIDARG,
        Err(e) => e,
    }
}

extern "system" fn d_set_options(this: Ptr, fos: u32) -> u32 {
    let this = nt_types::wide(this);
    if fos & FOS_FORCEFILESYSTEM == 0 && fos & FOS_PICKFOLDERS != 0 {
        // Folders are file-system folders here whatever is asked.
    }
    hr(with(this, |s| {
        s.options = fos;
        S_OK
    }))
}

extern "system" fn d_get_options(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    hr(with(this, |s| {
        write_u32(out, s.options);
        S_OK
    }))
}

extern "system" fn d_set_default_folder(this: Ptr, psi: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let psi = nt_types::wide(psi);
    let Some(p) = item_path(psi) else { return E_INVALIDARG };
    hr(with(this, |s| {
        s.default_folder = p;
        S_OK
    }))
}

/// `HRESULT SetFolder(IShellItem *)`: the folder `Show` starts in; while
/// the dialog shows, it goes there.
extern "system" fn d_set_folder(this: Ptr, psi: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let psi = nt_types::wide(psi);
    let Some(p) = item_path(psi) else { return E_INVALIDARG };
    if let Some(h) = showing(this) {
        if let Some(c) = file::session(h) {
            file::go(c, h, &p, false);
        }
        return S_OK;
    }
    hr(with(this, |s| {
        s.folder = p;
        S_OK
    }))
}

/// `HRESULT GetFolder(IShellItem **)`: the folder shown, or the one `Show`
/// would start in.
extern "system" fn d_get_folder(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    write_ptr(out, 0);
    let p = match showing(this).and_then(file::session) {
        Some(c) => c.borrow().folder.clone(),
        None => match with(this, |s| if !s.folder.is_empty() { s.folder.clone() } else { s.default_folder.clone() }) {
            Ok(p) if !p.is_empty() => p,
            Ok(_) => file::current_dir(),
            Err(e) => return e,
        },
    };
    if p.is_empty() {
        return E_FAIL;
    }
    give_item(out, &p)
}

/// `HRESULT GetCurrentSelection(IShellItem **)`.
extern "system" fn d_get_current_selection(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    write_ptr(out, 0);
    let Some(h) = showing(this) else { return E_FAIL };
    let Some(c) = file::session(h) else { return E_FAIL };
    match file::current_selection(c, h).first() {
        Some(p) => give_item(out, p),
        None => E_FAIL,
    }
}

extern "system" fn d_set_file_name(this: Ptr, p: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let p = nt_types::wide(p);
    let n = arg(p).unwrap_or_else(text::new);
    if let Some(h) = showing(this) {
        file::set_typed_name(h, &n);
    }
    hr(with(this, |s| {
        s.name = n;
        S_OK
    }))
}

/// `HRESULT GetFileName(LPWSTR *)`: the text in the name field.
extern "system" fn d_get_file_name(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    let n = match showing(this) {
        Some(h) => file::typed_name(h),
        None => match with(this, |s| s.name.clone()) {
            Ok(n) => n,
            Err(e) => return e,
        },
    };
    give_string(out, &n)
}

extern "system" fn d_set_title(this: Ptr, p: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let p = nt_types::wide(p);
    let t = arg(p).unwrap_or_else(text::new);
    if let Some(h) = showing(this) {
        text::set_window(h, &t);
    }
    hr(with(this, |s| {
        s.title = t;
        S_OK
    }))
}

extern "system" fn d_set_ok_button_label(this: Ptr, p: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let p = nt_types::wide(p);
    let t = arg(p).unwrap_or_else(text::new);
    if let Some(h) = showing(this) {
        text::set_window(file::control(h, file::IDOK), &t);
    }
    hr(with(this, |s| {
        s.ok_label = t;
        S_OK
    }))
}

extern "system" fn d_set_file_name_label(this: Ptr, p: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let p = nt_types::wide(p);
    let t = arg(p).unwrap_or_else(text::new);
    if let Some(h) = showing(this) {
        text::set_window(file::control(h, file::STC3), &t);
    }
    hr(with(this, |s| {
        s.name_label = t;
        S_OK
    }))
}

/// `HRESULT GetResult(IShellItem **)`: the choice (the first of a
/// multiple one); `E_UNEXPECTED` before there is one.
extern "system" fn d_get_result(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    write_ptr(out, 0);
    match with(this, |s| s.result.as_ref().and_then(|o| o.paths.first().cloned())) {
        Ok(Some(p)) => give_item(out, &p),
        Ok(None) => E_UNEXPECTED,
        Err(e) => e,
    }
}

extern "system" fn d_add_place(this: Ptr, psi: Ptr, _where: u32) -> u32 {
    let this = nt_types::wide(this);
    let psi = nt_types::wide(psi);
    let Some(p) = item_path(psi) else { return E_INVALIDARG };
    hr(with(this, |s| {
        s.places.push(p);
        S_OK
    }))
}

extern "system" fn d_set_default_extension(this: Ptr, p: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let p = nt_types::wide(p);
    let e = arg(p).map(|e| e.strip_prefix(&[u16::from(b'.')]).map_or(e.clone(), text::of));
    if let Some(h) = showing(this)
        && let Some(c) = file::session(h)
    {
        c.borrow_mut().spec.def_ext = e.clone();
    }
    hr(with(this, |s| {
        s.def_ext = e;
        S_OK
    }))
}

/// `HRESULT Close(HRESULT hr)`: end the dialog; `Show` answers `hr`.
extern "system" fn d_close(this: Ptr, code: u32) -> u32 {
    let this = nt_types::wide(this);
    match showing(this) {
        Some(h) => {
            file::close(h, code);
            S_OK
        }
        None => E_UNEXPECTED,
    }
}

extern "system" fn d_set_client_guid(this: Ptr, _guid: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let _guid = nt_types::wide(_guid);
    hr(with(this, |_| S_OK))
}

extern "system" fn d_clear_client_data(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    hr(with(this, |_| S_OK))
}

extern "system" fn d_set_filter(_this: Ptr, _filter: Ptr) -> u32 {
    let _this = nt_types::wide(_this);
    let _filter = nt_types::wide(_filter);
    crate::not_built(0x10, b"IFileDialog::SetFilter (deprecated)");
    E_NOTIMPL
}

/// `HRESULT GetResults(IShellItemArray **)`.
extern "system" fn d_get_results(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    write_ptr(out, 0);
    match with(this, |s| s.result.as_ref().map(|o| o.paths.clone())) {
        Ok(Some(paths)) => give_array(out, paths),
        Ok(None) => E_UNEXPECTED,
        Err(e) => e,
    }
}

/// `HRESULT GetSelectedItems(IShellItemArray **)`.
extern "system" fn d_get_selected_items(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    write_ptr(out, 0);
    let Some(h) = showing(this) else { return E_UNEXPECTED };
    let Some(c) = file::session(h) else { return E_UNEXPECTED };
    give_array(out, file::current_selection(c, h))
}

/// `HRESULT SetSaveAsItem(IShellItem *)`: its folder and name.
extern "system" fn d_set_save_as_item(this: Ptr, psi: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let psi = nt_types::wide(psi);
    let Some(p) = item_path(psi) else { return E_INVALIDARG };
    hr(with(this, |s| {
        s.folder = text::of(name::parent(&p));
        s.name = text::of(name::file_name(&p));
        S_OK
    }))
}

fn no_properties() -> u32 {
    crate::not_built(0x20, b"IFileSaveDialog's property-store methods");
    E_NOTIMPL
}

extern "system" fn d_set_properties(_this: Ptr, _store: Ptr) -> u32 {
    let _this = nt_types::wide(_this);
    let _store = nt_types::wide(_store);
    no_properties()
}

extern "system" fn d_set_collected_properties(_this: Ptr, _list: Ptr, _append: u32) -> u32 {
    let _this = nt_types::wide(_this);
    let _list = nt_types::wide(_list);
    no_properties()
}

extern "system" fn d_get_properties(_this: Ptr, out: Ptr) -> u32 {
    let _this = nt_types::wide(_this);
    let out = nt_types::wide(out);
    if out != 0 {
        write_ptr(out, 0);
    }
    no_properties()
}

extern "system" fn d_apply_properties(_this: Ptr, _psi: Ptr, _store: Ptr, _hwnd: SPtr, _sink: Ptr) -> u32 {
    let _this = nt_types::wide(_this);
    let _psi = nt_types::wide(_psi);
    let _store = nt_types::wide(_store);
    let _hwnd = nt_types::wide_s(_hwnd);
    let _sink = nt_types::wide(_sink);
    no_properties()
}

// ---- IOleWindow

extern "system" fn w_query_interface(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    d_query_interface(nt_types::narrow(this - WINDOW), nt_types::narrow(iid), nt_types::narrow(out))
}

extern "system" fn w_add_ref(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    d_add_ref(nt_types::narrow(this - WINDOW))
}

extern "system" fn w_release(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    d_release(nt_types::narrow(this - WINDOW))
}

/// `HRESULT GetWindow(HWND *)`: the dialog while it shows, else `E_FAIL`
/// (inferred).
extern "system" fn w_get_window(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    match showing(this - WINDOW) {
        Some(h) => {
            write_ptr(out, h);
            S_OK
        }
        None => {
            write_ptr(out, 0);
            E_FAIL
        }
    }
}

extern "system" fn w_context_sensitive_help(_this: Ptr, _enter: u32) -> u32 {
    let _this = nt_types::wide(_this);
    E_NOTIMPL
}

// ---- IFileDialogCustomize

fn customize_vtbl() -> IFileDialogCustomizeVtbl {
    IFileDialogCustomizeVtbl {
        unknown: IUnknownVtbl {
            query_interface: f!(c_query_interface),
            add_ref: f!(c_add_ref),
            release: f!(c_release),
        },
        enable_open_drop_down: f!(c_enable_open_drop_down),
        add_menu: f!(c_add_menu),
        add_push_button: f!(c_add_push_button),
        add_combo_box: f!(c_add_combo_box),
        add_radio_button_list: f!(c_add_radio_button_list),
        add_check_button: f!(c_add_check_button),
        add_edit_box: f!(c_add_edit_box),
        add_separator: f!(c_add_separator),
        add_text: f!(c_add_text),
        set_control_label: f!(c_set_control_label),
        get_control_state: f!(c_get_control_state),
        set_control_state: f!(c_set_control_state),
        get_edit_box_text: f!(c_get_edit_box_text),
        set_edit_box_text: f!(c_set_edit_box_text),
        get_check_button_state: f!(c_get_check_button_state),
        set_check_button_state: f!(c_set_check_button_state),
        add_control_item: f!(c_add_control_item),
        remove_control_item: f!(c_remove_control_item),
        remove_all_control_items: f!(c_remove_all_control_items),
        get_control_item_state: f!(c_get_control_item_state),
        set_control_item_state: f!(c_set_control_item_state),
        get_selected_control_item: f!(c_get_selected_control_item),
        set_selected_control_item: f!(c_set_selected_control_item),
        start_visual_group: f!(c_start_visual_group),
        end_visual_group: f!(c_end_visual_group),
        make_prominent: f!(c_make_prominent),
        set_control_item_text: f!(c_set_control_item_text),
    }
}

extern "system" fn c_query_interface(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    d_query_interface(nt_types::narrow(this - CUSTOMIZE), nt_types::narrow(iid), nt_types::narrow(out))
}

extern "system" fn c_add_ref(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    d_add_ref(nt_types::narrow(this - CUSTOMIZE))
}

extern "system" fn c_release(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    d_release(nt_types::narrow(this - CUSTOMIZE))
}

/// Add a control of `kind`: before `Show` only (inferred), its ID unused.
fn add_control(this: u64, id: u32, kind: Kind, label: W, checked: bool) -> u32 {
    hr(with(this - CUSTOMIZE, |s| {
        if s.showing {
            return E_UNEXPECTED;
        }
        if s.custom.iter().any(|c| c.id == id) || s.custom.len() >= 0x400 {
            return E_INVALIDARG;
        }
        s.custom.push(Custom {
            id,
            kind,
            label,
            state: CDCS_ENABLED | CDCS_VISIBLE,
            checked,
            items: file::list(),
            selected: None,
        });
        S_OK
    }))
}

extern "system" fn c_enable_open_drop_down(_this: Ptr, _id: u32) -> u32 {
    let _this = nt_types::wide(_this);
    crate::not_built(0x40, b"IFileDialogCustomize::EnableOpenDropDown and AddMenu");
    E_NOTIMPL
}

extern "system" fn c_add_menu(_this: Ptr, _id: u32, _label: Ptr) -> u32 {
    let _this = nt_types::wide(_this);
    let _label = nt_types::wide(_label);
    crate::not_built(0x40, b"IFileDialogCustomize::EnableOpenDropDown and AddMenu");
    E_NOTIMPL
}

extern "system" fn c_add_push_button(this: Ptr, id: u32, label: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let label = nt_types::wide(label);
    add_control(this, id, Kind::Push, arg(label).unwrap_or_else(text::new), false)
}

extern "system" fn c_add_combo_box(this: Ptr, id: u32) -> u32 {
    let this = nt_types::wide(this);
    add_control(this, id, Kind::Combo, text::new(), false)
}

extern "system" fn c_add_radio_button_list(this: Ptr, id: u32) -> u32 {
    let this = nt_types::wide(this);
    add_control(this, id, Kind::Radio, text::new(), false)
}

extern "system" fn c_add_check_button(this: Ptr, id: u32, label: Ptr, checked: u32) -> u32 {
    let this = nt_types::wide(this);
    let label = nt_types::wide(label);
    add_control(this, id, Kind::Check, arg(label).unwrap_or_else(text::new), checked != 0)
}

extern "system" fn c_add_edit_box(this: Ptr, id: u32, t: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let t = nt_types::wide(t);
    add_control(this, id, Kind::Edit, arg(t).unwrap_or_else(text::new), false)
}

extern "system" fn c_add_separator(this: Ptr, id: u32) -> u32 {
    let this = nt_types::wide(this);
    add_control(this, id, Kind::Separator, text::new(), false)
}

extern "system" fn c_add_text(this: Ptr, id: u32, t: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let t = nt_types::wide(t);
    add_control(this, id, Kind::Text, arg(t).unwrap_or_else(text::new), false)
}

extern "system" fn c_start_visual_group(this: Ptr, id: u32, label: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let label = nt_types::wide(label);
    add_control(this, id, Kind::Group, arg(label).unwrap_or_else(text::new), false)
}

extern "system" fn c_end_visual_group(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    hr(with(this - CUSTOMIZE, |_| S_OK))
}

extern "system" fn c_make_prominent(this: Ptr, id: u32) -> u32 {
    let this = nt_types::wide(this);
    hr(with(this - CUSTOMIZE, |s| if s.custom.iter().any(|c| c.id == id) { S_OK } else { E_INVALIDARG }))
}

/// Control `id`'s index, kind and the dialog showing it, if any.
fn find(this: u64, id: u32) -> Result<(usize, Kind, Option<u64>), u32> {
    let h = showing(this - CUSTOMIZE);
    with(this - CUSTOMIZE, |s| s.custom.iter().position(|c| c.id == id).map(|i| (i, s.custom[i].kind)))?
        .map(|(i, k)| (i, k, h))
        .ok_or(E_INVALIDARG)
}

fn wid(i: usize) -> u16 {
    file::CUSTOM_BASE + i as u16
}

extern "system" fn c_set_control_label(this: Ptr, id: u32, label: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let label = nt_types::wide(label);
    let (i, kind, h) = match find(this, id) {
        Ok(f) => f,
        Err(e) => return e,
    };
    let t = arg(label).unwrap_or_else(text::new);
    if let Some(h) = h {
        let w = if matches!(kind, Kind::Combo | Kind::Edit) { file::LABEL_BASE + i as u16 } else { wid(i) };
        if kind != Kind::Edit {
            text::set_window(file::control(h, w), &t);
        }
    }
    hr(with(this - CUSTOMIZE, |s| {
        if kind != Kind::Edit {
            s.custom[i].label = t;
        }
        S_OK
    }))
}

extern "system" fn c_get_control_state(this: Ptr, id: u32, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    hr(with(this - CUSTOMIZE, |s| match s.custom.iter().find(|c| c.id == id) {
        Some(c) => {
            write_u32(out, c.state);
            S_OK
        }
        None => E_INVALIDARG,
    }))
}

extern "system" fn c_set_control_state(this: Ptr, id: u32, state: u32) -> u32 {
    let this = nt_types::wide(this);
    let (i, kind, h) = match find(this, id) {
        Ok(f) => f,
        Err(e) => return e,
    };
    let items = with(this - CUSTOMIZE, |s| {
        s.custom[i].state = state & (CDCS_ENABLED | CDCS_VISIBLE);
        s.custom[i].items.clone()
    });
    if let (Some(h), Ok(items)) = (h, items) {
        file::apply_state(h, wid(i), state);
        if matches!(kind, Kind::Combo | Kind::Edit) {
            file::apply_state(h, file::LABEL_BASE + i as u16, state | CDCS_ENABLED);
        }
        for it in items.iter() {
            file::apply_state(h, it.wid, if state & CDCS_VISIBLE != 0 { it.state } else { 0 });
        }
    }
    S_OK
}

extern "system" fn c_get_edit_box_text(this: Ptr, id: u32, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    let (i, kind, h) = match find(this, id) {
        Ok(f) => f,
        Err(e) => return e,
    };
    if kind != Kind::Edit {
        return E_INVALIDARG;
    }
    let t = match h {
        Some(h) => text::window(file::control(h, wid(i))),
        None => match with(this - CUSTOMIZE, |s| s.custom[i].label.clone()) {
            Ok(t) => t,
            Err(e) => return e,
        },
    };
    give_string(out, &t)
}

extern "system" fn c_set_edit_box_text(this: Ptr, id: u32, t: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let t = nt_types::wide(t);
    let (i, kind, h) = match find(this, id) {
        Ok(f) => f,
        Err(e) => return e,
    };
    if kind != Kind::Edit {
        return E_INVALIDARG;
    }
    let t = arg(t).unwrap_or_else(text::new);
    if let Some(h) = h {
        text::set_window(file::control(h, wid(i)), &t);
    }
    hr(with(this - CUSTOMIZE, |s| {
        s.custom[i].label = t;
        S_OK
    }))
}

extern "system" fn c_get_check_button_state(this: Ptr, id: u32, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    let (i, kind, h) = match find(this, id) {
        Ok(f) => f,
        Err(e) => return e,
    };
    if kind != Kind::Check {
        return E_INVALIDARG;
    }
    let on = match h {
        Some(h) => file::send_to(h, wid(i), file::BM_GETCHECK, 0, 0) == 1,
        None => with(this - CUSTOMIZE, |s| s.custom[i].checked).unwrap_or(false),
    };
    write_u32(out, u32::from(on));
    S_OK
}

extern "system" fn c_set_check_button_state(this: Ptr, id: u32, on: u32) -> u32 {
    let this = nt_types::wide(this);
    let (i, kind, h) = match find(this, id) {
        Ok(f) => f,
        Err(e) => return e,
    };
    if kind != Kind::Check {
        return E_INVALIDARG;
    }
    if let Some(h) = h {
        file::send_to(h, wid(i), file::BM_SETCHECK, u64::from(on != 0), 0);
    }
    hr(with(this - CUSTOMIZE, |s| {
        s.custom[i].checked = on != 0;
        S_OK
    }))
}

/// `HRESULT AddControlItem(DWORD dwIDCtl, DWORD dwIDItem, LPCWSTR
/// pszLabel)`: an item of a combo box or a radio list (radio items before
/// `Show` only, inferred).
extern "system" fn c_add_control_item(this: Ptr, id: u32, item: u32, label: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let label = nt_types::wide(label);
    let (i, kind, h) = match find(this, id) {
        Ok(f) => f,
        Err(e) => return e,
    };
    if !matches!(kind, Kind::Combo | Kind::Radio) || (kind == Kind::Radio && h.is_some()) {
        return E_INVALIDARG;
    }
    let t = arg(label).unwrap_or_else(text::new);
    let r = with(this - CUSTOMIZE, |s| {
        if s.custom[i].items.iter().any(|it| it.id == item) {
            return E_INVALIDARG;
        }
        let w = file::ITEM_BASE + s.next_item;
        s.next_item = s.next_item.wrapping_add(1) & 0xFFF;
        s.custom[i].items.push(Item { id: item, text: t.clone(), state: CDCS_ENABLED | CDCS_VISIBLE, wid: w });
        S_OK
    });
    if let (Ok(S_OK), Some(h)) = (r, h) {
        file::combo_add(h, wid(i), &t);
    }
    hr(r)
}

extern "system" fn c_remove_control_item(this: Ptr, id: u32, item: u32) -> u32 {
    let this = nt_types::wide(this);
    let (i, kind, h) = match find(this, id) {
        Ok(f) => f,
        Err(e) => return e,
    };
    if !matches!(kind, Kind::Combo | Kind::Radio) || (kind == Kind::Radio && h.is_some()) {
        return E_INVALIDARG;
    }
    let at = with(this - CUSTOMIZE, |s| {
        let at = s.custom[i].items.iter().position(|it| it.id == item)?;
        s.custom[i].items.remove(at);
        if s.custom[i].selected == Some(item) {
            s.custom[i].selected = None;
        }
        Some(at)
    });
    match (at, h) {
        (Ok(Some(at)), Some(h)) => {
            file::send_to(h, wid(i), file::CB_DELETESTRING, at as u64, 0);
            S_OK
        }
        (Ok(Some(_)), None) => S_OK,
        (Ok(None), _) => E_INVALIDARG,
        (Err(e), _) => e,
    }
}

/// Learn: not implemented.
extern "system" fn c_remove_all_control_items(_this: Ptr, _id: u32) -> u32 {
    let _this = nt_types::wide(_this);
    E_NOTIMPL
}

extern "system" fn c_get_control_item_state(this: Ptr, id: u32, item: u32, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    hr(with(this - CUSTOMIZE, |s| {
        match s.custom.iter().find(|c| c.id == id).and_then(|c| c.items.iter().find(|it| it.id == item)) {
            Some(it) => {
                write_u32(out, it.state);
                S_OK
            }
            None => E_INVALIDARG,
        }
    }))
}

extern "system" fn c_set_control_item_state(this: Ptr, id: u32, item: u32, state: u32) -> u32 {
    let this = nt_types::wide(this);
    let (i, kind, h) = match find(this, id) {
        Ok(f) => f,
        Err(e) => return e,
    };
    let w = with(this - CUSTOMIZE, |s| {
        let it = s.custom[i].items.iter_mut().find(|it| it.id == item)?;
        it.state = state & (CDCS_ENABLED | CDCS_VISIBLE);
        Some(it.wid)
    });
    match (w, h) {
        (Ok(Some(w)), Some(h)) => {
            if kind == Kind::Radio {
                file::apply_state(h, w, state);
            }
            S_OK
        }
        (Ok(Some(_)), None) => S_OK,
        (Ok(None), _) => E_INVALIDARG,
        (Err(e), _) => e,
    }
}

extern "system" fn c_get_selected_control_item(this: Ptr, id: u32, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    let (i, kind, h) = match find(this, id) {
        Ok(f) => f,
        Err(e) => return e,
    };
    let Ok((items, stored)) = with(this - CUSTOMIZE, |s| (s.custom[i].items.clone(), s.custom[i].selected)) else {
        return E_POINTER;
    };
    let sel = match (h, kind) {
        (Some(h), Kind::Combo) => {
            let at = file::send_to(h, wid(i), file::CB_GETCURSEL, 0, 0) as i64;
            usize::try_from(at).ok().and_then(|a| items.get(a)).map(|it| it.id)
        }
        (Some(h), Kind::Radio) => items
            .iter()
            .find(|it| k::SendMessageW(file::control(h, it.wid), file::BM_GETCHECK, 0, 0) == 1)
            .map(|it| it.id),
        (_, Kind::Combo | Kind::Radio) => stored,
        _ => return E_INVALIDARG,
    };
    match sel {
        Some(v) => {
            write_u32(out, v);
            S_OK
        }
        None => E_FAIL,
    }
}

extern "system" fn c_set_selected_control_item(this: Ptr, id: u32, item: u32) -> u32 {
    let this = nt_types::wide(this);
    let (i, kind, h) = match find(this, id) {
        Ok(f) => f,
        Err(e) => return e,
    };
    if !matches!(kind, Kind::Combo | Kind::Radio) {
        return E_INVALIDARG;
    }
    let items = with(this - CUSTOMIZE, |s| {
        if !s.custom[i].items.iter().any(|it| it.id == item) {
            return None;
        }
        s.custom[i].selected = Some(item);
        Some(s.custom[i].items.clone())
    });
    match items {
        Ok(Some(items)) => {
            if let Some(h) = h {
                match kind {
                    Kind::Combo => {
                        let at = items.iter().position(|it| it.id == item).unwrap_or(0);
                        file::send_to(h, wid(i), file::CB_SETCURSEL, at as u64, 0);
                    }
                    _ => {
                        for it in items.iter() {
                            k::SendMessageW(file::control(h, it.wid), file::BM_SETCHECK, u64::from(it.id == item), 0);
                        }
                    }
                }
            }
            S_OK
        }
        Ok(None) => E_INVALIDARG,
        Err(e) => e,
    }
}

extern "system" fn c_set_control_item_text(this: Ptr, id: u32, item: u32, label: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let label = nt_types::wide(label);
    let (i, kind, h) = match find(this, id) {
        Ok(f) => f,
        Err(e) => return e,
    };
    let t = arg(label).unwrap_or_else(text::new);
    let found = with(this - CUSTOMIZE, |s| {
        let at = s.custom[i].items.iter().position(|it| it.id == item)?;
        s.custom[i].items[at].text = t.clone();
        Some((at, s.custom[i].items[at].wid))
    });
    match (found, h) {
        (Ok(Some((at, w))), Some(h)) => {
            if kind == Kind::Combo {
                let cur = file::send_to(h, wid(i), file::CB_GETCURSEL, 0, 0);
                file::send_to(h, wid(i), file::CB_DELETESTRING, at as u64, 0);
                let z = text::z(&t);
                file::send_to(h, wid(i), file::CB_INSERTSTRING, at as u64, text::addr(&z));
                file::send_to(h, wid(i), file::CB_SETCURSEL, cur, 0);
            } else {
                text::set_window(file::control(h, w), &t);
            }
            S_OK
        }
        (Ok(Some(_)), None) => S_OK,
        (Ok(None), _) => E_INVALIDARG,
        (Err(e), _) => e,
    }
}

// ------------------------------------------------------------ events

/// The engine's event, as the COM dialog's host: the program's sinks
/// hear of it.
pub fn notify(obj: u64, h: u64, e: Event) -> u32 {
    // The window is known from the first event (the initial folder's
    // OnFolderChange comes before InitDone), so GetWindow answers in it.
    let Ok(sinks) = with(obj, |s| {
        s.hwnd = h;
        s.sinks
    }) else {
        return 0;
    };
    let ev = |s: &Sink| vtbl::<IFileDialogEventsVtbl>(s.events);
    let ctl = |s: &Sink| vtbl::<IFileDialogControlEventsVtbl>(s.controls);
    let live = sinks.iter().filter(|s| s.cookie != 0);
    let pfdc = obj + CUSTOMIZE;
    match e {
        Event::FolderChanging(to) => {
            if to.is_empty() {
                return 0;
            }
            let Some(item) = new_item(to) else { return 0 };
            let mut refused = false;
            for s in live {
                let f = field!(ev(s), IFileDialogEventsVtbl.on_folder_changing).read();
                if call3(nt_types::wide(f), s.events, obj, item) as u32 & 0x8000_0000 != 0 {
                    refused = true;
                    break;
                }
            }
            release(item);
            u32::from(refused)
        }
        Event::FolderChange => {
            for s in live {
                call2(nt_types::wide(field!(ev(s), IFileDialogEventsVtbl.on_folder_change).read()), s.events, obj);
            }
            0
        }
        Event::SelChange => {
            for s in live {
                call2(nt_types::wide(field!(ev(s), IFileDialogEventsVtbl.on_selection_change).read()), s.events, obj);
            }
            0
        }
        Event::TypeChange(i) => {
            let _ = with(obj, |st| st.filter = i);
            for s in live {
                call2(nt_types::wide(field!(ev(s), IFileDialogEventsVtbl.on_type_change).read()), s.events, obj);
            }
            0
        }
        Event::FileOk(o) => {
            let _ = with(obj, |st| st.result = Some(o.clone()));
            for s in live {
                if call2(nt_types::wide(field!(ev(s), IFileDialogEventsVtbl.on_file_ok).read()), s.events, obj) as u32
                    != S_OK
                {
                    let _ = with(obj, |st| st.result = None);
                    return 1;
                }
            }
            0
        }
        Event::Overwrite(path) => {
            let Some(s) = live.into_iter().next() else { return 0 };
            let Some(item) = new_item(path) else { return 0 };
            let mut resp = 0u32;
            let f = field!(ev(s), IFileDialogEventsVtbl.on_overwrite).read();
            let r = call4(nt_types::wide(f), s.events, obj, item, ptr::addr_of(&mut resp)) as u32;
            release(item);
            if r == S_OK { resp.min(2) } else { 0 }
        }
        Event::Button(id) => {
            for s in live.filter(|s| s.controls != 0) {
                call3(
                    nt_types::wide(field!(ctl(s), IFileDialogControlEventsVtbl.on_button_clicked).read()),
                    s.controls,
                    pfdc,
                    u64::from(id),
                );
            }
            0
        }
        Event::Check(id, on) => {
            let _ = with(obj, |st| {
                if let Some(c) = st.custom.iter_mut().find(|c| c.id == id) {
                    c.checked = on;
                }
            });
            for s in live.filter(|s| s.controls != 0) {
                let f = field!(ctl(s), IFileDialogControlEventsVtbl.on_check_button_toggled).read();
                call4(nt_types::wide(f), s.controls, pfdc, u64::from(id), u64::from(on));
            }
            0
        }
        Event::ItemSelected(id, item) => {
            let _ = with(obj, |st| {
                if let Some(c) = st.custom.iter_mut().find(|c| c.id == id) {
                    c.selected = Some(item);
                }
            });
            for s in live.filter(|s| s.controls != 0) {
                let f = field!(ctl(s), IFileDialogControlEventsVtbl.on_item_selected).read();
                call4(nt_types::wide(f), s.controls, pfdc, u64::from(id), u64::from(item));
            }
            0
        }
        Event::InitDone | Event::Help => 0,
    }
}

// ------------------------------------------------------------ items

/// comdlg32's own `IShellItem` of a path (which may not exist yet: a
/// save's new file).
#[repr(C)]
struct PathItem {
    vtbl: u64,
    refs: AtomicU32,
    path: W,
}

static ITEM_VTBL: AtomicU64 = AtomicU64::new(0);

/// The items alive, owned as the dialogs are (D682 item 6): a method finds
/// its item here first, so a call after the last `Release`, or a
/// `Release` too many, finds nothing instead of freed memory. The arrays
/// and enumerators have tables of their own.
static ITEMS: Table<Box<PathItem, ProcessHeap>, 1024> = Table::new();

/// A new item of `path` with one reference; its address.
fn new_item(path: &[u16]) -> Option<u64> {
    let vt = vtable(&ITEM_VTBL, || IShellItemVtbl {
        unknown: IUnknownVtbl {
            query_interface: f!(i_query_interface),
            add_ref: f!(i_add_ref),
            release: f!(i_release),
        },
        bind_to_handler: f!(i_bind_to_handler),
        get_parent: f!(i_get_parent),
        get_display_name: f!(i_get_display_name),
        get_attributes: f!(i_get_attributes),
        compare: f!(i_compare),
    });
    let b = Box::new_in(PathItem { vtbl: vt, refs: AtomicU32::new(1), path: text::of(path) }, ProcessHeap::new());
    let h = ITEMS.insert(b).ok()?;
    Some(h)
}

/// The item at `this`, while it is alive.
fn path_item<'a>(this: u64) -> Option<&'a PathItem> {
    ITEMS.contains(this).then(|| ptr::leaked::<PathItem>(this))
}

extern "system" fn i_query_interface(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    if path_item(this).is_none() {
        write_ptr(out, 0);
        return E_POINTER;
    }
    match read_guid(iid) {
        Some(g) if g == IID_IUNKNOWN || g == IID_ISHELLITEM => {
            i_add_ref(nt_types::narrow(this));
            write_ptr(out, this);
            S_OK
        }
        _ => {
            write_ptr(out, 0);
            E_NOINTERFACE
        }
    }
}

extern "system" fn i_add_ref(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    path_item(this).map_or(0, |i| i.refs.fetch_add(1, Ordering::AcqRel) + 1)
}

extern "system" fn i_release(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let Some(i) = path_item(this) else { return 0 };
    let n = i.refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if n == 0 {
        ITEMS.remove(this);
    }
    n
}

extern "system" fn i_bind_to_handler(_this: Ptr, _bc: Ptr, _bhid: Ptr, _iid: Ptr, out: Ptr) -> u32 {
    let _this = nt_types::wide(_this);
    let _bc = nt_types::wide(_bc);
    let _bhid = nt_types::wide(_bhid);
    let _iid = nt_types::wide(_iid);
    let out = nt_types::wide(out);
    if out != 0 {
        write_ptr(out, 0);
    }
    MK_E_NOOBJECT
}

extern "system" fn i_get_parent(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    write_ptr(out, 0);
    let Some(i) = path_item(this) else { return E_POINTER };
    let p = &i.path;
    if p.len() <= name::root_len(p) {
        return MK_E_NOOBJECT;
    }
    let parent = text::of(name::parent(p));
    give_item(out, &parent)
}

/// The path for the absolute forms, `file:///` for the URL, the last
/// component for the others (as shell32's items, D348).
extern "system" fn i_get_display_name(this: Ptr, sigdn: u32, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    write_ptr(out, 0);
    let Some(i) = path_item(this) else { return E_POINTER };
    let p = &i.path;
    match sigdn {
        SIGDN_FILESYSPATH | SIGDN_DESKTOPABSOLUTEPARSING | SIGDN_DESKTOPABSOLUTEEDITING => give_string(out, p),
        SIGDN_URL => {
            let mut u = text::lit("file:///");
            u.extend(p.iter().map(|&c| if c == u16::from(b'\\') { u16::from(b'/') } else { c }));
            give_string(out, &u)
        }
        _ => {
            let n = name::file_name(p);
            give_string(out, if n.is_empty() { p } else { n })
        }
    }
}

extern "system" fn i_get_attributes(this: Ptr, mask: u32, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    let Some(i) = path_item(this) else { return E_POINTER };
    let a = file::attributes(&i.path);
    let has = if a == u32::MAX {
        SFGAO_FILESYSTEM
    } else if a & 0x10 != 0 {
        SFGAO_FILESYSTEM | SFGAO_FOLDER | SFGAO_FILESYSANCESTOR
    } else if a & file::FILE_ATTRIBUTE_READONLY != 0 {
        SFGAO_FILESYSTEM | SFGAO_READONLY
    } else {
        SFGAO_FILESYSTEM
    };
    write_u32(out, has & mask);
    if has & mask == mask { S_OK } else { S_FALSE }
}

extern "system" fn i_compare(this: Ptr, other: Ptr, _hint: u32, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let other = nt_types::wide(other);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    let Some(i) = path_item(this) else { return E_POINTER };
    let Some(b) = item_path(other) else { return E_INVALIDARG };
    let a = &i.path;
    let v: i32 = if eq_fold(a, &b) {
        0
    } else {
        match a.iter().map(|&c| commdlg::fold(c)).cmp(b.iter().map(|&c| commdlg::fold(c))) {
            core::cmp::Ordering::Less => -1,
            _ => 1,
        }
    };
    write_u32(out, v as u32);
    if v == 0 { S_OK } else { S_FALSE }
}

// ------------------------------------------------------------ item arrays

/// comdlg32's `IShellItemArray` of paths.
#[repr(C)]
struct Array {
    vtbl: u64,
    refs: AtomicU32,
    paths: List<W>,
}

/// Its `IEnumShellItems`.
#[repr(C)]
struct Enum {
    vtbl: u64,
    refs: AtomicU32,
    array: u64,
    at: Cell<u32>,
}

static ARRAY_VTBL: AtomicU64 = AtomicU64::new(0);
static ENUM_VTBL: AtomicU64 = AtomicU64::new(0);

/// The arrays and enumerators alive, as [`ITEMS`].
static ARRAYS: Table<Box<Array, ProcessHeap>, 64> = Table::new();
static ENUMS: Table<Box<Enum, ProcessHeap>, 64> = Table::new();

fn give_array(out: u64, paths: List<W>) -> u32 {
    let vt = vtable(&ARRAY_VTBL, || IShellItemArrayVtbl {
        unknown: IUnknownVtbl {
            query_interface: f!(a_query_interface),
            add_ref: f!(a_add_ref),
            release: f!(a_release),
        },
        bind_to_handler: f!(a_bind_to_handler),
        get_property_store: f!(a_get_property_store),
        get_property_description_list: f!(a_get_property_store),
        get_attributes: f!(a_get_attributes),
        get_count: f!(a_get_count),
        get_item_at: f!(a_get_item_at),
        enum_items: f!(a_enum_items),
    });
    let b = Box::new_in(Array { vtbl: vt, refs: AtomicU32::new(1), paths }, ProcessHeap::new());
    let Ok(h) = ARRAYS.insert(b) else {
        write_ptr(out, 0);
        return E_OUTOFMEMORY;
    };
    write_ptr(out, h);
    S_OK
}

/// The array at `this`, while it is alive.
fn array<'a>(this: u64) -> Option<&'a Array> {
    ARRAYS.contains(this).then(|| ptr::leaked::<Array>(this))
}

extern "system" fn a_query_interface(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    if array(this).is_none() {
        write_ptr(out, 0);
        return E_POINTER;
    }
    match read_guid(iid) {
        Some(g) if g == IID_IUNKNOWN || g == IID_ISHELLITEMARRAY => {
            a_add_ref(nt_types::narrow(this));
            write_ptr(out, this);
            S_OK
        }
        _ => {
            write_ptr(out, 0);
            E_NOINTERFACE
        }
    }
}

extern "system" fn a_add_ref(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    array(this).map_or(0, |a| a.refs.fetch_add(1, Ordering::AcqRel) + 1)
}

extern "system" fn a_release(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let Some(a) = array(this) else { return 0 };
    let n = a.refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if n == 0 {
        ARRAYS.remove(this);
    }
    n
}

extern "system" fn a_bind_to_handler(_this: Ptr, _bc: Ptr, _bhid: Ptr, _iid: Ptr, out: Ptr) -> u32 {
    let _this = nt_types::wide(_this);
    let _bc = nt_types::wide(_bc);
    let _bhid = nt_types::wide(_bhid);
    let _iid = nt_types::wide(_iid);
    let out = nt_types::wide(out);
    crate::not_built(0x80, b"IShellItemArray's handler and property methods");
    if out != 0 {
        write_ptr(out, 0);
    }
    E_NOTIMPL
}

extern "system" fn a_get_property_store(_this: Ptr, _flags: u32, _iid: Ptr, out: Ptr) -> u32 {
    let _this = nt_types::wide(_this);
    let _flags = u64::from(_flags);
    let _iid = nt_types::wide(_iid);
    let out = nt_types::wide(out);
    crate::not_built(0x80, b"IShellItemArray's handler and property methods");
    if out != 0 {
        write_ptr(out, 0);
    }
    E_NOTIMPL
}

/// `GetAttributes(SIATTRIBFLAGS, SFGAOF mask, SFGAOF *)`: the AND of the
/// items' (`SIATTRIBFLAGS_AND`, the only one read here).
extern "system" fn a_get_attributes(this: Ptr, _flags: u32, mask: u32, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    let Some(arr) = array(this) else { return E_POINTER };
    let mut all = mask;
    for p in arr.paths.iter() {
        let Some(i) = new_item(p) else { return E_OUTOFMEMORY };
        let mut a = 0u32;
        i_get_attributes(nt_types::narrow(i), mask, nt_types::narrow(ptr::addr_of(&mut a)));
        i_release(nt_types::narrow(i));
        all &= a;
    }
    write_u32(out, all);
    if all == mask { S_OK } else { S_FALSE }
}

extern "system" fn a_get_count(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    let Some(arr) = array(this) else { return E_POINTER };
    write_u32(out, arr.paths.len() as u32);
    S_OK
}

extern "system" fn a_get_item_at(this: Ptr, i: u32, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    let Some(arr) = array(this) else {
        write_ptr(out, 0);
        return E_POINTER;
    };
    match arr.paths.get(i as usize) {
        Some(p) => give_item(out, p),
        None => {
            write_ptr(out, 0);
            E_INVALIDARG
        }
    }
}

extern "system" fn a_enum_items(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    if array(this).is_none() {
        write_ptr(out, 0);
        return E_POINTER;
    }
    give_enum(out, this, 0)
}

fn give_enum(out: u64, arr: u64, at: u32) -> u32 {
    let vt = vtable(&ENUM_VTBL, || IEnumShellItemsVtbl {
        unknown: IUnknownVtbl {
            query_interface: f!(e_query_interface),
            add_ref: f!(e_add_ref),
            release: f!(e_release),
        },
        next: f!(e_next),
        skip: f!(e_skip),
        reset: f!(e_reset),
        clone: f!(e_clone),
    });
    let b = Box::new_in(Enum { vtbl: vt, refs: AtomicU32::new(1), array: arr, at: Cell::new(at) }, ProcessHeap::new());
    let Ok(h) = ENUMS.insert(b) else {
        write_ptr(out, 0);
        return E_OUTOFMEMORY;
    };
    // The enumerator keeps its array alive.
    a_add_ref(nt_types::narrow(arr));
    write_ptr(out, h);
    S_OK
}

/// The enumerator at `this`, while it is alive.
fn enumerator<'a>(this: u64) -> Option<&'a Enum> {
    ENUMS.contains(this).then(|| ptr::leaked::<Enum>(this))
}

extern "system" fn e_query_interface(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    if enumerator(this).is_none() {
        write_ptr(out, 0);
        return E_POINTER;
    }
    match read_guid(iid) {
        Some(g) if g == IID_IUNKNOWN || g == IID_IENUMSHELLITEMS => {
            e_add_ref(nt_types::narrow(this));
            write_ptr(out, this);
            S_OK
        }
        _ => {
            write_ptr(out, 0);
            E_NOINTERFACE
        }
    }
}

extern "system" fn e_add_ref(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    enumerator(this).map_or(0, |e| e.refs.fetch_add(1, Ordering::AcqRel) + 1)
}

extern "system" fn e_release(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let Some(e) = enumerator(this) else { return 0 };
    let n = e.refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if n == 0 {
        let arr = e.array;
        if ENUMS.remove(this).is_some() {
            a_release(nt_types::narrow(arr));
        }
    }
    n
}

/// `HRESULT Next(ULONG celt, IShellItem **rgelt, ULONG *pceltFetched)`.
extern "system" fn e_next(this: Ptr, count: u32, out: Ptr, fetched: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    let fetched = nt_types::wide(fetched);
    if out == 0 || (count > 1 && fetched == 0) {
        return E_POINTER;
    }
    let Some(e) = enumerator(this) else { return E_POINTER };
    let Some(arr) = array(e.array) else { return E_UNEXPECTED };
    let paths = &arr.paths;
    let mut n = 0u32;
    while n < count && (e.at.get() as usize) < paths.len() {
        let Some(i) = new_item(&paths[e.at.get() as usize]) else { break };
        GuestPtr::<Ptr>::new(out).add(n as usize).write(nt_types::narrow(i));
        e.at.set(e.at.get() + 1);
        n += 1;
    }
    if fetched != 0 {
        write_u32(fetched, n);
    }
    if n == count { S_OK } else { S_FALSE }
}

extern "system" fn e_skip(this: Ptr, count: u32) -> u32 {
    let this = nt_types::wide(this);
    let Some(e) = enumerator(this) else { return E_POINTER };
    let Some(arr) = array(e.array) else { return E_UNEXPECTED };
    let len = arr.paths.len() as u32;
    let to = e.at.get().saturating_add(count);
    e.at.set(to.min(len));
    if to <= len { S_OK } else { S_FALSE }
}

extern "system" fn e_reset(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let Some(e) = enumerator(this) else { return E_POINTER };
    e.at.set(0);
    S_OK
}

extern "system" fn e_clone(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return E_POINTER;
    }
    let Some(e) = enumerator(this) else {
        write_ptr(out, 0);
        return E_POINTER;
    };
    give_enum(out, e.array, e.at.get())
}
