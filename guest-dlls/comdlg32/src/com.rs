//! `CLSID_FileOpenDialog` and `CLSID_FileSaveDialog` (D753 §4): one object
//! with `IFileOpenDialog` or `IFileSaveDialog` (and the `IFileDialog`,
//! `IModalWindow` and `IUnknown` they derive from) at its address,
//! `IFileDialogCustomize` 8 bytes on and `IOleWindow` 16 bytes on, over
//! the [`file`] engine; and the class factory. What it hands out for the
//! choice is in [`items`](crate::items).
//!
//! The dialogs are owned by a `handles::HandleTable` (D682 item 6). A method
//! has a [`DialogRef`], which finds the object there at each step (a stale
//! `this` finds nothing) and reaches its state with [`DialogRef::with`],
//! for a step that calls neither the program nor user32.

use alloc::boxed::Box;
use core::cell::RefCell;
use core::sync::atomic::{AtomicU32, Ordering};

use commdlg::name;
use guest_common::atomic::Atomic;
use guest_common::com::{IFileDialogControlEvents, IFileDialogEvents};
use guest_common::handles::HandleTable;
use nt_types::Ptr;
use nt_types::abi::{
    ComdlgFilterSpec, Guid, IClassFactoryVtbl, IFileDialogCustomizeVtbl, IFileOpenDialogVtbl, IFileSaveDialogVtbl,
    IOleWindowVtbl, IUnknownVtbl,
};

use crate::file::{self, CDCS_ENABLED, CDCS_VISIBLE, Custom, Event, Form, Host, Item, Kind, List, Outcome, Spec};
use crate::handle::Hwnd;
use crate::imports::ProcessHeap;
use crate::items::{Array, PathItem, give_string, item_path};
use crate::object::{
    E_NOINTERFACE, E_OUTOFMEMORY, E_POINTER, Hr, IClassFactory, IFileDialog, IFileDialogCustomize, IID_ICLASSFACTORY,
    IID_IOLEWINDOW, IID_IUNKNOWN, IOleWindow, IPropertyStore, IShellItem, IShellItemArray, IUnknown, S_FALSE, S_OK,
    Vtable, cleared, given, hr, method_table, read_guid,
};
use crate::ptr::{self, GuestPtr, start_of};
use crate::text::{self, W};
use crate::window::{Dialog, Strings};

// HRESULTs.
pub const E_NOTIMPL: u32 = 0x8000_4001;
const E_FAIL: u32 = 0x8000_4005;
pub const E_UNEXPECTED: u32 = 0x8000_FFFF;
pub const E_INVALIDARG: u32 = 0x8007_0057;
const CLASS_E_NOAGGREGATION: u32 = 0x8004_0110;
const CLASS_E_CLASSNOTAVAILABLE: u32 = 0x8004_0111;
/// `HRESULT_FROM_WIN32(ERROR_CANCELLED)`: `Show` when the user cancels.
const CANCELLED: u32 = 0x8007_04C7;

const fn guid(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> Guid {
    Guid { data1, data2, data3, data4 }
}

const IID_IMODALWINDOW: Guid = guid(0xB4DB_1657, 0x70D7, 0x485E, [0x8E, 0x3E, 0x6F, 0xCB, 0x5A, 0x5C, 0x18, 0x02]);
const IID_IFILEDIALOG: Guid = guid(0x42F8_5136, 0xDB7E, 0x439C, [0x85, 0xF1, 0xE4, 0x07, 0x5D, 0x13, 0x5F, 0xC8]);
const IID_IFILEOPENDIALOG: Guid = guid(0xD57C_7288, 0xD4AD, 0x4768, [0xBE, 0x02, 0x9D, 0x96, 0x95, 0x32, 0xD9, 0x60]);
const IID_IFILESAVEDIALOG: Guid = guid(0x84BC_CD23, 0x5FDE, 0x4CDB, [0xAE, 0xA4, 0xAF, 0x64, 0xB8, 0x3D, 0x78, 0xAB]);
const IID_IFILEDIALOGCUSTOMIZE: Guid =
    guid(0xE6FD_D21A, 0x163F, 0x4975, [0x9C, 0x8C, 0xA6, 0x9F, 0x1B, 0xA3, 0x70, 0x34]);
const IID_IFILEDIALOGCONTROLEVENTS: Guid =
    guid(0x3611_6642, 0xD713, 0x4B97, [0x9B, 0x83, 0x74, 0x84, 0xA9, 0xD0, 0x04, 0x33]);
pub const IID_ISHELLITEM: Guid = guid(0x4382_6D1E, 0xE718, 0x42EE, [0xBC, 0x55, 0xA1, 0xE2, 0x61, 0xC3, 0x7B, 0xFE]);
pub const IID_ISHELLITEMARRAY: Guid =
    guid(0xB63E_A76D, 0x1F85, 0x456F, [0xA1, 0x9C, 0x48, 0x15, 0x9E, 0xFA, 0x85, 0x8B]);
pub const IID_IENUMSHELLITEMS: Guid =
    guid(0x7062_9033, 0xE363, 0x4A28, [0xA5, 0x67, 0x0D, 0xB7, 0x80, 0x06, 0xE6, 0xD7]);
const CLSID_FILEOPENDIALOG: Guid = guid(0xDC1C_5A9C, 0xE88A, 0x4DDE, [0xA5, 0xA1, 0x60, 0xF8, 0x2A, 0x20, 0xAE, 0xF7]);
const CLSID_FILESAVEDIALOG: Guid = guid(0xC0B4_E2F3, 0xBA21, 0x4773, [0x8D, 0xBA, 0x33, 0x5E, 0xC9, 0x46, 0xEB, 0x8B]);

// FOS_* (shobjidl.h).
const FOS_OVERWRITEPROMPT: u32 = 0x2;
const FOS_STRICTFILETYPES: u32 = 0x4;
const FOS_NOCHANGEDIR: u32 = 0x8;
const FOS_PICKFOLDERS: u32 = 0x20;
const FOS_NOVALIDATE: u32 = 0x100;
const FOS_ALLOWMULTISELECT: u32 = 0x200;
const FOS_PATHMUSTEXIST: u32 = 0x800;
const FOS_FILEMUSTEXIST: u32 = 0x1000;
const FOS_CREATEPROMPT: u32 = 0x2000;
const FOS_NOREADONLYRETURN: u32 = 0x8000;
const FOS_FORCESHOWHIDDEN: u32 = 0x1000_0000;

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
    vtbl: Atomic<GuestPtr<IClassFactoryVtbl>>,
    save: bool,
}

static OPEN_FACTORY: Factory = Factory { vtbl: Atomic::zero(), save: false };
static SAVE_FACTORY: Factory = Factory { vtbl: Atomic::zero(), save: true };

impl Factory {
    /// The factory as the program has it.
    fn interface(&'static self) -> GuestPtr<IClassFactory> {
        static VTBL: Vtable<IClassFactoryVtbl> = Vtable::new();
        self.vtbl.store(VTBL.get(|| {
            method_table!(IClassFactoryVtbl, IClassFactory => FactoryRef {
                create_instance(outer: GuestPtr<IUnknown>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>);
                lock_server(lock: u32);
            })
        }));
        self.at()
    }

    fn at(&'static self) -> GuestPtr<IClassFactory> {
        start_of(core::slice::from_ref(self)).cast()
    }
}

/// A program's pointer to a class factory.
struct FactoryRef(GuestPtr<IClassFactory>);

impl FactoryRef {
    fn of(this: GuestPtr<IClassFactory>) -> FactoryRef {
        FactoryRef(this)
    }

    fn query_interface(self, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> Hr {
        let out = given(out)?;
        let known = read_guid(iid).is_some_and(|g| g == IID_IUNKNOWN || g == IID_ICLASSFACTORY);
        out.write(if known { self.0.cast() } else { GuestPtr::null() });
        if known { Ok(S_OK) } else { Err(E_NOINTERFACE) }
    }

    fn add_ref(self) -> u32 {
        2
    }

    fn release(self) -> u32 {
        1
    }

    fn create_instance(self, outer: GuestPtr<IUnknown>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> Hr {
        let out = cleared(out)?;
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION);
        }
        let save = self.0 == SAVE_FACTORY.at();
        let dialog = DialogRef::create(save).ok_or(E_OUTOFMEMORY)?;
        let r = dialog.query_interface(iid, out);
        dialog.release();
        r
    }

    /// Locks change nothing: comdlg32 is never unloaded (D760).
    fn lock_server(self, _lock: u32) -> Hr {
        Ok(S_OK)
    }
}

/// `DllGetClassObject`: the factory of either class (IClassFactory or
/// IUnknown).
pub fn get_class_object(clsid: GuestPtr<Guid>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    hr(class_object(clsid, iid, out))
}

fn class_object(clsid: GuestPtr<Guid>, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> Hr {
    let out = cleared(out)?;
    let (Some(class), Some(iid)) = (read_guid(clsid), read_guid(iid)) else { return Err(E_POINTER) };
    let factory = match class {
        c if c == CLSID_FILEOPENDIALOG => &OPEN_FACTORY,
        c if c == CLSID_FILESAVEDIALOG => &SAVE_FACTORY,
        _ => return Err(CLASS_E_CLASSNOTAVAILABLE),
    };
    if iid != IID_IUNKNOWN && iid != IID_ICLASSFACTORY {
        return Err(E_NOINTERFACE);
    }
    out.write(factory.interface().cast());
    Ok(S_OK)
}

// ------------------------------------------------------------ the dialog object

/// A file dialog as the program sees it: the addresses of its three method
/// tables, each 8 bytes on from the last, which the program's interface
/// pointers point at.
#[repr(C)]
struct FileDialog {
    dialog: u64,
    customize: u64,
    window: u64,
    refs: AtomicU32,
    state: RefCell<State>,
}

/// An interface of a [`FileDialog`], `AT` bytes into it.
trait Part {
    const AT: u64;
}

impl Part for IFileDialog {
    const AT: u64 = 0;
}

impl Part for IFileDialogCustomize {
    const AT: u64 = core::mem::offset_of!(FileDialog, customize) as u64;
}

impl Part for IOleWindow {
    const AT: u64 = core::mem::offset_of!(FileDialog, window) as u64;
}

/// An event sink that `Advise` took, or one that is being called: it has a
/// reference to each of the sink's interfaces, released when this is dropped.
struct Sink {
    cookie: u32,
    events: GuestPtr<IFileDialogEvents>,
    /// NULL when it has none.
    controls: GuestPtr<IFileDialogControlEvents>,
}

impl Sink {
    fn has_controls(&self) -> bool {
        !self.controls.is_null()
    }
}

impl Drop for Sink {
    fn drop(&mut self) {
        self.events.release();
        self.controls.release();
    }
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
    sinks: [Option<Sink>; SINKS],
    next_cookie: u32,
    custom: List<Custom>,
    next_item: u16,
    places: List<W>,
    /// The dialog's window, from its first event to the end of `Show`.
    window: Option<Dialog>,
    showing: bool,
    result: Option<Outcome>,
}

impl State {
    /// The folder `Show` starts in; empty for the current directory.
    fn first_folder(&self) -> W {
        if !self.folder.is_empty() { self.folder.clone() } else { self.default_folder.clone() }
    }
}

static OBJECTS: HandleTable<Box<FileDialog, ProcessHeap>, 64, GuestPtr<IFileDialog>> = HandleTable::new();

/// The table of `IFileOpenDialog` or `IFileSaveDialog`: `IFileDialog`'s methods
/// and its own.
macro_rules! dialog_table {
    ($vtbl:ident { $( $own:tt )* }) => {
        method_table!($vtbl, IFileDialog => DialogRef {
            show(owner: Hwnd);
            set_file_types(count: u32, specs: GuestPtr<ComdlgFilterSpec>);
            set_file_type_index(i: u32);
            get_file_type_index(out: GuestPtr<u32>);
            advise(sink: GuestPtr<IFileDialogEvents>, cookie: GuestPtr<u32>);
            unadvise(cookie: u32);
            set_options(fos: u32);
            get_options(out: GuestPtr<u32>);
            set_default_folder(item: GuestPtr<IShellItem>);
            set_folder(item: GuestPtr<IShellItem>);
            get_folder(out: GuestPtr<GuestPtr<IShellItem>>);
            get_current_selection(out: GuestPtr<GuestPtr<IShellItem>>);
            set_file_name(name: GuestPtr<u16>);
            get_file_name(out: GuestPtr<GuestPtr<u16>>);
            set_title(title: GuestPtr<u16>);
            set_ok_button_label(label: GuestPtr<u16>);
            set_file_name_label(label: GuestPtr<u16>);
            get_result(out: GuestPtr<GuestPtr<IShellItem>>);
            add_place(item: GuestPtr<IShellItem>, at: u32);
            set_default_extension(ext: GuestPtr<u16>);
            close(code: u32);
            set_client_guid(guid: GuestPtr<Guid>);
            clear_client_data();
            set_filter(filter: GuestPtr<IUnknown>);
            $( $own )*
        })
    };
}

/// A program's pointer to a file dialog, by the address of its object, good or
/// not: each step looks the object up.
#[derive(Clone, Copy)]
pub struct DialogRef(GuestPtr<IFileDialog>);

impl DialogRef {
    /// The dialog whose interface `I` is at `this`.
    fn of<I: Part>(this: GuestPtr<I>) -> DialogRef {
        DialogRef(GuestPtr::new(this.addr().wrapping_sub(I::AT)))
    }

    fn interface<I: Part>(self) -> GuestPtr<I> {
        GuestPtr::new(self.0.addr() + I::AT)
    }

    /// A new dialog with one reference; `None` when as many as there can be are
    /// alive.
    fn create(save: bool) -> Option<DialogRef> {
        static OPEN: Vtable<IFileOpenDialogVtbl> = Vtable::new();
        static SAVE: Vtable<IFileSaveDialogVtbl> = Vtable::new();
        static WINDOW: Vtable<IOleWindowVtbl> = Vtable::new();
        let dialog = if save {
            let made = SAVE.get(|| {
                dialog_table!(IFileSaveDialogVtbl {
                    set_save_as_item(item: GuestPtr<IShellItem>);
                    set_properties(store: GuestPtr<IPropertyStore>);
                    set_collected_properties(list: GuestPtr<IUnknown>, append: u32);
                    get_properties(out: GuestPtr<GuestPtr<IPropertyStore>>);
                    apply_properties(
                        item: GuestPtr<IShellItem>,
                        store: GuestPtr<IPropertyStore>,
                        window: Hwnd,
                        sink: GuestPtr<IUnknown>
                    );
                })
            });
            made.addr()
        } else {
            let made = OPEN.get(|| {
                dialog_table!(IFileOpenDialogVtbl {
                    get_results(out: GuestPtr<GuestPtr<IShellItemArray>>);
                    get_selected_items(out: GuestPtr<GuestPtr<IShellItemArray>>);
                })
            });
            made.addr()
        };
        let window = WINDOW.get(|| {
            method_table!(IOleWindowVtbl, IOleWindow => DialogRef {
                get_window(out: GuestPtr<Hwnd>);
                context_sensitive_help(enter: u32);
            })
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
            sinks: [const { None }; SINKS],
            next_cookie: 1,
            custom: file::list(),
            next_item: 0,
            places: file::list(),
            window: None,
            showing: false,
            result: None,
        };
        let object = FileDialog {
            dialog,
            customize: customize_table().addr(),
            window: window.addr(),
            refs: AtomicU32::new(1),
            state: RefCell::new(state),
        };
        OBJECTS.insert(Box::new_in(object, ProcessHeap::new())).ok().map(DialogRef)
    }

    /// The object, while it is alive.
    fn object<'a>(self) -> Option<&'a FileDialog> {
        OBJECTS.contains(self.0).then(|| ptr::leaked(self.0.cast()))
    }

    /// Run `f` on the object's state; `E_POINTER` for no object.
    fn with<R>(self, f: impl FnOnce(&mut State) -> R) -> Result<R, u32> {
        let d = self.object().ok_or(E_POINTER)?;
        let mut s = d.state.try_borrow_mut().map_err(|_| E_UNEXPECTED)?;
        Ok(f(&mut s))
    }

    /// Run `f` on the object's state, for a method that only sets some of it.
    fn set(self, f: impl FnOnce(&mut State)) -> Hr {
        self.with(f).map(|()| S_OK)
    }

    /// The dialog's window while it shows.
    fn shown(self) -> Option<Dialog> {
        self.with(|s| s.window.filter(|_| s.showing)).ok().flatten()
    }

    /// The dialog while it shows.
    fn form<'a>(self) -> Option<Form<'a>> {
        self.shown().and_then(file::form)
    }

    fn query_interface(self, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> Hr {
        let out = cleared(out)?;
        let g = read_guid(iid).ok_or(E_POINTER)?;
        let save = self.with(|s| s.save).map_err(|_| E_POINTER)?;
        let own = if save { IID_IFILESAVEDIALOG } else { IID_IFILEOPENDIALOG };
        let found = if [IID_IUNKNOWN, IID_IMODALWINDOW, IID_IFILEDIALOG, own].contains(&g) {
            self.interface::<IFileDialog>().cast()
        } else if g == IID_IFILEDIALOGCUSTOMIZE {
            self.interface::<IFileDialogCustomize>().cast()
        } else if g == IID_IOLEWINDOW {
            self.interface::<IOleWindow>().cast()
        } else {
            return Err(E_NOINTERFACE);
        };
        self.add_ref();
        out.write(found);
        Ok(S_OK)
    }

    /// The references there are then; 0 for no object.
    fn add_ref(self) -> u32 {
        self.object().map_or(0, |d| d.refs.fetch_add(1, Ordering::AcqRel) + 1)
    }

    fn release(self) -> u32 {
        let Some(d) = self.object() else { return 0 };
        let n = d.refs.fetch_sub(1, Ordering::AcqRel) - 1;
        if n == 0 {
            // Its sinks are released with it, no longer in the table.
            drop(OBJECTS.remove(self.0));
        }
        n
    }
}

/// A string argument; empty for NULL.
fn arg(p: GuestPtr<u16>) -> W {
    text::read(p)
}

/// The path of an item that a method is given.
fn path_of(item: GuestPtr<IShellItem>) -> Result<W, u32> {
    item_path(item).ok_or(E_INVALIDARG)
}

// ---- IModalWindow and IFileDialog

impl DialogRef {
    /// `HRESULT Show(HWND hwndOwner)`.
    fn show(self, owner: Hwnd) -> Hr {
        let spec = self.with(|s| {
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
            spec.folder = s.first_folder();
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
            Some(spec)
        })?;
        let spec = spec.ok_or(E_UNEXPECTED)?;
        self.add_ref();
        let ended = file::run(spec, Host::Com(self));
        let r = self.with(|s| {
            s.showing = false;
            s.window = None;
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
        self.release();
        r
    }

    /// `HRESULT SetFileTypes(UINT cFileTypes, const COMDLG_FILTERSPEC *)`:
    /// once, before `Show`.
    fn set_file_types(self, count: u32, specs: GuestPtr<ComdlgFilterSpec>) -> Hr {
        if count == 0 || specs.is_null() {
            return Err(E_INVALIDARG);
        }
        let mut filters = file::list();
        for i in 0..count as usize {
            let sp = specs.add(i).read();
            let string = |p: Ptr| arg(GuestPtr::new(nt_types::wide(p)));
            filters.push((string(sp.name), string(sp.spec)));
        }
        self.with(|s| {
            if s.filters_set || s.showing {
                return Err(E_UNEXPECTED);
            }
            s.filters = filters;
            s.filters_set = true;
            Ok(S_OK)
        })?
    }

    /// `HRESULT SetFileTypeIndex(UINT iFileType)`: one-based.
    fn set_file_type_index(self, i: u32) -> Hr {
        let i = i.saturating_sub(1) as usize;
        let shown = self.shown();
        let r = self.set(|s| s.filter = i);
        if let Some(h) = shown {
            h.combo(file::CMB1).select(Some(i));
            if let Some(form) = file::form(h) {
                form.set_filter(i);
            }
        }
        r
    }

    /// `HRESULT GetFileTypeIndex(UINT *piFileType)`: one-based.
    fn get_file_type_index(self, out: GuestPtr<u32>) -> Hr {
        let out = given(out)?;
        let shown = self.form().map(|f| f.state.borrow().spec.filter);
        let stored = self.with(|s| s.filter)?;
        out.write(shown.unwrap_or(stored) as u32 + 1);
        Ok(S_OK)
    }

    /// `HRESULT Advise(IFileDialogEvents *, DWORD *pdwCookie)`.
    fn advise(self, events: GuestPtr<IFileDialogEvents>, cookie: GuestPtr<u32>) -> Hr {
        if events.is_null() || cookie.is_null() {
            return Err(E_INVALIDARG);
        }
        if self.object().is_none() {
            return Err(E_POINTER);
        }
        // The control events, if the sink has them.
        let mut controls = GuestPtr::null();
        let mut iid = IID_IFILEDIALOGCONTROLEVENTS;
        if events.query_interface(GuestPtr::of(&mut iid).cast(), GuestPtr::of(&mut controls)) != S_OK {
            controls = GuestPtr::null();
        }
        events.add_ref();
        let sink = Sink { cookie: 0, events, controls };
        // The sink is handed back when there is no room, to be released once
        // the state is no longer borrowed.
        let kept = self.with(|s| {
            let Some(free) = s.sinks.iter_mut().find(|x| x.is_none()) else { return Err(sink) };
            let cookie = s.next_cookie;
            s.next_cookie = s.next_cookie.wrapping_add(1).max(1);
            free.insert(sink).cookie = cookie;
            Ok(cookie)
        });
        match kept {
            Ok(Ok(c)) => {
                cookie.write(c);
                Ok(S_OK)
            }
            _ => Err(E_OUTOFMEMORY),
        }
    }

    /// `HRESULT Unadvise(DWORD dwCookie)`.
    fn unadvise(self, cookie: u32) -> Hr {
        let sink = self.with(|s| {
            let has = |x: &Option<Sink>| x.as_ref().is_some_and(|x| x.cookie == cookie);
            s.sinks.iter_mut().find(|x| has(x)).and_then(Option::take)
        })?;
        // Released here, the state no longer borrowed.
        sink.map(|_| S_OK).ok_or(E_INVALIDARG)
    }

    /// Folders are file-system folders here whether `FOS_FORCEFILESYSTEM` is
    /// asked for or not.
    fn set_options(self, fos: u32) -> Hr {
        self.set(|s| s.options = fos)
    }

    fn get_options(self, out: GuestPtr<u32>) -> Hr {
        let out = given(out)?;
        out.write(self.with(|s| s.options)?);
        Ok(S_OK)
    }

    fn set_default_folder(self, item: GuestPtr<IShellItem>) -> Hr {
        let p = path_of(item)?;
        self.set(|s| s.default_folder = p)
    }

    /// `HRESULT SetFolder(IShellItem *)`: the folder `Show` starts in; while
    /// the dialog shows, it goes there.
    fn set_folder(self, item: GuestPtr<IShellItem>) -> Hr {
        let p = path_of(item)?;
        if let Some(h) = self.shown() {
            if let Some(form) = file::form(h) {
                form.go(&p);
            }
            return Ok(S_OK);
        }
        self.set(|s| s.folder = p)
    }

    /// `HRESULT GetFolder(IShellItem **)`: the folder shown, or the one `Show`
    /// would start in.
    fn get_folder(self, out: GuestPtr<GuestPtr<IShellItem>>) -> Hr {
        let out = cleared(out)?;
        let p = match self.form() {
            Some(form) => form.state.borrow().folder.clone(),
            None => match self.with(|s| s.first_folder())? {
                p if p.is_empty() => file::current_dir(),
                p => p,
            },
        };
        if p.is_empty() {
            return Err(E_FAIL);
        }
        PathItem::new(&p)?.give(out)
    }

    /// `HRESULT GetCurrentSelection(IShellItem **)`.
    fn get_current_selection(self, out: GuestPtr<GuestPtr<IShellItem>>) -> Hr {
        let out = cleared(out)?;
        let form = self.form().ok_or(E_FAIL)?;
        PathItem::new(form.current_selection().first().ok_or(E_FAIL)?)?.give(out)
    }

    fn set_file_name(self, name: GuestPtr<u16>) -> Hr {
        let n = arg(name);
        if let Some(h) = self.shown() {
            file::set_typed_name(h, &n);
        }
        self.set(|s| s.name = n)
    }

    /// `HRESULT GetFileName(LPWSTR *)`: the text in the name field.
    fn get_file_name(self, out: GuestPtr<GuestPtr<u16>>) -> Hr {
        let out = given(out)?;
        let n = match self.shown() {
            Some(h) => file::typed_name(h),
            None => self.with(|s| s.name.clone())?,
        };
        give_string(out, &n)
    }

    fn set_title(self, title: GuestPtr<u16>) -> Hr {
        let t = arg(title);
        if let Some(h) = self.shown() {
            h.set_title(&t);
        }
        self.set(|s| s.title = t)
    }

    fn set_ok_button_label(self, label: GuestPtr<u16>) -> Hr {
        let t = arg(label);
        if let Some(h) = self.shown() {
            h.item(file::IDOK).set_text(&t);
        }
        self.set(|s| s.ok_label = t)
    }

    fn set_file_name_label(self, label: GuestPtr<u16>) -> Hr {
        let t = arg(label);
        if let Some(h) = self.shown() {
            h.item(file::STC3).set_text(&t);
        }
        self.set(|s| s.name_label = t)
    }

    /// The paths chosen; `E_UNEXPECTED` before there is a choice.
    fn chosen(self) -> Result<List<W>, u32> {
        self.with(|s| s.result.as_ref().map(|o| o.paths.clone()))?.ok_or(E_UNEXPECTED)
    }

    /// `HRESULT GetResult(IShellItem **)`: the choice (the first of a
    /// multiple one).
    fn get_result(self, out: GuestPtr<GuestPtr<IShellItem>>) -> Hr {
        let out = cleared(out)?;
        PathItem::new(self.chosen()?.first().ok_or(E_UNEXPECTED)?)?.give(out)
    }

    fn add_place(self, item: GuestPtr<IShellItem>, _at: u32) -> Hr {
        let p = path_of(item)?;
        self.set(|s| s.places.push(p))
    }

    /// NULL is none: no extension is added then.
    fn set_default_extension(self, ext: GuestPtr<u16>) -> Hr {
        let e = (!ext.is_null()).then(|| file::undotted(arg(ext)));
        if let Some(form) = self.form() {
            form.state.borrow_mut().spec.def_ext = e.clone();
        }
        self.set(|s| s.def_ext = e)
    }

    /// `HRESULT Close(HRESULT hr)`: end the dialog; `Show` answers `hr`.
    fn close(self, code: u32) -> Hr {
        let h = self.shown().ok_or(E_UNEXPECTED)?;
        if let Some(form) = file::form(h) {
            form.close(code);
        }
        Ok(S_OK)
    }

    fn set_client_guid(self, _guid: GuestPtr<Guid>) -> Hr {
        self.set(|_| ())
    }

    fn clear_client_data(self) -> Hr {
        self.set(|_| ())
    }

    fn set_filter(self, _filter: GuestPtr<IUnknown>) -> Hr {
        crate::not_built(0x10, b"IFileDialog::SetFilter (deprecated)");
        Err(E_NOTIMPL)
    }

    // ---- IFileOpenDialog

    /// `HRESULT GetResults(IShellItemArray **)`.
    fn get_results(self, out: GuestPtr<GuestPtr<IShellItemArray>>) -> Hr {
        let out = cleared(out)?;
        Array::new(self.chosen()?)?.give(out)
    }

    /// `HRESULT GetSelectedItems(IShellItemArray **)`.
    fn get_selected_items(self, out: GuestPtr<GuestPtr<IShellItemArray>>) -> Hr {
        let out = cleared(out)?;
        Array::new(self.form().ok_or(E_UNEXPECTED)?.current_selection())?.give(out)
    }

    // ---- IFileSaveDialog

    /// `HRESULT SetSaveAsItem(IShellItem *)`: its folder and name.
    fn set_save_as_item(self, item: GuestPtr<IShellItem>) -> Hr {
        let p = path_of(item)?;
        self.set(|s| {
            s.folder = text::of(name::parent(&p));
            s.name = text::of(name::file_name(&p));
        })
    }

    fn no_properties(self) -> Hr {
        crate::not_built(0x20, b"IFileSaveDialog's property-store methods");
        Err(E_NOTIMPL)
    }

    fn set_properties(self, _store: GuestPtr<IPropertyStore>) -> Hr {
        self.no_properties()
    }

    fn set_collected_properties(self, _list: GuestPtr<IUnknown>, _append: u32) -> Hr {
        self.no_properties()
    }

    fn get_properties(self, out: GuestPtr<GuestPtr<IPropertyStore>>) -> Hr {
        let _ = cleared(out);
        self.no_properties()
    }

    fn apply_properties(
        self,
        _item: GuestPtr<IShellItem>,
        _store: GuestPtr<IPropertyStore>,
        _window: Hwnd,
        _sink: GuestPtr<IUnknown>,
    ) -> Hr {
        self.no_properties()
    }

    // ---- IOleWindow

    /// `HRESULT GetWindow(HWND *)`: the dialog while it shows, else `E_FAIL`
    /// (inferred).
    fn get_window(self, out: GuestPtr<Hwnd>) -> Hr {
        let out = given(out)?;
        let shown = self.shown();
        out.write(shown.map_or(Hwnd::NULL, Dialog::hwnd));
        shown.map(|_| S_OK).ok_or(E_FAIL)
    }

    fn context_sensitive_help(self, _enter: u32) -> Hr {
        Err(E_NOTIMPL)
    }
}

// ---- IFileDialogCustomize

fn customize_table() -> GuestPtr<IFileDialogCustomizeVtbl> {
    static VTBL: Vtable<IFileDialogCustomizeVtbl> = Vtable::new();
    VTBL.get(|| {
        method_table!(IFileDialogCustomizeVtbl, IFileDialogCustomize => DialogRef {
            enable_open_drop_down(id: u32);
            add_menu(id: u32, label: GuestPtr<u16>);
            add_push_button(id: u32, label: GuestPtr<u16>);
            add_combo_box(id: u32);
            add_radio_button_list(id: u32);
            add_check_button(id: u32, label: GuestPtr<u16>, checked: u32);
            add_edit_box(id: u32, text: GuestPtr<u16>);
            add_separator(id: u32);
            add_text(id: u32, text: GuestPtr<u16>);
            set_control_label(id: u32, label: GuestPtr<u16>);
            get_control_state(id: u32, out: GuestPtr<u32>);
            set_control_state(id: u32, state: u32);
            get_edit_box_text(id: u32, out: GuestPtr<GuestPtr<u16>>);
            set_edit_box_text(id: u32, text: GuestPtr<u16>);
            get_check_button_state(id: u32, out: GuestPtr<u32>);
            set_check_button_state(id: u32, on: u32);
            add_control_item(id: u32, item: u32, label: GuestPtr<u16>);
            remove_control_item(id: u32, item: u32);
            remove_all_control_items(id: u32);
            get_control_item_state(id: u32, item: u32, out: GuestPtr<u32>);
            set_control_item_state(id: u32, item: u32, state: u32);
            get_selected_control_item(id: u32, out: GuestPtr<u32>);
            set_selected_control_item(id: u32, item: u32);
            start_visual_group(id: u32, label: GuestPtr<u16>);
            end_visual_group();
            make_prominent(id: u32);
            set_control_item_text(id: u32, item: u32, label: GuestPtr<u16>);
        })
    })
}

/// One of the program's controls, as [`DialogRef::find`] finds it.
#[derive(Clone, Copy)]
struct Found {
    dialog: DialogRef,
    index: usize,
    kind: Kind,
    /// The dialog that shows it, if any.
    shown: Option<Dialog>,
}

impl Found {
    /// The window ID of the control.
    fn wid(self) -> u16 {
        file::CUSTOM_BASE + self.index as u16
    }

    /// The window ID of the label beside it: a combo box's or an edit's.
    fn label_wid(self) -> u16 {
        file::LABEL_BASE + self.index as u16
    }

    /// Run `f` on what is known of the control.
    fn with<R>(self, f: impl FnOnce(&mut Custom) -> R) -> Result<R, u32> {
        self.dialog.with(|s| f(&mut s.custom[self.index]))
    }

    fn set(self, f: impl FnOnce(&mut Custom)) -> Hr {
        self.with(f).map(|()| S_OK)
    }

    /// `E_INVALIDARG` when it is of another kind.
    fn of_kind(self, kind: Kind) -> Result<Found, u32> {
        if self.kind == kind { Ok(self) } else { Err(E_INVALIDARG) }
    }

    /// `E_INVALIDARG` when it has no items.
    fn with_items(self) -> Result<Found, u32> {
        if matches!(self.kind, Kind::Combo | Kind::Radio) { Ok(self) } else { Err(E_INVALIDARG) }
    }

    /// `E_INVALIDARG` when items cannot come and go: a radio list's do so
    /// before `Show` only (inferred).
    fn with_changing_items(self) -> Result<Found, u32> {
        self.with_items()
            .and_then(|c| if c.kind == Kind::Radio && c.shown.is_some() { Err(E_INVALIDARG) } else { Ok(c) })
    }
}

impl DialogRef {
    /// Add a control of `kind`: before `Show` only (inferred), its ID unused.
    fn add_control(self, id: u32, kind: Kind, label: W, checked: bool) -> Hr {
        self.with(|s| {
            if s.showing {
                return Err(E_UNEXPECTED);
            }
            if s.custom.iter().any(|c| c.id == id) || s.custom.len() >= 0x400 {
                return Err(E_INVALIDARG);
            }
            let state = CDCS_ENABLED | CDCS_VISIBLE;
            s.custom.push(Custom { id, kind, label, state, checked, items: file::list(), selected: None });
            Ok(S_OK)
        })?
    }

    /// The control `id`; `E_INVALIDARG` for none.
    fn find(self, id: u32) -> Result<Found, u32> {
        let shown = self.shown();
        let at = self.with(|s| s.custom.iter().position(|c| c.id == id).map(|i| (i, s.custom[i].kind)))?;
        let (index, kind) = at.ok_or(E_INVALIDARG)?;
        Ok(Found { dialog: self, index, kind, shown })
    }

    fn no_menus(self) -> Hr {
        crate::not_built(0x40, b"IFileDialogCustomize::EnableOpenDropDown and AddMenu");
        Err(E_NOTIMPL)
    }

    fn enable_open_drop_down(self, _id: u32) -> Hr {
        self.no_menus()
    }

    fn add_menu(self, _id: u32, _label: GuestPtr<u16>) -> Hr {
        self.no_menus()
    }

    fn add_push_button(self, id: u32, label: GuestPtr<u16>) -> Hr {
        self.add_control(id, Kind::Push, arg(label), false)
    }

    fn add_combo_box(self, id: u32) -> Hr {
        self.add_control(id, Kind::Combo, text::new(), false)
    }

    fn add_radio_button_list(self, id: u32) -> Hr {
        self.add_control(id, Kind::Radio, text::new(), false)
    }

    fn add_check_button(self, id: u32, label: GuestPtr<u16>, checked: u32) -> Hr {
        self.add_control(id, Kind::Check, arg(label), checked != 0)
    }

    fn add_edit_box(self, id: u32, text: GuestPtr<u16>) -> Hr {
        self.add_control(id, Kind::Edit, arg(text), false)
    }

    fn add_separator(self, id: u32) -> Hr {
        self.add_control(id, Kind::Separator, text::new(), false)
    }

    fn add_text(self, id: u32, text: GuestPtr<u16>) -> Hr {
        self.add_control(id, Kind::Text, arg(text), false)
    }

    fn start_visual_group(self, id: u32, label: GuestPtr<u16>) -> Hr {
        self.add_control(id, Kind::Group, arg(label), false)
    }

    fn end_visual_group(self) -> Hr {
        self.set(|_| ())
    }

    fn make_prominent(self, id: u32) -> Hr {
        self.with(|s| if s.custom.iter().any(|c| c.id == id) { Ok(S_OK) } else { Err(E_INVALIDARG) })?
    }

    fn set_control_label(self, id: u32, label: GuestPtr<u16>) -> Hr {
        let c = self.find(id)?;
        let t = arg(label);
        if c.kind == Kind::Edit {
            return self.set(|_| ());
        }
        if let Some(h) = c.shown {
            h.item(if c.kind == Kind::Combo { c.label_wid() } else { c.wid() }).set_text(&t);
        }
        c.set(|c| c.label = t)
    }

    fn get_control_state(self, id: u32, out: GuestPtr<u32>) -> Hr {
        let out = given(out)?;
        let state = self.with(|s| s.custom.iter().find(|c| c.id == id).map(|c| c.state))?;
        out.write(state.ok_or(E_INVALIDARG)?);
        Ok(S_OK)
    }

    fn set_control_state(self, id: u32, state: u32) -> Hr {
        let c = self.find(id)?;
        let items = c.with(|c| {
            c.state = state & (CDCS_ENABLED | CDCS_VISIBLE);
            c.items.clone()
        });
        if let (Some(h), Ok(items)) = (c.shown, items) {
            file::apply_state(h, c.wid(), state);
            if matches!(c.kind, Kind::Combo | Kind::Edit) {
                file::apply_state(h, c.label_wid(), state | CDCS_ENABLED);
            }
            for it in items.iter() {
                file::apply_state(h, it.wid, if state & CDCS_VISIBLE != 0 { it.state } else { 0 });
            }
        }
        Ok(S_OK)
    }

    fn get_edit_box_text(self, id: u32, out: GuestPtr<GuestPtr<u16>>) -> Hr {
        let c = self.find(id)?.of_kind(Kind::Edit)?;
        let t = match c.shown {
            Some(h) => h.item(c.wid()).text(),
            None => c.with(|c| c.label.clone())?,
        };
        give_string(out, &t)
    }

    fn set_edit_box_text(self, id: u32, text: GuestPtr<u16>) -> Hr {
        let c = self.find(id)?.of_kind(Kind::Edit)?;
        let t = arg(text);
        if let Some(h) = c.shown {
            h.item(c.wid()).set_text(&t);
        }
        c.set(|c| c.label = t)
    }

    fn get_check_button_state(self, id: u32, out: GuestPtr<u32>) -> Hr {
        let out = given(out)?;
        let c = self.find(id)?.of_kind(Kind::Check)?;
        let on = match c.shown {
            Some(h) => h.item(c.wid()).is_checked(),
            None => c.with(|c| c.checked).unwrap_or(false),
        };
        out.write(u32::from(on));
        Ok(S_OK)
    }

    fn set_check_button_state(self, id: u32, on: u32) -> Hr {
        let c = self.find(id)?.of_kind(Kind::Check)?;
        if let Some(h) = c.shown {
            h.item(c.wid()).check(on != 0);
        }
        c.set(|c| c.checked = on != 0)
    }

    /// `HRESULT AddControlItem(DWORD dwIDCtl, DWORD dwIDItem, LPCWSTR
    /// pszLabel)`: an item of a combo box or a radio list.
    fn add_control_item(self, id: u32, item: u32, label: GuestPtr<u16>) -> Hr {
        let c = self.find(id)?.with_changing_items()?;
        let t = arg(label);
        self.with(|s| {
            let items = &mut s.custom[c.index].items;
            if items.iter().any(|it| it.id == item) {
                return Err(E_INVALIDARG);
            }
            let wid = file::ITEM_BASE + s.next_item;
            s.next_item = s.next_item.wrapping_add(1) & 0xFFF;
            items.push(Item { id: item, text: t.clone(), state: CDCS_ENABLED | CDCS_VISIBLE, wid });
            Ok(())
        })??;
        if let Some(h) = c.shown {
            h.combo(c.wid()).add(&t);
        }
        Ok(S_OK)
    }

    fn remove_control_item(self, id: u32, item: u32) -> Hr {
        let c = self.find(id)?.with_changing_items()?;
        let at = c.with(|c| {
            let at = c.items.iter().position(|it| it.id == item)?;
            c.items.remove(at);
            if c.selected == Some(item) {
                c.selected = None;
            }
            Some(at)
        })?;
        let at = at.ok_or(E_INVALIDARG)?;
        if let Some(h) = c.shown {
            h.combo(c.wid()).delete(at);
        }
        Ok(S_OK)
    }

    /// Learn: not implemented.
    fn remove_all_control_items(self, _id: u32) -> Hr {
        Err(E_NOTIMPL)
    }

    fn get_control_item_state(self, id: u32, item: u32, out: GuestPtr<u32>) -> Hr {
        let out = given(out)?;
        let state = self.with(|s| {
            let c = s.custom.iter().find(|c| c.id == id)?;
            c.items.iter().find(|it| it.id == item).map(|it| it.state)
        })?;
        out.write(state.ok_or(E_INVALIDARG)?);
        Ok(S_OK)
    }

    fn set_control_item_state(self, id: u32, item: u32, state: u32) -> Hr {
        let c = self.find(id)?;
        let wid = c.with(|c| {
            let it = c.items.iter_mut().find(|it| it.id == item)?;
            it.state = state & (CDCS_ENABLED | CDCS_VISIBLE);
            Some(it.wid)
        })?;
        let wid = wid.ok_or(E_INVALIDARG)?;
        if let Some(h) = c.shown
            && c.kind == Kind::Radio
        {
            file::apply_state(h, wid, state);
        }
        Ok(S_OK)
    }

    fn get_selected_control_item(self, id: u32, out: GuestPtr<u32>) -> Hr {
        let out = given(out)?;
        let c = self.find(id)?;
        let (items, stored) = c.with(|c| (c.items.clone(), c.selected)).map_err(|_| E_POINTER)?;
        let c = c.with_items()?;
        let selected = match c.shown {
            None => stored,
            Some(h) if c.kind == Kind::Combo => h.combo(c.wid()).selected().and_then(|i| items.get(i)).map(|it| it.id),
            Some(h) => items.iter().find(|it| h.item(it.wid).is_checked()).map(|it| it.id),
        };
        out.write(selected.ok_or(E_FAIL)?);
        Ok(S_OK)
    }

    fn set_selected_control_item(self, id: u32, item: u32) -> Hr {
        let c = self.find(id)?.with_items()?;
        let items = c.with(|c| {
            c.items.iter().any(|it| it.id == item).then(|| {
                c.selected = Some(item);
                c.items.clone()
            })
        })?;
        let items = items.ok_or(E_INVALIDARG)?;
        match c.shown {
            None => {}
            Some(h) if c.kind == Kind::Combo => {
                h.combo(c.wid()).select(Some(items.iter().position(|it| it.id == item).unwrap_or(0)));
            }
            Some(h) => items.iter().for_each(|it| h.item(it.wid).check(it.id == item)),
        }
        Ok(S_OK)
    }

    fn set_control_item_text(self, id: u32, item: u32, label: GuestPtr<u16>) -> Hr {
        let c = self.find(id)?;
        let t = arg(label);
        let found = c.with(|c| {
            let at = c.items.iter().position(|it| it.id == item)?;
            c.items[at].text = t.clone();
            Some((at, c.items[at].wid))
        })?;
        let (at, wid) = found.ok_or(E_INVALIDARG)?;
        match c.shown {
            None => {}
            Some(h) if c.kind == Kind::Combo => {
                let combo = h.combo(c.wid());
                let selected = combo.selected();
                combo.delete(at);
                combo.insert(at, &t);
                combo.select(selected);
            }
            Some(h) => h.item(wid).set_text(&t),
        }
        Ok(S_OK)
    }
}

// ------------------------------------------------------------ events

impl DialogRef {
    /// The engine's event, as the COM dialog's host: the program's sinks
    /// hear of it.
    pub fn notify(self, window: Dialog, e: Event) -> u32 {
        // The window is known from the first event (the initial folder's
        // OnFolderChange comes before InitDone), so GetWindow answers in it.
        let sinks = self.with(|s| {
            s.window = Some(window);
            s.sinks.each_ref().map(|x| x.as_ref().map(|x| x.cookie))
        });
        let Ok(sinks) = sinks else { return 0 };
        // Each sink is found as its turn comes, and held while it is called: a
        // program's method may Unadvise any of them (D1346).
        let mut events = sinks.into_iter().flatten().filter_map(|cookie| self.sink(cookie));
        let (dialog, customize) = (self.interface::<IFileDialog>(), self.interface::<IFileDialogCustomize>());
        match e {
            Event::FolderChanging(to) => {
                if to.is_empty() {
                    return 0;
                }
                let Ok(item) = PathItem::new(to) else { return 0 };
                let failed = |h: u32| h & 0x8000_0000 != 0;
                return u32::from(events.any(|s| failed(s.events.on_folder_changing(dialog, item.interface()))));
            }
            Event::FolderChange => events.for_each(|s| {
                s.events.on_folder_change(dialog);
            }),
            Event::SelChange => events.for_each(|s| {
                s.events.on_selection_change(dialog);
            }),
            Event::TypeChange(i) => {
                let _ = self.set(|st| st.filter = i);
                events.for_each(|s| {
                    s.events.on_type_change(dialog);
                });
            }
            Event::FileOk(o) => {
                let _ = self.set(|st| st.result = Some(o.clone()));
                if events.any(|s| s.events.on_file_ok(dialog) != S_OK) {
                    let _ = self.set(|st| st.result = None);
                    return 1;
                }
            }
            Event::Overwrite(path) => {
                let Some(s) = events.next() else { return 0 };
                let Ok(item) = PathItem::new(path) else { return 0 };
                let mut response = 0u32;
                let r = s.events.on_overwrite(dialog, item.interface(), GuestPtr::of(&mut response));
                return if r == S_OK { response.min(2) } else { 0 };
            }
            Event::Button(id) => events.filter(Sink::has_controls).for_each(|s| {
                s.controls.on_button_clicked(customize, id);
            }),
            Event::Check(id, on) => {
                self.update(id, |c| c.checked = on);
                events.filter(Sink::has_controls).for_each(|s| {
                    s.controls.on_check_button_toggled(customize, id, u32::from(on));
                });
            }
            Event::ItemSelected(id, item) => {
                self.update(id, |c| c.selected = Some(item));
                events.filter(Sink::has_controls).for_each(|s| {
                    s.controls.on_item_selected(customize, id, item);
                });
            }
            Event::InitDone | Event::Help => {}
        }
        0
    }

    /// The sink of `cookie` with a reference of its own, while the dialog has it.
    fn sink(self, cookie: u32) -> Option<Sink> {
        let found = |s: &mut State| {
            let sink = s.sinks.iter().flatten().find(|x| x.cookie == cookie)?;
            Some((sink.events, sink.controls))
        };
        let (events, controls) = self.with(found).ok()??;
        // Still the dialog's: nothing of the program's ran since.
        events.add_ref();
        controls.add_ref();
        Some(Sink { cookie, events, controls })
    }

    /// The user changed the program's control `id`: `change` what is known of
    /// it.
    fn update(self, id: u32, change: impl FnOnce(&mut Custom)) {
        let _ = self.set(|s| {
            if let Some(c) = s.custom.iter_mut().find(|c| c.id == id) {
                change(c);
            }
        });
    }
}
