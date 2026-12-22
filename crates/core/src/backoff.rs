use std::time::Duration;

const FIRST_DELAY: Duration = Duration::from_secs(5);
const LONGEST_DELAY: Duration = Duration::from_mins(5);

/// How long to wait before each new attempt to reach a server.
///
/// The delays follow the Fibonacci sequence, so that a short outage ends soon
/// for the user, and a long one doesn't keep the network busy.
#[derive(Clone, Copy, Debug)]
pub struct Backoff {
    next: Duration,
    following: Duration,
}

impl Backoff {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            next: FIRST_DELAY,
            following: FIRST_DELAY,
        }
    }

    pub fn next_delay(&mut self) -> Duration {
        let delay = self.next;
        self.next = self.following;
        self.following = (delay + self.following).min(LONGEST_DELAY);
        delay
    }
}

impl Default for Backoff {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_grow_from_five_seconds_to_five_minutes() {
        let mut backoff = Backoff::new();

        let delays: Vec<u64> = (0..13).map(|_| backoff.next_delay().as_secs()).collect();

        assert_eq!(
            delays,
            [5, 5, 10, 15, 25, 40, 65, 105, 170, 275, 300, 300, 300]
        );
    }
}
