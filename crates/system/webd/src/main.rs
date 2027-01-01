//! Lumen's fetch service (D157): looks up names, speaks TLS and HTTP, and gives an app the answer. What it is asked and
//! how is in `webproto`. It holds the phone's only way onto the internet for apps, so it reads as little as it can: the
//! frame of an answer, never what is in it (unpacking and reading a page are the app's, in the app's own box).
//!
//! `webd serve` is the service init runs. `webd get [--together] <address>...` asks it, as the shell would for a browser (root,
//! through the bridge), and prints what came and how long it took.
#![cfg_attr(not(test), deny(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used))]

use std::os::unix::net::UnixStream;
use std::process::ExitCode;
use std::time::Instant;
use webproto::{Answer, Request, Rule, Url};

mod dns;
mod http;
mod reach;
mod serve;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.split_first() {
        Some((a, [])) if a == "serve" => serve::run(),
        Some((a, urls)) if a == "get" && !urls.is_empty() => get(urls),
        _ => Err("usage: webd serve | get [--together] <address>...".into()),
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("webd: {e}");
            ExitCode::FAILURE
        }
    }
}

fn get(args: &[String]) -> Result<(), String> {
    let (together, urls) = match args.split_first() {
        Some((a, rest)) if a == "--together" => (true, rest),
        _ => (false, args),
    };
    let (_keep, handle) = webproto::handle(&Rule::Any).map_err(|e| format!("{}: {e}", webproto::CONTROL))?;
    let ask = |u: &String| {
        let url = Url::parse(u).ok_or("not a web address (https://...)")?;
        let s = webproto::fetch(&handle, &Request::get(url)).map_err(|e| e.to_string())?;
        Ok::<_, String>((Instant::now(), s))
    };
    if together {
        // All asked for before the first is read, as a page does it; each read on a thread of its own.
        let asked: Vec<_> = urls.iter().map(|u| (u, ask(u))).collect();
        std::thread::scope(|s| {
            for (u, a) in asked {
                s.spawn(move || println!("{}", told(u, a)));
            }
        });
    } else {
        urls.iter().for_each(|u| println!("{}", told(u, ask(u))));
    }
    Ok(())
}

/// What came of one address, in a line.
fn told(u: &str, asked: Result<(Instant, UnixStream), String>) -> String {
    let read = asked.and_then(|(t, s)| {
        let mut a = Answer::read(s)?;
        let first = t.elapsed().as_millis();
        let n = std::io::copy(&mut a, &mut std::io::sink()).map_err(|e| e.to_string())?;
        Ok((a.head, first, n, t.elapsed().as_millis()))
    });
    match read {
        Ok((h, first, n, whole)) => {
            let to = h.header("location").map(|l| format!(" -> {l}")).unwrap_or_default();
            format!("{} {u}{to}: {n} bytes, head {first} ms, whole {whole} ms", h.status)
        }
        Err(e) => format!("FAIL {u}: {e}"),
    }
}
