//! The phone's guess counter (Android calls it Weaver): slots in a secure chip, each a secret given only for the right
//! key, with a wait after wrong ones that the chip itself keeps (D51 (3), D57).
//!
//! Source: AOSP `hardware/interfaces` `weaver/1.0` and `weaver/aidl` (versions 1 to 3; version 1 has no status in its
//! answer, only errors). The methods' order differs between the two.
use super::{Error, INSTANCE, START_TIME, wire};
use binder::driver::{Remote, Reply};
use binder::parcel::{BadParcel, Parcel, Reader};
use binder::{aidl, hidl};

const AIDL: &str = "android.hardware.weaver.IWeaver";
const HIDL: &str = "android.hardware.weaver@1.0::IWeaver";
const CONFIG: u32 = 1;

/// What the chip says of a key.
#[derive(Debug, PartialEq, Eq)]
pub enum Said {
    Right(Vec<u8>),
    Wrong,
    /// Not looked at: the slot takes no key for this long.
    Wait(u32),
}

/// How many slots it has, and the bytes of a key and of a secret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub slots: u32,
    pub key: usize,
    pub secret: usize,
}

impl Shape {
    /// Foreign numbers: only a shape that is of use (two slots, a key and a secret nobody guesses).
    fn of(slots: u32, key: u32, secret: u32) -> Result<Shape, Error> {
        let sizes = |n: u32| usize::try_from(n).ok().filter(|n| (16..=256).contains(n));
        match (sizes(key), sizes(secret)) {
            (Some(key), Some(secret)) if (2..=i32::MAX as u32).contains(&slots) => Ok(Shape { slots, key, secret }),
            _ => Err(Error::Failed(format!("a counter of {slots} slots, {key}-byte keys, {secret}-byte secrets"))),
        }
    }
}

enum Kind {
    Hidl { _open: hidl::ServiceManager },
    Aidl(aidl::ServiceManager),
}

pub struct Counter {
    kind: Kind,
    hal: Remote,
    pub shape: Shape,
}

/// Whether the phone's own lists declare one.
pub fn declared(phone: &vintf::Manifest) -> bool {
    phone.aidl(&format!("{AIDL}/{INSTANCE}")).is_some()
        || phone.transport(HIDL, INSTANCE) == Some(vintf::Transport::Hwbinder)
}

impl Counter {
    /// The one the phone declares, started if it is not running; None: it declares none.
    pub fn open() -> Result<Option<Counter>, Error> {
        let name = format!("{AIDL}/{INSTANCE}");
        if let Ok(sm) = aidl::ServiceManager::for_device("/dev/binder", &vendorrc::prop)
            && sm.is_declared(&name).unwrap_or(false)
        {
            let (hal, _) =
                sm.wait_for(&name, START_TIME)?.ok_or_else(|| Error::Failed(format!("{name}: not there")))?;
            return Counter::known(Kind::Aidl(sm), hal).map(Some);
        }
        let Ok(sm) = hidl::ServiceManager::open() else { return Ok(None) };
        if sm.transport(HIDL, INSTANCE)? != hidl::Transport::Hwbinder {
            return Ok(None);
        }
        let Some(hal) = sm.wait_for(HIDL, INSTANCE, START_TIME)? else { return Ok(None) };
        Counter::known(Kind::Hidl { _open: sm }, hal).map(Some)
    }

    fn known(kind: Kind, hal: Remote) -> Result<Counter, Error> {
        let mut c = Counter { kind, hal, shape: Shape { slots: 0, key: 0, secret: 0 } };
        let r = c.call(CONFIG, &c.request())?;
        let mut d = r.reader();
        let shape = match &c.kind {
            Kind::Hidl { .. } => hidl_shape(&mut d)?,
            Kind::Aidl(_) => aidl_shape(&mut d)?,
        };
        drop(r);
        c.shape = shape;
        Ok(c)
    }

    fn request(&self) -> Parcel {
        match &self.kind {
            Kind::Hidl { .. } => Parcel::hidl(HIDL),
            Kind::Aidl(sm) => Parcel::aidl(sm.wire, AIDL),
        }
    }

    fn call(&self, code: u32, p: &Parcel) -> Result<Reply<'_>, Error> {
        self.hal.call(code, p, false)?.ok_or_else(|| Error::Failed(format!("counter call {code}: no reply")))
    }

    /// Puts a key and its secret in a slot; what was there is gone for good.
    pub fn keep(&self, slot: u32, key: &[u8], secret: &[u8]) -> Result<(), Error> {
        let mut p = self.request();
        p.u32(slot);
        match &self.kind {
            Kind::Hidl { .. } => {
                p.hidl_bytes(key);
                p.hidl_bytes(secret);
                let r = self.call(2, &p)?;
                let mut d = r.reader();
                d.hidl_status()?;
                super::code(d.i32()?)
            }
            Kind::Aidl(_) => {
                wire::put_bytes(&mut p, key);
                wire::put_bytes(&mut p, secret);
                wire::mint_status(&mut self.call(3, &p)?.reader())
            }
        }
    }

    /// Tries a key on a slot. The chip counts it.
    pub fn ask(&self, slot: u32, key: &[u8]) -> Result<Said, Error> {
        let mut p = self.request();
        p.u32(slot);
        let said = match &self.kind {
            Kind::Hidl { .. } => {
                p.hidl_bytes(key);
                hidl_said(&mut self.call(3, &p)?.reader())
            }
            Kind::Aidl(_) => {
                wire::put_bytes(&mut p, key);
                aidl_said(&mut self.call(2, &p)?.reader())
            }
        }?;
        match said {
            Said::Right(s) if s.len() != self.shape.secret => {
                Err(Error::Failed(format!("a secret of {} bytes, not {}", s.len(), self.shape.secret)))
            }
            s => Ok(s),
        }
    }
}

fn hidl_shape(d: &mut Reader) -> Result<Shape, Error> {
    d.hidl_status()?;
    super::code(d.i32()?)?;
    let b = d.buffer()?;
    let word = |at: usize| b.get(at..).and_then(|b| b.first_chunk::<4>()).map(|w| u32::from_le_bytes(*w));
    match (word(0), word(4), word(8)) {
        (Some(slots), Some(key), Some(secret)) => Shape::of(slots, key, secret),
        _ => Err(BadParcel("a counter's shape cut short".into()).into()),
    }
}

fn aidl_shape(d: &mut Reader) -> Result<Shape, Error> {
    wire::mint_status(d)?;
    let (slots, key, secret) = wire::mint_present(d, |d| Ok((d.u32()?, d.u32()?, d.u32()?)))?;
    Shape::of(slots, key, secret)
}

/// The status words, the same in both (`WeaverReadStatus`).
fn said(status: i32, wait_ms: u64, secret: Vec<u8>) -> Result<Said, Error> {
    match status {
        0 => Ok(Said::Right(secret)),
        2 => Ok(Said::Wrong),
        3 => Ok(Said::Wait(u32::try_from(wait_ms).unwrap_or(u32::MAX))),
        c => Err(Error::Refused(c)),
    }
}

fn hidl_said(d: &mut Reader) -> Result<Said, Error> {
    d.hidl_status()?;
    let status = d.i32()?;
    // The answer: the wait at 0, the secret's vector at 8, its bytes in a buffer of their own.
    let b = d.buffer()?;
    let word = |at: usize| b.get(at..).and_then(|b| b.first_chunk::<4>()).map(|w| u32::from_le_bytes(*w));
    let (Some(wait), Some(len)) = (word(0), word(16)) else {
        return Err(BadParcel("a counter's answer cut short".into()).into());
    };
    let secret = if status == 0 && len > 0 {
        let s = d.buffer()?;
        usize::try_from(len).ok().and_then(|n| s.get(..n)).map(<[u8]>::to_vec)
    } else {
        Some(vec![])
    };
    said(status, wait.into(), secret.ok_or_else(|| BadParcel("a secret cut short".into()))?)
}

fn aidl_said(d: &mut Reader) -> Result<Said, Error> {
    match wire::mint_status(d) {
        Ok(()) => {}
        // Version 1 says it as an error, with no word of how long.
        Err(Error::Refused(c @ 2..=3)) => return said(c, 0, vec![]),
        Err(e) => return Err(e),
    }
    let (wait, secret, status) = wire::mint_present(d, |d| {
        let wait = d.i64()?;
        let secret = wire::bytes(d)?;
        // Version 1's answer ends here, and is a right one.
        let status = if d.remaining() >= 4 { d.i32()? } else { 0 };
        Ok((wait, secret, status))
    })?;
    said(status, u64::try_from(wait).unwrap_or(u64::MAX), secret)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(wait: i64, secret: &[u8], status: Option<i32>) -> Parcel {
        let mut p = Parcel::aidl_ok();
        p.i32(1);
        p.aidl_parcelable(|p| {
            p.i64(wait);
            wire::put_bytes(p, secret);
            if let Some(s) = status {
                p.i32(s);
            }
        });
        p
    }

    #[test]
    fn answers_of_every_version() {
        let read = |p: &Parcel| aidl_said(&mut p.reader());
        assert_eq!(read(&answer(0, &[7; 16], Some(0))), Ok(Said::Right(vec![7; 16])));
        assert_eq!(read(&answer(0, &[7; 16], None)), Ok(Said::Right(vec![7; 16])), "version 1");
        assert_eq!(read(&answer(0, &[], Some(2))), Ok(Said::Wrong));
        assert_eq!(read(&answer(30_000, &[], Some(3))), Ok(Said::Wait(30_000)));
        assert_eq!(read(&answer(-1, &[], Some(3))), Ok(Said::Wait(u32::MAX)));
        assert_eq!(read(&answer(0, &[], Some(1))), Err(Error::Refused(1)));
        let refused = |c| read(&Parcel::aidl_error(aidl::EX_SERVICE_SPECIFIC, "", c));
        assert_eq!((refused(2), refused(3)), (Ok(Said::Wrong), Ok(Said::Wait(0))));
        assert_eq!(refused(1), Err(Error::Refused(1)));
    }

    #[test]
    fn hidl_answers() {
        let with = |status: i32, wait: u32, secret: &[u8]| {
            let mut p = Parcel::new();
            p.i32(0);
            p.i32(status);
            let mut b = [0u8; 24];
            b[..4].copy_from_slice(&wait.to_le_bytes());
            b[16..20].copy_from_slice(&(secret.len() as u32).to_le_bytes());
            let at = p.buffer(b.as_slice(), None);
            if !secret.is_empty() {
                p.buffer(secret, Some((at, 8)));
            }
            p
        };
        let read = |p: &Parcel| hidl_said(&mut p.reader());
        assert_eq!(read(&with(0, 0, &[9; 16])), Ok(Said::Right(vec![9; 16])));
        assert_eq!(read(&with(2, 0, &[])), Ok(Said::Wrong));
        assert_eq!(read(&with(3, 5000, &[])), Ok(Said::Wait(5000)));
        assert!(read(&with(1, 0, &[])).is_err());
    }

    #[test]
    fn broken_answers_and_shapes_are_errors() {
        for n in 0..12 {
            let mut p = Parcel::aidl_ok();
            p.bytes(&vec![1u8; n * 4]);
            assert!(!matches!(aidl_said(&mut p.reader()), Ok(Said::Right(s)) if s.len() > n * 4));
            let _ = (aidl_shape(&mut p.reader()), hidl_said(&mut p.reader()), hidl_shape(&mut p.reader()));
        }
        assert!(Shape::of(64, 16, 16).is_ok());
        assert!(Shape::of(1, 16, 16).is_err() && Shape::of(64, 0, 16).is_err() && Shape::of(64, 16, 1 << 20).is_err());
        assert!(Shape::of(u32::MAX, 16, 16).is_err());
    }
}
