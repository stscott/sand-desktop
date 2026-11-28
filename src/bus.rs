//! Cross-thread messages into the main loop, plus the control socket and theme watcher threads.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::Arc;
use std::time::Duration;

pub enum Msg {
    /// Hyprland event name and data (e.g. "closewindow", "559e532b9000").
    Hypr(String, String),
    /// A quiet (game / busy GPU) check finished.
    Quiet,
    Theme,
    Ctl(String, Sender<String>),
}

/// Sender that also pokes the main loop's poll() through a socketpair.
#[derive(Clone)]
pub struct Bus {
    tx: Sender<Msg>,
    wake: Arc<UnixStream>,
}

impl Bus {
    pub fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
        let _ = (&*self.wake).write(&[1]);
    }
}

pub struct BusRx {
    pub rx: Receiver<Msg>,
    wake: UnixStream,
}

impl BusRx {
    pub fn fd(&self) -> RawFd {
        self.wake.as_raw_fd()
    }
    pub fn drain_wake(&self) {
        let mut buf = [0u8; 256];
        while let Ok(n) = (&self.wake).read(&mut buf) {
            if n == 0 {
                break;
            }
        }
    }
}

pub fn bus() -> (Bus, BusRx) {
    let (a, b) = UnixStream::pair().expect("socketpair");
    a.set_nonblocking(true).unwrap();
    b.set_nonblocking(true).unwrap();
    let (tx, rx) = channel();
    (Bus { tx, wake: Arc::new(a) }, BusRx { rx, wake: b })
}

pub fn ctl_path() -> PathBuf {
    let rt = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    PathBuf::from(rt).join("sand-desktop.sock")
}

/// Client side of `sand-desktop ctl ...`.
pub fn ctl_client(args: &[String]) -> i32 {
    let mut s = match UnixStream::connect(ctl_path()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("sand-desktop is not running ({}: {e})", ctl_path().display());
            return 1;
        }
    };
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    if s.write_all(format!("{}\n", args.join(" ")).as_bytes()).is_err() {
        return 1;
    }
    let _ = s.shutdown(std::net::Shutdown::Write);
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    print!("{out}");
    if out.starts_with("error") { 1 } else { 0 }
}

/// Bind the control socket; fails if another instance answers on it.
pub fn spawn_ctl(bus: Bus) -> std::io::Result<()> {
    let path = ctl_path();
    if UnixStream::connect(&path).is_ok() {
        return Err(std::io::Error::other("another sand-desktop is already running"));
    }
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path)?;
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(conn) = conn else { continue };
            let bus = bus.clone();
            std::thread::spawn(move || {
                let _ = conn.set_read_timeout(Some(Duration::from_secs(5)));
                let mut line = String::new();
                if BufReader::new(&conn).read_line(&mut line).is_err() {
                    return;
                }
                let (tx, rx) = channel();
                bus.send(Msg::Ctl(line.trim().to_string(), tx));
                let reply = rx
                    .recv_timeout(Duration::from_secs(8))
                    .unwrap_or_else(|_| "error: no reply\n".into());
                let _ = (&conn).write_all(reply.as_bytes());
            });
        }
    });
    Ok(())
}

/// inotify on the theme state directory (the theme dir may be replaced or re-linked on switch)
/// and on the theme dir itself (colors.toml rewritten in place).
pub fn spawn_theme(bus: Bus, dir: PathBuf) {
    std::thread::spawn(move || unsafe {
        let fd = libc::inotify_init1(libc::IN_CLOEXEC);
        if fd < 0 {
            return;
        }
        let mask = libc::IN_CREATE
            | libc::IN_DELETE
            | libc::IN_MOVED_TO
            | libc::IN_MOVED_FROM
            | libc::IN_CLOSE_WRITE
            | libc::IN_ATTRIB;
        let add = |p: &PathBuf| {
            let c = std::ffi::CString::new(p.as_os_str().as_encoded_bytes()).unwrap();
            libc::inotify_add_watch(fd, c.as_ptr(), mask)
        };
        add(&dir);
        add(&dir.join("theme"));
        let mut buf = [0u8; 4096];
        loop {
            let n = libc::read(fd, buf.as_mut_ptr() as *mut _, buf.len());
            if n <= 0 {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
            // The theme directory may have been swapped: (re-)add its watch. Re-adding the same
            // inode just returns the existing watch; no rm_watch, which would queue IN_IGNORED.
            add(&dir.join("theme"));
            bus.send(Msg::Theme);
        }
    });
}
