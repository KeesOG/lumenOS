//! HTTP/1.1 (RFC 9112) as a client: one request out, one answer in, handed on as it comes. The site's bytes are
//! foreign; an answer whose end can be read in two ways is refused.

use std::io::{self, Read, Write};
use webproto::{Head, Method, Request, Sender, header};

/// The longest head: status line and headers.
const MAX_HEAD: usize = 64 * 1024;
/// The longest line that gives a chunk's size.
const MAX_LINE: usize = 1024;
/// Heads that only say "wait" (1xx) before the real one.
const MAX_INTERIM: usize = 8;

/// Bytes taken from a site at once: a TLS record's most.
const ROOM: usize = 16 * 1024;

/// A connection and what was read past the last answer's end.
pub struct Link<S> {
    s: S,
    /// What was read and not yet used is `at..end` of it; the rest is room, never cleared again.
    buf: Vec<u8>,
    at: usize,
    end: usize,
}

/// How long the body is.
#[derive(Debug, PartialEq, Eq)]
enum Body {
    None,
    Bytes(u64),
    Chunks,
    /// Until the site closes.
    Close,
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("the site's answer is broken ({what})"))
}

impl<S: Read + Write> Link<S> {
    pub fn new(s: S) -> Self {
        Link { s, buf: vec![0; ROOM], at: 0, end: 0 }
    }

    /// Sends `r` and passes the answer to `out`. Ok: whether the connection can take another request. `stop` is asked
    /// before each part of the body.
    pub fn exchange(&mut self, r: &Request, out: &mut Sender<impl Write>, stop: &dyn Fn() -> bool) -> io::Result<bool> {
        self.s.write_all(&request(r))?;
        self.s.flush()?;
        let mut left = MAX_INTERIM;
        let (head, keeps) = loop {
            let (head, keeps) = self.head()?;
            match head.status {
                101 => return Err(bad("a protocol nobody asked for")),
                100..=199 if left > 0 => left -= 1,
                100..=199 => return Err(bad("no end to its beginnings")),
                _ => break (head, keeps),
            }
        };
        let body = length(&head)?;
        out.head(&head)?;
        match body {
            Body::None => {}
            Body::Bytes(n) => self.pass(n, out, stop)?,
            Body::Chunks => self.chunks(out, stop)?,
            Body::Close => {
                while self.fill()? {
                    if stop() {
                        return Err(io::ErrorKind::Interrupted.into());
                    }
                    out.body(self.rest())?;
                    self.at = self.end;
                }
                return Ok(false);
            }
        }
        // Bytes past the end belong to no request of ours.
        Ok(keeps && self.rest().is_empty())
    }

    fn rest(&self) -> &[u8] {
        self.buf.get(self.at..self.end).unwrap_or_default()
    }

    /// More bytes behind what is unread, when nothing is; false when the site is done sending.
    fn fill(&mut self) -> io::Result<bool> {
        if self.rest().is_empty() { self.more() } else { Ok(true) }
    }

    fn more(&mut self) -> io::Result<bool> {
        self.buf.copy_within(self.at..self.end, 0);
        (self.at, self.end) = (0, self.end - self.at);
        if self.end == self.buf.len() {
            self.buf.resize(self.end + ROOM, 0); // a head longer than the room: bounded by MAX_HEAD
        }
        let got = self.s.read(self.buf.get_mut(self.end..).unwrap_or_default())?;
        self.end += got;
        Ok(got > 0)
    }

    fn head(&mut self) -> io::Result<(Head, bool)> {
        let mut seen = 0;
        let end = loop {
            let rest = self.rest();
            if let Some(i) = rest.get(seen..).and_then(|r| r.windows(4).position(|w| w == b"\r\n\r\n")) {
                break seen + i;
            }
            seen = rest.len().saturating_sub(3);
            if rest.len() > MAX_HEAD {
                return Err(bad("a head without an end"));
            }
            if !self.more()? {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
        };
        let parsed = head(self.rest().get(..end).unwrap_or_default()).ok_or_else(|| bad("its head"))?;
        self.at += end + 4;
        Ok(parsed)
    }

    /// Passes on `n` bytes of the body.
    fn pass(&mut self, mut n: u64, out: &mut Sender<impl Write>, stop: &dyn Fn() -> bool) -> io::Result<()> {
        while n > 0 {
            if stop() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            if !self.fill()? {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            let rest = self.rest();
            let take = usize::try_from(n).unwrap_or(usize::MAX).min(rest.len());
            out.body(rest.get(..take).unwrap_or_default())?;
            self.at += take;
            n -= take as u64;
        }
        Ok(())
    }

    fn line(&mut self) -> io::Result<String> {
        loop {
            let rest = self.rest();
            if let Some(i) = rest.windows(2).position(|w| w == b"\r\n") {
                let l = rest.get(..i).and_then(|l| std::str::from_utf8(l).ok()).ok_or_else(|| bad("a line"))?;
                let l = l.to_string();
                self.at += i + 2;
                return Ok(l);
            }
            if rest.len() > MAX_LINE {
                return Err(bad("a line without an end"));
            }
            if !self.more()? {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
        }
    }

    fn chunks(&mut self, out: &mut Sender<impl Write>, stop: &dyn Fn() -> bool) -> io::Result<()> {
        loop {
            let l = self.line()?;
            let size = l.split(';').next().unwrap_or_default().trim_end_matches([' ', '\t']);
            // Digits only: a sign would pass the number's own reader.
            let digits = !size.is_empty() && size.len() <= 15 && size.bytes().all(|b| b.is_ascii_hexdigit());
            let n = u64::from_str_radix(size, 16).ok().filter(|_| digits).ok_or_else(|| bad("a chunk's size"))?;
            if n == 0 {
                // What may follow (trailers) is read past: nobody asked for any.
                for _ in 0..64 {
                    if self.line()?.is_empty() {
                        return Ok(());
                    }
                }
                return Err(bad("its end"));
            }
            self.pass(n, out, stop)?;
            if !self.line()?.is_empty() {
                return Err(bad("a chunk's end"));
            }
        }
    }
}

fn request(r: &Request) -> Vec<u8> {
    let method = if r.method == Method::Get { "GET" } else { "POST" };
    let mut t = format!("{method} {} HTTP/1.1\r\nhost: {}", r.url.target, r.url.host);
    if r.url.port != 443 {
        t += &format!(":{}", r.url.port);
    }
    t += "\r\n";
    for (k, v) in &r.headers {
        t += &format!("{k}: {v}\r\n");
    }
    if r.method == Method::Post {
        t += &format!("content-length: {}\r\n", r.body.len());
    }
    t += "\r\n";
    let mut b = t.into_bytes();
    b.extend_from_slice(&r.body);
    b
}

/// A head without its last empty line, and whether the site keeps the connection.
fn head(b: &[u8]) -> Option<(Head, bool)> {
    // Old sites write Latin-1 in headers; each such byte becomes the character it is there.
    let text: String = match std::str::from_utf8(b) {
        Ok(t) => t.to_string(),
        Err(_) => b.iter().map(|&b| char::from(b)).collect(),
    };
    let mut lines = text.split("\r\n");
    let first = lines.next()?;
    let (version, rest) = first.split_once(' ')?;
    let status = rest.get(..3).filter(|s| s.bytes().all(|b| b.is_ascii_digit()))?;
    (matches!(version, "HTTP/1.1" | "HTTP/1.0") && matches!(rest.as_bytes().get(3), None | Some(b' '))).then_some(())?;
    let headers = lines.map(header).collect::<Option<Vec<_>>>()?;
    let h = Head { status: status.parse().ok().filter(|s| *s >= 100)?, headers };
    let close = all(&h, "connection").any(|v| v.eq_ignore_ascii_case("close"));
    Some((h, version == "HTTP/1.1" && !close))
}

/// The values of a header that is a list, over all lines that give it.
fn all<'a>(h: &'a Head, name: &'a str) -> impl Iterator<Item = &'a str> {
    h.headers.iter().filter(move |(k, _)| k == name).flat_map(|(_, v)| v.split(',')).map(str::trim)
}

fn length(h: &Head) -> io::Result<Body> {
    if matches!(h.status, 204 | 304) {
        return Ok(Body::None);
    }
    let coding: Vec<&str> = all(h, "transfer-encoding").collect();
    let mut sizes = all(h, "content-length");
    let first = sizes.next();
    match (coding.as_slice(), first) {
        ([], None) => Ok(Body::Close),
        ([], Some(n)) => {
            let digits = !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
            let n_read = n.parse().ok().filter(|_| digits && sizes.all(|m| m == n));
            n_read.map(Body::Bytes).ok_or_else(|| bad("its length"))
        }
        ([c], None) if c.eq_ignore_ascii_case("chunked") => Ok(Body::Chunks),
        // Two lengths, or a coding nobody asked for: where it ends is anyone's guess.
        _ => Err(bad("its length")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use webproto::{Answer, Url};

    /// A site that says `says`, a few bytes at a time, and keeps what it was sent.
    struct Site {
        says: Vec<u8>,
        at: usize,
        step: usize,
        heard: Vec<u8>,
    }

    impl Read for Site {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.step.min(buf.len()).min(self.says.len() - self.at);
            buf[..n].copy_from_slice(&self.says[self.at..self.at + n]);
            self.at += n;
            Ok(n)
        }
    }

    impl Write for Site {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.heard.extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn ask() -> Request {
        Request::get(Url::parse("https://a.com/x").unwrap())
    }

    /// Status, body, whether the connection stays; None: refused.
    fn said(says: &[u8], step: usize) -> Option<(u16, Vec<u8>, bool)> {
        let mut link = Link::new(Site { says: says.to_vec(), at: 0, step, heard: vec![] });
        let mut b = vec![];
        let mut out = Sender::new(&mut b);
        let keeps = link.exchange(&ask(), &mut out, &|| false).ok()?;
        out.end().unwrap();
        let mut a = Answer::read(&b[..]).unwrap();
        let mut body = vec![];
        a.read_to_end(&mut body).unwrap();
        Some((a.head.status, body, keeps))
    }

    #[test]
    fn answers_of_every_length_kind() {
        let cases: [(&str, u16, &str, bool); 7] = [
            ("HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello", 200, "hello", true),
            (
                "HTTP/1.1 200 OK\r\ntransfer-encoding: Chunked\r\n\r\n3;x=y\r\nhel\r\n2\r\nlo\r\n0\r\na: b\r\n\r\n",
                200,
                "hello",
                true,
            ),
            ("HTTP/1.1 200\r\n\r\nhello", 200, "hello", false),
            ("HTTP/1.1 204 No\r\n\r\n", 204, "", true),
            ("HTTP/1.1 103 Early\r\na: b\r\n\r\nHTTP/1.1 404 No\r\ncontent-length: 2, 2\r\n\r\nno", 404, "no", true),
            ("HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: x, Close\r\n\r\nno", 200, "no", false),
            ("HTTP/1.0 200 OK\r\ncontent-length: 2\r\n\r\nnoEXTRA", 200, "no", false),
        ];
        for (says, status, body, keeps) in cases {
            for step in [1, 2, 7, 4096] {
                let got = said(says.as_bytes(), step);
                assert_eq!(got, Some((status, body.as_bytes().to_vec(), keeps)), "{says:?} by {step}");
            }
        }
    }

    #[test]
    fn what_has_two_ends_or_none_is_refused() {
        for says in [
            "",
            "HTTP/1.1 200 OK\r\n",
            "HTTP/2 200 OK\r\n\r\n",
            "HTTP/1.1 20 OK\r\n\r\n",
            "HTTP/1.1 200 OK\r\ncontent-length: 5\r\n\r\nhell",
            "HTTP/1.1 200 OK\r\ncontent-length: +5\r\n\r\nhello",
            "HTTP/1.1 200 OK\r\ncontent-length: 5\r\ncontent-length: 6\r\n\r\nhello!",
            "HTTP/1.1 200 OK\r\ncontent-length: 5\r\ntransfer-encoding: chunked\r\n\r\n0\r\n\r\n",
            "HTTP/1.1 200 OK\r\ntransfer-encoding: gzip, chunked\r\n\r\n0\r\n\r\n",
            "HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n-1\r\n\r\n",
            "HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n2\r\nabc\r\n0\r\n\r\n",
            "HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n2\r\nab\r\n",
            "HTTP/1.1 200 OK\r\na : b\r\n\r\n",
            "HTTP/1.1 101 Go\r\n\r\n",
        ] {
            assert_eq!(said(says.as_bytes(), 4096), None, "{says:?}");
        }
        let endless = format!("HTTP/1.1 200 OK\r\na: {}", "x".repeat(MAX_HEAD + 20_000));
        assert_eq!(said(endless.as_bytes(), 4096), None);
        assert_eq!(said("HTTP/1.1 100 Go\r\n\r\n".repeat(20).as_bytes(), 4096), None);
    }

    #[test]
    fn the_request_on_the_wire() {
        let mut r = ask();
        r.method = Method::Post;
        r.url.port = 8443;
        r.headers.push(("accept".into(), "*/*".into()));
        r.body = b"hi".to_vec();
        let want = "POST /x HTTP/1.1\r\nhost: a.com:8443\r\naccept: */*\r\ncontent-length: 2\r\n\r\nhi";
        assert_eq!(String::from_utf8(request(&r)).unwrap(), want);
    }

    #[test]
    fn broken_answers_never_panic() {
        let mut rng = broken::Rng(9112);
        let good = b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\na: b\r\n\r\n3\r\nabc\r\n0\r\n\r\n";
        for _ in 0..20_000 {
            let _ = said(&rng.mutate(good), 11);
        }
    }
}
