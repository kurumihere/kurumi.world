use crate::storage::{AppState, now_ms};
use axum::http::{HeaderMap, StatusCode};
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub(crate) fn client_ip(headers: &HeaderMap) -> String {
    headers
        .get("x-real-ip")
        .and_then(|v| v.to_str().ok())
        .and_then(|ip| ip.parse::<std::net::IpAddr>().ok())
        .map(|ip| ip.to_canonical().to_string())
        .unwrap_or_else(|| "unknown".to_owned())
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

pub(crate) const GIB: u64 = 1 << 30;
const HOUR: Duration = Duration::from_secs(3600);
const MAX_ACTIVE: usize = 8;
const MAX_PER_IP: usize = 2;
const BYTES_PER_HOUR: u64 = 20 * GIB;

struct Client {
    active: usize,
    since: Instant,
    bytes: u64,
}

#[derive(Default)]
pub(crate) struct UploadLimits {
    clients: HashMap<String, Client>,
    active: usize,
    reserved: u64,
}

impl AppState {
    pub(crate) fn available_space(&self) -> Option<u64> {
        let limits = self.upload_limits.lock().unwrap();
        crate::storage::disk_budget(&self.upload_dir)
            .map(|free| free.saturating_sub(limits.reserved))
    }
}

// A dropped request (including cancellation) releases its slot and disk reservation.
pub(crate) struct UploadPermit<'a> {
    state: &'a AppState,
    ip: String,
    reserved: u64,
}

impl<'a> UploadPermit<'a> {
    pub(crate) fn acquire(state: &'a AppState, ip: String) -> Result<Self, StatusCode> {
        let mut limits = state.upload_limits.lock().unwrap();
        if limits.active >= MAX_ACTIVE {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        let now = Instant::now();
        if limits.clients.len() >= 10_000 {
            limits
                .clients
                .retain(|_, c| c.active > 0 || now.duration_since(c.since) < HOUR);
            if limits.clients.len() >= 10_000 && !limits.clients.contains_key(&ip) {
                return Err(StatusCode::TOO_MANY_REQUESTS);
            }
        }
        let client = limits.clients.entry(ip.clone()).or_insert(Client {
            active: 0,
            since: now,
            bytes: 0,
        });
        if client.active >= MAX_PER_IP {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        client.active += 1;
        limits.active += 1;
        Ok(Self {
            state,
            ip,
            reserved: 0,
        })
    }

    // Only advance after flushing the previous block to the filesystem.
    pub(crate) fn reserve(&mut self, bytes: u64) -> Result<(), StatusCode> {
        let mut limits = self.state.upload_limits.lock().unwrap();
        let other = limits.reserved - self.reserved;
        let client = limits.clients.get_mut(&self.ip).unwrap();
        if client.since.elapsed() >= HOUR {
            client.since = Instant::now();
            client.bytes = 0;
        }
        if bytes > BYTES_PER_HOUR - client.bytes {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        if crate::storage::disk_budget(&self.state.upload_dir)
            .is_none_or(|free| free < other + bytes)
        {
            return Err(StatusCode::INSUFFICIENT_STORAGE);
        }
        client.bytes += bytes;
        limits.reserved = other + bytes;
        self.reserved = bytes;
        Ok(())
    }
}

impl Drop for UploadPermit<'_> {
    fn drop(&mut self) {
        let mut limits = self.state.upload_limits.lock().unwrap();
        limits.active -= 1;
        limits.clients.get_mut(&self.ip).unwrap().active -= 1;
        limits.reserved -= self.reserved;
    }
}
