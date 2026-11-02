use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

pub const MAX_FAILURES: u32 = 5;
pub const WINDOW: Duration = Duration::from_mins(15);
const MAX_TRACKED_KEYS: usize = 10_000;

#[derive(Debug, Default)]
pub struct LoginThrottle {
    failures: Mutex<HashMap<String, (Instant, u32)>>,
}

impl LoginThrottle {
    #[must_use]
    pub fn is_blocked(&self, key: &str, now: Instant) -> bool {
        let Ok(failures) = self.failures.lock() else {
            return true;
        };
        failures.get(key).is_some_and(|(started, count)| {
            now.duration_since(*started) < WINDOW && *count >= MAX_FAILURES
        })
    }

    pub fn record_failure(&self, key: &str, now: Instant) {
        let Ok(mut failures) = self.failures.lock() else {
            return;
        };
        if failures.len() >= MAX_TRACKED_KEYS {
            failures.retain(|_, (started, _)| now.duration_since(*started) < WINDOW);
        }
        let entry = failures.entry(key.to_owned()).or_insert((now, 0));
        if now.duration_since(entry.0) >= WINDOW {
            *entry = (now, 0);
        }
        entry.1 = entry.1.saturating_add(1);
    }

    pub fn reset(&self, key: &str) {
        if let Ok(mut failures) = self.failures.lock() {
            failures.remove(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{LoginThrottle, MAX_FAILURES, WINDOW};

    #[test]
    fn blocks_after_too_many_failures_inside_the_window() {
        let throttle = LoginThrottle::default();
        let start = Instant::now();
        for _ in 0..MAX_FAILURES - 1 {
            throttle.record_failure("a@b.com", start);
        }
        assert!(!throttle.is_blocked("a@b.com", start));
        throttle.record_failure("a@b.com", start);
        assert!(throttle.is_blocked("a@b.com", start));
        assert!(!throttle.is_blocked("c@d.com", start));
    }

    #[test]
    fn the_block_ends_with_the_window_or_a_success() {
        let throttle = LoginThrottle::default();
        let start = Instant::now();
        for _ in 0..MAX_FAILURES {
            throttle.record_failure("a@b.com", start);
        }
        assert!(!throttle.is_blocked("a@b.com", start + WINDOW + Duration::from_secs(1)));
        throttle.reset("a@b.com");
        assert!(!throttle.is_blocked("a@b.com", start));
    }
}
