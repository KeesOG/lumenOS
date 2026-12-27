//! Lumen's sensor service (D130) and its dev check.
//!
//! `sensors serve`: gives the shell (and only the shell, by its uid) the light on glass (D121) on a socket; the
//! sensor is on only while the shell is connected. `sensors probe [N]`: prints which source this phone has and N
//! readings (dev check on the phone: `cargo xtask run sensors -- probe`).

use std::io::{ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::{Duration, Instant};

use sensors::light;

/// The shell connects here.
const SOCKET: &str = "/dev/lumen/sensors/light";
/// Readings a second: near the screen's own pace, so that the light moves with the hand and not after it.
const RATE: u32 = 60;
/// Readings a second once the light has stood still for [`STILL`]: a phone on a table is asked less often, and is
/// back at `RATE` with the first reading that moves the light.
const RESTING: u32 = 15;
const STILL: Duration = Duration::from_secs(2);
/// Smoothing (s): the light glides, a hand's tremor does not show.
const SMOOTH: f32 = 0.12;
/// The design's light, as the renderer's `LIGHT` (render is not linked here).
const REST: [f32; 2] = [-0.45, -0.893];

fn main() {
    let mut args = std::env::args().skip(1);
    let r = match args.next().as_deref() {
        Some("serve") => serve(),
        Some("probe") => probe(args.next().and_then(|a| a.parse().ok()).unwrap_or(30)),
        _ => Err("usage: sensors serve | probe [N]".into()),
    };
    if let Err(e) = r {
        // On stdout: init logs a service's output (its stderr is not kept).
        println!("sensors  {e}");
        std::process::exit(1);
    }
}

fn probe(n: usize) -> Result<(), String> {
    let mut m = sensors::open(RATE)?;
    println!("sensors: {}", m.name());
    let t = std::time::Instant::now();
    for _ in 0..n {
        let [x, y, z] = m.next()?;
        let [lx, ly] = light::from_gravity([x, y, z], REST);
        println!("{:7.3} s  {x:7.3} {y:7.3} {z:7.3}  light {lx:6.3} {ly:6.3}", t.elapsed().as_secs_f32());
    }
    Ok(())
}

fn serve() -> Result<(), String> {
    let mut m = sensors::open(RATE)?;
    m.set_active(false)?;
    println!("sensors  {}", m.name());
    let _ = std::fs::remove_file(SOCKET);
    let listener = UnixListener::bind(SOCKET).map_err(|e| format!("{SOCKET}: {e}"))?;
    // Anyone may knock; only the shell's uid is answered (below).
    std::fs::set_permissions(SOCKET, std::os::unix::fs::PermissionsExt::from_mode(0o666))
        .map_err(|e| format!("{SOCKET}: {e}"))?;
    loop {
        let (client, _) = listener.accept().map_err(|e| format!("accept: {e}"))?;
        // Only the shell: no other program learns how the phone moves (D90).
        match lsys::peer_cred(client.as_raw_fd()) {
            Ok(c) if c.uid == lsys::ids::SHELL => {}
            Ok(c) => {
                println!("sensors  uid {} refused", c.uid);
                continue;
            }
            Err(e) => {
                println!("sensors  a client without credentials: {e}");
                continue;
            }
        }
        m.set_rate(RATE)?;
        m.set_active(true)?;
        println!("sensors  on: the light goes to the shell");
        let r = feed(&mut *m, client);
        m.set_active(false)?;
        println!("sensors  off");
        // The sensor failed: init starts the service again, and its new socket brings the shell back.
        r?;
    }
}

/// How far a reading that comes `after` the last one moves the smoothed value: the same glide at any rate.
fn smoothing(after: Duration) -> f32 {
    1.0 - (-after.as_secs_f32() / SMOOTH).exp()
}

/// Sends the light to one client until it goes away.
fn feed(m: &mut dyn sensors::Motion, mut client: UnixStream) -> Result<(), String> {
    client.set_nonblocking(true).map_err(|e| e.to_string())?;
    let mut g = m.next()?;
    let mut sent: Option<[f32; 2]> = None;
    // What of the last record the socket did not take yet: finished before a new one starts, so the shell
    // always reads whole records.
    let mut rest: Vec<u8> = vec![];
    let (mut read, mut moved, mut resting) = (Instant::now(), Instant::now(), false);
    loop {
        let [x, y, z] = m.next()?;
        let now = Instant::now();
        let k = smoothing(now.duration_since(std::mem::replace(&mut read, now)));
        g = [g[0] + (x - g[0]) * k, g[1] + (y - g[1]) * k, g[2] + (z - g[2]) * k];
        let l = light::from_gravity(g, REST);
        let to = sent.map_or(Some(l), |s| light::follow(s, l, light::step(g)));
        if to.is_some() {
            moved = now;
        }
        let still = now.duration_since(moved) >= STILL;
        if still != resting {
            m.set_rate(if still { RESTING } else { RATE })?;
            resting = still;
        }
        if let Some(l) = to.filter(|_| rest.is_empty()) {
            rest = light::encode(l).to_vec();
            sent = Some(l);
        }
        while !rest.is_empty() {
            match client.write(&rest) {
                Ok(0) => return Ok(()),
                Ok(n) => drop(rest.drain(..n.min(rest.len()))),
                // The shell is busy: the rest goes with a later reading.
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(_) => return Ok(()),
            }
        }
        // The shell says nothing; its end closing is how it says it no longer wants the light.
        let mut b = [0u8; 1];
        match client.read(&mut b) {
            Ok(0) => return Ok(()),
            Err(e) if e.kind() == ErrorKind::WouldBlock => {}
            Ok(_) | Err(_) => return Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_glide_is_the_same_at_any_rate() {
        let left = |rate: u32| (0..rate).fold(1.0, |v, _| v * (1.0 - smoothing(Duration::from_secs(1) / rate)));
        assert!((left(RATE) - left(RESTING)).abs() < 1e-4);
        assert!((smoothing(Duration::from_secs(1) / RATE) - 0.13).abs() < 0.001, "a step at the full rate");
        assert_eq!(smoothing(Duration::ZERO), 0.0);
    }
}
