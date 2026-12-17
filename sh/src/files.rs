use crate::auth::{ensure_sid, extract_sid, hash_password};
use crate::storage::{AppState, PublicEntry, is_valid_id, prune_expired, save_json};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use std::sync::Arc;

pub(crate) async fn space(State(state): State<Arc<AppState>>) -> Response {
    match state.available_space() {
        Some(available) => (
            [(header::CACHE_CONTROL, "no-store")],
            Json(serde_json::json!({ "available": available })),
        )
            .into_response(),
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

pub(crate) async fn list_files(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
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

#[derive(Deserialize)]
pub(crate) struct UpdatePassword {
    password: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct UpdateContent {
    content: String,
    title: Option<String>,
    markdown: Option<bool>,
}

pub(crate) async fn update_file_content(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<UpdateContent>,
) -> Response {
    if !is_valid_id(&id) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    prune_expired(&state);
    let sid = extract_sid(&headers);
    let mut db = state.db.lock().unwrap();
    let Some(idx) = db.iter().position(|e| e.id == id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let entry = &mut db[idx];
    if sid.as_deref() != Some(entry.sid.as_str()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if entry.oneshot || !entry.files.is_empty() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let mut permit =
        match crate::limits::UploadPermit::acquire(&state, crate::limits::client_ip(&headers)) {
            Ok(permit) => permit,
            Err(status) => return status.into_response(),
        };
    if let Err(status) = permit.reserve(body.content.len() as u64) {
        return status.into_response();
    }
    let previous = entry.clone();
    let dest = state.upload_dir.join(&entry.id);
    let temp = state.upload_dir.join(format!(".tmp-edit-{}", entry.id));
    if std::fs::write(&temp, body.content.as_bytes()).is_err() {
        let _ = std::fs::remove_file(&temp);
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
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
    let pub_entry = PublicEntry::from(&*entry);
    if save_json(&state.db_path, &db).is_err() {
        db[idx] = previous;
        let _ = std::fs::remove_file(temp);
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    if std::fs::rename(&temp, dest).is_err() {
        db[idx] = previous;
        if let Err(err) = save_json(&state.db_path, &db) {
            eprintln!("cannot restore metadata for {id}: {err}");
        }
        let _ = std::fs::remove_file(temp);
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    Json(pub_entry).into_response()
}

pub(crate) async fn update_file_password(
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
    let Some(idx) = db.iter().position(|e| e.id == id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let entry = &mut db[idx];
    if sid.as_deref() != Some(entry.sid.as_str()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let pass = body.password.unwrap_or_default();
    let previous = entry.password_hash.take();
    entry.password_hash = if pass.is_empty() {
        None
    } else {
        Some(hash_password(&pass))
    };
    let pub_entry = PublicEntry::from(&*entry);
    if save_json(&state.db_path, &db).is_err() {
        db[idx].password_hash = previous;
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    Json(pub_entry).into_response()
}

pub(crate) async fn delete_file(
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
        if save_json(&state.db_path, &db).is_err() {
            db.insert(idx, entry);
            return StatusCode::INTERNAL_SERVER_ERROR;
        }
        entry
    };
    let _ = tokio::fs::remove_file(state.upload_dir.join(&removed.id)).await;
    for f in &removed.files {
        let _ = tokio::fs::remove_file(state.upload_dir.join(&f.id)).await;
    }
    StatusCode::OK
}
