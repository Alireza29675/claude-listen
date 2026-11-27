//! Rate limits: wrong keys lock the door for a minute, and accepted
//! messages are capped so a leaked URL can't flood the session.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(60);
const MAX_FAILURES: usize = 10;
const LOCKOUT: Duration = Duration::from_secs(60);
const MAX_MESSAGES: usize = 30;

#[derive(Default)]
pub struct Limits {
    failures: VecDeque<Instant>,
    accepted: VecDeque<Instant>,
    locked_until: Option<Instant>,
}

impl Limits {
    pub fn is_locked(&mut self, now: Instant) -> bool {
        match self.locked_until {
            Some(until) if now < until => true,
            Some(_) => {
                self.locked_until = None;
                false
            }
            None => false,
        }
    }

    pub fn record_failure(&mut self, now: Instant) {
        prune(&mut self.failures, now);
        self.failures.push_back(now);
        if self.failures.len() >= MAX_FAILURES {
            self.locked_until = Some(now + LOCKOUT);
            self.failures.clear();
        }
    }

    /// Counts the message when it fits under the cap.
    pub fn allow_message(&mut self, now: Instant) -> bool {
        prune(&mut self.accepted, now);
        if self.accepted.len() >= MAX_MESSAGES {
            return false;
        }
        self.accepted.push_back(now);
        true
    }
}

fn prune(times: &mut VecDeque<Instant>, now: Instant) {
    while times.front().is_some_and(|&t| now.duration_since(t) >= WINDOW) {
        times.pop_front();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ten_failures_lock_for_a_minute() {
        let now = Instant::now();
        let mut limits = Limits::default();
        for _ in 0..9 {
            limits.record_failure(now);
        }
        assert!(!limits.is_locked(now));
        limits.record_failure(now);
        assert!(limits.is_locked(now));
        assert!(limits.is_locked(now + Duration::from_secs(59)));
        assert!(!limits.is_locked(now + Duration::from_secs(60)));
    }

    #[test]
    fn old_failures_do_not_count() {
        let now = Instant::now();
        let mut limits = Limits::default();
        for _ in 0..9 {
            limits.record_failure(now);
        }
        limits.record_failure(now + WINDOW);
        assert!(!limits.is_locked(now + WINDOW));
    }

    #[test]
    fn caps_messages_per_minute() {
        let now = Instant::now();
        let mut limits = Limits::default();
        assert!((0..30).all(|_| limits.allow_message(now)));
        assert!(!limits.allow_message(now));
        assert!(limits.allow_message(now + WINDOW));
    }
}
