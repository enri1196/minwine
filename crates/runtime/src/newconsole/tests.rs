//! A new console's terminal command and its relay (D655 item 2), over
//! owned PTYs, pipes and a socket pair only.

use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::path::{Path, PathBuf};

use super::*;

#[test]
fn the_command_gets_the_relay_quoted() {
    let t = NewConsoleTerminal { command: "foot -e {}".into(), minwine: PathBuf::from("/opt/min wine/minwine") };
    assert_eq!(
        command_line(&t, Path::new("/run/u/minwine-console-1-0/s")),
        "foot -e '/opt/min wine/minwine' console-relay '/run/u/minwine-console-1-0/s'"
    );
    // A quote in a path stays one word; a command without {} gets the
    // relay last.
    let t = NewConsoleTerminal { command: "xterm -e".into(), minwine: PathBuf::from("/x/it's/minwine") };
    assert_eq!(command_line(&t, Path::new("/s")), r"xterm -e '/x/it'\''s/minwine' console-relay '/s'");
}

/// The relay subcommand's halves over a socket pair: the console's owner
/// hands the PTY master over (`serve`), the relay receives it and copies
/// both ways between its input and output and the master, until its input
/// ends.
#[test]
fn the_relay_receives_the_master_and_copies_both_ways() {
    let pty = sys::tty::open_pty().unwrap();
    let raw = sys::tty::tcgetattr(pty.slave.as_fd()).unwrap().raw_input().raw_output();
    sys::tty::tcsetattr(pty.slave.as_fd(), &raw).unwrap();
    let dir = private_dir().unwrap();
    let socket = dir.join("s");
    let listener = UnixListener::bind(&socket).unwrap();
    let master = pty.master;
    let owner = std::thread::spawn(move || serve(&listener, master));
    let stream = UnixStream::connect(&socket).unwrap();
    let master = receive_master(&stream).unwrap();
    owner.join().unwrap();
    std::fs::remove_file(&socket).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    // A refused message: no descriptor.
    let (a, b) = UnixStream::pair().unwrap();
    sys::fd::send_with_fds(a.as_fd(), MASTER_MAGIC, &[]).unwrap();
    assert!(receive_master(&b).is_err());

    let (in_r, mut in_w) = std::io::pipe().unwrap();
    let (mut out_r, out_w) = std::io::pipe().unwrap();
    let relay = std::thread::spawn(move || relay_between(in_r.as_fd(), out_w.as_fd(), &master).unwrap());
    // Typed into the relay's terminal: the console's terminal reads it.
    in_w.write_all(b"typed").unwrap();
    let mut slave = std::fs::File::from(pty.slave.try_clone().unwrap());
    let mut buf = [0u8; 16];
    let mut got: Vec<u8> = Vec::new();
    while got.len() < 5 {
        let n = slave.read(&mut buf).unwrap();
        got.extend(&buf[..n]);
    }
    assert_eq!(got, b"typed");
    // Written by the console: the relay's terminal shows it.
    slave.write_all(b"shown").unwrap();
    let mut got: Vec<u8> = Vec::new();
    while got.len() < 5 {
        let n = out_r.read(&mut buf).unwrap();
        got.extend(&buf[..n]);
    }
    assert_eq!(got, b"shown");
    // The relay's input ends: both directions stop.
    drop(in_w);
    relay.join().unwrap();
}
