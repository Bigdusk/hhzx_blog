use std::{
    any::Any,
    collections::HashMap,
    sync::{
        Arc, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// Small, dependency-free in-process read cache with typed values, TTL and prefix invalidation.
///
/// It is designed for hot, anonymous read paths (public settings, taxonomies, article lists,
/// sitemap/RSS). Writes invalidate the relevant prefixes, while a short TTL bounds staleness in
/// multi-instance deployments. Values are cloned out of the lock so slow serialization never
/// blocks other readers.
#[derive(Clone)]
pub struct ResponseCache {
    inner: Arc<Inner>,
}

struct Inner {
    entries: RwLock<HashMap<String, Entry>>,
    hits: AtomicU64,
    misses: AtomicU64,
    max_entries: usize,
}

struct Entry {
    expires_at: Instant,
    value: Arc<dyn Any + Send + Sync>,
}

impl Default for ResponseCache {
    fn default() -> Self {
        Self {
            inner: Arc::new(Inner {
                entries: RwLock::new(HashMap::new()),
                hits: AtomicU64::new(0),
                misses: AtomicU64::new(0),
                max_entries: 2048,
            }),
        }
    }
}

impl ResponseCache {
    /// Return a cheap clone of a cached value if it exists, has the right type and is fresh.
    pub fn get<T: Clone + Send + Sync + 'static>(&self, key: &str) -> Option<T> {
        let now = Instant::now();
        let guard = self
            .inner
            .entries
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let value = guard.get(key).and_then(|entry| {
            if entry.expires_at > now {
                entry.value.downcast_ref::<T>().cloned()
            } else {
                None
            }
        });
        drop(guard);
        if value.is_some() {
            self.inner.hits.fetch_add(1, Ordering::Relaxed);
        } else {
            self.inner.misses.fetch_add(1, Ordering::Relaxed);
        }
        value
    }

    /// Store a value under `key` for `ttl`. Memory is bounded; when full of live entries the new
    /// value is simply not cached (the caller still gets its fresh value).
    pub fn set<T: Send + Sync + 'static>(&self, key: String, value: T, ttl: Duration) {
        let now = Instant::now();
        let mut entries = self
            .inner
            .entries
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !entries.contains_key(&key) && entries.len() >= self.inner.max_entries {
            entries.retain(|_, entry| entry.expires_at > now);
            if entries.len() >= self.inner.max_entries {
                return;
            }
        }
        entries.insert(
            key,
            Entry {
                expires_at: now + ttl,
                value: Arc::new(value),
            },
        );
    }

    /// Remove every key starting with `prefix` (for example `articles:` or `seo:`).
    pub fn invalidate(&self, prefix: &str) {
        let mut entries = self
            .inner
            .entries
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        entries.retain(|key, _| !key.starts_with(prefix));
    }

    pub fn clear(&self) {
        self.inner
            .entries
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
    }

    /// `(hits, misses)` counters, useful for diagnostics and tests.
    pub fn stats(&self) -> (u64, u64) {
        (
            self.inner.hits.load(Ordering::Relaxed),
            self.inner.misses.load(Ordering::Relaxed),
        )
    }

    pub fn len(&self) -> usize {
        self.inner
            .entries
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_cache_hits_and_misses_are_tracked() {
        let cache = ResponseCache::default();
        assert!(cache.get::<Vec<String>>("k").is_none());
        cache.set(
            "k".to_string(),
            vec!["a".to_string()],
            Duration::from_secs(30),
        );
        assert_eq!(cache.get::<Vec<String>>("k"), Some(vec!["a".to_string()]));
        // Wrong type is a miss, not a panic.
        assert!(cache.get::<u64>("k").is_none());
        let (hits, misses) = cache.stats();
        assert_eq!((hits, misses), (1, 2));
    }

    #[test]
    fn expired_entries_are_not_returned() {
        let cache = ResponseCache::default();
        cache.set("short".to_string(), 42_u64, Duration::from_millis(5));
        assert_eq!(cache.get::<u64>("short"), Some(42));
        std::thread::sleep(Duration::from_millis(15));
        assert_eq!(cache.get::<u64>("short"), None);
    }

    #[test]
    fn prefix_invalidation_removes_only_matching_keys() {
        let cache = ResponseCache::default();
        cache.set(
            "articles:list:a".to_string(),
            1_u64,
            Duration::from_secs(30),
        );
        cache.set(
            "articles:list:b".to_string(),
            2_u64,
            Duration::from_secs(30),
        );
        cache.set("categories".to_string(), 3_u64, Duration::from_secs(30));
        cache.invalidate("articles:");
        assert_eq!(cache.get::<u64>("articles:list:a"), None);
        assert_eq!(cache.get::<u64>("articles:list:b"), None);
        assert_eq!(cache.get::<u64>("categories"), Some(3));
        cache.clear();
        assert_eq!(cache.len(), 0);
    }
}
