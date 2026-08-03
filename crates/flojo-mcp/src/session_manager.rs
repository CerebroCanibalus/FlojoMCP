//! Persistent session storage for FlojoMCP servers.
//!
//! This module adds a [`SessionManager`] on top of the `flojo-session` crate.
//! A [`SessionManager`] manages multiple persistent sessions keyed by a
//! project or workspace path — the pattern used by editor plugins (each Godot
//! project gets its own `.heren/session.json`, loaded lazily and cached).
//!
//! Sessions are stored under `<project_path>/.heren/session.json` by default,
//! matching the Heren v4 architecture (`§13.8 Sesiones Guardadas`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::sync::RwLock;

use crate::session::Session;

/// Default session file name, stored inside a project directory.
pub const DEFAULT_SESSION_FILE: &str = "session.json";

/// Manages multiple path-based sessions with in-memory caching.
#[derive(Debug, Clone, Default)]
pub struct SessionManager {
    sessions: Arc<RwLock<HashMap<PathBuf, Session>>>,
}

impl SessionManager {
    /// Create an empty session manager.
    pub fn new() -> Self {
        Self::default()
    }

    /// Load (or retrieve from cache) the session for `project_path`.
    ///
    /// The session file is `<project_path>/.heren/<session_file>`.
    pub async fn session_for_project(
        &self,
        project_path: impl AsRef<Path>,
    ) -> Result<Session, crate::error::ServerError> {
        let path = session_path(project_path, DEFAULT_SESSION_FILE);
        self.load(path).await
    }

    /// Load (or retrieve from cache) a session from an explicit file path.
    pub async fn load(&self, path: impl AsRef<Path>) -> Result<Session, crate::error::ServerError> {
        let path = path.as_ref().to_path_buf();
        if let Some(session) = self.sessions.read().await.get(&path) {
            return Ok(session.clone());
        }

        let session = Session::load(&path)
            .await
            .map_err(|e| crate::error::ServerError::Io(e.to_string()))?;
        self.sessions.write().await.insert(path, session.clone());
        Ok(session)
    }

    /// Save all cached sessions to disk.
    pub async fn save_all(&self) -> Result<(), crate::error::ServerError> {
        let sessions = self.sessions.read().await;
        for session in sessions.values() {
            session
                .save()
                .await
                .map_err(|e| crate::error::ServerError::Io(e.to_string()))?;
        }
        Ok(())
    }

    /// Number of sessions currently cached.
    pub async fn len(&self) -> usize {
        self.sessions.read().await.len()
    }

    /// Whether the manager has no cached sessions.
    pub async fn is_empty(&self) -> bool {
        self.len().await == 0
    }

    /// Drop a cached session from memory (without deleting its file).
    pub async fn evict(&self, path: impl AsRef<Path>) -> Option<Session> {
        self.sessions.write().await.remove(path.as_ref())
    }
}

/// Compute the session file path for a project.
pub fn session_path(project_path: impl AsRef<Path>, session_file: &str) -> PathBuf {
    project_path.as_ref().join(".heren").join(session_file)
}

#[cfg(all(test, feature = "session"))]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "flojo-session-manager-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[tokio::test]
    async fn loads_and_caches_session_per_project() {
        let dir = temp_dir("proj");
        let mgr = SessionManager::new();

        let s1 = mgr.session_for_project(&dir).await.unwrap();
        s1.set("project", "laika").await.unwrap();
        s1.save().await.unwrap();

        // Second load hits cache but must reflect the same file.
        let s2 = mgr.session_for_project(&dir).await.unwrap();
        let v: String = s2.get("project").await.unwrap().unwrap();
        assert_eq!(v, "laika");
    }

    #[tokio::test]
    async fn different_projects_isolated() {
        let dir_a = temp_dir("proj-a");
        let dir_b = temp_dir("proj-b");
        let mgr = SessionManager::new();

        let a = mgr.session_for_project(&dir_a).await.unwrap();
        a.set("name", "A").await.unwrap();
        a.save().await.unwrap();

        let b = mgr.session_for_project(&dir_b).await.unwrap();
        b.set("name", "B").await.unwrap();
        b.save().await.unwrap();

        let a2 = mgr.session_for_project(&dir_a).await.unwrap();
        let b2 = mgr.session_for_project(&dir_b).await.unwrap();
        assert_eq!(a2.get::<String>("name").await.unwrap().unwrap(), "A");
        assert_eq!(b2.get::<String>("name").await.unwrap().unwrap(), "B");
    }

    #[tokio::test]
    async fn session_path_uses_heren_dir() {
        let path = session_path("C:/proyectos/laika", "session.json");
        assert_eq!(
            path,
            PathBuf::from("C:/proyectos/laika/.heren/session.json")
        );
    }

    #[tokio::test]
    async fn save_all_persists_everything() {
        let dir_a = temp_dir("save-a");
        let dir_b = temp_dir("save-b");
        let mgr = SessionManager::new();

        let a = mgr.session_for_project(&dir_a).await.unwrap();
        a.set("k", 1).await.unwrap();
        let b = mgr.session_for_project(&dir_b).await.unwrap();
        b.set("k", 2).await.unwrap();

        mgr.save_all().await.unwrap();

        let path_a = session_path(&dir_a, DEFAULT_SESSION_FILE);
        let path_b = session_path(&dir_b, DEFAULT_SESSION_FILE);
        assert!(path_a.exists());
        assert!(path_b.exists());
    }

    #[tokio::test]
    async fn evict_removes_from_cache_only() {
        let dir = temp_dir("evict");
        let mgr = SessionManager::new();
        let _ = mgr.session_for_project(&dir).await.unwrap();
        assert_eq!(mgr.len().await, 1);

        let evicted = mgr.evict(session_path(&dir, DEFAULT_SESSION_FILE)).await;
        assert!(evicted.is_some());
        assert_eq!(mgr.len().await, 0);
    }

    #[tokio::test]
    async fn fresh_load_after_evict_reads_disk() {
        let dir = temp_dir("fresh");
        let mgr = SessionManager::new();
        let s = mgr.session_for_project(&dir).await.unwrap();
        s.set("counter", 41).await.unwrap();
        mgr.save_all().await.unwrap();

        mgr.evict(session_path(&dir, DEFAULT_SESSION_FILE)).await;

        let s2 = mgr.session_for_project(&dir).await.unwrap();
        let v: i32 = s2.get("counter").await.unwrap().unwrap();
        assert_eq!(v, 41);
    }
}
