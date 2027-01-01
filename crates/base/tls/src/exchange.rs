//! The key exchanges: X25519MLKEM768 (ML-KEM's part first, then X25519's, in keys and in the secret) and X25519 alone.

use crypto::{KEM_CIPHERTEXT, KEM_PUBLIC};
use rustls::crypto::{ActiveKeyExchange, GetRandomFailed, SharedSecret, SupportedKxGroup};
use rustls::{Error, NamedGroup, PeerMisbehaved};

#[derive(Debug)]
pub struct Hybrid;
#[derive(Debug)]
pub struct X25519;

fn random<const N: usize>() -> Result<[u8; N], Error> {
    let mut b = [0u8; N];
    lsys::random(&mut b).map_err(|_| GetRandomFailed)?;
    Ok(b)
}

fn bad_share() -> Error {
    PeerMisbehaved::InvalidKeyShare.into()
}

impl SupportedKxGroup for X25519 {
    fn start(&self) -> Result<Box<dyn ActiveKeyExchange>, Error> {
        let secret = random()?;
        Ok(Box::new(Classic { public: crypto::x25519_public(&secret), secret }))
    }
    fn name(&self) -> NamedGroup {
        NamedGroup::X25519
    }
}

struct Classic {
    secret: [u8; 32],
    public: [u8; 32],
}

impl ActiveKeyExchange for Classic {
    fn complete(self: Box<Self>, peer: &[u8]) -> Result<SharedSecret, Error> {
        let peer = peer.try_into().map_err(|_| bad_share())?;
        let shared = crypto::x25519(&self.secret, peer).ok_or_else(bad_share)?;
        Ok(SharedSecret::from(&shared[..]))
    }
    fn pub_key(&self) -> &[u8] {
        &self.public
    }
    fn group(&self) -> NamedGroup {
        NamedGroup::X25519
    }
}

impl SupportedKxGroup for Hybrid {
    fn start(&self) -> Result<Box<dyn ActiveKeyExchange>, Error> {
        let secret = random()?;
        let (private, mut public) = crypto::mlkem768_keypair(random()?);
        public.extend_from_slice(&crypto::x25519_public(&secret));
        Ok(Box::new(Both { secret, private, public }))
    }
    fn name(&self) -> NamedGroup {
        NamedGroup::X25519MLKEM768
    }
}

struct Both {
    secret: [u8; 32],
    private: Vec<u8>,
    public: Vec<u8>,
}

impl ActiveKeyExchange for Both {
    fn complete(self: Box<Self>, peer: &[u8]) -> Result<SharedSecret, Error> {
        let (ciphertext, theirs) = peer.split_at_checked(KEM_CIPHERTEXT).ok_or_else(bad_share)?;
        let theirs = theirs.try_into().map_err(|_| bad_share())?;
        let mut shared = crypto::mlkem768_decapsulate(&self.private, ciphertext).ok_or_else(bad_share)?.to_vec();
        shared.extend_from_slice(&crypto::x25519(&self.secret, theirs).ok_or_else(bad_share)?);
        Ok(SharedSecret::from(shared))
    }
    /// The X25519 key made for this is sent a second time by itself, for a server without ML-KEM: no second round.
    fn hybrid_component(&self) -> Option<(NamedGroup, &[u8])> {
        Some((NamedGroup::X25519, self.public.get(KEM_PUBLIC..)?))
    }
    fn complete_hybrid_component(self: Box<Self>, peer: &[u8]) -> Result<SharedSecret, Error> {
        let peer = peer.try_into().map_err(|_| bad_share())?;
        let shared = crypto::x25519(&self.secret, peer).ok_or_else(bad_share)?;
        Ok(SharedSecret::from(&shared[..]))
    }
    fn pub_key(&self) -> &[u8] {
        &self.public
    }
    fn group(&self) -> NamedGroup {
        NamedGroup::X25519MLKEM768
    }
}
