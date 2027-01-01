//! Which sites Lumen's TLS opens: `cargo run -p tls --example sites -- example.com ...` (the PC's own resolver), or
//! `example.com=93.184.215.14` where there is none (the phone).
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// Sites asked at once.
const AT_ONCE: usize = 8;

fn main() {
    let tls = tls::Tls::new().unwrap();
    let hosts: Vec<String> = std::env::args().skip(1).collect();
    let (next, opened) = (AtomicUsize::new(0), AtomicUsize::new(0));
    std::thread::scope(|s| {
        for _ in 0..AT_ONCE.min(hosts.len()) {
            s.spawn(|| {
                while let Some(h) = hosts.get(next.fetch_add(1, Relaxed)) {
                    let t = Instant::now();
                    match open(&tls, h) {
                        Ok(s) => {
                            opened.fetch_add(1, Relaxed);
                            println!("ok   {h}: {s}, {} ms", t.elapsed().as_millis());
                        }
                        Err(e) => println!("FAIL {e}"),
                    }
                }
            });
        }
    });
    println!("{} of {} opened", opened.into_inner(), hosts.len());
}

fn open(tls: &tls::Tls, host: &str) -> Result<String, String> {
    let wait = Duration::from_secs(8);
    let (host, asked) = host.split_once('=').unwrap_or((host, host));
    let at = (asked, 443).to_socket_addrs().map_err(|e| format!("{host}: {e}"))?.find(|a| a.is_ipv4());
    let link = TcpStream::connect_timeout(&at.ok_or(format!("{host}: no address"))?, wait)
        .map_err(|e| format!("{host}: {e}"))?;
    link.set_read_timeout(Some(wait)).map_err(|e| e.to_string())?;
    let mut s = tls.connect(host, link)?;
    write!(s, "GET / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").map_err(|e| format!("{host}: {e}"))?;
    let mut b = [0u8; 15];
    s.read_exact(&mut b).map_err(|e| format!("{host}: {e}"))?;
    Ok(format!("{}{}", String::from_utf8_lossy(&b[..12]), if s.post_quantum() { ", post-quantum" } else { "" }))
}
