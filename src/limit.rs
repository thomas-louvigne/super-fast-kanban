use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{Arc, Mutex},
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

    fn refill(&mut self, capacity: f64, per_sec: f64) {
        let now = Instant::now();
        let gained = now.duration_since(self.last).as_secs_f64() * per_sec;
        self.tokens = (self.tokens + gained).min(capacity);
        self.last = now;
    }

    /// Takes one token, or returns how long to wait for it.
    pub fn take(&mut self, capacity: f64, per_sec: f64) -> Result<(), Duration> {
        self.refill(capacity, per_sec);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            return Ok(());
        }
        Err(Duration::from_secs_f64((1.0 - self.tokens) / per_sec))
    }
}

/// Per-IP limiter: a burst up to `capacity`, then `per_sec` on average.
pub struct IpLimiter {
    capacity: f64,
    per_sec: f64,
    buckets: Mutex<HashMap<IpAddr, Bucket>>,
}

impl IpLimiter {
    /// Allows `count` per `period`, which can be spent as a burst.
    pub fn new(count: u32, period: Duration) -> Self {
        let capacity = f64::from(count.max(1));
        Self::with_rate(capacity, capacity / period.as_secs_f64())
    }

    pub fn with_rate(capacity: f64, per_sec: f64) -> Self {
        IpLimiter { capacity, per_sec, buckets: Default::default() }
    }

    fn bucket<T>(&self, ip: IpAddr, act: impl FnOnce(&mut Bucket) -> T) -> T {
        let mut buckets = self.buckets.lock().unwrap();
        if buckets.len() > 10_000 {
            // A bucket idle for that long is full again, forgetting it changes nothing.
            let full = Duration::from_secs_f64(self.capacity / self.per_sec);
            buckets.retain(|_, b| b.last.elapsed() < full);
        }
        act(buckets.entry(group(ip)).or_insert_with(|| Bucket::full(self.capacity)))
    }

    pub fn check(&self, ip: IpAddr) -> Result<(), Duration> {
        self.bucket(ip, |b| b.take(self.capacity, self.per_sec))
    }

    /// Spends `cost` even if it is not available, and returns how long to pause.
    pub fn charge(&self, ip: IpAddr, cost: usize) -> Duration {
        self.bucket(ip, |b| {
            b.refill(self.capacity, self.per_sec);
            b.tokens -= cost as f64;
            Duration::from_secs_f64((-b.tokens / self.per_sec).max(0.0))
        })
    }
}

/// Open connections of each IP.
#[derive(Default)]
pub struct IpConns(Mutex<HashMap<IpAddr, usize>>);

/// Gives its place back when dropped.
pub struct IpConn(Arc<IpConns>, IpAddr);

impl IpConns {
    pub fn acquire(self: &Arc<Self>, ip: IpAddr, max: usize) -> Option<IpConn> {
        let ip = group(ip);
        let mut conns = self.0.lock().unwrap();
        let open = conns.entry(ip).or_default();
        if *open >= max {
            return None;
        }
        *open += 1;
        Some(IpConn(self.clone(), ip))
    }
}

impl Drop for IpConn {
    fn drop(&mut self) {
        let mut conns = self.0.0.lock().unwrap();
        if let Some(open) = conns.get_mut(&self.1) {
            *open -= 1;
            if *open == 0 {
                conns.remove(&self.1);
            }
        }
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
        let limiter = IpLimiter::new(3, Duration::from_secs(60));
        let a = "2001:db8::1".parse().unwrap();
        let same_net = "2001:db8::2".parse().unwrap();
        for _ in 0..3 {
            assert!(limiter.check(a).is_ok());
        }
        assert!(limiter.check(same_net).is_err());
        assert!(limiter.check("1.2.3.4".parse().unwrap()).is_ok());
    }

    #[test]
    fn charges_beyond_the_burst_make_the_ip_wait() {
        let (limiter, ip) = (IpLimiter::with_rate(10.0, 1.0), "1.2.3.4".parse().unwrap());
        assert_eq!(limiter.charge(ip, 10), Duration::ZERO);
        assert!(limiter.charge(ip, 5) > Duration::from_secs(4));
    }

    #[test]
    fn connections_are_counted_and_released() {
        let (conns, ip) = (Arc::new(IpConns::default()), "1.2.3.4".parse().unwrap());
        let first = conns.acquire(ip, 1).unwrap();
        assert!(conns.acquire(ip, 1).is_none());
        assert!(conns.acquire("4.3.2.1".parse().unwrap(), 1).is_some());
        drop(first);
        assert!(conns.acquire(ip, 1).is_some());
    }
}
