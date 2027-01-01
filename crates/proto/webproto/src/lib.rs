//! What an app and Lumen's fetch service (`webd`, D157) say to each other.
//!
//! - **A handle.** The shell connects to [`CONTROL`] (root and the shell alone) and sends a [`Rule`]: which sites. It
//!   gets one descriptor back and gives that to the app. The handle lasts as long as the shell keeps the connection.
//! - **A request** ([`Request`]) is one packet on the handle. The answer to each packet, in order, is one descriptor: a
//!   stream to read the answer from ([`Answer`]). Closing it ends the fetch.
//!
//! An app never holds a network socket, and the service knows the rule from the shell, not from the app. Redirects are
//! not followed: the app sees them, and the rule is asked again for where they lead.
#![cfg_attr(
    not(test),
    deny(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used, clippy::arithmetic_side_effects)
)]

use std::io::{self, Read, Write};

mod url;
pub use url::Url;

/// The service's own directory and its socket.
pub const DIR: &str = "/dev/lumen/web";
pub const CONTROL: &str = "/dev/lumen/web/control";
/// The longest request: one packet, form data and all.
pub const MAX_REQUEST: usize = appproto::wire::MAX_FRAME;
/// Requests a handle may have open at once; one more is answered with an error.
pub const MAX_OPEN: usize = 16;

/// Which sites a handle reaches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rule {
    /// Every public one: a browser's.
    Any,
    /// These: a name, or `*.name` for all names under it.
    Sites(Vec<String>),
}

impl Rule {
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Rule::Any => b"any".to_vec(),
            Rule::Sites(s) => format!("sites {}", s.join(" ")).into_bytes(),
        }
    }

    /// None for a rule with a name that is none: it is never read as a wider one.
    pub fn decode(b: &[u8]) -> Option<Rule> {
        let t = std::str::from_utf8(b).ok()?;
        if t == "any" {
            return Some(Rule::Any);
        }
        let sites: Vec<String> = t.strip_prefix("sites ")?.split(' ').map(str::to_string).collect();
        sites.iter().all(|s| url::is_host(s.strip_prefix("*.").unwrap_or(s))).then_some(Rule::Sites(sites))
    }

    /// Whether `host` (lower case, as [`Url`] gives it) is one of them.
    pub fn allows(&self, host: &str) -> bool {
        match self {
            Rule::Any => true,
            Rule::Sites(s) => s.iter().any(|s| match s.strip_prefix("*.") {
                Some(under) => host.strip_suffix(under).is_some_and(|h| h.len() > 1 && h.ends_with('.')),
                None => s == host,
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

/// What an app asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: Method,
    pub url: Url,
    /// Names in lower case. What frames the message (host, length, connection) is the service's to write.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn get(url: Url) -> Request {
        Request { method: Method::Get, url, headers: vec![], body: vec![] }
    }

    pub fn encode(&self) -> Vec<u8> {
        let method = if self.method == Method::Get { "GET" } else { "POST" };
        let mut t = format!("{method} {}\n", self.url);
        for (k, v) in &self.headers {
            t += &format!("{k}: {v}\n");
        }
        t.push('\n');
        let mut b = t.into_bytes();
        b.extend_from_slice(&self.body);
        b
    }

    /// None for anything that is not wholly one: a header that could start another line, or that frames the message.
    pub fn decode(b: &[u8]) -> Option<Request> {
        let end = b.windows(2).position(|w| w == b"\n\n")?;
        let (head, body) = b.split_at_checked(end)?;
        let mut lines = std::str::from_utf8(head).ok()?.split('\n');
        let (method, url) = lines.next()?.split_once(' ')?;
        let method = match method {
            "GET" => Method::Get,
            "POST" => Method::Post,
            _ => return None,
        };
        let headers = lines.map(header).collect::<Option<Vec<_>>>()?;
        let ours = headers.iter().any(|(k, _)| FRAMING.contains(&k.as_str()) || k.starts_with("proxy-"));
        let body = body.get(2..)?.to_vec();
        (!ours && (method == Method::Post || body.is_empty())).then_some(())?;
        Some(Request { method, url: Url::parse(url)?, headers, body })
    }
}

/// Headers that say where a message ends or goes: two answers to that is how one request hides inside another.
const FRAMING: [&str; 10] = [
    "host",
    "connection",
    "content-length",
    "transfer-encoding",
    "upgrade",
    "te",
    "trailer",
    "keep-alive",
    "expect",
    "http2-settings",
];

/// One `Name: value` line; the name in lower case. None when either holds what it may not (RFC 9110, 5.1 and 5.5).
pub fn header(line: &str) -> Option<(String, String)> {
    let (k, v) = line.split_once(':')?;
    let token = |b: u8| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b);
    let good = !k.is_empty() && k.bytes().all(token) && !v.chars().any(|c| c.is_control() && c != '\t');
    good.then(|| (k.to_ascii_lowercase(), v.trim_matches([' ', '\t']).to_string()))
}

/// What came back, without its body.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Head {
    pub status: u16,
    /// Names in lower case, in the order the site sent them; a name may come more than once.
    pub headers: Vec<(String, String)>,
}

impl Head {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    fn encode(&self) -> Vec<u8> {
        let mut t = self.status.to_string();
        for (k, v) in &self.headers {
            t += &format!("\n{k}: {v}");
        }
        t.into_bytes()
    }

    fn decode(b: &[u8]) -> Option<Head> {
        let mut lines = std::str::from_utf8(b).ok()?.split('\n');
        Some(Head { status: lines.next()?.parse().ok()?, headers: lines.map(header).collect::<Option<_>>()? })
    }
}

// The answer's stream: pieces, each with its length before it. First the head, then the body's. A length of 0 is the
// end; `FAILED` is followed by why, in words. A stream that just stops was cut.
const FAILED: u32 = u32::MAX;
const MAX_PIECE: usize = 128 * 1024;
const MAX_WHY: u64 = 1024;

/// The service's side of an answer.
pub struct Sender<W: Write>(W, bool);

impl<W: Write> Sender<W> {
    pub fn new(w: W) -> Self {
        Sender(w, false)
    }

    /// Whether something of the answer went out: then it cannot start over.
    pub fn begun(&self) -> bool {
        self.1
    }

    pub fn head(&mut self, h: &Head) -> io::Result<()> {
        self.piece(&h.encode())
    }

    /// A part of the body (nothing when it is empty).
    pub fn body(&mut self, b: &[u8]) -> io::Result<()> {
        b.chunks(MAX_PIECE).try_for_each(|c| self.piece(c))
    }

    fn piece(&mut self, b: &[u8]) -> io::Result<()> {
        let len = u32::try_from(b.len()).ok().filter(|_| b.len() <= MAX_PIECE).ok_or(io::ErrorKind::InvalidInput)?;
        self.1 = true;
        self.0.write_all(&len.to_le_bytes())?;
        self.0.write_all(b)
    }

    pub fn end(mut self) -> io::Result<()> {
        self.0.write_all(&0u32.to_le_bytes())
    }

    pub fn fail(mut self, why: &str) -> io::Result<()> {
        self.0.write_all(&FAILED.to_le_bytes())?;
        self.0.write_all(why.as_bytes())
    }
}

/// The app's side: the head, then the body as it comes, read like a file.
pub struct Answer<R: Read> {
    from: R,
    pub head: Head,
    /// Bytes left of the piece being read.
    left: usize,
    done: bool,
}

impl<R: Read> Answer<R> {
    /// Waits for the head. Err: why there is none, in words for the user.
    pub fn read(mut from: R) -> Result<Answer<R>, String> {
        let len = next(&mut from).map_err(|e| e.to_string())?.ok_or("an answer without a head")?;
        let mut b = vec![0; len];
        from.read_exact(&mut b).map_err(|e| e.to_string())?;
        let head = Head::decode(&b).ok_or("an answer with a broken head")?;
        Ok(Answer { from, head, left: 0, done: false })
    }

    /// The stream itself, for a loop that waits on it.
    pub fn stream(&self) -> &R {
        &self.from
    }
}

/// The next piece's length; None at the end.
fn next(from: &mut impl Read) -> io::Result<Option<usize>> {
    let mut b = [0u8; 4];
    from.read_exact(&mut b)?;
    match u32::from_le_bytes(b) {
        0 => Ok(None),
        FAILED => {
            let mut why = Vec::new();
            from.take(MAX_WHY).read_to_end(&mut why)?;
            Err(io::Error::other(String::from_utf8_lossy(&why).into_owned()))
        }
        n => match usize::try_from(n) {
            Ok(n) if n <= MAX_PIECE => Ok(Some(n)),
            _ => Err(io::ErrorKind::InvalidData.into()),
        },
    }
}

impl<R: Read> Read for Answer<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 && !self.done {
            match next(&mut self.from)? {
                Some(n) => self.left = n,
                None => self.done = true,
            }
        }
        if self.done || buf.is_empty() {
            return Ok(0);
        }
        let most = self.left.min(buf.len());
        let got = self.from.read(buf.get_mut(..most).unwrap_or_default())?;
        if got == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.left = self.left.saturating_sub(got);
        Ok(got)
    }
}

/// Asks the service for a handle under `rule`. The first is the connection that keeps it alive, the second the handle.
#[cfg(unix)]
pub fn handle(rule: &Rule) -> io::Result<(appproto::Conn, appproto::Conn)> {
    let keep = appproto::Conn::connect(CONTROL)?;
    appproto::conn::send_raw(&keep, &rule.encode(), &[], true)?;
    let handle = one_fd(&keep)?;
    Ok((keep, appproto::Conn::from_fd(handle)))
}

/// Sends `r` on a handle; the answer comes on the stream.
#[cfg(unix)]
pub fn fetch(handle: &appproto::Conn, r: &Request) -> io::Result<std::os::unix::net::UnixStream> {
    let b = r.encode();
    if b.len() > MAX_REQUEST {
        return Err(io::Error::other("a request too long"));
    }
    appproto::conn::send_raw(handle, &b, &[], true)?;
    Ok(one_fd(handle)?.into())
}

#[cfg(unix)]
fn one_fd(c: &appproto::Conn) -> io::Result<std::os::fd::OwnedFd> {
    let (_, mut fds) = appproto::conn::recv_raw(c, true)?.ok_or(io::ErrorKind::WouldBlock)?;
    fds.0.first_mut().and_then(Option::take).ok_or_else(|| io::Error::other("the fetch service said no"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules() {
        let r = Rule::decode(b"sites example.com *.lumen.org").unwrap();
        assert_eq!(Rule::decode(&r.encode()), Some(r.clone()));
        for (host, ok) in [
            ("example.com", true),
            ("a.example.com", false),
            ("badexample.com", false),
            ("a.b.lumen.org", true),
            ("lumen.org", false),
            (".lumen.org", false),
            ("xlumen.org", false),
        ] {
            assert_eq!(r.allows(host), ok, "{host}");
        }
        for b in ["", "sites", "sites ", "sites *", "sites a..b", "anything", "any ", "sites a.com  b.com"] {
            assert_eq!(Rule::decode(b.as_bytes()), None, "{b:?}");
        }
    }

    fn post() -> Request {
        Request {
            method: Method::Post,
            url: Url::parse("https://example.com/a?b=c").unwrap(),
            headers: vec![("content-type".into(), "text/plain".into()), ("x-key".into(), "a: b".into())],
            body: b"one\n\ntwo".to_vec(),
        }
    }

    #[test]
    fn requests() {
        let r = post();
        assert_eq!(Request::decode(&r.encode()), Some(r));
        for b in [
            "",
            "GET https://a.com/",
            "PUT https://a.com/\n\n",
            "GET http://a.com/\n\n",
            "GET https://a.com/\n\nbody",
            "GET https://a.com/\nHost: b.com\n\n",
            "POST https://a.com/\ncontent-length: 1\n\nab",
            "GET https://a.com/\na b: c\n\n",
            "GET https://a.com/\na: b\rc: d\n\n",
        ] {
            assert_eq!(Request::decode(b.as_bytes()), None, "{b:?}");
        }
    }

    fn answer() -> Vec<u8> {
        let mut b = vec![];
        let mut s = Sender::new(&mut b);
        s.head(&Head { status: 200, headers: vec![("a".into(), "b".into())] }).unwrap();
        s.body(&vec![7; MAX_PIECE + 5]).unwrap();
        s.end().unwrap();
        b
    }

    #[test]
    fn answers_stream_and_say_when_they_are_cut() {
        let b = answer();
        let mut a = Answer::read(&b[..]).unwrap();
        assert_eq!((a.head.status, a.head.header("a")), (200, Some("b")));
        let mut body = vec![];
        a.read_to_end(&mut body).unwrap();
        assert_eq!(body, vec![7; MAX_PIECE + 5]);
        for cut in [0, 3, 6, 20, b.len() - 1] {
            let whole = Answer::read(&b[..cut]).map(|mut a| a.read_to_end(&mut vec![]).is_ok());
            assert!(!matches!(whole, Ok(true)), "cut at {cut}");
        }
        let mut b = vec![];
        Sender::new(&mut b).fail("no such site").unwrap();
        assert_eq!(Answer::read(&b[..]).err().as_deref(), Some("no such site"));
    }

    #[test]
    fn broken_bytes_never_panic() {
        let mut rng = broken::Rng(157);
        let (request, answer) = (post().encode(), answer());
        for _ in 0..20_000 {
            let _ = Request::decode(&rng.mutate(&request));
            let _ = Rule::decode(&rng.mutate(b"sites example.com *.lumen.org"));
            let b = rng.mutate(&answer[..200]);
            let _ = Answer::read(&b[..]).map(|mut a| a.read_to_end(&mut vec![]));
        }
    }
}
