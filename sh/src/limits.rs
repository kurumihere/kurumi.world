use crate::storage::{AppState, now_ms};
use axum::http::HeaderMap;

pub(crate) fn client_ip(headers: &HeaderMap) -> String {
    headers
        .get("x-real-ip")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("unknown")
        .to_string()
}

pub(crate) fn check_rate_limit(
    state: &AppState,
    key: &str,
    max_hits: usize,
    window_ms: u64,
) -> bool {
    let now = now_ms();
    let mut map = state.rate_limits.lock().unwrap();
    if map.len() > 10_000 {
        map.retain(|_, expirations| expirations.last().is_some_and(|&end| end > now));
    }
    let hits = map.entry(key.to_string()).or_default();
    hits.retain(|&end| end > now);
    if hits.len() >= max_hits {
        return false;
    }
    hits.push(now.saturating_add(window_ms));
    true
}
