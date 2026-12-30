//! An app's secrets (D155): bytes sealed with the key the system gives after the owner's PIN, for the app to keep in its
//! folder. Each sealing has a key of its own, made from the app's key and 32 random bytes, so the nonce is fixed. The name
//! it is sealed under and the random bytes are part of the seal: one secret cannot be put in another's place.

const MAGIC: &[u8; 8] = b"LSEAL\x01\0\0";
const SALT: usize = 32;
const HEAD: usize = MAGIC.len() + SALT;
const NONCE: [u8; 12] = [0; 12];
/// So many bytes more than what is sealed.
pub const MORE: usize = HEAD + 16;

/// Whether these bytes are something sealed (its look only).
pub fn is_sealed(b: &[u8]) -> bool {
    b.starts_with(MAGIC)
}

fn sealed_under(head: &[u8], name: &str) -> Vec<u8> {
    [head, name.as_bytes()].concat()
}

pub fn seal(key: &[u8; 32], name: &str, plain: &[u8]) -> Option<Vec<u8>> {
    let mut salt = [0u8; SALT];
    lsys::random(&mut salt).ok()?;
    let mut out = Vec::with_capacity(plain.len().checked_add(MORE)?);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&salt);
    let mut own = crypto::hkdf_extract(&salt, key)?;
    let sealed = crypto::aead_seal(&own, &NONCE, &sealed_under(&out, name), plain);
    lsys::wipe(&mut own);
    out.extend_from_slice(&sealed?);
    Some(out)
}

/// None: not what [`seal`] made with this key and name.
pub fn open(key: &[u8; 32], name: &str, b: &[u8]) -> Option<Vec<u8>> {
    let (head, sealed) = b.split_at_checked(HEAD).filter(|_| is_sealed(b))?;
    let mut own = crypto::hkdf_extract(head.get(MAGIC.len()..)?, key)?;
    let plain = crypto::aead_open(&own, &NONCE, &sealed_under(head, name), sealed);
    lsys::wipe(&mut own);
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_sealed_opens_with_its_key_and_name_only() {
        let (k, words) = ([5u8; 32], "a secret, with é".as_bytes());
        let s = seal(&k, "n7", words).unwrap();
        assert!(is_sealed(&s) && s.len() == words.len() + MORE);
        assert!(!s.windows(6).any(|w| w == b"secret"));
        assert_eq!(open(&k, "n7", &s).as_deref(), Some(words));
        assert_eq!(open(&k, "n8", &s), None);
        assert_eq!(open(&[6; 32], "n7", &s), None);
        assert_ne!(seal(&k, "n7", words).unwrap(), s, "never the same twice");
        assert_eq!(open(&k, "e", &seal(&k, "e", b"").unwrap()).as_deref(), Some(&b""[..]));
    }

    #[test]
    fn broken_ones_do_not_open() {
        let k = [5u8; 32];
        let s = seal(&k, "n", b"words").unwrap();
        for i in 0..s.len() {
            let mut b = s.clone();
            b[i] ^= 1;
            assert_eq!(open(&k, "n", &b), None, "byte {i}");
            assert_eq!(open(&k, "n", &s[..i]), None, "cut at {i}");
        }
    }
}
