//! `minwine fsr4 install`: AMD's FSR 4 provider, `amdxcffx64.dll` 4.1.1,
//! pinned (D1022), behind our `amdxc64.dll`'s `IAmdExtFfxApi` (D1021).
//!
//! The DLL is AMD's, under AMD's driver licence, which grants no
//! redistribution: minwine never ships it. It goes into minwine's per-user
//! data directory, outside every prefix: a `--steam` run on an AMD host
//! copies it from the user's own Proton, which Valve ships it with (D1056),
//! or the user installs it with the command. Each run
//! links it into the prefix's `System32`; the runtime shows it there only
//! on a host with an AMD card, and hides it when a run turns the upgrade
//! off (`MINWINE_FSR_UPGRADE=0`).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sha2::Digest;

/// The provider's file name, in the data directory and in `System32`.
pub const DLL: &str = "amdxcffx64.dll";
/// The pinned version.
pub const VERSION: &str = "4.1.1";
/// The DLL's size and SHA-256 (D1022).
pub const DLL_SIZE: u64 = 65_657_608;
pub const DLL_SHA256: &str = "4e7dc37aebea3a90e3d3cc43e24cb2b54176b2535315f20dbe63b3b7cfc56b1e";
/// The download: an xz file of the DLL, its size and SHA-256 (D1022).
pub const XZ_URL: &str =
    "https://loathingKernel.github.io/proton-upscalers/amdxcffx64_v4.1.1_398EA93C15D554EFB7ECE1F4CD057554.xz";
pub const XZ_SIZE: u64 = 14_104_760;
pub const XZ_SHA256: &str = "5de9b6d9f5475a0f2622e4cbce88cde46c68929d9bd0bbc353c70056997bb771";

/// What the command says before it installs anything (D1022): the file,
/// its source, its size and AMD's licence.
pub fn notice(from: Option<&Path>) -> String {
    let source = match from {
        Some(p) => format!("the local file {}", p.display()),
        None => format!("{XZ_URL} (xz, {XZ_SIZE} bytes, SHA-256 {XZ_SHA256})"),
    };
    format!(
        "AMD FSR 4 provider {DLL} {VERSION} ({DLL_SIZE} bytes, SHA-256 {DLL_SHA256})\n\
         source: {source}\n\
         licence: a component of AMD's Windows display driver, under AMD's driver licence; minwine does not \
         redistribute it and installs it for this user only (D1022)"
    )
}

/// The installed provider's directory: `$HOME/.local/share/minwine/fsr4`.
pub fn data_dir(home: Option<PathBuf>) -> io::Result<PathBuf> {
    let home = home.filter(|p| p.is_absolute()).ok_or_else(|| io::Error::other("cannot resolve HOME"))?;
    Ok(home.join(".local/share/minwine/fsr4"))
}

fn sha256_hex(bytes: &[u8]) -> String {
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether `bytes`, named `what`, have `size` bytes and SHA-256 `sha256`.
fn check_pin(what: &str, bytes: &[u8], size: u64, sha256: &str) -> Result<(), String> {
    if bytes.len() as u64 != size {
        return Err(format!("{} bytes, where the pinned {what} has {size}", bytes.len()));
    }
    let sum = sha256_hex(bytes);
    if sum != sha256 {
        return Err(format!("SHA-256 {sum}, where the pinned {what} has {sha256}"));
    }
    Ok(())
}

/// Whether `bytes` are the pinned DLL: its size, then its SHA-256.
pub fn check_dll(bytes: &[u8]) -> Result<(), String> {
    check_pin(&format!("{DLL} {VERSION}"), bytes, DLL_SIZE, DLL_SHA256)
}

/// What one download is checked against: the xz file's size and SHA-256,
/// then the unpacked DLL's (D1022, D1024). Production uses [`PINS`]; the
/// tests pass their own.
#[derive(Clone, Copy, Debug)]
pub struct Pins<'a> {
    pub xz_size: u64,
    pub xz_sha256: &'a str,
    pub dll_size: u64,
    pub dll_sha256: &'a str,
}

/// D1022's pins.
pub const PINS: Pins<'static> =
    Pins { xz_size: XZ_SIZE, xz_sha256: XZ_SHA256, dll_size: DLL_SIZE, dll_sha256: DLL_SHA256 };

/// The DLL inside the downloaded `xz` bytes: the xz file's hash is checked
/// before anything is decoded, the DLL's after (D1024). The decoder's
/// output is capped at the DLL's pinned size.
pub fn unpack(xz: &[u8], pins: &Pins<'_>) -> Result<Vec<u8>, String> {
    check_pin("xz file", xz, pins.xz_size, pins.xz_sha256)?;
    let mut out = Capped { bytes: Vec::with_capacity(pins.dll_size as usize), max: pins.dll_size };
    lzma_rs::xz_decompress(&mut io::Cursor::new(xz), &mut out).map_err(|e| format!("unpacking the xz file: {e}"))?;
    check_pin(&format!("{DLL} {VERSION}"), &out.bytes, pins.dll_size, pins.dll_sha256)?;
    Ok(out.bytes)
}

/// A `Write` into memory that refuses more than `max` bytes.
struct Capped {
    bytes: Vec<u8>,
    max: u64,
}

impl io::Write for Capped {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if (self.bytes.len() + buf.len()) as u64 > self.max {
            return Err(io::Error::other(format!("it holds more than the pinned {} bytes", self.max)));
        }
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A reactor that refuses everything: the waiting thread takes the
/// executor's turns (D751 item 1), as winhttp does without a ring.
#[derive(Debug)]
struct NoReactor;

impl http_client::rt::Reactor for NoReactor {
    fn poll_once(&self, _: std::sync::Arc<std::os::fd::OwnedFd>, _: u32, _: http_client::rt::Sink) -> Option<u64> {
        None
    }
    fn sleep_once(&self, _: std::time::Duration, _: http_client::rt::Sink) -> Option<u64> {
        None
    }
    fn remove(&self, _: u64) {}
    fn post(&self, _: http_client::rt::Sink) -> bool {
        false
    }
}

/// An http-client failure as a sentence.
fn failure(f: http_client::Fail) -> String {
    use nt_types::http::error;
    let http_client::Fail::Error { error: e, secure } = f;
    let what = match e {
        error::TIMEOUT => "the connection timed out",
        error::NAME_NOT_RESOLVED => "the server's name could not be resolved",
        error::CANNOT_CONNECT => "the connection to the server failed",
        error::CONNECTION_ERROR => "the connection was reset",
        error::SECURE_FAILURE => "the server's TLS certificate was not accepted",
        error::REDIRECT_FAILED => "too many redirects",
        error::INVALID_SERVER_RESPONSE => "the server's response was not valid HTTP",
        _ => "the request failed",
    };
    if secure != 0 {
        format!("{what} (WinHTTP error {e}, flags {secure:#x})")
    } else {
        format!("{what} (WinHTTP error {e})")
    }
}

/// GET `url` with minwine's HTTP client (D750, D1024): redirects followed
/// except HTTPS to HTTP, the host's CA roots, a 200 answer required, at
/// most `max` body bytes. `progress` sees the bytes received so far, now
/// and then, on the calling thread.
pub fn download(url: &str, max: u64, progress: &mut dyn FnMut(u64)) -> Result<Vec<u8>, String> {
    use http_client::rt::Exec;
    use http_client::{Answer, Op, Proxy, Redirects, Request, Session, Target};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, mpsc};
    use std::time::{Duration, Instant};

    let u = http_client::url::Url::parse(url).ok_or_else(|| format!("{url}: not an http or https URL"))?;
    let timeouts = nt_types::http::Timeouts { resolve: 0, connect: 30_000, send: 30_000, receive: 60_000 };
    let agent = format!("minwine/{}", env!("CARGO_PKG_VERSION"));
    // The host's proxy variables (http_proxy, https_proxy, no_proxy), as
    // winhttp's default access type uses them (D750 item 8).
    let proxy = Proxy::from_env(|n| std::env::var(n).ok());
    let session = Arc::new(Session::new(Some(agent), proxy, timeouts));
    let target = Target {
        secure: u.secure,
        host: u.host.clone(),
        port: u.port,
        verb: "GET".into(),
        object: u.target.clone(),
        ..Target::default()
    };
    let mut req = Request::open(session, target).map_err(|e| format!("{url}: WinHTTP error {e}"))?;
    req.redirect_policy = Redirects::NotToHttp;
    let exec = Exec::new(Arc::new(NoReactor));
    let got = Arc::new(AtomicU64::new(0));
    let (tx, rx) = mpsc::channel();
    let (e, seen) = (exec.clone(), got.clone());
    exec.spawn(async move {
        let r = async {
            req.perform(&e, Op::Send { headers: String::new(), body: Vec::new(), more: 0 }).await.map_err(failure)?;
            req.perform(&e, Op::Receive).await.map_err(failure)?;
            let head = req.head().cloned().unwrap_or_default();
            if head.status != 200 {
                return Err(format!("the server answered HTTP {} {}", head.status, head.reason));
            }
            let length =
                head.headers.iter().find(|(n, _)| n == "content-length").and_then(|(_, v)| v.parse::<u64>().ok());
            if let Some(n) = length.filter(|&n| n > max) {
                return Err(format!("the server announced {n} bytes, more than the pinned {max}"));
            }
            let mut body = Vec::with_capacity(length.unwrap_or(0).min(max) as usize);
            loop {
                let Answer::Read(chunk) = req.perform(&e, Op::Read { max: 256 * 1024 }).await.map_err(failure)? else {
                    return Err("the HTTP client gave an unexpected answer".into());
                };
                if chunk.is_empty() {
                    return Ok(body);
                }
                if (body.len() + chunk.len()) as u64 > max {
                    return Err(format!("the body is longer than the pinned {max} bytes"));
                }
                body.extend_from_slice(&chunk);
                seen.store(body.len() as u64, Ordering::Relaxed);
            }
        }
        .await;
        let _ = tx.send(r);
    });
    let mut last = Instant::now();
    let result = loop {
        match rx.recv_timeout(Duration::from_millis(2)) {
            Ok(r) => break r,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if exec.needs_turns() {
                    exec.turn();
                }
                if last.elapsed() >= Duration::from_secs(1) {
                    last = Instant::now();
                    progress(got.load(Ordering::Relaxed));
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break Err("the download stopped".into()),
        }
    };
    exec.shutdown();
    result.map_err(|e| format!("{url}: {e}"))
}

/// Download `url`, check and unpack it against `pins`, and install the DLL
/// into `dir` (D1022, D1024). Returns the installed path.
pub fn download_and_install(dir: &Path, url: &str, pins: &Pins<'_>) -> Result<PathBuf, String> {
    let xz = download(url, pins.xz_size, &mut |n| {
        println!("received {n} of {} bytes", pins.xz_size);
    })?;
    println!("received {} bytes; checking SHA-256 and unpacking", xz.len());
    let dll = unpack(&xz, pins)?;
    write_dll(dir, &dll).map_err(|e| format!("{}: {e}", dir.display()))
}

/// Install `bytes`, checked against the pin, as `dir/amdxcffx64.dll`:
/// written to a temporary file and renamed into place. Returns its path.
pub fn install_bytes(dir: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    check_dll(bytes).map_err(io::Error::other)?;
    write_dll(dir, bytes)
}

/// Write checked `bytes` as `dir/amdxcffx64.dll` through a temporary file
/// and a rename: the one install path of `--from` and of the download.
fn write_dll(dir: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let target = dir.join(DLL);
    let temp = dir.join(format!(".{DLL}.{}", std::process::id()));
    let result = fs::write(&temp, bytes).and_then(|()| fs::rename(&temp, &target));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map(|()| target)
}

/// The installed provider in `dir`, when there is a file of the pinned
/// size (the full hash was checked when it was installed).
pub fn installed(dir: &Path) -> Option<PathBuf> {
    let path = dir.join(DLL);
    fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() == DLL_SIZE).then_some(path)
}

/// Whether `MINWINE_FSR_UPGRADE`'s `value` leaves the upgrade on: the
/// runtime's rule (D1021), `0` and `off` turn it off.
pub fn upgrade_on(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim), Some("0" | "off"))
}

/// Install the provider into `dir` from the first of `copies` (the files of
/// the user's Proton installations) that matches `pins` (D1056). Returns the
/// installed path, if any, and what to tell the user. A copy of another size
/// is not read.
pub fn install_from_proton(dir: &Path, copies: &[PathBuf], pins: &Pins<'_>) -> (Option<PathBuf>, String) {
    let how = "without it games keep their own FSR; install \"Proton Experimental\" from Steam's library (Tools), or \
               run `minwine fsr4 install`";
    if copies.is_empty() {
        return (None, format!("AMD's FSR 4 provider {DLL} is in no Proton of this Steam; {how} (D1056)"));
    }
    let same_size = |p: &&PathBuf| fs::metadata(p).is_ok_and(|m| m.len() == pins.dll_size);
    for copy in copies.iter().filter(same_size) {
        let Ok(bytes) = fs::read(copy) else { continue };
        if check_pin(DLL, &bytes, pins.dll_size, pins.dll_sha256).is_err() {
            continue;
        }
        return match write_dll(dir, &bytes) {
            Ok(path) => {
                let line = format!(
                    "installed AMD's FSR 4 provider {DLL} {VERSION} from {} as {}, for this user only; it is a \
                     component of AMD's Windows display driver, under AMD's driver licence (D1056)",
                    copy.display(),
                    path.display()
                );
                (Some(path), line)
            }
            Err(e) => (None, format!("{}: {e}; the FSR upgrade is off for this run", dir.display())),
        };
    }
    (None, format!("the {DLL} of this Steam's Proton is not the pinned {VERSION}; {how} (D1056)"))
}

/// Keep the prefix's `system32/amdxcffx64.dll` a link to the installed
/// provider: made or corrected when one is installed, removed when none is
/// and the name is a link (minwine's). A regular file of that name is the
/// user's own and stays. Returns a line for the user when something
/// changed or was kept.
pub fn link_into(system32: &Path, provider: Option<&Path>) -> io::Result<Option<String>> {
    let entry =
        fs::read_dir(system32)?.flatten().find(|e| e.file_name().to_str().is_some_and(|n| n.eq_ignore_ascii_case(DLL)));
    let link = entry.as_ref().map(|e| e.path());
    let is_link = entry.as_ref().is_some_and(|e| e.file_type().is_ok_and(|t| t.is_symlink()));
    match (link, provider) {
        (Some(path), _) if !is_link => {
            Ok(provider.map(|_| format!("fsr4: kept the prefix's own {} (D1022)", path.display())))
        }
        (Some(path), Some(p)) if fs::read_link(&path).is_ok_and(|t| t == p) => Ok(None),
        (Some(path), Some(p)) => {
            fs::remove_file(&path)?;
            std::os::unix::fs::symlink(p, system32.join(DLL))?;
            Ok(Some(format!("fsr4: System32\\{DLL} now links to {}", p.display())))
        }
        (None, Some(p)) => {
            std::os::unix::fs::symlink(p, system32.join(DLL))?;
            Ok(Some(format!("fsr4: System32\\{DLL} links to {} (D1021)", p.display())))
        }
        (Some(path), None) => {
            fs::remove_file(&path)?;
            Ok(Some(format!("fsr4: removed System32\\{DLL}: no provider is installed")))
        }
        (None, None) => Ok(None),
    }
}

/// `minwine fsr4 install [--from FILE]`.
pub fn install(from: Option<&Path>) -> std::process::ExitCode {
    use std::process::ExitCode;
    println!("{}", notice(from));
    let dir = match data_dir(std::env::var_os("HOME").map(PathBuf::from)) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("minwine: fsr4: {e}");
            return ExitCode::FAILURE;
        }
    };
    let installed_lines = |path: &Path| {
        println!("installed {}", path.display());
        println!(
            "each run on an AMD card shows it in the prefix's System32; MINWINE_FSR_UPGRADE=0 turns it off for a run"
        );
    };
    let Some(from) = from else {
        // D1024: the pinned xz file over minwine's HTTP client, both hashes
        // checked, unpacked with lzma-rs.
        println!("downloading {XZ_URL}");
        return match download_and_install(&dir, XZ_URL, &PINS) {
            Ok(path) => {
                installed_lines(&path);
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("minwine: fsr4: {e}; nothing installed");
                ExitCode::FAILURE
            }
        };
    };
    let bytes = match fs::read(from) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("minwine: fsr4: {}: {e}", from.display());
            return ExitCode::FAILURE;
        }
    };
    match install_bytes(&dir, &bytes) {
        Ok(path) => {
            installed_lines(&path);
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("minwine: fsr4: {}: {e}; nothing installed", from.display());
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("minwine-fsr-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// D1022: the notice names the file, the source, the size and AMD's
    /// licence, and the pin is the decision's.
    #[test]
    fn the_notice_and_the_pin() {
        let n = notice(None);
        for part in
            [DLL, VERSION, "65657608 bytes", DLL_SHA256, XZ_URL, "14104760 bytes", XZ_SHA256, "AMD's driver licence"]
        {
            assert!(n.contains(part), "{part}: {n}");
        }
        assert!(notice(Some(Path::new("/x/amdxcffx64.dll"))).contains("the local file /x/amdxcffx64.dll"));
        assert_eq!((DLL_SHA256.len(), XZ_SHA256.len()), (64, 64));
        assert_eq!(data_dir(Some("/home/u".into())).unwrap(), Path::new("/home/u/.local/share/minwine/fsr4"));
        assert!(data_dir(Some("relative".into())).is_err() && data_dir(None).is_err());
    }

    /// Only the pinned bytes are installed: another size, or the size with
    /// other bytes, is refused and leaves nothing.
    #[test]
    fn only_the_pinned_dll_is_installed() {
        let d = tmp("pin");
        assert!(check_dll(b"MZ").unwrap_err().contains("2 bytes"));
        let same_size = vec![0u8; DLL_SIZE as usize];
        assert!(check_dll(&same_size).unwrap_err().contains("SHA-256"));
        assert!(install_bytes(&d.join("fsr4"), &same_size).is_err());
        assert!(!d.join("fsr4").exists(), "nothing made for a refused copy");
        assert_eq!(installed(&d.join("fsr4")), None);
        let _ = fs::remove_dir_all(&d);
    }

    /// The real provider, when the machine has the verified copy (set
    /// MINWINE_TEST_FSR_DLL to its path): installed, and found.
    #[test]
    #[ignore = "needs AMD's amdxcffx64.dll 4.1.1"]
    fn the_pinned_dll_installs() {
        let src = std::env::var_os("MINWINE_TEST_FSR_DLL").expect("MINWINE_TEST_FSR_DLL");
        let d = tmp("real");
        let path = install_bytes(&d, &fs::read(src).unwrap()).unwrap();
        assert_eq!(installed(&d), Some(path));
        let _ = fs::remove_dir_all(&d);
    }

    /// A small "DLL", its xz file, and pins for both.
    fn sample() -> (Vec<u8>, Vec<u8>) {
        let dll: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8 ^ (i >> 9) as u8).collect();
        let mut xz = Vec::new();
        lzma_rs::xz_compress(&mut io::Cursor::new(&dll), &mut xz).unwrap();
        (dll, xz)
    }

    fn pins_for<'a>(dll: &[u8], xz: &[u8], sums: &'a (String, String)) -> Pins<'a> {
        Pins { xz_size: xz.len() as u64, xz_sha256: &sums.0, dll_size: dll.len() as u64, dll_sha256: &sums.1 }
    }

    /// D1024: the xz file's hash is checked before decoding, the DLL's
    /// after; either mismatch, or a DLL longer than its pin, is refused.
    #[test]
    fn unpacking_checks_both_hashes() {
        let (dll, xz) = sample();
        let sums = (sha256_hex(&xz), sha256_hex(&dll));
        let pins = pins_for(&dll, &xz, &sums);
        assert_eq!(unpack(&xz, &pins).unwrap(), dll);

        let mut bad = xz.clone();
        bad[xz.len() / 2] ^= 1;
        assert!(unpack(&bad, &pins).unwrap_err().contains("where the pinned xz file has"));
        assert!(unpack(&xz[..xz.len() - 1], &pins).unwrap_err().contains("xz file"));

        let other = "0".repeat(64);
        let wrong_dll = Pins { dll_sha256: &other, ..pins };
        assert!(unpack(&xz, &wrong_dll).unwrap_err().contains(&format!("where the pinned {DLL} {VERSION} has")));
        let short_dll = Pins { dll_size: dll.len() as u64 - 1, ..pins };
        assert!(unpack(&xz, &short_dll).unwrap_err().contains("unpacking"));
        assert_eq!(PINS.xz_sha256, XZ_SHA256);
    }

    /// A loopback HTTP/1.1 server: `/dll.xz` answers `body`, `/moved`
    /// redirects there, `/big` announces more than it sends, `/stream`
    /// sends `body` closed-delimited, anything else is 404.
    fn server(body: Vec<u8>) -> u16 {
        use std::io::{BufRead, BufReader, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let body = body.clone();
                std::thread::spawn(move || {
                    let mut r = BufReader::new(s.try_clone().unwrap());
                    let mut line = String::new();
                    r.read_line(&mut line).unwrap();
                    let path = line.split(' ').nth(1).unwrap_or("").to_string();
                    loop {
                        let mut h = String::new();
                        if r.read_line(&mut h).unwrap() == 0 || h == "\r\n" {
                            break;
                        }
                    }
                    let mut s = s;
                    let _ = match path.as_str() {
                        "/dll.xz" => {
                            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                            s.write_all(head.as_bytes()).and_then(|()| s.write_all(&body))
                        }
                        "/stream" => s
                            .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n")
                            .and_then(|()| s.write_all(&body)),
                        "/moved" => s.write_all(
                            b"HTTP/1.1 302 Found\r\nLocation: /dll.xz\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        ),
                        "/big" => s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 999999999\r\nConnection: close\r\n\r\n"),
                        _ => s.write_all(
                            b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nnot found",
                        ),
                    };
                });
            }
        });
        port
    }

    /// The download over minwine's HTTP client against a loopback server:
    /// redirects followed, a non-200 status and a body past the cap refused.
    #[test]
    fn the_download_follows_redirects_and_refuses_bad_answers() {
        let (dll, xz) = sample();
        let port = server(xz.clone());
        let url = |p: &str| format!("http://127.0.0.1:{port}{p}");
        let mut calls = 0;
        let max = xz.len() as u64;
        assert_eq!(download(&url("/dll.xz"), max, &mut |_| calls += 1).unwrap(), xz);
        assert_eq!(download(&url("/moved"), max, &mut |_| {}).unwrap(), xz);
        assert_eq!(download(&url("/stream"), max, &mut |_| {}).unwrap(), xz);
        assert!(download(&url("/missing"), max, &mut |_| {}).unwrap_err().contains("HTTP 404 Not Found"));
        assert!(download(&url("/big"), max, &mut |_| {}).unwrap_err().contains("announced 999999999 bytes"));
        assert!(download(&url("/stream"), max - 1, &mut |_| {}).unwrap_err().contains("longer than the pinned"));
        assert!(download(&url("/dll.xz"), max - 1, &mut |_| {}).unwrap_err().contains("announced"));
        assert!(download("ftp://127.0.0.1/x", max, &mut |_| {}).unwrap_err().contains("not an http or https URL"));

        // The whole path: download, both hashes, the same install as --from.
        let d = tmp("dl");
        let sums = (sha256_hex(&xz), sha256_hex(&dll));
        let path = download_and_install(&d.join("fsr4"), &url("/moved"), &pins_for(&dll, &xz, &sums)).unwrap();
        assert_eq!(path, d.join("fsr4").join(DLL));
        assert_eq!(fs::read(&path).unwrap(), dll);
        let wrong = (sums.0.clone(), "0".repeat(64));
        assert!(download_and_install(&d.join("other"), &url("/dll.xz"), &pins_for(&dll, &xz, &wrong)).is_err());
        assert!(!d.join("other").exists(), "nothing made for a refused download");
        let _ = fs::remove_dir_all(&d);
    }

    /// D1022, D1024: the real pinned download from the mirror, installed
    /// into a temporary directory, under the production pins (network).
    #[test]
    #[ignore = "downloads 14.1 MB from the D1022 mirror"]
    fn the_pinned_download_installs() {
        let d = tmp("net");
        let path = download_and_install(&d.join("fsr4"), XZ_URL, &PINS).unwrap();
        assert_eq!(sha256_hex(&fs::read(&path).unwrap()), DLL_SHA256);
        assert_eq!(installed(&d.join("fsr4")), Some(path));
        let _ = fs::remove_dir_all(&d);
    }

    /// D1056: the first copy that matches the pin is installed; another
    /// version, the right size with other bytes, or no copy installs nothing
    /// and says how to get it.
    #[test]
    fn the_provider_comes_from_proton_only_when_it_is_the_pinned_one() {
        let d = tmp("proton");
        let (dll, xz) = sample();
        let sums = (sha256_hex(&xz), sha256_hex(&dll));
        let pins = pins_for(&dll, &xz, &sums);
        let put = |name: &str, bytes: &[u8]| {
            fs::write(d.join(name), bytes).unwrap();
            d.join(name)
        };
        let newer = put("newer", b"another version");
        let mut other = dll.clone();
        other[7] ^= 1;
        let altered = put("altered", &other);
        let good = put("good", &dll);
        let dir = d.join("fsr4");

        let (path, line) = install_from_proton(&dir, &[], &pins);
        assert!(path.is_none() && line.contains("Proton Experimental") && line.contains("fsr4 install"), "{line}");
        let (path, line) = install_from_proton(&dir, &[newer.clone(), altered.clone(), d.join("gone")], &pins);
        assert!(path.is_none() && line.contains("not the pinned 4.1.1"), "{line}");
        assert!(!dir.exists(), "nothing made without the pinned copy");

        let (path, line) = install_from_proton(&dir, &[newer, altered, good.clone()], &pins);
        assert_eq!(path, Some(dir.join(DLL)));
        assert!(line.contains(&good.display().to_string()) && line.contains("AMD's driver licence"), "{line}");
        assert_eq!(fs::read(dir.join(DLL)).unwrap(), dll);
        assert_eq!(fs::read(&good).unwrap(), dll, "Proton's file is only read");
        // A data directory that cannot be made: the run goes on without it.
        let (path, line) = install_from_proton(&good.join("fsr4"), std::slice::from_ref(&good), &pins);
        assert!(path.is_none() && line.contains("off for this run"), "{line}");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn the_switch_is_the_runtimes() {
        assert!(upgrade_on(None) && upgrade_on(Some("1")) && upgrade_on(Some("")));
        assert!(!upgrade_on(Some("0")) && !upgrade_on(Some(" off ")));
    }

    /// D1022: the prefix's System32 links to the installed provider, the
    /// link follows it and goes when it is gone; the user's own file stays.
    #[test]
    fn the_prefix_links_to_the_installed_provider() {
        let d = tmp("link");
        let sys = d.join("System32");
        fs::create_dir_all(&sys).unwrap();
        let (a, b) = (d.join("a.dll"), d.join("b.dll"));
        assert_eq!(link_into(&sys, None).unwrap(), None);
        assert!(link_into(&sys, Some(&a)).unwrap().unwrap().contains("links to"));
        assert_eq!(fs::read_link(sys.join(DLL)).unwrap(), a);
        assert_eq!(link_into(&sys, Some(&a)).unwrap(), None, "unchanged");
        assert!(link_into(&sys, Some(&b)).unwrap().unwrap().contains("now links to"));
        assert_eq!(fs::read_link(sys.join(DLL)).unwrap(), b);
        assert!(link_into(&sys, None).unwrap().unwrap().contains("removed"));
        assert!(fs::symlink_metadata(sys.join(DLL)).is_err());
        fs::write(sys.join("AMDXCFFX64.DLL"), b"the user's").unwrap();
        assert!(link_into(&sys, Some(&a)).unwrap().unwrap().contains("kept"));
        assert_eq!(link_into(&sys, None).unwrap(), None);
        assert_eq!(fs::read(sys.join("AMDXCFFX64.DLL")).unwrap(), b"the user's");
        let _ = fs::remove_dir_all(&d);
    }
}
