//! The key store's values as bytes: parameters, proofs and answers, in HIDL's and in AIDL's form.
use binder::aidl::Wire;
use binder::driver::Error as Call;
use binder::parcel::{BadParcel, Object, Parcel, Reader};

use crate::{Error, Level, code};

/// Tags: the kind of value in the top four bits, the number below.
const ENUM: u32 = 1 << 28;
const ENUM_REP: u32 = 2 << 28;
const UINT: u32 = 3 << 28;
const BOOL: u32 = 7 << 28;
pub const PURPOSE: u32 = ENUM_REP | 1;
pub const ALGORITHM: u32 = ENUM | 2;
pub const KEY_SIZE: u32 = UINT | 3;
pub const DIGEST: u32 = ENUM_REP | 5;
pub const MIN_MAC_LENGTH: u32 = UINT | 8;
pub const ROLLBACK_RESISTANCE: u32 = BOOL | 303;
pub const NO_AUTH_REQUIRED: u32 = BOOL | 503;
pub const MAC_LENGTH: u32 = UINT | 1003;

pub const HMAC: u32 = 128;
pub const SIGN: u32 = 2;
pub const SHA_256: u32 = 4;

pub struct Param(pub u32, pub Value);

#[derive(Clone, Copy)]
pub enum Value {
    Algorithm(u32),
    Purpose(u32),
    Digest(u32),
    Number(u32),
    Yes,
}

impl Value {
    fn word(self) -> u32 {
        match self {
            Value::Algorithm(v) | Value::Purpose(v) | Value::Digest(v) | Value::Number(v) => v,
            Value::Yes => 1,
        }
    }

    /// Its place in AIDL's `KeyParameterValue` union.
    fn arm(self) -> i32 {
        match self {
            Value::Algorithm(_) => 1,
            Value::Digest(_) => 4,
            Value::Purpose(_) => 7,
            Value::Yes => 10,
            Value::Number(_) => 11,
        }
    }
}

/// HIDL's `KeyParameter`: the tag at 0, the value (a union with 64-bit arms) at 8, an empty `blob` vector at 16.
const PARAM: usize = 32;
const PARAM_BLOB: usize = 16;

pub fn hidl_params(p: &mut Parcel, params: &[Param]) {
    let mut elems = Vec::with_capacity(params.len().saturating_mul(PARAM));
    for Param(tag, v) in params {
        elems.extend_from_slice(&u64::from(*tag).to_le_bytes());
        elems.extend_from_slice(&u64::from(v.word()).to_le_bytes());
        elems.extend_from_slice(&EMPTY);
    }
    let elems: Box<[u8]> = elems.into();
    let outer = p.buffer(vector(elems.as_ptr(), params.len()), None);
    let inner = p.buffer(elems, Some((outer, 0)));
    for i in 0..params.len() {
        p.buffer([].as_slice(), Some((inner, i.saturating_mul(PARAM).saturating_add(PARAM_BLOB))));
    }
}

/// An empty vector: no elements, and the memory (none) its own, as libhidl leaves one.
const EMPTY: [u8; 16] = [0; 16];

fn vector(data: *const u8, count: usize) -> [u8; 16] {
    let mut h = EMPTY;
    if count > 0 {
        h[..8].copy_from_slice(&(data as u64).to_le_bytes());
    }
    h[8..12].copy_from_slice(&(count as u32).to_le_bytes());
    h
}

/// A `HardwareAuthToken` that proves nothing: all zero, its `mac` vector (at 40) empty.
pub fn hidl_no_token(p: &mut Parcel) {
    let t = p.buffer([0u8; 56].as_slice(), None);
    p.buffer([].as_slice(), Some((t, 40)));
}

/// A `VerificationToken` that proves nothing: its parameters (at 16) and `mac` (at 40) empty.
pub fn hidl_no_verification(p: &mut Parcel) {
    let t = p.buffer([0u8; 56].as_slice(), None);
    p.buffer([].as_slice(), Some((t, 16)));
    p.buffer([].as_slice(), Some((t, 40)));
}

/// Passes over a `vec<KeyParameter>` in an answer.
pub fn skip_hidl_params(d: &mut Reader) -> Result<(), BadParcel> {
    let (n, elems) = d.hidl_vec_raw()?;
    if elems.len() < n.saturating_mul(PARAM) {
        return Err(BadParcel(format!("{n} parameters in {} bytes", elems.len())));
    }
    for i in 0..n {
        // An empty blob has no buffer, or the record of none.
        let at = i.saturating_mul(PARAM).saturating_add(PARAM_BLOB).saturating_add(8);
        let len = elems.get(at..).and_then(|b| b.first_chunk::<4>()).map_or(0, |b| u32::from_le_bytes(*b));
        if len > 0 || d.at_object() {
            d.buffer()?;
        } else {
            d.no_buffer();
        }
    }
    Ok(())
}

pub fn put_bytes(p: &mut Parcel, b: &[u8]) {
    p.i32(b.len() as i32);
    p.bytes(b);
}

/// A `byte[]` (a null one reads as empty).
pub fn bytes(d: &mut Reader) -> Result<Vec<u8>, BadParcel> {
    let n = d.i32()?;
    match usize::try_from(n) {
        Err(_) => Ok(vec![]),
        Ok(n) if n > d.remaining() => Err(BadParcel(format!("{n} bytes in {}", d.remaining()))),
        Ok(n) => Ok(d.bytes(n)?.to_vec()),
    }
}

pub fn mint_params(p: &mut Parcel, params: &[Param]) {
    p.i32(params.len() as i32);
    for Param(tag, v) in params {
        p.i32(1);
        p.aidl_parcelable(|p| {
            p.i32(*tag as i32);
            p.i32(1);
            p.i32(v.arm());
            p.i32(v.word() as i32);
        });
    }
}

/// KeyMint gives its error codes as a service's own errors.
pub fn mint_status(d: &mut Reader) -> Result<(), Error> {
    // The code itself: read beside the binder crate's words, which hold it as text.
    let mut again = d.clone();
    match d.aidl_status() {
        Ok(()) => Ok(()),
        Err(Call::Exception(binder::aidl::EX_SERVICE_SPECIFIC, why)) => {
            again.i32()?;
            again.string16()?;
            let trace = again.i32()?;
            if trace > 4 {
                again.bytes((trace as usize).saturating_sub(4))?;
            }
            code(again.i32()?)?;
            Err(Error::Failed(why))
        }
        Err(e) => Err(e.into()),
    }
}

/// A returned parcelable: the mark that it is there, then `read` of its fields.
pub fn mint_present<'a, T>(
    d: &mut Reader<'a>,
    read: impl FnOnce(&mut Reader<'a>) -> Result<T, BadParcel>,
) -> Result<T, BadParcel> {
    if d.i32()? == 0 {
        return Err(BadParcel("nothing where an answer belongs".into()));
    }
    d.aidl_parcelable(read)
}

pub fn mint_info(d: &mut Reader) -> Result<(Level, String), BadParcel> {
    mint_present(d, |d| {
        d.i32()?;
        Ok((Level::of(d.u32()?), d.string16()?.unwrap_or_default()))
    })
}

/// `BeginResult`: the challenge, the parameters, the operation.
pub fn mint_begun<'a>(d: &mut Reader<'a>, wire: Wire) -> Result<Object<'a>, BadParcel> {
    mint_present(d, |d| {
        d.i64()?;
        let n = d.i32()?;
        if n > 0 && n as usize > d.remaining() / 8 {
            return Err(BadParcel(format!("{n} parameters in {} bytes", d.remaining())));
        }
        for _ in 0..n {
            mint_present(d, |_| Ok(()))?;
        }
        Ok(d.aidl_binder(wire)?.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use broken::Rng;

    const WIRE: Wire = Wire { sdk: 34, vendor: false };

    fn words(p: &Parcel) -> Vec<i32> {
        let mut r = p.reader();
        std::iter::from_fn(|| r.i32().ok()).collect()
    }

    #[test]
    fn a_parameter_in_aidl() {
        let mut p = Parcel::new();
        mint_params(&mut p, &[Param(KEY_SIZE, Value::Number(256)), Param(NO_AUTH_REQUIRED, Value::Yes)]);
        // Count; per element: there, its size, the tag, the union there, its arm, the value.
        let want = [2, 1, 20, 0x3000_0003, 1, 11, 256, 1, 20, 0x7000_01f7, 1, 10, 1];
        assert_eq!(words(&p), want);
    }

    #[test]
    fn answers_of_keymint() {
        let refused = Parcel::aidl_error(binder::aidl::EX_SERVICE_SPECIFIC, "old", -62);
        assert_eq!(mint_status(&mut refused.reader()), Err(Error::Outdated));
        let refused = Parcel::aidl_error(binder::aidl::EX_SERVICE_SPECIFIC, "", -33);
        assert_eq!(mint_status(&mut refused.reader()), Err(Error::Refused(-33)));
        assert!(matches!(mint_status(&mut Parcel::aidl_exception(-5, "x").reader()), Err(Error::Failed(_))));

        let mut p = Parcel::new();
        p.i32(1);
        p.aidl_parcelable(|p| {
            p.i32(300);
            p.i32(1);
            p.string16(Some("Trusty"));
            p.string16(Some("Google"));
            p.bool(false);
        });
        assert_eq!(mint_info(&mut p.reader()), Ok((Level::SecureWorld, "Trusty".into())));

        let mut p = Parcel::new();
        p.i32(1);
        p.aidl_parcelable(|p| {
            p.i64(7);
            mint_params(p, &[Param(KEY_SIZE, Value::Number(1))]);
            p.aidl_remote(WIRE, None);
        });
        assert_eq!(mint_begun(&mut p.reader(), WIRE), Ok(Object::Null));
    }

    #[test]
    fn answers_of_any_bytes_return() {
        let mut rng = Rng(0x7465_656b_6579);
        let mut p = Parcel::aidl_error(binder::aidl::EX_SERVICE_SPECIFIC, "old", -62);
        p.i32(1);
        p.aidl_parcelable(|p| {
            p.i64(7);
            mint_params(p, &[Param(KEY_SIZE, Value::Number(1))]);
            put_bytes(p, b"abcdef");
        });
        let mut valid = vec![];
        let mut r = p.reader();
        while let Ok(w) = r.u32() {
            valid.extend_from_slice(&w.to_le_bytes());
        }
        for _ in 0..50_000 {
            let b = rng.mutate(&valid);
            let new = || Reader::new(&b, &[], (0, usize::MAX));
            let mut r = new();
            let _ = mint_status(&mut r).is_ok() || mint_begun(&mut r, WIRE).is_ok();
            let _ = (mint_begun(&mut new(), WIRE), mint_info(&mut new()), bytes(&mut new()));
            let _ = skip_hidl_params(&mut new());
        }
    }
}
