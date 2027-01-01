//! Handles and the requests on them. A thread for each handle, one for each open request.

use crate::http::Link;
use crate::reach::{self, Site};
use appproto::Conn;
use appproto::conn::{Listener, recv_raw, send_raw};
use lsys::{POLLIN, PollFd};
use std::io::{self, ErrorKind};
use std::net::Ipv4Addr;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tls::Tls;
use webproto::{CONTROL, MAX_OPEN, Method, Request, Rule, Sender, Url};

/// Handles at once: one an app, and a browser's.
const MAX_HANDLES: usize = 64;
/// An app that stops reading an answer for this long loses it.
const UNREAD: Duration = Duration::from_secs(60);
/// A connection is kept this long for a handle's next request to the same site, and so many of them.
const KEPT: Duration = Duration::from_secs(20);
const MAX_KEPT: usize = 8;

pub fn run() -> Result<(), String> {
    let tls = Tls::new().map_err(|e| e.to_string())?;
    let l = Listener::bind(CONTROL, 0o666).map_err(|e| format!("{CONTROL}: {e}"))?;
    println!("webd: listening");
    let handles = Arc::new(AtomicUsize::new(0));
    loop {
        let c = match l.accept() {
            Ok(c) => c,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("{CONTROL}: {e}")),
        };
        // The socket is open to all; who may ask is known from the kernel.
        let ours = c.peer().is_ok_and(|p| p.uid == 0 || p.uid == lsys::ids::SHELL);
        let Some(count) = Count::within(&handles, MAX_HANDLES).filter(|_| ours) else { continue };
        let tls = tls.clone();
        let made = std::thread::Builder::new().name("handle".into()).spawn(move || {
            let _count = count;
            if let Err(e) = handle(&c, tls) {
                eprintln!("webd: a handle ended: {e}");
            }
        });
        if let Err(e) = made {
            eprintln!("webd: no thread for a handle: {e}");
        }
    }
}

/// One of a bounded number of places, given back when dropped.
struct Count(Arc<AtomicUsize>);

impl Count {
    fn within(n: &Arc<AtomicUsize>, most: usize) -> Option<Count> {
        n.try_update(Relaxed, Relaxed, |v| (v < most).then_some(v + 1)).ok()?;
        Some(Count(n.clone()))
    }
}

impl Drop for Count {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Relaxed);
    }
}

struct Kept {
    host: String,
    port: u16,
    link: Link<Site>,
    since: Instant,
}

/// What a handle's requests share. Connections are never shared between handles: a site could tell two apps are on one
/// phone by it.
struct Shared {
    tls: Tls,
    rule: Rule,
    kept: Mutex<Vec<Kept>>,
    over: AtomicBool,
}

/// Serves one handle until the app or the shell lets go of it.
fn handle(control: &Conn, tls: Tls) -> io::Result<()> {
    let Some((packet, _)) = recv_raw(control, true)? else { return Ok(()) };
    let rule = Rule::decode(&packet).ok_or(ErrorKind::InvalidData)?;
    let (ours, theirs) = Conn::pair()?;
    send_raw(control, b"handle", &[theirs.as_raw_fd()], true)?;
    drop(theirs);
    let shared = Arc::new(Shared { tls, rule, kept: Mutex::default(), over: AtomicBool::new(false) });
    let r = requests(control, &ours, &shared);
    shared.over.store(true, Relaxed);
    r
}

fn requests(control: &Conn, app: &Conn, shared: &Arc<Shared>) -> io::Result<()> {
    let open = Arc::new(AtomicUsize::new(0));
    loop {
        let mut fds = [app.as_raw_fd(), control.as_raw_fd()].map(|fd| PollFd { fd, events: POLLIN, revents: 0 });
        // Connections past their time are closed when they are, not at the next request.
        let wait = if shared.kept().is_empty() { -1 } else { KEPT.as_millis() as i32 };
        lsys::poll(&mut fds, wait)?;
        shared.kept().retain(|k| k.since.elapsed() < KEPT);
        let [asked, kept] = fds;
        if kept.revents != 0 {
            return Ok(()); // the shell says nothing after the rule: it let go
        }
        if asked.revents == 0 {
            continue;
        }
        let packet = match recv_raw(app, false) {
            Ok(Some((p, _))) => p,
            Ok(None) => continue,
            Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Ok(()),
            Err(e) => return Err(e),
        };
        let (out, theirs) = UnixStream::pair()?;
        out.set_write_timeout(Some(UNREAD))?;
        // An app that does not take its answers has its handle ended: nothing here waits for it.
        send_raw(app, b"answer", &[theirs.as_raw_fd()], false)?;
        drop(theirs);
        let out = Sender::new(out);
        let Some(count) = Count::within(&open, MAX_OPEN) else {
            let _ = out.fail("too many requests at once");
            continue;
        };
        let shared = shared.clone();
        std::thread::Builder::new().name("request".into()).spawn(move || {
            let _count = count;
            answer(&shared, &packet, out);
        })?;
    }
}

impl Shared {
    fn kept(&self) -> std::sync::MutexGuard<'_, Vec<Kept>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn take(&self, url: &Url) -> Option<Link<Site>> {
        let mut kept = self.kept();
        let i = kept.iter().position(|k| k.host == url.host && k.port == url.port && k.since.elapsed() < KEPT)?;
        Some(kept.swap_remove(i).link)
    }

    fn keep(&self, url: &Url, link: Link<Site>) {
        let mut kept = self.kept();
        if kept.len() >= MAX_KEPT {
            kept.remove(0);
        }
        kept.push(Kept { host: url.host.clone(), port: url.port, link, since: Instant::now() });
    }
}

fn answer(shared: &Shared, packet: &[u8], mut out: Sender<UnixStream>) {
    // (Nobody may be reading any more: then there is no one to tell.)
    let _ = match fetch(shared, &reach::servers(), packet, &mut out) {
        Ok(()) => out.end(),
        Err(why) => out.fail(&why),
    };
}

fn fetch(shared: &Shared, servers: &[Ipv4Addr], packet: &[u8], out: &mut Sender<UnixStream>) -> Result<(), String> {
    let r = Request::decode(packet).ok_or("not a request")?;
    if !shared.rule.allows(&r.url.host) {
        return Err(format!("{}: this app may not go there", r.url.host));
    }
    let stop = || shared.over.load(Relaxed);
    let why = |e: io::Error| match e.kind() {
        ErrorKind::UnexpectedEof => format!("{}: the connection was cut", r.url.host),
        ErrorKind::WouldBlock | ErrorKind::TimedOut => format!("{}: no answer", r.url.host),
        _ => format!("{}: {e}", r.url.host),
    };
    // A site may close a kept connection at any moment: if it did before it said anything, a new one is opened. What is
    // sent to change something (POST) always gets a new one, as it must not arrive twice.
    if r.method == Method::Get
        && let Some(mut link) = shared.take(&r.url)
    {
        match link.exchange(&r, out, &stop) {
            Ok(keeps) => {
                if keeps {
                    shared.keep(&r.url, link);
                }
                return Ok(());
            }
            Err(e) if out.begun() || stop() => return Err(why(e)),
            Err(_) => {}
        }
    }
    let mut link = Link::new(reach::connect(&shared.tls, servers, &r.url)?);
    if link.exchange(&r, out, &stop).map_err(why)? {
        shared.keep(&r.url, link);
    }
    Ok(())
}
