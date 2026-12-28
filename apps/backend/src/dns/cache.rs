use std::{
    hash::{BuildHasher, RandomState},
    num::NonZeroUsize,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
};

use lru::LruCache;
use smallvec::SmallVec;
use tokio::time::{Duration, Instant};

use super::wire::{self, CacheKey, Lifetime, Query, TtlOffsets};
use crate::model::Settings;

const SHARDS: usize = 16;
const MAX_RESPONSE_LEN: usize = 4096;

pub enum Lookup {
    Miss,
    Hit,
    Refresh(Instant),
}

struct Entry {
    hits: u8,
    refreshing: bool,
    response: Box<[u8]>,
    ttl_offsets: TtlOffsets,
    stored: Instant,
    expires: Instant,
}

type Shard = Mutex<LruCache<SmallVec<[u8; 48]>, Entry>>;

pub struct Cache {
    shards: [Shard; SHARDS],
    hasher: RandomState,
    hits: AtomicU64,
    misses: AtomicU64,
}

fn shard_capacity(settings: &Settings) -> NonZeroUsize {
    let entries = usize::try_from(settings.cache_max_entries).unwrap_or(0);
    NonZeroUsize::new(entries / SHARDS).unwrap_or(NonZeroUsize::MIN)
}

impl Cache {
    pub fn new(settings: &Settings) -> Self {
        let capacity = shard_capacity(settings);
        Self {
            shards: std::array::from_fn(|_| Mutex::new(LruCache::new(capacity))),
            hasher: RandomState::new(),
            hits: AtomicU64::new(0),
            misses: AtomicU64::new(0),
        }
    }

    fn shard(&self, key: &[u8]) -> &Shard {
        &self.shards[self.hasher.hash_one(key) as usize % SHARDS]
    }

    pub fn resize(&self, settings: &Settings) {
        let capacity = shard_capacity(settings);
        for shard in &self.shards {
            lock(shard).resize(capacity);
        }
    }

    pub fn get(&self, key: &CacheKey, query: &Query, out: &mut Vec<u8>) -> Lookup {
        let found = self.read(key.as_bytes(), out);
        let counter = if matches!(found, Lookup::Miss) {
            &self.misses
        } else {
            query.adopt(out);
            &self.hits
        };
        counter.fetch_add(1, Relaxed);
        found
    }

    fn read(&self, key: &[u8], out: &mut Vec<u8>) -> Lookup {
        let now = Instant::now();
        let mut shard = lock(self.shard(key));
        let Some(entry) = shard.get_mut(key) else {
            return Lookup::Miss;
        };
        if now >= entry.expires {
            shard.pop(key);
            return Lookup::Miss;
        }
        out.clear();
        out.extend_from_slice(&entry.response);
        let elapsed = (now - entry.stored).as_secs();
        wire::age_ttls(out, &entry.ttl_offsets, elapsed as u32);
        entry.hits = entry.hits.saturating_add(1);
        let window = ((entry.expires - entry.stored) / 5).min(Duration::from_secs(12));
        if !entry.refreshing && entry.hits >= 2 && entry.expires - now <= window {
            entry.refreshing = true;
            return Lookup::Refresh(entry.stored);
        }
        Lookup::Hit
    }

    pub fn insert(
        &self,
        key: &CacheKey,
        response: &[u8],
        settings: &Settings,
        refresh: Option<Instant>,
    ) {
        if response.len() > MAX_RESPONSE_LEN {
            return;
        }
        let Some(lifetime) = Lifetime::of(response) else {
            return;
        };
        let ttl = i64::from(lifetime.ttl)
            .max(settings.cache_min_ttl)
            .min(settings.cache_max_ttl);
        let Ok(ttl @ 1..) = u64::try_from(ttl) else {
            return;
        };
        let now = Instant::now();
        let entry = Entry {
            hits: 0,
            refreshing: false,
            response: response.into(),
            ttl_offsets: lifetime.ttl_offsets,
            stored: now,
            expires: now + Duration::from_secs(ttl.min(u32::MAX.into())),
        };
        let key = key.as_bytes();
        let mut shard = lock(self.shard(key));
        // A refresh must never resurrect a flushed or evicted entry.
        if let Some(stored) = refresh
            && shard.peek(key).is_none_or(|old| old.stored != stored)
        {
            return;
        }
        shard.put(key.into(), entry);
    }

    pub fn flush(&self) {
        for shard in &self.shards {
            lock(shard).clear();
        }
    }

    pub fn len(&self) -> usize {
        self.shards.iter().map(|shard| lock(shard).len()).sum()
    }

    pub fn hits(&self) -> u64 {
        self.hits.load(Relaxed)
    }

    pub fn misses(&self) -> u64 {
        self.misses.load(Relaxed)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Timestamp;

    #[tokio::test(start_paused = true)]
    async fn failed_refresh_does_not_extend_expiry_or_restore_flushed_data() {
        let settings = Settings::defaults(Timestamp::now());
        let cache = Cache::new(&settings);
        let query = Query::parse(b"\0\x01\x01\0\0\x01\0\0\0\0\0\0\x03hot\x07example\0\0\x01\0\x01")
            .unwrap();
        let key = query.cache_key();
        let mut answer = Vec::new();
        query.write_blocked(settings.block_response, &mut answer);
        let mut out = Vec::new();
        for flush in [false, true] {
            cache.insert(&key, &answer, &settings, None);
            assert!(matches!(cache.get(&key, &query, &mut out), Lookup::Hit));
            tokio::time::advance(Duration::from_secs(47)).await;
            assert!(matches!(cache.get(&key, &query, &mut out), Lookup::Hit));
            tokio::time::advance(Duration::from_secs(1)).await;
            let Lookup::Refresh(stored) = cache.get(&key, &query, &mut out) else {
                panic!("expected refresh");
            };
            assert!(matches!(cache.get(&key, &query, &mut out), Lookup::Hit));
            if flush {
                cache.flush();
                cache.insert(&key, &answer, &settings, Some(stored));
            } else {
                let mut refused = Vec::new();
                query.write_refused(&mut refused);
                cache.insert(&key, &refused, &settings, Some(stored));
                tokio::time::advance(Duration::from_secs(12)).await;
            }
            assert!(matches!(cache.get(&key, &query, &mut out), Lookup::Miss));
        }
    }
}
