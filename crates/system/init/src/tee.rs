//! The key in the phone's secure world that the PIN's chain goes through (D51 (3), D57, D149): init's use of it.
//!
//! What it stops (D90): someone with a copy of the storage guessing PINs on other machines. Each round of the chain
//! needs an answer only this phone's secure world can give.
//!
//! - The key store must run before `/data` opens, so the supervisor starts it early ([`wanted`]) and tells
//!   [`managers_ready`]; a thread then finds it, and whoever needs it waits on [`Part::usable`].
//! - The key's blob (sealed by the secure world: of no use elsewhere) lies in the first MiB of the data partition, twice,
//!   each with a name ([`Record::id`]) that the header repeats.
//! - Where the phone has a chip that counts guesses ([`Slots`], D57), the PIN is first asked there: a slot gives its
//!   secret only for the right PIN, and makes the next try wait after wrong ones, also for someone who runs their own
//!   system on the phone. The data is then kept under that secret and the PIN.
//! - A key is used for data only after it was made, asked twice and gave the same answer, in a start in which the key
//!   store ran before the data opened (D149 (4)): what the next start needs has then been seen to work.
use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use pinkey::BLOCK;
use teekey::counter::{Counter, Said, Shape};

/// Where the two copies of the record start: past the header's own copies, inside the first MiB.
const COPIES: [u64; 2] = [64 << 10, 128 << 10];
/// All that is erased with the header: the header's copies and the record's.
pub const END: usize = 192 << 10;
const MAGIC: &[u8; 8] = b"LUMENTK\0";
const VERSION: u16 = 1;
const HEAD: usize = 36;
/// Bytes of a key's name.
pub const ID: usize = 16;

/// How long data kept by the secure world waits for it: a daemon and a key store starting on a slow phone. After it the
/// phone says that its data cannot be opened.
const WAIT_NEEDED: Duration = Duration::from_secs(30);
/// How long a start waits for it to move a key there that something else keeps so far.
const WAIT_MOVE: Duration = Duration::from_secs(5);

fn other(m: impl Into<String>) -> io::Error {
    io::Error::other(m.into())
}

/// The key's blob as the partition keeps it.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub id: [u8; ID],
    pub blob: Vec<u8>,
}

impl Record {
    fn encode(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(HEAD + self.blob.len());
        b.extend_from_slice(MAGIC);
        b.extend_from_slice(&VERSION.to_le_bytes());
        b.extend_from_slice(&[0; 2]);
        b.extend_from_slice(&u32::try_from(self.blob.len()).unwrap_or(u32::MAX).to_le_bytes());
        b.extend_from_slice(&self.id);
        let sum = ext4fmt::crc32c(ext4fmt::crc32c(!0, &b), &self.blob);
        b.extend_from_slice(&sum.to_le_bytes());
        b.extend_from_slice(&self.blob);
        b
    }

    /// One copy, from foreign bytes.
    fn parse(b: &[u8]) -> Option<Record> {
        let (head, rest) = b.split_at_checked(HEAD)?;
        let (named, sum) = head.split_at_checked(HEAD - 4)?;
        if named.get(..8)? != MAGIC || named.get(8..10)? != VERSION.to_le_bytes() {
            return None;
        }
        let len = usize::try_from(u32::from_le_bytes(named.get(12..16)?.try_into().ok()?)).ok()?;
        let blob = rest.get(..len).filter(|b| !b.is_empty() && b.len() <= teekey::BLOB_MOST)?;
        if ext4fmt::crc32c(ext4fmt::crc32c(!0, named), blob).to_le_bytes() != sum {
            return None;
        }
        Some(Record { id: named.get(16..HEAD - 4)?.try_into().ok()?, blob: blob.to_vec() })
    }

    /// The record named `id` (any, for None): the first whole copy.
    fn read(part: &File, id: Option<&[u8; ID]>) -> io::Result<Option<Record>> {
        for at in COPIES {
            let mut b = vec![0u8; HEAD + teekey::BLOB_MOST];
            part.read_exact_at(&mut b, at)?;
            if let Some(r) = Record::parse(&b).filter(|r| id.is_none_or(|id| r.id == *id)) {
                return Ok(Some(r));
            }
        }
        Ok(None)
    }

    /// Both copies, one after the other, each on the storage before the next: a power cut leaves one whole.
    fn write(&self, part: &File) -> io::Result<()> {
        let b = self.encode();
        for at in COPIES {
            part.write_all_at(&b, at)?;
            part.sync_all()?;
        }
        Ok(())
    }
}

/// A key store as this module needs one; the phone's ([`teekey::Store`]), or a test's.
pub trait Keys {
    fn make(&self) -> Result<Vec<u8>, teekey::Error>;
    fn answer(&self, blob: &[u8], data: &[u8]) -> Result<[u8; teekey::ANSWER], teekey::Error>;
    fn renew(&self, blob: &[u8]) -> Result<Option<Vec<u8>>, teekey::Error>;
    fn forget(&self, blob: &[u8]) -> Result<(), teekey::Error>;
}

impl Keys for teekey::Store {
    fn make(&self) -> Result<Vec<u8>, teekey::Error> {
        teekey::Store::make(self)
    }
    fn answer(&self, blob: &[u8], data: &[u8]) -> Result<[u8; teekey::ANSWER], teekey::Error> {
        teekey::Store::answer(self, blob, data)
    }
    fn renew(&self, blob: &[u8]) -> Result<Option<Vec<u8>>, teekey::Error> {
        teekey::Store::renew(self, blob)
    }
    fn forget(&self, blob: &[u8]) -> Result<(), teekey::Error> {
        teekey::Store::forget(self, blob)
    }
}

/// One key in the secure world, ready to be asked.
pub struct Key {
    keys: Box<dyn Keys>,
    record: Record,
}

/// A question that is no round of any chain: whether the key answers, and answers alike.
const TRIAL: [u8; BLOCK] = [0xA5; BLOCK];

impl Key {
    /// A new key: made, asked twice, then its record written. What an earlier attempt left on the partition (no header
    /// names it) is deleted first. The caller names the key in the header only after its own proof.
    pub fn new(keys: Box<dyn Keys>, part: &File) -> io::Result<Key> {
        if let Some(old) = Record::read(part, None)? {
            let _ = keys.forget(&old.blob);
        }
        let say = |e: teekey::Error| other(e.to_string());
        let blob = keys.make().map_err(say)?;
        let mut id = [0u8; ID];
        lsys::random(&mut id)?;
        let key = Key { keys, record: Record { id, blob } };
        let made = key.proven().and_then(|()| key.record.write(part));
        if made.is_err() {
            key.forget();
        }
        made.map(|()| key)
    }

    fn proven(&self) -> io::Result<()> {
        let ask = |q: &[u8]| self.keys.answer(&self.record.blob, q).map_err(|e| other(e.to_string()));
        let first = ask(&TRIAL)?;
        if ask(&TRIAL)? != first {
            return Err(other("the key store answers the same question differently"));
        }
        let mut changed = TRIAL;
        if let Some(b) = changed.last_mut() {
            *b ^= 1;
        }
        if ask(&changed)? == first {
            return Err(other("the key store answers different questions alike"));
        }
        Ok(())
    }

    /// The key the header names. One the secure world wants brought up to date (the phone's software changed) is, and
    /// the old one is deleted only once the new one is on the storage and answers as the old would.
    pub fn open(keys: Box<dyn Keys>, part: &File, id: &[u8; ID]) -> io::Result<Key> {
        let record = Record::read(part, Some(id))?.ok_or_else(|| other("the key's record is not on the storage"))?;
        let mut key = Key { keys, record };
        match key.keys.answer(&key.record.blob, &TRIAL) {
            Ok(_) => return Ok(key),
            Err(teekey::Error::Outdated) => {}
            Err(e) => return Err(other(e.to_string())),
        }
        let new = key.keys.renew(&key.record.blob).map_err(|e| other(format!("bringing the key up to date: {e}")))?;
        let new = new.ok_or_else(|| other("the key wants an upgrade and gets none"))?;
        let old = std::mem::replace(&mut key.record.blob, new);
        key.proven()?;
        key.record.write(part)?;
        let _ = key.keys.forget(&old);
        crate::log("secure world: the PIN's key brought up to date with the phone's software");
        Ok(key)
    }

    pub fn id(&self) -> &[u8; ID] {
        &self.record.id
    }

    /// Deletes the key in the secure world: what was kept by it never opens again.
    pub fn forget(&self) {
        if let Err(e) = self.keys.forget(&self.record.blob) {
            crate::log(&format!("secure world: the key was not deleted there ({e}); its record goes from the storage"));
        }
    }
}

impl pinkey::Chip for Key {
    fn run(&self, block: &mut [u8; BLOCK]) -> io::Result<()> {
        let a = self.keys.answer(&self.record.blob, block).map_err(|e| other(e.to_string()))?;
        block.fill(0);
        if let Some(to) = block.first_chunk_mut::<{ teekey::ANSWER }>() {
            *to = a;
        }
        Ok(())
    }
}

/// The phone's guess counter as this module needs one ([`teekey::counter::Counter`]), or a test's.
pub trait Slots {
    fn shape(&self) -> Shape;
    fn keep(&self, slot: u32, key: &[u8], secret: &[u8]) -> Result<(), teekey::Error>;
    fn ask(&self, slot: u32, key: &[u8]) -> Result<Said, teekey::Error>;
}

impl Slots for Counter {
    fn shape(&self) -> Shape {
        self.shape
    }
    fn keep(&self, slot: u32, key: &[u8], secret: &[u8]) -> Result<(), teekey::Error> {
        Counter::keep(self, slot, key, secret)
    }
    fn ask(&self, slot: u32, key: &[u8]) -> Result<Said, teekey::Error> {
        Counter::ask(self, slot, key)
    }
}

/// The chip takes no PIN for so many seconds: the PIN was not looked at.
#[derive(Debug)]
pub struct MustWait(pub u64);

impl std::fmt::Display for MustWait {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the chip that counts wrong PINs takes none for {} s", self.0)
    }
}

impl std::error::Error for MustWait {}

/// The seconds of a [`MustWait`].
pub fn must_wait(e: &io::Error) -> Option<u64> {
    e.get_ref()?.downcast_ref::<MustWait>().map(|w| w.0)
}

/// Where a PIN's slot is and how its key is made from the PIN: the head of the header's blob.
const SLOT_HEAD: usize = 4 + pinkey::SALT;

/// The slot, the salt and what is kept under the PIN and the slot's secret.
pub fn slot_blob(blob: &[u8]) -> Option<(u32, &[u8; pinkey::SALT], &[u8])> {
    let (slot, rest) = blob.split_first_chunk::<4>()?;
    let (salt, inner) = rest.split_first_chunk()?;
    Some((u32::from_le_bytes(*slot), salt, inner))
}

fn slot_key(shape: Shape, pin: &[u8], salt: &[u8; pinkey::SALT]) -> io::Result<Vec<u8>> {
    let mut key = vec![0u8; shape.key];
    pinkey::stretched(pin, salt, b"lumen pin counter key", &mut key).map_err(|e| other(e.to_string()))?;
    Ok(key)
}

/// What stands in for the PIN once the chip gave the slot's secret: both of them.
fn joined(mut secret: Vec<u8>, pin: &[u8]) -> Vec<u8> {
    let mut m = b"lumen pin counter secret".to_vec();
    m.extend_from_slice(&secret);
    let mut out = crypto::sha256(&m).to_vec();
    lsys::wipe(&mut m);
    lsys::wipe(&mut secret);
    // (Room for all of it at once: no copy stays in freed memory.)
    let mut both = Vec::with_capacity(out.len().saturating_add(pin.len()));
    both.extend_from_slice(&out);
    both.extend_from_slice(pin);
    lsys::wipe(&mut out);
    both
}

/// Asks the chip with `pin`: what its data is kept under. A wrong PIN is `PermissionDenied`, one not looked at
/// [`MustWait`].
pub fn count(chip: &dyn Slots, slot: u32, salt: &[u8; pinkey::SALT], pin: &[u8]) -> io::Result<Vec<u8>> {
    let mut key = slot_key(chip.shape(), pin, salt)?;
    let said = chip.ask(slot, &key);
    lsys::wipe(&mut key);
    match said.map_err(|e| other(e.to_string()))? {
        Said::Right(secret) => Ok(joined(secret, pin)),
        Said::Wrong => Err(io::Error::new(io::ErrorKind::PermissionDenied, "wrong PIN")),
        // (Rounded up, and never none: version 1 of the interface does not say how long.)
        Said::Wait(ms) => Err(other_wait(u64::from(ms).div_ceil(1000).max(1))),
    }
}

fn other_wait(secs: u64) -> io::Error {
    io::Error::other(MustWait(secs))
}

/// Puts a new secret in a slot under `pin`: the head for the header's blob, and what the data is to be kept under. The
/// slot is not the one in use (`now`), so the old PIN opens the data until the header names the new one. The last two
/// slots are used: Android takes them from the first one up.
pub fn new_count(chip: &dyn Slots, now: Option<u32>, pin: &[u8]) -> io::Result<(Vec<u8>, Vec<u8>)> {
    let shape = chip.shape();
    let last = shape.slots.saturating_sub(1);
    let slot = if now == Some(last) { last.saturating_sub(1) } else { last };
    let mut salt = [0u8; pinkey::SALT];
    lsys::random(&mut salt)?;
    let mut secret = vec![0u8; shape.secret];
    lsys::random(&mut secret)?;
    let mut key = slot_key(shape, pin, &salt)?;
    let kept = chip.keep(slot, &key, &secret);
    lsys::wipe(&mut key);
    kept.map_err(|e| other(format!("the chip that counts guesses: {e}")))?;
    let mut head = Vec::with_capacity(SLOT_HEAD);
    head.extend_from_slice(&slot.to_le_bytes());
    head.extend_from_slice(&salt);
    Ok((head, joined(secret, pin)))
}

/// Overwrites a slot with a key and a secret nobody has.
pub fn clear_slot(chip: &dyn Slots, slot: u32) {
    let shape = chip.shape();
    let (mut key, mut secret) = (vec![0u8; shape.key], vec![0u8; shape.secret]);
    let random = lsys::random(&mut key).and_then(|()| lsys::random(&mut secret));
    let done = random.map_err(|e| e.to_string());
    if let Err(e) = done.and_then(|()| chip.keep(slot, &key, &secret).map_err(|e| e.to_string())) {
        crate::log(&format!("guess counter: slot {slot} not overwritten: {e}"));
    }
}

/// What is known of a part of the secure world in this start.
#[derive(Clone, Debug, PartialEq)]
enum State {
    /// Not started for the data (none declared, or no PIN keeps the data).
    Unused,
    /// Being started.
    Starting,
    /// Runs, since before the data opened.
    Usable,
    /// Not to be used, and why.
    No(String),
}

struct Part {
    what: &'static str,
    state: Mutex<State>,
    changed: Condvar,
}

static STORE: Part = Part::new("secure world");
static COUNTER: Part = Part::new("guess counter");

impl Part {
    const fn new(what: &'static str) -> Part {
        Part { what, state: Mutex::new(State::Unused), changed: Condvar::new() }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// From `Starting` only: what is known is not changed by what comes late (D149 (4)). Whether it was.
    fn becomes(&self, s: State) -> bool {
        let mut now = self.state();
        let first = *now == State::Starting;
        if first {
            *now = s;
            self.changed.notify_all();
        }
        first
    }

    fn failed(&self, why: &str) {
        if self.becomes(State::No(why.into())) {
            crate::log(&format!("{}: not used: {why}", self.what));
            let idle = |p: &Part| !matches!(*p.state(), State::Starting | State::Usable);
            if idle(&STORE) && idle(&COUNTER) {
                crate::post(crate::Work::NoSecureWorld);
            }
        }
    }

    fn came(&self, name: &str) {
        crate::log(&format!("{}: {name}", self.what));
        self.becomes(State::Usable);
    }

    /// Waits at most `most` while it starts; an error says why it cannot be used.
    fn usable(&self, most: Duration) -> io::Result<()> {
        let s = self.state();
        let (s, _) =
            self.changed.wait_timeout_while(s, most, |s| *s == State::Starting).unwrap_or_else(|p| p.into_inner());
        match &*s {
            State::Usable => Ok(()),
            State::No(why) => Err(other(why.clone())),
            State::Starting => Err(other(format!("the {} has not answered yet", self.what))),
            State::Unused => Err(other(format!("the {} was not started", self.what))),
        }
    }

    /// As [`Part::usable`], for a key that something else keeps so far. One that did not come in time is not used in this
    /// start at all: the data opens without it, and what comes after may have needed the data (D149 (4)).
    fn in_time(&self) -> io::Result<()> {
        let r = self.usable(WAIT_MOVE);
        if r.is_err() {
            self.failed("it did not answer before the data opened");
        }
        r
    }

    fn ready(&self) -> bool {
        *self.state() == State::Usable
    }

    /// Whether it is known that it cannot be used in this start.
    fn out(&self) -> bool {
        matches!(*self.state(), State::No(_))
    }
}

/// Whether this phone declares a key store, and a guess counter (read from its own lists once).
fn declared() -> (bool, bool) {
    static DECLARED: OnceLock<(bool, bool)> = OnceLock::new();
    *DECLARED.get_or_init(|| {
        let phone = vintf::Manifest::load(std::path::Path::new("/"), &vintf::Model::of(&vendorrc::prop));
        (teekey::declared(&phone).is_some(), teekey::counter::declared(&phone))
    })
}

/// Asked once the partitions are there: whether the key store or the counter is to run before the data opens. From then
/// on the ones who need them wait for them.
pub fn wanted() -> bool {
    use crate::userdata::Ask;
    if !matches!(crate::userdata::ask(), Ok(Ask::Pin { .. } | Ask::NewPin)) {
        return false;
    }
    let (store, counter) = declared();
    for (part, there) in [(&STORE, store), (&COUNTER, counter)] {
        if there {
            *part.state() = State::Starting;
        }
    }
    store || counter
}

/// Neither will come, and why.
pub fn failed(why: &str) {
    STORE.failed(why);
    COUNTER.failed(why);
}

/// The service managers answer, the secure world's daemon was started: finds the key store and the counter, each on a
/// thread (they wait for the maker's programs).
pub fn managers_ready() {
    let store = || {
        let t = Instant::now();
        let found = teekey::Store::open();
        let ms = t.elapsed().as_millis();
        match found {
            Ok(Some(s)) if s.level == teekey::Level::Software => {
                STORE.failed(&format!("{} is a program of Android's side, no secure world ({ms} ms)", s.name))
            }
            Ok(Some(s)) => STORE.came(&format!("{} answers ({:?}, {ms} ms)", s.name, s.level)),
            Ok(None) => STORE.failed(&format!("the key store the phone declares did not start ({ms} ms)")),
            Err(e) => STORE.failed(&e.to_string()),
        }
    };
    let counter = || {
        let t = Instant::now();
        let found = Counter::open();
        let ms = t.elapsed().as_millis();
        match found {
            Ok(Some(c)) => COUNTER.came(&format!("answers, {} slots ({ms} ms)", c.shape.slots)),
            Ok(None) => COUNTER.failed(&format!("the one the phone declares did not start ({ms} ms)")),
            Err(e) => COUNTER.failed(&e.to_string()),
        }
    };
    let finds: [(&Part, &str, fn()); 2] = [(&STORE, "keystore", store), (&COUNTER, "counter", counter)];
    for (part, name, find) in finds {
        if *part.state() == State::Starting
            && let Err(e) = std::thread::Builder::new().name(name.into()).spawn(find)
        {
            part.failed(&format!("no thread to find it: {e}"));
        }
    }
}

/// The key store itself, once it is known to be usable. Opened for each use: the maker's program may have ended and
/// started again since.
fn store() -> io::Result<Box<dyn Keys>> {
    match teekey::Store::open() {
        Ok(Some(s)) if s.level != teekey::Level::Software => Ok(Box::new(s)),
        Ok(_) => Err(other("the key store is gone")),
        Err(e) => Err(other(e.to_string())),
    }
}

fn counter() -> io::Result<Box<dyn Slots>> {
    match Counter::open() {
        Ok(Some(c)) => Ok(Box::new(c)),
        Ok(None) => Err(other("the guess counter is gone")),
        Err(e) => Err(other(e.to_string())),
    }
}

/// The key store for data it keeps already: waited for as long as a start takes.
pub fn needed() -> io::Result<Box<dyn Keys>> {
    STORE.usable(WAIT_NEEDED).and_then(|()| store())
}

/// The counter for data it guards already.
pub fn counter_needed() -> io::Result<Box<dyn Slots>> {
    COUNTER.usable(WAIT_NEEDED).and_then(|()| counter())
}

/// The key store for a key that something else keeps so far, during a start.
pub fn to_move() -> io::Result<Box<dyn Keys>> {
    STORE.in_time().and_then(|()| store())
}

/// As [`to_move`], the counter.
pub fn counter_to_move() -> io::Result<Box<dyn Slots>> {
    COUNTER.in_time().and_then(|()| counter())
}

/// Whether the key store can be used now, without waiting.
pub fn ready() -> bool {
    STORE.ready()
}

/// Whether it is known that the key store cannot be used in this start.
pub fn out() -> bool {
    STORE.out()
}

/// As [`out`], the counter.
pub fn counter_out() -> bool {
    COUNTER.out()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use pinkey::Chip;
    use std::sync::Arc;

    /// A key store in memory: blobs are `version, number`; the key of number n answers with a hash under n.
    #[derive(Default)]
    pub struct Fake {
        pub made: u8,
        pub version: u8,
        pub gone: Vec<Vec<u8>>,
        /// Answers are never the same twice.
        pub moody: bool,
        pub asked: u64,
    }

    #[derive(Clone, Default)]
    pub struct FakeKeys(pub Arc<Mutex<Fake>>);

    impl Keys for FakeKeys {
        fn make(&self) -> Result<Vec<u8>, teekey::Error> {
            let mut f = self.0.lock().expect("lock");
            f.made += 1;
            Ok(vec![f.version, f.made])
        }
        fn answer(&self, blob: &[u8], data: &[u8]) -> Result<[u8; 32], teekey::Error> {
            let mut f = self.0.lock().expect("lock");
            f.asked += 1;
            if f.gone.iter().any(|g| g == blob) || blob.len() != 2 {
                return Err(teekey::Error::Refused(-33));
            }
            if blob[0] != f.version {
                return Err(teekey::Error::Outdated);
            }
            let mut m = vec![blob[1]];
            m.extend_from_slice(data);
            if f.moody {
                m.extend_from_slice(&f.asked.to_le_bytes());
            }
            Ok(crypto::sha256(&m))
        }
        fn renew(&self, blob: &[u8]) -> Result<Option<Vec<u8>>, teekey::Error> {
            let v = self.0.lock().expect("lock").version;
            Ok((blob[0] != v).then(|| vec![v, blob[1]]))
        }
        fn forget(&self, blob: &[u8]) -> Result<(), teekey::Error> {
            self.0.lock().expect("lock").gone.push(blob.to_vec());
            Ok(())
        }
    }

    /// A guess counter in memory: 4 slots; `wait` as the chip's own wait.
    #[derive(Default)]
    pub struct Chip4 {
        pub slots: [(Vec<u8>, Vec<u8>); 4],
        pub wait: u32,
        pub wrong: u32,
    }

    #[derive(Clone, Default)]
    pub struct FakeSlots(pub Arc<Mutex<Chip4>>);

    impl Slots for FakeSlots {
        fn shape(&self) -> Shape {
            Shape { slots: 4, key: 16, secret: 16 }
        }
        fn keep(&self, slot: u32, key: &[u8], secret: &[u8]) -> Result<(), teekey::Error> {
            self.0.lock().expect("lock").slots[slot as usize] = (key.to_vec(), secret.to_vec());
            Ok(())
        }
        fn ask(&self, slot: u32, key: &[u8]) -> Result<Said, teekey::Error> {
            let mut c = self.0.lock().expect("lock");
            if c.wait > 0 {
                return Ok(Said::Wait(c.wait));
            }
            let (k, secret) = c.slots[slot as usize].clone();
            if k == key {
                return Ok(Said::Right(secret));
            }
            c.wrong += 1;
            Ok(Said::Wrong)
        }
    }

    pub fn part(name: &str) -> (std::path::PathBuf, File) {
        let p = std::env::temp_dir().join(format!("lumen-tee-{name}-{}", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let f = File::options().read(true).write(true).create_new(true).open(&p).expect("file");
        f.set_len(4 << 20).expect("length");
        (p, f)
    }

    #[test]
    fn a_key_is_made_kept_and_found_again() {
        let (path, f) = part("kept");
        let store = FakeKeys::default();
        let key = Key::new(Box::new(store.clone()), &f).expect("made");
        let id = *key.id();
        let mut a = [7; BLOCK];
        key.run(&mut a).expect("answers");
        assert!(a[..32] != [7; 32] && a[32..].iter().all(|b| *b == 0));
        // The first copy torn: the second serves.
        f.write_all_at(&[0; 100], COPIES[0]).expect("write");
        let again = Key::open(Box::new(store.clone()), &f, &id).expect("opened");
        let mut b = [7; BLOCK];
        again.run(&mut b).expect("answers");
        assert_eq!(a, b);
        // Another name, or both copies gone: an error, never another key.
        assert!(Key::open(Box::new(store.clone()), &f, &[1; ID]).is_err());
        f.write_all_at(&[0; 100], COPIES[1]).expect("write");
        assert!(Key::open(Box::new(store), &f, &id).is_err());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn an_outdated_key_is_renewed_before_the_old_goes() {
        let (path, f) = part("renewed");
        let store = FakeKeys::default();
        let key = Key::new(Box::new(store.clone()), &f).expect("made");
        let (id, mut a) = (*key.id(), [7; BLOCK]);
        key.run(&mut a).expect("answers");
        store.0.lock().expect("lock").version = 1;
        let new = Key::open(Box::new(store.clone()), &f, &id).expect("renewed");
        let mut b = [7; BLOCK];
        new.run(&mut b).expect("answers");
        assert_eq!(a, b, "the same key");
        assert_eq!(Record::read(&f, Some(&id)).expect("read").expect("there").blob, [1, 1]);
        assert_eq!(store.0.lock().expect("lock").gone, [vec![0, 1]]);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_key_store_that_is_not_steady_is_not_used() {
        let (path, f) = part("moody");
        let store = FakeKeys::default();
        store.0.lock().expect("lock").moody = true;
        assert!(Key::new(Box::new(store.clone()), &f).is_err());
        assert_eq!(store.0.lock().expect("lock").gone.len(), 1, "the key it made is deleted");
        assert_eq!(Record::read(&f, None).expect("read"), None);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn broken_records_are_none() {
        let r = Record { id: [3; ID], blob: vec![9; 500] };
        let good = r.encode();
        assert_eq!(Record::parse(&good), Some(r));
        for n in 0..good.len() {
            assert_eq!(Record::parse(&good[..n]), None, "{n} bytes");
        }
        for at in (0..10).chain(12..good.len()) {
            let mut bad = good.clone();
            bad[at] ^= 0x10;
            assert_eq!(Record::parse(&bad), None, "byte {at}");
        }
        assert!(COPIES[1] as usize + HEAD + teekey::BLOB_MOST <= END);
        assert!(COPIES[0] as usize + HEAD + teekey::BLOB_MOST <= COPIES[1] as usize);
    }
}
