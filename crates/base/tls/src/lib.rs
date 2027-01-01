//! Encrypted connections to websites (D157): rustls speaks TLS and checks the certificate, every cipher under it is
//! `crypto`'s (libcrux, HACL*). TLS 1.3 only, ChaCha20-Poly1305, the key exchange X25519 with ML-KEM-768 first (D16)
//! and X25519 alone for servers without it. There is no way to go on past a bad certificate.

#![cfg_attr(not(test), deny(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used))]

use rustls::client::Resumption;
use rustls::crypto::{CryptoProvider, GetRandomFailed, KeyProvider, SecureRandom};
use rustls::pki_types::{PrivateKeyDer, ServerName};
use rustls::sign::SigningKey;
use rustls::{ClientConfig, ClientConnection, Error, RootCertStore, StreamOwned, version::TLS13};
use std::io::{Read, Write};
use std::sync::Arc;

mod cipher;
mod exchange;
mod signed;

/// What every connection shares. Make one a program.
#[derive(Clone)]
pub struct Tls(Arc<ClientConfig>);

impl Tls {
    pub fn new() -> Result<Self, Error> {
        let roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
        let mut config = ClientConfig::builder_with_provider(Arc::new(provider()))
            .with_protocol_versions(&[&TLS13])?
            .with_root_certificates(roots)
            .with_no_client_auth();
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        // A kept session ticket lets a site know a phone again.
        config.resumption = Resumption::disabled();
        Ok(Self(Arc::new(config)))
    }

    /// Speaks TLS over `link` with `host`, whose certificate must name it. The handshake runs here, so an error is the
    /// connection's and not a page's.
    pub fn connect<L: Read + Write>(&self, host: &str, mut link: L) -> Result<Stream<L>, String> {
        let name = ServerName::try_from(host.to_owned()).map_err(|_| format!("{host}: not a host name"))?;
        let mut conn = ClientConnection::new(self.0.clone(), name).map_err(|e| e.to_string())?;
        while conn.is_handshaking() {
            conn.complete_io(&mut link).map_err(|e| format!("{host}: {e}"))?;
        }
        Ok(Stream(StreamOwned::new(conn, link)))
    }
}

/// An open connection. A read gives 0 bytes only after the site said it was done; a link that was cut is an error.
pub struct Stream<L: Read + Write>(StreamOwned<ClientConnection, L>);

impl<L: Read + Write> Stream<L> {
    /// Whether the key exchange holds against a quantum computer (X25519 with ML-KEM-768).
    pub fn post_quantum(&self) -> bool {
        self.0.conn.negotiated_key_exchange_group().is_some_and(|g| g.name() == rustls::NamedGroup::X25519MLKEM768)
    }
}

impl<L: Read + Write> Read for Stream<L> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buf)
    }
}

impl<L: Read + Write> Write for Stream<L> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

fn provider() -> CryptoProvider {
    CryptoProvider {
        cipher_suites: vec![rustls::SupportedCipherSuite::Tls13(&cipher::CHACHA20_POLY1305_SHA256)],
        kx_groups: vec![&exchange::Hybrid, &exchange::X25519],
        signature_verification_algorithms: signed::ALGORITHMS,
        secure_random: &Random,
        key_provider: &NoKeys,
    }
}

#[derive(Debug)]
struct Random;

impl SecureRandom for Random {
    fn fill(&self, buf: &mut [u8]) -> Result<(), GetRandomFailed> {
        lsys::random(buf).map_err(|_| GetRandomFailed)
    }
}

/// The phone never proves itself with a certificate.
#[derive(Debug)]
struct NoKeys;

impl KeyProvider for NoKeys {
    fn load_private_key(&self, _: PrivateKeyDer<'static>) -> Result<Arc<dyn SigningKey>, Error> {
        Err(Error::General("no client certificates".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::CertificateError::{NotValidForNameContext, UnknownIssuer};
    use rustls::client::{WebPkiServerVerifier, danger::ServerCertVerifier};
    use rustls::pki_types::{CertificateDer, UnixTime};

    fn file(name: &str) -> CertificateDer<'static> {
        std::fs::read(format!("{}/testdata/{name}.der", env!("CARGO_MANIFEST_DIR"))).unwrap().into()
    }

    /// What the checker says of `cert`, shown by `site` in 2030, with the test authority the only one trusted.
    fn checked(cert: &CertificateDer<'_>, site: &str) -> Result<(), Error> {
        let mut roots = RootCertStore::empty();
        roots.add(file("ca")).unwrap();
        let v = WebPkiServerVerifier::builder_with_provider(Arc::new(roots), Arc::new(provider())).build().unwrap();
        let now = UnixTime::since_unix_epoch(std::time::Duration::from_secs(1_900_000_000));
        v.verify_server_cert(cert, &[], &ServerName::try_from(site).unwrap(), &[], now).map(|_| ())
    }

    #[test]
    fn only_a_good_certificate_for_this_name_is_taken() {
        checked(&file("good"), "site.test").unwrap();
        let bad = |cert: &str, site: &str| match checked(&file(cert), site) {
            Err(Error::InvalidCertificate(e)) => e,
            other => panic!("{cert} for {site}: {other:?}"),
        };
        assert!(matches!(bad("good", "other.test"), NotValidForNameContext { .. }));
        assert!(matches!(bad("expired", "site.test"), rustls::CertificateError::ExpiredContext { .. }));
        assert_eq!(bad("self", "site.test"), UnknownIssuer);
    }

    #[test]
    fn a_changed_certificate_is_never_taken() {
        let good = file("good");
        // Every byte; over the cores, as each is a signature check or two.
        let cores = std::thread::available_parallelism().map_or(1, usize::from).min(8);
        std::thread::scope(|s| {
            for first in 0..cores {
                let good = &good;
                s.spawn(move || {
                    for at in (first..good.len()).step_by(cores) {
                        let mut b = good.to_vec();
                        b[at] ^= 1;
                        assert!(checked(&b.into(), "site.test").is_err(), "byte {at}");
                        assert!(checked(&good[..at].to_vec().into(), "site.test").is_err(), "cut at {at}");
                    }
                });
            }
        });
    }

    /// The server's half of both exchanges, done here: both sides must come to the same secret.
    #[test]
    fn the_exchanges_agree() {
        use rustls::crypto::SupportedKxGroup;
        let theirs = [7u8; 32];
        for g in [&exchange::Hybrid as &dyn SupportedKxGroup, &exchange::X25519] {
            let ours = g.start().unwrap();
            let public = ours.pub_key().to_vec();
            let (kem, classic) = public.split_at(public.len() - 32);
            let (mut share, mut want) = match kem.is_empty() {
                true => (vec![], vec![]),
                false => crypto::mlkem768_encapsulate(kem, [9; 32]).map(|(c, s)| (c, s.to_vec())).unwrap(),
            };
            share.extend_from_slice(&crypto::x25519_public(&theirs));
            want.extend_from_slice(&crypto::x25519(&theirs, classic.try_into().unwrap()).unwrap());
            assert_eq!(ours.complete(&share).unwrap().secret_bytes(), want);
            for broken in [&share[1..], &share[..32 - 1], &vec![0; share.len()]] {
                assert!(g.start().unwrap().complete(broken).is_err());
            }
        }
    }
}
