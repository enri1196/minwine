//! The clipboard with other programs (D368): what the program copies is
//! offered to them as a data source, and what they copy comes as an offer.
//!
//! The bytes go through pipes, whose other end may be slow or never answer, so
//! each has a thread of its own and the main thread waits for none.

use std::io::{ErrorKind, PipeReader, Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags};
use wayland_client::protocol::{
    wl_data_device, wl_data_device_manager, wl_data_offer, wl_data_source, wl_registry, wl_seat,
};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};

use super::{Global, State};
use crate::window::{WindowEvent, clipboard_bytes};

/// How long the other program may do nothing before it has no answer. One
/// that makes its data only now may need a moment for it.
const SILENCE: Duration = Duration::from_secs(3);
/// How long a read may take in all.
const LIMIT: Duration = Duration::from_secs(9);
/// The most that is read.
const MOST: usize = 1 << 30;
/// A pipe that can be written has room for this much (`PIPE_BUF`).
const PIECE: usize = 4096;

/// The MIME types of an offer, as they come.
type Types = Mutex<Vec<String>>;

fn types(offer: &wl_data_offer::WlDataOffer) -> Vec<String> {
    let list = offer.data::<Types>().map(|t| t.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone());
    list.unwrap_or_default()
}

/// A seat's data device.
#[derive(Debug)]
struct Device {
    /// The seat's name in the registry.
    seat: u32,
    device: wl_data_device::WlDataDevice,
    /// What another program or this one has copied, while a window of the
    /// program's has the keyboard.
    selection: Option<wl_data_offer::WlDataOffer>,
    /// What is dragged over a window. Nothing takes it.
    dragged: Option<wl_data_offer::WlDataOffer>,
}

#[derive(Debug, Default)]
pub(super) struct Clipboard {
    manager: Option<wl_data_device_manager::WlDataDeviceManager>,
    devices: Vec<Device>,
    source: Option<wl_data_source::WlDataSource>,
    /// A MIME type in every offer of this process, by which it knows them.
    /// That its source is not cancelled says nothing: a compositor that does
    /// not take an offer does not say so either (D403).
    mark: String,
}

impl Clipboard {
    /// Before the first [`Clipboard::add`].
    pub(super) fn bind(&mut self, registry: &wl_registry::WlRegistry, globals: &[Global], qh: &QueueHandle<State>) {
        let manager = wl_data_device_manager::WlDataDeviceManager::interface().name;
        self.manager =
            globals.iter().find(|g| g.interface == manager).map(|g| registry.bind(g.name, g.version.min(3), qh, ()));
        let now = std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_nanos();
        self.mark = format!("application/x-minwine-source;id={}-{now}", std::process::id());
    }

    /// Seat `global` came.
    pub(super) fn add(&mut self, global: u32, seat: &wl_seat::WlSeat, qh: &QueueHandle<State>) {
        if let Some(m) = &self.manager {
            let device = m.get_data_device(seat, qh, global);
            self.devices.push(Device { seat: global, device, selection: None, dragged: None });
        }
    }

    /// Global `name` went: a seat, perhaps.
    pub(super) fn remove(&mut self, name: u32) {
        let Some(at) = self.devices.iter().position(|d| d.seat == name) else { return };
        let d = self.devices.remove(at);
        for offer in d.selection.iter().chain(&d.dragged) {
            offer.destroy();
        }
        if d.device.version() >= wl_data_device::REQ_RELEASE_SINCE {
            d.device.release();
        }
    }

    /// Offer what the program copied, with these MIME types, by seat `seat`
    /// and the serial of its last input.
    pub(super) fn offer(
        &mut self,
        mimes: &[String],
        (seat, serial): (u32, u32),
        qh: &QueueHandle<State>,
    ) -> Result<(), String> {
        let manager = self.manager.as_ref().ok_or("own windows: the compositor has no clipboard")?;
        let device = self.devices.iter().find(|d| d.seat == seat).ok_or("own windows: the seat has no clipboard")?;
        let source = manager.create_data_source(qh, ());
        // libwayland takes C strings.
        for m in mimes.iter().filter(|m| !m.contains('\0')).chain([&self.mark]) {
            source.offer(m.clone());
        }
        device.device.set_selection(Some(&source), serial);
        // One that the compositor did not take is never cancelled.
        if let Some(old) = self.source.replace(source) {
            old.destroy();
        }
        Ok(())
    }

    /// Ask the other program for its selection as `mime`. The request has to
    /// be sent before the pipe is read.
    pub(super) fn ask(&self, mime: &str, seat: Option<u32>) -> Result<PipeReader, String> {
        let first = self.devices.iter().filter(|d| Some(d.seat) == seat);
        let offer = first.chain(&self.devices).find_map(|d| d.selection.as_ref());
        let offer = offer.ok_or("own windows: no selection of another program is to be seen")?;
        if !types(offer).iter().any(|t| t == mime) {
            return Err(format!("own windows: the selection is not offered as {mime}"));
        }
        let (read, write) = std::io::pipe().map_err(|e| format!("own windows: a pipe: {e}"))?;
        // libwayland keeps a copy until it is sent. Ours goes here, so the
        // read ends with the other program's.
        offer.receive(mime.into(), write.as_fd());
        Ok(read)
    }

    fn device(&mut self, seat: u32) -> Option<&mut Device> {
        self.devices.iter_mut().find(|d| d.seat == seat)
    }
}

/// Wait until `fd` is ready for `what` or its other end is gone, for `limit`
/// at most.
fn ready(fd: &impl AsFd, what: PollFlags, limit: Duration) -> std::io::Result<()> {
    let end = Instant::now() + limit;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        let left = rustix::event::Timespec { tv_sec: left.as_secs() as i64, tv_nsec: left.subsec_nanos().into() };
        match rustix::event::poll(&mut [PollFd::new(fd, what)], Some(&left)) {
            Ok(0) => return Err(ErrorKind::TimedOut.into()),
            Ok(_) => return Ok(()),
            Err(rustix::io::Errno::INTR) => {}
            Err(e) => return Err(e.into()),
        }
    }
}

/// All that comes through `pipe`, when the other program does something every
/// `silence` and ends within `limit`.
fn read(mut pipe: PipeReader, silence: Duration, limit: Duration) -> Result<Vec<u8>, String> {
    let end = Instant::now() + limit;
    let (mut bytes, mut chunk) = (Vec::new(), vec![0; 1 << 16]);
    let mut more = || -> std::io::Result<usize> {
        ready(&pipe, PollFlags::IN, silence.min(end.saturating_duration_since(Instant::now())))?;
        let n = pipe.read(&mut chunk)?;
        if bytes.len() + n > MOST {
            return Err(ErrorKind::FileTooLarge.into());
        }
        bytes.extend_from_slice(&chunk[..n]);
        Ok(n)
    };
    loop {
        match more() {
            Ok(0) => return Ok(bytes),
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(format!("the other program's selection: {e}")),
        }
    }
}

/// A read of another program's selection that waits: not for the main thread.
#[derive(Debug)]
pub struct Reading(pub(super) PipeReader);

impl Reading {
    pub fn finish(self) -> Result<Vec<u8>, String> {
        read(self.0, SILENCE, LIMIT)
    }
}

/// Write `bytes` to `pipe`, as long as the other program reads some every
/// `silence`.
fn write(pipe: OwnedFd, bytes: &[u8], silence: Duration) -> std::io::Result<()> {
    let mut pipe = std::fs::File::from(pipe);
    for piece in bytes.chunks(PIECE) {
        ready(&pipe, PollFlags::OUT, silence)?;
        pipe.write_all(piece)?;
    }
    Ok(())
}

/// Give the program's bytes for `mime` to another program. A delayed format
/// is made only now.
fn serve(mime: &str, pipe: OwnedFd) {
    // One at a time: the program renders one format at a time.
    static ONE: Mutex<()> = Mutex::new(());
    let bytes = {
        let _one = ONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        clipboard_bytes(mime)
    };
    // One that has read enough, or does not read, is no fault of ours.
    let _ = write(pipe, &bytes.unwrap_or_default(), SILENCE);
}

impl Dispatch<wl_data_source::WlDataSource, ()> for State {
    fn event(
        s: &mut Self,
        source: &wl_data_source::WlDataSource,
        event: wl_data_source::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_source::Event::Send { mime_type, fd } => {
                let name = "minwine-copy".to_string();
                if let Err(e) = std::thread::Builder::new().name(name).spawn(move || serve(&mime_type, fd)) {
                    s.windows.events.push(WindowEvent::Report(format!("own windows: the clipboard: {e}")));
                }
            }
            wl_data_source::Event::Cancelled => {
                source.destroy();
                s.clipboard.source.take_if(|mine| mine == source);
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_data_device::WlDataDevice, u32> for State {
    fn event(
        s: &mut Self,
        _: &wl_data_device::WlDataDevice,
        event: wl_data_device::Event,
        &seat: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_data_device::Event;
        let State { clipboard, windows, .. } = s;
        let Some(device) = clipboard.device(seat) else { return };
        match event {
            Event::Selection { id } => {
                let mimes = id.as_ref().map(types).unwrap_or_default();
                if let Some(old) = std::mem::replace(&mut device.selection, id) {
                    old.destroy();
                }
                if !mimes.contains(&clipboard.mark) {
                    windows.events.push(WindowEvent::Clipboard { own: false, mimes });
                }
            }
            Event::Enter { id, .. } => {
                if let Some(old) = std::mem::replace(&mut device.dragged, id) {
                    old.destroy();
                }
            }
            Event::Leave | Event::Drop => {
                if let Some(old) = device.dragged.take() {
                    old.destroy();
                }
            }
            _ => {}
        }
    }

    wayland_client::event_created_child!(State, wl_data_device::WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (wl_data_offer::WlDataOffer, Types::default()),
    ]);
}

impl Dispatch<wl_data_offer::WlDataOffer, Types> for State {
    fn event(
        _: &mut Self,
        _: &wl_data_offer::WlDataOffer,
        event: wl_data_offer::Event,
        types: &Types,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_data_offer::Event::Offer { mime_type } = event {
            types.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(mime_type);
        }
    }
}

wayland_client::delegate_noop!(State: wl_data_device_manager::WlDataDeviceManager);

#[cfg(test)]
mod tests {
    use super::*;

    const SOON: Duration = Duration::from_millis(50);
    const LONG: Duration = Duration::from_secs(20);

    #[test]
    fn a_program_that_never_answers_is_given_up() {
        let (r, w) = std::io::pipe().unwrap();
        let e = read(r, SOON, LONG).unwrap_err();
        assert!(e.starts_with("the other program's selection: "), "{e}");
        drop(w);
        let (r, w) = std::io::pipe().unwrap();
        drop(w);
        assert_eq!(read(r, SOON, LONG), Ok(vec![]), "nothing is an answer too");
    }

    #[test]
    fn one_that_never_ends_is_given_up_too() {
        let (r, mut w) = std::io::pipe().unwrap();
        let writer = std::thread::spawn(move || while w.write_all(b"a").is_ok() {});
        assert!(read(r, LONG, SOON).is_err());
        writer.join().unwrap();
    }

    #[test]
    fn more_than_a_pipe_holds_goes_through() {
        let bytes: Vec<u8> = (0..1_000_003u32).map(|n| n as u8).collect();
        let (r, w) = std::io::pipe().unwrap();
        let all = bytes.clone();
        let writer = std::thread::spawn(move || write(w.into(), &all, LONG));
        assert_eq!(read(r, LONG, LONG).as_deref(), Ok(&bytes[..]));
        writer.join().unwrap().unwrap();
    }

    #[test]
    fn one_that_does_not_read_is_given_up() {
        let (r, w) = std::io::pipe().unwrap();
        assert_eq!(write(w.into(), &[0; 1 << 20], SOON).unwrap_err().kind(), ErrorKind::TimedOut);
        drop(r);
    }
}
