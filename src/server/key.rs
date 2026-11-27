//! The webhook key: 256 random bits that rotate on a timer.
//!
//! Expiry is checked against wall-clock time, so a laptop that slept through
//! the TTL rotates as soon as it wakes.

use std::time::{Duration, SystemTime};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use subtle::ConstantTimeEq;
use zeroize::{Zeroize, Zeroizing};

pub struct Keys {
    current: Zeroizing<String>,
    generation: u64,
    issued_at: SystemTime,
    ttl: Option<Duration>,
}

impl Keys {
    /// `ttl` of `None` means the key lives as long as the session.
    pub fn new(ttl: Option<Duration>, now: SystemTime) -> Self {
        Self {
            current: generate(),
            generation: 1,
            issued_at: now,
            ttl,
        }
    }

    #[cfg(test)]
    pub fn with_key(key: &str, ttl: Option<Duration>, now: SystemTime) -> Self {
        Self {
            current: Zeroizing::new(key.to_owned()),
            generation: 1,
            issued_at: now,
            ttl,
        }
    }

    pub fn current(&self) -> &str {
        &self.current
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn expires_at(&self) -> Option<SystemTime> {
        self.ttl.map(|ttl| self.issued_at + ttl)
    }

    pub fn is_expired(&self, now: SystemTime) -> bool {
        self.expires_at().is_some_and(|at| now >= at)
    }

    /// Time left before rotation, or `None` when the key never expires.
    pub fn remaining(&self, now: SystemTime) -> Option<Duration> {
        self.expires_at().map(|at| at.duration_since(now).unwrap_or_default())
    }

    /// Replaces the key when its time is up. Returns whether it rotated.
    pub fn rotate_if_expired(&mut self, now: SystemTime) -> bool {
        if !self.is_expired(now) {
            return false;
        }
        self.current = generate();
        self.generation += 1;
        self.issued_at = now;
        true
    }

    /// Constant-time check. An expired key never matches.
    pub fn verify(&self, candidate: &str, now: SystemTime) -> bool {
        !self.is_expired(now) && bool::from(candidate.as_bytes().ct_eq(self.current.as_bytes()))
    }
}

fn generate() -> Zeroizing<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the operating system's random source failed");
    let key = Zeroizing::new(URL_SAFE_NO_PAD.encode(bytes));
    bytes.zeroize();
    key
}

/// Random hex string for ids that are not secret, like message and session ids.
pub fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).expect("the operating system's random source failed");
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: Duration = Duration::from_secs(3600);

    #[test]
    fn keys_are_long_random_and_url_safe() {
        let now = SystemTime::now();
        let a = Keys::new(None, now);
        let b = Keys::new(None, now);
        assert_eq!(a.current().len(), 43);
        assert_ne!(a.current(), b.current());
        assert!(
            a.current()
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        );
    }

    #[test]
    fn verify_accepts_only_the_current_key() {
        let now = SystemTime::now();
        let keys = Keys::with_key("secret", None, now);
        assert!(keys.verify("secret", now));
        assert!(!keys.verify("secreT", now));
        assert!(!keys.verify("secret-and-more", now));
        assert!(!keys.verify("", now));
    }

    #[test]
    fn expired_keys_fail_and_rotate() {
        let now = SystemTime::now();
        let mut keys = Keys::with_key("secret", Some(2 * HOUR), now);
        let later = now + 2 * HOUR;
        assert!(keys.verify("secret", now + HOUR));
        assert!(!keys.verify("secret", later));
        assert!(keys.rotate_if_expired(later));
        assert_eq!(keys.generation(), 2);
        assert!(!keys.verify("secret", later));
        assert!(keys.verify(keys.current(), later));
        assert_eq!(keys.remaining(later), Some(2 * HOUR));
    }

    #[test]
    fn no_ttl_means_no_expiry() {
        let now = SystemTime::now();
        let mut keys = Keys::with_key("secret", None, now);
        let far = now + 10_000 * HOUR;
        assert!(!keys.rotate_if_expired(far));
        assert!(keys.verify("secret", far));
        assert_eq!(keys.remaining(far), None);
    }
}
