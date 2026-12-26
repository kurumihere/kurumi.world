mod auth;
mod download;
mod files;
mod limits;
mod storage;
mod upload;
mod views;

use crate::auth::{get_me, login_user, logout_user, register_user};
use crate::download::{get_file, get_file_named, unlock_file, unlock_file_named};
use crate::files::{delete_file, list_files, update_file_content, update_file_password};
use crate::storage::{AppState, prune_expired};
use crate::upload::{upload_api, upload_root};
use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::routing::{delete, get, post};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[tokio::main]
async fn main() {
    eprintln!(
        "Build revision {}",
        option_env!("BUILD_REVISION").unwrap_or("local")
    );
    let data_dir = PathBuf::from(std::env::var("DATA_DIR").unwrap_or_else(|_| "/data".into()));
    let state = Arc::new(AppState::open(&data_dir));

    let bg = Arc::clone(&state);
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        loop {
            interval.tick().await;
            prune_expired(&bg);
        }
    });

    let listener = tokio::net::TcpListener::bind("0.0.0.0:8000").await.unwrap();
    axum::serve(listener, router(state)).await.unwrap();
}

fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route(
            "/",
            post(upload_root).layer(DefaultBodyLimit::max(upload::MAX_REQUEST)),
        )
        .route("/api/me", get(get_me))
        .route("/api/register", post(register_user))
        .route("/api/login", post(login_user))
        .route("/api/logout", post(logout_user))
        .route("/api/space", get(files::space))
        .route("/api/files", get(list_files))
        .route(
            "/api/upload",
            post(upload_api).layer(DefaultBodyLimit::max(upload::MAX_REQUEST)),
        )
        .route(
            "/api/files/{id}",
            delete(delete_file)
                .patch(update_file_password)
                .put(update_file_content),
        )
        .route("/{id}", get(get_file).post(unlock_file))
        .route("/{id}/{name}", get(get_file_named).post(unlock_file_named))
        .with_state(state)
}

#[cfg(test)]
mod tests;
