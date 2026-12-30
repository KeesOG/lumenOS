//! The virtual phone's key store (D149, `cargo xtask virt`): what a maker's KeyMint and its secure world's daemon are to
//! Lumen, with no secret worth the name. It lies on the virtual phone's vendor partition and is started by its script.
//!
//! - `testkeys carry`: the daemon. While it runs the key store below is a secure world; without it, a program.
//! - `testkeys`: KeyMint (AIDL). Its "phone" is a word of the kernel's command line, so that a start with another word
//!   is the same storage in another phone (`lumen.test.phone=`); so is its patch level (`lumen.test.patch=`): blobs of
//!   an older one want an upgrade.
//! - `testkeys ask`: once the phone is open, asks init for the keys of apps' secrets (D155), as the shell would.
//!
//! With `lumen.test.fragile=1` the daemon has a fault that only memory tagging finds (AUDIT S20).
//!
//! Source of the interface: AOSP `hardware/interfaces/security/keymint/aidl`.
use binder::aidl::{self, Level, ServiceManager};
use binder::{Caller, Object, Parcel, Reader};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::sync::{Arc, Mutex};

const COUNTER: &str = "android.hardware.weaver.IWeaver/default";
const NAME: &str = "android.hardware.security.keymint.IKeyMintDevice/default";
const DAEMON: &[u8] = b"lumen-test-secure-world";
const OK: i32 = 0;
const INVALID_KEY_BLOB: i32 = -33;
const KEY_REQUIRES_UPGRADE: i32 = -62;
/// A blob: the patch level it is of, a random name, and proof that this phone made it.
const BLOB: usize = 1 + 16 + 32;

struct Phone {
    secret: [u8; 32],
    patch: u8,
    gone: Mutex<Vec<Vec<u8>>>,
}

impl Phone {
    fn seal(&self, patch: u8, name: &[u8]) -> Vec<u8> {
        let mut b = vec![patch];
        b.extend_from_slice(name);
        let proof = crypto::sha256(&[&self.secret[..], &b].concat());
        b.extend_from_slice(&proof);
        b
    }

    /// The key's own secret, or the error code KeyMint has for such a blob.
    fn open(&self, blob: &[u8], any_patch: bool) -> Result<[u8; 32], i32> {
        let whole = blob.len() == BLOB && self.seal(blob[0], &blob[1..17]) == blob;
        if !whole || self.gone.lock().map_or(true, |g| g.iter().any(|b| b == blob)) {
            return Err(INVALID_KEY_BLOB);
        }
        if blob[0] != self.patch && !any_patch {
            return Err(KEY_REQUIRES_UPGRADE);
        }
        Ok(crypto::sha256(&[&self.secret[..], b"key", &blob[1..17]].concat()))
    }
}

struct Device {
    phone: Arc<Phone>,
    sm: Arc<ServiceManager>,
}

struct Operation(Arc<ServiceManager>, [u8; 32]);

fn bytes(d: &mut Reader) -> Vec<u8> {
    let n = d.i32().ok().and_then(|n| usize::try_from(n).ok()).unwrap_or(0);
    d.bytes(n).map(<[u8]>::to_vec).unwrap_or_default()
}

fn put(p: &mut Parcel, b: &[u8]) {
    p.i32(b.len() as i32);
    p.bytes(b);
}

/// The guess counter (AOSP `hardware/interfaces/weaver/aidl`, version 2): its slots lie on a disk of their own, the
/// "chip", which the storage in another phone does not come with. Two wrong keys in a row: a key within 6 s is not looked at.
struct Counter {
    sm: Arc<ServiceManager>,
    chip: std::fs::File,
    wrong: Mutex<(u32, Option<std::time::Instant>)>,
}

const SLOTS: u64 = 8;
const WAIT_MS: i64 = 6000;

/// The disk by the serial number the virtual phone gives it. (Init holds every disk it does not know read-only; this
/// one is the test chip's own memory.)
fn chip() -> std::io::Result<std::fs::File> {
    let named = |d: &std::fs::DirEntry| {
        std::fs::read_to_string(d.path().join("serial")).is_ok_and(|s| s.trim() == "lumen-test-chip")
    };
    let disk = std::fs::read_dir("/sys/block")?.flatten().find(named);
    let disk = disk.ok_or_else(|| std::io::Error::other("no disk with its serial number"))?;
    let node = std::path::Path::new("/dev").join(disk.file_name());
    const BLKROSET: u64 = 0x125d;
    let mut off = 0i32;
    let f = std::fs::File::open(&node)?;
    // SAFETY: BLKROSET reads one int from the pointer.
    unsafe { lsys::ioctl_ptr(std::os::fd::AsRawFd::as_raw_fd(&f), BLKROSET, &raw mut off) }?;
    std::fs::File::options().read(true).write(true).open(node)
}

impl Object for Counter {
    fn call(&self, code: u32, d: &mut Reader, reply: Option<&mut Parcel>, _: Caller) -> Result<(), i32> {
        use std::os::unix::fs::FileExt;
        d.aidl_token(self.sm.wire).map_err(|_| binder::driver::UNKNOWN_TRANSACTION)?;
        let mut p = Parcel::aidl_ok();
        let mut slot = || d.i32().ok().and_then(|n| u64::try_from(n).ok()).filter(|n| *n < SLOTS).ok_or(1);
        let r = match code {
            // getConfig
            1 => {
                p.i32(1);
                p.aidl_parcelable(|p| [SLOTS as i32, 16, 16].iter().for_each(|n| p.i32(*n)));
                Ok(p)
            }
            // read
            2 => slot().map(|slot| {
                let key = bytes(d);
                let mut b = [0u8; 32];
                let there = self.chip.read_exact_at(&mut b, slot * 512).is_ok();
                let mut w = self.wrong.lock().unwrap_or_else(|p| p.into_inner());
                let left = w.1.map_or(0, |t| WAIT_MS.saturating_sub(t.elapsed().as_millis() as i64)).max(0);
                let waits = left > 0;
                let status = match (waits, there && b[..16] == key[..]) {
                    (true, _) => 3,
                    (_, true) => 0,
                    _ => 2,
                };
                match status {
                    0 => *w = (0, None),
                    2 => *w = (w.0 + 1, (w.0 >= 1).then(std::time::Instant::now)),
                    _ => {}
                }
                // (In one write: one line of the kernel's log.)
                let line = format!("testkeys: counter: slot {slot}: status {status}, {} wrong\n", w.0);
                let _ = std::io::Write::write_all(&mut std::io::stderr(), line.as_bytes());
                p.i32(1);
                p.aidl_parcelable(|p| {
                    p.i64(left);
                    put(p, if status == 0 { &b[16..] } else { &[] });
                    p.i32(status);
                });
                p
            }),
            // write
            3 => slot().and_then(|slot| {
                let b = [bytes(d), bytes(d)].concat();
                let done =
                    b.len() == 32 && self.chip.write_all_at(&b, slot * 512).is_ok() && self.chip.sync_all().is_ok();
                if done { Ok(p) } else { Err(1) }
            }),
            _ => return Err(binder::driver::UNKNOWN_TRANSACTION),
        };
        answer(reply, r)
    }
}

/// The answer's status: fine, or KeyMint's own code as a service's error.
fn answer(reply: Option<&mut Parcel>, r: Result<Parcel, i32>) -> Result<(), i32> {
    if let Some(to) = reply {
        *to = r.unwrap_or_else(|code| Parcel::aidl_error(aidl::EX_SERVICE_SPECIFIC, "test key store", code));
    }
    Ok(())
}

impl Object for Device {
    fn call(&self, code: u32, d: &mut Reader, reply: Option<&mut Parcel>, _: Caller) -> Result<(), i32> {
        d.aidl_token(self.sm.wire).map_err(|_| binder::driver::UNKNOWN_TRANSACTION)?;
        let mut p = Parcel::aidl_ok();
        let r = match code {
            // getHardwareInfo
            1 => {
                let addr = SocketAddr::from_abstract_name(DAEMON).map_err(|_| OK)?;
                let carried = UnixStream::connect_addr(&addr).is_ok();
                p.i32(1);
                p.aidl_parcelable(|p| {
                    p.i32(3);
                    p.i32(i32::from(carried));
                    p.string16(Some("Lumen's test key store"));
                    p.string16(Some("Lumen"));
                    p.bool(false);
                });
                Ok(p)
            }
            // generateKey: whatever is asked, a key for HMAC.
            3 => {
                let mut name = [0u8; 16];
                lsys::random(&mut name).map_err(|_| OK)?;
                p.i32(1);
                p.aidl_parcelable(|p| {
                    put(p, &self.phone.seal(self.phone.patch, &name));
                    p.i32(0);
                    p.i32(0);
                });
                Ok(p)
            }
            // upgradeKey
            6 => {
                let blob = bytes(d);
                self.phone.open(&blob, true).map(|_| {
                    let new = if blob[0] == self.phone.patch {
                        vec![]
                    } else {
                        self.phone.seal(self.phone.patch, &blob[1..17])
                    };
                    put(&mut p, &new);
                    p
                })
            }
            // deleteKey
            7 => {
                let blob = bytes(d);
                if let Ok(mut g) = self.phone.gone.lock() {
                    g.push(blob);
                }
                Ok(p)
            }
            // begin
            10 => {
                let _purpose = d.i32();
                self.phone.open(&bytes(d), false).map(|key| {
                    let ptr = self.sm.binder.add(Arc::new(Operation(self.sm.clone(), key)));
                    p.i32(1);
                    p.aidl_parcelable(|p| {
                        p.i64(0);
                        p.i32(0);
                        p.aidl_local(self.sm.wire, ptr, Level::Vintf);
                    });
                    p
                })
            }
            _ => return Err(binder::driver::UNKNOWN_TRANSACTION),
        };
        answer(reply, r)
    }
}

impl Object for Operation {
    fn call(&self, code: u32, d: &mut Reader, reply: Option<&mut Parcel>, _: Caller) -> Result<(), i32> {
        d.aidl_token(self.0.wire).map_err(|_| binder::driver::UNKNOWN_TRANSACTION)?;
        let mut p = Parcel::aidl_ok();
        match code {
            // finish
            3 => put(&mut p, &crypto::sha256(&[&self.1[..], &bytes(d)].concat())),
            // abort
            4 => {}
            _ => return Err(binder::driver::UNKNOWN_TRANSACTION),
        }
        answer(reply, Ok(p))
    }
}

/// Ends as the processor ends a program whose pointer does not have its memory's tag: a real tagged page, a wrong tag.
#[cfg(target_arch = "aarch64")]
fn bad_access() {
    use std::arch::asm;
    unsafe extern "C" {
        fn prctl(op: i32, a: usize, b: usize, c: usize, d: usize) -> i32;
        fn mmap(at: *mut u8, len: usize, prot: i32, flags: i32, fd: i32, off: i64) -> *mut u8;
    }
    // PR_SET_TAGGED_ADDR_CTRL: tagged pointers, checked at once, any tag. A private page, PROT_MTE.
    const SYNC: usize = 1 | 1 << 1 | 0xfffe << 3;
    // SAFETY: a fresh page of our own; the write past its tag is what this is for.
    unsafe {
        let set = prctl(55, SYNC, 0, 0, 0);
        let page = mmap(std::ptr::null_mut(), 4096, 3 | 0x20, 0x22, -1, 0);
        eprintln!("testkeys: a write with a wrong tag (prctl {set}, page {})", page as usize != usize::MAX);
        let right = page.map_addr(|a| a | 3 << 56);
        asm!(".arch_extension memtag", "stg {p}, [{p}]", p = in(reg) right);
        right.write_volatile(1);
        page.map_addr(|a| a | 4 << 56).write_volatile(1);
    }
    eprintln!("testkeys: the wrong tag was not seen");
}

#[cfg(not(target_arch = "aarch64"))]
fn bad_access() {}

/// A word `name=value` of the kernel's command line.
fn word(name: &str) -> Option<String> {
    let line = std::fs::read_to_string("/proc/cmdline").ok()?;
    line.split_whitespace().find_map(|w| w.strip_prefix(name)?.strip_prefix('=')).map(str::to_string)
}

/// Asks init for apps' keys with the virtual phone's PIN and a wrong one, and says in the log whether it answers as D155
/// says. (No key is written: only whether they are the same.)
fn ask_for_keys() {
    use pinproto::{Reply, Request, State, ask};
    let open = || matches!(ask(&Request::State), Reply::Ok(l) if !State::parse(&l).locked);
    while !open() {
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    let key = |pin: &str, id: &str| ask(&Request::Secret(pin.into(), id.into()));
    let (a, again, b) = (key("2580", "org.a"), key("2580", "org.a"), key("2580", "org.b"));
    let wrong = key("1111", "org.a");
    let good = matches!(a, Reply::Key(_)) && a == again && matches!(b, Reply::Key(_)) && a != b;
    let refused = matches!(wrong, Reply::Wrong { wrong: 1, .. });
    ask(&Request::Lock);
    let locked = matches!(key("2580", "org.a"), Reply::Error(_));
    let line = format!(
        "testkeys: secrets: each app its own key {good}, wrong PIN counted {refused}, none while locked {locked}\n"
    );
    let _ = std::io::Write::write_all(&mut std::io::stderr(), line.as_bytes());
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().nth(1).as_deref() == Some("ask") {
        ask_for_keys();
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("carry") {
        // A maker's program with a fault of its own that memory tagging finds.
        if word("lumen.test.fragile").is_some() && std::env::var_os("MEMTAG_OPTIONS").is_some() {
            bad_access();
        }
        let l = UnixListener::bind_addr(&SocketAddr::from_abstract_name(DAEMON)?)?;
        eprintln!("testkeys: the secure world's daemon runs");
        for s in l.incoming() {
            drop(s);
        }
        return Ok(());
    }
    let phone = word("lumen.test.phone").unwrap_or_else(|| "1".into());
    let patch = word("lumen.test.patch").and_then(|p| p.parse().ok()).unwrap_or(1);
    let phone = Phone { secret: crypto::sha256(phone.as_bytes()), patch, gone: Mutex::new(vec![]) };
    let sm = Arc::new(ServiceManager::for_device("/dev/binder", &vendorrc::prop)?);
    let ptr = sm.binder.add(Arc::new(Device { phone: Arc::new(phone), sm: sm.clone() }));
    sm.serve();
    // As a maker's key store does: nothing is served before the secure world answers (nor before the manager is there).
    let daemon = SocketAddr::from_abstract_name(DAEMON)?;
    let since = std::time::Instant::now();
    while UnixStream::connect_addr(&daemon).is_err() && since.elapsed().as_secs() < 10 {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    while vendorrc::prop("servicemanager.ready").as_deref() != Some("true") {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    sm.add(NAME, ptr, Level::Vintf)?;
    eprintln!("testkeys: {NAME} registered");
    match chip() {
        Ok(chip) => {
            let c = Counter { sm: sm.clone(), chip, wrong: Mutex::new((0, None)) };
            let ptr = sm.binder.add(Arc::new(c));
            sm.add(COUNTER, ptr, Level::Vintf)?;
            eprintln!("testkeys: {COUNTER} registered");
        }
        Err(e) => eprintln!("testkeys: no counter: the test chip's disk: {e}"),
    }
    if word("lumen.test.ask").is_some() {
        // Only the shell's user may ask.
        use std::os::unix::process::CommandExt;
        let (uid, gid) = (lsys::ids::SHELL, lsys::ids::SHELL);
        let me = std::process::Command::new("/vendor/bin/testkeys").arg("ask").uid(uid).gid(gid).spawn();
        if let Err(e) = me {
            eprintln!("testkeys: secrets: cannot ask: {e}");
        }
    }
    loop {
        std::thread::park();
    }
}
