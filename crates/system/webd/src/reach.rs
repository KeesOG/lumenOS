//! Getting to a site: its address, the connection, TLS over it.

use crate::dns;
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4, TcpStream};
use std::time::Duration;
use tls::{Stream, Tls};
use webproto::Url;

/// To connect, and for a site that has gone quiet.
const CONNECT: Duration = Duration::from_secs(10);
const QUIET: Duration = Duration::from_secs(30);
/// Addresses of a site tried, one after the other.
const TRIES: usize = 3;

pub type Site = Stream<TcpStream>;

/// The network's name servers, as the Wi-Fi service was given them.
pub fn servers() -> Vec<Ipv4Addr> {
    std::fs::read_to_string(wifiproto::DNS).unwrap_or_default().lines().filter_map(|l| l.parse().ok()).collect()
}

/// Connects to `url`'s site. Err: why not, in words for the user.
pub fn connect(tls: &Tls, servers: &[Ipv4Addr], url: &Url) -> Result<Site, String> {
    if servers.is_empty() {
        return Err("not connected to a network".into());
    }
    // A question or its answer can get lost: each server is asked twice.
    let asked = servers.iter().chain(servers).take(4);
    let mut found = Err(String::new());
    for s in asked {
        found = dns::resolve(*s, &url.host);
        if found.is_ok() {
            break;
        }
    }
    let found = found?;
    if found.is_empty() {
        return Err(format!("{}: no such site", url.host));
    }
    // The address is checked here, after the lookup, and it is the one connected to: a name that leads into the home
    // network gets no further.
    let public: Vec<Ipv4Addr> = found.into_iter().filter(|a| is_public(*a)).collect();
    if public.is_empty() {
        return Err(format!("{}: its address is not on the internet", url.host));
    }
    let mut last = io::Error::from(io::ErrorKind::NotConnected);
    for a in public.into_iter().take(TRIES) {
        match open(a, url.port) {
            Ok(link) => return tls.connect(&url.host, link),
            Err(e) => last = e,
        }
    }
    Err(format!("{}: {last}", url.host))
}

fn open(a: Ipv4Addr, port: u16) -> io::Result<TcpStream> {
    let s = TcpStream::connect_timeout(&SocketAddrV4::new(a, port).into(), CONNECT)?;
    s.set_read_timeout(Some(QUIET))?;
    s.set_write_timeout(Some(QUIET))?;
    s.set_nodelay(true)?;
    Ok(s)
}

/// Whether an address is one of the internet's: not this phone, the home or a carrier's own network, nor a block set
/// apart (IANA's IPv4 special-purpose registry).
fn is_public(a: Ipv4Addr) -> bool {
    let [x, y, z, _] = a.octets();
    !(a.is_private()
        || a.is_loopback()
        || a.is_link_local()
        || a.is_documentation()
        || matches!(
            (x, y, z),
            (0 | 224.., _, _) | (100, 64..=127, _) | (192, 0, 0) | (192, 88, 99) | (198, 18..=19, _)
        ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_internets_addresses() {
        for (a, ok) in [
            ("1.1.1.1", true),
            ("100.63.0.1", true),
            ("172.15.0.1", true),
            ("223.255.255.1", true),
            ("192.168.1.1", false),
            ("10.0.0.1", false),
            ("172.16.0.1", false),
            ("127.0.0.1", false),
            ("0.0.0.0", false),
            ("169.254.1.1", false),
            ("100.64.0.1", false),
            ("198.18.0.1", false),
            ("192.0.0.1", false),
            ("192.0.2.1", false),
            ("224.0.0.1", false),
            ("255.255.255.255", false),
        ] {
            assert_eq!(is_public(a.parse().unwrap()), ok, "{a}");
        }
    }
}
