use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use sea_orm::DatabaseConnection;
use tokio::sync::Notify;

use crate::{
    config::Config,
    services::{cache::ResponseCache, metrics::Metrics},
};

#[derive(Clone)]
pub struct AppState {
    pub db: DatabaseConnection,
    pub config: Arc<Config>,
    pub limiter: RateLimiter,
    pub captcha: CaptchaStore,
    pub cache: ResponseCache,
    pub http: reqwest::Client,
    pub metrics: Metrics,
    /// Wakes the inbound mail supervisor immediately after admin settings are saved.
    pub inbound_notify: Arc<Notify>,
}

impl AppState {
    pub fn new(db: DatabaseConnection, config: Config) -> Self {
        let timeout = Duration::from_secs(config.seo_push.timeout_secs);
        let http = reqwest::Client::builder()
            .timeout(timeout)
            .connect_timeout(std::time::Duration::from_secs(timeout.as_secs().min(5)))
            .user_agent(concat!("HhzxBlog-SeoPush/", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            db,
            config: Arc::new(config),
            limiter: RateLimiter::default(),
            captcha: CaptchaStore::default(),
            cache: ResponseCache::default(),
            http,
            metrics: Metrics::default(),
            inbound_notify: Arc::new(Notify::new()),
        }
    }

    /// Invalidate anonymous read caches affected by article/category/tag/taxonomy writes.
    pub fn invalidate_content_cache(&self) {
        for prefix in ["articles:", "categories", "tags", "archives", "seo:"] {
            self.cache.invalidate(prefix);
        }
    }

    /// Invalidate public settings and generated SEO feeds after a settings write.
    pub fn invalidate_settings_cache(&self) {
        self.cache.invalidate("settings");
        self.cache.invalidate("seo:");
    }

    pub fn notify_inbound_changed(&self) {
        self.inbound_notify.notify_one();
    }
}

#[derive(Clone, Default)]
pub struct CaptchaStore {
    entries: Arc<Mutex<HashMap<String, (i32, Instant)>>>,
}

impl CaptchaStore {
    pub fn issue(&self) -> (String, String) {
        let now = Instant::now();
        let mut entries = match self.entries.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        entries.retain(|_, (_, created)| now.duration_since(*created) < Duration::from_secs(600));
        let seed = now.elapsed().as_nanos() as u64
            ^ std::process::id() as u64
            ^ std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_nanos() as u64)
                .unwrap_or(0);
        let left = (seed % 9 + 1) as i32;
        let right = ((seed / 11) % 9 + 1) as i32;
        let (answer, question) = if seed.is_multiple_of(2) {
            (left + right, format!("{left} + {right} = ?"))
        } else {
            let (bigger, smaller) = if left >= right {
                (left, right)
            } else {
                (right, left)
            };
            (bigger - smaller, format!("{bigger} - {smaller} = ?"))
        };
        let id = nanoid::nanoid!(24);
        entries.insert(id.clone(), (answer, now));
        (id, question)
    }

    pub fn verify(&self, id: &str, answer: &str) -> bool {
        let Ok(value) = answer.trim().parse::<i32>() else {
            return false;
        };
        let now = Instant::now();
        let mut entries = match self.entries.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        let Some((expected, created)) = entries.get(id).copied() else {
            return false;
        };
        if now.duration_since(created) >= Duration::from_secs(600) {
            entries.remove(id);
            return false;
        }
        if expected == value {
            entries.remove(id);
            true
        } else {
            false
        }
    }
}

/// Small in-process sliding-window rate limiter used for login/register/comment endpoints.
#[derive(Clone, Default)]
pub struct RateLimiter {
    buckets: Arc<Mutex<HashMap<String, VecDeque<Instant>>>>,
}

impl RateLimiter {
    pub fn check(&self, key: &str, max_requests: usize, window: Duration) -> bool {
        let now = Instant::now();
        let mut buckets = match self.buckets.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };

        // Keep memory bounded when there are many different client IPs.
        if buckets.len() > 4096 {
            buckets.retain(|_, entries| {
                entries
                    .back()
                    .map(|instant| now.duration_since(*instant) < window)
                    .unwrap_or(false)
            });
        }

        let entries = buckets.entry(key.to_string()).or_default();
        while entries
            .front()
            .map(|instant| now.duration_since(*instant) >= window)
            .unwrap_or(false)
        {
            entries.pop_front();
        }
        if entries.len() >= max_requests {
            return false;
        }
        entries.push_back(now);
        true
    }
}
