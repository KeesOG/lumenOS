//! Vendor edge (D78): speaks Android's interfaces to the vendor's code; Lumen asks it in Lumen's terms.
//!
//! The log socket bionic's liblog writes to (`/dev/socket/logdw`, datagrams): vendor drivers report their errors
//! there and nowhere else. Lumen keeps no Android logd; each record goes to the kernel log as one line, where
//! `lum logs` / `lum run dmesg` show it.
//!
//! Record (liblog's logd writer): id (u8), tid (u16), realtime (u32 s, u32 ns), then for text logs priority (u8),
//! tag, NUL, message (NUL-terminated). Binary/event logs (ids 2, 4, 5) are left out.
//!
//! Some drivers write tens of records a second for as long as they run (an accelerometer's library: 50, each time
//! waking this process and the kernel's log). That costs battery and pushes everything else out of the kernel's
//! small log, so each tag has a budget per [`SPAN`]; what it writes past it is counted, and the count is shown.

use std::hash::BuildHasher;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixDatagram;
use std::time::{Duration, Instant};

/// One text record as "<prio>/<tag> [tid]: <message>", or None for binary/short records.
pub fn decode(b: &[u8]) -> Option<String> {
    // id, tid (2), realtime (8), then the text body: priority, tag, NUL, message.
    let [id, t0, t1, _, _, _, _, _, _, _, _, p, rest @ ..] = b else { return None };
    if matches!(id, 2 | 4 | 5) || rest.is_empty() {
        return None;
    }
    let tid = u16::from_le_bytes([*t0, *t1]);
    let prio = match p {
        2 => 'V',
        3 => 'D',
        4 => 'I',
        5 => 'W',
        6 => 'E',
        7 => 'F',
        _ => '?',
    };
    let mut parts = rest.splitn(2, |&c| c == 0);
    let tag = parts.next().unwrap_or_default();
    let msg = parts.next().unwrap_or_default();
    let msg = msg.strip_suffix(&[0]).unwrap_or(msg);
    let text = String::from_utf8_lossy(msg);
    Some(format!("{prio}/{} [{tid}]: {}", String::from_utf8_lossy(tag), text.trim_end()))
}

/// How long a budget lasts, and the lines a tag may have in it: warnings and errors, and everything below them.
const SPAN: Duration = Duration::from_secs(10);
const SERIOUS: u32 = 100;
const CHATTER: u32 = 10;
/// Tags counted at once (any process may write here, with any tag): past this the one quiet the longest goes.
const MOST_TAGS: usize = 64;
/// Records taken each time the socket is readable, so a flood does not keep init from its other work.
const AT_ONCE: usize = 32;

struct Tag {
    /// A hash of the tag and of whether these are its serious lines.
    key: u64,
    since: Instant,
    shown: u32,
    dropped: u32,
}

/// Who has written how much lately.
#[derive(Default)]
pub struct Budget {
    tags: Vec<Tag>,
    hash: std::hash::RandomState,
}

impl Budget {
    /// Whether this record (as [`decode`] gets it) may be shown, and how many before it were not since the last
    /// one that was.
    fn allows(&mut self, b: &[u8], now: Instant) -> (bool, u32) {
        let prio = b.get(11).copied().unwrap_or(0);
        let tag = b.get(12..).and_then(|t| t.split(|&c| c == 0).next()).unwrap_or_default();
        let serious = prio >= 5;
        let most = if serious { SERIOUS } else { CHATTER };
        let key = self.hash.hash_one((tag, serious));
        let Some(t) = self.tags.iter_mut().find(|t| t.key == key) else {
            if self.tags.len() >= MOST_TAGS
                && let Some(oldest) = (0..self.tags.len()).min_by_key(|&i| self.tags.get(i).map(|t| t.since))
            {
                self.tags.swap_remove(oldest);
            }
            self.tags.push(Tag { key, since: now, shown: 1, dropped: 0 });
            return (true, 0);
        };
        if now.saturating_duration_since(t.since) >= SPAN {
            (t.since, t.shown) = (now, 0);
        }
        if t.shown >= most {
            t.dropped = t.dropped.saturating_add(1);
            return (false, 0);
        }
        t.shown = t.shown.saturating_add(1);
        (true, std::mem::take(&mut t.dropped))
    }
}

/// The socket Android's liblog writes to (`/dev/socket/logdw`), write-only for everyone.
pub fn bind() -> std::io::Result<UnixDatagram> {
    let path = "/dev/socket/logdw";
    let _ = std::fs::create_dir_all("/dev/socket");
    let _ = std::fs::remove_file(path);
    let sock = UnixDatagram::bind(path)?;
    sock.set_nonblocking(true)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o222))?;
    Ok(sock)
}

/// The records that wait, when the loop sees the socket readable (it never blocks).
pub fn ready(sock: &UnixDatagram, budget: &mut Budget, log: fn(&str)) {
    let mut buf = [0u8; 5 * 1024];
    for _ in 0..AT_ONCE {
        let Ok(n) = sock.recv(&mut buf) else { return };
        let record = buf.get(..n).unwrap_or_default();
        let (shown, dropped) = budget.allows(record, Instant::now());
        let Some(line) = shown.then_some(record).and_then(decode) else { continue };
        if dropped > 0 {
            log(&format!("log ({dropped} more like the next were not shown)"));
        }
        for l in line.lines() {
            log(&format!("log {l}"));
        }
    }
}

#[cfg(test)]
mod tests {
    /// docs/AUDIT.md N2: any process may write to the log socket.
    #[test]
    fn broken_records_return() {
        let mut r = vec![0u8, 0x34, 0x12, 1, 0, 0, 0, 2, 0, 0, 0, 6];
        r.extend_from_slice(b"PVR\0eglInitialize: no device\n\0");
        let mut budget = super::Budget::default();
        broken::Rng(0x6c6f_6764).run(&r, 20_000, |b| {
            let _ = super::decode(b);
            let _ = budget.allows(b, std::time::Instant::now());
        });
    }

    #[test]
    fn a_driver_that_floods_is_cut_short_and_counted_and_others_are_not() {
        use super::{Budget, CHATTER, MOST_TAGS, SPAN};
        let record = |p: u8, tag: &str| [&[0u8; 11][..], &[p], tag.as_bytes(), b"\0x\0"].concat();
        let (mut b, t0) = (Budget::default(), std::time::Instant::now());
        let (chatty, other) = (record(4, "accel"), record(4, "gps"));
        let shown = (0..500).filter(|_| b.allows(&chatty, t0).0).count();
        assert_eq!(shown, CHATTER as usize);
        assert_eq!(b.allows(&other, t0), (true, 0), "another tag has its own budget");
        assert_eq!(b.allows(&record(6, "accel"), t0), (true, 0), "and so have its errors");
        assert_eq!(b.allows(&chatty, t0 + SPAN), (true, 500 - CHATTER), "then it is heard again, with the count");
        assert_eq!(b.allows(&chatty, t0 + SPAN), (true, 0));
        for i in 0..1000 {
            b.allows(&record(4, &format!("t{i}")), t0 + SPAN);
        }
        assert!(b.tags.len() <= MOST_TAGS, "tags made up by a program take no more room");
    }

    #[test]
    fn decodes_text_records() {
        let mut r = vec![0u8, 0x34, 0x12, 1, 0, 0, 0, 2, 0, 0, 0];
        r.push(6);
        r.extend_from_slice(b"PVR\0eglInitialize: no device\n\0");
        assert_eq!(super::decode(&r).as_deref(), Some("E/PVR [4660]: eglInitialize: no device"));
        r[0] = 2; // events: binary
        assert_eq!(super::decode(&r), None);
        assert_eq!(super::decode(&[0; 5]), None);
    }
}
