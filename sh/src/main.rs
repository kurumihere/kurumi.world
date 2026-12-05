use axum::{
    Form, Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Multipart, Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{delete, get, post},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    ffi::CString,
    os::unix::ffi::OsStrExt,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;

const MAX_FILE_SIZE: u64 = 1024 * 1024 * 1024;
const MIN_FREE_DISK: u64 = 2 * 1024 * 1024 * 1024;
const DEFAULT_EXPIRE_SEC: u64 = 600;
const MAX_EXPIRE_SEC: u64 = 30 * 86400;
const COOKIE_NAME: &str = "sh_sid";
const ALPHA: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

#[derive(Clone, Serialize, Deserialize)]
struct BundleItem {
    id: String,
    orig_name: String,
    size: u64,
    mime: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    id: String,
    orig_name: String,
    size: u64,
    mime: String,
    oneshot: bool,
    expires_at: Option<u64>,
    created_at: u64,
    #[serde(default)]
    sid: String,
    #[serde(default)]
    password_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    files: Vec<BundleItem>,
}

#[derive(Clone, Serialize, Deserialize)]
struct User {
    username: String,
    password_hash: String,
    sid: String,
    created_at: u64,
}

#[derive(Serialize)]
struct PublicEntry {
    id: String,
    orig_name: String,
    size: u64,
    mime: String,
    oneshot: bool,
    protected: bool,
    expires_at: Option<u64>,
    created_at: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    files: Vec<BundleItem>,
}

impl From<&Entry> for PublicEntry {
    fn from(e: &Entry) -> Self {
        Self {
            id: e.id.clone(),
            orig_name: e.orig_name.clone(),
            size: e.size,
            mime: e.mime.clone(),
            oneshot: e.oneshot,
            protected: e.password_hash.is_some(),
            expires_at: e.expires_at,
            created_at: e.created_at,
            files: e.files.clone(),
        }
    }
}

struct AppState {
    upload_dir: PathBuf,
    db_path: PathBuf,
    users_path: PathBuf,
    db: Mutex<Vec<Entry>>,
    users: Mutex<Vec<User>>,
    rate_limits: Mutex<HashMap<String, Vec<u64>>>,
}

struct TempGuard(Option<PathBuf>);

impl Drop for TempGuard {
    fn drop(&mut self) {
        if let Some(ref p) = self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

fn is_valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 16 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn client_ip(headers: &HeaderMap) -> String {
    headers
        .get("x-real-ip")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("unknown")
        .to_string()
}

fn check_rate_limit(state: &AppState, key: &str, max_hits: usize, window_ms: u64) -> bool {
    let now = now_ms();
    let mut map = state.rate_limits.lock().unwrap();
    if map.len() > 10_000 {
        map.retain(|_, v| v.last().copied().unwrap_or(0) + window_ms > now);
    }
    let hits = map.entry(key.to_string()).or_default();
    hits.retain(|&t| now.saturating_sub(t) < window_ms);
    if hits.len() >= max_hits {
        return false;
    }
    hits.push(now);
    true
}

fn has_free_disk(path: &std::path::Path, extra_needed: u64) -> bool {
    let Ok(c_path) = CString::new(path.as_os_str().as_bytes()) else {
        return true;
    };
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) } != 0 {
        return true;
    }
    let avail = (stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64);
    avail >= MIN_FREE_DISK.saturating_add(extra_needed)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn rand_bytes(buf: &mut [u8]) {
    getrandom::fill(buf).expect("getrandom failed");
}

fn gen_id(len: usize) -> String {
    let mut bytes = vec![0u8; len];
    rand_bytes(&mut bytes);
    bytes
        .into_iter()
        .map(|b| ALPHA[(b as usize) % ALPHA.len()] as char)
        .collect()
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

fn hash_password(password: &str) -> String {
    let salt = gen_sid();
    let h = sha256_hex(format!("{salt}:{password}").as_bytes());
    format!("{salt}:{h}")
}

fn verify_password(stored: &str, password: &str) -> bool {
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

fn unlock_token(id: &str, stored_hash: &str) -> String {
    sha256_hex(format!("unlock:{id}:{stored_hash}").as_bytes())
}

fn get_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let part = part.trim();
        if let Some(val) = part.strip_prefix(name).and_then(|s| s.strip_prefix('=')) {
            return Some(val.to_string());
        }
    }
    None
}

fn save_db(path: &PathBuf, entries: &[Entry]) {
    let tmp = path.with_extension("json.tmp");
    if let Ok(data) = serde_json::to_vec(entries)
        && std::fs::write(&tmp, data).is_ok()
    {
        let _ = std::fs::rename(&tmp, path);
    }
}

fn save_users(path: &PathBuf, users: &[User]) {
    let tmp = path.with_extension("json.tmp");
    if let Ok(data) = serde_json::to_vec(users)
        && std::fs::write(&tmp, data).is_ok()
    {
        let _ = std::fs::rename(&tmp, path);
    }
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

fn prune_expired(state: &AppState) {
    let now = now_ms();
    let mut db = state.db.lock().unwrap();
    let mut changed = false;
    db.retain(|e| {
        if let Some(exp) = e.expires_at
            && now >= exp
        {
            let _ = std::fs::remove_file(state.upload_dir.join(&e.id));
            for f in &e.files {
                let _ = std::fs::remove_file(state.upload_dir.join(&f.id));
            }
            changed = true;
            return false;
        }
        true
    });
    if changed {
        save_db(&state.db_path, &db);
    }
}

fn extract_sid(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let part = part.trim();
        if let Some(val) = part.strip_prefix(COOKIE_NAME).and_then(|s| s.strip_prefix('='))
            && val.len() == 32
            && val.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Some(val.to_string());
        }
    }
    None
}

fn ensure_sid(headers: &HeaderMap) -> (String, Option<HeaderValue>) {
    if let Some(sid) = extract_sid(headers) {
        return (sid, None);
    }
    let sid = gen_sid();
    let is_https = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        == Some("https");
    let cookie = if is_https {
        format!("{COOKIE_NAME}={sid}; Path=/; Max-Age=31536000; HttpOnly; SameSite=Lax; Secure")
    } else {
        format!("{COOKIE_NAME}={sid}; Path=/; Max-Age=31536000; HttpOnly; SameSite=Lax")
    };
    (sid, HeaderValue::from_str(&cookie).ok())
}

#[derive(Deserialize)]
struct AuthReq {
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

async fn get_me(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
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

async fn register_user(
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
        save_users(&state.users_path, &users);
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

async fn login_user(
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

async fn logout_user(headers: HeaderMap) -> Response {
    let sid = gen_sid();
    let mut resp = Json(MeResp { username: None }).into_response();
    if let Some(c) = make_sid_cookie(&headers, &sid) {
        resp.headers_mut().insert(header::SET_COOKIE, c);
    }
    resp
}

async fn list_files(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    prune_expired(&state);
    let (sid, set_cookie) = ensure_sid(&headers);
    let list: Vec<PublicEntry> = {
        let db = state.db.lock().unwrap();
        db.iter()
            .filter(|e| e.sid == sid)
            .map(PublicEntry::from)
            .collect()
    };
    let mut resp = Json(list).into_response();
    if let Some(c) = set_cookie {
        resp.headers_mut().insert(header::SET_COOKIE, c);
    }
    resp
}

struct PendingFile {
    guard: TempGuard,
    orig_name: String,
    size: u64,
    fallback_mime: String,
}

fn sanitize_and_detect_mime(raw_name: &str, fallback_mime: &str) -> (String, String) {
    let mut orig_name: String = raw_name
        .chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect();
    if orig_name.is_empty() {
        orig_name = String::from("file");
    }
    let ext = std::path::Path::new(&orig_name)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| s.chars().all(|c| c.is_ascii_alphanumeric()) && s.len() <= 12)
        .unwrap_or_default();
    let mime = if !ext.is_empty() {
        mime_guess::from_ext(&ext)
            .first()
            .map(|m| m.essence_str().to_string())
            .unwrap_or_else(|| fallback_mime.to_string())
    } else {
        mime_guess::from_path(&orig_name)
            .first()
            .map(|m| m.essence_str().to_string())
            .unwrap_or_else(|| fallback_mime.to_string())
    };
    (orig_name, mime)
}

async fn handle_upload(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    mut multipart: Multipart,
    plain_url: bool,
) -> Response {
    prune_expired(&state);
    let ip = client_ip(&headers);
    if !check_rate_limit(&state, &format!("up:{ip}"), 20, 60_000) {
        return (StatusCode::TOO_MANY_REQUESTS, "rate limit exceeded\n").into_response();
    }
    if !has_free_disk(&state.upload_dir, 0) {
        return (StatusCode::INSUFFICIENT_STORAGE, "disk space low\n").into_response();
    }
    let (sid, set_cookie) = ensure_sid(&headers);

    let mut expire_sec: u64 = 0;
    let mut expire_never = false;
    let mut oneshot = false;
    let mut password_hash: Option<String> = None;
    let mut title: Option<String> = None;
    let mut pending: Vec<PendingFile> = Vec::new();
    let mut total_size: u64 = 0;

    while let Ok(Some(mut field)) = multipart.next_field().await {
        match field.name() {
            Some("expire") => {
                if let Ok(text) = field.text().await {
                    let t = text.trim();
                    if t == "never" {
                        expire_never = true;
                    } else {
                        expire_sec = t.parse::<u64>().unwrap_or(0);
                    }
                }
            }
            Some("oneshot") => {
                if let Ok(text) = field.text().await {
                    let t = text.trim();
                    oneshot = t == "1" || t == "true";
                }
            }
            Some("title") => {
                if let Ok(text) = field.text().await {
                    let t: String = text.trim().chars().take(120).collect();
                    if !t.is_empty() {
                        title = Some(t);
                    }
                }
            }
            Some("password") => {
                if let Ok(text) = field.text().await
                    && !text.is_empty()
                {
                    password_hash = Some(hash_password(&text));
                }
            }
            Some("file") => {
                let mut orig_name = String::from("file");
                if let Some(fname) = field.file_name() {
                    let clean = std::path::Path::new(fname)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("file");
                    if !clean.is_empty() {
                        orig_name = clean.to_string();
                    }
                }
                let fallback_mime = field
                    .content_type()
                    .map(|ct| ct.to_string())
                    .unwrap_or_else(|| String::from("application/octet-stream"));

                let tmp = state.upload_dir.join(format!(".tmp-{}", gen_id(12)));
                let guard = TempGuard(Some(tmp.clone()));
                let mut file = match tokio::fs::File::create(&tmp).await {
                    Ok(f) => f,
                    Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
                };
                let mut size: u64 = 0;
                let mut last_disk_check = 0u64;
                while let Ok(Some(chunk)) = field.chunk().await {
                    size += chunk.len() as u64;
                    total_size += chunk.len() as u64;
                    if size - last_disk_check >= 8 * 1024 * 1024 {
                        last_disk_check = size;
                        if !has_free_disk(&state.upload_dir, 0) {
                            drop(file);
                            return StatusCode::INSUFFICIENT_STORAGE.into_response();
                        }
                    }
                    if file.write_all(&chunk).await.is_err() {
                        drop(file);
                        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
                    }
                }
                let _ = file.flush().await;
                pending.push(PendingFile {
                    guard,
                    orig_name,
                    size,
                    fallback_mime,
                });
            }
            _ => {}
        }
    }

    if pending.is_empty() {
        return StatusCode::BAD_REQUEST.into_response();
    }

    let now = now_ms();
    let entry = if pending.len() == 1 {
        let mut p = pending.pop().unwrap();
        let raw_name = if let Some(ref t) = title {
            let clean_t: String = t.chars().filter(|c| !c.is_control()).take(120).collect();
            if clean_t.is_empty() { p.orig_name } else { clean_t }
        } else {
            p.orig_name
        };
        let (orig_name, mime) = sanitize_and_detect_mime(&raw_name, &p.fallback_mime);
        if !is_text_mime(&mime) && p.size > MAX_FILE_SIZE {
            return StatusCode::PAYLOAD_TOO_LARGE.into_response();
        }
        let expires_at = if expire_never && is_text_mime(&mime) {
            None
        } else {
            let effective_expire = if expire_sec == 0 {
                DEFAULT_EXPIRE_SEC
            } else {
                expire_sec.min(MAX_EXPIRE_SEC)
            };
            Some(now + effective_expire * 1000)
        };

        let mut db = state.db.lock().unwrap();
        let mut id = gen_id(6);
        while db.iter().any(|e| e.id == id) {
            id = gen_id(6);
        }
        let dest = state.upload_dir.join(&id);
        let Some(tmp) = p.guard.0.as_ref() else {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        };
        if std::fs::rename(tmp, &dest).is_err() {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
        p.guard.0 = None;
        let final_name = if title.is_none()
            && let Some(ext) = orig_name.strip_prefix("paste.")
        {
            if ext.is_empty() {
                id.clone()
            } else {
                format!("{id}.{ext}")
            }
        } else {
            orig_name
        };
        let entry = Entry {
            id,
            orig_name: final_name,
            size: p.size,
            mime,
            oneshot,
            expires_at,
            created_at: now,
            sid,
            password_hash,
            files: Vec::new(),
        };
        db.insert(0, entry.clone());
        save_db(&state.db_path, &db);
        entry
    } else {
        if total_size > MAX_FILE_SIZE {
            return StatusCode::PAYLOAD_TOO_LARGE.into_response();
        }
        let mut prepared = Vec::with_capacity(pending.len());
        let mut used_names: Vec<String> = Vec::with_capacity(pending.len());
        for p in &pending {
            let (base_name, mime) = sanitize_and_detect_mime(&p.orig_name, &p.fallback_mime);
            if !is_text_mime(&mime) && p.size > MAX_FILE_SIZE {
                return StatusCode::PAYLOAD_TOO_LARGE.into_response();
            }
            let orig_name = if !used_names.contains(&base_name) {
                base_name
            } else {
                let path = std::path::Path::new(&base_name);
                let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(&base_name);
                let ext = path.extension().and_then(|s| s.to_str());
                let mut n = 2usize;
                loop {
                    let cand = match ext {
                        Some(e) => format!("{stem}-{n}.{e}"),
                        None => format!("{stem}-{n}"),
                    };
                    if !used_names.contains(&cand) {
                        break cand;
                    }
                    n += 1;
                }
            };
            used_names.push(orig_name.clone());
            prepared.push((orig_name, mime, p.size));
        }

        let all_text = prepared.iter().all(|(_, mime, _)| is_text_mime(mime));
        let expires_at = if expire_never && all_text {
            None
        } else {
            let effective_expire = if expire_sec == 0 {
                DEFAULT_EXPIRE_SEC
            } else {
                expire_sec.min(MAX_EXPIRE_SEC)
            };
            Some(now + effective_expire * 1000)
        };

        let mut db = state.db.lock().unwrap();
        let mut id = gen_id(6);
        while db.iter().any(|e| e.id == id) {
            id = gen_id(6);
        }
        let mut items = Vec::with_capacity(pending.len());
        for (idx, p) in pending.iter_mut().enumerate() {
            let mut item_id = gen_id(8);
            while db.iter().any(|e| e.id == item_id || e.files.iter().any(|f| f.id == item_id))
                || items.iter().any(|f: &BundleItem| f.id == item_id)
            {
                item_id = gen_id(8);
            }
            let dest = state.upload_dir.join(&item_id);
            let Some(tmp) = p.guard.0.as_ref() else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            if std::fs::rename(tmp, &dest).is_err() {
                for created in &items {
                    let _ = std::fs::remove_file(state.upload_dir.join(&created.id));
                }
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            }
            p.guard.0 = None;
            let (ref orig_name, ref mime, size) = prepared[idx];
            items.push(BundleItem {
                id: item_id,
                orig_name: orig_name.clone(),
                size,
                mime: mime.clone(),
            });
        }
        let bundle_name = title
            .as_deref()
            .map(|t| t.chars().filter(|c| !c.is_control()).take(120).collect::<String>())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| id.clone());
        let entry = Entry {
            id,
            orig_name: bundle_name,
            size: total_size,
            mime: String::from("application/x-bundle"),
            oneshot,
            expires_at,
            created_at: now,
            sid,
            password_hash,
            files: items,
        };
        db.insert(0, entry.clone());
        save_db(&state.db_path, &db);
        entry
    };

    let mut resp = if plain_url {
        let proto = headers
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("https");
        let host = headers
            .get(header::HOST)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("sh.kurumi.world");
        format!("{proto}://{host}/{}\n", entry.id).into_response()
    } else {
        Json(PublicEntry::from(&entry)).into_response()
    };

    if let Some(c) = set_cookie {
        resp.headers_mut().insert(header::SET_COOKIE, c);
    }
    resp
}

async fn upload_api(
    state: State<Arc<AppState>>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Response {
    handle_upload(state, headers, multipart, false).await
}

async fn upload_root(
    state: State<Arc<AppState>>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Response {
    handle_upload(state, headers, multipart, true).await
}

#[derive(Deserialize)]
struct UpdatePassword {
    password: Option<String>,
}

#[derive(Deserialize)]
struct UpdateContent {
    content: String,
    title: Option<String>,
    markdown: Option<bool>,
}

async fn update_file_content(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<UpdateContent>,
) -> Response {
    if !is_valid_id(&id) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if !has_free_disk(&state.upload_dir, body.content.len() as u64) {
        return StatusCode::INSUFFICIENT_STORAGE.into_response();
    }
    prune_expired(&state);
    let sid = extract_sid(&headers);
    let mut db = state.db.lock().unwrap();
    let Some(entry) = db.iter_mut().find(|e| e.id == id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if sid.as_deref() != Some(entry.sid.as_str()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if entry.oneshot {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let next_title = body
        .title
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(120).collect::<String>());
    if let Some(t) = next_title {
        entry.orig_name = t;
    } else {
        entry.orig_name = entry.id.clone();
    }
    let ext = std::path::Path::new(&entry.orig_name)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| s.chars().all(|c| c.is_ascii_alphanumeric()) && s.len() <= 12)
        .unwrap_or_default();
    if body.markdown == Some(true) {
        entry.mime = "text/markdown".to_string();
    } else if !ext.is_empty() {
        entry.mime = mime_guess::from_ext(&ext)
            .first()
            .map(|m| m.essence_str().to_string())
            .unwrap_or_else(|| "text/plain".to_string());
    } else {
        entry.mime = "text/plain".to_string();
    }
    entry.size = body.content.len() as u64;
    let dest = state.upload_dir.join(&entry.id);
    if std::fs::write(&dest, body.content.as_bytes()).is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let pub_entry = PublicEntry::from(&*entry);
    save_db(&state.db_path, &db);
    Json(pub_entry).into_response()
}

async fn update_file_password(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<UpdatePassword>,
) -> Response {
    if !is_valid_id(&id) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    prune_expired(&state);
    let sid = extract_sid(&headers);
    let mut db = state.db.lock().unwrap();
    let Some(entry) = db.iter_mut().find(|e| e.id == id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if sid.as_deref() != Some(entry.sid.as_str()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let pass = body.password.unwrap_or_default();
    entry.password_hash = if pass.is_empty() {
        None
    } else {
        Some(hash_password(&pass))
    };
    let pub_entry = PublicEntry::from(&*entry);
    save_db(&state.db_path, &db);
    Json(pub_entry).into_response()
}

async fn delete_file(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> StatusCode {
    if !is_valid_id(&id) {
        return StatusCode::BAD_REQUEST;
    }
    prune_expired(&state);
    let sid = extract_sid(&headers);
    let removed = {
        let mut db = state.db.lock().unwrap();
        let Some(idx) = db.iter().position(|e| e.id == id) else {
            return StatusCode::NOT_FOUND;
        };
        if sid.as_deref() != Some(db[idx].sid.as_str()) {
            return StatusCode::FORBIDDEN;
        }
        let entry = db.remove(idx);
        save_db(&state.db_path, &db);
        entry
    };
    let _ = tokio::fs::remove_file(state.upload_dir.join(&removed.id)).await;
    for f in &removed.files {
        let _ = tokio::fs::remove_file(state.upload_dir.join(&f.id)).await;
    }
    StatusCode::OK
}

#[derive(Deserialize)]
struct RawQuery {
    raw: Option<String>,
    p: Option<String>,
}

#[derive(Deserialize)]
struct UnlockForm {
    password: String,
}

fn render_unlock_page(id: &str, err: &str) -> String {
    let id_esc = html_escape(id);
    let err_html = if err.is_empty() {
        String::new()
    } else {
        format!(r#"<p class="sh-status">{}</p>"#, html_escape(err))
    };
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<meta name="color-scheme" content="light dark">
<title>locked</title>
<script src="/theme.js"></script>
<link rel="stylesheet" href="/style.css">
</head>
<body>
<main>
<div>
<nav class="nav" aria-label="site navigation">
<a href="/">sh</a> / <a href="https://kurumi.world">home</a>
</nav>
<p class="note">// this file is password protected</p>
<form method="post" action="/{id_esc}" autocomplete="off">
<div class="sh-actions">
<div class="gb-box" style="flex:1"><input type="password" name="password" class="sh-title" style="border-bottom:none" placeholder="password" aria-label="password" autofocus required></div>
<button type="submit" class="gb-btn">[unlock]</button>
</div>
{err_html}
</form>
</div>
<footer>
<hr>
last updated <span id="updated">2026-12-05</span> / sh.kurumi.world / <button type="button" id="theme-toggle" class="theme-toggle">[theme: auto]</button>
</footer>
</main>
</body>
</html>"#
    )
}

async fn unlock_file(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(form): Form<UnlockForm>,
) -> Response {
    unlock_file_inner(state, headers, id, form).await
}

async fn unlock_file_named(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path((id, _name)): Path<(String, String)>,
    Form(form): Form<UnlockForm>,
) -> Response {
    unlock_file_inner(state, headers, id, form).await
}

async fn unlock_file_inner(
    state: Arc<AppState>,
    headers: HeaderMap,
    id: String,
    form: UnlockForm,
) -> Response {
    if !is_valid_id(&id) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let ip = client_ip(&headers);
    if !check_rate_limit(&state, &format!("unlock:{ip}"), 10, 60_000) {
        return (StatusCode::TOO_MANY_REQUESTS, Html(render_unlock_page(&id, "too many attempts"))).into_response();
    }
    prune_expired(&state);
    let stored_hash = {
        let db = state.db.lock().unwrap();
        let Some(entry) = db.iter().find(|e| e.id == id) else {
            return (StatusCode::NOT_FOUND, "not found\n").into_response();
        };
        entry.password_hash.clone()
    };
    let Some(hash) = stored_hash else {
        return Redirect::to(&format!("/{id}")).into_response();
    };
    if !verify_password(&hash, &form.password) {
        return (StatusCode::UNAUTHORIZED, Html(render_unlock_page(&id, "wrong password"))).into_response();
    }
    let tok = unlock_token(&id, &hash);
    let is_https = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        == Some("https");
    let cookie = if is_https {
        format!("sh_pass_{id}={tok}; Path=/; Max-Age=600; HttpOnly; SameSite=Lax; Secure")
    } else {
        format!("sh_pass_{id}={tok}; Path=/; Max-Age=600; HttpOnly; SameSite=Lax")
    };
    let mut resp = Redirect::to(&format!("/{id}")).into_response();
    if let Ok(hv) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().insert(header::SET_COOKIE, hv);
    }
    resp
}

fn is_text_mime(mime: &str) -> bool {
    mime.starts_with("text/")
        || matches!(
            mime,
            "application/json"
                | "application/javascript"
                | "application/xml"
                | "application/toml"
                | "application/x-sh"
                | "application/x-yaml"
        )
}

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

fn format_bytes(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1048576 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else if n < 1073741824 {
        format!("{:.1} MB", n as f64 / 1048576.0)
    } else {
        format!("{:.2} GB", n as f64 / 1073741824.0)
    }
}

fn url_encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn render_markdown_view(id: &str, orig_name: &str, oneshot: bool, raw_path: &str, text: &str) -> String {
    let display_name = if orig_name.starts_with("paste.") {
        id
    } else {
        orig_name
    };
    let title = html_escape(display_name);
    let escaped = html_escape(text);
    let raw_link = if oneshot {
        String::new()
    } else {
        format!(r#"<a href="{raw_path}?raw=1">[raw]</a>"#)
    };
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<meta name="color-scheme" content="light dark">
<title>{title}</title>
<script src="/theme.js"></script>
<link rel="stylesheet" href="/style.css">
</head>
<body>
<main>
<div>
<nav class="nav" aria-label="site navigation">
<a href="/">sh</a> / <a href="https://kurumi.world">home</a>
</nav>
<div class="sh-view-head">
<span class="sh-view-title">{title}</span>
<span class="sh-view-actions">{raw_link}<button type="button" id="sh-vcopy" class="gb-btn">[copy]</button></span>
</div>
<article id="sh-md" class="sh-md"></article>
<textarea id="sh-raw-buf" hidden>{escaped}</textarea>
</div>
<footer>
<hr>
last updated <span id="updated">2026-12-05</span> / sh.kurumi.world / <button type="button" id="theme-toggle" class="theme-toggle">[theme: auto]</button>
</footer>
</main>
<script src="/vendor/marked.min.js" defer></script>
<script src="/vendor/purify.min.js" defer></script>
<script src="/vendor/highlight.min.js" defer></script>
<script>
document.addEventListener('DOMContentLoaded', function () {{
  var buf = document.getElementById('sh-raw-buf');
  var out = document.getElementById('sh-md');
  var copyBtn = document.getElementById('sh-vcopy');
  if (copyBtn && buf) {{
    copyBtn.addEventListener('click', function () {{
      if (!navigator.clipboard) return;
      navigator.clipboard.writeText(buf.value).then(function () {{
        copyBtn.textContent = '[copied]';
        setTimeout(function () {{ copyBtn.textContent = '[copy]'; }}, 1200);
      }});
    }});
  }}
  if (buf && out && window.marked && window.DOMPurify) {{
    var html = window.marked.parse(buf.value);
    out.innerHTML = window.DOMPurify.sanitize(html, {{
      ADD_TAGS: ['video', 'source'],
      ADD_ATTR: ['controls', 'src', 'type', 'muted', 'loop', 'playsinline']
    }});
    if (window.hljs) {{
      out.querySelectorAll('pre code').forEach(function (el) {{
        window.hljs.highlightElement(el);
      }});
    }}
  }} else if (buf && out) {{
    out.textContent = buf.value;
  }}
}});
</script>
</body>
</html>"#
    )
}

fn render_code_view(id: &str, orig_name: &str, oneshot: bool, raw_path: &str, text: &str) -> String {
    let display_name = if orig_name.starts_with("paste.") {
        id
    } else {
        orig_name
    };
    let title = html_escape(display_name);
    let escaped = html_escape(text);
    let lang = std::path::Path::new(orig_name)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| s.chars().all(|c| c.is_ascii_alphanumeric()) && s.len() <= 12)
        .unwrap_or_default();
    let raw_link = if oneshot {
        String::new()
    } else {
        format!(r#"<a href="{raw_path}?raw=1">[raw]</a>"#)
    };
    let lang_json = serde_json::to_string(&lang).unwrap_or_else(|_| "\"\"".into());
    let mut lines_html = String::new();
    for (i, line) in text.split('\n').enumerate() {
        lines_html.push_str(&format!(
            r#"<div class="sh-line"><span class="sh-ln">{}</span><span class="sh-lc">{}</span></div>"#,
            i + 1,
            html_escape(line)
        ));
    }
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<meta name="color-scheme" content="light dark">
<title>{title}</title>
<script src="/theme.js"></script>
<link rel="stylesheet" href="/style.css">
</head>
<body>
<main>
<div>
<nav class="nav" aria-label="site navigation">
<a href="/">sh</a> / <a href="https://kurumi.world">home</a>
</nav>
<div class="sh-view-head">
<span class="sh-view-title">{title}</span>
<span class="sh-view-actions">{raw_link}<button type="button" id="sh-vcopy" class="gb-btn">[copy]</button></span>
</div>
<div class="sh-code-wrap"><pre id="sh-code" class="sh-code">{lines_html}</pre></div>
<textarea id="sh-raw-buf" hidden>{escaped}</textarea>
</div>
<footer>
<hr>
last updated <span id="updated">2026-12-05</span> / sh.kurumi.world / <button type="button" id="theme-toggle" class="theme-toggle">[theme: auto]</button>
</footer>
</main>
<script src="/vendor/highlight.min.js" defer></script>
<script>
document.addEventListener('DOMContentLoaded', function () {{
  var buf = document.getElementById('sh-raw-buf');
  var pre = document.getElementById('sh-code');
  var copyBtn = document.getElementById('sh-vcopy');
  if (copyBtn && buf) {{
    copyBtn.addEventListener('click', function () {{
      if (!navigator.clipboard) return;
      navigator.clipboard.writeText(buf.value).then(function () {{
        copyBtn.textContent = '[copied]';
        setTimeout(function () {{ copyBtn.textContent = '[copy]'; }}, 1200);
      }});
    }});
  }}
  if (window.hljs && buf && pre) {{
    var lang = {lang_json};
    if (lang && lang !== 'txt' && window.hljs.getLanguage(lang)) {{
      var res = window.hljs.highlight(buf.value, {{ language: lang }});
      var parts = res.value.split('\n');
      pre.innerHTML = parts.map(function (line, i) {{
        return '<div class="sh-line"><span class="sh-ln">' + (i + 1) + '</span><span class="sh-lc">' + line + '</span></div>';
      }}).join('');
    }}
  }}
}});
</script>
</body>
</html>"#
    )
}

fn render_bundle_view(entry: &Entry) -> String {
    let title = html_escape(&entry.orig_name);
    let mut list_html = String::new();
    for item in &entry.files {
        let encoded_name = url_encode_component(&item.orig_name);
        let href = format!("/{}/{}", entry.id, encoded_name);
        let name = html_escape(&item.orig_name);
        let size = format_bytes(item.size);
        let raw_html = if !entry.oneshot && is_text_mime(&item.mime) && item.size <= 2 * 1024 * 1024 {
            format!(r#" <a href="{href}?raw=1">[raw]</a>"#)
        } else {
            String::new()
        };
        list_html.push_str(&format!(
            r#"<li><a href="{href}">{name}</a> <span class="sh-meta">({size})</span>{raw_html}</li>"#
        ));
    }
    let meta = if entry.oneshot {
        format!(
            "{} files, {} (burn after reading)",
            entry.files.len(),
            format_bytes(entry.size)
        )
    } else {
        format!("{} files, {}", entry.files.len(), format_bytes(entry.size))
    };
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<meta name="color-scheme" content="light dark">
<title>{title}</title>
<script src="/theme.js"></script>
<link rel="stylesheet" href="/style.css">
</head>
<body>
<main>
<div>
<nav class="nav" aria-label="site navigation">
<a href="/">sh</a> / <a href="https://kurumi.world">home</a>
</nav>
<div class="sh-view-head">
<span class="sh-view-title">{title}</span>
<span class="sh-meta">{meta}</span>
</div>
<ul class="pages sh-files">{list_html}</ul>
</div>
<footer>
<hr>
last updated <span id="updated">2026-12-05</span> / sh.kurumi.world / <button type="button" id="theme-toggle" class="theme-toggle">[theme: auto]</button>
</footer>
</main>
</body>
</html>"#
    )
}

async fn get_file(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<RawQuery>,
    Path(id): Path<String>,
) -> Response {
    get_file_inner(state, headers, q, id, None).await
}

async fn get_file_named(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<RawQuery>,
    Path((id, name)): Path<(String, String)>,
) -> Response {
    get_file_inner(state, headers, q, id, Some(name)).await
}

async fn get_file_inner(
    state: Arc<AppState>,
    headers: HeaderMap,
    q: RawQuery,
    id: String,
    sub: Option<String>,
) -> Response {
    if !is_valid_id(&id) {
        return (StatusCode::NOT_FOUND, "not found\n").into_response();
    }
    prune_expired(&state);
    let accepts_html = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.contains("text/html"))
        .unwrap_or(false);

    let peek = {
        let db = state.db.lock().unwrap();
        let Some(e) = db.iter().find(|e| e.id == id) else {
            return (StatusCode::NOT_FOUND, "not found\n").into_response();
        };
        e.clone()
    };

    if let Some(ref hash) = peek.password_hash {
        let cookie_ok = get_cookie(&headers, &format!("sh_pass_{id}"))
            .map(|c| c == unlock_token(&id, hash))
            .unwrap_or(false);
        let header_ok = headers
            .get("x-password")
            .and_then(|v| v.to_str().ok())
            .map(|p| verify_password(hash, p))
            .unwrap_or(false);
        let query_ok = q
            .p
            .as_deref()
            .map(|p| verify_password(hash, p))
            .unwrap_or(false);

        if !(cookie_ok || header_ok || query_ok) {
            if accepts_html {
                return (StatusCode::UNAUTHORIZED, Html(render_unlock_page(&id, ""))).into_response();
            }
            return (StatusCode::UNAUTHORIZED, "password required\n").into_response();
        }
    }

    if !peek.files.is_empty() {
        let Some(sub_id) = sub else {
            if accepts_html {
                let mut resp = Html(render_bundle_view(&peek)).into_response();
                resp.headers_mut()
                    .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
                return resp;
            }
            let proto = headers
                .get("x-forwarded-proto")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("https");
            let host = headers
                .get(header::HOST)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("sh.kurumi.world");
            let mut out = String::new();
            for item in &peek.files {
                out.push_str(&format!(
                    "{proto}://{host}/{}/{}\n",
                    peek.id,
                    url_encode_component(&item.orig_name)
                ));
            }
            return out.into_response();
        };

        let (item, oneshot) = {
            let mut db = state.db.lock().unwrap();
            let Some(idx) = db.iter().position(|e| e.id == id) else {
                return (StatusCode::NOT_FOUND, "not found\n").into_response();
            };
            let Some(fidx) = db[idx]
                .files
                .iter()
                .position(|f| f.orig_name == sub_id || f.id == sub_id)
            else {
                return (StatusCode::NOT_FOUND, "not found\n").into_response();
            };
            let oneshot = db[idx].oneshot;
            let item = if oneshot {
                let f = db[idx].files.remove(fidx);
                db[idx].size = db[idx].files.iter().map(|x| x.size).sum();
                if db[idx].files.is_empty() {
                    db.remove(idx);
                }
                save_db(&state.db_path, &db);
                f
            } else {
                db[idx].files[fidx].clone()
            };
            (item, oneshot)
        };

        let path = state.upload_dir.join(&item.id);
        let raw_path = format!("/{}/{}", peek.id, url_encode_component(&item.orig_name));
        return serve_file_response(
            &path,
            &peek.id,
            &item.orig_name,
            item.size,
            &item.mime,
            oneshot,
            &raw_path,
            accepts_html,
            q.raw.as_deref() == Some("1"),
        )
        .await;
    }

    let entry = {
        let mut db = state.db.lock().unwrap();
        let Some(idx) = db.iter().position(|e| e.id == id) else {
            return (StatusCode::NOT_FOUND, "not found\n").into_response();
        };
        if db[idx].oneshot {
            let e = db.remove(idx);
            save_db(&state.db_path, &db);
            e
        } else {
            db[idx].clone()
        }
    };

    let path = state.upload_dir.join(&entry.id);
    let raw_path = format!("/{}", entry.id);
    serve_file_response(
        &path,
        &entry.id,
        &entry.orig_name,
        entry.size,
        &entry.mime,
        entry.oneshot,
        &raw_path,
        accepts_html,
        q.raw.as_deref() == Some("1"),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn serve_file_response(
    path: &PathBuf,
    id: &str,
    orig_name: &str,
    size: u64,
    mime: &str,
    oneshot: bool,
    raw_path: &str,
    accepts_html: bool,
    wants_raw: bool,
) -> Response {
    if !wants_raw
        && accepts_html
        && is_text_mime(mime)
        && size <= 2 * 1024 * 1024
        && let Ok(bytes) = tokio::fs::read(path).await
    {
        if oneshot {
            let _ = tokio::fs::remove_file(path).await;
        }
        if let Ok(text) = String::from_utf8(bytes) {
            let html = if mime == "text/markdown" {
                render_markdown_view(id, orig_name, oneshot, raw_path, &text)
            } else {
                render_code_view(id, orig_name, oneshot, raw_path, &text)
            };
            let mut resp = Html(html).into_response();
            resp.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
            return resp;
        }
    }

    let file = match tokio::fs::File::open(path).await {
        Ok(f) => f,
        Err(_) => return (StatusCode::NOT_FOUND, "not found\n").into_response(),
    };

    if oneshot {
        let _ = tokio::fs::remove_file(path).await;
    }

    let stream = ReaderStream::new(file);
    let mut resp = Response::new(Body::from_stream(stream));
    let ct_str = if (mime.starts_with("text/")
        || mime == "application/json"
        || mime == "application/javascript")
        && !mime.to_ascii_lowercase().contains("charset=")
    {
        format!("{mime}; charset=utf-8")
    } else {
        mime.to_string()
    };
    if let Ok(ct) = HeaderValue::from_str(&ct_str) {
        resp.headers_mut().insert(header::CONTENT_TYPE, ct);
    }
    if let Ok(cl) = HeaderValue::from_str(&size.to_string()) {
        resp.headers_mut().insert(header::CONTENT_LENGTH, cl);
    }
    let is_inline = is_text_mime(mime)
        || mime.starts_with("image/")
        || mime.starts_with("video/")
        || mime.starts_with("audio/")
        || mime == "application/pdf";
    let safe_name: String = orig_name
        .chars()
        .filter(|c| !c.is_control() && *c != '"' && *c != '\\')
        .collect();
    let cd_type = if is_inline { "inline" } else { "attachment" };
    let cd = format!(r#"{cd_type}; filename="{safe_name}""#);
    if let Ok(hv) = HeaderValue::from_str(&cd) {
        resp.headers_mut().insert(header::CONTENT_DISPOSITION, hv);
    }
    resp.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    let lower = mime.to_ascii_lowercase();
    if lower.contains("html") || lower.contains("svg") || lower.contains("xml") || lower.contains("javascript") {
        resp.headers_mut().insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("sandbox; script-src 'none'; object-src 'none'"),
        );
    }
    let cc = if oneshot {
        "no-store"
    } else {
        "no-cache"
    };
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(cc));
    resp
}

#[tokio::main]
async fn main() {
    let data_dir = PathBuf::from(std::env::var("DATA_DIR").unwrap_or_else(|_| "/data".into()));
    let upload_dir = data_dir.join("uploads");
    let db_path = data_dir.join("db.json");
    let users_path = data_dir.join("users.json");
    std::fs::create_dir_all(&upload_dir).expect("create upload dir");

    let initial: Vec<Entry> = std::fs::read(&db_path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let initial_users: Vec<User> = std::fs::read(&users_path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();

    let state = Arc::new(AppState {
        upload_dir: upload_dir.clone(),
        db_path,
        users_path,
        db: Mutex::new(initial),
        users: Mutex::new(initial_users),
        rate_limits: Mutex::new(HashMap::new()),
    });

    prune_expired(&state);
    if let Ok(entries) = std::fs::read_dir(&upload_dir) {
        let db = state.db.lock().unwrap();
        for item in entries.flatten() {
            if let Some(name) = item.file_name().to_str()
                && !db
                    .iter()
                    .any(|e| e.id == name || e.files.iter().any(|f| f.id == name))
            {
                let _ = std::fs::remove_file(item.path());
            }
        }
    }

    let bg = Arc::clone(&state);
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        loop {
            interval.tick().await;
            prune_expired(&bg);
        }
    });

    let app = Router::new()
        .route("/", post(upload_root))
        .route("/api/me", get(get_me))
        .route("/api/register", post(register_user))
        .route("/api/login", post(login_user))
        .route("/api/logout", post(logout_user))
        .route("/api/files", get(list_files))
        .route("/api/upload", post(upload_api))
        .route(
            "/api/files/{id}",
            delete(delete_file).patch(update_file_password).put(update_file_content),
        )
        .route("/{id}", get(get_file).post(unlock_file))
        .route("/{id}/{name}", get(get_file_named).post(unlock_file_named))
        .layer(DefaultBodyLimit::disable())
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:8000").await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
