//! Shared gateway start/stop lifecycle for `serve`, `gui` and `tray`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use magpie_core::{GATEWAY_FILE, GatewayError, load_gateway_file};
use magpie_plugin_bun::{
    HostConfig, PluginEntry as HostPluginEntry, PluginHostManager, list_installed,
};
use magpie_storage::write_atomic;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::plugin_hooks::{PluginGatewayHook, PluginGatewayRouter};
use crate::server::{GatewayState, serve_with_shutdown};

/// A running gateway plus the plugin host it exclusively owns.
pub struct GatewayRuntime {
    config_dir: PathBuf,
    addr: std::net::SocketAddr,
    state: Arc<GatewayState>,
    host_manager: Arc<PluginHostManager>,
    shutdown: Option<oneshot::Sender<()>>,
    task: Option<JoinHandle<Result<(), GatewayError>>>,
    announcement_path: PathBuf,
}

impl GatewayRuntime {
    /// Build configuration, bind the listener, announce it, and start serving.
    ///
    /// `serves` is stored in `gateway.json` (`serve`, `gui` or `tray`). The
    /// announcement is written only after the listener binds successfully.
    pub async fn start(
        config_dir: impl Into<PathBuf>,
        host: &str,
        port: u16,
        serves: &str,
    ) -> Result<Self, GatewayError> {
        let config_dir = config_dir.into();
        let state = GatewayState::from_config_dir(&config_dir)?;
        let host_config = host_config_for(&config_dir);
        let host_manager = Arc::new(PluginHostManager::new(host_config));
        let state = Arc::new(
            state
                .with_hook(Arc::new(PluginGatewayHook::new(host_manager.clone())))
                .with_router(Arc::new(PluginGatewayRouter::new(host_manager.clone()))),
        );
        let listener = tokio::net::TcpListener::bind((host, port))
            .await
            .map_err(|error| GatewayError::Config(error.to_string()))?;
        let addr = listener
            .local_addr()
            .map_err(|error| GatewayError::Config(error.to_string()))?;
        let announcement_path = config_dir.join(GATEWAY_FILE);
        let announcement = serde_json::json!({
            "addr": addr.to_string(),
            "pid": std::process::id(),
            "serves": serves,
            "version": env!("CARGO_PKG_VERSION"),
            "started": rfc3339_now(),
            "host": host,
        });
        let mut bytes = serde_json::to_vec_pretty(&announcement)
            .map_err(|error| GatewayError::Config(error.to_string()))?;
        bytes.push(b'\n');
        write_atomic(&announcement_path, &bytes)
            .map_err(|error| GatewayError::Config(error.to_string()))?;

        let (shutdown, receiver) = oneshot::channel();
        let task_state = state.clone();
        let task = tokio::spawn(async move {
            serve_with_shutdown(task_state, listener, async move {
                let _ = receiver.await;
            })
            .await
        });
        Ok(Self {
            config_dir,
            addr,
            state,
            host_manager,
            shutdown: Some(shutdown),
            task: Some(task),
            announcement_path,
        })
    }

    /// Actual bound address (supports port zero in tests).
    pub fn addr(&self) -> std::net::SocketAddr {
        self.addr
    }

    /// Configured directory.
    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    /// Live gateway state, including provider pools and the in-memory ledger.
    pub fn state(&self) -> Arc<GatewayState> {
        self.state.clone()
    }

    /// Plugin host manager owned by this gateway.
    pub fn host_manager(&self) -> Arc<PluginHostManager> {
        self.host_manager.clone()
    }

    /// Drain HTTP requests, stop plugin hosts and remove our announcement.
    pub async fn shutdown(mut self) -> Result<(), GatewayError> {
        if let Some(sender) = self.shutdown.take() {
            let _ = sender.send(());
        }
        let task_result = match self.task.take() {
            Some(task) => task
                .await
                .map_err(|error| GatewayError::Config(error.to_string()))?,
            None => Ok(()),
        };
        self.host_manager.shutdown().await;
        remove_own_announcement(&self.announcement_path, self.addr);
        task_result
    }
}

fn host_config_for(config_dir: &Path) -> HostConfig {
    let mut host_config = HostConfig::new(config_dir);
    if let Ok(packages) = list_installed(config_dir) {
        for package in packages {
            if !package.is_plugin() {
                continue;
            }
            let gateway = package.gateway_path();
            if gateway.is_some() {
                let mut entry = HostPluginEntry::new(package.name.clone(), package.path.clone());
                entry.gateway = gateway;
                host_config.plugins.push(entry);
            }
        }
    }
    host_config
}

fn remove_own_announcement(path: &Path, addr: std::net::SocketAddr) {
    let ours = load_gateway_file(path).ok().is_some_and(|file| {
        file.pid == Some(i64::from(std::process::id()))
            && file.addr.as_deref() == Some(addr.to_string().as_str())
    });
    if ours {
        let _ = std::fs::remove_file(path);
    }
}

fn rfc3339_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn runtime_announces_and_shuts_down_cleanly() {
        let dir = tempfile::tempdir().expect("tempdir");
        let runtime = GatewayRuntime::start(dir.path(), "127.0.0.1", 0, "test")
            .await
            .expect("start");
        let addr = runtime.addr();
        assert_ne!(addr.port(), 0);
        let announcement = load_gateway_file(&dir.path().join(GATEWAY_FILE)).expect("announcement");
        assert_eq!(
            announcement.addr.as_deref(),
            Some(addr.to_string().as_str())
        );
        assert_eq!(announcement.serves.as_deref(), Some("test"));

        runtime.shutdown().await.expect("shutdown");
        assert!(!dir.path().join(GATEWAY_FILE).exists());
        assert!(
            tokio::net::TcpStream::connect(addr).await.is_err(),
            "port must be closed after shutdown"
        );
    }

    #[tokio::test]
    async fn bind_failure_does_not_overwrite_existing_announcement() {
        let dir = tempfile::tempdir().expect("tempdir");
        let occupied = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("occupied");
        let port = occupied.local_addr().expect("addr").port();
        let path = dir.path().join(GATEWAY_FILE);
        std::fs::write(&path, "{\"serves\":\"existing\"}\n").expect("seed");
        assert!(
            GatewayRuntime::start(dir.path(), "127.0.0.1", port, "test")
                .await
                .is_err()
        );
        assert_eq!(
            std::fs::read_to_string(&path).expect("unchanged"),
            "{\"serves\":\"existing\"}\n"
        );
    }
}
