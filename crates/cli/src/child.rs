//! `minwine-child`: the private application-child entry (M9 Task 14, D278).
//!
//! Not a user command. `CreateProcess` in a minwine process starts it with
//! `clone3` and `execve`: the bootstrap socket (D271) is descriptor 3 and the
//! child's terminal status pipe (the D94 record) is descriptor 4. It takes no
//! arguments, so no user argument can ever be read as a launcher option: the
//! Windows command line travels only in the bootstrap. `minwine run` stays the
//! only user-facing path (D96).

use std::process::ExitCode;

fn main() -> ExitCode {
    if std::env::args_os().len() != 1 {
        eprintln!("minwine-child: private; started only by CreateProcess in a minwine process");
        return ExitCode::from(2);
    }
    let Some(sock) = sys::shm::adopt_fd(3) else {
        eprintln!("minwine-child: no bootstrap descriptor");
        return ExitCode::from(2);
    };
    if let Err(e) = sys::terminal::initialize(Some(4)) {
        eprintln!("minwine-child: the status descriptor: {e}");
        return ExitCode::from(2);
    }
    // The terminal channel kept a close-on-exec duplicate; the original goes,
    // so no grandchild inherits it.
    drop(sys::shm::adopt_fd(4));
    match runtime::run_child(sock, std::env::current_exe().ok()) {
        Ok(code) => {
            let code = sys::terminal::select(sys::terminal::Kind::Guest, code);
            std::process::exit(code as i32)
        }
        Err(e) => {
            sys::terminal::select(sys::terminal::Kind::Startup, e.terminal_status());
            eprintln!("minwine: {e}");
            ExitCode::FAILURE
        }
    }
}
