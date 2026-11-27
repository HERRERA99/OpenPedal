//! Rolling latency statistics for the processing path.

/// Number of samples kept.
pub const WINDOW: usize = 1024;

/// Percentile summary, in microseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LatencyStats {
    /// Median.
    pub p50_us: u32,
    /// 99th percentile.
    pub p99_us: u32,
    /// Maximum in the window.
    pub max_us: u32,
    /// Samples in the window.
    pub samples: usize,
}

/// Fixed-size ring buffer of latency samples. Recording never allocates.
#[derive(Debug, Clone)]
pub struct LatencyWindow {
    buf: Box<[u32; WINDOW]>,
    len: usize,
    next: usize,
}

impl Default for LatencyWindow {
    fn default() -> Self {
        Self {
            buf: Box::new([0; WINDOW]),
            len: 0,
            next: 0,
        }
    }
}

impl LatencyWindow {
    /// Empty window.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records one sample (saturating at `u32::MAX` µs).
    pub fn record(&mut self, d: std::time::Duration) {
        self.buf[self.next] = u32::try_from(d.as_micros()).unwrap_or(u32::MAX);
        self.next = (self.next + 1) % WINDOW;
        self.len = (self.len + 1).min(WINDOW);
    }

    /// Computes percentiles over the current window (allocates a copy;
    /// call at UI rate, not per sample).
    pub fn stats(&self) -> LatencyStats {
        if self.len == 0 {
            return LatencyStats::default();
        }
        let mut v: Vec<u32> = self.buf[..self.len].to_vec();
        v.sort_unstable();
        let at = |p: f64| v[((v.len() - 1) as f64 * p).round() as usize];
        LatencyStats {
            p50_us: at(0.5),
            p99_us: at(0.99),
            max_us: *v.last().expect("non-empty"),
            samples: v.len(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn empty_stats() {
        assert_eq!(LatencyWindow::new().stats(), LatencyStats::default());
    }

    #[test]
    fn percentiles() {
        let mut w = LatencyWindow::new();
        for us in 1..=100 {
            w.record(Duration::from_micros(us));
        }
        let s = w.stats();
        assert_eq!(s.samples, 100);
        assert_eq!(s.p50_us, 51);
        assert_eq!(s.p99_us, 99);
        assert_eq!(s.max_us, 100);
    }

    #[test]
    fn window_wraps() {
        let mut w = LatencyWindow::new();
        for _ in 0..WINDOW {
            w.record(Duration::from_micros(1000));
        }
        for _ in 0..WINDOW {
            w.record(Duration::from_micros(5));
        }
        let s = w.stats();
        assert_eq!(s.samples, WINDOW);
        assert_eq!(s.max_us, 5, "old samples evicted");
    }

    #[test]
    fn saturates_huge_durations() {
        let mut w = LatencyWindow::new();
        w.record(Duration::from_secs(1_000_000));
        assert_eq!(w.stats().max_us, u32::MAX);
    }
}
