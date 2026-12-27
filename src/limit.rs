use std::{
    collections::HashMap,
    net::IpAddr,
    sync::Mutex,
    time::{Duration, Instant},
};

/// Token bucket: allows bursts up to `capacity`, then `per_sec` on average.
pub struct Bucket {
    tokens: f64,
    last: Instant,
}

impl Bucket {
    pub fn full(capacity: f64) -> Self {
        Bucket { tokens: capacity, last: Instant::now() }
    }

    /// Takes one token, or returns how long to wait for it.
    pub fn take(&mut self, capacity: f64, per_sec: f64) -> Result<(), Duration> {
        let now = Instant::now();
        let gained = now.duration_since(self.last).as_secs_f64() * per_sec;
        self.tokens = (self.tokens + gained).min(capacity);
        self.last = now;
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            return Ok(());
        }
        Err(Duration::from_secs_f64((1.0 - self.tokens) / per_sec))
    }
}

/// Per-IP limiter; one minute worth of requests can be spent as a burst.
pub struct IpLimiter {
    per_min: f64,
    buckets: Mutex<HashMap<IpAddr, Bucket>>,
}

impl IpLimiter {
    pub fn new(per_min: u32) -> Self {
        IpLimiter { per_min: f64::from(per_min.max(1)), buckets: Default::default() }
    }

    pub fn check(&self, ip: IpAddr) -> Result<(), Duration> {
        let mut buckets = self.buckets.lock().unwrap();
        if buckets.len() > 10_000 {
            // A bucket idle for a minute is full again, forgetting it changes nothing.
            buckets.retain(|_, b| b.last.elapsed() < Duration::from_secs(60));
        }
        buckets
            .entry(group(ip))
            .or_insert_with(|| Bucket::full(self.per_min))
            .take(self.per_min, self.per_min / 60.0)
    }
}

/// An IPv6 subscriber typically controls a whole /64: count it as one client.
fn group(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v6) => IpAddr::V6((u128::from(v6) & !u128::from(u64::MAX)).into()),
        v4 => v4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_each_ip_separately() {
        let limiter = IpLimiter::new(3);
        let a = "2001:db8::1".parse().unwrap();
        let same_net = "2001:db8::2".parse().unwrap();
        for _ in 0..3 {
            assert!(limiter.check(a).is_ok());
        }
        assert!(limiter.check(same_net).is_err());
        assert!(limiter.check("1.2.3.4".parse().unwrap()).is_ok());
    }
}
