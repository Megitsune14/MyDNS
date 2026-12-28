use std::{
    hash::{BuildHasher, RandomState},
    net::IpAddr,
    num::NonZeroUsize,
    sync::{Mutex, MutexGuard, PoisonError},
};

use lru::LruCache;
use tokio::time::{Duration, Instant};

const SHARDS: usize = 16;

struct Bucket {
    tokens: f64,
    refilled: Instant,
}

type Shard = LruCache<IpAddr, Bucket>;

pub struct RateLimiter {
    shards: [Mutex<Shard>; SHARDS],
    hasher: RandomState,
    period: Duration,
}

impl RateLimiter {
    pub fn new(period: Duration, max_clients: usize) -> Self {
        let capacity = NonZeroUsize::new(max_clients.div_ceil(SHARDS)).unwrap_or(NonZeroUsize::MIN);
        Self {
            shards: std::array::from_fn(|_| Mutex::new(LruCache::new(capacity))),
            hasher: RandomState::new(),
            period,
        }
    }

    pub fn allow(&self, client: IpAddr, limit: f64) -> bool {
        let index = self.hasher.hash_one(client) as usize % SHARDS;
        let mut shard = lock(&self.shards[index]);
        let now = Instant::now();
        let bucket = shard.get_or_insert_mut(client, || Bucket {
            tokens: limit,
            refilled: now,
        });
        let elapsed = (now - bucket.refilled).as_secs_f64() / self.period.as_secs_f64();
        bucket.tokens = (bucket.tokens + elapsed * limit).min(limit);
        bucket.refilled = now;
        if bucket.tokens < 1.0 {
            return false;
        }
        bucket.tokens -= 1.0;
        true
    }

    pub fn evict_idle(&self) {
        let now = Instant::now();
        for shard in &self.shards {
            self.evict_refilled(&mut lock(shard), now);
        }
    }

    fn evict_refilled(&self, shard: &mut Shard, now: Instant) {
        // Every access updates refilled, so idle entries are all at the LRU end.
        while shard
            .peek_lru()
            .is_some_and(|(_, bucket)| now - bucket.refilled >= self.period)
        {
            shard.pop_lru();
        }
    }

    pub fn clients(&self) -> usize {
        self.shards.iter().map(|shard| lock(shard).len()).sum()
    }
}

fn lock(shard: &Mutex<Shard>) -> MutexGuard<'_, Shard> {
    shard.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    fn ip(n: u32) -> IpAddr {
        Ipv4Addr::from_bits(n).into()
    }

    #[tokio::test(start_paused = true)]
    async fn capacity_pressure_preserves_recent_clients_limits() {
        let limiter = RateLimiter::new(SECOND, SHARDS * 2);
        let mut clients = (0..)
            .map(ip)
            .filter(|client| (limiter.hasher.hash_one(*client) as usize).is_multiple_of(SHARDS));
        let first = clients.next().unwrap();
        let second = clients.next().unwrap();
        let third = clients.next().unwrap();

        assert!(limiter.allow(first, 1.0));
        assert!(limiter.allow(second, 1.0));
        assert!(!limiter.allow(first, 1.0));
        assert!(limiter.allow(third, 1.0));
        assert!(!limiter.allow(first, 1.0));
        assert!(limiter.allow(second, 1.0));
    }

    #[tokio::test(start_paused = true)]
    async fn refills_over_the_period() {
        let limiter = RateLimiter::new(SECOND, 100);
        let allowed = |n| (0..n).filter(|_| limiter.allow(ip(1), 10.0)).count();

        assert_eq!(allowed(15), 10);
        assert!(limiter.allow(ip(2), 10.0));
        tokio::time::advance(SECOND / 2).await;
        assert_eq!(allowed(15), 5);
        tokio::time::advance(SECOND * 60).await;
        assert_eq!(allowed(15), 10);
    }

    #[tokio::test(start_paused = true)]
    async fn memory_is_bounded_and_idle_clients_are_evicted() {
        let limiter = RateLimiter::new(SECOND, 160);
        for client in 0..10_000 {
            limiter.allow(ip(client), 10.0);
        }
        assert!(limiter.clients() <= 160, "{}", limiter.clients());

        tokio::time::advance(SECOND).await;
        limiter.evict_idle();
        assert_eq!(limiter.clients(), 0);
    }
}
