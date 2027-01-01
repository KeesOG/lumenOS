//! Which signatures a certificate, and a site's proof that it holds the key, may carry.

use crypto::web::{Digest, p256_verify, p384_verify, rsa_pkcs1_verify, rsa_pss_verify};
use rustls::SignatureScheme as Scheme;
use rustls::crypto::WebPkiSupportedAlgorithms;
use rustls::pki_types::{AlgorithmIdentifier, InvalidSignature, SignatureVerificationAlgorithm, alg_id};

type Check = fn(Digest, &[u8], &[u8], &[u8]) -> bool;

struct Kind {
    name: &'static str,
    check: Check,
    hash: Digest,
    key: AlgorithmIdentifier,
    signature: AlgorithmIdentifier,
}

impl std::fmt::Debug for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name)
    }
}

impl SignatureVerificationAlgorithm for Kind {
    fn verify_signature(&self, key: &[u8], message: &[u8], signature: &[u8]) -> Result<(), InvalidSignature> {
        if (self.check)(self.hash, key, message, signature) { Ok(()) } else { Err(InvalidSignature) }
    }
    fn public_key_alg_id(&self) -> AlgorithmIdentifier {
        self.key
    }
    fn signature_alg_id(&self) -> AlgorithmIdentifier {
        self.signature
    }
}

macro_rules! kinds {
    ($($id:ident $check:ident $hash:ident $key:ident $sig:ident;)*) => {
        $(static $id: Kind = Kind {
            name: stringify!($id),
            check: $check,
            hash: Digest::$hash,
            key: alg_id::$key,
            signature: alg_id::$sig,
        };)*
        static ALL: &[&dyn SignatureVerificationAlgorithm] = &[$(&$id),*];
    };
}

kinds! {
    P256_SHA256 p256_verify Sha256 ECDSA_P256 ECDSA_SHA256;
    P256_SHA384 p256_verify Sha384 ECDSA_P256 ECDSA_SHA384;
    P384_SHA256 p384_verify Sha256 ECDSA_P384 ECDSA_SHA256;
    P384_SHA384 p384_verify Sha384 ECDSA_P384 ECDSA_SHA384;
    PSS_SHA256 rsa_pss_verify Sha256 RSA_ENCRYPTION RSA_PSS_SHA256;
    PSS_SHA384 rsa_pss_verify Sha384 RSA_ENCRYPTION RSA_PSS_SHA384;
    PSS_SHA512 rsa_pss_verify Sha512 RSA_ENCRYPTION RSA_PSS_SHA512;
    PKCS1_SHA256 rsa_pkcs1_verify Sha256 RSA_ENCRYPTION RSA_PKCS1_SHA256;
    PKCS1_SHA384 rsa_pkcs1_verify Sha384 RSA_ENCRYPTION RSA_PKCS1_SHA384;
    PKCS1_SHA512 rsa_pkcs1_verify Sha512 RSA_ENCRYPTION RSA_PKCS1_SHA512;
}

pub static ALGORITHMS: WebPkiSupportedAlgorithms = WebPkiSupportedAlgorithms {
    all: ALL,
    // The PKCS#1 ones are for certificates only: TLS 1.3 forbids them in the handshake, and rustls holds to it.
    mapping: &[
        (Scheme::ECDSA_NISTP256_SHA256, &[&P256_SHA256]),
        (Scheme::ECDSA_NISTP384_SHA384, &[&P384_SHA384]),
        (Scheme::RSA_PSS_SHA256, &[&PSS_SHA256]),
        (Scheme::RSA_PSS_SHA384, &[&PSS_SHA384]),
        (Scheme::RSA_PSS_SHA512, &[&PSS_SHA512]),
        (Scheme::RSA_PKCS1_SHA256, &[&PKCS1_SHA256]),
        (Scheme::RSA_PKCS1_SHA384, &[&PKCS1_SHA384]),
        (Scheme::RSA_PKCS1_SHA512, &[&PKCS1_SHA512]),
    ],
};
