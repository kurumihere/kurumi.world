use super::{
    router,
    storage::{AppState, gen_id},
};
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use std::{fs, path::PathBuf, sync::Arc};
use tower::ServiceExt;

struct DataDir(PathBuf);

impl DataDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("sh-test-{}", gen_id(16)));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for DataDir {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

const FILE_PART: &str = "--part\r\nContent-Disposition: form-data; name=\"file\"; filename=\"note.txt\"\r\n\r\nnote\r\n";

fn upload(body: String) -> Request<Body> {
    Request::post("/api/upload")
        .header("content-type", "multipart/form-data; boundary=part")
        .body(Body::from(body))
        .unwrap()
}

#[tokio::test]
async fn incomplete_bundle_discards_all_parts() {
    let dir = DataDir::new();
    let state = Arc::new(AppState::open(&dir.0));
    let response = router(state.clone())
        .oneshot(upload(format!("{FILE_PART}{FILE_PART}")))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(state.db.lock().unwrap().is_empty());
    assert_eq!(fs::read_dir(&state.upload_dir).unwrap().count(), 0);
}

#[tokio::test]
async fn failed_index_write_discards_bundle() {
    let dir = DataDir::new();
    let state = Arc::new(AppState::open(&dir.0));
    fs::create_dir(dir.0.join("db.json.tmp")).unwrap();
    let response = router(state.clone())
        .oneshot(upload(format!("{FILE_PART}{FILE_PART}--part--\r\n")))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(state.db.lock().unwrap().is_empty());
    assert_eq!(fs::read_dir(&state.upload_dir).unwrap().count(), 0);
}

#[test]
fn damaged_or_missing_index_preserves_uploads() {
    let dir = DataDir::new();
    let uploads = dir.0.join("uploads");
    fs::create_dir(&uploads).unwrap();
    fs::write(uploads.join("old"), "original data").unwrap();
    for index in [None, Some("{")] {
        if let Some(data) = index {
            fs::write(dir.0.join("db.json"), data).unwrap();
        }
        assert!(std::panic::catch_unwind(|| AppState::open(&dir.0)).is_err());
        assert_eq!(
            fs::read_to_string(uploads.join("old")).unwrap(),
            "original data"
        );
    }
}

#[tokio::test]
async fn legacy_oneshot_with_non_utf8_text_is_delivered_once() {
    let dir = DataDir::new();
    fs::create_dir(dir.0.join("uploads")).unwrap();
    fs::write(dir.0.join("uploads/old"), [255]).unwrap();
    fs::write(dir.0.join("db.json"), r#"[{"id":"old","orig_name":"old.txt","size":1,"mime":"text/plain","oneshot":true,"expires_at":null,"created_at":1}]"#).unwrap();
    let app = router(Arc::new(AppState::open(&dir.0)));
    let request = || {
        Request::get("/old")
            .header("accept", "text/html")
            .body(Body::empty())
            .unwrap()
    };
    let first = app.clone().oneshot(request()).await.unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(
        to_bytes(first.into_body(), 1).await.unwrap().as_ref(),
        &[255]
    );
    assert_eq!(
        app.oneshot(request()).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn oneshot_bundle_survives_restart_and_failed_index_write() {
    let dir = DataDir::new();
    let open = || router(Arc::new(AppState::open(&dir.0)));
    let body = format!(
        "--part\r\nContent-Disposition: form-data; name=\"oneshot\"\r\n\r\n1\r\n{FILE_PART}{FILE_PART}--part--\r\n"
    );
    let response = open().oneshot(upload(body)).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let entry: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
    let id = entry["id"].as_str().unwrap();
    let get = |name: &str| {
        Request::get(format!("/{id}/{name}"))
            .body(Body::empty())
            .unwrap()
    };
    let app = open();
    let tmp = dir.0.join("db.json.tmp");
    fs::create_dir(&tmp).unwrap();
    let failed = app.clone().oneshot(get("note.txt")).await.unwrap();
    assert_eq!(failed.status(), StatusCode::INTERNAL_SERVER_ERROR);
    fs::remove_dir(tmp).unwrap();

    let first = app.oneshot(get("note.txt")).await.unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(
        to_bytes(first.into_body(), 4).await.unwrap().as_ref(),
        b"note"
    );
    let app = open();
    let repeated = app.clone().oneshot(get("note.txt")).await.unwrap();
    assert_eq!(repeated.status(), StatusCode::NOT_FOUND);
    let second = app.oneshot(get("note-2.txt")).await.unwrap();
    assert_eq!(second.status(), StatusCode::OK);
    assert_eq!(
        to_bytes(second.into_body(), 4).await.unwrap().as_ref(),
        b"note"
    );
    assert_eq!(fs::read_dir(dir.0.join("uploads")).unwrap().count(), 0);
    assert!(AppState::open(&dir.0).db.lock().unwrap().is_empty());
}

#[test]
fn storage_reserve_and_upload_slots() {
    use crate::limits::{GIB, UploadPermit};
    use crate::storage::usable_bytes;
    assert_eq!(usable_bytes(GIB, 8 * GIB), 0);
    assert_eq!(usable_bytes(4 * GIB, 8 * GIB), 2 * GIB);
    assert_eq!(usable_bytes(15 * GIB, 100 * GIB), 5 * GIB);
    let dir = DataDir::new();
    let state = AppState::open(&dir.0);
    let slot = |ip: &str| UploadPermit::acquire(&state, ip.to_owned());
    let mut first = slot("a").unwrap();
    let second = slot("a").unwrap();
    assert_eq!(slot("a").err(), Some(StatusCode::TOO_MANY_REQUESTS));
    let others: Vec<_> = (0..6).map(|id| slot(&id.to_string()).unwrap()).collect();
    assert_eq!(slot("b").err(), Some(StatusCode::TOO_MANY_REQUESTS));
    drop(others);
    drop(second);
    assert!(slot("a").is_ok());
    first.reserve(1).unwrap();
    assert_eq!(first.reserve(20 * GIB), Err(StatusCode::TOO_MANY_REQUESTS));
    drop(first);
    fs::remove_dir(&state.upload_dir).unwrap();
    assert_eq!(state.available_space(), None);
    assert_eq!(
        slot("b").unwrap().reserve(1),
        Err(StatusCode::INSUFFICIENT_STORAGE)
    );
}

#[tokio::test]
async fn rejected_uploads_release_temporary_files() {
    let dir = DataDir::new();
    let state = Arc::new(AppState::open(&dir.0));
    let app = router(state.clone());
    for body in [
        format!("{}--part--\r\n", FILE_PART.repeat(65)),
        format!(
            "{FILE_PART}--part\r\nContent-Disposition: form-data; name=\"title\"\r\n\r\n{}\r\n--part--\r\n",
            "a".repeat(4097)
        ),
    ] {
        let response = app.clone().oneshot(upload(body)).await.unwrap();
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
        assert!(state.db.lock().unwrap().is_empty());
        assert_eq!(fs::read_dir(&state.upload_dir).unwrap().count(), 0);
    }
}

#[tokio::test]
async fn upload_and_download_across_block_boundaries() {
    let dir = DataDir::new();
    let app = router(Arc::new(AppState::open(&dir.0)));
    let space = app
        .clone()
        .oneshot(Request::get("/api/space").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(space.status(), StatusCode::OK);
    let json: serde_json::Value =
        serde_json::from_slice(&to_bytes(space.into_body(), 512).await.unwrap()).unwrap();
    assert!(json["available"].as_u64().unwrap() > 0);
    let data = "0123456789".repeat(300_001);
    let body = format!(
        "{}--part--\r\n",
        FILE_PART.replace("\r\nnote\r\n", &format!("\r\n{data}\r\n"))
    );
    let response = app.clone().oneshot(upload(body)).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let entry: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
    let id = entry["id"].as_str().unwrap();
    let get = Request::get(format!("/{id}?raw=1"))
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(get).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        to_bytes(response.into_body(), data.len()).await.unwrap(),
        data
    );
}
