use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
use tokio::fs;
use tokio::sync::RwLock;

#[derive(Debug, Error)]
pub enum SessionError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SessionData {
    values: HashMap<String, Value>,
}

#[derive(Debug, Clone)]
pub struct Session {
    inner: Arc<SessionInner>,
}

#[derive(Debug)]
struct SessionInner {
    path: PathBuf,
    data: RwLock<SessionData>,
}

impl Session {
    pub async fn load(path: impl AsRef<Path>) -> Result<Self, SessionError> {
        let path = path.as_ref().to_path_buf();
        let data = if path.exists() {
            let content = fs::read_to_string(&path).await?;
            serde_json::from_str(&content).unwrap_or_default()
        } else {
            SessionData::default()
        };

        Ok(Self {
            inner: Arc::new(SessionInner {
                path,
                data: RwLock::new(data),
            }),
        })
    }

    pub async fn get<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>, SessionError> {
        let data = self.inner.data.read().await;
        match data.values.get(key) {
            Some(value) => {
                let typed = serde_json::from_value(value.clone())?;
                Ok(Some(typed))
            }
            None => Ok(None),
        }
    }

    pub async fn get_raw(&self, key: &str) -> Option<Value> {
        self.inner.data.read().await.values.get(key).cloned()
    }

    pub async fn set<T: Serialize>(&self, key: &str, value: T) -> Result<(), SessionError> {
        let json_value = serde_json::to_value(value)?;
        self.inner
            .data
            .write()
            .await
            .values
            .insert(key.to_string(), json_value);
        Ok(())
    }

    pub async fn remove(&self, key: &str) -> Option<Value> {
        self.inner.data.write().await.values.remove(key)
    }

    pub async fn keys(&self) -> Vec<String> {
        self.inner
            .data
            .read()
            .await
            .values
            .keys()
            .cloned()
            .collect()
    }

    pub async fn save(&self) -> Result<(), SessionError> {
        let data = self.inner.data.read().await;
        let content = serde_json::to_string_pretty(&*data)?;

        if let Some(parent) = self.inner.path.parent() {
            fs::create_dir_all(parent).await?;
        }

        fs::write(&self.inner.path, content).await?;
        Ok(())
    }

    pub fn path(&self) -> &Path {
        &self.inner.path
    }
}

impl Drop for SessionInner {
    fn drop(&mut self) {
        let data = self.data.get_mut();
        if let Ok(content) = serde_json::to_string_pretty(data) {
            let path = self.path.clone();
            tokio::spawn(async move {
                if let Some(parent) = path.parent() {
                    let _ = fs::create_dir_all(parent).await;
                }
                let _ = fs::write(&path, content).await;
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn set_get_and_save_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");

        let session = Session::load(&path).await.unwrap();
        session.set("counter", 42).await.unwrap();
        session.save().await.unwrap();

        let loaded = Session::load(&path).await.unwrap();
        let counter: i32 = loaded.get("counter").await.unwrap().unwrap();
        assert_eq!(counter, 42);
    }

    #[tokio::test]
    async fn remove_key() {
        let dir = tempfile::tempdir().unwrap();
        let session = Session::load(dir.path().join("session.json"))
            .await
            .unwrap();
        session.set("x", 1).await.unwrap();
        assert_eq!(session.remove("x").await, Some(serde_json::json!(1)));
        assert_eq!(session.get::<i32>("x").await.unwrap(), None);
    }

    #[tokio::test]
    async fn keys_returns_all_keys() {
        let dir = tempfile::tempdir().unwrap();
        let session = Session::load(dir.path().join("session.json"))
            .await
            .unwrap();
        session.set("a", 1).await.unwrap();
        session.set("b", 2).await.unwrap();
        let mut keys = session.keys().await;
        keys.sort();
        assert_eq!(keys, vec!["a", "b"]);
    }
}
