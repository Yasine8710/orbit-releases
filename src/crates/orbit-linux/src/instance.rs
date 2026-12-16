//! One running Orbit. A second launch asks the first to open Settings, then exits. `orbit --key <id>` (a desktop shortcut on
//! Wayland) passes a shortcut press to it instead.
//! An abstract Unix socket (Linux only) per user: binding it is the lock, so two launches cannot both win, and the kernel
//! frees it when Orbit exits, even after a crash (no stale file to clean up).
use std::io::{BufRead, BufReader, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::sync::OnceLock;

static LISTENER: OnceLock<UnixListener> = OnceLock::new();
const OPEN_SETTINGS: &str = "open-settings";
const KEY: &str = "key ";

fn key_arg(args: &[String]) -> Option<u32> {
    let i = args.iter().position(|a| a == "--key")?;
    args.get(i + 1)?.parse().ok()
}

fn name() -> String {
    // SAFETY: getuid has no arguments and cannot fail.
    format!("orbit-rs-{}", unsafe { libc::getuid() })
}

/// True when this process is the only Orbit. When another is running it is asked to open Settings and false is returned.
pub fn claim() -> bool {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(id) = key_arg(&args) {
        // Only a running Orbit can act on a shortcut; a left-over desktop shortcut must not start a new one.
        if let Ok(addr) = SocketAddr::from_abstract_name(name()) {
            if let Ok(mut s) = UnixStream::connect_addr(&addr) {
                let _ = writeln!(s, "{KEY}{id}");
            }
        }
        return false;
    }
    match claim_named(&name()) {
        Claim::Owner(l) => {
            let _ = LISTENER.set(l);
            true
        }
        Claim::Other => false,
        // The lock itself failed (no socket support): run rather than refuse to start.
        Claim::Unavailable => true,
    }
}

enum Claim {
    Owner(UnixListener),
    Other,
    Unavailable,
}

fn claim_named(name: &str) -> Claim {
    let Ok(addr) = SocketAddr::from_abstract_name(name) else {
        return Claim::Unavailable;
    };
    match UnixListener::bind_addr(&addr) {
        Ok(l) => Claim::Owner(l),
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            if let Ok(mut s) = UnixStream::connect_addr(&addr) {
                let _ = writeln!(s, "{OPEN_SETTINGS}");
            }
            Claim::Other
        }
        Err(_) => Claim::Unavailable,
    }
}

/// Calls `on_ask` each time a second launch asks this instance to open Settings. Runs on its own thread.
pub fn serve(on_ask: impl Fn() + Send + 'static) {
    if let Some(l) = LISTENER.get() {
        serve_on(l, on_ask);
    }
}

fn serve_on(l: &'static UnixListener, on_ask: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        for conn in l.incoming().flatten() {
            let mut line = String::new();
            if !same_user(&conn) {
                continue;
            }
            if BufReader::new(conn).read_line(&mut line).is_err() {
                continue;
            }
            let line = line.trim();
            if line == OPEN_SETTINGS {
                on_ask();
            } else if let Some(id) = line.strip_prefix(KEY).and_then(|n| n.parse().ok()) {
                crate::hotkeys::remote(id);
            }
        }
    });
}

/// Abstract sockets have no file permissions: check that the caller is the same user.
fn same_user(s: &UnixStream) -> bool {
    let mut cred = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: SO_PEERCRED fills a ucred of the given length on this live socket's fd.
    let ok = unsafe {
        libc::getsockopt(
            std::os::fd::AsRawFd::as_raw_fd(s),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            &mut cred as *mut _ as *mut libc::c_void,
            &mut len,
        )
    } == 0;
    // SAFETY: getuid has no arguments and cannot fail.
    ok && cred.uid == unsafe { libc::getuid() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn a_shortcut_press_is_read_from_the_arguments() {
        let a = |v: &[&str]| key_arg(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(a(&["--key", "42"]), Some(42));
        assert_eq!(a(&["--key"]), None);
        assert_eq!(a(&["--key", "x"]), None);
        assert_eq!(a(&[]), None);
    }

    #[test]
    fn the_second_launch_asks_the_first_to_open_settings() {
        let name = format!("orbit-rs-test-{}", std::process::id());
        let Claim::Owner(l) = claim_named(&name) else {
            panic!("first claim must own the name");
        };
        let l: &'static UnixListener = Box::leak(Box::new(l));
        let (tx, rx) = mpsc::channel();
        serve_on(l, move || tx.send(()).unwrap());
        assert!(matches!(claim_named(&name), Claim::Other));
        rx.recv_timeout(Duration::from_secs(2))
            .expect("Settings asked for");
    }
}
