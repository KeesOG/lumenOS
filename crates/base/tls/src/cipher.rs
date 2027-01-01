//! TLS_CHACHA20_POLY1305_SHA256 (RFC 8446, B.4) on `crypto`.

use crypto::web::{Sha256, hmac_sha256};
use rustls::crypto::cipher::{
    AeadKey, InboundOpaqueMessage, InboundPlainMessage, Iv, MessageDecrypter, MessageEncrypter, Nonce,
    OutboundOpaqueMessage, OutboundPlainMessage, PrefixedPayload, Tls13AeadAlgorithm, UnsupportedOperationError,
    make_tls13_aad,
};
use rustls::crypto::tls13::HkdfUsingHmac;
use rustls::crypto::{CipherSuiteCommon, hash, hmac};
use rustls::{CipherSuite, ConnectionTrafficSecrets, ContentType, Error, ProtocolVersion, Tls13CipherSuite};

pub static CHACHA20_POLY1305_SHA256: Tls13CipherSuite = Tls13CipherSuite {
    common: CipherSuiteCommon {
        suite: CipherSuite::TLS13_CHACHA20_POLY1305_SHA256,
        hash_provider: &Hash,
        confidentiality_limit: u64::MAX,
    },
    hkdf_provider: &HkdfUsingHmac(&Hmac),
    aead_alg: &ChaCha,
    quic: None,
};

struct Hash;

impl hash::Hash for Hash {
    fn start(&self) -> Box<dyn hash::Context> {
        Box::new(Running(Sha256::default()))
    }
    fn hash(&self, data: &[u8]) -> hash::Output {
        hash::Output::new(&crypto::sha256(data))
    }
    fn output_len(&self) -> usize {
        32
    }
    fn algorithm(&self) -> hash::HashAlgorithm {
        hash::HashAlgorithm::SHA256
    }
}

struct Running(Sha256);

impl hash::Context for Running {
    fn fork_finish(&self) -> hash::Output {
        hash::Output::new(&self.0.so_far())
    }
    fn fork(&self) -> Box<dyn hash::Context> {
        Box::new(Running(self.0.clone()))
    }
    fn finish(self: Box<Self>) -> hash::Output {
        self.fork_finish()
    }
    fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }
}

struct Hmac;

impl hmac::Hmac for Hmac {
    fn with_key(&self, key: &[u8]) -> Box<dyn hmac::Key> {
        Box::new(HmacKey(key.to_vec()))
    }
    fn hash_output_len(&self) -> usize {
        32
    }
}

struct HmacKey(Vec<u8>);

impl hmac::Key for HmacKey {
    fn sign_concat(&self, first: &[u8], middle: &[&[u8]], last: &[u8]) -> hmac::Tag {
        let mut parts = vec![first];
        parts.extend_from_slice(middle);
        parts.push(last);
        // None is for over 4 GiB, which no handshake holds; the trait has no error to give.
        #[allow(clippy::expect_used)]
        hmac::Tag::new(&hmac_sha256(&self.0, &parts).expect("a handshake message under 4 GiB"))
    }
    fn tag_len(&self) -> usize {
        32
    }
}

struct ChaCha;

impl Tls13AeadAlgorithm for ChaCha {
    fn encrypter(&self, key: AeadKey, iv: Iv) -> Box<dyn MessageEncrypter> {
        Box::new(Sealer(bytes(&key), iv))
    }
    fn decrypter(&self, key: AeadKey, iv: Iv) -> Box<dyn MessageDecrypter> {
        Box::new(Sealer(bytes(&key), iv))
    }
    fn key_len(&self) -> usize {
        32
    }
    fn extract_keys(&self, _: AeadKey, _: Iv) -> Result<ConnectionTrafficSecrets, UnsupportedOperationError> {
        Err(UnsupportedOperationError)
    }
}

/// rustls gives keys of [`Tls13AeadAlgorithm::key_len`] bytes.
fn bytes(key: &AeadKey) -> [u8; 32] {
    let mut out = [0u8; 32];
    out.copy_from_slice(key.as_ref());
    out
}

struct Sealer([u8; 32], Iv);

impl MessageEncrypter for Sealer {
    fn encrypt(&mut self, m: OutboundPlainMessage<'_>, seq: u64) -> Result<OutboundOpaqueMessage, Error> {
        let total = self.encrypted_payload_len(m.payload.len());
        let mut plain = m.payload.to_vec();
        plain.push(m.typ.into());
        let sealed = crypto::aead_seal(&self.0, &Nonce::new(&self.1, seq).0, &make_tls13_aad(total), &plain)
            .ok_or(Error::EncryptError)?;
        let mut payload = PrefixedPayload::with_capacity(total);
        payload.extend_from_slice(&sealed);
        Ok(OutboundOpaqueMessage::new(ContentType::ApplicationData, ProtocolVersion::TLSv1_2, payload))
    }
    fn encrypted_payload_len(&self, payload_len: usize) -> usize {
        payload_len + 1 + crypto::AEAD_TAG
    }
}

impl MessageDecrypter for Sealer {
    fn decrypt<'a>(&mut self, mut m: InboundOpaqueMessage<'a>, seq: u64) -> Result<InboundPlainMessage<'a>, Error> {
        let sealed = &mut m.payload;
        let aad = make_tls13_aad(sealed.len());
        let plain = crypto::aead_open(&self.0, &Nonce::new(&self.1, seq).0, &aad, sealed).ok_or(Error::DecryptError)?;
        sealed.get_mut(..plain.len()).ok_or(Error::DecryptError)?.copy_from_slice(&plain);
        sealed.truncate(plain.len());
        m.into_tls13_unpadded_message()
    }
}
