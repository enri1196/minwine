//! Linked objects (P14, D1319, D1485): where their source is, and the
//! connection with it while it runs.
//!
//! The source's code runs in nearly every step. So nothing is held meanwhile,
//! and what was found out before is looked at again when it is written down.

use core::sync::atomic::{AtomicBool, Ordering};

use com::hr;
use guest_common::com::{
    Com, Guid, IAdviseSink, IBindCtx, IDataObject, IMoniker, IOleContainer, IOleLink, IOleObject, IPersist, IStorage,
    IUnknown, received,
};
use guest_common::object::{Answer, Called, FALSE, OK, Shared, Weak, check, create};
use guest_common::{class, implement};
use nt_types::abi::{FileTime, FormatEtc, StgMedium};
use ole_core::oleds::{self, FLAG_LINK, Ole};

use crate::base::{HEAP, Kept, Vector, Wide, append, cleared, now, place, taken, text, touch_object, wanted};
use crate::bind;
use crate::cache::{ALL_BUT_NODATA, Source};
use crate::embed::{Embedded, container_moniker};
use crate::imports::{self as k, ProcessHeap};
use crate::moniker::{component, memory_stream};
use crate::parse::{self, NULL_CLASS};
use crate::ptr::GuestPtr;
use crate::stamps::{self, go_to, read_rest};

const OLEUPDATE_ALWAYS: u32 = 1;
const OLEUPDATE_ONCALL: u32 = 3;
const EVENIFCLASSDIFF: u32 = 1;

/// A moniker that a link has.
type Name = Shared<Kept<IMoniker>>;

/// The running source of a link.
#[derive(Debug)]
pub struct Bound {
    object: Com<IUnknown>,
    pub ole: Option<Com<IOleObject>>,
    pub data: Option<Shared<Kept<IDataObject>>>,
    /// The connection of `IOleObject::Advise`, or 0.
    sink: u32,
    /// The container that is locked for as long.
    container: Option<Com<IOleContainer>>,
    left: AtomicBool,
}

class! { Bound in ProcessHeap { IUnknown }
    fn end(&self) {
        self.leave();
    }
}

impl Bound {
    /// End what `attach` began with the source and its container.
    fn leave(&self) {
        if self.left.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Some(o) = self.ole.as_ref().filter(|_| self.sink != 0) {
            let _ = o.ptr().unadvise(self.sink);
        }
        if let Some(c) = &self.container {
            let _ = c.ptr().lock_container(0);
        }
    }
}

/// A call that binds a link, by a number of its own on its thread's stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Call {
    thread: u32,
    mark: GuestPtr<u64>,
    number: u64,
}

impl Call {
    /// Whether what `thread` calls now, with its own number at `deeper`, is
    /// called from within this one. The source may have ended this one with a
    /// crash that the program caught. Then nothing took it out of the link, but
    /// its number is gone from the stack: other calls used the place since.
    fn encloses(&self, thread: u32, deeper: GuestPtr<u64>) -> bool {
        self.thread == thread && deeper.addr() < self.mark.addr() && self.mark.read() == self.number
    }
}

/// What a link knows of its source.
pub struct Link {
    /// From the document the link is in.
    relative: Option<Name>,
    absolute: Option<Name>,
    /// The class the source had when it was last bound.
    pub clsid: Guid,
    update: u32,
    /// When the link was last updated and checked, and the source changed.
    times: [u64; 3],
    bound: Option<Shared<Bound>>,
    /// How often it was given another source.
    turn: u32,
    /// The call that is binding it: its source's code runs.
    binding: Option<Call>,
    /// How many there were.
    calls: u64,
}

impl Default for Link {
    fn default() -> Link {
        Link {
            relative: None,
            absolute: None,
            clsid: NULL_CLASS,
            update: OLEUPDATE_ALWAYS,
            times: [0; 3],
            bound: None,
            turn: 0,
            binding: None,
            calls: 0,
        }
    }
}

/// A saved moniker: its class and its data.
fn moniker_of(b: &[u8]) -> Result<Name, u32> {
    Kept::new(component(memory_stream(b)?.ptr(), 0)?)
}

fn bytes_of(m: &Name) -> Result<Vector<u8>, u32> {
    let s = memory_stream(&[])?;
    check(parse::OleSaveToStream(m.ptr().base(), s.ptr()))?;
    go_to(s.ptr(), 0)?;
    read_rest(s.ptr())
}

/// The way from the document `container` to `absolute`, when there is one.
fn relative_to(container: Option<&Com<IMoniker>>, absolute: GuestPtr<IMoniker>) -> Result<Option<Name>, u32> {
    let Some(container) = container else { return Ok(None) };
    let mut m = GuestPtr::null();
    let answer = container.ptr().relative_path_to(absolute, GuestPtr::of(&mut m));
    // `MK_S_HIM`: only the whole moniker leads there.
    Com::from_raw(m).filter(|_| answer == hr::S_OK).map(Kept::new).transpose()
}

fn composed(container: &Com<IMoniker>, relative: &Name) -> Option<Com<IMoniker>> {
    received(|out| container.ptr().compose_with(relative.ptr(), 0, out)).ok()
}

/// The class an object says its data is of.
fn class_of(object: &Com<IUnknown>) -> Option<Guid> {
    let mut clsid = NULL_CLASS;
    let ole = object.query::<IOleObject>();
    let found = ole
        .and_then(|o| check(o.ptr().get_user_class_id(GuestPtr::of(&mut clsid))))
        .or_else(|_| object.query::<IPersist>().and_then(|p| check(p.ptr().get_class_id(GuestPtr::of(&mut clsid)))));
    found.is_ok().then_some(clsid)
}

/// The program's context, or one of our own.
fn context_of(context: GuestPtr<IBindCtx>) -> Result<Com<IBindCtx>, u32> {
    Com::of(context).map_or_else(bind::new_context, Ok)
}

fn changed_at(m: GuestPtr<IMoniker>) -> Result<u64, u32> {
    let mut t = FileTime::default();
    let context = bind::new_context()?;
    check(m.get_time_of_last_change(context.ptr(), GuestPtr::null(), GuestPtr::of(&mut t)))?;
    Ok(u64::from(t.high_date_time) << 32 | u64::from(t.low_date_time))
}

fn display_name(m: GuestPtr<IMoniker>) -> Result<Vector<u16>, u32> {
    let mut name = GuestPtr::null();
    let context = bind::new_context()?;
    check(m.get_display_name(context.ptr(), GuestPtr::null(), GuestPtr::of(&mut name)))?;
    text(place(&taken(name).ok_or(hr::E_UNEXPECTED)?))
}

impl Link {
    /// The link `storage` holds.
    pub fn load(storage: GuestPtr<IStorage>) -> Result<Link, u32> {
        let s = stamps::open_stream(storage, &Wide::from_str(oleds::OLE)?, stamps::READ)?;
        let b = read_rest(s.ptr())?;
        let ole = Ole::parse(&b)?;
        let l = ole.link.ok_or(hr::STG_E_INVALIDHEADER)?;
        Ok(Link {
            relative: l.relative.map(moniker_of).transpose()?,
            absolute: l.absolute.map(moniker_of).transpose()?,
            clsid: l.clsid,
            update: ole.update,
            times: l.times,
            ..Link::default()
        })
    }
}

impl Embedded {
    pub fn bound(&self) -> Option<Shared<Bound>> {
        let state = self.state.read();
        state.link.bound.clone()
    }

    /// Whether the link is bound to a source whose data object is `data`.
    fn is_bound_to(&self, data: &Shared<Kept<IDataObject>>) -> bool {
        self.bound().and_then(|b| b.data.clone()).is_some_and(|d| d.ptr() == data.ptr())
    }

    pub fn is_automatic(&self) -> bool {
        let state = self.state.read();
        state.link.update == OLEUPDATE_ALWAYS
    }

    fn container(&self) -> Option<Com<IMoniker>> {
        self.site().and_then(|s| container_moniker(s.ptr()))
    }

    /// The source's moniker: by the way from the document it is in, else the
    /// whole one.
    fn source(&self) -> Option<Com<IMoniker>> {
        let (relative, absolute) = {
            let state = self.state.read();
            (state.link.relative.clone(), state.link.absolute.clone())
        };
        let near = self.container().zip(relative).and_then(|(c, r)| composed(&c, &r));
        near.or_else(|| absolute.map(|m| m.com()))
    }

    pub fn set_source(&self, moniker: Option<Com<IMoniker>>, clsid: Guid) -> Result<(), u32> {
        self.unbind()?;
        let relative = match &moniker {
            Some(m) => relative_to(self.container().as_ref(), m.ptr())?,
            None => None,
        };
        let absolute = moniker.map(Kept::new).transpose()?;
        let old = {
            let mut state = self.state.write();
            state.kept.touch();
            let l = &mut state.link;
            l.clsid = clsid;
            l.turn += 1;
            (core::mem::replace(&mut l.absolute, absolute), core::mem::replace(&mut l.relative, relative))
        };
        drop(old);
        Ok(())
    }

    /// The document has another moniker, `now` or what the site says.
    pub fn container_moved(&self, now: Option<Com<IMoniker>>) -> Result<(), u32> {
        let container = now.or_else(|| self.container());
        let (absolute, turn) = {
            let state = self.state.read();
            (state.link.absolute.clone(), state.link.turn)
        };
        let Some(absolute) = absolute else { return Ok(()) };
        let mut relative = relative_to(container.as_ref(), absolute.ptr())?;
        {
            let mut state = self.state.write();
            // Another source has a way of its own by now.
            if state.link.turn == turn {
                state.kept.touch();
                core::mem::swap(&mut state.link.relative, &mut relative);
            }
        }
        drop(relative);
        Ok(())
    }

    /// `IOleLink::BindToSource`. From the source's code, while it is bound,
    /// it is `E_FAIL` (native run r2, from the source's `Advise`).
    pub fn bind(&self, flags: u32, context: GuestPtr<IBindCtx>) -> Answer {
        if self.bound().is_some() {
            return OK;
        }
        let mut mark = 0u64;
        let (thread, mark) = (k::GetCurrentThreadId(), GuestPtr::of(&mut mark));
        let own = {
            let mut state = self.state.write();
            if state.link.binding.is_some_and(|c| c.encloses(thread, mark)) {
                return Err(hr::E_FAIL);
            }
            state.link.calls += 1;
            let own = Call { thread, mark, number: state.link.calls };
            mark.write(own.number);
            state.link.binding = Some(own);
            own
        };
        let answer = self.bind_now(flags, context);
        let mut state = self.state.write();
        if state.link.binding == Some(own) {
            state.link.binding = None;
        }
        answer
    }

    fn bind_now(&self, flags: u32, context: GuestPtr<IBindCtx>) -> Answer {
        let (relative, absolute, clsid, turn) = {
            let state = self.state.read();
            let l = &state.link;
            (l.relative.clone(), l.absolute.clone(), l.clsid, l.turn)
        };
        // Learn's E_UNSPEC is an old name; that it is this one is inferred.
        let absolute = absolute.ok_or(hr::E_FAIL)?;
        let context = context_of(context)?;
        let to = |m: GuestPtr<IMoniker>| -> Result<Com<IUnknown>, u32> {
            wanted(|iid, out| m.bind_to_object(context.ptr(), GuestPtr::null(), iid, out))
        };
        let container = self.container();
        let near = container.as_ref().zip(relative.as_ref()).and_then(|(c, r)| composed(c, r));
        let first = near.and_then(|m| to(m.ptr()).ok().map(|o| (o, m)));
        let (object, absolute, relative) = match first {
            Some((object, m)) => (object, Kept::new(m)?, relative),
            None => {
                let object = to(absolute.ptr())?;
                let relative = relative_to(container.as_ref(), absolute.ptr())?;
                (object, absolute, relative)
            }
        };
        let class = class_of(&object).unwrap_or(clsid);
        if clsid != NULL_CLASS && class != clsid && flags & EVENIFCLASSDIFF == 0 {
            return Err(hr::OLE_E_CLASSDIFF);
        }
        if !self.attach(object, class, turn)? {
            return OK;
        }
        let mut names = (Some(absolute), relative);
        {
            let mut state = self.state.write();
            let l = &mut state.link;
            if l.turn == turn {
                core::mem::swap(&mut l.absolute, &mut names.0);
                core::mem::swap(&mut l.relative, &mut names.1);
            }
        }
        drop(names);
        self.follow()?;
        OK
    }

    /// `IOleLink::BindIfRunning`.
    fn bind_if_running(&self) -> Answer {
        if self.bound().is_some() {
            return OK;
        }
        let m = self.source().ok_or(hr::E_FAIL)?;
        let context = bind::new_context()?;
        match check(m.ptr().is_running(context.ptr(), GuestPtr::null(), GuestPtr::null())) {
            OK => self.bind(0, context.ptr()),
            answer => answer.and(FALSE),
        }
    }

    /// Connect with the running source. The program's code ran since the
    /// link was seen unbound, and runs here: false when it was bound
    /// meanwhile, and `MK_E_NOOBJECT` when it has another source (native run
    /// r2); this connection is undone then.
    fn attach(&self, object: Com<IUnknown>, clsid: Guid, turn: u32) -> Result<bool, u32> {
        let ole = object.query::<IOleObject>().ok();
        let data = object.query::<IDataObject>().ok().map(Kept::new).transpose()?;
        let mut sink = 0u32;
        if let Some(o) = &ole {
            // One without connections has nothing to tell.
            let _ = o.ptr().advise(self.watch.as_ptr(), GuestPtr::of(&mut sink));
        }
        let container = self.site().and_then(|s| received(|out| s.ptr().get_container(out)).ok());
        if let Some(c) = &container {
            let _ = c.ptr().lock_container(1);
        }
        let new = create(Bound { object, ole, data: data.clone(), sink, container, left: AtomicBool::new(false) })?;
        let late = {
            let mut state = self.state.write();
            let moved = state.link.turn != turn;
            let late = moved || state.link.bound.is_some();
            if !late {
                if state.link.clsid != clsid {
                    state.kept.touch();
                }
                state.link.clsid = clsid;
                state.link.bound = Some(new.clone());
            }
            late.then_some(moved)
        };
        if let Some(moved) = late {
            new.leave();
            return if moved { Err(hr::MK_E_NOOBJECT) } else { Ok(false) };
        }
        if let Some(d) = data {
            self.data.attach(d.ptr())?;
            // A sink's code may have let the source go.
            if !self.is_bound_to(&d) {
                self.data.detach(d.ptr())?;
            }
        }
        Ok(true)
    }

    /// An automatic link's caches are updated now, and with every change.
    fn follow(&self) -> Result<(), u32> {
        self.refresh_automatic()?;
        if let Some(d) = self.bound().and_then(|b| b.data.clone())
            && self.is_automatic()
        {
            self.cache.on_run(Source::Link(d.clone()))?;
            // The source's code, or another thread, may have ended it.
            if !self.is_bound_to(&d) || !self.is_automatic() {
                self.cache.on_stop(Some(d.ptr()))?;
            }
        }
        Ok(())
    }

    /// `IOleLink::UnbindSource`.
    pub fn unbind(&self) -> Result<(), u32> {
        let bound = {
            let mut state = self.state.write();
            state.link.bound.take()
        };
        let Some(b) = bound else { return Ok(()) };
        self.cache.on_stop(None)?;
        if let Some(d) = &b.data {
            self.data.detach(d.ptr())?;
        }
        b.leave();
        Ok(())
    }

    /// `IOleLink::Update`. A source that did not run before is let go again
    /// (inferred: Learn has the bind context keep it). One that cannot be
    /// bound to is the moniker's error, not Learn's
    /// `OLE_E_CANT_BINDTOSOURCE` (D1403).
    pub fn update(&self, context: GuestPtr<IBindCtx>) -> Answer {
        let ran = self.bound().is_some();
        self.bind(0, context)?;
        let answer = self.update_bound(context);
        if !ran {
            self.unbind()?;
        }
        answer
    }

    fn update_bound(&self, context: GuestPtr<IBindCtx>) -> Answer {
        let b = self.bound().ok_or(hr::OLE_E_CANT_BINDTOSOURCE)?;
        if !context.is_null() {
            check(context.register_object_bound(b.object.ptr()))?;
        }
        let data = b.data.as_ref().ok_or(hr::OLE_E_CANT_BINDTOSOURCE)?;
        let answer = self.cache.update(data.ptr(), ALL_BUT_NODATA)?;
        let source = self.source().and_then(|m| changed_at(m.ptr()).ok()).unwrap_or(0);
        let now = now();
        let mut state = self.state.write();
        state.kept.touch();
        state.link.times = [now, now, source];
        Ok(answer)
    }

    /// `IOleObject::IsUpToDate`.
    pub fn is_current(&self) -> Answer {
        let source = changed_at(self.source().ok_or(hr::MK_E_UNAVAILABLE)?.ptr())?;
        let now = now();
        let mut state = self.state.write();
        state.link.times[1] = now;
        if state.link.times[2] == source { OK } else { FALSE }
    }

    /// Write the link's part of the storage.
    pub fn save_link(&self, storage: GuestPtr<IStorage>) -> Result<(), u32> {
        self.container_moved(None)?;
        let (relative, absolute, clsid, update, times) = {
            let state = self.state.read();
            let l = &state.link;
            (l.relative.clone(), l.absolute.clone(), l.clsid, l.update, l.times)
        };
        let relative = relative.as_ref().map(bytes_of).transpose()?;
        let name = absolute.as_ref().and_then(|m| display_name(m.ptr()).ok());
        let absolute = absolute.as_ref().map(bytes_of).transpose()?;
        let mut display = Vector::new_in(HEAP);
        for c in name.iter().flatten() {
            append(&mut display, &c.to_le_bytes())?;
        }
        let link = oleds::Link {
            relative: relative.as_deref(),
            absolute: absolute.as_deref(),
            clsid,
            display_name: &display,
            times,
        };
        let b = Ole { flags: FLAG_LINK, update, reserved: None, link: Some(link) }.write(&HEAP)?;
        stamps::put_stream(storage, &Wide::from_str(oleds::OLE)?, &b)
    }

    /// The source says that its moniker is `name` now.
    fn source_moved(&self, name: Com<IMoniker>) -> Result<(), u32> {
        let relative = relative_to(self.container().as_ref(), name.ptr())?;
        let (before, turn) = {
            let state = self.state.read();
            (state.link.absolute.clone(), state.link.turn)
        };
        let same = before.is_some_and(|a| a.ptr().is_same_object(name.ptr()));
        let mut names = (Some(Kept::new(name)?), relative);
        {
            let mut state = self.state.write();
            // A link with another source by now does not hear of this one.
            if state.link.turn == turn {
                if !same {
                    state.kept.touch();
                }
                core::mem::swap(&mut state.link.absolute, &mut names.0);
                core::mem::swap(&mut state.link.relative, &mut names.1);
            }
        }
        drop(names);
        Ok(())
    }
}

implement! {
    IOleLink for Embedded {
        fn set_update_options(s, option: u32) {
            if !matches!(option, OLEUPDATE_ALWAYS | OLEUPDATE_ONCALL) {
                return Err(hr::E_INVALIDARG);
            }
            {
                let mut state = s.state.write();
                if state.link.update != option {
                    state.kept.touch();
                }
                state.link.update = option;
            }
            if option == OLEUPDATE_ALWAYS { s.follow()? } else { s.cache.on_stop(None)? }
            OK
        }

        fn get_update_options(s: Uncounted, out: GuestPtr<u32>) {
            if out.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            let update = {
                let state = s.state.read();
                state.link.update
            };
            out.write(update);
            OK
        }

        fn set_source_moniker(s: Uncounted, name: GuestPtr<IMoniker>, clsid: GuestPtr<Guid>) {
            let clsid = if clsid.is_null() { NULL_CLASS } else { clsid.read() };
            touch_object(name);
            let s = Called::of(s.shared());
            s.set_source(Com::of(name), clsid)?;
            OK
        }

        fn get_source_moniker(s: Uncounted, out: GuestPtr<GuestPtr<IMoniker>>) {
            cleared(out)?;
            let s = Called::of(s.shared());
            s.source().ok_or(hr::MK_E_UNAVAILABLE)?.give(out);
            OK
        }

        fn set_source_display_name(s: Uncounted, name: GuestPtr<u16>) {
            if name.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            let name = Wide::of(&text(name)?)?;
            let s = Called::of(s.shared());
            let (context, mut eaten, mut m) = (bind::new_context()?, 0u32, GuestPtr::null());
            let answer =
                parse::MkParseDisplayName(context.ptr(), name.ptr(), GuestPtr::of(&mut eaten), GuestPtr::of(&mut m));
            let m = Com::from_raw(m);
            check(answer)?;
            let clsid = {
                let state = s.state.read();
                state.link.clsid
            };
            s.set_source(m, clsid)?;
            // One that runs is bound at once (D1403); that an error of it is
            // none of this is inferred.
            let _bound = s.bind_if_running();
            OK
        }

        fn get_source_display_name(s: Uncounted, out: GuestPtr<GuestPtr<u16>>) {
            cleared(out)?;
            let s = Called::of(s.shared());
            let (m, context) = (s.source().ok_or(hr::E_FAIL)?, bind::new_context()?);
            check(m.ptr().get_display_name(context.ptr(), GuestPtr::null(), out))
        }

        fn bind_to_source(s, flags: u32, context: GuestPtr<IBindCtx>) {
            s.bind(flags, context)
        }

        fn bind_if_running(s) {
            s.bind_if_running()
        }

        fn get_bound_source(s: Uncounted, out: GuestPtr<GuestPtr<IUnknown>>) {
            cleared(out)?;
            let s = Called::of(s.shared());
            s.bound().ok_or(hr::E_FAIL)?.object.clone().give(out);
            OK
        }

        fn unbind_source(s) {
            s.unbind()?;
            OK
        }

        fn update(s, context: GuestPtr<IBindCtx>) {
            s.update(context)
        }
    }
}

// ------------------------------------------------------------ listening to the source

/// The sink of a link's connection with its source. It may outlive the link.
#[derive(Debug)]
pub struct Watch(Weak<Embedded>);

class! { Watch in ProcessHeap { IAdviseSink } }

impl Watch {
    pub fn new() -> Result<Shared<Watch>, u32> {
        create(Watch(Weak::new()))
    }

    pub fn start(&self, e: &Shared<Embedded>) {
        self.0.set(e);
    }

    pub fn end(&self) {
        self.0.clear();
    }

    /// Tell the link something, which stays meanwhile. What fails of it is
    /// nothing the source can do anything about.
    fn tell(&self, what: impl FnOnce(&Embedded) -> Result<(), u32>) {
        if let Some(link) = self.0.get() {
            let _ = what(&link);
        }
    }
}

implement! {
    IAdviseSink for Watch {
        // The cache and the program's sinks have connections of their own.
        fn on_data_change(s: Uncounted, _format: GuestPtr<FormatEtc>, _medium: GuestPtr<StgMedium>) -> () {}
        fn on_view_change(s: Uncounted, _aspect: u32, _lindex: i32) -> () {}
        // The program's sinks are not told of it (native run r2).
        fn on_rename(s: Uncounted, name: GuestPtr<IMoniker>) -> () {
            touch_object(name);
            let s = s.shared();
            s.tell(|link| Com::of(name).map_or(Ok(()), |name| link.source_moved(name)));
        }
        fn on_save(s) -> () {
            s.tell(|link| {
                link.refresh_automatic()?;
                link.sinks.saved().map(|_| ())
            });
        }
        fn on_close(s) -> () {
            s.tell(|link| {
                link.unbind()?;
                link.sinks.closed().map(|_| ())
            });
        }
    }
}
