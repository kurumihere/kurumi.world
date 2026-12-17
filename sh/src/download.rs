use crate::auth::{get_cookie, unlock_token, verify_password};
use crate::limits::{check_rate_limit, client_ip};
use crate::storage::{AppState, is_text_mime, is_valid_id, prune_expired, save_json};
use crate::views::{
    render_bundle_view, render_code_view, render_markdown_view, render_unlock_page,
    url_encode_component,
};
use axum::Form;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::Arc;
use tokio_util::io::ReaderStream;

#[derive(Deserialize)]
pub(crate) struct RawQuery {
    raw: Option<String>,
    p: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct UnlockForm {
    password: String,
}

pub(crate) async fn unlock_file(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(form): Form<UnlockForm>,
) -> Response {
    unlock_file_inner(state, headers, id, form).await
}

pub(crate) async fn unlock_file_named(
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
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Html(render_unlock_page(&id, "too many attempts")),
        )
            .into_response();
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
        return (
            StatusCode::UNAUTHORIZED,
            Html(render_unlock_page(&id, "wrong password")),
        )
            .into_response();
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

pub(crate) async fn get_file(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<RawQuery>,
    Path(id): Path<String>,
) -> Response {
    get_file_inner(state, headers, q, id, None).await
}

pub(crate) async fn get_file_named(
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
        let query_ok =
            q.p.as_deref()
                .map(|p| verify_password(hash, p))
                .unwrap_or(false);

        if !(cookie_ok || header_ok || query_ok) {
            if accepts_html {
                return (StatusCode::UNAUTHORIZED, Html(render_unlock_page(&id, "")))
                    .into_response();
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
                let previous = db[idx].clone();
                let f = db[idx].files.remove(fidx);
                db[idx].size = db[idx].files.iter().map(|x| x.size).sum();
                if db[idx].files.is_empty() {
                    db.remove(idx);
                }
                if save_json(&state.db_path, &db).is_err() {
                    if previous.files.len() == 1 {
                        db.insert(idx, previous);
                    } else {
                        db[idx] = previous;
                    }
                    return StatusCode::INTERNAL_SERVER_ERROR.into_response();
                }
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
            if save_json(&state.db_path, &db).is_err() {
                db.insert(idx, e);
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            }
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
        && let Ok(text) = String::from_utf8(bytes)
    {
        if oneshot {
            let _ = tokio::fs::remove_file(path).await;
        }
        let html = if mime == "text/markdown" {
            render_markdown_view(id, orig_name, oneshot, raw_path, &text)
        } else {
            render_code_view(id, orig_name, oneshot, raw_path, &text)
        };
        let mut resp = Html(html).into_response();
        resp.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static(if oneshot { "no-store" } else { "no-cache" }),
        );
        return resp;
    }

    let file = match tokio::fs::File::open(path).await {
        Ok(f) => f,
        Err(_) => return (StatusCode::NOT_FOUND, "not found\n").into_response(),
    };

    if oneshot {
        let _ = tokio::fs::remove_file(path).await;
    }

    let stream = ReaderStream::with_capacity(file, 256 * 1024);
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
    if lower.contains("html")
        || lower.contains("svg")
        || lower.contains("xml")
        || lower.contains("javascript")
    {
        resp.headers_mut().insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("sandbox; script-src 'none'; object-src 'none'"),
        );
    }
    let cc = if oneshot { "no-store" } else { "no-cache" };
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(cc));
    resp
}
