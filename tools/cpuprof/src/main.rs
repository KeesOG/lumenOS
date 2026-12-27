//! `cpuprof [SECONDS [PROGRAM ARGS..]]`: where the phone's processors spend their time, every process and the kernel, sampled 2,000
//! times a second on each core through the kernel's own perf events. Dev only (the speed audit): `cargo xtask run
//! cpuprof -- 10`, then `tools/cpuprof/names.py` names the addresses from the build's symbols. One line for each place:
//! `samples process map offset`, the most first. With a program, it is started first.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering, fence};

#[cfg(target_arch = "aarch64")]
const PERF_EVENT_OPEN: i64 = 241;
#[cfg(not(target_arch = "aarch64"))]
const PERF_EVENT_OPEN: i64 = 298;
/// Pages of samples for each core, a power of two.
const PAGES: usize = 256;
const PAGE: usize = 4096;
const RATE: u64 = 2000;

unsafe extern "C" {
    fn syscall(n: i64, ...) -> i64;
    fn mmap(addr: *mut u8, len: usize, prot: i32, flags: i32, fd: i32, off: i64) -> *mut u8;
    fn ioctl(fd: i32, req: i32, ...) -> i32;
}

/// `struct perf_event_attr`, its first 112 bytes (what a 4.x kernel knows).
#[repr(C)]
#[derive(Default)]
struct Attr {
    kind: u32,
    size: u32,
    config: u64,
    freq: u64,
    sample: u64,
    read: u64,
    flags: u64,
    rest: [u64; 8],
}

struct Ring {
    base: *mut u8,
    fd: i32,
}

impl Ring {
    fn open(cpu: i32) -> Result<Ring, String> {
        // The processor's clock (software: every phone has it); IP and TID of each sample; by frequency, off at first.
        let a = Attr { kind: 1, size: 112, freq: RATE, sample: 3, flags: 1 | 1 << 10, ..Default::default() };
        // SAFETY: `a` is a live perf_event_attr of the size it says; no pointer is kept.
        let fd = unsafe { syscall(PERF_EVENT_OPEN, &raw const a, -1i32, cpu, -1i32, 8u64) } as i32;
        if fd < 0 {
            return Err(format!("perf_event_open on core {cpu}: {}", std::io::Error::last_os_error()));
        }
        // SAFETY: a new shared mapping of the event's buffer: one control page and PAGES of data.
        let base = unsafe { mmap(std::ptr::null_mut(), (PAGES + 1) * PAGE, 3, 1, fd, 0) };
        if base as isize == -1 {
            return Err(format!("mapping the samples: {}", std::io::Error::last_os_error()));
        }
        Ok(Ring { base, fd })
    }

    /// Hands over every new sample: its address, process, and whether it was in the kernel.
    fn drain(&self, mut f: impl FnMut(u64, u32, bool)) {
        // SAFETY: data_head and data_tail are at 1024 and 1032 of the control page (the kernel's ABI), aligned; the
        // kernel writes the head, this program alone the tail.
        let (head, tail) =
            unsafe { (&*(self.base.add(1024) as *const AtomicU64), &*(self.base.add(1032) as *const AtomicU64)) };
        let end = head.load(Ordering::Acquire);
        let mut at = tail.load(Ordering::Relaxed);
        let size = (PAGES * PAGE) as u64;
        let word = |at: u64| {
            // SAFETY: records are 8-byte aligned and the offset is taken inside the PAGES of data.
            unsafe { (self.base.add(PAGE + (at % size) as usize) as *const u64).read_volatile() }
        };
        while at < end {
            // Header: type u32, misc u16, size u16.
            let h = word(at);
            let len = h >> 48;
            if len < 8 {
                break;
            }
            if h as u32 == 9 && len >= 24 {
                f(word(at + 8), word(at + 16) as u32, h >> 32 & 7 == 1);
            }
            at += len;
        }
        fence(Ordering::SeqCst);
        tail.store(end, Ordering::Release);
    }
}

/// What is mapped where in a process: start, end, file offset, name.
fn maps(pid: u32) -> Vec<(u64, u64, u64, String)> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/maps")).unwrap_or_default();
    let one = |l: &str| {
        let mut w = l.split_whitespace();
        let (a, b) = w.next()?.split_once('-')?;
        let off = w.nth(1)?;
        let hex = |s: &str| u64::from_str_radix(s, 16).ok();
        Some((hex(a)?, hex(b)?, hex(off)?, w.nth(2).unwrap_or("[anon]").to_string()))
    };
    text.lines().filter_map(one).collect()
}

fn main() {
    let secs: f64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(10.0);
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let rings: Vec<Ring> = match (0..cores as i32).map(Ring::open).collect() {
        Ok(r) => r,
        Err(e) => return eprintln!("cpuprof: {e}"),
    };
    let mut rest = std::env::args().skip(2);
    let child =
        rest.next().map(|p| std::process::Command::new(p).args(rest).stdout(std::process::Stdio::null()).spawn());
    if let Some(Err(e)) = &child {
        return eprintln!("cpuprof: starting the program: {e}");
    }
    let mut hits: HashMap<(u32, u64, bool), u32> = HashMap::new();
    let mut names: HashMap<u32, String> = HashMap::new();
    let mut place: HashMap<u32, Vec<(u64, u64, u64, String)>> = HashMap::new();
    for r in &rings {
        // SAFETY: PERF_EVENT_IOC_ENABLE on our own event.
        unsafe { ioctl(r.fd, 0x2400, 0) };
    }
    let began = std::time::Instant::now();
    while began.elapsed().as_secs_f64() < secs {
        std::thread::sleep(std::time::Duration::from_millis(100));
        for r in &rings {
            r.drain(|ip, pid, kernel| {
                *hits.entry((pid, ip, kernel)).or_default() += 1;
                // A process's name and maps are read while it lives.
                names.entry(pid).or_insert_with(|| {
                    let n = std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
                    n.trim().replace(' ', "_")
                });
                place.entry(pid).or_insert_with(|| maps(pid));
            });
        }
    }
    if let Some(Ok(mut c)) = child {
        let _ = c.kill();
        let _ = c.wait();
    }
    let all: u32 = hits.values().sum();
    println!("# {all} samples in {secs} s on {cores} cores ({:.0} asked for)", secs * RATE as f64 * cores as f64);
    // The kernel's own names, where it tells root (sorted, to find the function an address is in).
    let text = std::fs::read_to_string("/proc/kallsyms").unwrap_or_default();
    let mut names_k: Vec<(u64, &str)> = text
        .lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            let at = u64::from_str_radix(w.next()?, 16).ok()?;
            Some((at, w.nth(1)?))
        })
        .filter(|s| s.0 != 0)
        .collect();
    names_k.sort_unstable();
    let kernel_name = |ip: u64| {
        let i = names_k.partition_point(|s| s.0 <= ip);
        i.checked_sub(1).and_then(|i| names_k.get(i)).map_or("[kernel]".to_string(), |s| format!("[kernel]:{}", s.1))
    };
    let mut out: HashMap<(String, String, u64), u32> = HashMap::new();
    for ((pid, ip, kernel), n) in hits {
        let name = names.get(&pid).filter(|n| !n.is_empty()).cloned().unwrap_or(format!("pid{pid}"));
        let (map, at) = match place.get(&pid).and_then(|m| m.iter().find(|m| m.0 <= ip && ip < m.1)) {
            _ if kernel => (kernel_name(ip), 0),
            Some(m) => (m.3.clone(), ip - m.0 + m.2),
            None => ("?".into(), 0),
        };
        *out.entry((name, map, at)).or_default() += n;
    }
    let mut out: Vec<_> = out.into_iter().collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    for ((name, map, at), n) in out {
        println!("{n} {name} {map} {at:x}");
    }
}
