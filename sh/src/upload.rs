use crate::auth::{ensure_sid, hash_password};
use crate::limits::{check_rate_limit, client_ip};
use crate::storage::{
    AppState, BundleItem, Entry, PublicEntry, gen_id, has_free_disk, is_text_mime, now_ms,
    prune_expired, save_json,
};
use axum::Json;
use axum::extract::{Multipart, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::AsyncWriteExt;

const MAX_FILE_SIZE: u64 = 1024 * 1024 * 1024;

const DEFAULT_EXPIRE_SEC: u64 = 600;
const MAX_EXPIRE_SEC: u64 = 30 * 86400;

struct TempGuard(Option<PathBuf>);

impl Drop for TempGuard {
    fn drop(&mut self) {
        if let Some(ref p) = self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

struct PendingFile {
    guard: TempGuard,
    orig_name: String,
    size: u64,
    fallback_mime: String,
}

fn sanitize_and_detect_mime(raw_name: &str, fallback_mime: &str) -> (String, String) {
    let orig_name = clean_title(raw_name).unwrap_or_else(|| "file".to_owned());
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

fn clean_title(raw: &str) -> Option<String> {
    let name: String = raw.chars().filter(|c| !c.is_control()).take(120).collect();
    (!name.is_empty()).then_some(name)
}

fn unique_name(base: String, used: &mut HashSet<String>) -> String {
    if used.insert(base.clone()) {
        return base;
    }
    let path = std::path::Path::new(&base);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(&base);
    let ext = path.extension().and_then(|s| s.to_str());
    let mut n = 2usize;
    loop {
        let candidate = match ext {
            Some(ext) => format!("{stem}-{n}.{ext}"),
            None => format!("{stem}-{n}"),
        };
        if used.insert(candidate.clone()) {
            return candidate;
        }
        n += 1;
    }
}

#[derive(Default)]
struct Upload {
    expire_sec: u64,
    expire_never: bool,
    oneshot: bool,
    password_hash: Option<String>,
    title: Option<String>,
    pending: Vec<PendingFile>,
    total_size: u64,
}

async fn read_upload(state: &AppState, mut multipart: Multipart) -> Result<Upload, StatusCode> {
    let mut upload = Upload::default();

    while let Some(mut field) = multipart.next_field().await.map_err(|err| err.status())? {
        match field.name() {
            Some("expire") => {
                let text = field.text().await.map_err(|err| err.status())?;
                let t = text.trim();
                if t == "never" {
                    upload.expire_never = true;
                } else {
                    upload.expire_sec = t.parse::<u64>().unwrap_or(0);
                }
            }
            Some("oneshot") => {
                let text = field.text().await.map_err(|err| err.status())?;
                let t = text.trim();
                upload.oneshot = t == "1" || t == "true";
            }
            Some("title") => {
                let text = field.text().await.map_err(|err| err.status())?;
                let t: String = text.trim().chars().take(120).collect();
                if !t.is_empty() {
                    upload.title = Some(t);
                }
            }
            Some("password") => {
                let text = field.text().await.map_err(|err| err.status())?;
                if !text.is_empty() {
                    upload.password_hash = Some(hash_password(&text));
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
                let mut file = tokio::fs::File::create_new(&tmp)
                    .await
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                let guard = TempGuard(Some(tmp));
                let mut size: u64 = 0;
                let mut last_disk_check = 0u64;
                while let Some(chunk) = field.chunk().await.map_err(|err| err.status())? {
                    size += chunk.len() as u64;
                    upload.total_size += chunk.len() as u64;
                    if size - last_disk_check >= 8 * 1024 * 1024 {
                        last_disk_check = size;
                        if !has_free_disk(&state.upload_dir, 0) {
                            return Err(StatusCode::INSUFFICIENT_STORAGE);
                        }
                    }
                    file.write_all(&chunk)
                        .await
                        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                }
                file.flush()
                    .await
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                upload.pending.push(PendingFile {
                    guard,
                    orig_name,
                    size,
                    fallback_mime,
                });
            }
            _ => {}
        }
    }

    Ok(upload)
}

async fn handle_upload(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    multipart: Multipart,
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

    let Upload {
        expire_sec,
        expire_never,
        oneshot,
        password_hash,
        title,
        mut pending,
        total_size,
    } = match read_upload(&state, multipart).await {
        Ok(upload) => upload,
        Err(status) => return status.into_response(),
    };

    if pending.is_empty() {
        return StatusCode::BAD_REQUEST.into_response();
    }

    let bundle = pending.len() > 1;
    let mut names = HashSet::new();
    let mut items = Vec::with_capacity(pending.len());
    for file in &pending {
        let raw_name = if bundle {
            &file.orig_name
        } else {
            title
                .as_deref()
                .filter(|t| clean_title(t).is_some())
                .unwrap_or(&file.orig_name)
        };
        let (name, mime) = sanitize_and_detect_mime(raw_name, &file.fallback_mime);
        if total_size > MAX_FILE_SIZE && (bundle || !is_text_mime(&mime)) {
            return StatusCode::PAYLOAD_TOO_LARGE.into_response();
        }
        items.push(BundleItem {
            id: String::new(),
            orig_name: unique_name(name, &mut names),
            mime,
            size: file.size,
        });
    }

    let now = now_ms();
    let expires_at = if expire_never && items.iter().all(|item| is_text_mime(&item.mime)) {
        None
    } else {
        let seconds = if expire_sec == 0 {
            DEFAULT_EXPIRE_SEC
        } else {
            expire_sec.min(MAX_EXPIRE_SEC)
        };
        Some(now + seconds * 1000)
    };
    let mut db = state.db.lock().unwrap();
    let mut id = gen_id(6);
    while state.upload_dir.join(&id).exists()
        || db
            .iter()
            .any(|e| e.id == id || e.files.iter().any(|f| f.id == id))
    {
        id = gen_id(6);
    }
    for (file, item) in pending.iter_mut().zip(&mut items) {
        item.id = if bundle {
            let mut item_id = gen_id(8);
            while state.upload_dir.join(&item_id).exists()
                || db
                    .iter()
                    .any(|e| e.id == item_id || e.files.iter().any(|f| f.id == item_id))
            {
                item_id = gen_id(8);
            }
            item_id
        } else {
            id.clone()
        };
        let dest = state.upload_dir.join(&item.id);
        let tmp = file.guard.0.as_ref().expect("pending upload has a path");
        if std::fs::rename(tmp, &dest).is_err() {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
        // Keep ownership of the final path until its metadata has been saved.
        file.guard.0 = Some(dest);
    }
    let (orig_name, mime) = if bundle {
        (
            title
                .as_deref()
                .and_then(clean_title)
                .unwrap_or_else(|| id.clone()),
            "application/x-bundle".to_owned(),
        )
    } else {
        let item = items.pop().expect("single upload");
        let name = match item.orig_name.strip_prefix("paste.") {
            Some("") if title.is_none() => id.clone(),
            Some(ext) if title.is_none() => format!("{id}.{ext}"),
            _ => item.orig_name,
        };
        (name, item.mime)
    };
    let entry = Entry {
        id,
        orig_name,
        mime,
        size: total_size,
        oneshot,
        expires_at,
        created_at: now,
        sid,
        password_hash,
        files: items,
    };
    db.insert(0, entry.clone());
    if save_json(&state.db_path, &db).is_err() {
        db.remove(0);
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    for file in &mut pending {
        file.guard.0 = None;
    }
    drop(db);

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

pub(crate) async fn upload_api(
    state: State<Arc<AppState>>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Response {
    handle_upload(state, headers, multipart, false).await
}

pub(crate) async fn upload_root(
    state: State<Arc<AppState>>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Response {
    handle_upload(state, headers, multipart, true).await
}
