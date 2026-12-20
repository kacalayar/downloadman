use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

/// Asynchronous token-bucket rate limiter.
/// Setting limit to `None` or `0` disables throttling with a lock-free fast path.
///
/// Uses negative-token reservation so partial refills are never discarded by
/// Windows timer jitter and concurrent workers share bandwidth fairly.
#[derive(Clone)]
pub struct SpeedLimiter {
    limit_bps: Arc<AtomicU64>,
    state: Arc<Mutex<BucketState>>,
}

struct BucketState {
    tokens: f64,
    last_refill: Instant,
}

impl SpeedLimiter {
    pub fn new(limit_bps: Option<u64>) -> Self {
        let initial = limit_bps.unwrap_or(0);
        Self {
            limit_bps: Arc::new(AtomicU64::new(initial)),
            state: Arc::new(Mutex::new(BucketState {
                tokens: 0.0,
                last_refill: Instant::now(),
            })),
        }
    }

    pub fn set_limit(&self, limit_bps: Option<u64>) {
        self.limit_bps.store(limit_bps.unwrap_or(0), Ordering::Relaxed);
    }

    pub fn limit(&self) -> Option<u64> {
        let val = self.limit_bps.load(Ordering::Relaxed);
        if val == 0 {
            None
        } else {
            Some(val)
        }
    }

    /// Waits until `bytes` tokens are available or `cancel` triggers.
    /// Returns `false` if cancelled while waiting.
    pub async fn acquire(&self, bytes: usize, cancel: &CancellationToken) -> bool {
        let rate = self.limit_bps.load(Ordering::Relaxed);
        if rate == 0 || bytes == 0 {
            return true;
        }
        let rate_f = rate as f64;
        let needed = bytes as f64;
        // Allow short bursts up to 0.25s worth of bandwidth (min 32 KiB) to stay smooth.
        let capacity = (rate_f * 0.25).max(32_768.0);

        let wait_duration = {
            let mut state = self.state.lock().await;
            let now = Instant::now();
            let elapsed = now.duration_since(state.last_refill).as_secs_f64();
            state.tokens = (state.tokens + elapsed * rate_f).min(capacity);
            state.last_refill = now;

            // Reserve immediately so we never lose fractional progress on wake-up jitter.
            state.tokens -= needed;
            if state.tokens >= 0.0 {
                return true;
            }
            Duration::from_secs_f64((-state.tokens / rate_f).max(0.005))
        };

        tokio::select! {
            _ = cancel.cancelled() => false,
            _ = tokio::time::sleep(wait_duration) => true,
        }
    }
}
