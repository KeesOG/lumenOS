//! Vendor edge (D78): speaks Android's interfaces to the maker's key store; Lumen asks it in Lumen's terms.
//!
//! One thing is asked of a phone's secure world (D51, D57): a key made there that never leaves it, and the answer
//! (HMAC-SHA-256) that key gives to 256 bytes. The PIN's chain goes through it (`pinkey`), so a copied disk cannot be
//! guessed on another machine. [`Store::open`] finds the phone's key store, [`Store::make`] makes the key and gives
//! its blob (the key sealed by the secure world: no secret of ours, useless on another phone), [`Store::answer`] uses it.
//!
//! Three generations are spoken: KeyMint (AIDL, Android 12 on), Keymaster 4.x and 3.0 (HIDL, Android 9 and 8).
//! Source: AOSP `hardware/interfaces` `security/keymint/aidl` and `keymaster/3.0`, `4.0`, `4.1` (interfaces and types).
//!
//! Never called, on any phone: `deleteAllKeys`, `destroyAttestationIds` (they destroy what the maker put there).
//! What a key store answers is foreign: read through the binder crate's checked readers.
#![cfg_attr(
    not(test),
    deny(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used, clippy::arithmetic_side_effects)
)]

use std::time::Duration;

use binder::driver::{Remote, Reply};
use binder::parcel::{BadParcel, Object, Parcel, Reader};
use binder::{aidl, hidl};

pub mod counter;
mod wire;
use wire::{Param, Value};

const KEYMINT: &str = "android.hardware.security.keymint.IKeyMintDevice";
const OPERATION: &str = "android.hardware.security.keymint.IKeyMintOperation";
const KEYMASTER_4: &str = "android.hardware.keymaster@4.0::IKeymasterDevice";
const KEYMASTER_3: &str = "android.hardware.keymaster@3.0::IKeymasterDevice";
const INSTANCE: &str = "default";
/// How long a key store may take to register: it waits for the secure world itself.
const START_TIME: Duration = Duration::from_secs(10);

/// Bytes the key answers with.
pub const ANSWER: usize = 32;
/// The longest key blob taken from a key store.
pub const BLOB_MOST: usize = 16 << 10;

/// Error codes the client acts on (`ErrorCode`, the same numbers in all generations).
const KEY_REQUIRES_UPGRADE: i32 = -62;
const ROLLBACK_RESISTANCE_UNAVAILABLE: i32 = -67;
const UNSUPPORTED_TAG: i32 = -39;

/// How the key store says it keeps its keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// In a program of Android's side: no better than the PIN alone (D56).
    Software,
    /// In the processor's secure world.
    SecureWorld,
    /// In a chip of its own.
    SecureChip,
}

impl Level {
    fn of(word: u32) -> Level {
        match word {
            1 => Level::SecureWorld,
            2 => Level::SecureChip,
            _ => Level::Software,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// The secure world wants the blob brought up to date first ([`Store::renew`]).
    Outdated,
    /// The key store's own error code.
    Refused(i32),
    /// The call did not work, or its answer is not one.
    Failed(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Outdated => write!(f, "the key wants an upgrade"),
            Error::Refused(c) => write!(f, "key store error {c}"),
            Error::Failed(e) => write!(f, "key store: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<BadParcel> for Error {
    fn from(e: BadParcel) -> Error {
        Error::Failed(e.0)
    }
}

impl From<binder::driver::Error> for Error {
    fn from(e: binder::driver::Error) -> Error {
        Error::Failed(e.to_string())
    }
}

fn code(c: i32) -> Result<(), Error> {
    match c {
        0 => Ok(()),
        KEY_REQUIRES_UPGRADE => Err(Error::Outdated),
        c => Err(Error::Refused(c)),
    }
}

/// The methods used, by their place in the interface.
struct Methods {
    info: u32,
    make: u32,
    upgrade: u32,
    delete: u32,
    begin: u32,
    finish: u32,
    abort: u32,
}
const V3: Methods = Methods { info: 1, make: 3, upgrade: 8, delete: 9, begin: 12, finish: 14, abort: 15 };
const V4: Methods = Methods { info: 1, make: 6, upgrade: 12, delete: 13, begin: 16, finish: 18, abort: 19 };
/// `finish` and `abort` are the operation's own ([`OPERATION`]).
const MINT: Methods = Methods { info: 1, make: 3, upgrade: 6, delete: 7, begin: 10, finish: 3, abort: 4 };

enum Kind {
    /// Keymaster; `tokens`: 4.x, whose calls carry the (empty) proofs of who is there.
    Hidl {
        _open: hidl::ServiceManager,
        name: &'static str,
        methods: &'static Methods,
        tokens: bool,
    },
    Mint(aidl::ServiceManager),
}

/// The phone's key store.
pub struct Store {
    kind: Kind,
    hal: Remote,
    pub level: Level,
    /// What it calls itself, for the log.
    pub name: String,
}

/// The key store the phone's own lists declare, by its interface's name; read from its partitions, nothing is asked or
/// started. None: it has none.
pub fn declared(phone: &vintf::Manifest) -> Option<&'static str> {
    if phone.aidl(&format!("{KEYMINT}/{INSTANCE}")).is_some() {
        return Some(KEYMINT);
    }
    let hidl = |n: &&str| phone.transport(n, INSTANCE) == Some(vintf::Transport::Hwbinder);
    [KEYMASTER_4, KEYMASTER_3].into_iter().find(hidl)
}

impl Store {
    /// The key store the phone declares, started if it is not running; None: it declares none.
    pub fn open() -> Result<Option<Store>, Error> {
        let mint = format!("{KEYMINT}/{INSTANCE}");
        if let Ok(sm) = aidl::ServiceManager::for_device("/dev/binder", &vendorrc::prop)
            && sm.is_declared(&mint).unwrap_or(false)
        {
            let (hal, _) =
                sm.wait_for(&mint, START_TIME)?.ok_or_else(|| Error::Failed(format!("{mint}: not there")))?;
            return Store::known(Kind::Mint(sm), hal).map(Some);
        }
        for (name, methods, tokens) in [(KEYMASTER_4, &V4, true), (KEYMASTER_3, &V3, false)] {
            let Ok(sm) = hidl::ServiceManager::open() else { return Ok(None) };
            // One the phone does not declare never comes: not waited for.
            if sm.transport(name, INSTANCE)? != hidl::Transport::Hwbinder {
                continue;
            }
            if let Some(hal) = sm.wait_for(name, INSTANCE, START_TIME)? {
                return Store::known(Kind::Hidl { _open: sm, name, methods, tokens }, hal).map(Some);
            }
        }
        Ok(None)
    }

    fn known(kind: Kind, hal: Remote) -> Result<Store, Error> {
        let mut s = Store { kind, hal, level: Level::Software, name: String::new() };
        let r = s.call(s.methods().info, &s.request())?;
        let mut d = r.reader();
        let (level, name) = match &s.kind {
            Kind::Mint(_) => {
                d.aidl_status()?;
                wire::mint_info(&mut d)?
            }
            Kind::Hidl { tokens, .. } => {
                d.hidl_status()?;
                if *tokens {
                    (Level::of(d.u32()?), d.hidl_string()?)
                } else {
                    // isSecure, then four abilities.
                    let secure = d.bool()?;
                    for _ in 0..4 {
                        d.bool()?;
                    }
                    (if secure { Level::SecureWorld } else { Level::Software }, d.hidl_string()?)
                }
            }
        };
        drop(r);
        (s.level, s.name) = (level, name);
        Ok(s)
    }

    fn methods(&self) -> &'static Methods {
        match &self.kind {
            Kind::Hidl { methods, .. } => methods,
            Kind::Mint(_) => &MINT,
        }
    }

    fn request(&self) -> Parcel {
        match &self.kind {
            Kind::Hidl { name, .. } => Parcel::hidl(name),
            Kind::Mint(sm) => Parcel::aidl(sm.wire, KEYMINT),
        }
    }

    fn call(&self, code: u32, p: &Parcel) -> Result<Reply<'_>, Error> {
        self.hal.call(code, p, false)?.ok_or_else(|| Error::Failed(format!("call {code}: no reply")))
    }

    /// Whether the call went through and the key store agreed; the reader then stands at the first value.
    fn accepted(&self, d: &mut Reader) -> Result<(), Error> {
        match &self.kind {
            Kind::Hidl { .. } => {
                d.hidl_status()?;
                code(d.i32()?)
            }
            Kind::Mint(_) => wire::mint_status(d),
        }
    }

    /// A new key in the secure world: its blob. Where the phone can, the key is one that cannot be brought back once
    /// deleted.
    pub fn make(&self) -> Result<Vec<u8>, Error> {
        match self.make_with(true) {
            Err(Error::Refused(ROLLBACK_RESISTANCE_UNAVAILABLE | UNSUPPORTED_TAG)) => self.make_with(false),
            r => r,
        }
    }

    fn make_with(&self, gone_for_good: bool) -> Result<Vec<u8>, Error> {
        let mut params = vec![
            Param(wire::ALGORITHM, Value::Algorithm(wire::HMAC)),
            Param(wire::KEY_SIZE, Value::Number(256)),
            Param(wire::PURPOSE, Value::Purpose(wire::SIGN)),
            Param(wire::DIGEST, Value::Digest(wire::SHA_256)),
            Param(wire::MIN_MAC_LENGTH, Value::Number(256)),
            Param(wire::NO_AUTH_REQUIRED, Value::Yes),
        ];
        if gone_for_good {
            params.push(Param(wire::ROLLBACK_RESISTANCE, Value::Yes));
        }
        let mut p = self.request();
        match &self.kind {
            Kind::Hidl { .. } => wire::hidl_params(&mut p, &params),
            Kind::Mint(_) => {
                wire::mint_params(&mut p, &params);
                p.i32(0); // no attestation key
            }
        }
        let r = self.call(self.methods().make, &p)?;
        let mut d = r.reader();
        self.accepted(&mut d)?;
        let blob = match &self.kind {
            Kind::Hidl { .. } => d.hidl_bytes()?,
            Kind::Mint(_) => wire::mint_present(&mut d, wire::bytes)?,
        };
        sized(blob)
    }

    /// The blob of the same key for the phone's software of now; None: this one is up to date. The old one stays good
    /// until [`Store::forget`].
    pub fn renew(&self, blob: &[u8]) -> Result<Option<Vec<u8>>, Error> {
        let mut p = self.request();
        self.put_blob(&mut p, blob);
        self.put_params(&mut p, &[]);
        let r = self.call(self.methods().upgrade, &p)?;
        let mut d = r.reader();
        self.accepted(&mut d)?;
        let new = self.get_bytes(&mut d)?;
        if new.is_empty() { Ok(None) } else { sized(new).map(Some) }
    }

    /// Has the secure world delete the key: nothing sealed with it opens again.
    pub fn forget(&self, blob: &[u8]) -> Result<(), Error> {
        let mut p = self.request();
        self.put_blob(&mut p, blob);
        let r = self.call(self.methods().delete, &p)?;
        self.accepted(&mut r.reader())
    }

    /// The key's answer to `data`: HMAC-SHA-256, worked out inside the secure world.
    pub fn answer(&self, blob: &[u8], data: &[u8]) -> Result<[u8; ANSWER], Error> {
        let mut p = self.request();
        match &self.kind {
            Kind::Hidl { .. } => p.u32(wire::SIGN),
            Kind::Mint(_) => p.i32(wire::SIGN as i32),
        }
        self.put_blob(&mut p, blob);
        self.put_params(
            &mut p,
            &[Param(wire::DIGEST, Value::Digest(wire::SHA_256)), Param(wire::MAC_LENGTH, Value::Number(256))],
        );
        match &self.kind {
            Kind::Hidl { tokens: true, .. } => wire::hidl_no_token(&mut p),
            Kind::Hidl { .. } => {}
            Kind::Mint(_) => p.i32(0),
        }
        let r = self.call(self.methods().begin, &p)?;
        let mut d = r.reader();
        self.accepted(&mut d)?;
        let out = match &self.kind {
            Kind::Hidl { .. } => {
                wire::skip_hidl_params(&mut d)?;
                let operation = d.u64()?;
                drop(r);
                self.finish_hidl(operation, data)
            }
            Kind::Mint(sm) => {
                let operation = match wire::mint_begun(&mut d, sm.wire)? {
                    Object::Handle(h) => sm.binder.remote(h),
                    o => return Err(Error::Failed(format!("begin gave {o:?}"))),
                };
                drop(r);
                finish_mint(sm, &operation, data)
            }
        }?;
        out.as_slice().try_into().map_err(|_| Error::Failed(format!("an answer of {} bytes", out.len())))
    }

    fn finish_hidl(&self, operation: u64, data: &[u8]) -> Result<Vec<u8>, Error> {
        let mut p = self.request();
        p.u64(operation);
        wire::hidl_params(&mut p, &[]);
        p.hidl_bytes(data);
        p.hidl_bytes(&[]);
        if matches!(self.kind, Kind::Hidl { tokens: true, .. }) {
            wire::hidl_no_token(&mut p);
            wire::hidl_no_verification(&mut p);
        }
        let done = self.call(self.methods().finish, &p).and_then(|r| {
            let mut d = r.reader();
            self.accepted(&mut d)?;
            wire::skip_hidl_params(&mut d)?;
            Ok(d.hidl_bytes()?)
        });
        if done.is_err() {
            // The secure world has few places for operations: this one is given back (it may be gone already).
            let mut p = self.request();
            p.u64(operation);
            let _ = self.call(self.methods().abort, &p);
        }
        done
    }

    fn put_blob(&self, p: &mut Parcel, blob: &[u8]) {
        match &self.kind {
            Kind::Hidl { .. } => p.hidl_bytes(blob),
            Kind::Mint(_) => wire::put_bytes(p, blob),
        }
    }

    fn put_params(&self, p: &mut Parcel, params: &[Param]) {
        match &self.kind {
            Kind::Hidl { .. } => wire::hidl_params(p, params),
            Kind::Mint(_) => wire::mint_params(p, params),
        }
    }

    fn get_bytes(&self, d: &mut Reader) -> Result<Vec<u8>, Error> {
        Ok(match &self.kind {
            Kind::Hidl { .. } => d.hidl_bytes()?,
            Kind::Mint(_) => wire::bytes(d)?,
        })
    }
}

fn finish_mint(sm: &aidl::ServiceManager, operation: &Remote, data: &[u8]) -> Result<Vec<u8>, Error> {
    let mut p = Parcel::aidl(sm.wire, OPERATION);
    wire::put_bytes(&mut p, data);
    p.i32(-1); // no signature to check
    p.i32(0); // no proof of who is there,
    p.i32(0); // nor of when
    p.i32(-1); // no confirmation
    let done = operation.call(MINT.finish, &p, false).map_err(Error::from).and_then(|r| {
        let r = r.ok_or_else(|| Error::Failed("finish: no reply".into()))?;
        let mut d = r.reader();
        wire::mint_status(&mut d)?;
        Ok(wire::bytes(&mut d)?)
    });
    if done.is_err() {
        let _ = operation.call(MINT.abort, &Parcel::aidl(sm.wire, OPERATION), false);
    }
    done
}

fn sized(blob: Vec<u8>) -> Result<Vec<u8>, Error> {
    match blob.len() {
        1..=BLOB_MOST => Ok(blob),
        n => Err(Error::Failed(format!("a key blob of {n} bytes"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_levels() {
        assert_eq!(code(0), Ok(()));
        assert_eq!(code(-62), Err(Error::Outdated));
        assert_eq!(code(-33), Err(Error::Refused(-33)));
        assert_eq!([0, 1, 2, 100, 7].map(Level::of), {
            use Level::*;
            [Software, SecureWorld, SecureChip, Software, Software]
        });
        assert!(sized(vec![]).is_err() && sized(vec![0; BLOB_MOST + 1]).is_err() && sized(vec![1]).is_ok());
    }

    /// The calls' numbers against the interfaces' own text (AOSP, the methods in the order they are declared).
    #[test]
    fn methods_are_counted_from_the_interfaces() {
        let at = |list: &str, name: &str| list.split_whitespace().position(|m| m == name).unwrap() as u32 + 1;
        let three = "getHardwareFeatures addRngEntropy generateKey importKey getKeyCharacteristics exportKey attestKey \
                     upgradeKey deleteKey deleteAllKeys destroyAttestationIds begin update finish abort";
        let four = "getHardwareInfo getHmacSharingParameters computeSharedHmac verifyAuthorization addRngEntropy \
                    generateKey importKey importWrappedKey getKeyCharacteristics exportKey attestKey upgradeKey \
                    deleteKey deleteAllKeys destroyAttestationIds begin update finish abort";
        for (list, m) in [(three, &V3), (four, &V4)] {
            let names = ["generateKey", "upgradeKey", "deleteKey", "begin", "finish", "abort"].map(|n| at(list, n));
            assert_eq!(names, [m.make, m.upgrade, m.delete, m.begin, m.finish, m.abort]);
        }
        let mint = "getHardwareInfo addRngEntropy generateKey importKey importWrappedKey upgradeKey deleteKey \
                    deleteAllKeys destroyAttestationIds begin";
        let names = ["generateKey", "upgradeKey", "deleteKey", "begin"].map(|n| at(mint, n));
        assert_eq!(names, [MINT.make, MINT.upgrade, MINT.delete, MINT.begin]);
        let operation = "updateAad update finish abort";
        assert_eq!([at(operation, "finish"), at(operation, "abort")], [MINT.finish, MINT.abort]);
    }
}
