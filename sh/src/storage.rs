use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const MIN_FREE_DISK: u64 = 2 * 1024 * 1024 * 1024;

const ALPHA: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct BundleItem {
    pub(crate) id: String,
    pub(crate) orig_name: String,
    pub(crate) size: u64,
    pub(crate) mime: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub(crate) id: String,
    pub(crate) orig_name: String,
    pub(crate) size: u64,
    pub(crate) mime: String,
    pub(crate) oneshot: bool,
    pub(crate) expires_at: Option<u64>,
    pub(crate) created_at: u64,
    #[serde(default)]
    pub(crate) sid: String,
    #[serde(default)]
    pub(crate) password_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) files: Vec<BundleItem>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct User {
    pub(crate) username: String,
    pub(crate) password_hash: String,
    pub(crate) sid: String,
    pub(crate) created_at: u64,
}

#[derive(Serialize)]
pub(crate) struct PublicEntry {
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

pub(crate) struct AppState {
    pub(crate) upload_dir: PathBuf,
    pub(crate) db_path: PathBuf,
    pub(crate) users_path: PathBuf,
    pub(crate) db: Mutex<Vec<Entry>>,
    pub(crate) users: Mutex<Vec<User>>,
    pub(crate) upload_limits: Mutex<crate::limits::UploadLimits>,
    pub(crate) rate_limits: Mutex<HashMap<String, Vec<u64>>>,
}

pub(crate) fn is_valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 16 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

pub(crate) fn disk_budget(path: &std::path::Path) -> Option<u64> {
    let c_path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) } != 0 {
        return None;
    }
    let avail = (stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64);
    let capacity = (stat.f_blocks as u64).saturating_mul(stat.f_frsize as u64);
    Some(usable_bytes(avail, capacity))
}

pub(crate) fn usable_bytes(available: u64, capacity: u64) -> u64 {
    available.saturating_sub(MIN_FREE_DISK.max(capacity / 10))
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub(crate) fn gen_id(len: usize) -> String {
    let mut bytes = vec![0u8; len];
    getrandom::fill(&mut bytes).expect("getrandom failed");
    bytes
        .into_iter()
        .map(|b| ALPHA[(b as usize) % ALPHA.len()] as char)
        .collect()
}

pub(crate) fn save_json<T: Serialize>(
    path: &std::path::Path,
    entries: &[T],
) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(entries)?)?;
    std::fs::rename(tmp, path)
}

pub(crate) fn prune_expired(state: &AppState) {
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
    if changed && let Err(err) = save_json(&state.db_path, &db) {
        eprintln!("cannot save expired entries: {err}");
    }
}

pub(crate) fn is_text_mime(mime: &str) -> bool {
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

fn load_json<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> Option<Vec<T>> {
    match std::fs::read(path) {
        Ok(data) => Some(
            serde_json::from_slice(&data)
                .unwrap_or_else(|err| panic!("cannot parse {}: {err}", path.display())),
        ),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => panic!("cannot read {}: {err}", path.display()),
    }
}

impl AppState {
    pub(crate) fn open(data_dir: &std::path::Path) -> Self {
        let upload_dir = data_dir.join("uploads");
        let db_path = data_dir.join("db.json");
        let users_path = data_dir.join("users.json");
        std::fs::create_dir_all(&upload_dir).expect("create upload dir");

        let index: Option<Vec<Entry>> = load_json(&db_path);
        if index.is_none() {
            for item in std::fs::read_dir(&upload_dir).expect("read upload dir") {
                let item = item.expect("read upload entry");
                assert!(
                    item.file_name().to_string_lossy().starts_with(".tmp-"),
                    "missing {} for existing uploads",
                    db_path.display()
                );
            }
        }
        let initial = index.unwrap_or_default();
        let initial_users = load_json(&users_path).unwrap_or_default();

        let state = Self {
            upload_dir: upload_dir.clone(),
            db_path,
            users_path,
            db: Mutex::new(initial),
            users: Mutex::new(initial_users),
            upload_limits: Mutex::default(),
            rate_limits: Mutex::new(HashMap::new()),
        };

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

        state
    }
}
