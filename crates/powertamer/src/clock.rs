//! Time abstraction for UTC timestamps, monotonic deadlines, and deterministic tests.

use crate::log::{format_utc_rfc3339_ms, now_unix_ms};
use std::time::{Duration, Instant};

/// Abstraction over wall UTC time, monotonic elapsed time, and sleeps.
pub trait Clock: Send + Sync {
    /// Current UTC timestamp in Unix milliseconds.
    fn now_utc_ms(&self) -> u64;

    /// Monotonic elapsed milliseconds since an arbitrary origin.
    fn now_monotonic_ms(&self) -> u64;

    /// Sleeps for `ms` milliseconds (advances virtual time in test fakes).
    fn sleep_ms(&self, ms: u64);

    /// Formats the current UTC time as RFC 3339 with milliseconds.
    fn now_utc_rfc3339(&self) -> String {
        format_utc_rfc3339_ms(self.now_utc_ms())
    }

    /// Formats the current UTC time as a filename-safe compact timestamp (`YYYYMMDDTHHMMSSZ`).
    fn now_utc_compact(&self) -> String {
        let rfc = self.now_utc_rfc3339();
        let prefix = rfc.split('.').next().unwrap_or(rfc.as_str());
        let mut compact = String::with_capacity(16);
        for ch in prefix.chars() {
            if ch != '-' && ch != ':' {
                compact.push(ch);
            }
        }
        if !compact.ends_with('Z') {
            compact.push('Z');
        }
        compact
    }
}

/// Real OS-backed clock.
pub struct SystemClock {
    origin: Instant,
}

impl SystemClock {
    /// Creates a new `SystemClock` anchored at the current instant.
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now_utc_ms(&self) -> u64 {
        now_unix_ms()
    }

    fn now_monotonic_ms(&self) -> u64 {
        u64::try_from(self.origin.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn sleep_ms(&self, ms: u64) {
        if ms > 0 {
            std::thread::sleep(Duration::from_millis(ms));
        }
    }
}

/// Deterministic virtual clock for unit and failure-injection tests.
#[cfg(test)]
pub mod test_support {
    use super::Clock;
    use std::sync::{Arc, Mutex};

    #[derive(Debug)]
    struct FakeClockState {
        utc_ms: u64,
        monotonic_ms: u64,
    }

    /// Thread-safe manually controlled clock.
    #[derive(Debug, Clone)]
    pub struct FakeClock {
        state: Arc<Mutex<FakeClockState>>,
    }

    impl FakeClock {
        /// Creates a new fake clock initialized to `utc_ms` and `0` monotonic ms.
        pub fn new(utc_ms: u64) -> Self {
            Self {
                state: Arc::new(Mutex::new(FakeClockState {
                    utc_ms,
                    monotonic_ms: 0,
                })),
            }
        }

        /// Advances both UTC and monotonic clocks by `ms`.
        pub fn advance_ms(&self, ms: u64) {
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            state.utc_ms = state.utc_ms.saturating_add(ms);
            state.monotonic_ms = state.monotonic_ms.saturating_add(ms);
        }
    }

    impl Clock for FakeClock {
        fn now_utc_ms(&self) -> u64 {
            self.state.lock().unwrap_or_else(|p| p.into_inner()).utc_ms
        }

        fn now_monotonic_ms(&self) -> u64 {
            self.state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .monotonic_ms
        }

        fn sleep_ms(&self, ms: u64) {
            self.advance_ms(ms);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Clock;
    use super::test_support::FakeClock;

    #[test]
    fn formats_compact_utc_filename_timestamp() {
        // 2026-11-30T21:23:10.456Z = 1_796_073_790_456 ms? Let's test known leap timestamp 1709210096789 -> 2024-02-29T12:34:56.789Z
        let clock = FakeClock::new(1_709_210_096_789);
        assert_eq!(clock.now_utc_rfc3339(), "2024-02-29T12:34:56.789Z");
        assert_eq!(clock.now_utc_compact(), "20240229T123456Z");
        clock.advance_ms(1_500);
        assert_eq!(clock.now_monotonic_ms(), 1_500);
    }
}
