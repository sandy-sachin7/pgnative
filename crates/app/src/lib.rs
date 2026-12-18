//! Application orchestration: Command/Event channels, state machines, local SQLite
//! migrations, OS keychain helpers, and the Rune desktop UI (`PgnativeApp`).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use parking_lot::RwLock;
use pgnative_db::connection::{
    parse_connection_url, ssl_mode_from_str, ConnectionConfig, ConnectionId, ConnectionState,
    QueryId, TxState,
};
use pgnative_results::store::{ResultStore, StoreConfig};
use pgnative_results::value::{CellValue, Row};
use pgnative_results::viewport::ViewportState;
use pgnative_schema::completion::CompletionEngine;
use pgnative_schema::model::SchemaModel;
use rune::{
    col, el, icon, row, spacer, text, App, AppSpec, Color, ColorScheme, Cursor, Cx, El, Key,
    KeyEvent, TextEdit, TextStyle, Tx, Waker,
};
use rune_kit::{root, Button, ButtonVariant, ControlSize, Dialog};
use secrecy::SecretString;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Commands / Events
// ---------------------------------------------------------------------------

/// UI to App commands.
#[derive(Debug, Clone)]
pub enum AppCommand {
    /// Connect using a saved connection id from SQLite + OS keychain.
    Connect {
        /// Saved connection id.
        id: ConnectionId,
    },
    /// Direct connect with explicit config (bypasses SQLite lookup).
    ConnectDirect {
        /// Connection configuration.
        config: ConnectionConfig,
        /// Optional ephemeral password.
        password: Option<SecretString>,
    },
    /// Disconnect an active connection.
    Disconnect {
        /// Active connection id.
        id: ConnectionId,
    },
    /// Resolve an open transaction, then disconnect.
    ///
    /// Sent from the disconnect-decision dialog: `commit` runs `COMMIT`,
    /// otherwise `ROLLBACK`. A failed `COMMIT` keeps the session alive so the
    /// user can retry.
    ResolveTransaction {
        /// Active connection id.
        id: ConnectionId,
        /// True to commit before disconnecting, false to roll back.
        commit: bool,
    },
    /// Execute SQL from an editor tab against a connection.
    Execute {
        /// Source editor tab id.
        tab: String,
        /// SQL query string.
        sql: String,
        /// Target connection id.
        connection: ConnectionId,
    },
    /// Cancel an in-flight query.
    Cancel {
        /// Running query id.
        query_id: QueryId,
    },
    /// Re-introspect database schema metadata.
    RefreshSchema {
        /// Target connection id.
        connection: ConnectionId,
    },
    /// Search local FTS query history (empty string returns recents).
    HistorySearch {
        /// Search query text.
        query: String,
    },
    /// Export buffered query rows to a file.
    Export {
        /// Source query id.
        query_id: QueryId,
        /// Output format.
        format: ExportFormat,
    },
}

/// Supported result export formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    /// Comma-separated values.
    Csv,
    /// JSON array of objects.
    Json,
    /// SQL `INSERT` statements.
    SqlInsert,
}

/// App to UI events (bounded channel).
#[derive(Debug, Clone)]
pub enum AppEvent {
    /// A connection transitioned to a new state.
    ConnectionStateChanged {
        /// Connection id.
        id: ConnectionId,
        /// Human-readable state name (`connected`, `disconnected`, etc.).
        state: String,
    },
    /// Incremental row count update for a streaming query.
    QueryProgress {
        /// Query id.
        query_id: QueryId,
        /// Total rows received so far.
        rows: u64,
    },
    /// A query reached a terminal state.
    QueryFinished {
        /// Query id.
        query_id: QueryId,
        /// True if completed without error.
        success: bool,
    },
    /// Fresh schema snapshot arrived for a connection.
    SchemaUpdated {
        /// Connection id.
        connection: ConnectionId,
        /// Immutable schema snapshot.
        model: Arc<SchemaModel>,
    },
    /// Export finished writing rows to disk.
    ExportProgress {
        /// Query whose buffered rows were written.
        query_id: QueryId,
        /// Number of rows written.
        written: u64,
        /// Destination file path.
        path: String,
    },
    /// Operational error from the async runtime.
    Error {
        /// Operation name (`connect`, `execute`, `query`, `export`, etc.).
        op: String,
        /// User-facing error message.
        message: String,
    },
    /// Disconnecting requires user choice on an open transaction.
    DisconnectRequiresDecision {
        /// Connection id with an active transaction.
        id: ConnectionId,
    },
    /// Persisted UI preferences loaded from SQLite.
    PreferencesRestored {
        /// Restored layout state.
        ui_state: crate::ui::layout::UiState,
    },
    /// Matching query history entries.
    HistoryResults {
        /// Matching SQL strings ordered by recency/rank.
        results: Vec<String>,
    },
}

/// Domain state separate from [`ui::layout::UiState`].
#[derive(Debug, Default)]
pub struct AppState {
    /// Active connections keyed by id.
    pub connections: HashMap<ConnectionId, ConnectionState>,
    /// Active query SQL text keyed by query id.
    pub queries: HashMap<QueryId, String>,
    /// Tracked transaction states for fast disconnect checks.
    pub tx: HashMap<ConnectionId, TxState>,
    /// Latest introspected schema snapshot.
    pub schema: RwLock<Option<Arc<SchemaModel>>>,
}

impl AppState {
    /// Create empty domain state.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Record the current transaction state for `id`.
    pub fn set_tx(&mut self, id: ConnectionId, tx: TxState) {
        self.tx.insert(id, tx);
    }

    /// Return the current transaction state for `id` (defaults to `Idle`).
    #[must_use]
    pub fn tx_state(&self, id: ConnectionId) -> TxState {
        self.tx.get(&id).copied().unwrap_or(TxState::Idle)
    }

    /// Replace the cached schema snapshot.
    pub fn set_schema(&self, model: SchemaModel) {
        *self.schema.write() = Some(Arc::new(model));
    }

    /// Return true when disconnecting `id` requires an explicit commit/rollback choice.
    #[must_use]
    pub fn disconnect_requires_decision(&self, id: ConnectionId) -> bool {
        self.tx_state(id).is_active()
    }
}

/// Async Tokio command runtime.
pub mod runtime;
/// Rune view layer (pure rendering, no SQL/I/O).
pub mod ui;

/// Bounded command/event channel bundle shared between UI and runtime.
pub struct AppController {
    /// Command sender (UI -> runtime).
    pub cmd_tx: Sender<AppCommand>,
    /// Command receiver (consumed by runtime).
    pub cmd_rx: Receiver<AppCommand>,
    /// Event sender (runtime -> UI).
    pub event_tx: Sender<AppEvent>,
    /// Event receiver (drained by UI).
    pub event_rx: Receiver<AppEvent>,
    /// Shared domain state.
    pub state: Arc<RwLock<AppState>>,
}

impl AppController {
    /// Create a controller with bounded (256) command and event channels.
    #[must_use]
    pub fn new() -> Self {
        let (cmd_tx, cmd_rx) = crossbeam_channel::bounded(256);
        let (event_tx, event_rx) = crossbeam_channel::bounded(256);
        Self {
            cmd_tx,
            cmd_rx,
            event_tx,
            event_rx,
            state: Arc::new(RwLock::new(AppState::new())),
        }
    }

    /// Enqueue a command without blocking the UI thread.
    pub fn send_command(&self, cmd: AppCommand) {
        if let Err(crossbeam_channel::TrySendError::Full(_)) = self.cmd_tx.try_send(cmd) {
            tracing::warn!("cmd channel full: dropping command");
        }
    }

    /// Drain all pending events without blocking.
    #[must_use]
    pub fn drain_events(&self) -> Vec<AppEvent> {
        let mut out = vec![];
        while let Ok(ev) = self.event_rx.try_recv() {
            out.push(ev);
        }
        out
    }

    /// Non-blocking receive of the next command.
    #[must_use]
    pub fn try_recv_command(&self) -> Option<AppCommand> {
        self.cmd_rx.try_recv().ok()
    }

    /// Emit an event without blocking.
    pub fn emit(&self, ev: AppEvent) {
        let _ = self.event_tx.try_send(ev);
    }
}

impl Default for AppController {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Storage: SQLite path + versioned migrations
// ---------------------------------------------------------------------------

/// Current app DB schema version.
pub const APP_DB_VERSION: i32 = 2;

/// Resolve platform-appropriate app DB path via `directories`.
///
/// Falls back to temp dir on failure so tests and CI never panic.
#[must_use]
pub fn app_db_path() -> PathBuf {
    if let Some(proj) = directories::ProjectDirs::from("com", "pgnative", "pgnative") {
        let dir = proj.data_dir().to_path_buf();
        let _ = std::fs::create_dir_all(&dir);
        dir.join("pgnative.db")
    } else {
        std::env::temp_dir().join("pgnative.db")
    }
}

/// Open (or create) the app SQLite DB and run versioned migrations.
///
/// # Errors
///
/// Returns any SQLite open or migration error.
pub fn open_app_db(path: &std::path::Path) -> Result<rusqlite::Connection, rusqlite::Error> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let conn = rusqlite::Connection::open(path)?;
    migrate(&conn)?;
    Ok(conn)
}

/// Run additive versioned migrations in order until [`APP_DB_VERSION`].
///
/// # Errors
///
/// Returns any SQLite error encountered during migration.
pub fn migrate(conn: &rusqlite::Connection) -> Result<(), rusqlite::Error> {
    conn.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON;",
    )?;
    let version: i32 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap_or(0);

    if version < 1 {
        conn.execute("BEGIN", [])?;
        let res: Result<(), rusqlite::Error> = (|| {
            pgnative_storage::connections::init(conn).map_err(|e| match e {
                pgnative_storage::connections::StoreError::Rusqlite(inner) => inner,
            })?;
            pgnative_storage::history::init(conn).map_err(|e| match e {
                pgnative_storage::history::HistoryError::Rusqlite(inner) => inner,
            })?;
            pgnative_storage::editor_state::init(conn).map_err(|e| match e {
                pgnative_storage::editor_state::EditorError::Rusqlite(inner) => inner,
            })?;
            pgnative_storage::preferences::init(conn).map_err(|e| match e {
                pgnative_storage::preferences::PrefError::Rusqlite(inner) => inner,
                pgnative_storage::preferences::PrefError::Json(_) => {
                    rusqlite::Error::InvalidParameterName("json".into())
                }
            })?;
            conn.execute("PRAGMA user_version=1", [])?;
            Ok(())
        })();
        match res {
            Ok(()) => {
                conn.execute("COMMIT", [])?;
            }
            Err(e) => {
                let _ = conn.execute("ROLLBACK", []);
                return Err(e);
            }
        }
    }
    if version < 2 {
        conn.execute("BEGIN", [])?;
        let res: Result<(), rusqlite::Error> = (|| {
            let has_updated: bool = conn
                .prepare("SELECT sql FROM sqlite_master WHERE type='table' AND name='connections'")
                .ok()
                .and_then(|mut s| {
                    s.query_row([], |r| r.get::<_, Option<String>>(0))
                        .ok()
                        .flatten()
                })
                .is_some_and(|sql| sql.contains("updated_at"));
            if !has_updated {
                let _ = conn.execute(
                    "ALTER TABLE connections ADD COLUMN updated_at INTEGER DEFAULT NULL",
                    [],
                );
            }
            let _ = conn.execute(
                "CREATE INDEX IF NOT EXISTS idx_history_connection ON history(connection_id)",
                [],
            );
            let _ = conn.execute(
                "CREATE INDEX IF NOT EXISTS idx_history_executed_at ON history(executed_at DESC)",
                [],
            );
            conn.execute("PRAGMA user_version=2", [])?;
            Ok(())
        })();
        match res {
            Ok(()) => {
                conn.execute("COMMIT", [])?;
            }
            Err(e) => {
                let _ = conn.execute("ROLLBACK", []);
                return Err(e);
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Keyring integration
// ---------------------------------------------------------------------------

/// Build a [`ConnectionConfig`] + password from the connection form.
///
/// URL-first: when `form.url` is non-empty it is parsed via
/// [`parse_connection_url`]; an explicitly typed password overrides the one
/// embedded in the URL. Never logs secrets.
fn build_connection_from_form(
    form: &crate::ui::connections::ConnectionForm,
) -> Result<(ConnectionConfig, Option<SecretString>), String> {
    if !form.url.trim().is_empty() {
        let (mut cfg, url_pw) = parse_connection_url(&form.url)?;
        if !form.password.is_empty() {
            return Ok((cfg, Some(SecretString::new(form.password.clone().into()))));
        }
        if !form.name.trim().is_empty() {
            cfg.name = form.name.trim().to_string();
        }
        return Ok((cfg, url_pw));
    }
    if form.dbname.trim().is_empty() {
        return Err("Database is required (or paste a connection URL).".to_string());
    }
    let name = if form.name.trim().is_empty() {
        if form.username.trim().is_empty() {
            format!("{}/{}", form.host.trim(), form.dbname.trim())
        } else {
            format!(
                "{}@{}/{}",
                form.username.trim(),
                form.host.trim(),
                form.dbname.trim()
            )
        }
    } else {
        form.name.trim().to_string()
    };
    let password = if form.password.is_empty() {
        None
    } else {
        Some(SecretString::new(form.password.clone().into()))
    };
    Ok((
        ConnectionConfig {
            id: ConnectionId(Uuid::new_v4()),
            name,
            host: form.host.trim().to_string(),
            port: form.port,
            dbname: form.dbname.trim().to_string(),
            username: form.username.trim().to_string(),
            ssl_mode: ssl_mode_from_str(&form.ssl_mode),
            ssl_root_cert: None,
            ssh_tunnel: None,
        },
        password,
    ))
}

/// Persist a connection's non-secret config to SQLite and its password to the OS keychain.
fn persist_connection(cfg: &ConnectionConfig, password: Option<&SecretString>) {
    let saved = pgnative_storage::connections::SavedConnection {
        id: cfg.id.0.to_string(),
        name: cfg.name.clone(),
        host: cfg.host.clone(),
        port: cfg.port,
        dbname: cfg.dbname.clone(),
        username: cfg.username.clone(),
        ssl_mode: cfg.ssl_mode.to_string(),
    };
    match open_app_db(&app_db_path()) {
        Ok(conn) => {
            if let Err(e) = pgnative_storage::connections::upsert(&conn, &saved) {
                tracing::warn!("persist connection: {e}");
            }
        }
        Err(e) => tracing::warn!("persist connection (open db): {e}"),
    }
    if let Some(pw) = password {
        if let Err(e) = store_password(cfg.id, pw.clone()) {
            tracing::warn!("persist connection (keychain unavailable): {e}");
        }
    }
}

/// Resolve password for a connection from the OS keychain.
#[must_use]
pub fn resolve_password(id: ConnectionId) -> Option<SecretString> {
    pgnative_storage::keychain::get_password(id.0).ok()
}

/// Persist password to OS keychain.
///
/// # Errors
///
/// Returns any keychain backend error.
pub fn store_password(
    id: ConnectionId,
    password: SecretString,
) -> Result<(), pgnative_storage::keychain::KeychainError> {
    pgnative_storage::keychain::set_password(id.0, password)
}

/// Remove password from keychain on connection deletion.
///
/// # Errors
///
/// Returns any keychain backend error.
pub fn delete_password(id: ConnectionId) -> Result<(), pgnative_storage::keychain::KeychainError> {
    pgnative_storage::keychain::delete_password(id.0)
}

// ---------------------------------------------------------------------------
// Rune UI Application State
// ---------------------------------------------------------------------------

/// Top-level Rune application state wiring explorer, editor, results,
/// connections, history, and transaction dialogs.
#[allow(clippy::struct_excessive_bools)]
pub struct PgnativeApp {
    /// Command/event controller shared with the Tokio runtime.
    pub controller: AppController,
    /// Persisted UI layout and filter state.
    pub ui_state: crate::ui::layout::UiState,
    /// Virtualized results viewport state.
    pub viewport: ViewportState,
    /// Active visual theme (dark or light).
    pub theme: crate::ui::theme::Theme,
    /// Optional explicit user theme override (`None` follows system / `--theme`).
    pub theme_override: Option<bool>,
    /// Current schema snapshot for explorer and completions.
    pub schema: Option<Arc<SchemaModel>>,
    /// Open SQL editor tabs keyed by tab id.
    pub editor_tabs: HashMap<String, crate::ui::editor::EditorTab>,
    /// Stable tab display order.
    pub tab_order: Vec<String>,
    /// Currently active editor tab id.
    pub active_tab: Option<String>,
    /// Explorer filter text edit buffer.
    pub explorer_filter: TextEdit,
    /// Schema names explicitly collapsed by the user.
    pub collapsed_schemas: HashSet<String>,
    /// Relation keys (`schema.name`) explicitly expanded by the user.
    pub expanded_relations: HashSet<String>,
    /// Whether the functions section in the explorer is expanded.
    pub functions_expanded: bool,
    /// Current history search query string.
    pub history_query: String,
    /// History search text edit buffer.
    pub history_edit: TextEdit,
    /// History search result snippets.
    pub history_results: Vec<String>,
    /// Plain connection form snapshot.
    pub connection_form: crate::ui::connections::ConnectionForm,
    /// Interactive Rune text edit buffers for the connection form.
    pub connection_edits: crate::ui::connections::ConnectionFormEdits,
    /// Whether the bottom connections drawer is open.
    pub connections_open: bool,
    /// Whether the left schema explorer sidebar is visible.
    pub explorer_open: bool,
    /// Whether the right history panel is visible.
    pub history_open: bool,
    /// Currently selected 0-based row index in the results grid.
    pub selected_row: Option<usize>,
    /// Last connection error, shown inline in the connections drawer.
    pub connect_error: Option<String>,
    /// Last query or transaction error, shown above the results grid.
    pub query_error: Option<String>,
    /// Active connection id targeted by Run and Refresh Schema.
    pub active_connection: Option<ConnectionId>,
    /// Display name snapshot for the top bar status pill.
    pub active_connection_name: Option<String>,
    /// In-flight streaming query id.
    pub active_query: Option<QueryId>,
    /// Connection awaiting a commit/rollback/keep-open decision before disconnect.
    pub pending_disconnect: Option<ConnectionId>,
    /// Most recent finished query id (export target).
    pub last_completed_query: Option<QueryId>,
    /// Result of the last export operation.
    pub export_status: Option<String>,
    /// Shared bounded result store populated by the async execution layer.
    pub store: Arc<RwLock<ResultStore>>,
    completion_cache: RefCell<Option<(usize, Arc<CompletionEngine>)>>,
    runtime_handle: Option<tokio::task::JoinHandle<()>>,
    last_editor_persist: Instant,
}

impl Default for PgnativeApp {
    fn default() -> Self {
        Self::new()
    }
}

impl PgnativeApp {
    /// Construct initial application state without performing blocking I/O.
    #[must_use]
    pub fn new() -> Self {
        let theme = crate::ui::theme::Theme::dark();
        let ui_state = crate::ui::layout::UiState::default();
        let store = Arc::new(RwLock::new(ResultStore::new(StoreConfig::default())));
        let controller = AppController::new();

        let mut editor_tabs = HashMap::new();
        let starter_sql = "-- Open Connections to connect, then press Ctrl+Enter to run\nSELECT 1;";
        let first_tab = crate::ui::editor::EditorTab::with_content("tab-1", starter_sql);
        editor_tabs.insert("tab-1".to_string(), first_tab);

        let connection_form = crate::ui::connections::ConnectionForm::default();
        let connection_edits =
            crate::ui::connections::ConnectionFormEdits::from_form(&connection_form);

        Self {
            controller,
            ui_state,
            viewport: ViewportState::default(),
            theme,
            theme_override: None,
            schema: None,
            editor_tabs,
            tab_order: vec!["tab-1".to_string()],
            active_tab: Some("tab-1".to_string()),
            explorer_filter: TextEdit::default(),
            collapsed_schemas: HashSet::new(),
            expanded_relations: HashSet::new(),
            functions_expanded: false,
            history_query: String::new(),
            history_edit: TextEdit::default(),
            history_results: Vec::new(),
            connection_form,
            connection_edits,
            connections_open: false,
            explorer_open: true,
            history_open: true,
            selected_row: None,
            connect_error: None,
            query_error: None,
            active_connection: None,
            active_connection_name: None,
            active_query: None,
            pending_disconnect: None,
            last_completed_query: None,
            export_status: None,
            store,
            completion_cache: RefCell::new(None),
            runtime_handle: None,
            last_editor_persist: Instant::now()
                .checked_sub(Duration::from_secs(1))
                .unwrap_or_else(Instant::now),
        }
    }

    /// Start the Tokio `AppRuntime` and event wakeup bridge when a Tokio runtime is active.
    pub fn start_runtime(&mut self, waker: Waker) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };

        let (_dummy_tx, dummy_rx) = crossbeam_channel::bounded::<AppCommand>(256);
        let cmd_rx = std::mem::replace(&mut self.controller.cmd_rx, dummy_rx);

        // Route runtime events through a wakeup bridge so Rune sleeps at 0% CPU when idle.
        let (raw_ev_tx, raw_ev_rx) = crossbeam_channel::bounded::<AppEvent>(256);
        let ui_ev_tx = self.controller.event_tx.clone();
        let state = Arc::clone(&self.controller.state);
        let store_clone = Arc::clone(&self.store);

        let rt_handle =
            crate::runtime::spawn_runtime(cmd_rx, raw_ev_tx.clone(), store_clone, state);

        handle.spawn_blocking(move || {
            while let Ok(ev) = raw_ev_rx.recv() {
                let _ = ui_ev_tx.try_send(ev);
                waker();
            }
        });

        self.runtime_handle = Some(handle.spawn(async move {
            let _ = rt_handle.await;
        }));

        // Load persisted UI state off the UI thread.
        handle.spawn_blocking(move || {
            if let Ok(conn) = open_app_db(&app_db_path()) {
                if let Ok(Some(v)) = pgnative_storage::preferences::get(&conn, "ui_state") {
                    if let Ok(restored) = serde_json::from_value::<crate::ui::layout::UiState>(v) {
                        let _ = raw_ev_tx
                            .try_send(AppEvent::PreferencesRestored { ui_state: restored });
                    }
                }
            }
        });

        if self.history_results.is_empty() {
            self.controller.send_command(AppCommand::HistorySearch {
                query: String::new(),
            });
        }
    }

    /// Drain all pending [`AppEvent`]s and return `true` if any state changed.
    pub fn poll_events(&mut self) -> bool {
        let events = self.controller.drain_events();
        if events.is_empty() {
            return false;
        }
        for ev in events {
            match ev {
                AppEvent::SchemaUpdated { model, .. } => {
                    self.schema = Some(model);
                }
                AppEvent::ConnectionStateChanged { id, state } => {
                    if state == "connected" {
                        self.connect_error = None;
                        self.active_connection = Some(id);
                    }
                    if state == "disconnected" {
                        if self.active_connection == Some(id) {
                            self.active_connection = None;
                            self.active_connection_name = None;
                        }
                        if self.pending_disconnect == Some(id) {
                            self.pending_disconnect = None;
                        }
                    }
                    tracing::info!(state = %state, "connection state");
                }
                AppEvent::Error { op, message } => {
                    if op == "history" {
                        if message.is_empty() {
                            self.history_results.clear();
                        } else {
                            self.history_results =
                                message.split("\n---\n").map(ToOwned::to_owned).collect();
                        }
                    } else {
                        if op == "connect" {
                            self.connect_error = Some(message.clone());
                        }
                        if op == "export" {
                            self.export_status = Some(message.clone());
                        }
                        if op == "execute" || op == "query" || op == "commit" || op == "rollback" {
                            self.query_error = Some(message.clone());
                        }
                        tracing::warn!(op = %op, message = %message, "app error");
                    }
                }
                AppEvent::DisconnectRequiresDecision { id } => {
                    self.pending_disconnect = Some(id);
                }
                AppEvent::PreferencesRestored { ui_state } => {
                    self.explorer_filter.replace_text(&ui_state.search);
                    self.ui_state = ui_state;
                }
                AppEvent::HistoryResults { results } => {
                    self.history_results = results;
                }
                AppEvent::QueryProgress { query_id, .. } => {
                    self.active_query = Some(query_id);
                    self.last_completed_query = None;
                    self.query_error = None;
                    self.selected_row = None;
                }
                AppEvent::QueryFinished {
                    query_id, success, ..
                } => {
                    if self.active_query == Some(query_id) {
                        self.active_query = None;
                    }
                    if success {
                        self.last_completed_query = Some(query_id);
                        self.query_error = None;
                    }
                }
                AppEvent::ExportProgress { written, path, .. } => {
                    self.export_status = Some(format!("Exported {written} rows to {path}"));
                }
            }
        }
        true
    }

    /// Sync [`Self::connection_form`] from the Rune text edit buffers.
    pub fn sync_connection_form_from_edits(&mut self) {
        self.connection_form = self
            .connection_edits
            .to_form(&self.connection_form.ssl_mode);
    }

    /// Validate form fields, persist non-secret config off-thread, and dispatch `ConnectDirect`.
    pub fn connect_from_form(&mut self) {
        self.sync_connection_form_from_edits();
        let display_name = if self.connection_form.name.trim().is_empty() {
            format!(
                "{} / {}",
                self.connection_form.host.trim(),
                self.connection_form.dbname.trim()
            )
        } else {
            self.connection_form.name.trim().to_owned()
        };
        match build_connection_from_form(&self.connection_form) {
            Ok((cfg, password)) => {
                self.connect_error = None;
                self.active_connection_name = Some(display_name);
                let cfg_for_persist = cfg.clone();
                let pw_for_persist = password.clone();
                let persist = move || persist_connection(&cfg_for_persist, pw_for_persist.as_ref());
                if let Ok(h) = tokio::runtime::Handle::try_current() {
                    h.spawn_blocking(persist);
                } else {
                    std::thread::spawn(persist);
                }
                self.controller.send_command(AppCommand::ConnectDirect {
                    config: cfg,
                    password,
                });
            }
            Err(e) => {
                self.connect_error = Some(e);
            }
        }
    }

    /// Dispatch a disconnect command for `id`.
    pub fn request_disconnect(&mut self, id: ConnectionId) {
        self.controller.send_command(AppCommand::Disconnect { id });
    }

    /// Create and focus a new SQL editor tab.
    pub fn create_new_tab(&mut self) {
        let mut next_num = self.tab_order.len() + 1;
        while self.editor_tabs.contains_key(&format!("tab-{next_num}")) {
            next_num += 1;
        }
        let id = format!("tab-{next_num}");
        self.editor_tabs
            .insert(id.clone(), crate::ui::editor::EditorTab::new(id.clone()));
        self.tab_order.push(id.clone());
        self.active_tab = Some(id.clone());
        self.ui_state.active_tab = Some(id);
    }

    /// Close an editor tab when more than one tab is open, switching focus to an adjacent tab.
    pub fn close_tab(&mut self, tab_id: &str) {
        if self.tab_order.len() <= 1 {
            return;
        }
        let Some(pos) = self.tab_order.iter().position(|id| id == tab_id) else {
            return;
        };
        self.tab_order.remove(pos);
        self.editor_tabs.remove(tab_id);
        if self.active_tab.as_deref() == Some(tab_id) {
            let next_idx = pos.min(self.tab_order.len().saturating_sub(1));
            let next_id = self.tab_order.get(next_idx).cloned();
            self.active_tab.clone_from(&next_id);
            self.ui_state.active_tab = next_id;
        }
    }

    /// Load a quick preview query for `schema.relation` into the active tab and run it if connected.
    pub fn quick_select_relation(&mut self, schema: &str, relation: &str) {
        let sql = format!("SELECT *\nFROM {schema}.{relation}\nLIMIT 50;");
        self.load_history_entry(&sql);
    }

    /// Sync active tab text/caret and debounce SQLite persistence off the UI thread.
    pub fn on_editor_changed(&mut self, tab_id: &str) {
        let Some(tab) = self.editor_tabs.get_mut(tab_id) else {
            return;
        };
        tab.sync_from_edit();

        let now = Instant::now();
        let debounce = Duration::from_millis(350);
        if now.duration_since(self.last_editor_persist) < debounce {
            return;
        }
        self.last_editor_persist = now;

        let tab_id_clone = tab.id.clone();
        let content_clone = tab.content.clone();
        let cursor_clone = tab.cursor;
        let persist = move || {
            if let Ok(conn) = open_app_db(&app_db_path()) {
                let _ = pgnative_storage::editor_state::upsert(
                    &conn,
                    &pgnative_storage::editor_state::EditorTab {
                        tab_id: tab_id_clone,
                        connection_id: None,
                        content: content_clone,
                        cursor: cursor_clone,
                        selection: None,
                    },
                );
            }
        };
        if let Ok(h) = tokio::runtime::Handle::try_current() {
            h.spawn_blocking(persist);
        } else {
            std::thread::spawn(persist);
        }
    }

    /// Execute the active tab's SQL against the active connection.
    pub fn execute_active_tab(&mut self) {
        let Some(tab_id) = self.active_tab.clone() else {
            return;
        };
        let Some(tab) = self.editor_tabs.get(&tab_id) else {
            return;
        };
        let Some(conn_id) = self.active_connection else {
            self.query_error = Some("Not connected. Open Connections to connect first.".into());
            return;
        };
        self.selected_row = None;
        self.controller.send_command(AppCommand::Execute {
            tab: tab.id.clone(),
            sql: tab.content.clone(),
            connection: conn_id,
        });
    }

    /// Cancel the currently streaming query, if any.
    pub fn cancel_active_query(&mut self) {
        if let Some(qid) = self.active_query {
            self.controller
                .send_command(AppCommand::Cancel { query_id: qid });
        }
    }

    /// Load a SQL query from history into the active tab and re-run it if connected.
    pub fn load_history_entry(&mut self, sql: &str) {
        let tab_id = if let Some(id) = self.active_tab.clone() {
            id
        } else {
            self.create_new_tab();
            self.active_tab
                .clone()
                .unwrap_or_else(|| "tab-1".to_string())
        };
        if let Some(tab) = self.editor_tabs.get_mut(&tab_id) {
            tab.set_content(sql);
        }
        if let Some(conn_id) = self.active_connection {
            self.controller.send_command(AppCommand::Execute {
                tab: tab_id,
                sql: sql.to_owned(),
                connection: conn_id,
            });
        }
    }

    /// Splice a chosen completion item over the typed prefix before `cursor_bytes`.
    pub fn apply_completion(
        &mut self,
        tab_id: &str,
        cursor_bytes: usize,
        prefix_len: usize,
        insert: &str,
    ) {
        let Some(tab) = self.editor_tabs.get_mut(tab_id) else {
            return;
        };
        let end = cursor_bytes.min(tab.content.len());
        let start = end.saturating_sub(prefix_len);
        if tab.content.get(start..end).is_some() {
            tab.content.replace_range(start..end, insert);
            let new_cursor = start + insert.len();
            tab.cursor = new_cursor;
            tab.edit.replace_text(&tab.content);
            tab.edit.set_caret(new_cursor);
        }
    }

    /// Return a cached [`CompletionEngine`] for `schema` (rebuilt only when schema changes).
    #[must_use]
    pub fn completion_engine_for(&self, schema: &SchemaModel) -> Arc<CompletionEngine> {
        let ptr = std::ptr::from_ref(schema) as usize;
        let mut cache = self.completion_cache.borrow_mut();
        if let Some((cached_ptr, engine)) = cache.as_ref() {
            if *cached_ptr == ptr {
                return Arc::clone(engine);
            }
        }
        let engine = Arc::new(CompletionEngine::new(schema));
        *cache = Some((ptr, Arc::clone(&engine)));
        engine
    }

    /// Toggle between dark and light themes and update native window chrome.
    pub fn toggle_theme(&mut self, tx: &mut Tx) {
        let next_dark = !self.theme.is_dark;
        self.theme_override = Some(next_dark);
        self.theme = if next_dark {
            crate::ui::theme::Theme::dark()
        } else {
            crate::ui::theme::Theme::light()
        };
        tx.set_color_scheme(if next_dark {
            ColorScheme::Dark
        } else {
            ColorScheme::Light
        });
    }

    fn tx_badge(&self, t: &crate::ui::theme::Theme) -> Option<(&'static str, Color)> {
        let state = self.controller.state.read();
        let in_tx = state.connections.values().any(|cs| {
            matches!(
                cs.tx_state(),
                Some(TxState::InTransaction { .. } | TxState::InFailedTransaction)
            )
        }) || state.tx.values().any(|tx| {
            matches!(
                tx,
                TxState::InTransaction { .. } | TxState::InFailedTransaction
            )
        });
        if !in_tx {
            return None;
        }
        let failed = state
            .connections
            .values()
            .any(|cs| matches!(cs.tx_state(), Some(TxState::InFailedTransaction)))
            || state
                .tx
                .values()
                .any(|tx| matches!(tx, TxState::InFailedTransaction));
        drop(state);
        if failed {
            Some(("TX ERR", t.danger))
        } else {
            Some(("TX", t.success))
        }
    }

    /// Root Rune view function.
    #[must_use]
    pub fn view(s: &Self, cx: &mut Cx<Self>) -> El {
        let is_dark = s.theme_override.unwrap_or_else(|| cx.system_dark());
        let t = if is_dark {
            crate::ui::theme::Theme::dark()
        } else {
            crate::ui::theme::Theme::light()
        };
        let k = t.kit();
        let mut layer: Vec<El> = Vec::new();

        // Top command bar
        let is_connected = s.active_connection.is_some();
        let conn_dot_color = if is_connected {
            t.success
        } else {
            t.text_faint
        };
        let conn_name = if is_connected {
            s.active_connection_name.as_deref().unwrap_or("Connected")
        } else {
            "Connect..."
        };
        let chevron_icon = if s.connections_open {
            &crate::ui::icons::CHEVRON_UP
        } else {
            &crate::ui::icons::CHEVRON_DOWN
        };

        let status_pill = row()
            .key("conn-status-pill")
            .h(28.0)
            .px(10.0)
            .gap(7.0)
            .center_y()
            .radius(999.0)
            .fill(if s.connections_open {
                t.accent_dim
            } else {
                t.elevated
            })
            .hover_fill(if s.connections_open {
                t.accent_dim
            } else {
                t.hover_surface
            })
            .border(
                1.0,
                if s.connections_open {
                    t.accent
                } else {
                    t.border
                },
            )
            .cursor(Cursor::Pointer)
            .role("button")
            .a11y_selected(s.connections_open)
            .label(format!("Connection: {conn_name}"))
            .hit()
            .on_press(|app: &mut Self| {
                app.connections_open = !app.connections_open;
            })
            .child(
                icon(&crate::ui::icons::DATABASE, 14.0)
                    .color(if is_connected { t.accent } else { t.text_faint })
                    .a11y_hidden(),
            )
            .child(
                el().size(7.0, 7.0)
                    .radius(3.5)
                    .fill(conn_dot_color)
                    .a11y_hidden(),
            )
            .child(
                text(conn_name)
                    .font(TextStyle::new(12.0, 500.0).lh(16.0))
                    .color(if is_connected {
                        t.text_primary
                    } else {
                        t.text_secondary
                    }),
            )
            .child(icon(chevron_icon, 12.0).color(t.text_faint).a11y_hidden());

        let brand = row()
            .key("brand-mark")
            .gap(7.0)
            .center_y()
            .child(
                row()
                    .size(22.0, 22.0)
                    .radius(5.0)
                    .center()
                    .fill(t.accent_dim)
                    .child(
                        icon(&crate::ui::icons::DATABASE, 13.0)
                            .color(t.accent)
                            .a11y_hidden(),
                    ),
            )
            .child(
                text("pgNative")
                    .font(TextStyle::new(13.5, 700.0).lh(18.0))
                    .color(t.text_primary),
            );

        let mut top_bar = row()
            .key("top-bar")
            .w_full()
            .h(44.0)
            .px(12.0)
            .gap(10.0)
            .center_y()
            .fill(t.panel)
            .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
            .child(brand)
            .child(el().w(1.0).h(16.0).fill(t.border).a11y_hidden())
            .child(status_pill);

        if let Some((badge_label, badge_color)) = s.tx_badge(&t) {
            top_bar = top_bar.child(
                row()
                    .key("tx-badge")
                    .h(24.0)
                    .px(8.0)
                    .gap(5.0)
                    .center_y()
                    .radius(999.0)
                    .fill(badge_color.alpha(0.16))
                    .border(1.0, badge_color.alpha(0.75))
                    .child(
                        el().size(6.0, 6.0)
                            .radius(3.0)
                            .fill(badge_color)
                            .a11y_hidden(),
                    )
                    .child(
                        text(badge_label)
                            .font(TextStyle::new(11.0, 700.0).mono().lh(14.0))
                            .color(badge_color),
                    ),
            );
        }

        let theme_label = if t.is_dark { "Light" } else { "Dark" };
        let theme_icon = if t.is_dark {
            &crate::ui::icons::SUN
        } else {
            &crate::ui::icons::MOON
        };

        top_bar = top_bar
            .child(spacer())
            .child(
                Button::new("Explorer")
                    .control_size(ControlSize::Small)
                    .icon(&crate::ui::icons::SIDEBAR_LEFT)
                    .skin(t.toolbar_toggle_skin(&k, s.explorer_open))
                    .pressed(s.explorer_open)
                    .on_press(|app: &mut Self| {
                        app.explorer_open = !app.explorer_open;
                    })
                    .build(&k),
            )
            .child(
                Button::new("History")
                    .control_size(ControlSize::Small)
                    .icon(&crate::ui::icons::SIDEBAR_RIGHT)
                    .skin(t.toolbar_toggle_skin(&k, s.history_open))
                    .pressed(s.history_open)
                    .on_press(|app: &mut Self| {
                        app.history_open = !app.history_open;
                    })
                    .build(&k),
            )
            .child(el().w(1.0).h(16.0).fill(t.border).a11y_hidden())
            .child(
                Button::new("Refresh")
                    .control_size(ControlSize::Small)
                    .icon(&crate::ui::icons::REFRESH)
                    .variant(ButtonVariant::Ghost)
                    .disabled(!is_connected)
                    .shortcut("F5")
                    .on_press(|app: &mut Self| {
                        if let Some(id) = app.active_connection {
                            app.controller
                                .send_command(AppCommand::RefreshSchema { connection: id });
                        }
                    })
                    .build(&k),
            )
            .child(
                Button::new(theme_label)
                    .control_size(ControlSize::Small)
                    .icon(theme_icon)
                    .variant(ButtonVariant::Ghost)
                    .on_press(|app: &mut Self, tx: &mut Tx| app.toggle_theme(tx))
                    .build(&k),
            );

        // Main horizontal workspace: Optional Explorer | Editor + Results | Optional History
        let (win_w, _) = cx.window_size();
        let sidebars_w = (if s.explorer_open { 257.0 } else { 0.0 })
            + (if s.history_open { 273.0 } else { 0.0 });
        let center_min_w = (win_w - sidebars_w).max(0.0);

        let center_col = col()
            .key("center-workspace")
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .h_full()
            .min_h(0.0)
            .child(crate::ui::editor::view_editor(s, &k, &mut layer))
            .child(crate::ui::results::view_results(s, &k, center_min_w));

        let v_divider = |key: &'static str| el().key(key).w(1.0).h_full().fill(t.border);

        let mut main_row = row()
            .key("main-workspace")
            .w_full()
            .grow(1.0)
            .shrink()
            .min_h(0.0);

        if s.explorer_open {
            main_row = main_row
                .child(crate::ui::explorer::view_explorer(s, &k))
                .child(v_divider("div-left"));
        }

        main_row = main_row.child(center_col);

        if s.history_open {
            main_row = main_row
                .child(v_divider("div-right"))
                .child(crate::ui::history_panel::view_history(s, &k));
        }

        let mut body = col()
            .key("app-shell")
            .w_full()
            .h_full()
            .fill(t.app_bg)
            .child(top_bar)
            .child(main_row);

        if s.connections_open {
            body = body.child(crate::ui::connections::view_connections(s, &k, &mut layer));
        }

        // Modal TX Disconnect Decision Dialog
        if let Some(id) = s.pending_disconnect {
            let footer = row()
                .key("tx-dialog-actions")
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    Button::new("Commit + disconnect")
                        .control_size(ControlSize::Regular)
                        .skin(t.primary_button_skin(&k))
                        .on_press(move |app: &mut Self| {
                            app.controller
                                .send_command(AppCommand::ResolveTransaction { id, commit: true });
                        })
                        .build(&k),
                )
                .child(
                    Button::new("Rollback + disconnect")
                        .control_size(ControlSize::Regular)
                        .skin(t.danger_button_skin(&k))
                        .on_press(move |app: &mut Self| {
                            app.controller
                                .send_command(AppCommand::ResolveTransaction { id, commit: false });
                        })
                        .build(&k),
                )
                .child(spacer())
                .child(
                    Button::new("Keep open")
                        .control_size(ControlSize::Regular)
                        .variant(ButtonVariant::Outline)
                        .on_press(|app: &mut Self| {
                            app.pending_disconnect = None;
                        })
                        .build(&k),
                );

            Dialog::alert("tx-disconnect-dialog", "Transaction active")
                .open(true)
                .width(460.0)
                .fit()
                .body_padded(true)
                .description(
                    "This connection has an open transaction. Commit or roll it back before disconnecting, or keep the session open.",
                )
                .footer(footer)
                .on_close(|app: &mut Self| {
                    app.pending_disconnect = None;
                })
                .build(&k, &mut layer);
        }

        root(body, layer)
    }
}

impl Drop for PgnativeApp {
    fn drop(&mut self) {
        if let Some(h) = self.runtime_handle.take() {
            h.abort();
        }
    }
}

/// Window-wide keyboard shortcuts: Ctrl/Cmd+Enter run, Esc dismiss/cancel, F5 refresh.
pub fn handle_key_capture(s: &mut PgnativeApp, ev: &KeyEvent, _tx: &mut Tx) -> bool {
    if (ev.mods.ctrl || ev.mods.cmd) && ev.key == Key::Enter {
        s.execute_active_tab();
        return true;
    }
    if ev.key == Key::Escape {
        if s.pending_disconnect.is_some() {
            s.pending_disconnect = None;
            return true;
        }
        if s.active_query.is_some() {
            s.cancel_active_query();
            return true;
        }
    }
    if ev.key == Key::Function(5) {
        if let Some(conn_id) = s.active_connection {
            s.controller.send_command(AppCommand::RefreshSchema {
                connection: conn_id,
            });
            return true;
        }
    }
    false
}

fn setup_app(s: &mut PgnativeApp, waker: Waker) {
    s.start_runtime(waker);
}

fn poll_app(s: &mut PgnativeApp, _now: f64, _tx: &mut Tx) -> bool {
    s.poll_events()
}

// ---------------------------------------------------------------------------
// Headless scenes for visual verification and snapshot testing
// ---------------------------------------------------------------------------

fn sample_schema() -> Arc<SchemaModel> {
    use pgnative_schema::model::build::Builder;
    use pgnative_schema::model::column::Column;
    use pgnative_schema::model::relation::{Function, PrimaryKey, Relation};
    use pgnative_schema::model::schema::Schema;
    use pgnative_schema::model::types::{Id, Nullability, Oid, RelationKind, ValueSource};

    let mut b = Builder::new();
    let t_int8 = Id(1);
    let t_text = Id(2);
    let t_bool = Id(3);
    let t_numeric = Id(4);
    let t_timestamptz = Id(5);
    let t_date = Id(6);
    b.add_type(t_int8, "bigint".into());
    b.add_type(t_text, "text".into());
    b.add_type(t_bool, "boolean".into());
    b.add_type(t_numeric, "numeric".into());
    b.add_type(t_timestamptz, "timestamptz".into());
    b.add_type(t_date, "date".into());

    let s_public = b.add_schema(Schema {
        id: Id(0),
        name: "public".into(),
        comment: None,
    });
    let s_analytics = b.add_schema(Schema {
        id: Id(1),
        name: "analytics".into(),
        comment: None,
    });

    let col_def = |id: u32, owner: u32, pos: u16, name: &str, ty: Id, nn: bool| Column {
        id: Id(id),
        owner: Id(owner),
        name: name.into(),
        position: pos,
        ty,
        nullability: if nn {
            Nullability::NotNull
        } else {
            Nullability::Nullable
        },
        has_default: false,
        default_expr: None,
        value_source: ValueSource::Stored,
    };

    let r_users = b.add_relation(Relation {
        id: Id(0),
        schema: s_public,
        oid: Oid(16384),
        name: "users".into(),
        kind: RelationKind::Table,
        columns: vec![
            col_def(0, 0, 1, "id", t_int8, true),
            col_def(1, 0, 2, "email", t_text, true),
            col_def(2, 0, 3, "full_name", t_text, false),
            col_def(3, 0, 4, "is_active", t_bool, true),
            col_def(4, 0, 5, "created_at", t_timestamptz, true),
        ],
        primary_key: Some(PrimaryKey {
            columns: vec![Id(0)],
            name: Some("users_pkey".into()),
        }),
        unique_keys: vec![],
        foreign_keys_out: vec![],
        foreign_keys_in: vec![],
        comment: None,
    });
    let _ = r_users;

    b.add_relation(Relation {
        id: Id(1),
        schema: s_public,
        oid: Oid(16385),
        name: "orders".into(),
        kind: RelationKind::Table,
        columns: vec![
            col_def(10, 1, 1, "id", t_int8, true),
            col_def(11, 1, 2, "user_id", t_int8, true),
            col_def(12, 1, 3, "status", t_text, true),
            col_def(13, 1, 4, "total_cents", t_int8, true),
            col_def(14, 1, 5, "placed_at", t_timestamptz, true),
        ],
        primary_key: Some(PrimaryKey {
            columns: vec![Id(10)],
            name: Some("orders_pkey".into()),
        }),
        unique_keys: vec![],
        foreign_keys_out: vec![],
        foreign_keys_in: vec![],
        comment: None,
    });

    b.add_relation(Relation {
        id: Id(2),
        schema: s_analytics,
        oid: Oid(16386),
        name: "daily_revenue".into(),
        kind: RelationKind::MaterializedView,
        columns: vec![
            col_def(20, 2, 1, "day", t_date, true),
            col_def(21, 2, 2, "order_count", t_int8, true),
            col_def(22, 2, 3, "gross_usd", t_numeric, true),
        ],
        primary_key: None,
        unique_keys: vec![],
        foreign_keys_out: vec![],
        foreign_keys_in: vec![],
        comment: None,
    });

    b.add_function(Function {
        id: Id(0),
        schema: s_public,
        name: "format_currency".into(),
        signature: "format_currency(amount numeric)".into(),
        return_type: "text".into(),
        is_procedure: false,
    });

    Arc::new(b.build())
}

fn populate_connected_state(s: &mut PgnativeApp) -> ConnectionId {
    let conn_id = ConnectionId(Uuid::new_v4());
    s.active_connection = Some(conn_id);
    s.active_connection_name = Some("prod-analytics (localhost / analytics)".into());
    s.schema = Some(sample_schema());
    s.expanded_relations.insert("public.users".into());
    s.history_results = vec![
        "SELECT id, email, full_name, is_active FROM public.users ORDER BY id LIMIT 25;".into(),
        "SELECT day, order_count, gross_usd FROM analytics.daily_revenue ORDER BY day DESC LIMIT 14;".into(),
        "SELECT status, count(*) AS orders FROM public.orders GROUP BY status;".into(),
    ];

    if let Some(tab) = s.editor_tabs.get_mut("tab-1") {
        tab.set_content(
            "SELECT u.id, u.email, u.full_name, u.is_active, count(o.id) AS orders\n\
             FROM public.users u\n\
             LEFT JOIN public.orders o ON o.user_id = u.id\n\
             GROUP BY u.id\n\
             ORDER BY u.id\n\
             LIMIT 25;",
        );
    }

    let mut store = s.store.write();
    store.clear();
    store.set_columns(vec![
        "id".into(),
        "email".into(),
        "full_name".into(),
        "is_active".into(),
        "orders".into(),
    ]);
    let rows = vec![
        Row::new(vec![
            CellValue::BigInt(1001),
            CellValue::Text(bytes::Bytes::from_static(b"ada@example.com")),
            CellValue::Text(bytes::Bytes::from_static(b"Ada Lovelace")),
            CellValue::Bool(true),
            CellValue::BigInt(14),
        ]),
        Row::new(vec![
            CellValue::BigInt(1002),
            CellValue::Text(bytes::Bytes::from_static(b"grace@example.com")),
            CellValue::Text(bytes::Bytes::from_static(b"Grace Hopper")),
            CellValue::Bool(true),
            CellValue::BigInt(9),
        ]),
        Row::new(vec![
            CellValue::BigInt(1003),
            CellValue::Text(bytes::Bytes::from_static(b"linus@example.com")),
            CellValue::Null,
            CellValue::Bool(true),
            CellValue::BigInt(3),
        ]),
        Row::new(vec![
            CellValue::BigInt(1004),
            CellValue::Text(bytes::Bytes::from_static(b"margaret@example.com")),
            CellValue::Text(bytes::Bytes::from_static(b"Margaret Hamilton")),
            CellValue::Bool(true),
            CellValue::BigInt(22),
        ]),
        Row::new(vec![
            CellValue::BigInt(1005),
            CellValue::Text(bytes::Bytes::from_static(b"ken@example.com")),
            CellValue::Text(bytes::Bytes::from_static(b"Ken Thompson")),
            CellValue::Bool(false),
            CellValue::BigInt(0),
        ]),
        Row::new(vec![
            CellValue::BigInt(1006),
            CellValue::Text(bytes::Bytes::from_static(b"barbara@example.com")),
            CellValue::Text(bytes::Bytes::from_static(b"Barbara Liskov")),
            CellValue::Bool(true),
            CellValue::BigInt(17),
        ]),
        Row::new(vec![
            CellValue::BigInt(1007),
            CellValue::Text(bytes::Bytes::from_static(b"donald@example.com")),
            CellValue::Text(bytes::Bytes::from_static(b"Donald Knuth")),
            CellValue::Bool(true),
            CellValue::BigInt(5),
        ]),
        Row::new(vec![
            CellValue::BigInt(1008),
            CellValue::Text(bytes::Bytes::from_static(b"radia@example.com")),
            CellValue::Text(bytes::Bytes::from_static(b"Radia Perlman")),
            CellValue::Bool(true),
            CellValue::BigInt(11),
        ]),
    ];
    store.push_batch(rows);
    store.complete();
    drop(store);

    s.last_completed_query = Some(QueryId(Uuid::new_v4()));
    conn_id
}

fn scene_empty(_s: &mut PgnativeApp) {}

fn scene_connected(s: &mut PgnativeApp) {
    let _ = populate_connected_state(s);
    s.selected_row = Some(1);
}

fn scene_completions(s: &mut PgnativeApp) {
    let _ = populate_connected_state(s);
    if let Some(tab) = s.editor_tabs.get_mut("tab-1") {
        // Alias resolution scans SQL before the caret, so place `FROM public.users u`
        // before `u.` to display alias-resolved Column completions.
        let sql = "SELECT u.id, u.email\nFROM public.users u\nWHERE u.";
        tab.set_content(sql);
        tab.cursor = sql.len();
        tab.edit.set_caret(sql.len());
    }
}

fn scene_connections(s: &mut PgnativeApp) {
    s.connections_open = true;
    s.connection_form.name = "Staging Analytics".into();
    s.connection_form.host = "db.staging.internal".into();
    s.connection_form.port = 5432;
    s.connection_form.dbname = "analytics".into();
    s.connection_form.username = "readonly".into();
    s.connection_form.ssl_mode = "require".into();
    s.connection_edits.sync_from_form(&s.connection_form);
}

fn scene_tx_dialog(s: &mut PgnativeApp) {
    let conn_id = populate_connected_state(s);
    s.controller.state.write().set_tx(
        conn_id,
        TxState::InTransaction {
            since: Some(Instant::now()),
            readonly: false,
        },
    );
    s.pending_disconnect = Some(conn_id);
}

fn scene_error(s: &mut PgnativeApp) {
    let _ = populate_connected_state(s);
    if let Some(tab) = s.editor_tabs.get_mut("tab-1") {
        tab.set_content("SELECT id, status\nFROM public.orders\nWHERE usr_id = 42;");
    }
    let mut store = s.store.write();
    store.clear();
    store.fail();
    drop(store);
    s.last_completed_query = None;
    s.query_error = Some(
        "ERROR: column \"usr_id\" does not exist\nLINE 3: WHERE usr_id = 42\nHINT: Perhaps you meant to reference the column \"orders.user_id\"."
            .into(),
    );
}

type SceneEntry = (&'static str, fn(&mut PgnativeApp));

static SCENES: &[SceneEntry] = &[
    ("empty", scene_empty),
    ("connected", scene_connected),
    ("completions", scene_completions),
    ("connections", scene_connections),
    ("tx-dialog", scene_tx_dialog),
    ("error", scene_error),
];

/// Build the Rune [`AppSpec`] for pgNative (used by both native launch and headless tests).
#[must_use]
pub fn app_spec() -> AppSpec<PgnativeApp> {
    AppSpec {
        min_size: Some((900.0, 600.0)),
        scenes: SCENES,
        setup: Some(setup_app),
        poll: Some(poll_app),
        ..AppSpec::new(
            "pgNative",
            (1280.0, 800.0),
            PgnativeApp::new,
            PgnativeApp::view,
        )
    }
}

/// Launch the native Rune desktop application.
///
/// Enters a multi-threaded Tokio runtime before starting Rune so `AppRuntime`
/// and off-thread SQLite persistence have an active executor for the whole window lifetime.
///
/// # Panics
///
/// Panics if the Tokio runtime cannot be created.
pub fn run_native() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("pgnative-tokio")
        .build()
        .expect("tokio runtime for AppRuntime dispatcher");
    let _guard = rt.enter();

    App::new(app_spec())
        .on_key_capture(handle_key_capture)
        .run();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tx_decision_required() {
        let mut s = AppState::new();
        let id = ConnectionId(Uuid::new_v4());
        assert!(!s.disconnect_requires_decision(id));
        s.set_tx(id, TxState::InFailedTransaction);
        assert!(s.disconnect_requires_decision(id));
    }

    #[test]
    fn build_connection_prefers_url() {
        let form = crate::ui::connections::ConnectionForm {
            url: "postgres://bob:pw@db.example:5433/mydb?sslmode=require".into(),
            password: String::new(),
            ..Default::default()
        };
        let (cfg, pw) = build_connection_from_form(&form).unwrap();
        assert_eq!(cfg.host, "db.example");
        assert_eq!(cfg.port, 5433);
        assert_eq!(cfg.dbname, "mydb");
        assert_eq!(cfg.username, "bob");
        assert!(pw.is_some());
    }

    #[test]
    fn build_connection_manual_fields() {
        let form = crate::ui::connections::ConnectionForm {
            url: String::new(),
            password: "s3cret".into(),
            host: "127.0.0.1".into(),
            port: 5432,
            dbname: "app".into(),
            username: "ann".into(),
            ssl_mode: "disable".into(),
            name: String::new(),
        };
        let (cfg, pw) = build_connection_from_form(&form).unwrap();
        assert_eq!(cfg.host, "127.0.0.1");
        assert_eq!(cfg.dbname, "app");
        assert_eq!(cfg.ssl_mode, pgnative_db::connection::SslMode::Disable);
        assert!(pw.is_some());
    }

    #[test]
    fn build_connection_rejects_empty() {
        let form = crate::ui::connections::ConnectionForm::default();
        assert!(build_connection_from_form(&form).is_err());
    }

    #[test]
    fn command_roundtrip() {
        let c = AppController::new();
        c.send_command(AppCommand::HistorySearch {
            query: "users".into(),
        });
        let cmd = c.cmd_rx.try_recv().unwrap();
        assert!(matches!(cmd, AppCommand::HistorySearch { .. }));
    }

    #[test]
    fn migrations_idempotent() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();
        migrate(&conn).unwrap();
        let v: i32 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, APP_DB_VERSION);
    }

    #[test]
    fn app_db_path_non_empty() {
        let p = app_db_path();
        assert!(!p.as_os_str().is_empty());
    }

    #[test]
    fn open_app_db_creates_file() {
        let path = std::env::temp_dir().join(format!("pgnative-test-{}.db", Uuid::new_v4()));
        let conn = open_app_db(&path).unwrap();
        let v: i32 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, APP_DB_VERSION);
        assert!(path.exists());
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("db-wal"));
        let _ = std::fs::remove_file(path.with_extension("db-shm"));
    }

    #[test]
    fn headless_theme_toggle_and_new_tab() {
        let mut rt = App::new(app_spec())
            .on_key_capture(handle_key_capture)
            .headless_runtime((1280.0, 800.0), rune::Env::default());

        rt.frame(0.0);
        assert!(rt.state.theme.is_dark);
        assert_eq!(rt.state.tab_order.len(), 1);

        rt.state.create_new_tab();
        rt.state.theme = crate::ui::theme::Theme::light();
        rt.frame(1.0 / 60.0);

        assert!(!rt.state.theme.is_dark);
        assert_eq!(rt.state.tab_order.len(), 2);
        assert_eq!(rt.state.active_tab.as_deref(), Some("tab-2"));
    }

    #[test]
    fn headless_all_scenes_render_cleanly() {
        for (name, setup_fn) in SCENES {
            let mut rt = App::new(app_spec())
                .on_key_capture(handle_key_capture)
                .headless_runtime((1280.0, 800.0), rune::Env::default());
            setup_fn(&mut rt.state);
            rt.frame(0.0);
            assert!(
                rt.state.active_tab.is_some(),
                "scene {name} should have an active tab"
            );
        }
    }
}
