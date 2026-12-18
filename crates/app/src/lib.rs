//! Application orchestration: Command/Event channels, state machines, local SQLite
//! migrations, OS keychain helpers, and the Rune desktop UI (`PgnativeApp`).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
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
    col, el, icon, row, spacer, text, App, AppSpec, BackdropBlur, Color, ColorScheme, Cursor, Cx,
    El, Key, KeyEvent, TextEdit, TextStyle, Transition, Tx, Waker,
};
use rune_kit::{root, Button, ControlSize};
use secrecy::SecretString;
use uuid::Uuid;

use crate::ui::theme::{
    SPRING_LAYOUT, SPRING_PILL, SPRING_PRESS_DOWN, SPRING_PRESS_UP, SPRING_SHEET_ENTER,
    SPRING_SHEET_EXIT,
};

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
    /// Saved connections loaded from SQLite off the UI thread.
    ConnectionsLoaded {
        /// Non-secret saved connections ordered by name.
        connections: Vec<pgnative_storage::connections::SavedConnection>,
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

/// Cached syntax-highlighted history previews `(preview_text, syntax_spans)`.
type HighlightedHistory = Rc<[(String, Vec<rune::Span>)]>;
type HistoryHighlightCache = RefCell<Option<(u64, bool, HighlightedHistory)>>;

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
    /// Next monotonic numeric suffix for newly created editor tabs.
    next_tab_number: usize,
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
    /// Non-secret saved connections loaded from SQLite.
    pub saved_connections: Vec<pgnative_storage::connections::SavedConnection>,
    /// Whether the floating Liquid Glass connections modal sheet is open.
    pub connections_open: bool,
    /// Whether the connections sheet is in "New Connection" creation mode.
    pub connections_creating: bool,
    /// Whether the connections modal is showing manual fields (`true`) vs Connection URL (`false`).
    pub connect_mode_manual: bool,
    /// Whether the left schema explorer sidebar is visible.
    pub explorer_open: bool,
    /// Whether the right floating history card is visible.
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
    /// Monotonic generation counter for the schema explorer subtree memo.
    pub explorer_gen: u64,
    /// Monotonic generation counter for the query history subtree memo.
    pub history_gen: u64,
    /// Monotonic generation counter for cached highlighted history entries.
    history_results_gen: u64,
    /// Monotonic generation counter for the results grid subtree memo.
    pub results_gen: u64,
    completion_cache: RefCell<Option<(usize, Arc<CompletionEngine>)>>,
    history_highlight_cache: HistoryHighlightCache,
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
            next_tab_number: 2,
            explorer_filter: TextEdit::default(),
            collapsed_schemas: HashSet::new(),
            expanded_relations: HashSet::new(),
            functions_expanded: false,
            history_query: String::new(),
            history_edit: TextEdit::default(),
            history_results: Vec::new(),
            connection_form,
            connection_edits,
            saved_connections: Vec::new(),
            connections_open: false,
            connections_creating: true,
            connect_mode_manual: false,
            explorer_open: true,
            history_open: false,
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
            explorer_gen: 0,
            history_gen: 0,
            history_results_gen: 0,
            results_gen: 0,
            completion_cache: RefCell::new(None),
            history_highlight_cache: RefCell::new(None),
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

        // Load persisted UI state and saved connections off the UI thread.
        let load_saved_from_db = self.saved_connections.is_empty();
        handle.spawn_blocking(move || {
            if let Ok(conn) = open_app_db(&app_db_path()) {
                if let Ok(Some(v)) = pgnative_storage::preferences::get(&conn, "ui_state") {
                    if let Ok(restored) = serde_json::from_value::<crate::ui::layout::UiState>(v) {
                        let _ = raw_ev_tx
                            .try_send(AppEvent::PreferencesRestored { ui_state: restored });
                    }
                }
                if load_saved_from_db {
                    if let Ok(connections) = pgnative_storage::connections::list(&conn) {
                        let _ = raw_ev_tx.try_send(AppEvent::ConnectionsLoaded { connections });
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

    /// Invalidate the memoized schema explorer subtree.
    pub fn bump_explorer(&mut self) {
        self.explorer_gen = self.explorer_gen.wrapping_add(1);
    }

    /// Invalidate the memoized query history subtree.
    pub fn bump_history(&mut self) {
        self.history_gen = self.history_gen.wrapping_add(1);
    }

    /// Invalidate the memoized results grid subtree.
    pub fn bump_results(&mut self) {
        self.results_gen = self.results_gen.wrapping_add(1);
    }

    /// Return cached syntax-highlighted history previews, recomputing only when
    /// history results or theme change.
    #[must_use]
    pub(crate) fn highlighted_history_previews(&self, is_dark: bool) -> HighlightedHistory {
        let mut cache = self.history_highlight_cache.borrow_mut();
        if let Some((gen, cached_dark, ref entries)) = *cache {
            if gen == self.history_results_gen && cached_dark == is_dark {
                return Rc::clone(entries);
            }
        }
        let highlighted: HighlightedHistory = Rc::from(
            crate::ui::history_panel::highlight_history_entries(&self.history_results, is_dark),
        );
        *cache = Some((self.history_results_gen, is_dark, Rc::clone(&highlighted)));
        highlighted
    }

    /// Drain all pending [`AppEvent`]s and return `true` if any state changed.
    pub fn poll_events(&mut self) -> bool {
        let events = self.controller.drain_events();
        if events.is_empty() {
            return false;
        }
        let mut explorer_dirty = false;
        let mut history_dirty = false;
        let mut history_results_dirty = false;
        let mut results_dirty = false;

        for ev in events {
            match ev {
                AppEvent::SchemaUpdated { model, .. } => {
                    self.schema = Some(model);
                    explorer_dirty = true;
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
                    results_dirty = true;
                    explorer_dirty = true;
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
                        history_dirty = true;
                        history_results_dirty = true;
                    } else {
                        if op == "connect" {
                            self.connect_error = Some(message.clone());
                        }
                        if op == "export" {
                            self.export_status = Some(message.clone());
                            results_dirty = true;
                        }
                        if op == "execute" || op == "query" || op == "commit" || op == "rollback" {
                            self.query_error = Some(message.clone());
                            results_dirty = true;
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
                    explorer_dirty = true;
                }
                AppEvent::HistoryResults { results } => {
                    self.history_results = results;
                    history_dirty = true;
                    history_results_dirty = true;
                }
                AppEvent::ConnectionsLoaded { connections } => {
                    if !connections.is_empty() || self.saved_connections.is_empty() {
                        self.saved_connections = connections;
                    }
                    if self.saved_connections.is_empty() && self.active_connection.is_none() {
                        self.connections_creating = true;
                    } else if !self.saved_connections.is_empty() {
                        self.connections_creating = false;
                    }
                    explorer_dirty = true;
                    results_dirty = true;
                }
                AppEvent::QueryProgress { query_id, .. } => {
                    self.active_query = Some(query_id);
                    self.last_completed_query = None;
                    self.query_error = None;
                    self.selected_row = None;
                    results_dirty = true;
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
                    results_dirty = true;
                }
                AppEvent::ExportProgress { written, path, .. } => {
                    self.export_status = Some(format!("Exported {written} rows to {path}"));
                    results_dirty = true;
                }
            }
        }

        if explorer_dirty {
            self.bump_explorer();
        }
        if history_dirty {
            self.bump_history();
        }
        if history_results_dirty {
            self.history_results_gen = self.history_results_gen.wrapping_add(1);
        }
        if results_dirty {
            self.bump_results();
        }
        true
    }

    /// Sync [`Self::connection_form`] from the Rune text edit buffers.
    pub fn sync_connection_form_from_edits(&mut self) {
        self.connection_form = self
            .connection_edits
            .to_form(&self.connection_form.ssl_mode);
    }

    /// Open the Connections sheet, defaulting to creation mode when no saved connections exist.
    pub fn open_connections_modal(&mut self) {
        self.connections_open = true;
        self.connections_creating = self.saved_connections.is_empty();
        self.connect_error = None;
        self.connection_edits.ssl_open = false;
    }

    /// Open the Connections sheet directly in "New Connection" creation mode.
    pub fn open_new_connection_modal(&mut self) {
        self.connections_open = true;
        self.connections_creating = true;
        self.connect_error = None;
        self.connection_edits.ssl_open = false;
    }

    /// Validate form fields, upsert saved connection, persist off-thread, and dispatch `ConnectDirect`.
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

                let saved = pgnative_storage::connections::SavedConnection {
                    id: cfg.id.0.to_string(),
                    name: cfg.name.clone(),
                    host: cfg.host.clone(),
                    port: cfg.port,
                    dbname: cfg.dbname.clone(),
                    username: cfg.username.clone(),
                    ssl_mode: cfg.ssl_mode.to_string(),
                };
                if let Some(existing) = self.saved_connections.iter_mut().find(|c| c.id == saved.id)
                {
                    *existing = saved;
                } else {
                    self.saved_connections.push(saved);
                    self.saved_connections.sort_by(|a, b| {
                        a.name
                            .to_ascii_lowercase()
                            .cmp(&b.name.to_ascii_lowercase())
                            .then_with(|| a.id.cmp(&b.id))
                    });
                }

                self.connections_open = false;
                self.connections_creating = false;
                self.connection_edits.ssl_open = false;
                self.bump_explorer();
                self.bump_results();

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

    /// Connect to a saved connection, resolving any stored password from the OS keychain.
    pub fn connect_saved(&mut self, saved: &pgnative_storage::connections::SavedConnection) {
        let uuid = Uuid::parse_str(&saved.id).unwrap_or_else(|_| Uuid::new_v4());
        let conn_id = ConnectionId(uuid);
        let password = resolve_password(conn_id);
        let config = ConnectionConfig {
            id: conn_id,
            name: saved.name.clone(),
            host: saved.host.clone(),
            port: saved.port,
            dbname: saved.dbname.clone(),
            username: saved.username.clone(),
            ssl_mode: ssl_mode_from_str(&saved.ssl_mode),
            ssl_root_cert: None,
            ssh_tunnel: None,
        };
        self.connect_error = None;
        self.active_connection_name = Some(saved.name.clone());
        self.connections_open = false;
        self.connections_creating = false;
        self.connection_edits.ssl_open = false;
        self.bump_explorer();
        self.controller
            .send_command(AppCommand::ConnectDirect { config, password });
    }

    /// Remove a saved connection from memory, SQLite, and the OS keychain off-thread.
    pub fn delete_saved_connection(&mut self, id: &str) {
        self.saved_connections.retain(|c| c.id != id);
        if self.saved_connections.is_empty() {
            self.connections_creating = true;
        }
        self.bump_explorer();
        self.bump_results();

        let id_owned = id.to_owned();
        let cleanup = move || {
            if let Ok(conn) = open_app_db(&app_db_path()) {
                let _ = pgnative_storage::connections::delete(&conn, &id_owned);
            }
            if let Ok(uuid) = Uuid::parse_str(&id_owned) {
                let _ = delete_password(ConnectionId(uuid));
            }
        };
        if let Ok(h) = tokio::runtime::Handle::try_current() {
            h.spawn_blocking(cleanup);
        } else {
            std::thread::spawn(cleanup);
        }
    }

    /// Dispatch a disconnect command for `id`.
    pub fn request_disconnect(&mut self, id: ConnectionId) {
        self.controller.send_command(AppCommand::Disconnect { id });
    }

    /// Sequential 1-based display label for the tab at `index` in `tab_order`.
    #[must_use]
    pub fn tab_display_label(index: usize) -> String {
        format!("tab-{}", index + 1)
    }

    /// Sequential 1-based display labels for all open tabs in `tab_order`.
    #[must_use]
    pub fn tab_display_labels(&self) -> Vec<String> {
        (0..self.tab_order.len())
            .map(Self::tab_display_label)
            .collect()
    }

    /// Create and focus a new SQL editor tab.
    pub fn create_new_tab(&mut self) {
        let mut next_num = self.next_tab_number;
        while self.editor_tabs.contains_key(&format!("tab-{next_num}")) {
            next_num += 1;
        }
        self.next_tab_number = next_num + 1;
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
        let Some((tab_id, sql)) = self
            .editor_tabs
            .get(&tab_id)
            .map(|tab| (tab.id.clone(), tab.content.clone()))
        else {
            return;
        };
        let Some(conn_id) = self.active_connection else {
            self.query_error = Some("Not connected. Open Connections to connect first.".into());
            self.bump_results();
            return;
        };
        if self.selected_row.take().is_some() {
            self.bump_results();
        }
        self.controller.send_command(AppCommand::Execute {
            tab: tab_id,
            sql,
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

    fn build_workspace_header(&self, t: &crate::ui::theme::Theme) -> El {
        let is_connected = self.active_connection.is_some();
        let show_close = self.tab_order.len() > 1;

        let mut header = row()
            .key("workspace-header")
            .w_full()
            .h(46.0)
            .px(12.0)
            .gap(8.0)
            .center_y()
            .fill(t.content_bg);

        if !self.explorer_open {
            header = header.child(
                row()
                    .key("reopen-explorer-btn")
                    .size(30.0, 30.0)
                    .radius(999.0)
                    .clip_rounded(999.0)
                    .backdrop_blur(BackdropBlur::new(24.0))
                    .fill(t.glass_regular_bg)
                    .border(1.0, t.glass_rim)
                    .shadow(2.0, 10.0, t.card_shadow)
                    .center()
                    .hover_fill(t.hover_surface)
                    .press_scale(0.94)
                    .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP)
                    .cursor(Cursor::Pointer)
                    .role("button")
                    .label("Open Explorer sidebar")
                    .hit()
                    .on_press(|app: &mut Self| {
                        app.explorer_open = true;
                    })
                    .child(
                        icon(&crate::ui::icons::SIDEBAR_LEFT, 14.0)
                            .color(t.text_secondary)
                            .a11y_hidden(),
                    ),
            );
        }

        // Floating macOS Tahoe Liquid Glass tab capsule
        let mut tab_capsule = row()
            .key("editor-tabs")
            .h(30.0)
            .px(3.0)
            .gap(2.0)
            .center_y()
            .radius(999.0)
            .clip_rounded(999.0)
            .backdrop_blur(BackdropBlur::new(24.0))
            .fill(t.glass_regular_bg)
            .border(1.0, t.glass_rim)
            .shadow(2.0, 10.0, t.card_shadow);

        for (idx, tab_id) in self.tab_order.iter().enumerate() {
            let active = self.active_tab.as_deref() == Some(tab_id.as_str());
            let display_label = Self::tab_display_label(idx);
            let id_for_click = tab_id.clone();

            let mut tab_pill = row()
                .key(format!("tab-btn-{tab_id}"))
                .h(24.0)
                .px(11.0)
                .gap(6.0)
                .center_y()
                .radius(999.0)
                .hover_fill(if active {
                    Color::TRANSPARENT
                } else {
                    t.hover_surface
                })
                .press_scale(0.97)
                .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP)
                .cursor(Cursor::Pointer)
                .role("tab")
                .a11y_selected(active)
                .label(format!("SQL tab {display_label}"))
                .hit()
                .on_press(move |app: &mut Self| {
                    if app.editor_tabs.contains_key(&id_for_click) {
                        app.active_tab = Some(id_for_click.clone());
                        app.ui_state.active_tab = Some(id_for_click.clone());
                    }
                });

            if active {
                tab_pill = tab_pill.child(
                    el().key("active-tab-pill-bg")
                        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                        .radius(999.0)
                        .fill(t.content_elevated)
                        .border(1.0, t.border)
                        .shadow(1.0, 4.0, t.glass_outer_shadow)
                        .matched("active-tab-pill")
                        .matched_in_place()
                        .matched_motion(SPRING_PILL)
                        .a11y_hidden(),
                );
            }

            tab_pill = tab_pill.child(
                text(display_label.as_str())
                    .font(TextStyle::new(12.0, if active { 600.0 } else { 500.0 }).lh(16.0))
                    .color(if active {
                        t.text_primary
                    } else {
                        t.text_secondary
                    }),
            );

            if show_close {
                let id_for_close = tab_id.clone();
                tab_pill = tab_pill.child(
                    row()
                        .key(format!("tab-close-{tab_id}"))
                        .size(16.0, 16.0)
                        .radius(999.0)
                        .center()
                        .hover_fill(t.hover_surface)
                        .press_scale(0.90)
                        .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP)
                        .cursor(Cursor::Pointer)
                        .role("button")
                        .label(format!("Close {display_label}"))
                        .hit()
                        .on_press(move |app: &mut Self| {
                            app.close_tab(&id_for_close);
                        })
                        .child(
                            icon(&crate::ui::icons::CLOSE, 10.0)
                                .color(t.text_faint)
                                .a11y_hidden(),
                        ),
                );
            }

            tab_capsule = tab_capsule.child(tab_pill);
        }

        let new_tab_btn = row()
            .key("tab-add-btn")
            .size(24.0, 24.0)
            .radius(999.0)
            .center()
            .hover_fill(t.hover_surface)
            .press_scale(0.92)
            .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP)
            .cursor(Cursor::Pointer)
            .role("button")
            .label("New SQL tab")
            .hit()
            .on_press(|app: &mut Self| app.create_new_tab())
            .child(
                icon(&crate::ui::icons::PLUS, 12.5)
                    .color(t.text_secondary)
                    .a11y_hidden(),
            );

        tab_capsule = tab_capsule.child(new_tab_btn);

        // Connection Status Pill inside the Floating Glass Capsule
        let conn_dot_color = if is_connected {
            t.success
        } else {
            t.text_faint
        };
        let conn_name = if is_connected {
            self.active_connection_name
                .as_deref()
                .unwrap_or("Connected")
        } else {
            "Connect"
        };
        let chevron_icon = if self.connections_open {
            &crate::ui::icons::CHEVRON_UP
        } else {
            &crate::ui::icons::CHEVRON_DOWN
        };

        let status_pill = row()
            .key("conn-status-pill")
            .h(24.0)
            .px(10.0)
            .gap(6.0)
            .center_y()
            .radius(999.0)
            .fill(if self.connections_open {
                t.active_toggle_bg
            } else {
                Color::TRANSPARENT
            })
            .hover_fill(if self.connections_open {
                t.active_toggle_bg
            } else {
                t.hover_surface
            })
            .press_scale(0.97)
            .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP)
            .cursor(Cursor::Pointer)
            .role("button")
            .a11y_selected(self.connections_open)
            .label(format!("Connection: {conn_name}"))
            .hit()
            .on_press(|app: &mut Self| {
                if app.connections_open {
                    app.connections_open = false;
                } else {
                    app.open_connections_modal();
                }
            })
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
            .child(icon(chevron_icon, 11.5).color(t.text_faint).a11y_hidden());

        let mut right_cluster = row()
            .key("workspace-header-capsule")
            .h(30.0)
            .px(3.0)
            .gap(2.0)
            .center_y()
            .radius(999.0)
            .clip_rounded(999.0)
            .backdrop_blur(BackdropBlur::new(24.0))
            .fill(t.glass_regular_bg)
            .border(1.0, t.glass_rim)
            .shadow(2.0, 10.0, t.card_shadow)
            .child(status_pill);

        if let Some((badge_label, badge_color)) = self.tx_badge(t) {
            right_cluster = right_cluster.child(
                row()
                    .key("tx-badge")
                    .h(22.0)
                    .px(8.0)
                    .gap(5.0)
                    .center_y()
                    .radius(999.0)
                    .fill(t.field_bg)
                    .border(1.0, t.border)
                    .child(
                        el().size(6.0, 6.0)
                            .radius(3.0)
                            .fill(badge_color)
                            .a11y_hidden(),
                    )
                    .child(
                        text(badge_label)
                            .font(TextStyle::new(11.0, 600.0).mono().lh(14.0))
                            .color(t.text_primary),
                    ),
            );
        }

        // Circular icon-only buttons: Refresh (F5) & History toggle (26x26)
        let mut refresh_btn = row()
            .key("header-refresh-btn")
            .size(26.0, 26.0)
            .radius(999.0)
            .center()
            .role("button")
            .label("Refresh schema (F5)")
            .child(
                icon(&crate::ui::icons::REFRESH, 13.0)
                    .color(if is_connected {
                        t.text_secondary
                    } else {
                        t.text_faint.alpha(0.5)
                    })
                    .a11y_hidden(),
            );
        if is_connected {
            refresh_btn = refresh_btn
                .hover_fill(t.hover_surface)
                .press_scale(0.94)
                .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP)
                .cursor(Cursor::Pointer)
                .hit()
                .on_press(|app: &mut Self| {
                    if let Some(id) = app.active_connection {
                        app.controller
                            .send_command(AppCommand::RefreshSchema { connection: id });
                    }
                });
        }

        let history_btn = row()
            .key("header-history-btn")
            .size(26.0, 26.0)
            .radius(999.0)
            .center()
            .fill(if self.history_open {
                t.active_toggle_bg
            } else {
                Color::TRANSPARENT
            })
            .hover_fill(if self.history_open {
                t.active_toggle_bg
            } else {
                t.hover_surface
            })
            .press_scale(0.94)
            .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP)
            .cursor(Cursor::Pointer)
            .role("button")
            .a11y_selected(self.history_open)
            .label("Toggle Query History")
            .hit()
            .on_press(|app: &mut Self| {
                app.history_open = !app.history_open;
            })
            .child(
                icon(&crate::ui::icons::SIDEBAR_RIGHT, 13.0)
                    .color(if self.history_open {
                        t.text_primary
                    } else {
                        t.text_secondary
                    })
                    .a11y_hidden(),
            );

        right_cluster = right_cluster.child(refresh_btn).child(history_btn);

        header
            .child(tab_capsule)
            .child(spacer())
            .child(right_cluster)
    }

    fn push_tx_disconnect_modal(
        id: ConnectionId,
        t: &crate::ui::theme::Theme,
        k: &rune_kit::Kit,
        layer: &mut Vec<El>,
    ) {
        let footer = row()
            .key("tx-dialog-actions")
            .w_full()
            .pt(4.0)
            .gap(8.0)
            .center_y()
            .child(
                Button::new("Commit + disconnect")
                    .control_size(ControlSize::Regular)
                    .skin(t.primary_button_skin(k))
                    .on_press(move |app: &mut Self| {
                        app.controller
                            .send_command(AppCommand::ResolveTransaction { id, commit: true });
                    })
                    .build(k)
                    .press_scale(0.97)
                    .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP),
            )
            .child(
                Button::new("Rollback + disconnect")
                    .control_size(ControlSize::Regular)
                    .skin(t.danger_button_skin(k))
                    .on_press(move |app: &mut Self| {
                        app.controller
                            .send_command(AppCommand::ResolveTransaction { id, commit: false });
                    })
                    .build(k)
                    .press_scale(0.97)
                    .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP),
            )
            .child(spacer())
            .child(
                Button::new("Keep open")
                    .control_size(ControlSize::Regular)
                    .skin(t.tonal_button_skin(k))
                    .on_press(|app: &mut Self| {
                        app.pending_disconnect = None;
                    })
                    .build(k)
                    .press_scale(0.97)
                    .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP),
            );

        let modal_card = col()
            .key("tx-disconnect-dialog")
            .w(500.0)
            .radius(t.radius_sheet)
            .continuous_corners()
            .clip_rounded(t.radius_sheet)
            .backdrop_blur(BackdropBlur::new(28.0))
            .fill(t.modal_bg)
            .border(1.0, t.modal_rim)
            .shadow(16.0, 40.0, t.modal_shadow)
            .padding(22.0)
            .gap(14.0)
            .role("alertdialog")
            .label("Transaction active")
            .transition(
                Transition::opacity()
                    .combined(Transition::scale(0.95))
                    .combined(Transition::offset(0.0, 12.0)),
            )
            .transition_motion(SPRING_SHEET_ENTER, SPRING_SHEET_EXIT)
            .hit()
            .child(
                text("Transaction active")
                    .font(TextStyle::new(17.0, 600.0).lh(22.0))
                    .color(t.text_primary),
            )
            .child(
                text(
                    "This connection has an open transaction. Commit or roll it back before disconnecting, or keep the session open.",
                )
                .font(TextStyle::new(13.0, 400.0).lh(20.0))
                .color(t.text_secondary)
                .wrap(),
            )
            .child(footer);

        let overlay = el()
            .key("tx-disconnect-overlay")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .child(
                el().key("tx-disconnect-scrim")
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .fill(t.scrim)
                    .transition(Transition::opacity())
                    .transition_motion(SPRING_SHEET_ENTER, SPRING_SHEET_EXIT)
                    .hit()
                    .on_press(|app: &mut Self| {
                        app.pending_disconnect = None;
                    }),
            )
            .child(
                col()
                    .key("tx-disconnect-center")
                    .w_full()
                    .h_full()
                    .center()
                    .padding(24.0)
                    .child(modal_card),
            );

        layer.push(overlay);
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
        let k = crate::ui::theme::Theme::cached_kit(is_dark);
        let is_connected = s.active_connection.is_some();
        let mut layer: Vec<El> = Vec::new();

        // Compute inner width available to the edge-to-edge main workspace for virtualized results.
        let (win_w, _) = cx.window_size();
        let sidebars_w = (if s.explorer_open { 260.0 } else { 0.0 })
            + (if s.history_open { 268.0 } else { 0.0 });
        let center_min_w = (win_w - sidebars_w).max(0.0);

        let results_view = rune::memo(
            "results-section",
            (
                s.results_gen,
                is_dark,
                center_min_w.to_bits(),
                s.saved_connections.len(),
            ),
            || crate::ui::results::view_results(s, k, center_min_w),
        );

        let workspace_card = col()
            .key("center-workspace")
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .h_full()
            .min_h(0.0)
            .fill(t.content_bg)
            .child(s.build_workspace_header(&t))
            .child(crate::ui::editor::view_editor(s, k, &mut layer))
            .child(results_view);

        let explorer_view = rune::memo(
            "explorer-panel",
            (
                s.explorer_gen,
                is_dark,
                is_connected,
                s.saved_connections.len(),
                s.explorer_filter.focused,
                s.explorer_filter.anchor,
                s.explorer_filter.focus,
                s.explorer_filter.text.len(),
            ),
            || crate::ui::explorer::view_explorer(s, k),
        );

        let explorer_slot = el()
            .key("explorer-slot")
            .h_full()
            .animated_width(if s.explorer_open { 260.0 } else { 0.0 }, SPRING_LAYOUT)
            .clip_x()
            .child(col().w(260.0).h_full().pl(8.0).py(8.0).child(explorer_view));

        let history_view = rune::memo(
            "history-panel",
            (
                s.history_gen,
                is_dark,
                s.history_edit.focused,
                s.history_edit.anchor,
                s.history_edit.focus,
                s.history_edit.text.len(),
            ),
            || crate::ui::history_panel::view_history(s, k),
        );

        let history_slot = el()
            .key("history-slot")
            .h_full()
            .animated_width(if s.history_open { 268.0 } else { 0.0 }, SPRING_LAYOUT)
            .clip_x()
            .child(col().w(268.0).h_full().child(history_view));

        let shell = row()
            .key("app-shell")
            .w_full()
            .h_full()
            .motion(rune::tok::motion::SNAPPY)
            .child(explorer_slot)
            .child(workspace_card)
            .child(history_slot);

        let backdrop = el()
            .key("app-backdrop")
            .w_full()
            .h_full()
            .fill(t.content_bg)
            .child(shell);

        if s.connections_open {
            crate::ui::connections::push_connections_modal(s, k, &mut layer);
        }

        if let Some(id) = s.pending_disconnect {
            Self::push_tx_disconnect_modal(id, &t, k, &mut layer);
        }

        root(backdrop, layer)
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
        if s.connections_open {
            s.connections_open = false;
            s.connection_edits.ssl_open = false;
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

fn sample_saved_connections(
    active_id: ConnectionId,
) -> Vec<pgnative_storage::connections::SavedConnection> {
    vec![
        pgnative_storage::connections::SavedConnection {
            id: active_id.0.to_string(),
            name: "prod-analytics".into(),
            host: "db.prod.internal".into(),
            port: 5432,
            dbname: "analytics".into(),
            username: "analyst".into(),
            ssl_mode: "require".into(),
        },
        pgnative_storage::connections::SavedConnection {
            id: Uuid::new_v4().to_string(),
            name: "local-dev".into(),
            host: "localhost".into(),
            port: 5432,
            dbname: "postgres".into(),
            username: "postgres".into(),
            ssl_mode: "prefer".into(),
        },
    ]
}

fn populate_connected_state(s: &mut PgnativeApp) -> ConnectionId {
    let conn_id = ConnectionId(Uuid::new_v4());
    s.active_connection = Some(conn_id);
    s.active_connection_name = Some("prod-analytics".into());
    s.saved_connections = sample_saved_connections(conn_id);
    s.connections_creating = false;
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
    s.bump_explorer();
    s.bump_history();
    s.history_results_gen = s.history_results_gen.wrapping_add(1);
    s.bump_results();
    conn_id
}

fn scene_empty(s: &mut PgnativeApp) {
    s.saved_connections.clear();
    s.connections_creating = true;
    s.history_open = false;
}

fn scene_connected(s: &mut PgnativeApp) {
    let _ = populate_connected_state(s);
    s.history_open = true;
    s.selected_row = Some(1);
    s.bump_results();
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
    s.connections_creating = true;
    s.connect_mode_manual = true;
    s.connection_form.name = "Staging Analytics".into();
    s.connection_form.host = "db.staging.internal".into();
    s.connection_form.port = 5432;
    s.connection_form.dbname = "analytics".into();
    s.connection_form.username = "readonly".into();
    s.connection_form.ssl_mode = "require".into();
    s.connection_edits.sync_from_form(&s.connection_form);
}

fn scene_connections_saved(s: &mut PgnativeApp) {
    let _ = populate_connected_state(s);
    s.connections_open = true;
    s.connections_creating = false;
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
    s.bump_results();
}

fn scene_stress_50k(s: &mut PgnativeApp) {
    let _ = populate_connected_state(s);
    s.history_open = true;

    // 20 realistic SQL history entries
    let base_queries = [
        "SELECT u.id, u.email, u.full_name, u.is_active, count(o.id) AS orders FROM public.users u LEFT JOIN public.orders o ON o.user_id = u.id GROUP BY u.id ORDER BY u.id LIMIT 50000;",
        "SELECT day, order_count, gross_usd FROM analytics.daily_revenue WHERE day >= current_date - interval '30 days' ORDER BY day DESC;",
        "SELECT status, count(*) AS cnt, sum(total_cents) / 100.0 AS gross FROM public.orders GROUP BY status ORDER BY cnt DESC;",
        "SELECT id, email, created_at FROM public.users WHERE is_active = true ORDER BY created_at DESC LIMIT 100;",
        "SELECT format_currency(sum(total_cents) / 100.0) AS total_revenue FROM public.orders WHERE status = 'paid';",
    ];
    s.history_results = (0..20)
        .map(|i| {
            format!(
                "-- query #{}\n{}",
                i + 1,
                base_queries[i % base_queries.len()]
            )
        })
        .collect();
    s.history_results_gen = s.history_results_gen.wrapping_add(1);
    s.bump_history();

    let mut store = s.store.write();
    store.clear();
    store.set_columns(vec![
        "id".into(),
        "email".into(),
        "full_name".into(),
        "is_active".into(),
        "orders".into(),
    ]);

    let first_names: [&[u8]; 8] = [
        b"Ada Lovelace",
        b"Grace Hopper",
        b"Linus Torvalds",
        b"Margaret Hamilton",
        b"Ken Thompson",
        b"Barbara Liskov",
        b"Donald Knuth",
        b"Radia Perlman",
    ];
    let mut rows = Vec::with_capacity(50_000);
    for i in 0..50_000_i64 {
        let idx = usize::try_from(i).unwrap_or(0);
        let email = format!("user{i}@example.com");
        let name_cell = if i % 17 == 0 {
            CellValue::Null
        } else {
            CellValue::Text(bytes::Bytes::from_static(
                first_names[idx % first_names.len()],
            ))
        };
        rows.push(Row::new(vec![
            CellValue::BigInt(1000 + i),
            CellValue::Text(bytes::Bytes::from(email)),
            name_cell,
            CellValue::Bool(i % 5 != 0),
            CellValue::BigInt((i * 7) % 120),
        ]));
    }
    store.push_batch(rows);
    store.complete();
    drop(store);

    s.selected_row = Some(2);
    s.bump_results();
}

type SceneEntry = (&'static str, fn(&mut PgnativeApp));

static SCENES: &[SceneEntry] = &[
    ("empty", scene_empty),
    ("connected", scene_connected),
    ("completions", scene_completions),
    ("connections", scene_connections),
    ("connections-saved", scene_connections_saved),
    ("tx-dialog", scene_tx_dialog),
    ("error", scene_error),
    ("stress-50k", scene_stress_50k),
];

/// Detect the best installed sans and monospace font families for Rune's single-family [`AppSpec`].
fn detect_font_families() -> (&'static str, &'static str) {
    const SANS_PREFS: &[&str] = &[
        "SF Pro Text",
        "SF Pro Display",
        "Inter",
        "Adwaita Sans",
        "Cantarell",
        "Segoe UI",
        "Noto Sans",
        "DejaVu Sans",
    ];
    const MONO_PREFS: &[&str] = &[
        "SF Mono",
        "Liga SFMono Nerd Font",
        "SFMono Nerd Font",
        "SFMono Nerd Font Mono",
        "JetBrains Mono",
        "JetBrainsMono Nerd Font",
        "Adwaita Mono",
        "Fira Code",
        "DejaVu Sans Mono",
    ];

    let installed = rune::text::installed_families();
    let pick = |prefs: &[&'static str], fallback: &'static str| -> &'static str {
        prefs
            .iter()
            .copied()
            .find(|pref| {
                installed
                    .iter()
                    .any(|f| f.name().eq_ignore_ascii_case(pref))
            })
            .unwrap_or(fallback)
    };

    (pick(SANS_PREFS, "Inter"), pick(MONO_PREFS, "ui-monospace"))
}

/// Build the Rune [`AppSpec`] for pgNative (used by both native launch and headless tests).
#[must_use]
pub fn app_spec() -> AppSpec<PgnativeApp> {
    AppSpec {
        min_size: Some((900.0, 600.0)),
        scenes: SCENES,
        families: detect_font_families(),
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

/// Build the configured Rune [`App`] for pgNative.
#[must_use]
pub fn app() -> App<PgnativeApp> {
    App::new(app_spec()).on_key_capture(handle_key_capture)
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

    app().run();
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

    #[test]
    fn headless_60fps_frame_budget_under_50k_rows() {
        let mut rt = App::new(app_spec())
            .on_key_capture(handle_key_capture)
            .headless_runtime((1280.0, 800.0), rune::Env::default());

        scene_stress_50k(&mut rt.state);
        assert_eq!(rt.state.store.read().len(), 50_000);

        // Warmup frames (initial kit/layout/memo population)
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);

        let mut frame_times = Vec::with_capacity(60);
        for frame_idx in 0..60_usize {
            match frame_idx % 3 {
                0 => {
                    // Vertical wheel scroll over the results viewport
                    rt.wheel_event(
                        rune::WheelEvent::new(0.0, -180.0)
                            .at(640.0, 600.0)
                            .phase(rune::GesturePhase::Moved)
                            .precise(true)
                            .notch(false),
                    );
                }
                1 => {
                    // Typing in the active SQL editor tab (results/explorer/history memos hit)
                    if let Some(tab) = rt.state.editor_tabs.get_mut("tab-1") {
                        tab.edit.text.push(' ');
                        let len = tab.edit.text.len();
                        tab.edit.set_caret(len);
                    }
                    rt.state.on_editor_changed("tab-1");
                }
                _ => {
                    // Row selection change in the virtualized grid
                    rt.state.selected_row = Some(frame_idx * 10);
                    rt.state.bump_results();
                }
            }

            let t0 = Instant::now();
            rt.frame(1.0 / 60.0);
            frame_times.push(t0.elapsed());
        }

        frame_times.sort_unstable();
        let p50 = frame_times[frame_times.len() / 2];
        let p95 = frame_times[(frame_times.len() * 95) / 100];
        eprintln!(
            "stress-50k 60-frame benchmark: p50={:.2}ms p95={:.2}ms max={:.2}ms",
            p50.as_secs_f64() * 1000.0,
            p95.as_secs_f64() * 1000.0,
            frame_times.last().unwrap().as_secs_f64() * 1000.0,
        );

        let budget_ms = if cfg!(debug_assertions) { 250.0 } else { 16.67 };
        assert!(
            p95.as_secs_f64() * 1000.0 < budget_ms,
            "p95 frame time {:.2}ms exceeded {budget_ms}ms budget",
            p95.as_secs_f64() * 1000.0
        );
    }

    #[test]
    fn tab_numbering_is_monotonic_across_add_and_close() {
        let mut app = PgnativeApp::new();
        assert_eq!(app.tab_order, vec!["tab-1"]);
        assert_eq!(app.tab_display_labels(), vec!["tab-1"]);
        assert_eq!(app.active_tab.as_deref(), Some("tab-1"));
        app.editor_tabs
            .get_mut("tab-1")
            .unwrap()
            .set_content("SELECT 1;");

        app.create_new_tab();
        app.editor_tabs
            .get_mut("tab-2")
            .unwrap()
            .set_content("SELECT 2;");
        app.create_new_tab();
        app.editor_tabs
            .get_mut("tab-3")
            .unwrap()
            .set_content("SELECT 3;");
        assert_eq!(app.tab_order, vec!["tab-1", "tab-2", "tab-3"]);
        assert_eq!(app.tab_display_labels(), vec!["tab-1", "tab-2", "tab-3"]);
        assert_eq!(app.active_tab.as_deref(), Some("tab-3"));

        // Deleting the middle tab renumbers display labels while preserving internal IDs and SQL.
        app.close_tab("tab-2");
        assert_eq!(app.tab_order, vec!["tab-1", "tab-3"]);
        assert_eq!(app.tab_display_labels(), vec!["tab-1", "tab-2"]);
        assert_eq!(app.active_tab.as_deref(), Some("tab-3"));
        assert_eq!(app.editor_tabs[&app.tab_order[0]].content, "SELECT 1;");
        assert_eq!(app.editor_tabs[&app.tab_order[1]].content, "SELECT 3;");

        // Deleting the first tab renumbers the remaining tab to display as tab-1.
        app.close_tab("tab-1");
        assert_eq!(app.tab_order, vec!["tab-3"]);
        assert_eq!(app.tab_display_labels(), vec!["tab-1"]);
        assert_eq!(app.active_tab.as_deref(), Some("tab-3"));
        assert_eq!(app.editor_tabs[&app.tab_order[0]].content, "SELECT 3;");

        // Closing the last remaining tab is a no-op.
        app.close_tab("tab-3");
        assert_eq!(app.tab_order, vec!["tab-3"]);
        assert_eq!(app.tab_display_labels(), vec!["tab-1"]);
        assert_eq!(app.active_tab.as_deref(), Some("tab-3"));
        assert!(app.editor_tabs.contains_key("tab-3"));

        // Adding a tab after closing earlier tabs allocates tab-4, never reusing tab-2.
        app.create_new_tab();
        assert_eq!(app.tab_order, vec!["tab-3", "tab-4"]);
        assert_eq!(app.tab_display_labels(), vec!["tab-1", "tab-2"]);
        assert_eq!(app.active_tab.as_deref(), Some("tab-4"));
        assert_eq!(app.ui_state.active_tab.as_deref(), Some("tab-4"));

        // Closing the rightmost active tab moves focus to a valid remaining tab,
        // and the next created tab still increments monotonically to tab-5.
        app.close_tab("tab-4");
        assert_eq!(app.tab_order, vec!["tab-3"]);
        assert_eq!(app.tab_display_labels(), vec!["tab-1"]);
        assert_eq!(app.active_tab.as_deref(), Some("tab-3"));
        assert_eq!(app.ui_state.active_tab.as_deref(), Some("tab-3"));

        app.create_new_tab();
        assert_eq!(app.tab_order, vec!["tab-3", "tab-5"]);
        assert_eq!(app.tab_display_labels(), vec!["tab-1", "tab-2"]);
        assert_eq!(app.active_tab.as_deref(), Some("tab-5"));
        assert_eq!(app.ui_state.active_tab.as_deref(), Some("tab-5"));
    }
}
