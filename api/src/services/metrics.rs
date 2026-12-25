use std::{
    sync::{
        Arc,
        atomic::{AtomicI64, AtomicU64, Ordering},
    },
    time::Instant,
};

use axum::{
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use sea_orm::{ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter};

use crate::{
    entity::{article, email_outbox, notification_jobs},
    state::AppState,
};

struct MetricsInner {
    requests_total: AtomicU64,
    responses_4xx: AtomicU64,
    responses_5xx: AtomicU64,
    duration_micros: AtomicU64,
    in_flight: AtomicI64,
    started_at: Instant,
}

#[derive(Clone)]
pub struct Metrics {
    inner: Arc<MetricsInner>,
}

impl Default for Metrics {
    fn default() -> Self {
        Self {
            inner: Arc::new(MetricsInner {
                requests_total: AtomicU64::new(0),
                responses_4xx: AtomicU64::new(0),
                responses_5xx: AtomicU64::new(0),
                duration_micros: AtomicU64::new(0),
                in_flight: AtomicI64::new(0),
                started_at: Instant::now(),
            }),
        }
    }
}

impl Metrics {
    pub fn begin(&self) {
        self.inner.in_flight.fetch_add(1, Ordering::Relaxed);
    }

    pub fn finish(&self, status: u16, elapsed_micros: u64) {
        self.inner.in_flight.fetch_sub(1, Ordering::Relaxed);
        self.inner.requests_total.fetch_add(1, Ordering::Relaxed);
        self.inner
            .duration_micros
            .fetch_add(elapsed_micros, Ordering::Relaxed);
        match status {
            400..=499 => {
                self.inner.responses_4xx.fetch_add(1, Ordering::Relaxed);
            }
            500..=599 => {
                self.inner.responses_5xx.fetch_add(1, Ordering::Relaxed);
            }
            _ => {}
        }
    }

    fn snapshot(&self) -> (u64, u64, u64, u64, i64, f64) {
        (
            self.inner.requests_total.load(Ordering::Relaxed),
            self.inner.responses_4xx.load(Ordering::Relaxed),
            self.inner.responses_5xx.load(Ordering::Relaxed),
            self.inner.duration_micros.load(Ordering::Relaxed),
            self.inner.in_flight.load(Ordering::Relaxed),
            self.inner.started_at.elapsed().as_secs_f64(),
        )
    }
}

/// Prometheus text exposition endpoint. Set METRICS_TOKEN to require `Authorization: Bearer <token>`.
pub async fn prometheus_metrics(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(expected) = state.config.metrics_token.as_deref() {
        let supplied = headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "));
        if supplied != Some(expected) {
            return (StatusCode::UNAUTHORIZED, "metrics token required").into_response();
        }
    }
    let (requests, response_4xx, response_5xx, micros, in_flight, uptime) =
        state.metrics.snapshot();
    let (cache_hits, cache_misses) = state.cache.stats();
    let cache_entries = state.cache.len();
    let published = article::Entity::find()
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null())
        .count(&state.db)
        .await
        .unwrap_or(0);
    let pending_jobs = notification_jobs::Entity::find()
        .filter(notification_jobs::Column::Status.is_in(["pending", "processing"]))
        .count(&state.db)
        .await
        .unwrap_or(0);
    let failed_jobs = notification_jobs::Entity::find()
        .filter(notification_jobs::Column::Status.eq("failed"))
        .count(&state.db)
        .await
        .unwrap_or(0);
    let failed_mail = email_outbox::Entity::find()
        .filter(email_outbox::Column::Status.eq("failed"))
        .count(&state.db)
        .await
        .unwrap_or(0);
    let bounced_mail = email_outbox::Entity::find()
        .filter(email_outbox::Column::Status.eq("bounced"))
        .count(&state.db)
        .await
        .unwrap_or(0);
    let body = format!(
        "# HELP hhzx_http_requests_total Total HTTP requests handled by this process.\n\
# TYPE hhzx_http_requests_total counter\n\
hhzx_http_requests_total {requests}\n\
# TYPE hhzx_http_responses_4xx_total counter\n\
hhzx_http_responses_4xx_total {response_4xx}\n\
# TYPE hhzx_http_responses_5xx_total counter\n\
hhzx_http_responses_5xx_total {response_5xx}\n\
# TYPE hhzx_http_requests_in_flight gauge\n\
hhzx_http_requests_in_flight {in_flight}\n\
# TYPE hhzx_http_request_duration_seconds_sum counter\n\
hhzx_http_request_duration_seconds_sum {duration:.6}\n\
# TYPE hhzx_http_request_duration_seconds_count counter\n\
hhzx_http_request_duration_seconds_count {requests}\n\
# TYPE hhzx_process_uptime_seconds gauge\n\
hhzx_process_uptime_seconds {uptime:.3}\n\
# TYPE hhzx_cache_hits_total counter\n\
hhzx_cache_hits_total {cache_hits}\n\
# TYPE hhzx_cache_misses_total counter\n\
hhzx_cache_misses_total {cache_misses}\n\
# TYPE hhzx_cache_entries gauge\n\
hhzx_cache_entries {cache_entries}\n\
# TYPE hhzx_published_articles gauge\n\
hhzx_published_articles {published}\n\
# TYPE hhzx_notification_jobs_pending gauge\n\
hhzx_notification_jobs_pending {pending_jobs}\n\
# TYPE hhzx_notification_jobs_failed gauge\n\
hhzx_notification_jobs_failed {failed_jobs}\n\
# TYPE hhzx_email_outbox_failed gauge\n\
hhzx_email_outbox_failed {failed_mail}\n\
# TYPE hhzx_email_outbox_bounced gauge\n\
hhzx_email_outbox_bounced {bounced_mail}\n",
        duration = micros as f64 / 1_000_000.0,
    );
    (
        StatusCode::OK,
        [(
            header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        body,
    )
        .into_response()
}
