use std::{
    collections::HashMap,
    hash::Hash,
    net::{IpAddr, Ipv6Addr},
    num::NonZeroUsize,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use tokio::sync::{AcquireError, OwnedSemaphorePermit, Semaphore};

pub const MAX_FAILURES: u32 = 5;
pub const MAX_ADDRESS_ATTEMPTS: u32 = 30;
pub const WINDOW: Duration = Duration::from_mins(15);
const MAX_TRACKED_KEYS: usize = 10_000;
const IPV6_NETWORK_SEGMENTS: usize = 4;

#[derive(Debug)]
pub struct Limiter<K> {
    limit: u32,
    entries: Mutex<HashMap<K, (Instant, u32)>>,
}

impl<K: Eq + Hash + Clone> Limiter<K> {
    #[must_use]
    pub fn new(limit: u32) -> Self {
        Self {
            limit,
            entries: Mutex::new(HashMap::new()),
        }
    }

    #[must_use]
    pub fn reserve(&self, key: &K, now: Instant) -> bool {
        let Ok(mut entries) = self.entries.lock() else {
            return false;
        };
        if let Some(entry) = entries.get_mut(key) {
            if now.duration_since(entry.0) >= WINDOW {
                *entry = (now, 0);
            }
            if entry.1 >= self.limit {
                return false;
            }
            entry.1 += 1;
            return true;
        }
        if entries.len() >= MAX_TRACKED_KEYS {
            entries.retain(|_, (started, _)| now.duration_since(*started) < WINDOW);
        }
        if entries.len() >= MAX_TRACKED_KEYS {
            let oldest = entries
                .iter()
                .min_by_key(|(_, (started, _))| *started)
                .map(|(key, _)| key.clone());
            if let Some(oldest) = oldest {
                entries.remove(&oldest);
            }
        }
        entries.insert(key.clone(), (now, 1));
        true
    }

    pub fn forget(&self, key: &K) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.remove(key);
        }
    }

    #[must_use]
    pub fn tracked(&self) -> usize {
        self.entries.lock().map_or(0, |entries| entries.len())
    }
}

#[derive(Debug)]
pub struct AuthThrottle {
    emails: Limiter<String>,
    addresses: Limiter<IpAddr>,
    hashing: Arc<Semaphore>,
}

impl Default for AuthThrottle {
    fn default() -> Self {
        let workers = thread::available_parallelism().map_or(1, NonZeroUsize::get);
        Self {
            emails: Limiter::new(MAX_FAILURES),
            addresses: Limiter::new(MAX_ADDRESS_ATTEMPTS),
            hashing: Arc::new(Semaphore::new(workers)),
        }
    }
}

impl AuthThrottle {
    #[must_use]
    pub fn admit_address(&self, address: Option<IpAddr>, now: Instant) -> bool {
        address.is_none_or(|address| self.addresses.reserve(&network(address), now))
    }

    #[must_use]
    pub fn admit_email(&self, email: &str, now: Instant) -> bool {
        self.emails.reserve(&email.to_owned(), now)
    }

    pub fn signed_in(&self, email: &str) {
        self.emails.forget(&email.to_owned());
    }

    pub async fn hashing(&self) -> Result<OwnedSemaphorePermit, AcquireError> {
        Arc::clone(&self.hashing).acquire_owned().await
    }
}

fn network(address: IpAddr) -> IpAddr {
    match address {
        IpAddr::V4(_) => address,
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or_else(
            || {
                let mut segments = v6.segments();
                for segment in segments.iter_mut().skip(IPV6_NETWORK_SEGMENTS) {
                    *segment = 0;
                }
                IpAddr::V6(Ipv6Addr::from(segments))
            },
            IpAddr::V4,
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        net::{IpAddr, Ipv4Addr, Ipv6Addr},
        time::{Duration, Instant},
    };

    use super::{
        AuthThrottle, Limiter, MAX_ADDRESS_ATTEMPTS, MAX_FAILURES, MAX_TRACKED_KEYS, WINDOW,
    };

    #[test]
    fn each_attempt_is_reserved_before_the_password_is_checked() {
        let throttle = AuthThrottle::default();
        let start = Instant::now();
        for _ in 0..MAX_FAILURES {
            assert!(throttle.admit_email("a@b.com", start));
        }
        assert!(!throttle.admit_email("a@b.com", start));
        assert!(throttle.admit_email("c@d.com", start));
    }

    #[test]
    fn the_block_ends_with_the_window_or_a_success() {
        let throttle = AuthThrottle::default();
        let start = Instant::now();
        for _ in 0..MAX_FAILURES {
            assert!(throttle.admit_email("a@b.com", start));
        }
        assert!(throttle.admit_email("a@b.com", start + WINDOW + Duration::from_secs(1)));
        for _ in 0..MAX_FAILURES {
            assert!(throttle.admit_email("e@f.com", start));
        }
        throttle.signed_in("e@f.com");
        assert!(throttle.admit_email("e@f.com", start));
    }

    #[test]
    fn an_address_has_its_own_limit_and_ipv6_counts_by_network() {
        let throttle = AuthThrottle::default();
        let start = Instant::now();
        let first = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 1, 2, 3, 4, 5, 6));
        let neighbour = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 1, 2, 9, 9, 9, 9));
        for _ in 0..MAX_ADDRESS_ATTEMPTS {
            assert!(throttle.admit_address(Some(first), start));
        }
        assert!(!throttle.admit_address(Some(neighbour), start));
        assert!(throttle.admit_address(Some(IpAddr::V4(Ipv4Addr::LOCALHOST)), start));
        assert!(throttle.admit_address(None, start));
    }

    #[test]
    fn the_tracked_keys_never_pass_the_cap() {
        let limiter = Limiter::new(MAX_FAILURES);
        let start = Instant::now();
        for key in 0..MAX_TRACKED_KEYS + 50 {
            assert!(limiter.reserve(&key, start));
        }
        assert_eq!(limiter.tracked(), MAX_TRACKED_KEYS);
    }
}
