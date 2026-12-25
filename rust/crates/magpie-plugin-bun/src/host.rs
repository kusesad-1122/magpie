//! Bun plugin host process supervision, RPC multiplexing and credit backpressure.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use magpie_plugin_protocol::{
    BaseEvent, CreditWindow, METHOD_ABORT, METHOD_CREDIT, PluginMessage, decode_frame_limited,
    encode_frame, parse_base_event,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::{ChildStdin, Command};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::discovery::BunRuntime;
use crate::error::BunError;
use crate::scripts::HostScripts;

/// Per-frame overhead credited back to the host once a chunk frame is consumed.
pub const STREAM_FRAME_OVERHEAD: u32 = 64;

type PendingMap = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, BunError>>>>>;
type StreamMap = Arc<Mutex<HashMap<u64, StreamRoute>>>;

static HOST_TOKEN_COUNTER: AtomicU64 = AtomicU64::new(1);

/// One plugin package handed to the host's init RPC.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginEntry {
    /// Plugin spec as listed in plugins.json (npm name or path).
    pub spec: String,
    /// Resolved package directory.
    pub target: PathBuf,
    /// Saved user option values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Value>,
    /// Gateway hook module path, when the package declares magpie.hooks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gateway: Option<PathBuf>,
    /// Whether the plugin declares a long-lived daemon (never idle-reclaimed).
    #[serde(default, skip_serializing)]
    pub daemon: bool,
    /// Whether the plugin declares active timers or file watchers.
    #[serde(default, skip_serializing)]
    pub active_timers_or_watchers: bool,
}

impl PluginEntry {
    /// Build an entry for a plugin spec and target directory.
    pub fn new(spec: impl Into<String>, target: impl Into<PathBuf>) -> Self {
        Self {
            spec: spec.into(),
            target: target.into(),
            options: None,
            gateway: None,
            daemon: false,
            active_timers_or_watchers: false,
        }
    }
}

/// Configuration for one plugin host manager.
#[derive(Debug, Clone)]
pub struct HostConfig {
    /// Isolated config directory (never the real ~/.config/magpie in tests).
    pub config_dir: PathBuf,
    /// Path to plugin-auth.json handed to the host.
    pub auth_path: Option<PathBuf>,
    /// Optional models.dev catalog path.
    pub models_dev_path: Option<PathBuf>,
    /// Optional pi.js path.
    pub pi_path: Option<PathBuf>,
    /// Working directory handed to plugins.
    pub directory: Option<PathBuf>,
    /// Maximum JSON-Lines frame length in bytes.
    pub line_max: usize,
    /// Initial streaming credit window in bytes.
    pub initial_window: u32,
    /// Idle timeout for request-only hosts.
    pub idle_timeout: Duration,
    /// Resident set size threshold that triggers a graceful recycle.
    pub rss_threshold_bytes: u64,
    /// Plugins to load during init.
    pub plugins: Vec<PluginEntry>,
    /// Plugin specs to load first.
    pub ahead: Vec<String>,
    /// Load timeout reported to the host.
    pub load_millis: u64,
    /// List timeout reported to the host.
    pub list_millis: u64,
    /// Whether the host loads plugins one at a time.
    pub one_by_one: bool,
    /// Heavy memory report threshold in MiB.
    pub heavy_mb: u64,
}

impl HostConfig {
    /// Default configuration for an isolated config directory.
    pub fn new(config_dir: impl Into<PathBuf>) -> Self {
        Self {
            config_dir: config_dir.into(),
            auth_path: None,
            models_dev_path: None,
            pi_path: None,
            directory: None,
            line_max: magpie_plugin_protocol::MAX_WIRE_LINE_DEFAULT,
            initial_window: magpie_plugin_protocol::STREAM_WINDOW_DEFAULT,
            idle_timeout: Duration::from_secs(crate::IDLE_TIMEOUT_DEFAULT_SECS),
            rss_threshold_bytes: crate::RSS_RECYCLE_THRESHOLD_BYTES,
            plugins: Vec::new(),
            ahead: Vec::new(),
            load_millis: 30_000,
            list_millis: 30_000,
            one_by_one: false,
            heavy_mb: 256,
        }
    }
}

/// How to launch the host process.
#[derive(Debug, Clone)]
pub struct HostLaunch {
    /// Executable path.
    pub program: PathBuf,
    /// Command arguments.
    pub args: Vec<String>,
    /// Extra environment variables.
    pub env: Vec<(String, String)>,
}

impl HostLaunch {
    /// Launch the real Bun host: bun run --preload opens.js host.js.
    pub fn bun(runtime: &BunRuntime, scripts: &HostScripts) -> Self {
        Self {
            program: runtime.path.clone(),
            args: vec![
                "run".to_string(),
                "--preload".to_string(),
                scripts.opens.display().to_string(),
                scripts.host.display().to_string(),
            ],
            env: Vec::new(),
        }
    }

    /// Launch an arbitrary program (used by mock-host tests).
    pub fn custom(program: impl Into<PathBuf>, args: Vec<String>) -> Self {
        Self {
            program: program.into(),
            args,
            env: Vec::new(),
        }
    }
}

struct RuntimeFlags {
    in_flight: AtomicUsize,
    has_daemon: AtomicBool,
    has_active_timers_or_watchers: AtomicBool,
    last_active_epoch_ms: AtomicU64,
    gc_requests: AtomicU64,
    restarts: AtomicU64,
}

impl RuntimeFlags {
    fn new() -> Self {
        Self {
            in_flight: AtomicUsize::new(0),
            has_daemon: AtomicBool::new(false),
            has_active_timers_or_watchers: AtomicBool::new(false),
            last_active_epoch_ms: AtomicU64::new(now_epoch_ms()),
            gc_requests: AtomicU64::new(0),
            restarts: AtomicU64::new(0),
        }
    }

    fn touch(&self) {
        self.last_active_epoch_ms
            .store(now_epoch_ms(), Ordering::SeqCst);
    }
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

struct InFlightGuard {
    flags: Arc<RuntimeFlags>,
}

impl InFlightGuard {
    fn new(flags: Arc<RuntimeFlags>) -> Self {
        flags.in_flight.fetch_add(1, Ordering::SeqCst);
        flags.touch();
        Self { flags }
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.flags.in_flight.fetch_sub(1, Ordering::SeqCst);
        self.flags.touch();
    }
}

/// Snapshot of host runtime metrics used by memory and reclamation policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HostMetrics {
    /// Whether a host process is currently running.
    pub running: bool,
    /// Host process id.
    pub pid: Option<u32>,
    /// Requests or streaming fetches currently in flight.
    pub in_flight: usize,
    /// Whether the loaded plugins hold a daemon.
    pub has_daemon: bool,
    /// Whether the loaded plugins hold active timers or watchers.
    pub has_active_timers_or_watchers: bool,
    /// Resident set size in bytes (0 when unavailable).
    pub rss_bytes: u64,
    /// Last activity timestamp in unix milliseconds.
    pub last_active_epoch_ms: u64,
    /// Configured idle timeout in seconds.
    pub idle_timeout_secs: u64,
    /// Configured RSS recycle threshold in bytes.
    pub rss_threshold_bytes: u64,
    /// Number of graceful restarts performed.
    pub restarts: u64,
    /// Number of Bun.gc() nudges sent.
    pub gc_requests: u64,
}

/// Streaming fetch head.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamHead {
    /// Upstream HTTP status.
    pub status: u16,
    /// Response headers.
    pub headers: BTreeMap<String, String>,
}

/// One item yielded by a streaming fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchItem {
    /// Response head.
    Head {
        /// Upstream status code.
        status: u16,
        /// Response headers.
        headers: BTreeMap<String, String>,
    },
    /// Base64 body chunk.
    Chunk {
        /// Base64 payload.
        data: String,
        /// Decoded byte length used for credit accounting.
        bytes: u32,
    },
    /// End of stream (result was null or an empty object).
    End,
}

enum StreamFrame {
    Head {
        status: u16,
        headers: BTreeMap<String, String>,
    },
    Chunk {
        data: String,
        bytes: u32,
    },
    End(Result<Value, String>),
}

struct StreamRoute {
    tx: mpsc::UnboundedSender<StreamFrame>,
    window: Arc<Mutex<CreditWindow>>,
}

/// Streaming fetch handle returned by PluginHostManager::fetch.
pub struct FetchStream {
    /// Request id used on the wire.
    pub id: u64,
    frames: mpsc::UnboundedReceiver<StreamFrame>,
    writer: mpsc::UnboundedSender<Vec<u8>>,
    window: Arc<Mutex<CreditWindow>>,
    in_flight: Option<InFlightGuard>,
}

impl FetchStream {
    /// Read the next stream item. Reading a chunk automatically returns its
    /// credit to the host, so a slow consumer naturally pauses the upstream.
    pub async fn next(&mut self) -> Option<Result<FetchItem, BunError>> {
        let frame = self.frames.recv().await?;
        match frame {
            StreamFrame::Head { status, headers } => Some(Ok(FetchItem::Head { status, headers })),
            StreamFrame::Chunk { data, bytes } => {
                let grant = bytes.saturating_add(STREAM_FRAME_OVERHEAD);
                if let Ok(mut window) = self.window.lock() {
                    window.grant(grant);
                }
                let control = PluginMessage {
                    method: Some(METHOD_CREDIT.to_string()),
                    params: Some(json!({ "id": self.id, "n": grant })),
                    ..PluginMessage::default()
                };
                if let Ok(encoded) = encode_frame(&control) {
                    let _ = self.writer.send(encoded);
                }
                Some(Ok(FetchItem::Chunk { data, bytes }))
            }
            StreamFrame::End(result) => {
                self.in_flight.take();
                match result {
                    Ok(_) => Some(Ok(FetchItem::End)),
                    Err(message) => Some(Err(BunError::Host(message))),
                }
            }
        }
    }

    /// Send an abort control frame for this fetch.
    pub fn abort(&self) -> Result<(), BunError> {
        let control = PluginMessage {
            method: Some(METHOD_ABORT.to_string()),
            params: Some(json!({ "id": self.id })),
            ..PluginMessage::default()
        };
        let encoded = encode_frame(&control)?;
        self.writer
            .send(encoded)
            .map_err(|_| BunError::HostGone("host stdin closed".to_string()))
    }
}

struct HostProcess {
    pid: u32,
    token: String,
    writer: Mutex<Option<mpsc::UnboundedSender<Vec<u8>>>>,
    pending: PendingMap,
    streams: StreamMap,
    alive: Arc<AtomicBool>,
    next_id: AtomicU64,
    stderr_tail: Arc<Mutex<VecDeque<String>>>,
    tasks: Mutex<Vec<JoinHandle<()>>>,
}

impl HostProcess {
    fn alloc_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::SeqCst)
    }

    fn writer_sender(&self) -> Result<mpsc::UnboundedSender<Vec<u8>>, BunError> {
        self.writer
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
            .ok_or_else(|| BunError::HostGone("stdin writer closed".to_string()))
    }

    fn send(&self, message: &PluginMessage) -> Result<(), BunError> {
        let encoded = encode_frame(message)?;
        self.writer_sender()?
            .send(encoded)
            .map_err(|_| BunError::HostGone("stdin writer closed".to_string()))
    }

    async fn stop(&self, grace: Duration) {
        // Close stdin first: the host exits on its own once no call is pending.
        self.writer
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        let deadline = tokio::time::Instant::now() + grace;
        while self.alive.load(Ordering::SeqCst) && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        if self.alive.load(Ordering::SeqCst) {
            signal_group(self.pid, "TERM");
            let term_deadline = tokio::time::Instant::now() + Duration::from_secs(1);
            while self.alive.load(Ordering::SeqCst) && tokio::time::Instant::now() < term_deadline {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
        if self.alive.load(Ordering::SeqCst) {
            signal_group(self.pid, "KILL");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        self.alive.store(false, Ordering::SeqCst);
        let mut tasks = self.tasks.lock().unwrap_or_else(|error| error.into_inner());
        for task in tasks.drain(..) {
            task.abort();
        }
        // Detached plugin daemons escape the process group but inherit the
        // per-host token env var, so they are cleaned up here too.
        kill_token_orphans(&self.token);
    }
}

fn signal_group(pid: u32, signal: &str) {
    signal_target(format!("-{pid}"), signal);
}

fn signal_pid(pid: u32, signal: &str) {
    signal_target(pid.to_string(), signal);
}

fn signal_target(target: String, signal: &str) {
    let _ = std::process::Command::new("kill")
        .arg(format!("-{signal}"))
        .arg(target)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

fn collect_token_pids(needle: &str) -> Vec<u32> {
    let Ok(output) = std::process::Command::new("ps")
        .args(["eww", "-axo", "pid=,command="])
        .output()
    else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let own_pid = std::process::id();
    let mut pids = Vec::new();
    for line in text.lines() {
        if !line.contains(needle) {
            continue;
        }
        let Some(pid) = line
            .split_whitespace()
            .next()
            .and_then(|value| value.parse::<u32>().ok())
        else {
            continue;
        };
        if pid != own_pid {
            pids.push(pid);
        }
    }
    pids
}

fn kill_token_orphans(token: &str) {
    let needle = format!("MAGPIE_PLUGIN_HOST_TOKEN={token}");
    let pids = collect_token_pids(&needle);
    if pids.is_empty() {
        return;
    }
    for pid in &pids {
        signal_group(*pid, "TERM");
        signal_pid(*pid, "TERM");
    }
    std::thread::sleep(Duration::from_millis(80));
    for pid in collect_token_pids(&needle) {
        signal_group(pid, "KILL");
        signal_pid(pid, "KILL");
    }
}

fn read_rss_bytes(pid: u32) -> u64 {
    let Ok(output) = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &pid.to_string()])
        .output()
    else {
        return 0;
    };
    let text = String::from_utf8_lossy(&output.stdout);
    text.trim()
        .parse::<u64>()
        .map(|kb| kb.saturating_mul(1024))
        .unwrap_or(0)
}

fn base64_decoded_len(data: &str) -> usize {
    let trimmed = data.trim_end();
    let padding = trimmed
        .bytes()
        .rev()
        .take_while(|&byte| byte == b'=')
        .count();
    let len = trimmed.len();
    let full = (len / 4) * 3;
    let extra = match len % 4 {
        2 => 1,
        3 => 2,
        _ => 0,
    };
    full.saturating_add(extra).saturating_sub(padding)
}

/// Supervises one lazy Bun plugin host process for a config directory.
pub struct PluginHostManager {
    config: HostConfig,
    launch: Mutex<Option<HostLaunch>>,
    process: Mutex<Option<Arc<HostProcess>>>,
    events: broadcast::Sender<BaseEvent>,
    flags: Arc<RuntimeFlags>,
    start_lock: tokio::sync::Mutex<()>,
    call_timeout: Duration,
}

impl PluginHostManager {
    /// Create a manager that discovers Bun lazily on first start.
    pub fn new(config: HostConfig) -> Self {
        let (events, _) = broadcast::channel(256);
        let flags = Arc::new(RuntimeFlags::new());
        flags.has_daemon.store(
            config.plugins.iter().any(|plugin| plugin.daemon),
            Ordering::SeqCst,
        );
        flags.has_active_timers_or_watchers.store(
            config
                .plugins
                .iter()
                .any(|plugin| plugin.active_timers_or_watchers),
            Ordering::SeqCst,
        );
        Self {
            config,
            launch: Mutex::new(None),
            process: Mutex::new(None),
            events,
            flags,
            start_lock: tokio::sync::Mutex::new(()),
            call_timeout: Duration::from_secs(30),
        }
    }

    /// Create a manager with an explicit launch command (mock host in tests).
    pub fn with_launch(config: HostConfig, launch: HostLaunch) -> Self {
        let manager = Self::new(config);
        *manager
            .launch
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(launch);
        manager
    }

    /// Replace the launch command.
    pub fn set_launch(&self, launch: HostLaunch) {
        *self
            .launch
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(launch);
    }

    /// Borrow the configuration.
    pub fn config(&self) -> &HostConfig {
        &self.config
    }

    /// Subscribe to host events (log/toast/auth/loading/...).
    pub fn subscribe_events(&self) -> broadcast::Receiver<BaseEvent> {
        self.events.subscribe()
    }

    /// Recent stderr lines from the running host (diagnostics only).
    pub fn stderr_tail(&self) -> Vec<String> {
        self.process
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .as_ref()
            .map(|process| {
                process
                    .stderr_tail
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .iter()
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Mark whether loaded plugins hold a daemon.
    pub fn set_daemon(&self, value: bool) {
        self.flags.has_daemon.store(value, Ordering::SeqCst);
    }

    /// Mark whether loaded plugins hold active timers or watchers.
    pub fn set_active_timers_or_watchers(&self, value: bool) {
        self.flags
            .has_active_timers_or_watchers
            .store(value, Ordering::SeqCst);
    }

    /// Snapshot current host metrics.
    pub fn metrics(&self) -> HostMetrics {
        let process = self
            .process
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let running = process
            .as_ref()
            .is_some_and(|process| process.alive.load(Ordering::SeqCst));
        HostMetrics {
            running,
            pid: if running {
                process.as_ref().map(|process| process.pid)
            } else {
                None
            },
            in_flight: self.flags.in_flight.load(Ordering::SeqCst),
            has_daemon: self.flags.has_daemon.load(Ordering::SeqCst),
            has_active_timers_or_watchers: self
                .flags
                .has_active_timers_or_watchers
                .load(Ordering::SeqCst),
            rss_bytes: if running {
                process
                    .as_ref()
                    .map(|process| read_rss_bytes(process.pid))
                    .unwrap_or(0)
            } else {
                0
            },
            last_active_epoch_ms: self.flags.last_active_epoch_ms.load(Ordering::SeqCst),
            idle_timeout_secs: self.config.idle_timeout.as_secs(),
            rss_threshold_bytes: self.config.rss_threshold_bytes,
            restarts: self.flags.restarts.load(Ordering::SeqCst),
            gc_requests: self.flags.gc_requests.load(Ordering::SeqCst),
        }
    }

    fn current(&self) -> Option<Arc<HostProcess>> {
        self.process
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
            .filter(|process| process.alive.load(Ordering::SeqCst))
    }

    /// Ensure the host process is running (lazy start) and return its pid.
    pub async fn ensure_started(&self) -> Result<u32, BunError> {
        let _guard = self.start_lock.lock().await;
        self.ensure_started_locked().await
    }

    async fn ensure_started_locked(&self) -> Result<u32, BunError> {
        if let Some(process) = self.current() {
            return Ok(process.pid);
        }
        let process = self.spawn_and_init_locked().await?;
        let pid = process.pid;
        *self
            .process
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(process);
        Ok(pid)
    }

    async fn spawn_and_init_locked(&self) -> Result<Arc<HostProcess>, BunError> {
        let launch = {
            let existing = self
                .launch
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone();
            match existing {
                Some(launch) => launch,
                None => {
                    let runtime = BunRuntime::require()?;
                    let scripts = HostScripts::materialize(&self.config.config_dir)?;
                    HostLaunch::bun(&runtime, &scripts)
                }
            }
        };
        let process = self.spawn_process(&launch).await?;
        let init_params = self.init_params();
        let result = self
            .call_on(&process, "init", init_params, Duration::from_secs(120))
            .await;
        if let Err(error) = result {
            process.stop(Duration::from_secs(1)).await;
            return Err(error);
        }
        Ok(process)
    }

    fn init_params(&self) -> Value {
        let plugins: Vec<Value> = self
            .config
            .plugins
            .iter()
            .map(|plugin| {
                let mut object = json!({
                    "spec": plugin.spec,
                    "target": plugin.target.display().to_string(),
                    "path": true
                });
                if let Some(options) = &plugin.options {
                    object["options"] = options.clone();
                }
                if let Some(gateway) = &plugin.gateway {
                    object["gateway"] = json!(gateway.display().to_string());
                }
                object
            })
            .collect();
        let directory = self
            .config
            .directory
            .clone()
            .unwrap_or_else(|| self.config.config_dir.clone());
        let auth_path = self
            .config
            .auth_path
            .clone()
            .unwrap_or_else(|| self.config.config_dir.join("plugin-auth.json"));
        json!({
            "authPath": auth_path.display().to_string(),
            "modelsDevPath": self.config.models_dev_path.as_ref().map(|p| p.display().to_string()).unwrap_or_default(),
            "piPath": self.config.pi_path.as_ref().map(|p| p.display().to_string()).unwrap_or_default(),
            "directory": directory.display().to_string(),
            "config": {},
            "prefer": {},
            "options": {},
            "plugins": plugins,
            "ahead": self.config.ahead,
            "loadMillis": self.config.load_millis,
            "listMillis": self.config.list_millis,
            "lineMax": self.config.line_max,
            "oneByOne": self.config.one_by_one,
            "heavy": {
                "mb": self.config.heavy_mb,
                "afterMillis": 0,
                "everyMillis": 60000
            }
        })
    }

    async fn spawn_process(&self, launch: &HostLaunch) -> Result<Arc<HostProcess>, BunError> {
        let token = format!(
            "{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0),
            HOST_TOKEN_COUNTER.fetch_add(1, Ordering::SeqCst)
        );
        let mut command = Command::new(&launch.program);
        command
            .args(&launch.args)
            .current_dir(&self.config.config_dir)
            .env("MAGPIE_CONFIG_DIR", &self.config.config_dir)
            .env("MAGPIE_PLUGIN_HOST_TOKEN", &token)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        for (key, value) in &launch.env {
            command.env(key, value);
        }
        #[cfg(unix)]
        command.process_group(0);
        let mut child = command
            .spawn()
            .map_err(|error| BunError::Spawn(format!("{}: {error}", launch.program.display())))?;
        let pid = child
            .id()
            .ok_or_else(|| BunError::Spawn("child has no pid".to_string()))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| BunError::Spawn("missing stdin".to_string()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| BunError::Spawn("missing stdout".to_string()))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| BunError::Spawn("missing stderr".to_string()))?;

        let alive = Arc::new(AtomicBool::new(true));
        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        let streams: StreamMap = Arc::new(Mutex::new(HashMap::new()));
        let stderr_tail: Arc<Mutex<VecDeque<String>>> = Arc::new(Mutex::new(VecDeque::new()));
        let (writer_tx, writer_rx) = mpsc::unbounded_channel::<Vec<u8>>();

        let writer_task = spawn_writer(stdin, writer_rx, alive.clone());
        let reader_task = spawn_reader(
            stdout,
            pending.clone(),
            streams.clone(),
            self.events.clone(),
            alive.clone(),
            self.config.line_max,
        );
        let stderr_task = spawn_stderr(stderr, stderr_tail.clone());
        let waiter_alive = alive.clone();
        let waiter_pending = pending.clone();
        let waiter_streams = streams.clone();
        let waiter_task = tokio::spawn(async move {
            let _ = child.wait().await;
            waiter_alive.store(false, Ordering::SeqCst);
            fail_all(&waiter_pending, &waiter_streams, "plugin host exited");
        });

        Ok(Arc::new(HostProcess {
            pid,
            token,
            writer: Mutex::new(Some(writer_tx)),
            pending,
            streams,
            alive,
            next_id: AtomicU64::new(1),
            stderr_tail,
            tasks: Mutex::new(vec![writer_task, reader_task, stderr_task, waiter_task]),
        }))
    }

    async fn call_on(
        &self,
        process: &Arc<HostProcess>,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, BunError> {
        let _guard = InFlightGuard::new(self.flags.clone());
        let id = process.alloc_id();
        let (tx, rx) = oneshot::channel();
        process
            .pending
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .insert(id, tx);
        if let Err(error) = process.send(&PluginMessage::request(id, method, params)) {
            process
                .pending
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .remove(&id);
            return Err(error);
        }
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(BunError::HostGone(format!("call {method} channel closed"))),
            Err(_) => {
                process
                    .pending
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .remove(&id);
                let _ = process.send(&PluginMessage {
                    method: Some(METHOD_ABORT.to_string()),
                    params: Some(json!({ "id": id })),
                    ..PluginMessage::default()
                });
                Err(BunError::Timeout {
                    method: method.to_string(),
                    millis: timeout.as_millis() as u64,
                })
            }
        }
    }

    /// Call one RPC method on the host, starting it lazily.
    pub async fn call(&self, method: &str, params: Value) -> Result<Value, BunError> {
        self.call_with_timeout(method, params, self.call_timeout)
            .await
    }

    /// Call one RPC method with an explicit timeout.
    pub async fn call_with_timeout(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, BunError> {
        let _ = self.ensure_started().await?;
        let process = self
            .current()
            .ok_or_else(|| BunError::HostGone("no host process".to_string()))?;
        self.call_on(&process, method, params, timeout).await
    }

    /// Invoke the gateway hook RPC (operation begin/finish/close/signIn).
    pub async fn gateway_request(&self, params: Value) -> Result<Value, BunError> {
        self.call("gatewayRequest", params).await
    }

    /// Start a streaming fetch with credit backpressure.
    pub async fn fetch(&self, mut params: Value) -> Result<FetchStream, BunError> {
        let _ = self.ensure_started().await?;
        let process = self
            .current()
            .ok_or_else(|| BunError::HostGone("no host process".to_string()))?;
        let guard = InFlightGuard::new(self.flags.clone());
        let id = process.alloc_id();
        if params.get("window").and_then(Value::as_u64).is_none()
            && let Some(object) = params.as_object_mut()
        {
            object.insert("window".to_string(), json!(self.config.initial_window));
        }
        let (tx, rx) = mpsc::unbounded_channel();
        let window = Arc::new(Mutex::new(CreditWindow::new(self.config.initial_window)));
        process
            .streams
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .insert(
                id,
                StreamRoute {
                    tx,
                    window: window.clone(),
                },
            );
        if let Err(error) = process.send(&PluginMessage::request(id, "fetch", params)) {
            process
                .streams
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .remove(&id);
            return Err(error);
        }
        Ok(FetchStream {
            id,
            frames: rx,
            writer: process.writer_sender()?,
            window,
            in_flight: Some(guard),
        })
    }

    /// Trigger a low-water Bun.gc() nudge when the host is idle.
    pub async fn trigger_gc(&self) -> Result<bool, BunError> {
        let Some(process) = self.current() else {
            return Ok(false);
        };
        if self.flags.in_flight.load(Ordering::SeqCst) > 0 {
            return Ok(false);
        }
        process.send(&PluginMessage {
            method: Some("gc".to_string()),
            params: Some(Value::Null),
            ..PluginMessage::default()
        })?;
        self.flags.gc_requests.fetch_add(1, Ordering::SeqCst);
        Ok(true)
    }

    fn can_reclaim(&self, metrics: &HostMetrics) -> bool {
        metrics.running
            && metrics.in_flight == 0
            && !metrics.has_daemon
            && !metrics.has_active_timers_or_watchers
    }

    /// Gracefully stop an idle request-only host. Never stops a host holding
    /// a daemon, active timers/watchers or in-flight requests.
    pub async fn reclaim_if_idle(&self) -> bool {
        let _guard = self.start_lock.lock().await;
        let metrics = self.metrics();
        if !self.can_reclaim(&metrics) {
            return false;
        }
        let idle_ms = now_epoch_ms().saturating_sub(metrics.last_active_epoch_ms);
        if idle_ms < self.config.idle_timeout.as_millis() as u64 {
            return false;
        }
        let process = self
            .process
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        if let Some(process) = process {
            process.stop(Duration::from_secs(2)).await;
            true
        } else {
            false
        }
    }

    /// Restart the host gracefully (new host first, then stop the old one).
    pub async fn restart(&self) -> Result<u32, BunError> {
        let _guard = self.start_lock.lock().await;
        let new_process = self.spawn_and_init_locked().await?;
        let pid = new_process.pid;
        let old = self
            .process
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .replace(new_process);
        self.flags.restarts.fetch_add(1, Ordering::SeqCst);
        if let Some(old) = old {
            old.stop(Duration::from_secs(2)).await;
        }
        Ok(pid)
    }

    /// Recycle the host when its RSS exceeds the threshold while idle and safe.
    pub async fn recycle_if_heavy(&self) -> Result<bool, BunError> {
        let metrics = self.metrics();
        if !self.can_reclaim(&metrics) || metrics.rss_bytes <= self.config.rss_threshold_bytes {
            return Ok(false);
        }
        self.restart().await?;
        Ok(true)
    }

    /// Stop the host and wait for its process group to exit (zero orphans).
    pub async fn shutdown(&self) {
        let _guard = self.start_lock.lock().await;
        let process = self
            .process
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        if let Some(process) = process {
            process.stop(Duration::from_secs(2)).await;
        }
    }
}

fn spawn_writer(
    mut stdin: ChildStdin,
    mut rx: mpsc::UnboundedReceiver<Vec<u8>>,
    alive: Arc<AtomicBool>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        while let Some(bytes) = rx.recv().await {
            if stdin.write_all(&bytes).await.is_err() {
                break;
            }
            if stdin.flush().await.is_err() {
                break;
            }
        }
        alive.store(false, Ordering::SeqCst);
    })
}

fn spawn_reader(
    stdout: tokio::process::ChildStdout,
    pending: PendingMap,
    streams: StreamMap,
    events: broadcast::Sender<BaseEvent>,
    alive: Arc<AtomicBool>,
    line_max: usize,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut reader = stdout;
        let mut buffer = Vec::new();
        loop {
            let line = match read_bounded_line(&mut reader, &mut buffer, line_max).await {
                Ok(Some(line)) => line,
                Ok(None) => break,
                Err(_) => break,
            };
            let Ok(message) = decode_frame_limited(&line, line_max) else {
                // Oversized or malformed frame: stop reading and fail pending calls.
                break;
            };
            if let Some(event) = message.event.clone() {
                handle_event_message(&message, &event, &streams, &events);
                continue;
            }
            let Some(id) = message.id else {
                continue;
            };
            if let Some(route) = streams
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .remove(&id)
            {
                let outcome = if let Some(error) = message.error {
                    Err(error.message)
                } else {
                    Ok(message.result.unwrap_or(Value::Null))
                };
                let _ = route.tx.send(StreamFrame::End(outcome));
                continue;
            }
            let waiter = pending
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .remove(&id);
            if let Some(waiter) = waiter {
                let outcome = if let Some(error) = message.error {
                    Err(BunError::Host(error.message))
                } else {
                    Ok(message.result.unwrap_or(Value::Null))
                };
                let _ = waiter.send(outcome);
            }
        }
        alive.store(false, Ordering::SeqCst);
        fail_all(&pending, &streams, "plugin host closed stdout");
    })
}

fn handle_event_message(
    message: &PluginMessage,
    event: &str,
    streams: &Arc<Mutex<HashMap<u64, StreamRoute>>>,
    events: &broadcast::Sender<BaseEvent>,
) {
    if event == "head" || event == "chunk" {
        let Some(id) = message
            .id
            .or_else(|| message.field("id").and_then(Value::as_u64))
        else {
            return;
        };
        let route = streams
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get(&id)
            .map(|route| (route.tx.clone(), route.window.clone()));
        let Some((tx, window)) = route else {
            return;
        };
        if event == "head" {
            let status = message
                .field("status")
                .and_then(Value::as_u64)
                .and_then(|value| u16::try_from(value).ok())
                .unwrap_or(200);
            let mut headers = BTreeMap::new();
            if let Some(map) = message.field("headers").and_then(Value::as_object) {
                for (key, value) in map {
                    if let Some(text) = value.as_str() {
                        headers.insert(key.clone(), text.to_string());
                    }
                }
            }
            let _ = tx.send(StreamFrame::Head { status, headers });
        } else {
            let data = message
                .field("data")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let bytes = base64_decoded_len(&data) as u32;
            let allowed = window
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .try_consume(bytes)
                .is_ok();
            if !allowed {
                let _ = tx.send(StreamFrame::End(Err(
                    "host exceeded streaming credit window".to_string(),
                )));
                streams
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .remove(&id);
                return;
            }
            let _ = tx.send(StreamFrame::Chunk { data, bytes });
        }
        return;
    }
    if let Ok(value) = serde_json::to_value(message)
        && let Ok(parsed) = parse_base_event(&value)
    {
        let _ = events.send(parsed);
    }
}

fn fail_all(pending: &PendingMap, streams: &StreamMap, reason: &str) {
    let mut pending_map = pending.lock().unwrap_or_else(|error| error.into_inner());
    for (_, waiter) in pending_map.drain() {
        let _ = waiter.send(Err(BunError::HostGone(reason.to_string())));
    }
    drop(pending_map);
    let mut stream_map = streams.lock().unwrap_or_else(|error| error.into_inner());
    for (_, route) in stream_map.drain() {
        let _ = route.tx.send(StreamFrame::End(Err(reason.to_string())));
    }
}

async fn read_bounded_line<R: AsyncRead + Unpin>(
    reader: &mut R,
    buffer: &mut Vec<u8>,
    max_bytes: usize,
) -> std::io::Result<Option<Vec<u8>>> {
    loop {
        if let Some(position) = buffer.iter().position(|&byte| byte == b'\n') {
            let line: Vec<u8> = buffer.drain(..=position).collect();
            return Ok(Some(line));
        }
        if buffer.len() > max_bytes {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "host line exceeds limit",
            ));
        }
        let mut chunk = [0u8; 8192];
        let read = reader.read(&mut chunk).await?;
        if read == 0 {
            if buffer.is_empty() {
                return Ok(None);
            }
            let line = std::mem::take(buffer);
            return Ok(Some(line));
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
}

fn spawn_stderr(
    mut stderr: tokio::process::ChildStderr,
    tail: Arc<Mutex<VecDeque<String>>>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 4096];
        while let Ok(read) = stderr.read(&mut chunk).await {
            if read == 0 {
                break;
            }
            buffer.extend_from_slice(&chunk[..read]);
            while let Some(position) = buffer.iter().position(|&byte| byte == b'\n') {
                let line: Vec<u8> = buffer.drain(..=position).collect();
                let text = String::from_utf8_lossy(&line).trim().to_string();
                if !text.is_empty() {
                    let mut tail = tail.lock().unwrap_or_else(|error| error.into_inner());
                    tail.push_back(text);
                    while tail.len() > 50 {
                        tail.pop_front();
                    }
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_length_accounting_matches_padding() {
        assert_eq!(base64_decoded_len(""), 0);
        assert_eq!(base64_decoded_len("aGk="), 2);
        assert_eq!(base64_decoded_len("aGVsbG8="), 5);
        assert_eq!(base64_decoded_len("YQ=="), 1);
        assert_eq!(base64_decoded_len("YWJj"), 3);
    }

    #[test]
    fn kills_detached_processes_sharing_host_token() {
        let token = format!("unit-test-{}", now_epoch_ms());
        let mut child = std::process::Command::new("sleep")
            .arg("60")
            .env("MAGPIE_PLUGIN_HOST_TOKEN", &token)
            .spawn()
            .expect("spawn sleep");
        std::thread::sleep(Duration::from_millis(50));
        kill_token_orphans(&token);
        let mut exited = false;
        for _ in 0..20 {
            if let Ok(Some(_)) = child.try_wait() {
                exited = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        if !exited {
            let _ = child.kill();
            let _ = child.wait();
        }
        assert!(
            exited,
            "detached process with host token must be terminated"
        );
    }

    #[test]
    fn defaults_match_phase_two_policy() {
        let config = HostConfig::new("/tmp/isolated");
        assert_eq!(config.idle_timeout, Duration::from_secs(300));
        assert_eq!(config.rss_threshold_bytes, 256 * 1024 * 1024);
        assert_eq!(config.line_max, 32 * 1024 * 1024);
        assert_eq!(config.initial_window, 512 * 1024);
    }
}
