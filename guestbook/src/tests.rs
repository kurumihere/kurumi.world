use super::*;
use serde_json::{Value, json};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let path = env::temp_dir().join(format!("guestbook-{}", new_token().unwrap()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn load(&self) -> Shared {
        Arc::new(App::load(self.0.join("db.json"), None))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

async fn post(app: &Shared, data: Value) -> StatusCode {
    create(
        State(app.clone()),
        HeaderMap::new(),
        Json(serde_json::from_value(data).unwrap()),
    )
    .await
    .status()
}

async fn entries(app: &Shared) -> Value {
    let resp = list_public(State(app.clone()), HeaderMap::new()).await;
    let bytes = axum::body::to_bytes(resp.into_body(), 16384).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

async fn moderate(app: &Shared, action: &str) -> StatusCode {
    admin_action(
        State(app.clone()),
        Path(1),
        Json(AdminAction {
            action: action.into(),
            reply: String::new(),
        }),
    )
    .await
    .status()
}

#[tokio::test]
async fn moderation_and_deletion_persist_across_restarts() {
    let dir = Fixture::new();
    let app = dir.load();
    assert_eq!(
        post(&app, json!({"message":" hello "})).await,
        StatusCode::CREATED
    );
    assert_eq!(entries(&app).await, json!([]));
    assert_eq!(moderate(&app, "approve").await, StatusCode::NO_CONTENT);
    let restored = dir.load();
    let public = entries(&restored).await;
    assert_eq!(public[0]["message"], "hello");
    assert_eq!(public[0]["name"], "anonymous");
    assert!(public[0].get("ip").is_none() && public[0].get("token").is_none());
    assert_eq!(moderate(&restored, "delete").await, StatusCode::NO_CONTENT);
    assert_eq!(entries(&dir.load()).await, json!([]));
}

#[tokio::test]
async fn private_messages_remain_private() {
    let dir = Fixture::new();
    let app = dir.load();
    assert_eq!(
        post(&app, json!({"message":"private","private":true})).await,
        StatusCode::CREATED
    );
    assert_eq!(moderate(&app, "approve").await, StatusCode::BAD_REQUEST);
    assert_eq!(entries(&dir.load()).await, json!([]));
}

#[tokio::test]
async fn validation_precedes_rate_limit_and_counts_unicode_characters() {
    let dir = Fixture::new();
    let app = dir.load();
    for invalid in [
        json!({"message":"  "}),
        json!({"message":"я".repeat(MESSAGE_MAX+1)}),
        json!({"message":"test","name":"a".repeat(NAME_MAX+1)}),
        json!({"message":"test","url":"not a link"}),
        json!({"message":"test","url":format!("https://{}", "a".repeat(URL_MAX))}),
    ] {
        assert_eq!(post(&app, invalid).await, StatusCode::BAD_REQUEST);
    }
    assert_eq!(
        post(&app, json!({"message":"я".repeat(MESSAGE_MAX)})).await,
        StatusCode::CREATED
    );
    assert_eq!(
        post(&app, json!({"message":"again"})).await,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[test]
fn admin_session_survives_reload_and_logout_revokes_it() {
    let dir = Fixture::new();
    let token = dir.load().create_admin_session().unwrap();
    let restored = dir.load();
    assert_eq!(restored.check_and_touch_session(&token), Some(false));
    restored.remove_admin_session(&token);
    assert_eq!(dir.load().check_and_touch_session(&token), None);
}
