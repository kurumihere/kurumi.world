use crate::auth::{ensure_sid, hash_password};
use crate::limits::{GIB, UploadPermit, check_rate_limit, client_ip};
use crate::storage::{
    AppState, BundleItem, Entry, PublicEntry, gen_id, is_text_mime, now_ms, prune_expired,
    save_json,
};
use axum::Json;
use axum::extract::multipart::Field;
use axum::extract::{Multipart, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tokio::time::{Duration, timeout};

const MAX_FILE_SIZE: u64 = 10 * GIB;
const MAX_FILES: usize = 64;
const BLOCK: usize = 1024 * 1024;
const IDLE: Duration = Duration::from_secs(60);
// Allow for multipart headers and metadata in addition to the file payload.
pub(crate) const MAX_REQUEST: usize = MAX_FILE_SIZE as usize + BLOCK;

fn check_size(count: usize, total: u64) -> Result<(), StatusCode> {
    let limit = if count == 1 { MAX_FILE_SIZE } else { GIB };
    if count > MAX_FILES || total > limit {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    Ok(())
}

async fn read_option(mut field: Field<'_>) -> Result<String, StatusCode> {
    let mut data = Vec::new();
    while let Some(chunk) = field.chunk().await.map_err(|err| err.status())? {
        if data.len() + chunk.len() > 4096 {
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
        data.extend_from_slice(&chunk);
    }
    String::from_utf8(data).map_err(|_| StatusCode::BAD_REQUEST)
}

async fn write_block(
    file: &mut tokio::fs::File,
    permit: &mut UploadPermit<'_>,
    block: &[u8],
) -> Result<(), StatusCode> {
    permit.reserve(block.len() as u64)?;
    file.write_all(block)
        .await
        .map_err(|_| StatusCode::INSUFFICIENT_STORAGE)?;
    file.flush()
        .await
        .map_err(|_| StatusCode::INSUFFICIENT_STORAGE)
}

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

async fn read_upload(
    state: &AppState,
    mut multipart: Multipart,
    permit: &mut UploadPermit<'_>,
) -> Result<Upload, StatusCode> {
    let mut upload = Upload::default();

    let mut options = HashSet::new();
    let mut block = Vec::with_capacity(BLOCK);
    while let Some(mut field) = timeout(IDLE, multipart.next_field())
        .await
        .map_err(|_| StatusCode::REQUEST_TIMEOUT)?
        .map_err(|err| err.status())?
    {
        let name = field.name().ok_or(StatusCode::BAD_REQUEST)?.to_owned();
        if name == "file" {
            let count = upload.pending.len() + 1;
            check_size(count, upload.total_size)?;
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
            while let Some(chunk) = timeout(IDLE, field.chunk())
                .await
                .map_err(|_| StatusCode::REQUEST_TIMEOUT)?
                .map_err(|err| err.status())?
            {
                size += chunk.len() as u64;
                upload.total_size += chunk.len() as u64;
                check_size(count, upload.total_size)?;
                let mut rest = &chunk[..];
                while !rest.is_empty() {
                    let n = rest.len().min(BLOCK - block.len());
                    block.extend_from_slice(&rest[..n]);
                    rest = &rest[n..];
                    if block.len() == BLOCK {
                        write_block(&mut file, permit, &block).await?;
                        block.clear();
                    }
                }
            }
            if !block.is_empty() {
                write_block(&mut file, permit, &block).await?;
                block.clear();
            }
            upload.pending.push(PendingFile {
                guard,
                orig_name,
                size,
                fallback_mime,
            });
            continue;
        }
        if !options.insert(name.clone()) {
            return Err(StatusCode::BAD_REQUEST);
        }
        let text = timeout(IDLE, read_option(field))
            .await
            .map_err(|_| StatusCode::REQUEST_TIMEOUT)??;
        match name.as_str() {
            "expire" => {
                upload.expire_never = text.trim() == "never";
                upload.expire_sec = text.trim().parse().unwrap_or(0);
            }
            "oneshot" => upload.oneshot = matches!(text.trim(), "1" | "true"),
            "title" => upload.title = clean_title(text.trim()),
            "password" => {
                if !text.is_empty() {
                    upload.password_hash = Some(hash_password(&text));
                }
            }
            _ => return Err(StatusCode::BAD_REQUEST),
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
    let ip = client_ip(&headers);
    if !check_rate_limit(&state, &format!("up:{ip}"), 20, 60_000) {
        return (StatusCode::TOO_MANY_REQUESTS, "rate limit exceeded\n").into_response();
    }
    let mut permit = match UploadPermit::acquire(&state, ip) {
        Ok(permit) => permit,
        Err(status) => return status.into_response(),
    };
    prune_expired(&state);
    if state.available_space().unwrap_or(0) == 0 {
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
    } = match read_upload(&state, multipart, &mut permit).await {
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

#[test]
fn size_limits_include_every_part() {
    assert_eq!(check_size(1, 10 * GIB), Ok(()));
    assert_eq!(
        check_size(1, 10 * GIB + 1),
        Err(StatusCode::PAYLOAD_TOO_LARGE)
    );
    assert_eq!(check_size(2, GIB), Ok(()));
    assert_eq!(check_size(2, GIB + 1), Err(StatusCode::PAYLOAD_TOO_LARGE));
    assert_eq!(check_size(64, GIB), Ok(()));
    assert_eq!(check_size(65, 0), Err(StatusCode::PAYLOAD_TOO_LARGE));
}
