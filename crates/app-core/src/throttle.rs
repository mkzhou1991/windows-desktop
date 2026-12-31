use std::time::{Duration, Instant};

/// Simple time-based throttle used to rate-limit UI refreshes.
///
/// Call [`Throttle::should_emit`] on every produced update; it returns `true`
/// at most once per `min_interval`.
#[derive(Debug, Clone)]
pub struct Throttle {
    min_interval: Duration,
    last_emit: Option<Instant>,
}

impl Throttle {
    pub fn new(min_interval: Duration) -> Self {
        Self {
            min_interval,
            last_emit: None,
        }
    }

    pub fn should_emit(&mut self, now: Instant) -> bool {
        let due = match self.last_emit {
            None => true,
            Some(last) => now.saturating_duration_since(last) >= self.min_interval,
        };
        if due {
            self.last_emit = Some(now);
        }
        due
    }

    pub fn reset(&mut self) {
        self.last_emit = None;
    }

    pub fn min_interval(&self) -> Duration {
        self.min_interval
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_first_then_throttles() {
        let start = Instant::now();
        let mut throttle = Throttle::new(Duration::from_millis(50));
        assert!(throttle.should_emit(start));
        assert!(!throttle.should_emit(start + Duration::from_millis(10)));
        assert!(!throttle.should_emit(start + Duration::from_millis(49)));
        assert!(throttle.should_emit(start + Duration::from_millis(50)));
        assert!(!throttle.should_emit(start + Duration::from_millis(60)));
        assert!(throttle.should_emit(start + Duration::from_millis(100)));
    }

    #[test]
    fn reset_allows_immediate_emit() {
        let start = Instant::now();
        let mut throttle = Throttle::new(Duration::from_secs(1));
        assert!(throttle.should_emit(start));
        assert!(!throttle.should_emit(start + Duration::from_millis(5)));
        throttle.reset();
        assert!(throttle.should_emit(start + Duration::from_millis(5)));
    }
}
