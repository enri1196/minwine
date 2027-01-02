//! An input method for the scripted desktop, through sway's
//! `zwp_input_method_manager_v2`: it composes text in the program that has the
//! keyboard.

use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::hands::{Way, send};
use crate::util::Result;
use crate::wayland::{DISPLAY, REGISTRY, display_error, message, put_str, put_u32, registry};

const MANAGERS: &str = "zwp_input_method_manager_v2";
const SEAT_ID: u32 = 4;
const MANAGER: u32 = 5;
const METHOD: u32 = 6;

/// What the compositor said.
#[derive(Debug, Default)]
struct Told {
    /// A program takes text: as of now, and as of the next `done`.
    active: bool,
    next: bool,
    /// How many `done` came: the serial to answer with.
    serial: u32,
}

impl Told {
    fn event(&mut self, obj: u32, op: u16, args: &[u8]) -> Result<()> {
        match (obj, op) {
            (DISPLAY, 0) => return Err(display_error(args)),
            (METHOD, 0) => self.next = true,
            (METHOD, 1) => self.next = false,
            (METHOD, 5) => {
                self.active = self.next;
                self.serial += 1;
            }
            (METHOD, 6) => return Err("there is another input method".into()),
            _ => {}
        }
        Ok(())
    }
}

pub struct InputMethod {
    socket: UnixStream,
    told: Arc<Mutex<Told>>,
}

impl InputMethod {
    /// The input method of the compositor at `compositor`.
    pub fn new(compositor: &Path, limit: Duration) -> Result<InputMethod> {
        let (conn, globals) = registry(compositor, limit)?;
        let socket = conn.s;
        let mut m = Vec::new();
        for (interface, id) in [("wl_seat", SEAT_ID), (MANAGERS, MANAGER)] {
            let global = globals.iter().find(|(_, i, _)| i == interface);
            let (name, ..) = global.ok_or_else(|| format!("input method: the compositor offers no {interface}"))?;
            let mut args = Vec::new();
            put_u32(&mut args, *name);
            put_str(&mut args, interface);
            put_u32(&mut args, 1);
            put_u32(&mut args, id);
            m.extend(message(REGISTRY, 0, &args));
        }
        let args: Vec<u8> = [SEAT_ID, METHOD].iter().flat_map(|v| v.to_ne_bytes()).collect();
        m.extend(message(MANAGER, 0, &args));
        send(&socket, &m, &mut Vec::new())?;
        socket.set_read_timeout(None).map_err(|e| e.to_string())?;
        let told = Arc::new(Mutex::new(Told::default()));
        let (from, heard) = (socket.try_clone().map_err(|e| e.to_string())?, told.clone());
        std::thread::spawn(move || {
            let mut way = Way::default();
            while way.read(&from) {
                while let Some((obj, op, args)) = way.next() {
                    if let Err(e) = heard.lock().expect("no panic").event(obj, op, &args) {
                        eprintln!("input method: {e}");
                    }
                }
            }
        });
        Ok(InputMethod { socket, told })
    }

    /// Put `text` into the program, and then the composition `preedit`, whose
    /// cursor is at its end.
    pub fn write(&self, text: &str, preedit: &str, limit: Duration) -> Result<()> {
        let start = Instant::now();
        let serial = loop {
            let told = self.told.lock().expect("no panic");
            if told.active {
                break told.serial;
            }
            drop(told);
            if start.elapsed() > limit {
                return Err("input method: no program takes text".into());
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let mut m = Vec::new();
        if !text.is_empty() {
            let mut args = Vec::new();
            put_str(&mut args, text);
            m.extend(message(METHOD, 0, &args));
        }
        let mut args = Vec::new();
        put_str(&mut args, preedit);
        put_u32(&mut args, preedit.len() as u32);
        put_u32(&mut args, preedit.len() as u32);
        m.extend(message(METHOD, 1, &args));
        m.extend(message(METHOD, 3, &serial.to_ne_bytes()));
        send(&self.socket, &m, &mut Vec::new())
    }
}
