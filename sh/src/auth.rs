use crate::limits::{check_rate_limit, client_ip};
use crate::storage::{AppState, User, now_ms, save_json};
use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use sha2::Digest;
use sha2::Sha256;
use std::sync::Arc;

const COOKIE_NAME: &str = "sh_sid";

fn rand_bytes(buf: &mut [u8]) {
    getrandom::fill(buf).expect("getrandom failed");
}

fn gen_sid() -> String {
    let mut bytes = [0u8; 16];
    rand_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn hash_password(password: &str) -> String {
    let salt = gen_sid();
    let h = sha256_hex(format!("{salt}:{password}").as_bytes());
    format!("{salt}:{h}")
}

pub(crate) fn verify_password(stored: &str, password: &str) -> bool {
    let Some((salt, expected)) = stored.split_once(':') else {
        return false;
    };
    let actual = sha256_hex(format!("{salt}:{password}").as_bytes());
    actual.len() == expected.len()
        && actual
            .bytes()
            .zip(expected.bytes())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0
}

pub(crate) fn unlock_token(id: &str, stored_hash: &str) -> String {
    sha256_hex(format!("unlock:{id}:{stored_hash}").as_bytes())
}

pub(crate) fn get_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let part = part.trim();
        if let Some(val) = part.strip_prefix(name).and_then(|s| s.strip_prefix('=')) {
            return Some(val.to_string());
        }
    }
    None
}

fn make_sid_cookie(headers: &HeaderMap, sid: &str) -> Option<HeaderValue> {
    let is_https = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        == Some("https");
    let cookie = if is_https {
        format!("{COOKIE_NAME}={sid}; Path=/; Max-Age=31536000; HttpOnly; SameSite=Lax; Secure")
    } else {
        format!("{COOKIE_NAME}={sid}; Path=/; Max-Age=31536000; HttpOnly; SameSite=Lax")
    };
    HeaderValue::from_str(&cookie).ok()
}

pub(crate) fn extract_sid(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let part = part.trim();
        if let Some(val) = part
            .strip_prefix(COOKIE_NAME)
            .and_then(|s| s.strip_prefix('='))
            && val.len() == 32
            && val.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Some(val.to_string());
        }
    }
    None
}

pub(crate) fn ensure_sid(headers: &HeaderMap) -> (String, Option<HeaderValue>) {
    if let Some(sid) = extract_sid(headers) {
        return (sid, None);
    }
    let sid = gen_sid();
    let cookie = make_sid_cookie(headers, &sid);
    (sid, cookie)
}

#[derive(Deserialize)]
pub(crate) struct AuthReq {
    username: String,
    password: String,
}

#[derive(Serialize)]
struct MeResp {
    username: Option<String>,
}

fn valid_username(u: &str) -> bool {
    (2..=32).contains(&u.len())
        && u.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub(crate) async fn get_me(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let (sid, set_cookie) = ensure_sid(&headers);
    let username = {
        let users = state.users.lock().unwrap();
        users
            .iter()
            .find(|u| u.sid == sid)
            .map(|u| u.username.clone())
    };
    let mut resp = Json(MeResp { username }).into_response();
    if let Some(c) = set_cookie {
        resp.headers_mut().insert(header::SET_COOKIE, c);
    }
    resp
}

pub(crate) async fn register_user(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<AuthReq>,
) -> Response {
    let ip = client_ip(&headers);
    if !check_rate_limit(&state, &format!("reg:{ip}"), 5, 3_600_000) {
        return (StatusCode::TOO_MANY_REQUESTS, "rate limit exceeded").into_response();
    }
    let username = body.username.trim().to_string();
    if !valid_username(&username) || body.password.is_empty() {
        return (StatusCode::BAD_REQUEST, "invalid username or password").into_response();
    }
    let sid = extract_sid(&headers).unwrap_or_else(gen_sid);
    {
        let mut users = state.users.lock().unwrap();
        if users
            .iter()
            .any(|u| u.username.eq_ignore_ascii_case(&username))
        {
            return (StatusCode::CONFLICT, "username taken").into_response();
        }
        let user_sid = if users.iter().any(|u| u.sid == sid) {
            gen_sid()
        } else {
            sid.clone()
        };
        users.push(User {
            username: username.clone(),
            password_hash: hash_password(&body.password),
            sid: user_sid.clone(),
            created_at: now_ms(),
        });
        if save_json(&state.users_path, &users).is_err() {
            users.pop();
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
        let mut resp = Json(MeResp {
            username: Some(username),
        })
        .into_response();
        if let Some(c) = make_sid_cookie(&headers, &user_sid) {
            resp.headers_mut().insert(header::SET_COOKIE, c);
        }
        resp
    }
}

pub(crate) async fn login_user(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<AuthReq>,
) -> Response {
    let ip = client_ip(&headers);
    if !check_rate_limit(&state, &format!("auth:{ip}"), 10, 60_000) {
        return (StatusCode::TOO_MANY_REQUESTS, "rate limit exceeded").into_response();
    }
    let username = body.username.trim();
    let found = {
        let users = state.users.lock().unwrap();
        users
            .iter()
            .find(|u| u.username.eq_ignore_ascii_case(username))
            .cloned()
    };
    let Some(user) = found else {
        return (StatusCode::UNAUTHORIZED, "invalid credentials").into_response();
    };
    if !verify_password(&user.password_hash, &body.password) {
        return (StatusCode::UNAUTHORIZED, "invalid credentials").into_response();
    }
    let mut resp = Json(MeResp {
        username: Some(user.username),
    })
    .into_response();
    if let Some(c) = make_sid_cookie(&headers, &user.sid) {
        resp.headers_mut().insert(header::SET_COOKIE, c);
    }
    resp
}

pub(crate) async fn logout_user(headers: HeaderMap) -> Response {
    let sid = gen_sid();
    let mut resp = Json(MeResp { username: None }).into_response();
    if let Some(c) = make_sid_cookie(&headers, &sid) {
        resp.headers_mut().insert(header::SET_COOKIE, c);
    }
    resp
}
