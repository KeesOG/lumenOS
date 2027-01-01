//! What only the web asks for (D157): checking the signatures websites' certificates carry, and the running hash and
//! HMAC a TLS handshake needs. Verifying only. Keys, messages and signatures are a stranger's bytes.

use libcrux_hacl_rs::bignum::{base, bignum_base};
use libcrux_sha2::Digest as _;

/// The hash a web signature is made over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Digest {
    Sha256,
    Sha384,
    Sha512,
}

/// SHA-256 over data that comes in pieces.
#[derive(Clone)]
pub struct Sha256(libcrux_sha2::Sha256);

impl Default for Sha256 {
    fn default() -> Self {
        Self(libcrux_sha2::Sha256::new())
    }
}

impl Sha256 {
    pub fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }

    /// The hash of what came so far; more may follow.
    pub fn so_far(&self) -> [u8; 32] {
        let mut out = [0u8; 32];
        self.0.finish(&mut out);
        out
    }
}

/// HMAC-SHA-256 (RFC 2104) over `parts`, one after the other. None when they are over 4 GiB.
pub fn hmac_sha256(key: &[u8], parts: &[&[u8]]) -> Option<[u8; 32]> {
    let mut out = [0u8; 32];
    libcrux_hmac::hmac_sha2_256_slices(&mut out, key, parts).ok()?;
    Some(out)
}

fn sha2(d: Digest) -> libcrux_sha2::Algorithm {
    match d {
        Digest::Sha256 => libcrux_sha2::Algorithm::Sha256,
        Digest::Sha384 => libcrux_sha2::Algorithm::Sha384,
        Digest::Sha512 => libcrux_sha2::Algorithm::Sha512,
    }
}

/// Whether `sig` (DER) is an ECDSA P-256 signature of `msg` by `public` (an uncompressed point).
pub fn p256_verify(d: Digest, public: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    use libcrux_ecdsa::p256::{PublicKey, Signature, verify};
    let (Ok(key), Ok(sig)) = (PublicKey::try_from(public), Signature::from_der(sig)) else { return false };
    public.len() == 65 && verify(sha2(d), msg, &sig, &key).is_ok()
}

/// Whether `sig` (DER) is an ECDSA P-384 signature of `msg` by `public` (an uncompressed point).
pub fn p384_verify(d: Digest, public: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    use libcrux_ecdsa::p384::{PublicKey, Signature, verify};
    let (Ok(key), Ok(sig)) = (PublicKey::try_from(public), Signature::from_der(sig)) else { return false };
    public.len() == 97 && verify(sha2(d), msg, &sig, &key).is_ok()
}

/// The modulus of an RSA public key (RFC 8017, `RSAPublicKey` in DER): 2048 to 4096 bits in whole bytes, odd, with the
/// exponent 65537. Every other key is refused: none is used by a web certificate that browsers accept.
fn rsa_modulus(der: &[u8]) -> Option<&[u8]> {
    let (body, rest) = der_value(der, 0x30)?;
    let (n, after) = der_value(body, 2)?;
    let (e, end) = der_value(after, 2)?;
    let n = n.strip_prefix(&[0])?; // the top bit is set, so DER puts a zero before it
    let sized = (256..=512).contains(&n.len()) && n.len() % 8 == 0;
    let good = sized && n.first()? & 0x80 != 0 && n.last()? & 1 == 1;
    (good && rest.is_empty() && end.is_empty() && e == [1, 0, 1]).then_some(n)
}

/// The value of the DER element at the start of `b`, when its tag is `tag`, and what follows it.
fn der_value(b: &[u8], tag: u8) -> Option<(&[u8], &[u8])> {
    let (&[t, first], rest) = b.split_first_chunk::<2>()?;
    if t != tag {
        return None;
    }
    // A length in its shortest form only, as DER demands.
    let (len, rest) = match first {
        0..=0x7f => (usize::from(first), rest),
        0x81 => rest.split_first().map(|(&l, r)| (usize::from(l), r)).filter(|(l, _)| *l > 0x7f)?,
        0x82 => {
            let (&l, r) = rest.split_first_chunk::<2>()?;
            Some((usize::from(u16::from_be_bytes(l)), r)).filter(|(l, _)| *l > 0xff)?
        }
        _ => return None,
    };
    rest.split_at_checked(len)
}

/// Whether `sig` is an RSA-PSS signature of `msg` by `public` (DER `RSAPublicKey`), its salt as long as the hash (TLS
/// 1.3's rule).
pub fn rsa_pss_verify(d: Digest, public: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    let Some(n) = rsa_modulus(public) else { return false };
    let (alg, salt) = match d {
        Digest::Sha256 => (libcrux_rsa::DigestAlgorithm::Sha2_256, 32),
        Digest::Sha384 => (libcrux_rsa::DigestAlgorithm::Sha2_384, 48),
        Digest::Sha512 => (libcrux_rsa::DigestAlgorithm::Sha2_512, 64),
    };
    let Ok(key) = libcrux_rsa::VarLenPublicKey::try_from(n) else { return false };
    sig.len() == n.len() && libcrux_rsa::verify_varlen(alg, &key, msg, salt, sig).is_ok()
}

/// Whether `sig` is an RSA PKCS#1 v1.5 signature (RFC 8017, 8.2.2) of `msg` by `public` (DER `RSAPublicKey`). HACL*
/// gives the power; the block it must equal is made here and compared whole, as the RFC says to: nothing of what the
/// signature holds is parsed (parsing it is where others were forged against).
pub fn rsa_pkcs1_verify(d: Digest, public: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    rsa_pkcs1(d, public, msg, sig).unwrap_or(false)
}

fn rsa_pkcs1(d: Digest, public: &[u8], msg: &[u8], sig: &[u8]) -> Option<bool> {
    let n_bytes = rsa_modulus(public)?;
    // The same length, so the plain comparison is one of numbers.
    if sig.len() != n_bytes.len() || sig >= n_bytes {
        return Some(false);
    }
    let bytes = u32::try_from(n_bytes.len()).ok()?;
    let limbs = bytes / 8;
    let zero = || vec![0u64; limbs as usize];
    let (mut n, mut r2, mut s, mut m) = (zero(), zero(), zero(), zero());
    // As HACL*'s own RSA-PSS check does it: n is odd and has its top bit, s < n, both checked above.
    bignum_base::bn_from_bytes_be_uint64(bytes, n_bytes, &mut n);
    bignum_base::bn_from_bytes_be_uint64(bytes, sig, &mut s);
    base::bn_precomp_r2_mod_n_u64(limbs, bytes * 8 - 1, &n, &mut r2);
    let mu = base::mod_inv_uint64(*n.first()?);
    base::bn_mod_exp_vartime_precomp_u64(limbs, &n, mu, &r2, &s, 17, &[65537], &mut m);
    let mut got = vec![0u8; n_bytes.len()];
    bignum_base::bn_to_bytes_be_uint64(bytes, &m, &mut got);
    Some(got == pkcs1_block(d, msg, n_bytes.len())?)
}

/// 00 01 FF.. 00, then the hash's name and the hash (RFC 8017, 9.2), `len` bytes in all.
fn pkcs1_block(d: Digest, msg: &[u8], len: usize) -> Option<Vec<u8>> {
    let (id, hash) = match d {
        Digest::Sha256 => (1, libcrux_sha2::sha256(msg).to_vec()),
        Digest::Sha384 => (2, libcrux_sha2::sha384(msg).to_vec()),
        Digest::Sha512 => (3, libcrux_sha2::sha512(msg).to_vec()),
    };
    let size = u8::try_from(hash.len()).ok()?;
    let mut end = vec![0x30, 17 + size, 0x30, 13, 6, 9, 0x60, 0x86, 0x48, 1, 0x65, 3, 4, 2, id, 5, 0, 4, size];
    end.extend_from_slice(&hash);
    let mut block = vec![0xff; len.checked_sub(end.len() + 1)?];
    *block.get_mut(0)? = 0;
    *block.get_mut(1)? = 1;
    block.push(0);
    block.extend_from_slice(&end);
    Some(block)
}

#[cfg(test)]
mod tests {
    use super::*;

    type Check = fn(Digest, &[u8], &[u8], &[u8]) -> bool;

    /// Name, check, hash, key, signature.
    type Case = (String, Check, Digest, Vec<u8>, Vec<u8>);

    /// Made with OpenSSL (`testdata/`): every kind of signature, by another implementation than the one that checks.
    fn cases() -> Vec<Case> {
        let file = |n: &str| std::fs::read(format!("{}/testdata/{n}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let hashes = [(256, Digest::Sha256), (384, Digest::Sha384), (512, Digest::Sha512)];
        let kinds: [(&str, &str, Check); 6] = [
            ("rsa2048", "rsa2048-pkcs1", rsa_pkcs1_verify),
            ("rsa4096", "rsa4096-pkcs1", rsa_pkcs1_verify),
            ("rsa2048", "rsa2048-pss", rsa_pss_verify),
            ("rsa4096", "rsa4096-pss", rsa_pss_verify),
            ("p256", "p256", p256_verify),
            ("p384", "p384", p384_verify),
        ];
        let mut all = vec![];
        for (key, sig, check) in kinds {
            for (bits, d) in hashes.iter().filter(|(b, _)| !key.starts_with('p') || *b < 512) {
                let name = format!("{sig}-{bits}");
                all.push((name.clone(), check, *d, file(&format!("{key}.pub")), file(&format!("{name}.sig"))));
            }
        }
        all
    }

    const MSG: &[u8] = b"Lumen checks what the web signs";

    #[test]
    fn openssls_signatures_hold_and_changed_ones_do_not() {
        for (name, check, d, key, sig) in cases() {
            assert!(check(d, &key, MSG, &sig), "{name}");
            assert!(!check(d, &key, b"another message", &sig), "{name}: another message");
            let other = if d == Digest::Sha256 { Digest::Sha384 } else { Digest::Sha256 };
            assert!(!check(other, &key, MSG, &sig), "{name}: another hash");
            for at in [0, sig.len() / 2, sig.len() - 1] {
                let mut bad = sig.clone();
                bad[at] ^= 1;
                assert!(!check(d, &key, MSG, &bad), "{name}: byte {at}");
            }
        }
    }

    #[test]
    fn broken_keys_and_signatures_are_refused_without_a_panic() {
        for (name, check, d, key, sig) in cases() {
            for cut in 0..sig.len() {
                assert!(!check(d, &key, MSG, &sig[..cut]), "{name}: cut at {cut}");
            }
            for cut in 0..key.len() {
                assert!(!check(d, &key[..cut], MSG, &sig), "{name}: key cut at {cut}");
            }
            for fill in [0, 0xff] {
                assert!(!check(d, &key, MSG, &vec![fill; sig.len()]), "{name}: all {fill}");
                assert!(!check(d, &vec![fill; key.len()], MSG, &sig), "{name}: key all {fill}");
            }
        }
    }

    /// The forgery an RSA check that reads the block instead of comparing it falls for: anything after the hash.
    #[test]
    fn the_block_is_full() {
        let block = pkcs1_block(Digest::Sha256, MSG, 256).unwrap();
        assert_eq!((block.len(), &block[..3]), (256, &[0, 1, 0xff][..]));
        assert!(block[2..256 - 52].iter().all(|&b| b == 0xff));
        assert!(pkcs1_block(Digest::Sha512, MSG, 64).is_none());
    }

    #[test]
    fn a_running_hash_and_hmac() {
        let mut h = Sha256::default();
        h.update(b"a");
        let fork = h.clone();
        h.update(b"bc");
        assert_eq!((h.so_far(), fork.so_far()), (crate::sha256(b"abc"), crate::sha256(b"a")));
        // RFC 4231, test case 2.
        let tag = hmac_sha256(b"Jefe", &[b"what do ya want ", b"", b"for nothing?"]).unwrap();
        assert_eq!(tag[..4], [0x5b, 0xdc, 0xc1, 0x46]);
    }
}
